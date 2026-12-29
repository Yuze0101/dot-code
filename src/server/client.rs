//! Blocking local daemon client (Unix domain socket + JSON-RPC lines).
//!
//! One connection can attach to several sessions: event notifications carry a
//! `session_id` in their `EventEnvelope`, and `next_event_for` returns the next
//! event for a specific session while buffering events for other sessions.
use crate::app::host::{HostRequest, HostResponse};
use crate::app::protocol::{
    AttachRequest, AttachResponse, EventEnvelope, JSONRPC_VERSION, JsonRpcError, JsonRpcRequest,
    RPC_METHOD_INITIALIZE, RPC_METHOD_INITIALIZED, RPC_METHOD_NOT_FOUND, RPC_METHOD_REQUEST,
};
use crate::host::Home;
use crate::server::daemon::ensure_run_dir;
use crate::server::local::{self, LocalStream};
use crate::server::rpc;
use fs2::FileExt as _;
use std::collections::VecDeque;
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Thread-safe wrapper around one `Client` connection, implementing
/// `app::transport::HostTransport` so frontends can share a connection across
/// session tabs and a background event reader. When built with
/// [`SharedClient::reconnectable`] it reconnects (and auto-spawns a fresh
/// daemon) after a daemon restart.
pub struct SharedClient {
    inner: std::sync::Mutex<SharedClientInner>,
}

struct SharedClientInner {
    client: Option<Client>,
    home: Option<Home>,
    extra_dirs: Vec<std::path::PathBuf>,
}

fn is_transport_error(message: &str) -> bool {
    message.starts_with("write failed")
        || message.starts_with("read failed")
        || message == "daemon closed the connection"
        || message.starts_with("cannot connect to ")
}

impl SharedClient {
    /// Wrap an existing client connection.
    pub fn new(client: Client) -> Self {
        Self {
            inner: std::sync::Mutex::new(SharedClientInner {
                client: Some(client),
                home: None,
                extra_dirs: Vec::new(),
            }),
        }
    }

    /// Wrap a client that can reconnect to (or auto-spawn) the daemon for
    /// `home` after a restart or transient disconnect.
    pub fn reconnectable(home: Home, extra_dirs: Vec<std::path::PathBuf>, client: Client) -> Self {
        Self {
            inner: std::sync::Mutex::new(SharedClientInner {
                client: Some(client),
                home: Some(home),
                extra_dirs,
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, SharedClientInner> {
        self.inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    fn ensure_connected(inner: &mut SharedClientInner) -> Result<(), String> {
        if inner.client.is_some() {
            return Ok(());
        }
        let home = inner
            .home
            .clone()
            .ok_or_else(|| "daemon connection lost".to_string())?;
        inner.client = Some(Client::connect_or_spawn_with_dirs(
            &home,
            &inner.extra_dirs,
        )?);
        Ok(())
    }

    /// Send one request, reconnecting once when the daemon connection broke
    /// (for example after a daemon restart). `Shutdown` is never retried.
    pub fn request(
        &self,
        request: crate::app::host::HostRequest,
    ) -> Result<crate::app::host::HostResponse, JsonRpcError> {
        let retryable = !matches!(request, crate::app::host::HostRequest::Shutdown);
        let mut inner = self.lock();
        let mut retried = false;
        loop {
            Self::ensure_connected(&mut inner).map_err(internal_error)?;
            let has_home = inner.home.is_some();
            let outcome = {
                let Some(client) = inner.client.as_mut() else {
                    return Err(internal_error("daemon connection lost".to_string()));
                };
                client.request(request.clone())
            };
            match outcome {
                Ok(response) => return Ok(response),
                Err(error)
                    if retryable && !retried && has_home && is_transport_error(&error.message) =>
                {
                    inner.client = None;
                    retried = true;
                }
                Err(error) => return Err(error),
            }
        }
    }

    /// Run a closure with exclusive access to the underlying client (tests and
    /// callers that hold a live connection).
    pub fn with_client<T>(&self, f: impl FnOnce(&mut Client) -> T) -> T {
        let mut inner = self.lock();
        if inner.client.is_none() {
            Self::ensure_connected(&mut inner).expect("daemon connection");
        }
        f(inner.client.as_mut().expect("daemon connection"))
    }
}

impl crate::app::transport::HostTransport for SharedClient {
    fn request(
        &self,
        request: crate::app::host::HostRequest,
    ) -> Result<crate::app::host::HostResponse, String> {
        SharedClient::request(self, request).map_err(|error| error.message)
    }
}

impl crate::server::AppServerClient for Client {
    fn request(&mut self, request: HostRequest) -> Result<HostResponse, JsonRpcError> {
        Client::request(self, request)
    }

    fn attach(&mut self, request: AttachRequest) -> Result<AttachResponse, JsonRpcError> {
        Client::attach(self, request)
    }

    fn detach(&mut self, session_id: &str) -> Result<(), JsonRpcError> {
        Client::detach(self, session_id)
    }

    fn next_event(&mut self, timeout: Option<Duration>) -> Result<Option<EventEnvelope>, String> {
        Client::next_event(self, timeout)
    }

    fn next_event_for(
        &mut self,
        session_id: &str,
        timeout: Option<Duration>,
    ) -> Result<Option<EventEnvelope>, String> {
        Client::next_event_for(self, session_id, timeout)
    }

    fn take_events(&mut self) -> Vec<EventEnvelope> {
        Client::take_events(self)
    }

    fn take_events_for(&mut self, session_id: &str) -> Vec<EventEnvelope> {
        Client::take_events_for(self, session_id)
    }

    fn drain_available(&mut self) -> Vec<EventEnvelope> {
        Client::drain_available(self)
    }

    fn shutdown(&mut self) -> Result<(), String> {
        Client::shutdown(self)
    }
}

/// Connected client to the local session daemon.
pub struct Client {
    writer: LocalStream,
    reader: BufReader<LocalStream>,
    next_id: u64,
    /// Received events not yet consumed by `next_event*`/`take_*`.
    incoming: VecDeque<EventEnvelope>,
    /// Token expected by the TCP loopback local transport (None on Unix).
    auth_token: Option<String>,
}

impl Client {
    /// Connect to an already-running daemon for this home.
    pub fn connect(home: &Home) -> Result<Self, String> {
        let (stream, auth_token) = local::connect_stream(home)?;
        let writer = stream
            .try_clone()
            .map_err(|error| format!("cannot clone socket: {error}"))?;
        let mut client = Self {
            writer,
            reader: BufReader::new(stream),
            next_id: 1,
            incoming: VecDeque::new(),
            auth_token,
        };
        client.handshake()?;
        Ok(client)
    }

    /// Connect to an existing daemon or auto-spawn `dot-code daemon` and wait
    /// for its socket. The daemon executable is resolved via
    /// `DOT_CODE_DAEMON_BIN`, a sibling `dot-code` binary, the current
    /// executable, or `PATH`.
    pub fn connect_or_spawn(home: &Home) -> Result<Self, String> {
        Self::connect_or_spawn_with_dirs(home, &[])
    }

    /// Like `connect_or_spawn`, but passes extra code-mode directories to a
    /// newly spawned daemon (`--code-modes-dir`). An already-running daemon is
    /// used as-is.
    pub fn connect_or_spawn_with_dirs(
        home: &Home,
        extra_dirs: &[std::path::PathBuf],
    ) -> Result<Self, String> {
        if let Ok(client) = Self::connect(home) {
            return Ok(client);
        }
        spawn_daemon(home, extra_dirs)?;
        Self::connect(home)
    }

    /// Resolve the `dot-code` executable used to auto-spawn a daemon.
    /// Preference order: explicit env override, the current exe itself when it
    /// is the CLI binary, a sibling `dot-code`, then `PATH`.
    fn resolve_daemon_exe() -> Result<std::path::PathBuf, String> {
        if let Some(path) =
            std::env::var_os("DOT_CODE_DAEMON_BIN").filter(|value| !value.is_empty())
        {
            return Ok(std::path::PathBuf::from(path));
        }
        let current =
            std::env::current_exe().map_err(|error| format!("cannot find executable: {error}"))?;
        if current
            .file_stem()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("dot-code"))
        {
            return Ok(current);
        }
        if let Some(parent) = current.parent() {
            let sibling = parent.join("dot-code");
            if sibling.is_file() {
                return Ok(sibling);
            }
        }
        which::which("dot-code")
            .map_err(|_| "cannot find a dot-code executable to spawn the daemon".to_string())
    }

    /// Codex-style `initialize` request followed by the `initialized`
    /// notification. The connection is not marked ready until both are sent.
    ///
    /// Daemons started by older builds do not implement `initialize` and
    /// answer with `-32601`. In that case the connection stays in legacy
    /// `host.request` mode so an already-running daemon can still be used (or
    /// shut down and replaced) instead of being treated as unreachable.
    fn handshake(&mut self) -> Result<(), String> {
        let mut params = serde_json::json!({
            "clientInfo": {
                "name": "dot-code-client",
                "version": env!("CARGO_PKG_VERSION"),
            },
            "capabilities": { "experimentalApi": true }
        });
        if let Some(token) = &self.auth_token {
            params["token"] = serde_json::Value::String(token.clone());
        }
        let line = serde_json::json!({
            "jsonrpc": JSONRPC_VERSION,
            "id": 0,
            "method": RPC_METHOD_INITIALIZE,
            "params": params,
        })
        .to_string();
        self.write_line(&line)?;
        loop {
            let line = self.read_line()?;
            let value: serde_json::Value = serde_json::from_str(line.trim_end())
                .map_err(|error| format!("invalid initialize response: {error}"))?;
            if value.get("method").is_some() {
                if let Ok(Some(envelope)) = rpc::parse_event(line.trim_end()) {
                    self.incoming.push_back(envelope);
                }
                continue;
            }
            if let Some(error) = value.get("error") {
                if error.get("code").and_then(serde_json::Value::as_i64)
                    == Some(RPC_METHOD_NOT_FOUND)
                {
                    // Legacy daemon: keep speaking `host.request` without the
                    // handshake.
                    return Ok(());
                }
                return Err(format!("daemon rejected initialize: {error}"));
            }
            break;
        }
        let initialized = serde_json::json!({
            "jsonrpc": JSONRPC_VERSION,
            "method": RPC_METHOD_INITIALIZED,
        })
        .to_string();
        self.write_line(&initialized)?;
        Ok(())
    }

    /// Send a request and wait for its response. Any event notifications
    /// arriving before the response are buffered for `next_event*`.
    pub fn request(&mut self, request: HostRequest) -> Result<HostResponse, JsonRpcError> {
        let id = self.next_id;
        self.next_id += 1;
        let line = JsonRpcRequest::new(id, RPC_METHOD_REQUEST, request)
            .map(|request| serde_json::to_string(&request).unwrap_or_default())
            .unwrap_or_default();
        self.write_line(&line).map_err(internal_error)?;
        loop {
            let line = self.read_line().map_err(internal_error)?;
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(line.trim_end())
                && value.get("method").is_some()
            {
                if let Ok(Some(envelope)) = rpc::parse_event(line.trim_end()) {
                    self.incoming.push_back(envelope);
                }
                continue;
            }
            match rpc::parse_response(&line) {
                Ok(ok) => return ok,
                Err(error) => {
                    return Err(JsonRpcError {
                        code: crate::app::protocol::RPC_INTERNAL_ERROR,
                        message: error,
                        data: None,
                    });
                }
            }
        }
    }

    /// Attach to a session and return its snapshot + replay; subsequent events
    /// arrive via `next_event_for` / `next_event`.
    pub fn attach(&mut self, request: AttachRequest) -> Result<AttachResponse, JsonRpcError> {
        match self.request(HostRequest::Attach(request))? {
            HostResponse::Attached { attach } => Ok(attach),
            other => Err(internal_error(format!(
                "unexpected attach response: {other:?}"
            ))),
        }
    }

    /// Detach from a session (its events stay buffered if already received).
    pub fn detach(&mut self, session_id: &str) -> Result<(), JsonRpcError> {
        self.request(HostRequest::Detach {
            session_id: session_id.to_string(),
        })
        .map(|_| ())
    }

    /// Next event for any attached session, waiting up to `timeout` (blocking
    /// when `None`).
    pub fn next_event(
        &mut self,
        timeout: Option<Duration>,
    ) -> Result<Option<EventEnvelope>, String> {
        if let Some(event) = self.incoming.pop_front() {
            return Ok(Some(event));
        }
        self.wait_for_event(None, timeout)
    }

    /// Next event for a specific session. Events for other sessions stay
    /// buffered in arrival order.
    pub fn next_event_for(
        &mut self,
        session_id: &str,
        timeout: Option<Duration>,
    ) -> Result<Option<EventEnvelope>, String> {
        if let Some(position) = self
            .incoming
            .iter()
            .position(|envelope| envelope.session_id == session_id)
        {
            return Ok(self.incoming.remove(position));
        }
        self.wait_for_event(Some(session_id), timeout)
    }

    /// Max cursor seen for a session among buffered events (if any).
    pub fn buffered_cursor(&self, session_id: &str) -> Option<u64> {
        self.incoming
            .iter()
            .filter(|envelope| envelope.session_id == session_id)
            .map(|envelope| envelope.seq)
            .max()
    }

    /// Take all buffered events (for every session).
    pub fn take_events(&mut self) -> Vec<EventEnvelope> {
        self.incoming.drain(..).collect()
    }

    /// Take buffered events for one session, preserving other sessions' events.
    pub fn take_events_for(&mut self, session_id: &str) -> Vec<EventEnvelope> {
        let mut kept = VecDeque::new();
        let mut taken = Vec::new();
        while let Some(envelope) = self.incoming.pop_front() {
            if envelope.session_id == session_id {
                taken.push(envelope);
            } else {
                kept.push_back(envelope);
            }
        }
        self.incoming = kept;
        taken
    }

    /// Non-blocking read of any lines the daemon has already sent, buffering
    /// event notifications and discarding responses (only call this when no
    /// request is outstanding, or responses will be lost).
    pub fn drain_available(&mut self) -> Vec<EventEnvelope> {
        let mut lines = Vec::new();
        if self
            .reader
            .get_ref()
            .set_read_timeout(Some(Duration::from_millis(1)))
            .is_ok()
        {
            loop {
                let mut line = String::new();
                match self.reader.read_line(&mut line) {
                    Ok(0) => break,
                    Ok(_) => lines.push(line),
                    Err(_) => break,
                }
            }
            let _ = self.reader.get_ref().set_read_timeout(None);
        }
        for line in lines {
            if let Ok(Some(envelope)) = rpc::parse_event(line.trim_end()) {
                self.incoming.push_back(envelope);
            }
        }
        self.take_events()
    }

    /// Ask the daemon to stop (best effort).
    pub fn shutdown(&mut self) -> Result<(), String> {
        match self.request(HostRequest::Shutdown) {
            Ok(_) => Ok(()),
            Err(error) => Err(error.message),
        }
    }

    fn wait_for_event(
        &mut self,
        session_filter: Option<&str>,
        timeout: Option<Duration>,
    ) -> Result<Option<EventEnvelope>, String> {
        let matches = |envelope: &EventEnvelope| {
            session_filter.is_none_or(|session_id| envelope.session_id == session_id)
        };
        let deadline = timeout.map(|timeout| Instant::now() + timeout);
        loop {
            if let Some(position) = self.incoming.iter().position(|envelope| matches(envelope)) {
                return Ok(self.incoming.remove(position));
            }
            let remaining = match deadline {
                Some(deadline) => {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        return Ok(None);
                    }
                    Some(remaining)
                }
                None => None,
            };
            self.reader
                .get_ref()
                .set_read_timeout(remaining)
                .map_err(|error| format!("cannot set read timeout: {error}"))?;
            let mut line = String::new();
            let outcome = self.reader.read_line(&mut line);
            let _ = self.reader.get_ref().set_read_timeout(None);
            match outcome {
                Ok(0) => return Err("daemon closed the connection".to_string()),
                Ok(_) => {
                    if let Ok(Some(envelope)) = rpc::parse_event(line.trim_end()) {
                        self.incoming.push_back(envelope);
                    }
                }
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        || error.kind() == std::io::ErrorKind::TimedOut =>
                {
                    return Ok(None);
                }
                Err(error) => return Err(format!("read failed: {error}")),
            }
        }
    }

    fn write_line(&mut self, line: &str) -> Result<(), String> {
        self.writer
            .write_all(line.as_bytes())
            .and_then(|()| self.writer.write_all(b"\n"))
            .and_then(|()| self.writer.flush())
            .map_err(|error| format!("write failed: {error}"))
    }

    fn read_line(&mut self) -> Result<String, String> {
        let mut line = String::new();
        self.reader
            .read_line(&mut line)
            .map_err(|error| format!("read failed: {error}"))?;
        if line.is_empty() {
            return Err("daemon closed the connection".to_string());
        }
        Ok(line)
    }
}

/// Exclusive lifecycle lock so concurrent start/stop/restart calls from
/// different processes are serialized instead of racing on the spawn/stop
/// windows.
struct LifecycleGuard {
    file: std::fs::File,
}

impl Drop for LifecycleGuard {
    fn drop(&mut self) {
        let _ = fs2::FileExt::unlock(&self.file);
    }
}

fn lifecycle_lock(home: &Home) -> Result<LifecycleGuard, String> {
    ensure_run_dir(home)?;
    let path = crate::server::daemon::lifecycle_lock_path(home);
    let file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .open(&path)
        .map_err(|error| format!("cannot open daemon lifecycle lock: {error}"))?;
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match file.try_lock_exclusive() {
            Ok(()) => return Ok(LifecycleGuard { file }),
            Err(_) if Instant::now() >= deadline => {
                return Err("timed out waiting for daemon lifecycle lock".to_string());
            }
            Err(_) => std::thread::sleep(Duration::from_millis(25)),
        }
    }
}

/// Spawn a detached daemon for `home` and wait until it accepts connections.
pub fn spawn_daemon(home: &Home, extra_dirs: &[std::path::PathBuf]) -> Result<(), String> {
    let _guard = lifecycle_lock(home)?;
    spawn_daemon_locked(home, extra_dirs)
}

fn spawn_daemon_locked(home: &Home, extra_dirs: &[std::path::PathBuf]) -> Result<(), String> {
    ensure_run_dir(home)?;
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut last_spawn: Option<Instant> = None;
    loop {
        match Client::connect(home) {
            Ok(client) => {
                drop(client);
                return Ok(());
            }
            Err(error) => {
                if Instant::now() >= deadline {
                    return Err(format!("daemon did not become ready: {error}"));
                }
            }
        }
        // A daemon that is still shutting down can reject an immediate
        // replacement (single-instance lock); retry spawning until the socket
        // answers instead of waiting out the whole timeout on a dead child.
        if last_spawn.map_or(true, |at| at.elapsed() >= Duration::from_millis(300)) {
            let exe = Client::resolve_daemon_exe()?;
            let mut command = Command::new(exe);
            command.arg("daemon");
            for dir in extra_dirs {
                command.arg("--code-modes-dir").arg(dir);
            }
            command
                .env("DOT_CODE_HOME", home.root())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            // Detach from the launching terminal so the daemon outlives the client.
            #[cfg(unix)]
            unsafe {
                use std::os::unix::process::CommandExt as _;
                command.pre_exec(|| {
                    if libc::setsid() == -1 {
                        return Err(std::io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
            command
                .spawn()
                .map_err(|error| format!("cannot spawn daemon: {error}"))?;
            last_spawn = Some(Instant::now());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Start a daemon for `home` if one is not already running and wait until it
/// accepts connections.
pub fn start_daemon(home: &Home, extra_dirs: &[std::path::PathBuf]) -> Result<(), String> {
    spawn_daemon(home, extra_dirs)
}

/// Ask a running daemon to stop and wait for it to release its lock.
/// Returns whether a daemon was running.
pub fn stop_daemon(home: &Home, timeout: Duration) -> Result<bool, String> {
    let _guard = lifecycle_lock(home)?;
    stop_daemon_locked(home, timeout)
}

fn stop_daemon_locked(home: &Home, timeout: Duration) -> Result<bool, String> {
    let running = match Client::connect(home) {
        Ok(mut client) => {
            let _ = client.shutdown();
            true
        }
        Err(_) => false,
    };
    crate::server::daemon::wait_stopped(home, timeout)?;
    Ok(running)
}

/// Stop the running daemon (if any) and start a fresh one from this binary.
pub fn restart_daemon(home: &Home, extra_dirs: &[std::path::PathBuf]) -> Result<(), String> {
    let _guard = lifecycle_lock(home)?;
    let _ = stop_daemon_locked(home, Duration::from_secs(5))?;
    spawn_daemon_locked(home, extra_dirs)
}

fn internal_error(message: String) -> JsonRpcError {
    JsonRpcError {
        code: crate::app::protocol::RPC_INTERNAL_ERROR,
        message,
        data: None,
    }
}

//! Blocking local daemon client (Unix domain socket + JSON-RPC lines).
use crate::app::host::{HostRequest, HostResponse};
use crate::app::protocol::{
    AttachRequest, AttachResponse, EventEnvelope, JsonRpcError, JsonRpcRequest, RPC_METHOD_REQUEST,
};
use crate::host::Home;
use crate::server::daemon::{ensure_run_dir, socket_path};
use crate::server::rpc;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Connected client to the local session daemon.
pub struct Client {
    writer: UnixStream,
    reader: BufReader<UnixStream>,
    next_id: u64,
    pending: VecDeque<EventEnvelope>,
}

impl Client {
    /// Connect to an already-running daemon for this home.
    pub fn connect(home: &Home) -> Result<Self, String> {
        Self::connect_socket(&socket_path(home))
    }

    /// Connect to an existing daemon or auto-spawn `dot-code daemon` and wait
    /// for its socket. The daemon executable is resolved via
    /// `DOT_CODE_DAEMON_BIN`, a sibling `dot-code` binary, the current
    /// executable, or `PATH`.
    pub fn connect_or_spawn(home: &Home) -> Result<Self, String> {
        if let Ok(client) = Self::connect(home) {
            return Ok(client);
        }
        ensure_run_dir(home)?;
        let exe = Self::resolve_daemon_exe()?;
        let mut command = Command::new(exe);
        command
            .arg("daemon")
            .env("DOT_CODE_HOME", home.root())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // Detach from the launching terminal so the daemon outlives the client.
        unsafe {
            use std::os::unix::process::CommandExt as _;
            command.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = command
            .spawn()
            .map_err(|error| format!("cannot spawn daemon: {error}"))?;
        // Drop the child handle; the daemon is detached and owns its own lock.
        drop(child);
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            match Self::connect(home) {
                Ok(client) => return Ok(client),
                Err(error) => {
                    if Instant::now() >= deadline {
                        return Err(format!("daemon did not become ready: {error}"));
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    }

    /// Resolve the `dot-code` executable used to auto-spawn a daemon.
    /// Preference order: explicit env override, sibling of the current exe,
    /// the current exe itself when it is the CLI binary, then `PATH`.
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

    fn connect_socket(path: &Path) -> Result<Self, String> {
        let stream = UnixStream::connect(path)
            .map_err(|error| format!("cannot connect to {}: {error}", path.display()))?;
        let writer = stream
            .try_clone()
            .map_err(|error| format!("cannot clone socket: {error}"))?;
        Ok(Self {
            writer,
            reader: BufReader::new(stream),
            next_id: 1,
            pending: VecDeque::new(),
        })
    }

    /// Send a request and wait for its response. Any event notifications
    /// arriving before the response are queued for `next_event`/`take_events`.
    pub fn request(&mut self, request: HostRequest) -> Result<HostResponse, JsonRpcError> {
        let id = self.next_id;
        self.next_id += 1;
        let line = JsonRpcRequest::new(id, RPC_METHOD_REQUEST, request)
            .map(|request| serde_json::to_string(&request).unwrap_or_default())
            .unwrap_or_default();
        self.write_line(&line).map_err(|message| JsonRpcError {
            code: crate::app::protocol::RPC_INTERNAL_ERROR,
            message,
            data: None,
        })?;
        loop {
            let line = self.read_line().map_err(|message| JsonRpcError {
                code: crate::app::protocol::RPC_INTERNAL_ERROR,
                message,
                data: None,
            })?;
            if let Ok(Some(envelope)) = rpc::parse_event(&line) {
                self.pending.push_back(envelope);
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
    /// arrive via `next_event`.
    pub fn attach(&mut self, request: AttachRequest) -> Result<AttachResponse, JsonRpcError> {
        match self.request(HostRequest::Attach(request))? {
            HostResponse::Attached { attach } => Ok(attach),
            other => Err(JsonRpcError {
                code: crate::app::protocol::RPC_INTERNAL_ERROR,
                message: format!("unexpected attach response: {other:?}"),
                data: None,
            }),
        }
    }

    /// Next queued or incoming event, waiting up to `timeout` (blocking when
    /// `None`).
    pub fn next_event(
        &mut self,
        timeout: Option<Duration>,
    ) -> Result<Option<EventEnvelope>, String> {
        if let Some(event) = self.pending.pop_front() {
            return Ok(Some(event));
        }
        self.reader
            .get_ref()
            .set_read_timeout(timeout)
            .map_err(|error| format!("cannot set read timeout: {error}"))?;
        let deadline = timeout.map(|timeout| Instant::now() + timeout);
        let result = loop {
            let mut line = String::new();
            match self.reader.read_line(&mut line) {
                Ok(0) => break Ok(None),
                Ok(_) => {
                    if let Ok(Some(envelope)) = rpc::parse_event(line.trim_end()) {
                        break Ok(Some(envelope));
                    }
                    // Ignore unrelated response lines.
                }
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        || error.kind() == std::io::ErrorKind::TimedOut =>
                {
                    break Ok(None);
                }
                Err(error) => break Err(format!("read failed: {error}")),
            }
            if let Some(deadline) = deadline
                && Instant::now() >= deadline
            {
                break Ok(None);
            }
        };
        let _ = self.reader.get_ref().set_read_timeout(None);
        result
    }

    /// Drain events already buffered by earlier requests.
    pub fn take_events(&mut self) -> Vec<EventEnvelope> {
        self.pending.drain(..).collect()
    }

    /// Ask the daemon to stop (best effort).
    pub fn shutdown(&mut self) -> Result<(), String> {
        match self.request(HostRequest::Shutdown) {
            Ok(_) => Ok(()),
            Err(error) => Err(error.message),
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

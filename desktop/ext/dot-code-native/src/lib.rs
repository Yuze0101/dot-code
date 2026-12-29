//! Dot Code desktop transport.
//!
//! A small JSON-RPC 2.0 client for the local dot-code daemon
//! (`$DOT_CODE_HOME/run/dot-code.sock`). This crate is deliberately transport
//! only: it mirrors `src/app/protocol.rs` / `src/server/rpc.rs` and keeps the
//! desktop build free of the CLI crate's heavy dependencies (v8, duckdb).
//!
//! Connections:
//! - `requests`: one blocking connection for commands. It never attaches, so
//!   it is never registered as an event subscriber.
//! - `events`: one blocking connection subscribed to the active session with
//!   `writer: false`. Switching sessions detaches the previous one first so
//!   the daemon does not fan out events the UI cannot consume.

use nsh_core::prelude::*;

#[native_module("dot-code-native")]
fn native(registry: &mut Registry) {
    registry.class::<daemon::Daemon>();
}

#[cfg(unix)]
mod daemon {
    use super::*;
    use serde_json::{Value, json};
    use std::collections::VecDeque;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::io::AsRawFd;
    use std::os::unix::net::UnixStream;
    use std::os::unix::process::CommandExt as _;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    const EVENT_BATCH_LIMIT: usize = 200;
    const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

    /// Whether the socket has bytes ready without blocking. Used by the
    /// zero-timeout drain path so an idle event connection does not pay a
    /// 1ms read-timeout wakeup per batch.
    fn has_input(stream: &UnixStream) -> bool {
        let mut pfd = libc::pollfd {
            fd: stream.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let ready = unsafe { libc::poll(&mut pfd, 1, 0) };
        ready > 0 && (pfd.revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR)) != 0
    }

    struct Conn {
        writer: UnixStream,
        reader: BufReader<UnixStream>,
        next_id: u64,
        incoming: VecDeque<Value>,
    }

    impl Conn {
        fn from_stream(stream: UnixStream) -> Result<Self, String> {
            let writer = stream
                .try_clone()
                .map_err(|error| format!("cannot clone socket: {error}"))?;
            Ok(Self {
                writer,
                reader: BufReader::new(stream),
                next_id: 1,
                incoming: VecDeque::new(),
            })
        }

        fn write_line(&mut self, line: &str) -> Result<(), String> {
            let mut frame = Vec::with_capacity(line.len() + 1);
            frame.extend_from_slice(line.as_bytes());
            frame.push(b'\n');
            self.writer
                .write_all(&frame)
                .map_err(|error| format!("daemon write failed: {error}"))
        }

        fn read_line(&mut self) -> Result<String, String> {
            let mut line = String::new();
            let read = self
                .reader
                .read_line(&mut line)
                .map_err(|error| format!("daemon read failed: {error}"))?;
            if read == 0 {
                return Err("daemon closed the connection".to_string());
            }
            Ok(line)
        }

        /// Sends one `HostRequest` and resolves its `HostResponse` result.
        /// Session event notifications arriving before the response are
        /// buffered in `incoming`.
        fn request(&mut self, params: Value) -> Result<Value, String> {
            let id = self.next_id;
            self.next_id += 1;
            let line = json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "host.request",
                "params": params,
            })
            .to_string();
            self.write_line(&line)?;
            loop {
                let line = self.read_line()?;
                let value: Value = serde_json::from_str(line.trim_end())
                    .map_err(|error| format!("invalid daemon response: {error}"))?;
                if value.get("method").and_then(Value::as_str) == Some("session/event") {
                    if let Some(event) = value.get("params") {
                        self.incoming.push_back(event.clone());
                    }
                    continue;
                }
                if value.get("id").and_then(Value::as_u64) == Some(id) {
                    if let Some(error) = value.get("error") {
                        let code = error.get("code").and_then(Value::as_i64).unwrap_or(-32603);
                        let message = error
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("daemon error");
                        return Err(format!("daemon error {code}: {message}"));
                    }
                    return Ok(value.get("result").cloned().unwrap_or(Value::Null));
                }
            }
        }

        /// Next buffered or live session event, waiting up to `timeout`.
        fn next_event(&mut self, timeout: Option<Duration>) -> Result<Option<Value>, String> {
            if let Some(value) = self.incoming.pop_front() {
                return Ok(Some(value));
            }
            if timeout.is_some_and(|timeout| timeout.is_zero()) {
                loop {
                    if let Some(value) = self.incoming.pop_front() {
                        return Ok(Some(value));
                    }
                    if !has_input(self.reader.get_ref()) {
                        return Ok(None);
                    }
                    let line = self.read_line()?;
                    if let Ok(value) = serde_json::from_str::<Value>(line.trim_end()) {
                        if value.get("method").and_then(Value::as_str) == Some("session/event") {
                            if let Some(params) = value.get("params") {
                                return Ok(Some(params.clone()));
                            }
                        }
                    }
                }
            }
            let deadline = timeout.map(|timeout| Instant::now() + timeout);
            loop {
                let wait = match deadline {
                    Some(deadline) => {
                        let remaining = deadline.saturating_duration_since(Instant::now());
                        if remaining.is_zero() {
                            Duration::from_millis(1)
                        } else {
                            remaining
                        }
                    }
                    None => Duration::from_secs(3600),
                };
                self.reader
                    .get_ref()
                    .set_read_timeout(Some(wait))
                    .map_err(|error| format!("cannot set daemon read timeout: {error}"))?;
                let mut line = String::new();
                let outcome = self.reader.read_line(&mut line);
                let _ = self.reader.get_ref().set_read_timeout(None);
                match outcome {
                    Ok(0) => return Err("daemon closed the connection".to_string()),
                    Ok(_) => {
                        if let Ok(value) = serde_json::from_str::<Value>(line.trim_end()) {
                            if value.get("method").and_then(Value::as_str) == Some("session/event") {
                                if let Some(params) = value.get("params") {
                                    return Ok(Some(params.clone()));
                                }
                            }
                        }
                    }
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            || error.kind() == std::io::ErrorKind::TimedOut =>
                    {
                        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                            return Ok(None);
                        }
                    }
                    Err(error) => return Err(format!("daemon read failed: {error}")),
                }
            }
        }
    }

    struct EventState {
        conn: Conn,
        attached: Option<String>,
    }

    struct Inner {
        home: PathBuf,
        requests: Mutex<Conn>,
        events: Mutex<EventState>,
    }

    impl Inner {
        fn request(&self, params: Value) -> Result<Value, String> {
            let mut conn = self
                .requests
                .lock()
                .map_err(|_| "request connection lock poisoned".to_string())?;
            conn.request(params)
        }

        /// Subscribe the event connection to one session, detaching the
        /// previous active session first.
        fn attach(&self, session_id: &str) -> Result<Value, String> {
            let mut events = self
                .events
                .lock()
                .map_err(|_| "event connection lock poisoned".to_string())?;
            if let Some(previous) = events.attached.clone() {
                if previous != session_id {
                    let _ = events.conn.request(json!({
                        "method": "detach",
                        "session_id": previous,
                    }));
                    events.attached = None;
                }
            }
            let response = events.conn.request(json!({
                "method": "attach",
                "session_id": session_id,
                "cursor": null,
                "writer": false,
            }))?;
            let attach = response.get("attach").cloned().unwrap_or(Value::Null);
            if let Some(replayed) = attach.get("replayed").and_then(Value::as_array) {
                // Replayed events belong before any live notification that
                // arrived while the attach response was in flight.
                for item in replayed.iter().rev() {
                    events.conn.incoming.push_front(item.clone());
                }
            }
            events.attached = Some(session_id.to_string());
            Ok(attach)
        }

        /// Release the event connection's active session subscription.
        fn detach(&self) -> Result<(), String> {
            let mut events = self
                .events
                .lock()
                .map_err(|_| "event connection lock poisoned".to_string())?;
            if let Some(previous) = events.attached.take() {
                let _ = events.conn.request(json!({
                    "method": "detach",
                    "session_id": previous,
                }));
            }
            Ok(())
        }

        fn drain_events(&self, timeout_ms: u64) -> Result<Vec<Value>, String> {
            let mut events = self
                .events
                .lock()
                .map_err(|_| "event connection lock poisoned".to_string())?;
            let mut out = Vec::new();
            if let Some(event) = events.conn.next_event(Some(Duration::from_millis(timeout_ms)))? {
                out.push(event);
            }
            while out.len() < EVENT_BATCH_LIMIT {
                match events.conn.next_event(Some(Duration::from_millis(0)))? {
                    Some(event) => out.push(event),
                    None => break,
                }
            }
            Ok(out)
        }
    }

    fn home_dir() -> Result<PathBuf, String> {
        if let Some(value) = std::env::var_os("DOT_CODE_HOME").filter(|value| !value.is_empty()) {
            return Ok(PathBuf::from(value));
        }
        let base = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .ok_or_else(|| "cannot determine home directory; set DOT_CODE_HOME".to_string())?;
        Ok(PathBuf::from(base).join(".dot-code"))
    }

    fn resolve_daemon_exe() -> Result<PathBuf, String> {
        if let Some(path) =
            std::env::var_os("DOT_CODE_DAEMON_BIN").filter(|value| !value.is_empty())
        {
            return Ok(PathBuf::from(path));
        }
        if let Ok(current) = std::env::current_exe() {
            if let Some(parent) = current.parent() {
                let sibling = parent.join("dot-code");
                if sibling.is_file() {
                    return Ok(sibling);
                }
            }
            // Development fallback: the desktop host lives under
            // `desktop/.nsh/rust/target/debug`; the repo's CLI binary is a few
            // ancestors up under `target/{debug,release}` or `dist`.
            for ancestor in current.ancestors().skip(1).take(10) {
                for relative in ["target/debug/dot-code", "target/release/dot-code", "dist/dot-code"] {
                    let candidate = ancestor.join(relative);
                    if candidate.is_file() {
                        return Ok(candidate);
                    }
                }
            }
        }
        if let Some(paths) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&paths) {
                let candidate = dir.join("dot-code");
                if candidate.is_file() {
                    return Ok(candidate);
                }
            }
        }
        Ok(PathBuf::from("dot-code"))
    }

    fn spawn_daemon(home: &Path) -> Result<(), String> {
        let exe = resolve_daemon_exe()?;
        let mut command = Command::new(&exe);
        command
            .arg("daemon")
            .env("DOT_CODE_HOME", home)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command.process_group(0);
        command.spawn().map(|_| ()).map_err(|error| {
            format!(
                "cannot spawn daemon {}: {error}; set DOT_CODE_DAEMON_BIN to the dot-code binary",
                exe.display()
            )
        })
    }

    fn connect_conn(home: &Path) -> Result<Conn, String> {
        let socket = home.join("run").join("dot-code.sock");
        if let Ok(stream) = UnixStream::connect(&socket) {
            return Conn::from_stream(stream);
        }
        let deadline = Instant::now() + CONNECT_TIMEOUT;
        let mut last_spawn: Option<Instant> = None;
        let mut last_error = String::new();
        loop {
            // Retry spawning while an old daemon releases the single-instance
            // lock; a replacement spawned too early exits and needs another try.
            if last_spawn.map_or(true, |at| at.elapsed() >= Duration::from_millis(300)) {
                spawn_daemon(home)?;
                last_spawn = Some(Instant::now());
            }
            match UnixStream::connect(&socket) {
                Ok(stream) => return Conn::from_stream(stream),
                Err(error) => last_error = error.to_string(),
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "daemon did not become ready at {}: {last_error}",
                    socket.display()
                ));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn connect_inner() -> Result<Inner, String> {
        let home = home_dir()?;
        std::fs::create_dir_all(home.join("sessions"))
            .map_err(|error| format!("cannot create {}: {error}", home.display()))?;
        let requests = connect_conn(&home)?;
        let events = connect_conn(&home)?;
        Ok(Inner {
            home,
            requests: Mutex::new(requests),
            events: Mutex::new(EventState {
                conn: events,
                attached: None,
            }),
        })
    }

    /// A connection to the local dot-code daemon, used by the desktop UI.
    #[class]
    pub struct Daemon {
        inner: Option<Arc<Inner>>,
    }

    fn inner_of(this: &Instance<Daemon>) -> Result<Arc<Inner>, String> {
        this.with(|daemon| daemon.inner.clone())
            .ok_or_else(|| "not connected to the dot-code daemon".to_string())
    }

    #[class]
    impl Daemon {
        /// Creates a disconnected daemon client; call `connect()` next.
        pub fn new() -> Self {
            Daemon { inner: None }
        }

        /// The current working directory of the desktop process (the default
        /// workspace for a new session).
        pub fn working_dir(&self) -> String {
            std::env::current_dir()
                .map(|path| path.display().to_string())
                .unwrap_or_default()
        }

        /// Resolves after `ms` milliseconds (retry/backoff helper).
        pub async fn pause(ms: f64) {
            let ms = ms.max(0.0) as u64;
            let _ = blocking(move || std::thread::sleep(Duration::from_millis(ms))).await;
        }

        /// Connects to the local daemon (auto-spawning one when needed) and
        /// resolves with the dot-code home directory path.
        pub async fn connect(this: Instance<Daemon>) -> Result<String, String> {
            let inner = blocking(connect_inner)
                .await
                .map_err(|error| error.to_string())??;
            let home = inner.home.display().to_string();
            this.with_mut(|daemon| {
                daemon.inner = Some(Arc::new(inner));
            });
            Ok(home)
        }

        /// Sends a raw `HostRequest` JSON object; resolves with the
        /// `HostResponse` JSON.
        pub async fn request(
            this: Instance<Daemon>,
            request_json: String,
        ) -> Result<String, String> {
            let inner = inner_of(&this)?;
            blocking(move || {
                let params: Value = serde_json::from_str(&request_json)
                    .map_err(|error| format!("invalid request json: {error}"))?;
                inner.request(params).map(|value| value.to_string())
            })
            .await
            .map_err(|error| error.to_string())?
        }

        /// Lists saved sessions; resolves with a JSON array of `SessionMeta`.
        pub async fn list_sessions(this: Instance<Daemon>) -> Result<String, String> {
            let inner = inner_of(&this)?;
            blocking(move || {
                let response = inner.request(json!({ "method": "list_sessions" }))?;
                Ok(response
                    .get("sessions")
                    .cloned()
                    .unwrap_or_else(|| Value::Array(Vec::new()))
                    .to_string())
            })
            .await
            .map_err(|error| error.to_string())?
        }

        /// Reuses an empty session for `cwd` or creates one; resolves with the
        /// session snapshot JSON.
        pub async fn open_or_create(
            this: Instance<Daemon>,
            cwd: String,
            title: Option<String>,
        ) -> Result<String, String> {
            let inner = inner_of(&this)?;
            blocking(move || {
                let mut request = json!({
                    "method": "open_or_create_session",
                    "cwd": cwd,
                });
                if let Some(title) = title {
                    request["title"] = Value::String(title);
                }
                let response = inner.request(request)?;
                Ok(response
                    .get("snapshot")
                    .cloned()
                    .unwrap_or(Value::Null)
                    .to_string())
            })
            .await
            .map_err(|error| error.to_string())?
        }

        /// Subscribes the event connection to `session_id` (read-only) and
        /// resolves with the `AttachResponse` JSON (snapshot + cursor + replay).
        pub async fn attach(this: Instance<Daemon>, session_id: String) -> Result<String, String> {
            let inner = inner_of(&this)?;
            blocking(move || inner.attach(&session_id).map(|value| value.to_string()))
                .await
                .map_err(|error| error.to_string())?
        }

        /// Releases the event connection's active session subscription.
        pub async fn detach(this: Instance<Daemon>) -> Result<(), String> {
            let inner = inner_of(&this)?;
            blocking(move || inner.detach())
                .await
                .map_err(|error| error.to_string())?
        }

        /// Submits a user turn; resolves with the `TurnSubmitted` response JSON.
        pub async fn submit(
            this: Instance<Daemon>,
            session_id: String,
            text: String,
            images_json: Option<String>,
        ) -> Result<String, String> {
            let inner = inner_of(&this)?;
            blocking(move || {
                let images: Value = match images_json {
                    Some(json) => serde_json::from_str(&json)
                        .map_err(|error| format!("invalid images json: {error}"))?,
                    None => Value::Array(Vec::new()),
                };
                inner
                    .request(json!({
                        "method": "submit_turn",
                        "session_id": session_id,
                        "text": text,
                        "images": images,
                    }))
                    .map(|value| value.to_string())
            })
            .await
            .map_err(|error| error.to_string())?
        }

        /// Queues a follow-up message while a turn is running.
        pub async fn queue_message(
            this: Instance<Daemon>,
            session_id: String,
            text: String,
            images_json: Option<String>,
        ) -> Result<String, String> {
            let inner = inner_of(&this)?;
            blocking(move || {
                let images: Value = match images_json {
                    Some(json) => serde_json::from_str(&json)
                        .map_err(|error| format!("invalid images json: {error}"))?,
                    None => Value::Array(Vec::new()),
                };
                inner
                    .request(json!({
                        "method": "queue_message",
                        "session_id": session_id,
                        "text": text,
                        "images": images,
                    }))
                    .map(|value| value.to_string())
            })
            .await
            .map_err(|error| error.to_string())?
        }

        /// Cancels the running turn.
        pub async fn cancel_turn(
            this: Instance<Daemon>,
            session_id: String,
        ) -> Result<String, String> {
            let inner = inner_of(&this)?;
            blocking(move || {
                inner
                    .request(json!({
                        "method": "cancel_turn",
                        "session_id": session_id,
                    }))
                    .map(|value| value.to_string())
            })
            .await
            .map_err(|error| error.to_string())?
        }

        /// Lists the model catalog; resolves with a JSON array of `ModelInfo`.
        pub async fn list_models(this: Instance<Daemon>) -> Result<String, String> {
            let inner = inner_of(&this)?;
            blocking(move || {
                let response = inner.request(json!({ "method": "list_models" }))?;
                Ok(response
                    .get("models")
                    .cloned()
                    .unwrap_or_else(|| Value::Array(Vec::new()))
                    .to_string())
            })
            .await
            .map_err(|error| error.to_string())?
        }

        /// Sets (or clears) the session model; resolves with the new snapshot.
        pub async fn set_model(
            this: Instance<Daemon>,
            session_id: String,
            model: Option<String>,
        ) -> Result<String, String> {
            let inner = inner_of(&this)?;
            blocking(move || {
                let mut request = json!({
                    "method": "set_model",
                    "session_id": session_id,
                });
                if let Some(model) = model {
                    request["model"] = Value::String(model);
                }
                let response = inner.request(request)?;
                Ok(response
                    .get("snapshot")
                    .cloned()
                    .unwrap_or(response)
                    .to_string())
            })
            .await
            .map_err(|error| error.to_string())?
        }

        /// Sets (or clears) the session reasoning effort; resolves with the
        /// new snapshot.
        pub async fn set_effort(
            this: Instance<Daemon>,
            session_id: String,
            effort: Option<String>,
        ) -> Result<String, String> {
            let inner = inner_of(&this)?;
            blocking(move || {
                let mut request = json!({
                    "method": "set_effort",
                    "session_id": session_id,
                });
                if let Some(effort) = effort {
                    request["effort"] = Value::String(effort);
                }
                let response = inner.request(request)?;
                Ok(response
                    .get("snapshot")
                    .cloned()
                    .unwrap_or(response)
                    .to_string())
            })
            .await
            .map_err(|error| error.to_string())?
        }

        /// Clears the session context; resolves with the new snapshot.
        pub async fn clear_context(
            this: Instance<Daemon>,
            session_id: String,
        ) -> Result<String, String> {
            let inner = inner_of(&this)?;
            blocking(move || {
                let response = inner.request(json!({
                    "method": "clear_context",
                    "session_id": session_id,
                }))?;
                Ok(response
                    .get("snapshot")
                    .cloned()
                    .unwrap_or(response)
                    .to_string())
            })
            .await
            .map_err(|error| error.to_string())?
        }

        /// Renames a session; resolves with the new snapshot.
        pub async fn rename(
            this: Instance<Daemon>,
            session_id: String,
            title: String,
        ) -> Result<String, String> {
            let inner = inner_of(&this)?;
            blocking(move || {
                let response = inner.request(json!({
                    "method": "rename",
                    "session_id": session_id,
                    "title": title,
                }))?;
                Ok(response
                    .get("snapshot")
                    .cloned()
                    .unwrap_or(response)
                    .to_string())
            })
            .await
            .map_err(|error| error.to_string())?
        }

        /// Waits up to `timeout_ms` for session events; resolves with a JSON
        /// array of `EventEnvelope` objects (empty on timeout).
        pub async fn events(this: Instance<Daemon>, timeout_ms: f64) -> Result<String, String> {
            let inner = inner_of(&this)?;
            let timeout_ms = timeout_ms.max(0.0) as u64;
            blocking(move || {
                let events = inner.drain_events(timeout_ms)?;
                Ok(serde_json::to_string(&events).unwrap_or_else(|_| "[]".to_string()))
            })
            .await
            .map_err(|error| error.to_string())?
        }
    }
}

#[cfg(not(unix))]
mod daemon {
    use super::*;

    /// A connection to the local dot-code daemon (Unix-only for now).
    #[class]
    pub struct Daemon;

    #[class]
    impl Daemon {
        /// Creates a disconnected daemon client.
        pub fn new() -> Self {
            Daemon
        }

        /// Not available on this platform yet.
        pub async fn connect(_this: Instance<Daemon>) -> Result<String, String> {
            Err("the dot-code daemon transport is Unix-only for now".to_string())
        }
    }
}

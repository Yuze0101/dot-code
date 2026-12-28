//! Rust side of the dot-code desktop UI: a small JSON-RPC client for the
//! local dot-code daemon (`$DOT_CODE_HOME/run/dot-code.sock`).
//!
//! Mirrors `src/app/protocol.rs` and `src/server/client.rs` on purpose: the
//! desktop build stays free of the CLI crate's heavy dependencies (v8, duckdb)
//! while speaking the exact same newline-delimited JSON-RPC 2.0 contract as
//! the TUI.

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
    use std::os::unix::net::UnixStream;
    use std::os::unix::process::CommandExt as _;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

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
            self.writer
                .write_all(line.as_bytes())
                .and_then(|()| self.writer.write_all(b"\n"))
                .and_then(|()| self.writer.flush())
                .map_err(|error| format!("write failed: {error}"))
        }

        fn read_line(&mut self) -> Result<String, String> {
            let mut line = String::new();
            let read = self
                .reader
                .read_line(&mut line)
                .map_err(|error| format!("read failed: {error}"))?;
            if read == 0 {
                return Err("daemon closed the connection".to_string());
            }
            Ok(line)
        }

        /// Sends one `HostRequest` (as JSON params) and returns its
        /// `HostResponse` result. Session events arriving before the response
        /// are buffered in `incoming`.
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
                let value: Value = match serde_json::from_str(line.trim_end()) {
                    Ok(value) => value,
                    Err(error) => return Err(format!("invalid response: {error}")),
                };
                if value.get("method").and_then(Value::as_str) == Some("session/event") {
                    if let Some(params) = value.get("params") {
                        self.incoming.push_back(params.clone());
                    }
                    continue;
                }
                if value.get("id").and_then(Value::as_u64) == Some(id) {
                    if let Some(error) = value.get("error") {
                        return Err(error
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("daemon error")
                            .to_string());
                    }
                    return Ok(value.get("result").cloned().unwrap_or(Value::Null));
                }
            }
        }

        /// Next session event, waiting up to `timeout` (blocking when `None`).
        fn next_event(&mut self, timeout: Option<Duration>) -> Result<Option<Value>, String> {
            if let Some(value) = self.incoming.pop_front() {
                return Ok(Some(value));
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
                    .map_err(|error| format!("cannot set read timeout: {error}"))?;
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
                    Err(error) => return Err(format!("read failed: {error}")),
                }
            }
        }
    }

    struct EventState {
        conn: Conn,
        attached: Vec<String>,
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

        fn attach(&self, session_id: &str) -> Result<Value, String> {
            let response = self.request(json!({
                "method": "attach",
                "session_id": session_id,
                "cursor": null,
                "writer": true,
            }))?;
            let cursor = response.pointer("/attach/cursor").and_then(Value::as_u64);
            let mut events = self
                .events
                .lock()
                .map_err(|_| "event connection lock poisoned".to_string())?;
            if !events.attached.iter().any(|id| id == session_id) {
                let attach = events.conn.request(json!({
                    "method": "attach",
                    "session_id": session_id,
                    "cursor": cursor,
                    "writer": false,
                }))?;
                if let Some(replayed) = attach.pointer("/attach/replayed").and_then(Value::as_array) {
                    for item in replayed.iter().rev() {
                        events.conn.incoming.push_front(item.clone());
                    }
                }
                events.attached.push(session_id.to_string());
            }
            Ok(response)
        }

        fn next_events(&self, timeout_ms: u64) -> Result<Vec<Value>, String> {
            let mut events = self
                .events
                .lock()
                .map_err(|_| "event connection lock poisoned".to_string())?;
            let mut out = Vec::new();
            if let Some(event) = events
                .conn
                .next_event(Some(Duration::from_millis(timeout_ms)))?
            {
                out.push(event);
            }
            loop {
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

    fn spawn_daemon(home: &Path) -> Result<(), String> {
        let exe = std::env::var_os("DOT_CODE_DAEMON_BIN")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("dot-code"));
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
        spawn_daemon(home)?;
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            match UnixStream::connect(&socket) {
                Ok(stream) => return Conn::from_stream(stream),
                Err(error) => {
                    if Instant::now() >= deadline {
                        return Err(format!(
                            "daemon did not become ready at {}: {error}",
                            socket.display()
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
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
                attached: Vec::new(),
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

        /// Resolves after `ms` milliseconds (used for retry backoff).
        pub async fn pause(ms: f64) {
            let ms = ms.max(0.0) as u64;
            let _ = blocking(move || std::thread::sleep(Duration::from_millis(ms))).await;
        }

        /// Connects to the local daemon (spawning one when needed); resolves
        /// with the dot-code home directory path.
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

        /// Opens an existing empty session for `cwd` or creates one; resolves
        /// with the session snapshot JSON.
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

        /// Attaches to a session: the request connection holds the writer
        /// lease and gets the snapshot + replay; the event connection follows
        /// live events from the returned cursor.
        pub async fn attach(this: Instance<Daemon>, session_id: String) -> Result<String, String> {
            let inner = inner_of(&this)?;
            blocking(move || inner.attach(&session_id).map(|value| value.to_string()))
                .await
                .map_err(|error| error.to_string())?
        }

        /// Submits a user turn.
        pub async fn submit(
            this: Instance<Daemon>,
            session_id: String,
            text: String,
        ) -> Result<String, String> {
            let inner = inner_of(&this)?;
            blocking(move || {
                inner
                    .request(json!({
                        "method": "submit_turn",
                        "session_id": session_id,
                        "text": text,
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

        /// Sets (or clears) the session model.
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
                inner.request(request).map(|value| value.to_string())
            })
            .await
            .map_err(|error| error.to_string())?
        }

        /// Queues a follow-up message while a turn is running.
        pub async fn queue_message(
            this: Instance<Daemon>,
            session_id: String,
            text: String,
        ) -> Result<String, String> {
            let inner = inner_of(&this)?;
            blocking(move || {
                inner
                    .request(json!({
                        "method": "queue_message",
                        "session_id": session_id,
                        "text": text,
                    }))
                    .map(|value| value.to_string())
            })
            .await
            .map_err(|error| error.to_string())?
        }

        /// Sets (or clears) the session reasoning effort.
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
                inner.request(request).map(|value| value.to_string())
            })
            .await
            .map_err(|error| error.to_string())?
        }

        /// Clears the session context.
        pub async fn clear_context(this: Instance<Daemon>, session_id: String) -> Result<String, String> {
            let inner = inner_of(&this)?;
            blocking(move || {
                inner
                    .request(json!({
                        "method": "clear_context",
                        "session_id": session_id,
                    }))
                    .map(|value| value.to_string())
            })
            .await
            .map_err(|error| error.to_string())?
        }

        /// Waits up to `timeout_ms` for session events; resolves with a JSON
        /// array of `EventEnvelope` objects (empty when the wait timed out).
        pub async fn events(this: Instance<Daemon>, timeout_ms: f64) -> Result<String, String> {
            let inner = inner_of(&this)?;
            let timeout_ms = timeout_ms.max(0.0) as u64;
            blocking(move || {
                let events = inner.next_events(timeout_ms)?;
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

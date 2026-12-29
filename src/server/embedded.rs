//! In-process embedded app-server.
//!
//! The embedded server owns a `SessionHost` on a dedicated thread and speaks
//! the exact same newline-delimited JSON-RPC protocol as the local daemon, so
//! frontends (TUI, CLI exec) always go through the server API even when no
//! daemon process is running. Multiple embedded clients can attach to the same
//! host; subscriptions, writer leases, idle unload and graceful shutdown behave
//! like the external daemon.
use crate::app::host::{HostRequest, HostResponse, SessionHost};
use crate::app::protocol::{
    AttachRequest, AttachResponse, EventEnvelope, JSONRPC_VERSION, JsonRpcError, JsonRpcRequest,
    RPC_INTERNAL_ERROR, RPC_METHOD_INITIALIZE, RPC_METHOD_INITIALIZED, RPC_METHOD_REQUEST,
};
use crate::host::{Config, Home};
use crate::server::AppServerClient;
use crate::server::rpc::{self, ConnectionState, SubscriberChange};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const TICK_INTERVAL: Duration = Duration::from_millis(100);
const SERVER_POLL: Duration = Duration::from_millis(20);
const SHUTDOWN_WAIT: Duration = Duration::from_secs(2);

enum ServerCommand {
    Connect {
        id: u64,
        event_tx: Sender<EventEnvelope>,
        reply: Sender<()>,
    },
    Request {
        id: u64,
        line: String,
        reply: Sender<Option<String>>,
    },
    Disconnect {
        id: u64,
    },
    Shutdown {
        reply: Sender<()>,
    },
}

struct EmbeddedConnection {
    state: ConnectionState,
    event_tx: Sender<EventEnvelope>,
    subscribers: HashMap<String, Receiver<EventEnvelope>>,
}

struct ServerCore {
    tx: Sender<ServerCommand>,
    join: Mutex<Option<JoinHandle<()>>>,
    next_id: AtomicU64,
}

impl Drop for ServerCore {
    fn drop(&mut self) {
        let (reply_tx, reply_rx) = mpsc::channel();
        if self
            .tx
            .send(ServerCommand::Shutdown { reply: reply_tx })
            .is_ok()
        {
            let _ = reply_rx.recv_timeout(SHUTDOWN_WAIT);
        }
        let join = self.join.lock().ok().and_then(|mut guard| guard.take());
        if let Some(join) = join {
            let _ = join.join();
        }
    }
}

/// Handle to a running in-process app-server. Dropping the last client and
/// every clone of this handle shuts the server thread down.
#[derive(Clone)]
pub struct EmbeddedServer {
    core: Arc<ServerCore>,
}

impl EmbeddedServer {
    /// Start an embedded server for `home`. It hosts sessions in-process and
    /// does not create a socket, pidfile or daemon lock.
    pub fn start(home: Home, config: Config, extra_dirs: Vec<PathBuf>) -> Self {
        let (tx, rx) = mpsc::channel();
        let join = thread::Builder::new()
            .name("dot-code-embedded-server".to_string())
            .spawn(move || server_loop(home, config, extra_dirs, rx))
            .expect("spawn embedded server thread");
        Self {
            core: Arc::new(ServerCore {
                tx,
                join: Mutex::new(Some(join)),
                next_id: AtomicU64::new(1),
            }),
        }
    }

    /// Open a new client connection to this embedded server.
    pub fn connect(&self) -> Result<EmbeddedClient, String> {
        EmbeddedClient::connect(self.core.clone())
    }
}

fn server_loop(home: Home, config: Config, extra_dirs: Vec<PathBuf>, rx: Receiver<ServerCommand>) {
    let mut host = SessionHost::new(home, config, extra_dirs);
    let mut connections: HashMap<u64, EmbeddedConnection> = HashMap::new();
    let mut last_tick = Instant::now();
    loop {
        let mut commands = Vec::new();
        match rx.recv_timeout(SERVER_POLL) {
            Ok(command) => commands.push(command),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        while let Ok(command) = rx.try_recv() {
            commands.push(command);
        }

        let mut stop = false;
        for command in commands {
            match command {
                ServerCommand::Connect {
                    id,
                    event_tx,
                    reply,
                } => {
                    connections.insert(
                        id,
                        EmbeddedConnection {
                            state: ConnectionState::default(),
                            event_tx,
                            subscribers: HashMap::new(),
                        },
                    );
                    let _ = reply.send(());
                }
                ServerCommand::Request { id, line, reply } => {
                    let Some(conn) = connections.get_mut(&id) else {
                        let _ = reply.send(Some(rpc::encode_response(
                            crate::app::protocol::JsonRpcResponse::error(
                                serde_json::Value::Null,
                                crate::app::protocol::RPC_NOT_INITIALIZED,
                                "not connected",
                            ),
                        )));
                        continue;
                    };
                    let client_id = format!("embedded-{id}");
                    let mut result = rpc::handle_line_with_state(
                        &mut host,
                        Some(&client_id),
                        &mut conn.state,
                        &line,
                    );
                    if let Some(change) = result.change.take() {
                        match change {
                            SubscriberChange::Attach { session_id, rx } => {
                                conn.subscribers.insert(session_id, rx);
                            }
                            SubscriberChange::Detach { session_id } => {
                                conn.subscribers.remove(&session_id);
                            }
                        }
                    }
                    let _ = reply.send(result.response);
                    if host.take_shutdown() {
                        stop = true;
                    }
                }
                ServerCommand::Disconnect { id } => {
                    if let Some(conn) = connections.remove(&id) {
                        let client_id = format!("embedded-{id}");
                        for session_id in conn.subscribers.keys() {
                            host.detach_session(session_id);
                        }
                        host.release_client(&client_id);
                    }
                }
                ServerCommand::Shutdown { reply } => {
                    let _ = reply.send(());
                    stop = true;
                }
            }
        }

        // Pump worker events every loop so streaming stays snappy, and refresh
        // jobs/peers + idle unload on the tick interval.
        host.drain_worker_events();
        if last_tick.elapsed() >= TICK_INTERVAL {
            host.tick();
            last_tick = Instant::now();
        }

        let mut dead: Vec<u64> = Vec::new();
        for (id, conn) in connections.iter_mut() {
            let mut events = Vec::new();
            let mut disconnected_sessions = Vec::new();
            for (session_id, rx) in conn.subscribers.iter() {
                loop {
                    match rx.try_recv() {
                        Ok(envelope) => events.push(envelope),
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => {
                            disconnected_sessions.push(session_id.clone());
                            break;
                        }
                    }
                }
            }
            for session_id in disconnected_sessions {
                conn.subscribers.remove(&session_id);
            }
            events.sort_by_key(|envelope| envelope.seq);
            for envelope in events {
                if conn.event_tx.send(envelope).is_err() {
                    dead.push(*id);
                    break;
                }
            }
        }
        for id in dead {
            if let Some(conn) = connections.remove(&id) {
                let client_id = format!("embedded-{id}");
                for session_id in conn.subscribers.keys() {
                    host.detach_session(session_id);
                }
                host.release_client(&client_id);
            }
        }

        if stop {
            break;
        }
    }
    // Dropping `host` and the subscriber receivers closes every hosted session
    // and releases its lock.
}

/// Client connection to an embedded server. Mirrors the external daemon
/// `Client` surface so frontends can use either backend interchangeably.
pub struct EmbeddedClient {
    id: u64,
    core: Arc<ServerCore>,
    event_rx: Receiver<EventEnvelope>,
    next_id: u64,
    incoming: VecDeque<EventEnvelope>,
}

impl EmbeddedClient {
    fn connect(core: Arc<ServerCore>) -> Result<Self, String> {
        let id = core.next_id.fetch_add(1, Ordering::Relaxed);
        let (event_tx, event_rx) = mpsc::channel();
        let (reply_tx, reply_rx) = mpsc::channel();
        core.tx
            .send(ServerCommand::Connect {
                id,
                event_tx,
                reply: reply_tx,
            })
            .map_err(|_| "embedded server is not running".to_string())?;
        reply_rx
            .recv_timeout(SHUTDOWN_WAIT)
            .map_err(|_| "embedded server did not accept the connection".to_string())?;
        let mut client = Self {
            id,
            core,
            event_rx,
            next_id: 1,
            incoming: VecDeque::new(),
        };
        client.handshake()?;
        Ok(client)
    }

    fn handshake(&mut self) -> Result<(), String> {
        let line = serde_json::json!({
            "jsonrpc": JSONRPC_VERSION,
            "id": 0,
            "method": RPC_METHOD_INITIALIZE,
            "params": {
                "clientInfo": {
                    "name": "dot-code-embedded-client",
                    "version": env!("CARGO_PKG_VERSION"),
                },
                "capabilities": { "experimentalApi": true }
            }
        })
        .to_string();
        let response = self.send_line(&line)?;
        if let Some(response) = response {
            let value: serde_json::Value = serde_json::from_str(response.trim_end())
                .map_err(|error| format!("invalid initialize response: {error}"))?;
            if let Some(error) = value.get("error") {
                return Err(format!("embedded server rejected initialize: {error}"));
            }
        }
        let initialized = serde_json::json!({
            "jsonrpc": JSONRPC_VERSION,
            "method": RPC_METHOD_INITIALIZED,
        })
        .to_string();
        let _ = self.send_line(&initialized)?;
        Ok(())
    }

    fn send_line(&self, line: &str) -> Result<Option<String>, String> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.core
            .tx
            .send(ServerCommand::Request {
                id: self.id,
                line: line.to_string(),
                reply: reply_tx,
            })
            .map_err(|_| "embedded server is not running".to_string())?;
        reply_rx
            .recv_timeout(Duration::from_secs(30))
            .map_err(|_| "embedded server did not respond".to_string())
    }

    /// Send a request and wait for its response. Events arrive through the
    /// dedicated event channel and are buffered for `next_event*`.
    pub fn request(&mut self, request: HostRequest) -> Result<HostResponse, JsonRpcError> {
        let id = self.next_id;
        self.next_id += 1;
        let line = JsonRpcRequest::new(id, RPC_METHOD_REQUEST, request)
            .ok()
            .and_then(|request| serde_json::to_string(&request).ok())
            .unwrap_or_default();
        let response = self
            .send_line(&line)
            .map_err(|message| internal_error(message))?;
        let Some(response) = response else {
            return Err(internal_error(
                "embedded server returned no response".to_string(),
            ));
        };
        match rpc::parse_response(&response) {
            Ok(result) => result,
            Err(error) => Err(internal_error(error)),
        }
    }

    /// Call a Codex-style method directly on the embedded server (used by
    /// protocol tests and clients that want the non-legacy method surface).
    pub fn call(
        &mut self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let id = self.next_id;
        self.next_id += 1;
        let line = serde_json::json!({
            "jsonrpc": JSONRPC_VERSION,
            "id": id,
            "method": method,
            "params": params,
        })
        .to_string();
        let response = self
            .send_line(&line)
            .map_err(|message| internal_error(message))?
            .ok_or_else(|| internal_error("embedded server returned no response".to_string()))?;
        let value: serde_json::Value = serde_json::from_str(response.trim_end())
            .map_err(|error| internal_error(error.to_string()))?;
        if let Some(error) = value.get("error") {
            return Err(serde_json::from_value::<JsonRpcError>(error.clone())
                .unwrap_or_else(|_| internal_error(format!("embedded server error: {error}"))));
        }
        Ok(value
            .get("result")
            .cloned()
            .unwrap_or(serde_json::Value::Null))
    }

    pub fn attach(&mut self, request: AttachRequest) -> Result<AttachResponse, JsonRpcError> {
        match self.request(HostRequest::Attach(request))? {
            HostResponse::Attached { attach } => Ok(attach),
            other => Err(internal_error(format!(
                "unexpected attach response: {other:?}"
            ))),
        }
    }

    pub fn detach(&mut self, session_id: &str) -> Result<(), JsonRpcError> {
        self.request(HostRequest::Detach {
            session_id: session_id.to_string(),
        })
        .map(|_| ())
    }

    fn pump(&mut self) {
        while let Ok(envelope) = self.event_rx.try_recv() {
            self.incoming.push_back(envelope);
        }
    }

    pub fn next_event(
        &mut self,
        timeout: Option<Duration>,
    ) -> Result<Option<EventEnvelope>, String> {
        self.pump();
        if let Some(envelope) = self.incoming.pop_front() {
            return Ok(Some(envelope));
        }
        self.wait_for_event(None, timeout)
    }

    pub fn next_event_for(
        &mut self,
        session_id: &str,
        timeout: Option<Duration>,
    ) -> Result<Option<EventEnvelope>, String> {
        self.pump();
        if let Some(position) = self
            .incoming
            .iter()
            .position(|envelope| envelope.session_id == session_id)
        {
            return Ok(self.incoming.remove(position));
        }
        self.wait_for_event(Some(session_id), timeout)
    }

    pub fn buffered_cursor(&self, session_id: &str) -> Option<u64> {
        self.incoming
            .iter()
            .filter(|envelope| envelope.session_id == session_id)
            .map(|envelope| envelope.seq)
            .max()
    }

    pub fn take_events(&mut self) -> Vec<EventEnvelope> {
        self.pump();
        self.incoming.drain(..).collect()
    }

    pub fn take_events_for(&mut self, session_id: &str) -> Vec<EventEnvelope> {
        self.pump();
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

    pub fn drain_available(&mut self) -> Vec<EventEnvelope> {
        self.pump();
        self.incoming.drain(..).collect()
    }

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
            self.pump();
            if let Some(position) = self.incoming.iter().position(|envelope| matches(envelope)) {
                return Ok(self.incoming.remove(position));
            }
            let remaining = match deadline {
                Some(deadline) => {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        return Ok(None);
                    }
                    remaining
                }
                None => Duration::from_secs(60),
            };
            match self.event_rx.recv_timeout(remaining) {
                Ok(envelope) => self.incoming.push_back(envelope),
                Err(RecvTimeoutError::Timeout) => {
                    if deadline.is_some() {
                        return Ok(None);
                    }
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err("embedded server closed".to_string());
                }
            }
        }
    }
}

impl Drop for EmbeddedClient {
    fn drop(&mut self) {
        let _ = self.core.tx.send(ServerCommand::Disconnect { id: self.id });
    }
}

impl AppServerClient for EmbeddedClient {
    fn request(&mut self, request: HostRequest) -> Result<HostResponse, JsonRpcError> {
        EmbeddedClient::request(self, request)
    }

    fn attach(&mut self, request: AttachRequest) -> Result<AttachResponse, JsonRpcError> {
        EmbeddedClient::attach(self, request)
    }

    fn detach(&mut self, session_id: &str) -> Result<(), JsonRpcError> {
        EmbeddedClient::detach(self, session_id)
    }

    fn next_event(&mut self, timeout: Option<Duration>) -> Result<Option<EventEnvelope>, String> {
        EmbeddedClient::next_event(self, timeout)
    }

    fn next_event_for(
        &mut self,
        session_id: &str,
        timeout: Option<Duration>,
    ) -> Result<Option<EventEnvelope>, String> {
        EmbeddedClient::next_event_for(self, session_id, timeout)
    }

    fn take_events(&mut self) -> Vec<EventEnvelope> {
        EmbeddedClient::take_events(self)
    }

    fn take_events_for(&mut self, session_id: &str) -> Vec<EventEnvelope> {
        EmbeddedClient::take_events_for(self, session_id)
    }

    fn drain_available(&mut self) -> Vec<EventEnvelope> {
        EmbeddedClient::drain_available(self)
    }

    fn shutdown(&mut self) -> Result<(), String> {
        EmbeddedClient::shutdown(self)
    }
}

fn internal_error(message: String) -> JsonRpcError {
    JsonRpcError {
        code: RPC_INTERNAL_ERROR,
        message,
        data: None,
    }
}

//! Daemon-backed TUI session runtime: a request connection plus a dedicated
//! event thread that subscribes to the hosted sessions and re-attaches after a
//! daemon restart or transient disconnect.
use crate::app::host::{HostRequest, HostResponse};
use crate::app::protocol::{AttachRequest, AttachResponse, EventEnvelope};
use crate::app::transport::HostTransport;
use crate::host::{Config, Home};
use crate::server::AppServerClient;
use crate::server::client::{Client, SharedClient};
use crate::server::embedded::EmbeddedServer;
use crate::server::remote::RemoteClient;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

/// Messages the event thread delivers to the TUI loop.
pub enum RemoteMessage {
    /// A session subscription is active (initial attach or reconnect); the
    /// snapshot is authoritative and `replayed` events follow it in order.
    Attached { attach: AttachResponse },
    /// One live session event.
    Event(EventEnvelope),
    /// A non-fatal request error (attach failed, etc.).
    Error { message: String },
    /// The event connection could not be re-established.
    Closed { error: String },
}

/// Commands sent from the TUI loop to the event thread.
pub enum RemoteCommand {
    Attach {
        session_id: String,
        cursor: Option<u64>,
        writer: bool,
    },
    Detach {
        session_id: String,
    },
}

/// Shared handle to the app-server runtime used by a TUI session (either the
/// external daemon or an in-process embedded server).
pub struct RemoteHandle {
    transport: Arc<dyn HostTransport>,
    cmd_tx: Sender<RemoteCommand>,
    event_rx: Receiver<RemoteMessage>,
    /// Keeps the embedded server alive for the lifetime of this handle.
    _server: Option<EmbeddedServer>,
}

/// `HostTransport` adapter around an app-server client connection (embedded
/// or remote).
struct ClientTransport<C> {
    client: Mutex<C>,
}

impl<C: AppServerClient> HostTransport for ClientTransport<C> {
    fn request(&self, request: HostRequest) -> Result<HostResponse, String> {
        self.client
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .request(request)
            .map_err(|error| error.message)
    }
}

impl RemoteHandle {
    /// Connect to (or auto-spawn) the local session daemon and start the event
    /// thread. Fails when no daemon can be reached.
    pub fn connect(home: &Home, extra_dirs: &[PathBuf]) -> Result<Self, String> {
        let request_client = Client::connect_or_spawn_with_dirs(home, extra_dirs)?;
        let shared = Arc::new(SharedClient::reconnectable(
            home.clone(),
            extra_dirs.to_vec(),
            request_client,
        ));
        let transport: Arc<dyn HostTransport> = shared;
        let (cmd_tx, cmd_rx) = channel::<RemoteCommand>();
        let (event_tx, event_rx) = channel::<RemoteMessage>();
        let home = home.clone();
        let extra_dirs = extra_dirs.to_vec();
        thread::spawn(move || event_thread(home, extra_dirs, cmd_rx, event_tx));
        Ok(Self {
            transport,
            cmd_tx,
            event_rx,
            _server: None,
        })
    }

    /// Start an in-process embedded app-server and connect the TUI to it. Used
    /// when the external daemon cannot be reached or when in-process mode is
    /// requested; the embedded server speaks the same protocol and client API.
    pub fn connect_embedded(
        home: &Home,
        config: Config,
        extra_dirs: &[PathBuf],
    ) -> Result<Self, String> {
        let server = EmbeddedServer::start(home.clone(), config, extra_dirs.to_vec());
        let request_client = server.connect()?;
        let event_client = server.connect()?;
        let transport: Arc<dyn HostTransport> = Arc::new(ClientTransport {
            client: Mutex::new(request_client),
        });
        let (cmd_tx, cmd_rx) = channel::<RemoteCommand>();
        let (event_tx, event_rx) = channel::<RemoteMessage>();
        thread::spawn(move || client_event_thread(event_client, cmd_rx, event_tx));
        Ok(Self {
            transport,
            cmd_tx,
            event_rx,
            _server: Some(server),
        })
    }

    /// Connect to an explicit remote WebSocket app-server. Failure is
    /// returned to the caller (no local fallback for explicit remote mode).
    pub fn connect_remote(url: &str, token: Option<&str>) -> Result<Self, String> {
        let request_client = RemoteClient::connect(url, token)?;
        let event_client = RemoteClient::connect(url, token)?;
        let transport: Arc<dyn HostTransport> = Arc::new(ClientTransport {
            client: Mutex::new(request_client),
        });
        let (cmd_tx, cmd_rx) = channel::<RemoteCommand>();
        let (event_tx, event_rx) = channel::<RemoteMessage>();
        thread::spawn(move || client_event_thread(event_client, cmd_rx, event_tx));
        Ok(Self {
            transport,
            cmd_tx,
            event_rx,
            _server: None,
        })
    }

    /// The transport injected into session controllers.
    pub fn transport(&self) -> Arc<dyn HostTransport> {
        self.transport.clone()
    }

    /// Send one blocking request on the request connection.
    pub fn request(&self, request: HostRequest) -> Result<HostResponse, String> {
        self.transport.request(request)
    }

    /// Ask the event thread to subscribe to a session.
    pub fn attach(&self, session_id: &str, cursor: Option<u64>, writer: bool) {
        let _ = self.cmd_tx.send(RemoteCommand::Attach {
            session_id: session_id.to_string(),
            cursor,
            writer,
        });
    }

    /// Ask the event thread to unsubscribe from a session.
    pub fn detach(&self, session_id: &str) {
        let _ = self.cmd_tx.send(RemoteCommand::Detach {
            session_id: session_id.to_string(),
        });
    }

    /// Non-blocking read of the next message from the event thread.
    pub fn try_recv(&self) -> Result<RemoteMessage, TryRecvError> {
        self.event_rx.try_recv()
    }
}

fn connect_event_client(home: &Home, extra_dirs: &[PathBuf]) -> Result<Client, String> {
    Client::connect_or_spawn_with_dirs(home, extra_dirs)
}

fn event_thread(
    home: Home,
    extra_dirs: Vec<PathBuf>,
    cmd_rx: Receiver<RemoteCommand>,
    msg_tx: Sender<RemoteMessage>,
) {
    let mut client = loop {
        match connect_event_client(&home, &extra_dirs) {
            Ok(client) => break client,
            Err(error) => {
                let _ = msg_tx.send(RemoteMessage::Error {
                    message: format!("session daemon unavailable; reconnecting… ({error})"),
                });
                thread::sleep(Duration::from_millis(100));
            }
        }
    };
    // Attached sessions with their last processed cursor and writer flag, for reconnect.
    let mut attached: Vec<(String, Option<u64>, bool)> = Vec::new();
    loop {
        loop {
            match cmd_rx.try_recv() {
                Ok(RemoteCommand::Attach {
                    session_id,
                    cursor,
                    writer,
                }) => match client.attach(AttachRequest {
                    session_id,
                    cursor,
                    writer,
                }) {
                    Ok(attach) => {
                        let id = attach.session_id.clone();
                        attached.retain(|(existing, _, _)| existing != &id);
                        attached.push((id, Some(attach.cursor), writer));
                        if msg_tx.send(RemoteMessage::Attached { attach }).is_err() {
                            return;
                        }
                    }
                    Err(error) => {
                        let _ = msg_tx.send(RemoteMessage::Error {
                            message: error.message,
                        });
                    }
                },
                Ok(RemoteCommand::Detach { session_id }) => {
                    attached.retain(|(existing, _, _)| existing != &session_id);
                    let _ = client.detach(&session_id);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        match client.next_event(Some(Duration::from_millis(50))) {
            Ok(Some(envelope)) => {
                if let Some((_, cursor, _)) = attached
                    .iter_mut()
                    .find(|(id, _, _)| id == &envelope.session_id)
                {
                    *cursor = Some(envelope.seq);
                }
                if msg_tx.send(RemoteMessage::Event(envelope)).is_err() {
                    return;
                }
            }
            Ok(None) => {}
            Err(_) => {
                // Daemon restarted or connection dropped: reconnect forever
                // (auto-spawning a fresh daemon) and re-attach every session
                // from its last cursor. The frontend stays usable without a
                // manual restart.
                let mut announced = false;
                let mut fresh = loop {
                    match connect_event_client(&home, &extra_dirs) {
                        Ok(fresh) => break fresh,
                        Err(error) => {
                            if !announced {
                                let _ = msg_tx.send(RemoteMessage::Error {
                                    message: format!(
                                        "session daemon disconnected; reconnecting… ({error})"
                                    ),
                                });
                                announced = true;
                            }
                            thread::sleep(Duration::from_millis(100));
                        }
                    }
                };
                let previous = std::mem::take(&mut attached);
                for (session_id, cursor, writer) in previous {
                    match fresh.attach(AttachRequest {
                        session_id: session_id.clone(),
                        cursor,
                        writer,
                    }) {
                        Ok(attach) => {
                            let id = attach.session_id.clone();
                            attached.push((id, Some(attach.cursor), writer));
                            if msg_tx.send(RemoteMessage::Attached { attach }).is_err() {
                                return;
                            }
                        }
                        Err(error) => {
                            let _ = msg_tx.send(RemoteMessage::Error {
                                message: error.message,
                            });
                        }
                    }
                }
                client = fresh;
            }
        }
    }
}

/// Event pump for a single embedded or remote client connection. There is no
/// reconnect: the embedded server lives as long as the `RemoteHandle` and
/// explicit remote connections report closure to the caller.
fn client_event_thread<C: AppServerClient + 'static>(
    mut client: C,
    cmd_rx: Receiver<RemoteCommand>,
    msg_tx: Sender<RemoteMessage>,
) {
    let mut attached: Vec<(String, Option<u64>, bool)> = Vec::new();
    loop {
        loop {
            match cmd_rx.try_recv() {
                Ok(RemoteCommand::Attach {
                    session_id,
                    cursor,
                    writer,
                }) => match client.attach(AttachRequest {
                    session_id,
                    cursor,
                    writer,
                }) {
                    Ok(attach) => {
                        let id = attach.session_id.clone();
                        attached.retain(|(existing, _, _)| existing != &id);
                        attached.push((id, Some(attach.cursor), writer));
                        if msg_tx.send(RemoteMessage::Attached { attach }).is_err() {
                            return;
                        }
                    }
                    Err(error) => {
                        let _ = msg_tx.send(RemoteMessage::Error {
                            message: error.message,
                        });
                    }
                },
                Ok(RemoteCommand::Detach { session_id }) => {
                    attached.retain(|(existing, _, _)| existing != &session_id);
                    let _ = client.detach(&session_id);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        match client.next_event(Some(Duration::from_millis(50))) {
            Ok(Some(envelope)) => {
                if let Some((_, cursor, _)) = attached
                    .iter_mut()
                    .find(|(id, _, _)| id == &envelope.session_id)
                {
                    *cursor = Some(envelope.seq);
                }
                if msg_tx.send(RemoteMessage::Event(envelope)).is_err() {
                    return;
                }
            }
            Ok(None) => {}
            Err(error) => {
                let _ = msg_tx.send(RemoteMessage::Closed { error });
                return;
            }
        }
    }
}

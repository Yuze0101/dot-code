//! Transport-agnostic session host: the in-process half of a future local
//! daemon. It owns hosted session controllers, registers snapshots with the
//! event bus, pumps worker-thread events into ordered session streams, and
//! exposes the application commands a transport layer (Unix socket/JSON-RPC,
//! stdio, etc.) can dispatch without touching `Handle` directly.
use crate::app::bus::SessionEventBus;
use crate::app::controller::SessionController;
use crate::app::models;
use crate::app::protocol::{
    AttachRequest, AttachResponse, EventEnvelope, SessionEvent, SessionSnapshot, WireImage,
    WireJob, WireSteer, event_from_worker,
};
use crate::app::session::{self, SessionSpec};
use crate::app::stats::{self, StatsQuery};
use crate::core::images::PreparedImage;
use crate::core::metrics::{StatsSummary, TurnMetrics};
use crate::core::provider::ModelInfo;
use crate::core::steer::SteerMessage;
use crate::host::{Config, Home, SessionMeta};
use crate::runtime::{Handle, WorkerEvent};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

/// Serializable commands a transport can forward to the host. Keeping this
/// list in one place means the IPC layer is a thin JSON/response bridge.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
pub enum HostRequest {
    ListSessions,
    CreateSession {
        cwd: String,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        tool: Option<String>,
        #[serde(default)]
        model: Option<String>,
        #[serde(default)]
        effort: Option<String>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        role: Option<String>,
    },
    OpenSession {
        session_id: String,
    },
    /// Reuse an empty unarchived session for the workspace, or create a new
    /// one; launch overrides are applied and the snapshot is returned.
    OpenOrCreateSession {
        cwd: String,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        tool: Option<String>,
        #[serde(default)]
        model: Option<String>,
        #[serde(default)]
        effort: Option<String>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        role: Option<String>,
    },
    CloseSession {
        session_id: String,
    },
    RemoveSession {
        session_id: String,
    },
    Attach(AttachRequest),
    /// Release a session writer lease (if held by the calling client).
    Detach {
        session_id: String,
    },
    Snapshot {
        session_id: String,
    },
    /// Harness usage statistics (optionally scoped to one session or cwd).
    Stats {
        #[serde(default)]
        session: Option<String>,
        #[serde(default)]
        cwd: Option<String>,
    },
    /// Model catalog discovered from the configured gateway.
    ListModels,
    /// Ask the daemon loop to shut down after replying.
    Shutdown,
    SetModel {
        session_id: String,
        #[serde(default)]
        model: Option<String>,
    },
    SetEffort {
        session_id: String,
        #[serde(default)]
        effort: Option<String>,
    },
    SetTool {
        session_id: String,
        tool: String,
    },
    /// Set the human/agent-readable peer name and/or role.
    SetIdentity {
        session_id: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        role: Option<String>,
    },
    SetContextWindow {
        session_id: String,
        #[serde(default)]
        window: Option<u64>,
    },
    Rename {
        session_id: String,
        title: String,
    },
    ClearContext {
        session_id: String,
    },
    RestoreContext {
        session_id: String,
    },
    DropContextItem {
        session_id: String,
        index: usize,
    },
    CancelTurn {
        session_id: String,
    },
    SubmitTurn {
        session_id: String,
        text: String,
        #[serde(default)]
        images: Vec<WireImage>,
        #[serde(default)]
        steers: Vec<WireSteer>,
    },
    QueueMessage {
        session_id: String,
        text: String,
        #[serde(default)]
        images: Vec<WireImage>,
        /// Optional frontend follow-up id so the queue entry can be removed later.
        #[serde(default)]
        id: Option<u64>,
    },
    /// Remove a queued follow-up by its frontend id.
    RemoveQueued {
        session_id: String,
        id: u64,
    },
    /// Execute a direct user cell (`/run <tool> <code>`) on the session.
    RunCell {
        session_id: String,
        tool: String,
        code: String,
        call_id: String,
    },
    /// Archive or unarchive a session (hosted or saved).
    ArchiveSession {
        session_id: String,
        archived: bool,
    },
    SteerMessage {
        session_id: String,
        text: String,
        #[serde(default)]
        images: Vec<WireImage>,
    },
    CancelJob {
        session_id: String,
        job_id: u64,
    },
    PublishEvent {
        session_id: String,
        event: SessionEvent,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HostResponse {
    Sessions {
        sessions: Vec<SessionMeta>,
    },
    Snapshot {
        snapshot: SessionSnapshot,
    },
    Attached {
        attach: AttachResponse,
    },
    Done,
    Bool {
        value: bool,
    },
    Event {
        envelope: EventEnvelope,
    },
    Stats {
        summary: StatsSummary,
        records: Vec<TurnMetrics>,
    },
    Models {
        models: Vec<ModelInfo>,
    },
    /// A turn was submitted; `ahead` is the number of other turns that must
    /// finish before it starts (0 means it started immediately).
    TurnSubmitted {
        ahead: usize,
    },
}

/// Dispatch result: response plus an optional live subscription (only for
/// `Attach`). Transports keep the receiver and forward envelopes to the client.
pub struct HostDispatch {
    pub response: HostResponse,
    pub subscriber: Option<Receiver<EventEnvelope>>,
}

/// A turn waiting for the session's current turn to finish.
struct PendingTurn {
    text: String,
    images: Vec<PreparedImage>,
}

/// Snapshot for a saved (not hosted) session, built from its meta.json.
fn snapshot_from_meta(meta: SessionMeta) -> SessionSnapshot {
    SessionSnapshot {
        session_id: meta.id,
        title: meta.title,
        cwd: meta.cwd,
        tool: meta.tool,
        model: meta.model,
        effort: meta.reasoning_effort,
        name: meta.name,
        role: meta.role,
        context_window_override: meta.context_window_override,
        archived: meta.archived,
        tools: Vec::new(),
        running: false,
        jobs_running: Vec::new(),
        peer_alerts: Vec::new(),
        history: None,
    }
}

/// Outcome of one `SessionHost::tick`.
#[derive(Clone, Debug, Default)]
pub struct HostTick {
    /// Worker-thread events drained and published.
    pub worker_events: usize,
    /// Jobs/peers projection notifications published.
    pub published: usize,
}

pub struct SessionHost {
    home: Home,
    config: Config,
    extra_dirs: Vec<PathBuf>,
    controllers: HashMap<String, SessionController>,
    /// Single-writer lease holder per session (connected client id).
    writers: HashMap<String, String>,
    /// Attached client count per session; the host closes a session once the
    /// last attachment detaches and no turn is running (releasing the lock).
    attachments: HashMap<String, usize>,
    /// Inputs submitted while a turn was already running; started at the next
    /// turn boundary so any client can send messages without fighting.
    pending_turns: HashMap<String, VecDeque<PendingTurn>>,
    shutdown_requested: bool,
    bus: SessionEventBus,
    worker_tx: Sender<WorkerEvent>,
    worker_rx: Receiver<WorkerEvent>,
}

impl SessionHost {
    pub fn new(home: Home, config: Config, extra_dirs: Vec<PathBuf>) -> Self {
        let (worker_tx, worker_rx) = mpsc::channel();
        Self {
            home,
            config,
            extra_dirs,
            controllers: HashMap::new(),
            writers: HashMap::new(),
            attachments: HashMap::new(),
            pending_turns: HashMap::new(),
            shutdown_requested: false,
            bus: SessionEventBus::new(),
            worker_tx,
            worker_rx,
        }
    }

    pub fn home(&self) -> &Home {
        &self.home
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn config_mut(&mut self) -> &mut Config {
        &mut self.config
    }

    pub fn bus(&self) -> &SessionEventBus {
        &self.bus
    }

    pub fn list_sessions(&self) -> Vec<SessionMeta> {
        session::list(&self.home)
    }

    pub fn hosted_session_ids(&self) -> Vec<String> {
        self.controllers.keys().cloned().collect()
    }

    /// True when any hosted session has a turn or user cell in flight.
    pub fn any_session_running(&self) -> bool {
        self.controllers.values().any(SessionController::is_running)
    }

    pub fn controller(&self, id: &str) -> Option<&SessionController> {
        self.controllers.get(id)
    }

    pub fn controller_mut(&mut self, id: &str) -> Option<&mut SessionController> {
        self.controllers.get_mut(id)
    }

    /// Install an already-built handle as a hosted session and publish its
    /// initial snapshot to the bus.
    pub fn install_handle(&mut self, handle: Handle) -> Result<SessionSnapshot, String> {
        let id = handle.session.meta.id.clone();
        let mut controller = SessionController::new();
        controller.install_handle(handle, &self.home, true);
        let snapshot = controller
            .protocol_snapshot()
            .ok_or_else(|| "session snapshot unavailable".to_string())?;
        self.bus.register_session(snapshot.clone());
        self.controllers.insert(id, controller);
        Ok(snapshot)
    }

    /// Create a new session and start hosting its controller.
    pub fn create_session(
        &mut self,
        cwd: &Path,
        spec: SessionSpec<'_>,
    ) -> Result<SessionSnapshot, String> {
        let handle = session::create_configured(&self.home, cwd, &self.extra_dirs, &spec)?;
        self.install_handle(handle)
    }

    /// Reuse an empty unarchived session for the workspace (the same rule as
    /// the in-process TUI launch), or create one, applying launch overrides.
    pub fn open_or_create_session(
        &mut self,
        cwd: &Path,
        spec: SessionSpec<'_>,
    ) -> Result<SessionSnapshot, String> {
        let canonical = std::fs::canonicalize(cwd)
            .map_err(|error| format!("Workspace not found: {}: {error}", cwd.display()))?;
        if !canonical.is_dir() {
            return Err(format!(
                "Workspace is not a directory: {}",
                canonical.display()
            ));
        }
        let cwd_text = canonical.to_string_lossy().into_owned();
        for meta in session::list(&self.home) {
            if meta.archived || meta.cwd != cwd_text || meta.turns != 0 || meta.calls != 0 {
                continue;
            }
            if self.controllers.contains_key(&meta.id) {
                self.open_session(&meta.id)?;
                self.apply_spec(&meta.id, &spec)?;
                return self.refresh_snapshot(&meta.id);
            }
            let overview = match session::overview(&self.home, &meta.id) {
                Ok(overview) => overview,
                Err(_) => continue,
            };
            if overview.items != 0 {
                continue;
            }
            if self.open_session(&meta.id).is_ok() {
                self.apply_spec(&meta.id, &spec)?;
                return self.refresh_snapshot(&meta.id);
            }
        }
        let handle = session::create_configured(&self.home, &canonical, &self.extra_dirs, &spec)?;
        self.install_handle(handle)
    }

    fn apply_spec(&mut self, id: &str, spec: &SessionSpec<'_>) -> Result<(), String> {
        if let Some(tool) = spec.tool {
            self.set_tool(id, tool)?;
        }
        if let Some(model) = spec.model {
            self.set_model(id, Some(model))?;
        }
        if spec.name.is_some() || spec.role.is_some() {
            {
                let controller = self
                    .controllers
                    .get_mut(id)
                    .ok_or_else(|| format!("session {id} is not hosted"))?;
                controller.set_identity(spec.name, spec.role)?;
            }
            self.refresh_snapshot(id)?;
        }
        if let Some(effort) = spec.effort {
            self.set_effort(id, Some(effort))?;
        }
        Ok(())
    }

    /// Open (by id or prefix) an existing session, reusing an already hosted
    /// controller when present.
    pub fn open_session(&mut self, id_or_prefix: &str) -> Result<SessionSnapshot, String> {
        let id = session::resolve_id(&self.home, id_or_prefix)?;
        if let Some(controller) = self.controllers.get(&id) {
            if let Some(snapshot) = controller.protocol_snapshot() {
                return Ok(snapshot);
            }
        }
        let handle = session::open_handle(&self.home, &self.extra_dirs, &id)?;
        self.install_handle(handle)
    }

    /// Cancel any running turn, release the handle and stop hosting the
    /// session. The session files stay on disk.
    pub fn close_session(&mut self, id: &str) -> Result<(), String> {
        let Some(mut controller) = self.controllers.remove(id) else {
            return Err(format!("session {id} is not hosted"));
        };
        controller.cancel_turn();
        let _ = controller.take_turn();
        drop(controller.take_handle());
        Ok(())
    }

    /// Close (if hosted) and delete a session from disk.
    pub fn remove_session(&mut self, id: &str) -> Result<(), String> {
        if let Some(mut controller) = self.controllers.remove(id) {
            controller.cancel_turn();
            let _ = controller.take_turn();
            drop(controller.take_handle());
        }
        session::remove(&self.home, id)
    }

    /// Attach a client: returns the snapshot, optional replay after `cursor`,
    /// and a live event receiver. `client` is the transport connection id used
    /// for the single-writer lease; `None` (in-process/legacy callers) bypasses
    /// lease enforcement.
    pub fn attach(
        &mut self,
        request: AttachRequest,
        client: Option<&str>,
    ) -> Result<(AttachResponse, Receiver<EventEnvelope>), String> {
        let id = session::resolve_id(&self.home, &request.session_id)
            .unwrap_or_else(|_| request.session_id.clone());
        if !self.controllers.contains_key(&id) {
            self.open_session(&id)?;
        }
        let fallback = self
            .controllers
            .get(&id)
            .and_then(SessionController::protocol_snapshot);
        let (mut response, rx) = self.bus.attach(
            AttachRequest {
                session_id: id.clone(),
                cursor: request.cursor,
                writer: false,
            },
            fallback,
        )?;
        if request.writer
            && let Some(client) = client
        {
            match self.writers.get(&id) {
                Some(holder) if holder != client => {
                    // Lease held by another client: attach stays read-only.
                }
                _ => {
                    self.writers.insert(id.clone(), client.to_string());
                    response.writer = true;
                }
            }
        }
        response.writer_client = self.writers.get(&id).cloned();
        *self.attachments.entry(id).or_default() += 1;
        Ok((response, rx))
    }

    /// Release one attachment for a session. When no attachments remain and no
    /// turn is in flight, the session is closed so its `.lock` is released.
    pub fn detach_session(&mut self, session_id: &str) {
        let id =
            session::resolve_id(&self.home, session_id).unwrap_or_else(|_| session_id.to_string());
        if let Some(count) = self.attachments.get_mut(&id) {
            *count = count.saturating_sub(1);
        }
        let count = self.attachments.get(&id).copied().unwrap_or(0);
        if count > 0 {
            return;
        }
        self.attachments.remove(&id);
        self.pending_turns.remove(&id);
        self.writers.remove(&id);
        let idle = self
            .controllers
            .get(&id)
            .is_some_and(|controller| !controller.is_running());
        if idle {
            let _ = self.close_session(&id);
        }
    }

    /// Release all writer leases held by a disconnected client.
    pub fn release_client(&mut self, client: &str) -> usize {
        let before = self.writers.len();
        self.writers.retain(|_, holder| holder != client);
        before - self.writers.len()
    }

    /// True once a client asked the daemon loop to shut down.
    pub fn take_shutdown(&mut self) -> bool {
        std::mem::take(&mut self.shutdown_requested)
    }

    /// Make `client` the writer lease holder for an existing session.
    pub fn claim_writer(&mut self, session_id: &str, client: &str) -> Result<(), String> {
        match self.writers.get(session_id) {
            Some(holder) if holder != client => {
                Err(format!("session {session_id} is write-leased by {holder}"))
            }
            _ => {
                self.writers
                    .insert(session_id.to_string(), client.to_string());
                Ok(())
            }
        }
    }

    /// Periodic host pump: drain worker events, then refresh jobs/peers panels
    /// for hosted sessions and publish changed projections to the bus. The
    /// daemon call loop invokes this on its timeout tick.
    pub fn tick(&mut self) -> HostTick {
        let worker_events = self.drain_worker_events();
        let mut published = 0;
        let now_ms = crate::peering::now_ms();
        let ids: Vec<String> = self.controllers.keys().cloned().collect();
        for id in ids {
            let (jobs_changed, jobs_running, peers_changed, members, messages, snapshot) = {
                let Some(controller) = self.controllers.get_mut(&id) else {
                    continue;
                };
                let dir = controller
                    .cached_session_dir()
                    .or_else(|| controller.session_dir().map(Path::to_path_buf));
                let job_refresh = controller.refresh_jobs_panel(dir.as_deref(), now_ms);
                let mut peers = (false, Vec::new(), Vec::new());
                if let Some(meta) = controller.cached_session_meta().cloned() {
                    let (_, changed) =
                        controller.refresh_peers(&self.home, Path::new(&meta.cwd), &meta.id);
                    if changed {
                        peers = (
                            true,
                            controller.peer_inbox().members.clone(),
                            controller.peer_inbox().messages.clone(),
                        );
                    }
                }
                (
                    job_refresh.changed,
                    job_refresh.changed.then(|| {
                        controller
                            .jobs_running()
                            .iter()
                            .map(WireJob::from)
                            .collect()
                    }),
                    peers.0,
                    peers.1,
                    peers.2,
                    controller.protocol_snapshot(),
                )
            };
            if jobs_changed {
                self.publish_event(
                    &id,
                    SessionEvent::JobsChanged {
                        running: jobs_running.unwrap_or_default(),
                    },
                );
                published += 1;
            }
            if peers_changed {
                self.publish_event(&id, SessionEvent::PeersChanged { members, messages });
                published += 1;
            }
            if (jobs_changed || peers_changed)
                && let Some(snapshot) = snapshot
            {
                self.bus.update_snapshot(snapshot);
            }
        }
        HostTick {
            worker_events,
            published,
        }
    }

    /// Refresh and return the snapshot registered on the event bus.
    pub fn refresh_snapshot(&mut self, id: &str) -> Result<SessionSnapshot, String> {
        let snapshot = self
            .controllers
            .get(id)
            .and_then(SessionController::protocol_snapshot)
            .ok_or_else(|| format!("session {id} is not hosted"))?;
        self.bus.update_snapshot(snapshot.clone());
        Ok(snapshot)
    }

    pub fn set_model(&mut self, id: &str, model: Option<&str>) -> Result<SessionSnapshot, String> {
        if !self.controllers.contains_key(id) {
            let mut session = session::open(&self.home, id)?;
            session::set_model(&mut session, model)?;
            return Ok(snapshot_from_meta(session.meta));
        }
        {
            let controller = self
                .controllers
                .get_mut(id)
                .ok_or_else(|| format!("session {id} is not hosted"))?;
            controller.set_model(model)?;
        }
        self.refresh_snapshot(id)
    }

    pub fn set_effort(
        &mut self,
        id: &str,
        effort: Option<&str>,
    ) -> Result<SessionSnapshot, String> {
        if !self.controllers.contains_key(id) {
            let mut session = session::open(&self.home, id)?;
            session::set_effort(&mut session, effort)?;
            return Ok(snapshot_from_meta(session.meta));
        }
        {
            let controller = self
                .controllers
                .get_mut(id)
                .ok_or_else(|| format!("session {id} is not hosted"))?;
            let dir = controller.session_dir().map(Path::to_path_buf);
            controller.set_effort(effort, dir.as_deref())?;
        }
        self.refresh_snapshot(id)
    }

    pub fn set_tool(&mut self, id: &str, tool: &str) -> Result<SessionSnapshot, String> {
        if !self.controllers.contains_key(id) {
            let mut session = session::open(&self.home, id)?;
            session::set_tool(&mut session, tool)?;
            return Ok(snapshot_from_meta(session.meta));
        }
        {
            let controller = self
                .controllers
                .get_mut(id)
                .ok_or_else(|| format!("session {id} is not hosted"))?;
            controller.set_tool(tool)?;
        }
        self.refresh_snapshot(id)
    }

    pub fn set_context_window(
        &mut self,
        id: &str,
        window: Option<u64>,
    ) -> Result<SessionSnapshot, String> {
        if !self.controllers.contains_key(id) {
            let mut session = session::open(&self.home, id)?;
            session::set_context_window(&mut session, window)?;
            return Ok(snapshot_from_meta(session.meta));
        }
        {
            let controller = self
                .controllers
                .get_mut(id)
                .ok_or_else(|| format!("session {id} is not hosted"))?;
            controller.set_context_window(window)?;
        }
        self.refresh_snapshot(id)
    }

    pub fn rename(&mut self, id: &str, title: &str) -> Result<SessionSnapshot, String> {
        if !self.controllers.contains_key(id) {
            session::rename_saved(&self.home, id, title)?;
            return Ok(snapshot_from_meta(session::meta(&self.home, id)?));
        }
        {
            let controller = self
                .controllers
                .get_mut(id)
                .ok_or_else(|| format!("session {id} is not hosted"))?;
            controller.rename(title)?;
        }
        self.refresh_snapshot(id)
    }

    pub fn clear_context(&mut self, id: &str) -> Result<SessionSnapshot, String> {
        {
            let controller = self
                .controllers
                .get_mut(id)
                .ok_or_else(|| format!("session {id} is not hosted"))?;
            controller.clear_context()?;
        }
        self.refresh_snapshot(id)
    }

    pub fn restore_context(&mut self, id: &str) -> Result<SessionSnapshot, String> {
        {
            let controller = self
                .controllers
                .get_mut(id)
                .ok_or_else(|| format!("session {id} is not hosted"))?;
            controller.restore_context()?;
        }
        self.refresh_snapshot(id)
    }

    pub fn drop_context_item(&mut self, id: &str, index: usize) -> Result<SessionSnapshot, String> {
        {
            let controller = self
                .controllers
                .get_mut(id)
                .ok_or_else(|| format!("session {id} is not hosted"))?;
            controller.drop_context_item(index)?;
        }
        self.refresh_snapshot(id)
    }

    pub fn cancel_turn(&mut self, id: &str) -> Result<(), String> {
        let controller = self
            .controllers
            .get_mut(id)
            .ok_or_else(|| format!("session {id} is not hosted"))?;
        controller.cancel_turn();
        Ok(())
    }

    /// Queue a follow-up for the running turn (delivered at the next boundary).
    pub fn queue_message(&mut self, id: &str, message: SteerMessage) -> Result<bool, String> {
        let controller = self
            .controllers
            .get_mut(id)
            .ok_or_else(|| format!("session {id} is not hosted"))?;
        Ok(controller.queue_message(message))
    }

    /// Push a steer message into the running turn.
    pub fn push_steer(&mut self, id: &str, message: SteerMessage) -> Result<bool, String> {
        let controller = self
            .controllers
            .get_mut(id)
            .ok_or_else(|| format!("session {id} is not hosted"))?;
        Ok(controller.push_steer(message))
    }

    pub fn cancel_job(&mut self, id: &str, job_id: u64) -> Result<bool, String> {
        let controller = self
            .controllers
            .get(id)
            .ok_or_else(|| format!("session {id} is not hosted"))?;
        Ok(controller.cancel_job(job_id))
    }

    /// Start a turn on a hosted session. Worker events land on the host pump
    /// and are fanned out by `drain_worker_events`.
    pub fn submit_turn(
        &mut self,
        id: &str,
        text: String,
        images: Vec<PreparedImage>,
        pending_steers: Vec<SteerMessage>,
    ) -> Result<usize, String> {
        let home = self.home.clone();
        let config = self.config.clone();
        let tx = self.worker_tx.clone();
        let running = self
            .controllers
            .get(id)
            .ok_or_else(|| format!("session {id} is not hosted"))?
            .is_running();
        let ahead = if running {
            // Another turn is in flight (possibly from another client): keep
            // this input and start it at the next turn boundary.
            let queue = self.pending_turns.entry(id.to_string()).or_default();
            let ahead = 1 + queue.len();
            queue.push_back(PendingTurn { text, images });
            ahead
        } else {
            let controller = self.controllers.get_mut(id).unwrap();
            controller.start_turn(&home, &config, text, images, pending_steers, Vec::new(), tx)?;
            0
        };
        self.refresh_snapshot(id)?;
        Ok(ahead)
    }

    /// Publish an application-originated event (jobs/peers/custom) on a
    /// session's ordered stream.
    pub fn publish_event(&self, session_id: &str, event: SessionEvent) -> EventEnvelope {
        self.bus.publish(session_id, event)
    }

    /// Drain pending worker-thread events: convert them to wire events,
    /// publish them to subscribers, and re-install handles returned by finished
    /// turns/user cells. Call this from the transport/host loop.
    pub fn drain_worker_events(&mut self) -> usize {
        let mut drained = 0;
        while let Ok(event) = self.worker_rx.try_recv() {
            drained += 1;
            let session_id = match &event {
                WorkerEvent::Agent { session_id, .. } => Some(session_id.clone()),
                WorkerEvent::Done { handle, .. } | WorkerEvent::UserCell { handle, .. } => {
                    Some(handle.session.meta.id.clone())
                }
                WorkerEvent::UpdateAvailable { .. } => None,
            };
            if let (Some(session_id), Some(wire_event)) = (session_id, event_from_worker(&event)) {
                self.bus.publish(&session_id, wire_event);
            }
            match event {
                WorkerEvent::Agent { .. } | WorkerEvent::UpdateAvailable { .. } => {}
                WorkerEvent::Done { handle, .. } | WorkerEvent::UserCell { handle, .. } => {
                    let id = handle.session.meta.id.clone();
                    if let Some(controller) = self.controllers.get_mut(&id) {
                        // The turn thread is finished: release the turn task so
                        // `is_running`/snapshots return to idle and a new turn
                        // can start.
                        let _ = controller.take_turn();
                        controller.install_handle(*handle, &self.home, false);
                    } else {
                        let mut controller = SessionController::new();
                        controller.install_handle(*handle, &self.home, false);
                        self.controllers.insert(id.clone(), controller);
                    }
                    let _ = self.refresh_snapshot(&id);
                    self.start_pending_turn(&id);
                }
            }
        }
        drained
    }

    /// Start the next queued input for a session once it has gone idle.
    fn start_pending_turn(&mut self, id: &str) {
        let Some(next) = self
            .pending_turns
            .get_mut(id)
            .and_then(|queue| queue.pop_front())
        else {
            self.pending_turns.remove(id);
            return;
        };
        let home = self.home.clone();
        let config = self.config.clone();
        let tx = self.worker_tx.clone();
        let started = match self.controllers.get_mut(id) {
            Some(controller) if !controller.is_running() => controller
                .start_turn(
                    &home,
                    &config,
                    next.text,
                    next.images,
                    Vec::new(),
                    Vec::new(),
                    tx,
                )
                .is_ok(),
            Some(_) => {
                // A new turn started in between: keep it for the next boundary.
                self.pending_turns
                    .entry(id.to_string())
                    .or_default()
                    .push_front(next);
                false
            }
            None => false,
        };
        if started {
            let _ = self.refresh_snapshot(id);
        }
        if self.pending_turns.get(id).is_some_and(VecDeque::is_empty) {
            self.pending_turns.remove(id);
        }
    }
}

impl SessionHost {
    /// Execute one transport-agnostic request without lease identity
    /// (in-process/legacy callers).
    pub fn dispatch(&mut self, request: HostRequest) -> Result<HostDispatch, String> {
        self.dispatch_from(None, request)
    }

    /// Execute one request for a connected client, enforcing the per-session
    /// single-writer lease on mutating commands.
    pub fn dispatch_from(
        &mut self,
        client: Option<&str>,
        request: HostRequest,
    ) -> Result<HostDispatch, String> {
        // Leases are advisory: the host serializes all commands so any attached
        // client can send messages and change settings. `writer` only tells a
        // frontend whether it is the primary controller.
        let _ = client;
        let response = match request {
            HostRequest::ListSessions => HostResponse::Sessions {
                sessions: self.list_sessions(),
            },
            HostRequest::CreateSession {
                cwd,
                title,
                tool,
                model,
                effort,
                name,
                role,
            } => HostResponse::Snapshot {
                snapshot: self.create_session(
                    Path::new(&cwd),
                    SessionSpec {
                        title: title.as_deref(),
                        tool: tool.as_deref(),
                        model: model.as_deref(),
                        effort: effort.as_deref(),
                        name: name.as_deref(),
                        role: role.as_deref(),
                    },
                )?,
            },
            HostRequest::OpenSession { session_id } => HostResponse::Snapshot {
                snapshot: self.open_session(&session_id)?,
            },
            HostRequest::OpenOrCreateSession {
                cwd,
                title,
                tool,
                model,
                effort,
                name,
                role,
            } => HostResponse::Snapshot {
                snapshot: self.open_or_create_session(
                    Path::new(&cwd),
                    SessionSpec {
                        title: title.as_deref(),
                        tool: tool.as_deref(),
                        model: model.as_deref(),
                        effort: effort.as_deref(),
                        name: name.as_deref(),
                        role: role.as_deref(),
                    },
                )?,
            },
            HostRequest::CloseSession { session_id } => {
                self.close_session(&session_id)?;
                self.writers.remove(&session_id);
                HostResponse::Done
            }
            HostRequest::RemoveSession { session_id } => {
                self.remove_session(&session_id)?;
                self.writers.remove(&session_id);
                HostResponse::Done
            }
            HostRequest::Attach(attach) => {
                let (response, rx) = self.attach(attach, client)?;
                return Ok(HostDispatch {
                    response: HostResponse::Attached { attach: response },
                    subscriber: Some(rx),
                });
            }
            HostRequest::Detach { session_id } => {
                if let Some(holder) = self.writers.get(&session_id).cloned()
                    && (client.is_none() || client == Some(holder.as_str()))
                {
                    self.writers.remove(&session_id);
                }
                self.detach_session(&session_id);
                HostResponse::Done
            }
            HostRequest::Stats { session, cwd } => {
                let result = stats::query(
                    &self.home,
                    &StatsQuery {
                        session,
                        cwd: cwd.map(PathBuf::from),
                    },
                )?;
                HostResponse::Stats {
                    summary: result.summary,
                    records: result.records,
                }
            }
            HostRequest::ListModels => HostResponse::Models {
                models: models::list_models(&self.config)?,
            },
            HostRequest::Shutdown => {
                self.shutdown_requested = true;
                HostResponse::Done
            }
            HostRequest::Snapshot { session_id } => HostResponse::Snapshot {
                snapshot: self.refresh_snapshot(&session_id)?,
            },
            HostRequest::SetModel { session_id, model } => HostResponse::Snapshot {
                snapshot: self.set_model(&session_id, model.as_deref())?,
            },
            HostRequest::SetEffort { session_id, effort } => HostResponse::Snapshot {
                snapshot: self.set_effort(&session_id, effort.as_deref())?,
            },
            HostRequest::SetTool { session_id, tool } => HostResponse::Snapshot {
                snapshot: self.set_tool(&session_id, &tool)?,
            },
            HostRequest::SetIdentity {
                session_id,
                name,
                role,
            } => {
                {
                    let controller = self
                        .controllers
                        .get_mut(&session_id)
                        .ok_or_else(|| format!("session {session_id} is not hosted"))?;
                    controller.set_identity(name.as_deref(), role.as_deref())?;
                }
                HostResponse::Snapshot {
                    snapshot: self.refresh_snapshot(&session_id)?,
                }
            }
            HostRequest::SetContextWindow { session_id, window } => HostResponse::Snapshot {
                snapshot: self.set_context_window(&session_id, window)?,
            },
            HostRequest::Rename { session_id, title } => HostResponse::Snapshot {
                snapshot: self.rename(&session_id, &title)?,
            },
            HostRequest::ClearContext { session_id } => HostResponse::Snapshot {
                snapshot: self.clear_context(&session_id)?,
            },
            HostRequest::RestoreContext { session_id } => HostResponse::Snapshot {
                snapshot: self.restore_context(&session_id)?,
            },
            HostRequest::DropContextItem { session_id, index } => HostResponse::Snapshot {
                snapshot: self.drop_context_item(&session_id, index)?,
            },
            HostRequest::CancelTurn { session_id } => {
                self.cancel_turn(&session_id)?;
                HostResponse::Done
            }
            HostRequest::SubmitTurn {
                session_id,
                text,
                images,
                steers,
            } => {
                let mut prepared = Vec::with_capacity(images.len());
                for image in &images {
                    prepared.push(image.to_prepared()?);
                }
                let mut pending_steers = Vec::with_capacity(steers.len());
                for (index, steer) in steers.iter().enumerate() {
                    pending_steers.push(steer.to_message(Some(index as u64))?);
                }
                let ahead = self.submit_turn(&session_id, text, prepared, pending_steers)?;
                HostResponse::TurnSubmitted { ahead }
            }
            HostRequest::QueueMessage {
                session_id,
                text,
                images,
                id,
            } => {
                let message = WireSteer { text, images }.to_message(id)?;
                HostResponse::Bool {
                    value: self.queue_message(&session_id, message)?,
                }
            }
            HostRequest::RemoveQueued { session_id, id } => {
                let controller = self
                    .controllers
                    .get_mut(&session_id)
                    .ok_or_else(|| format!("session {session_id} is not hosted"))?;
                controller.remove_queued_id(id);
                HostResponse::Done
            }
            HostRequest::RunCell {
                session_id,
                tool,
                code,
                call_id,
            } => {
                let tx = self.worker_tx.clone();
                let controller = self
                    .controllers
                    .get_mut(&session_id)
                    .ok_or_else(|| format!("session {session_id} is not hosted"))?;
                controller.start_user_cell(tool, code, call_id, tx)?;
                self.refresh_snapshot(&session_id)?;
                HostResponse::Done
            }
            HostRequest::ArchiveSession {
                session_id,
                archived,
            } => {
                if self.controllers.contains_key(&session_id) {
                    let controller = self.controllers.get_mut(&session_id).unwrap();
                    controller.archive_current(archived)?;
                } else {
                    session::archive_saved(&self.home, &session_id, archived)?;
                }
                let snapshot = if self.controllers.contains_key(&session_id) {
                    self.refresh_snapshot(&session_id)?
                } else {
                    snapshot_from_meta(session::meta(&self.home, &session_id)?)
                };
                HostResponse::Snapshot { snapshot }
            }
            HostRequest::SteerMessage {
                session_id,
                text,
                images,
            } => {
                let message = WireSteer { text, images }.to_message(None)?;
                HostResponse::Bool {
                    value: self.push_steer(&session_id, message)?,
                }
            }
            HostRequest::CancelJob { session_id, job_id } => HostResponse::Bool {
                value: self.cancel_job(&session_id, job_id)?,
            },
            HostRequest::PublishEvent { session_id, event } => HostResponse::Event {
                envelope: self.publish_event(&session_id, event),
            },
        };
        Ok(HostDispatch {
            response,
            subscriber: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::protocol::SessionEvent;
    use crate::core::agent::AgentEvent;

    fn hosted() -> (tempfile::TempDir, SessionHost) {
        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path().join("home"));
        let host = SessionHost::new(home, Config::default(), Vec::new());
        (temp, host)
    }

    #[test]
    fn host_creates_sessions_registers_snapshots_and_attaches_clients() {
        let (temp, mut host) = hosted();
        let snapshot = host
            .create_session(
                temp.path(),
                SessionSpec {
                    title: Some("hosted"),
                    tool: Some("bash"),
                    ..SessionSpec::default()
                },
            )
            .unwrap();
        let id = snapshot.session_id.clone();
        assert_eq!(snapshot.title, "hosted");
        assert_eq!(host.list_sessions().len(), 1);
        assert!(host.hosted_session_ids().contains(&id));

        let (response, rx) = host
            .attach(
                AttachRequest {
                    session_id: id.clone(),
                    cursor: None,
                    writer: false,
                },
                None,
            )
            .unwrap();
        assert_eq!(response.snapshot.title, "hosted");
        assert_eq!(response.cursor, 0);

        host.publish_event(
            &id,
            SessionEvent::Agent {
                event: AgentEvent::Notice {
                    message: "hello".to_string(),
                },
            },
        );
        let received = rx.recv().unwrap();
        assert_eq!(received.seq, 1);
        assert!(matches!(received.event, SessionEvent::Agent { .. }));
    }

    #[test]
    fn host_settings_and_rename_update_bus_snapshot() {
        let (temp, mut host) = hosted();
        let snapshot = host
            .create_session(
                temp.path(),
                SessionSpec {
                    title: Some("before"),
                    tool: Some("bash"),
                    ..SessionSpec::default()
                },
            )
            .unwrap();
        let id = snapshot.session_id.clone();
        let updated = host.rename(&id, "after").unwrap();
        assert_eq!(updated.title, "after");
        assert_eq!(host.bus().snapshot(&id).unwrap().title, "after");
        let updated = host.set_model(&id, Some("kimi-k2.5")).unwrap();
        assert_eq!(updated.model.as_deref(), Some("kimi-k2.5"));
        let updated = host.set_effort(&id, Some("high")).unwrap();
        assert_eq!(updated.effort.as_deref(), Some("high"));
        let updated = host.set_tool(&id, "bash").unwrap();
        assert_eq!(updated.tool, "bash");

        // Clients attaching later see the updated snapshot.
        let (response, _rx) = host
            .attach(
                AttachRequest {
                    session_id: id.clone(),
                    cursor: Some(0),
                    writer: false,
                },
                None,
            )
            .unwrap();
        assert_eq!(response.snapshot.title, "after");
        assert_eq!(response.snapshot.model.as_deref(), Some("kimi-k2.5"));
    }

    #[test]
    fn dispatch_roundtrips_requests_over_json_and_routes_attach_subscription() {
        let (temp, mut host) = hosted();
        let create = HostRequest::CreateSession {
            cwd: temp.path().to_string_lossy().into_owned(),
            title: Some("wire".to_string()),
            tool: Some("bash".to_string()),
            model: None,
            effort: None,
            name: None,
            role: None,
        };
        let json = serde_json::to_string(&create).unwrap();
        assert!(json.contains("\"method\":\"create_session\""));
        let back: HostRequest = serde_json::from_str(&json).unwrap();
        let created = host.dispatch(back).unwrap();
        let HostResponse::Snapshot { snapshot } = created.response else {
            panic!("expected snapshot");
        };
        let id = snapshot.session_id;

        let list = host.dispatch(HostRequest::ListSessions).unwrap();
        let HostResponse::Sessions { sessions } = list.response else {
            panic!("expected sessions");
        };
        assert!(sessions.iter().any(|meta| meta.id == id));

        let attached = host
            .dispatch(HostRequest::Attach(AttachRequest {
                session_id: id.clone(),
                cursor: None,
                writer: false,
            }))
            .unwrap();
        assert!(attached.subscriber.is_some());
        let HostResponse::Attached { attach } = attached.response else {
            panic!("expected attached");
        };
        assert_eq!(attach.snapshot.title, "wire");
        let rx = attached.subscriber.unwrap();

        let published = host
            .dispatch(HostRequest::PublishEvent {
                session_id: id.clone(),
                event: SessionEvent::Agent {
                    event: AgentEvent::Notice {
                        message: "wire event".to_string(),
                    },
                },
            })
            .unwrap();
        let HostResponse::Event { envelope } = published.response else {
            panic!("expected event");
        };
        assert_eq!(envelope.seq, 1);
        assert_eq!(rx.recv().unwrap().seq, 1);

        let renamed = host
            .dispatch(HostRequest::Rename {
                session_id: id.clone(),
                title: "renamed".to_string(),
            })
            .unwrap();
        let HostResponse::Snapshot { snapshot } = renamed.response else {
            panic!("expected snapshot");
        };
        assert_eq!(snapshot.title, "renamed");

        // Queueing on an idle session reports false rather than failing.
        let queued = host
            .dispatch(HostRequest::QueueMessage {
                session_id: id.clone(),
                text: "later".to_string(),
                images: Vec::new(),
                id: None,
            })
            .unwrap();
        assert!(matches!(
            queued.response,
            HostResponse::Bool { value: false }
        ));
    }

    #[test]
    fn wire_images_validate_and_prepare_bytes() {
        // 1x1 transparent PNG.
        const PNG_1X1: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
        let image = WireImage {
            data_base64: PNG_1X1.to_string(),
            name: Some("dot.png".to_string()),
        };
        let prepared = image.to_prepared().unwrap();
        assert_eq!(prepared.mime, "image/png");
        assert!(!prepared.bytes.is_empty());
        let back = WireImage::from_prepared(&prepared, image.name.clone());
        assert_eq!(back.data_base64, PNG_1X1);
        assert_eq!(back.name.as_deref(), Some("dot.png"));

        let bad = WireImage {
            data_base64: "not-base64!!!".to_string(),
            name: None,
        };
        assert!(
            bad.to_prepared()
                .unwrap_err()
                .contains("invalid image base64")
        );
    }

    #[test]
    fn tick_publishes_jobs_and_peer_changes() {
        let (temp, mut host) = hosted();
        let snapshot = host
            .create_session(
                temp.path(),
                SessionSpec {
                    title: Some("tick"),
                    tool: Some("bash"),
                    ..SessionSpec::default()
                },
            )
            .unwrap();
        let id = snapshot.session_id.clone();
        let (_response, rx) = host
            .attach(
                AttachRequest {
                    session_id: id.clone(),
                    cursor: None,
                    writer: false,
                },
                None,
            )
            .unwrap();
        let dir = host
            .controllers
            .get(&id)
            .unwrap()
            .session_dir()
            .unwrap()
            .to_path_buf();

        // First tick publishes the initial peers baseline; the next one is quiet.
        host.tick();
        let quiet = host.tick();
        assert_eq!(quiet.published, 0, "no changes on a quiet tick");

        // Write a running job record under the session's jobs directory.
        std::fs::create_dir_all(dir.join("jobs")).unwrap();
        let record = serde_json::json!({
            "id": 7,
            "command": "sleep 5",
            "lifetime": "session",
            "state": "running",
            "exit_code": null,
            "started_ms": crate::peering::now_ms(),
            "finished_ms": null,
            "timeout_s": 0,
            "pid": 4242,
            "start_ticks": null,
            "output": "j0007.out"
        });
        std::fs::write(dir.join("jobs").join("j0007.json"), record.to_string()).unwrap();
        let tick = host.tick();
        assert!(tick.published >= 1, "jobs change published: {tick:?}");
        let mut live = Vec::new();
        while let Ok(envelope) = rx.try_recv() {
            live.push(envelope.event);
        }
        assert!(
            live.iter().any(|event| matches!(
                event,
                SessionEvent::JobsChanged { running }
                    if running.len() == 1 && running[0].id == 7
            )),
            "live events: {live:?}"
        );

        // A peer message to the workspace is discovered on the next tick.
        crate::peering::send_message(host.home().root(), temp.path(), "peer-x", &id, "hello tick")
            .unwrap();
        let tick = host.tick();
        assert!(tick.published >= 1, "peer change published: {tick:?}");
        let mut live = Vec::new();
        while let Ok(envelope) = rx.try_recv() {
            live.push(envelope.event);
        }
        assert!(
            live.iter().any(|event| matches!(
                event,
                SessionEvent::PeersChanged { messages, .. }
                    if messages.iter().any(|message| message.text == "hello tick")
            )),
            "live events: {live:?}"
        );
    }

    #[test]
    fn host_lifecycle_closes_and_removes_sessions() {
        let (temp, mut host) = hosted();
        let id = host
            .create_session(
                temp.path(),
                SessionSpec {
                    title: Some("doomed"),
                    tool: Some("bash"),
                    ..SessionSpec::default()
                },
            )
            .unwrap()
            .session_id;
        host.close_session(&id).unwrap();
        assert!(!host.hosted_session_ids().contains(&id));
        assert!(host.close_session(&id).is_err());
        // Reopen through the host by id.
        let reopened = host.open_session(&id).unwrap();
        assert_eq!(reopened.title, "doomed");
        host.remove_session(&id).unwrap();
        assert!(host.open_session(&id).is_err());
    }
}

//! UI-agnostic per-session controller.
//!
//! Owns the live `Handle`, the active turn task, deferred settings, job
//! tracking and peer inbox state. Frontends drive it through methods instead of
//! holding the handle or spawning turn threads directly; a future daemon can
//! wrap this state machine with an event broadcaster and transport loop.
use crate::app::cell;
use crate::app::context;
use crate::app::history::{SessionHistory, load_session_history};
use crate::app::host::{HostRequest, HostResponse};
use crate::app::jobs::{JobMonitor, JobPoll};
use crate::app::protocol::{SessionSnapshot, WireImage, WireJob, WireSteer};
use crate::app::session::{self, PendingApplyError, PendingSessionSettings};
use crate::app::transport::HostTransport;
use crate::core::code_mode::jobs::{JobControl, JobView};
use crate::core::images::PreparedImage;
use crate::core::metrics::TurnMetrics;
use crate::core::steer::SteerMessage;
use crate::host::{Config, Home, SessionMeta};
use crate::peering::Message;
use crate::runtime::{self, Handle, PeerInbox, TurnTask, WorkerEvent};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Instant;

/// Result of one jobs-strip poll.
#[derive(Clone, Debug, Default)]
pub struct JobPanelRefresh {
    /// True when the visible running-job list changed (or was cleared).
    pub changed: bool,
    /// Jobs that transitioned from running to finished (or appeared fresh).
    pub newly_finished: Vec<JobView>,
}

/// Convert prepared images into wire image payloads.
fn wire_images(images: &[PreparedImage]) -> Vec<WireImage> {
    images
        .iter()
        .enumerate()
        .map(|(index, image)| WireImage::from_prepared(image, Some(format!("image-{}", index + 1))))
        .collect()
}

/// Map a wire job projection back into the view model used by local polls.
fn wire_job_to_view(job: &WireJob) -> JobView {
    JobView {
        id: job.id,
        command: job.command.clone(),
        state: match job.state.as_str() {
            "running" => "running",
            "exited" => "exited",
            "timed_out" => "timed_out",
            "cancelled" => "cancelled",
            "lost" => "lost",
            _ => "lost",
        },
        lifetime: job.lifetime,
        exit_code: job.exit_code,
        pid: job.pid,
        elapsed_s: job.elapsed_s,
        finished_at_ms: job.finished_at_ms,
        output_path: PathBuf::from(&job.output_path),
    }
}

#[derive(Default)]
pub struct SessionController {
    handle: Option<Handle>,
    turn: Option<TurnTask>,
    pending: PendingSessionSettings,
    session_id: Option<String>,
    cached_meta: Option<SessionMeta>,
    cached_dir: Option<PathBuf>,
    cached_tools: Vec<String>,
    jobs_control: Option<JobControl>,
    job_monitor: JobMonitor,
    jobs_running: Vec<JobView>,
    peer_inbox: PeerInbox,
    peer_alerts: Vec<String>,
    /// Whether the peer display baseline has been seeded (remote mode seeds
    /// from the server's `readIds` on the first peers refresh).
    peer_seeded: bool,
    /// When set, session mutations and turn lifecycle go through a host
    /// transport (daemon) instead of a locally held `Handle`.
    transport: Option<Arc<dyn HostTransport>>,
    /// Start time of the remote turn tracked through the transport.
    remote_started: Option<Instant>,
}

impl SessionController {
    pub fn new() -> Self {
        Self::default()
    }

    // ---- handle / turn lifecycle ----

    pub fn has_handle(&self) -> bool {
        self.handle.is_some() || self.transport.is_some()
    }

    /// True when a session is installed (idle handle or a turn/user cell in flight).
    pub fn has_live_session(&self) -> bool {
        self.handle.is_some() || self.turn.is_some() || self.transport.is_some()
    }

    /// True when this controller drives a daemon-hosted session.
    pub fn is_remote(&self) -> bool {
        self.transport.is_some()
    }

    pub fn is_running(&self) -> bool {
        self.turn.is_some() || self.remote_started.is_some()
    }

    pub fn turn_started(&self) -> Option<Instant> {
        self.turn
            .as_ref()
            .map(|turn| turn.started)
            .or(self.remote_started)
    }

    pub fn session_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }

    pub fn session_meta(&self) -> Option<&SessionMeta> {
        self.handle
            .as_ref()
            .map(|handle| &handle.session.meta)
            .or(self.cached_meta.as_ref())
    }

    pub fn session_dir(&self) -> Option<&Path> {
        self.handle
            .as_ref()
            .map(|handle| handle.session.dir.as_path())
            .or(self.cached_dir.as_deref())
    }

    pub fn cached_session_dir(&self) -> Option<PathBuf> {
        self.cached_dir.clone()
    }

    pub fn cached_session_meta(&self) -> Option<&SessionMeta> {
        self.cached_meta.as_ref()
    }

    pub fn session_workspace(&self) -> Option<&Path> {
        self.session_meta().map(|meta| Path::new(&meta.cwd))
    }

    pub fn identity(&self) -> Option<(Option<String>, Option<String>)> {
        if let Some(handle) = self.handle.as_ref() {
            return Some(session::identity(&handle.session));
        }
        self.cached_meta
            .as_ref()
            .map(|meta| (meta.name.clone(), meta.role.clone()))
    }

    /// Serializable snapshot for a transport client (works even while the
    /// handle is moved into a running turn thread).
    pub fn protocol_snapshot(&self) -> Option<SessionSnapshot> {
        let meta = self
            .handle
            .as_ref()
            .map(|handle| &handle.session.meta)
            .or(self.cached_meta.as_ref())?;
        let history = self
            .cached_dir
            .as_deref()
            .map(crate::app::history::load_session_history);
        Some(SessionSnapshot {
            session_id: meta.id.clone(),
            title: meta.title.clone(),
            cwd: meta.cwd.clone(),
            tool: meta.tool.clone(),
            model: meta.model.clone(),
            effort: meta.reasoning_effort.clone(),
            name: meta.name.clone(),
            role: meta.role.clone(),
            context_window_override: meta.context_window_override,
            archived: meta.archived,
            tools: self.cached_tools.clone(),
            running: self.is_running(),
            jobs_running: self.jobs_running.iter().map(WireJob::from).collect(),
            peer_alerts: self.peer_alerts.clone(),
            history,
        })
    }

    /// Install a handle returned from session creation/open or a finished turn.
    /// Applies deferred settings; optionally seeds peer display state.
    fn sync_cached_meta(&mut self) {
        if let Some(handle) = &self.handle {
            self.cached_meta = Some(handle.session.meta.clone());
            self.cached_dir = Some(handle.session.dir.clone());
        }
    }

    /// Install a daemon-hosted session snapshot. Mutations, turns and all
    /// read-only views (history/context/jobs/peers/stats) go through
    /// `transport`; the frontend never reads session files directly.
    pub fn install_remote(
        &mut self,
        snapshot: &SessionSnapshot,
        home: &Home,
        transport: Arc<dyn HostTransport>,
        seed_peers: bool,
    ) {
        let id = snapshot.session_id.clone();
        let changed = self.session_id.as_deref() != Some(id.as_str());
        let dir = home.session_dir(&id);
        self.cached_meta = Some(SessionMeta {
            id: id.clone(),
            title: snapshot.title.clone(),
            cwd: snapshot.cwd.clone(),
            name: snapshot.name.clone(),
            role: snapshot.role.clone(),
            created_at_ms: 0,
            updated_at_ms: 0,
            tool: snapshot.tool.clone(),
            model: snapshot.model.clone(),
            reasoning_effort: snapshot.effort.clone(),
            context_window_override: snapshot.context_window_override,
            turns: 0,
            calls: 0,
            archived: snapshot.archived,
            title_auto: false,
            running: false,
        });
        self.cached_dir = Some(dir.clone());
        self.cached_tools = snapshot.tools.clone();
        self.jobs_running = snapshot.jobs_running.iter().map(wire_job_to_view).collect();
        self.peer_alerts = snapshot.peer_alerts.clone();
        if changed {
            self.job_monitor.reset();
            self.peer_inbox = PeerInbox::default();
            self.peer_seeded = false;
        }
        self.session_id = Some(id.clone());
        // Peer display state is seeded from the server's peers snapshot on the
        // first refresh (see `refresh_peers_remote`), not by reading disk.
        let _ = (home, seed_peers);
        self.transport = Some(transport);
        self.remote_started = if snapshot.running {
            Some(Instant::now())
        } else {
            None
        };
    }

    /// Apply a fresh snapshot (for example after another client changed the
    /// session or after a reconnect) without dropping the transport.
    pub fn apply_remote_snapshot(&mut self, snapshot: &SessionSnapshot) {
        if let Some(meta) = self.cached_meta.as_mut() {
            meta.title = snapshot.title.clone();
            meta.tool = snapshot.tool.clone();
            meta.model = snapshot.model.clone();
            meta.reasoning_effort = snapshot.effort.clone();
            meta.name = snapshot.name.clone();
            meta.role = snapshot.role.clone();
            meta.context_window_override = snapshot.context_window_override;
            meta.archived = snapshot.archived;
        }
        self.cached_tools = snapshot.tools.clone();
        self.jobs_running = snapshot.jobs_running.iter().map(wire_job_to_view).collect();
        self.peer_alerts = snapshot.peer_alerts.clone();
        if snapshot.running && self.remote_started.is_none() {
            self.remote_started = Some(Instant::now());
        } else if !snapshot.running {
            self.remote_started = None;
        }
    }

    /// Mark a remote turn as started (our submit or another client's
    /// `TurnStarted` event).
    pub fn note_remote_turn_started(&mut self) {
        if self.transport.is_some() && self.remote_started.is_none() {
            self.remote_started = Some(Instant::now());
        }
    }

    /// Mark a remote turn as finished.
    pub fn note_remote_turn_finished(&mut self) {
        self.remote_started = None;
    }

    /// Replace the remote jobs list from a `JobsChanged` event.
    pub fn set_remote_jobs(&mut self, running: &[WireJob]) {
        self.jobs_running = running.iter().map(wire_job_to_view).collect();
    }

    fn require_session_id(&self) -> Result<String, String> {
        self.session_id
            .clone()
            .ok_or_else(|| "No active session".to_string())
    }

    fn require_session_dir(&self) -> Result<PathBuf, String> {
        self.cached_dir
            .clone()
            .or_else(|| self.session_dir().map(Path::to_path_buf))
            .ok_or_else(|| "No active session".to_string())
    }

    fn remote_request(&self, request: HostRequest) -> Result<HostResponse, String> {
        let Some(transport) = self.transport.as_ref() else {
            return Err("No active session".to_string());
        };
        transport.request(request)
    }

    fn remote_snapshot_request(&mut self, request: HostRequest) -> Result<(), String> {
        let response = self.remote_request(request)?;
        if let HostResponse::Snapshot { snapshot } = response {
            self.apply_remote_snapshot(&snapshot);
        }
        Ok(())
    }

    pub fn install_handle(
        &mut self,
        mut handle: Handle,
        home: &Home,
        seed_peers: bool,
    ) -> Vec<PendingApplyError> {
        let session_id = handle.session.meta.id.clone();
        let changed = self.session_id.as_deref() != Some(session_id.as_str());
        self.cached_meta = Some(handle.session.meta.clone());
        self.cached_dir = Some(handle.session.dir.clone());
        self.cached_tools = handle.runtime.manifests().keys().cloned().collect();
        if changed {
            self.job_monitor.reset();
            self.jobs_running.clear();
        }
        let errors = self.pending.apply(&mut handle.session);
        self.jobs_control = Some(handle.runtime.jobs_control());
        self.session_id = Some(session_id);
        if seed_peers {
            self.peer_inbox = PeerInbox::seed_session(home, &handle.session);
            self.peer_seeded = true;
        }
        self.handle = Some(handle);
        errors
    }

    /// Release the session lock/handle (used when dropping/closing a session).
    pub fn take_handle(&mut self) -> Option<Handle> {
        self.jobs_control = None;
        self.job_monitor.reset();
        self.jobs_running.clear();
        self.session_id = None;
        self.cached_meta = None;
        self.cached_dir = None;
        self.cached_tools.clear();
        self.transport = None;
        self.remote_started = None;
        self.peer_seeded = false;
        self.handle.take()
    }

    pub fn take_turn(&mut self) -> Option<TurnTask> {
        self.turn.take()
    }

    pub fn cancel_turn(&self) {
        if let Some(turn) = &self.turn {
            turn.cancel.cancel();
            return;
        }
        if let (Some(transport), Some(session_id)) =
            (self.transport.as_ref(), self.session_id.as_ref())
        {
            let _ = transport.request(HostRequest::CancelTurn {
                session_id: session_id.clone(),
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_turn(
        &mut self,
        home: &Home,
        config: &Config,
        text: String,
        images: Vec<PreparedImage>,
        pending_steers: Vec<SteerMessage>,
        queued: Vec<SteerMessage>,
        tx: Sender<WorkerEvent>,
    ) -> Result<(), String> {
        if let Some(transport) = self.transport.clone() {
            let session_id = self
                .session_id
                .clone()
                .ok_or_else(|| "No active session".to_string())?;
            let mut wire_images = Vec::with_capacity(images.len());
            for (index, image) in images.iter().enumerate() {
                wire_images.push(WireImage::from_prepared(
                    image,
                    Some(format!("image-{}", index + 1)),
                ));
            }
            let mut steers = Vec::new();
            for message in pending_steers.into_iter().chain(queued) {
                let mut wire_images = Vec::with_capacity(message.images.len());
                for (index, image) in message.images.iter().enumerate() {
                    wire_images.push(WireImage::from_prepared(
                        &image,
                        Some(format!("image-{}", index + 1)),
                    ));
                }
                steers.push(WireSteer {
                    text: message.text,
                    images: wire_images,
                });
            }
            let response = transport.request(HostRequest::SubmitTurn {
                session_id,
                text,
                images: wire_images,
                steers,
            })?;
            match response {
                HostResponse::TurnSubmitted { ahead } => {
                    if ahead == 0 {
                        self.remote_started = Some(Instant::now());
                    }
                    Ok(())
                }
                other => Err(format!("unexpected submit response: {other:?}")),
            }
        } else {
            self.start_local_turn(home, config, text, images, pending_steers, queued, tx)
        }
    }

    fn start_local_turn(
        &mut self,
        home: &Home,
        config: &Config,
        text: String,
        images: Vec<PreparedImage>,
        pending_steers: Vec<SteerMessage>,
        queued: Vec<SteerMessage>,
        tx: Sender<WorkerEvent>,
    ) -> Result<(), String> {
        let Some(handle) = self.handle.take() else {
            return Err("No active session".to_string());
        };
        let task = runtime::spawn_turn(
            handle,
            home.clone(),
            config.clone(),
            text,
            images,
            pending_steers,
            queued,
            tx,
        );
        self.turn = Some(task);
        Ok(())
    }

    pub fn supports_tool(&self, tool: &str) -> bool {
        if let Some(handle) = self.handle.as_ref() {
            return cell::supports_tool(handle, tool);
        }
        if self.transport.is_some() {
            return tool == "auto" || self.cached_tools.iter().any(|name| name == tool);
        }
        false
    }

    /// Start `/run <tool> <code>` in a background thread owned by the controller.
    pub fn start_user_cell(
        &mut self,
        tool: String,
        code: String,
        call_id: String,
        tx: Sender<WorkerEvent>,
    ) -> Result<(), String> {
        if let Some(transport) = self.transport.clone() {
            let session_id = self
                .session_id
                .clone()
                .ok_or_else(|| "No active session".to_string())?;
            transport.request(HostRequest::RunCell {
                session_id,
                tool,
                code,
                call_id,
            })?;
            self.remote_started = Some(Instant::now());
            return Ok(());
        }
        let Some(mut handle) = self.handle.take() else {
            return Err("No active session".to_string());
        };
        let cancel = crate::core::cancel::CancelToken::new();
        let cancel_thread = cancel.clone();
        let started = Instant::now();
        let join = std::thread::spawn(move || {
            let cell = cell::execute_user_cell(&mut handle, &tool, &code, &call_id, &cancel_thread);
            let _ = tx.send(WorkerEvent::UserCell {
                handle: Box::new(handle),
                cell: Box::new(cell),
            });
        });
        self.turn = Some(TurnTask {
            cancel,
            steer: None,
            queue: None,
            started,
            _join: join,
        });
        Ok(())
    }

    // ---- queued follow-ups / steer ----

    pub fn queue_message(&self, message: SteerMessage) -> bool {
        if let Some(queue) = self.turn.as_ref().and_then(|turn| turn.queue.clone()) {
            queue.push(message);
            return true;
        }
        if let Some(transport) = self.transport.as_ref()
            && let Some(session_id) = self.session_id.clone()
        {
            let images = wire_images(&message.images);
            return transport
                .request(HostRequest::QueueMessage {
                    session_id,
                    text: message.text,
                    images,
                    id: message.id,
                })
                .ok()
                .is_some_and(|response| matches!(response, HostResponse::Bool { value: true }));
        }
        false
    }

    pub fn remove_queued_id(&self, id: u64) {
        if let Some(queue) = self.turn.as_ref().and_then(|turn| turn.queue.clone()) {
            queue.remove_id(id);
            return;
        }
        if let Some(transport) = self.transport.as_ref()
            && let Some(session_id) = self.session_id.clone()
        {
            let _ = transport.request(HostRequest::RemoveQueued { session_id, id });
        }
    }

    #[allow(dead_code)]
    pub fn move_queued_id(&self, id: u64, delta: isize) -> Option<usize> {
        self.turn
            .as_ref()
            .and_then(|turn| turn.queue.clone())
            .and_then(|queue| queue.move_id(id, delta))
    }

    pub fn can_steer(&self) -> bool {
        if self.turn.is_some() {
            return self.turn.as_ref().is_some_and(|turn| turn.steer.is_some());
        }
        self.transport.is_some() && self.is_running()
    }

    pub fn push_steer(&self, message: SteerMessage) -> bool {
        if let Some(steer) = self.turn.as_ref().and_then(|turn| turn.steer.clone()) {
            steer.push(message);
            return true;
        }
        if let Some(transport) = self.transport.as_ref()
            && let Some(session_id) = self.session_id.clone()
        {
            let images = wire_images(&message.images);
            return transport
                .request(HostRequest::SteerMessage {
                    session_id,
                    text: message.text,
                    images,
                })
                .ok()
                .is_some_and(|response| matches!(response, HostResponse::Bool { value: true }));
        }
        false
    }

    // ---- settings (immediate when idle, deferred while a turn runs) ----

    pub fn pending_settings(&self) -> &PendingSessionSettings {
        &self.pending
    }

    pub fn set_model(&mut self, model: Option<&str>) -> Result<bool, String> {
        if let Some(handle) = self.handle.as_mut() {
            session::set_model(&mut handle.session, model)?;
            self.sync_cached_meta();
            Ok(true)
        } else if self.transport.is_some() {
            let session_id = self.require_session_id()?;
            self.remote_snapshot_request(HostRequest::SetModel {
                session_id,
                model: model.map(ToString::to_string),
            })?;
            Ok(!self.is_running())
        } else {
            self.pending.model = Some(model.map(ToString::to_string));
            Ok(false)
        }
    }

    pub fn set_effort(
        &mut self,
        effort: Option<&str>,
        session_dir: Option<&Path>,
    ) -> Result<bool, String> {
        if let Some(handle) = self.handle.as_mut() {
            session::set_effort(&mut handle.session, effort)?;
            self.sync_cached_meta();
            Ok(true)
        } else if self.transport.is_some() {
            let session_id = self.require_session_id()?;
            self.remote_snapshot_request(HostRequest::SetEffort {
                session_id,
                effort: effort.map(ToString::to_string),
            })?;
            if let Some(dir) = session_dir {
                session::clear_effort_file(dir);
            }
            Ok(!self.is_running())
        } else {
            self.pending.effort = Some(effort.map(ToString::to_string));
            if let Some(dir) = session_dir {
                session::clear_effort_file(dir);
            }
            Ok(false)
        }
    }

    pub fn set_tool(&mut self, tool: &str) -> Result<bool, String> {
        if let Some(handle) = self.handle.as_mut() {
            session::set_tool(&mut handle.session, tool)?;
            self.sync_cached_meta();
            Ok(true)
        } else if self.transport.is_some() {
            let session_id = self.require_session_id()?;
            self.remote_snapshot_request(HostRequest::SetTool {
                session_id,
                tool: tool.to_string(),
            })?;
            Ok(!self.is_running())
        } else {
            self.pending.tool = Some(tool.to_string());
            Ok(false)
        }
    }

    pub fn set_identity(&mut self, name: Option<&str>, role: Option<&str>) -> Result<(), String> {
        if let Some(handle) = self.handle.as_mut() {
            session::set_identity(&mut handle.session, name, role)?;
            self.sync_cached_meta();
            return Ok(());
        }
        if self.transport.is_some() {
            let session_id = self.require_session_id()?;
            return self.remote_snapshot_request(HostRequest::SetIdentity {
                session_id,
                name: name.map(ToString::to_string),
                role: role.map(ToString::to_string),
            });
        }
        Err("No active session".to_string())
    }

    pub fn set_context_window(&mut self, window: Option<u64>) -> Result<bool, String> {
        if let Some(handle) = self.handle.as_mut() {
            session::set_context_window(&mut handle.session, window)?;
            self.sync_cached_meta();
            Ok(true)
        } else if self.transport.is_some() {
            let session_id = self.require_session_id()?;
            self.remote_snapshot_request(HostRequest::SetContextWindow { session_id, window })?;
            Ok(!self.is_running())
        } else {
            self.pending.window = Some(window);
            Ok(false)
        }
    }

    pub fn rename(&mut self, title: &str) -> Result<(), String> {
        if let Some(handle) = self.handle.as_mut() {
            session::rename(&mut handle.session, title)?;
            self.sync_cached_meta();
            return Ok(());
        }
        if self.transport.is_some() {
            let session_id = self.require_session_id()?;
            return self.remote_snapshot_request(HostRequest::Rename {
                session_id,
                title: title.to_string(),
            });
        }
        Err("No active session".to_string())
    }

    pub fn archive_current(&mut self, archived: bool) -> Result<(), String> {
        if let Some(handle) = self.handle.as_mut() {
            session::archive_current(&mut handle.session, archived)?;
            self.sync_cached_meta();
            return Ok(());
        }
        if self.transport.is_some() {
            if self.is_running() {
                return Err("Wait for the current turn to finish".to_string());
            }
            let session_id = self.require_session_id()?;
            return self.remote_snapshot_request(HostRequest::ArchiveSession {
                session_id,
                archived,
            });
        }
        Err("Wait for the current turn to finish".to_string())
    }

    // ---- context operations ----

    pub fn refresh_context_items(
        &self,
        session_dir: &Path,
    ) -> Result<Vec<serde_json::Value>, String> {
        context::read_items(session_dir)
    }

    pub fn drop_context_item(&mut self, index: usize) -> Result<(), String> {
        if let Some(handle) = self.handle.as_mut() {
            return context::drop_item(&mut handle.session, index);
        }
        if self.transport.is_some() {
            if self.is_running() {
                return Err(
                    "Wait for the current turn to finish before editing context".to_string()
                );
            }
            let session_id = self.require_session_id()?;
            return self
                .remote_snapshot_request(HostRequest::DropContextItem { session_id, index });
        }
        Err("Wait for the current turn to finish before editing context".to_string())
    }

    pub fn restore_context(&mut self) -> Result<SessionHistory, String> {
        if let Some(handle) = self.handle.as_mut() {
            context::restore(&mut handle.session)?;
            return Ok(load_session_history(&handle.session.dir));
        }
        if self.transport.is_some() {
            if self.is_running() {
                return Err(
                    "Wait for the current turn to finish before restoring context".to_string(),
                );
            }
            let session_id = self.require_session_id()?;
            self.remote_snapshot_request(HostRequest::RestoreContext { session_id })?;
            let dir = self.require_session_dir()?;
            return Ok(load_session_history(&dir));
        }
        Err("Wait for the current turn to finish before restoring context".to_string())
    }

    pub fn clear_context(&mut self) -> Result<(), String> {
        if let Some(handle) = self.handle.as_mut() {
            return context::clear(&mut handle.session);
        }
        if self.transport.is_some() {
            if self.is_running() {
                return Err(
                    "Wait for the current turn to finish before clearing context".to_string(),
                );
            }
            let session_id = self.require_session_id()?;
            return self.remote_snapshot_request(HostRequest::ClearContext { session_id });
        }
        Err("Wait for the current turn to finish before clearing context".to_string())
    }

    // ---- jobs ----

    pub fn jobs_running(&self) -> &[JobView] {
        &self.jobs_running
    }

    pub fn refresh_jobs_panel(&mut self, dir: Option<&Path>, now_ms: u64) -> JobPanelRefresh {
        let Some(dir) = dir else {
            let changed = !self.jobs_running.is_empty();
            self.jobs_running.clear();
            self.job_monitor.reset();
            return JobPanelRefresh {
                changed,
                newly_finished: Vec::new(),
            };
        };
        let poll = self.job_monitor.refresh(dir, now_ms);
        self.apply_job_poll(poll)
    }

    /// Apply a jobs list fetched from the server (`jobs/read`) without reading
    /// the session directory.
    pub fn refresh_jobs_panel_remote(
        &mut self,
        jobs: Vec<WireJob>,
        now_ms: u64,
    ) -> JobPanelRefresh {
        let jobs: Vec<JobView> = jobs.iter().map(wire_job_to_view).collect();
        let poll = self.job_monitor.refresh_jobs(jobs, now_ms);
        self.apply_job_poll(poll)
    }

    fn apply_job_poll(&mut self, poll: JobPoll) -> JobPanelRefresh {
        let JobPoll {
            running,
            newly_finished,
        } = poll;
        let changed = self.jobs_running.len() != running.len()
            || self.jobs_running.iter().zip(&running).any(|(old, new)| {
                old.id != new.id
                    || old.state != new.state
                    || old.elapsed_s != new.elapsed_s
                    || old.command != new.command
                    || old.lifetime != new.lifetime
            });
        self.jobs_running = running;
        JobPanelRefresh {
            changed,
            newly_finished,
        }
    }

    /// Read the current transcript context through the server transport.
    pub fn remote_context_items(
        &self,
        session_id: &str,
    ) -> Result<crate::app::protocol::ContextSnapshot, String> {
        match self.remote_request(HostRequest::Context {
            session_id: session_id.to_string(),
        })? {
            HostResponse::Context { context } => Ok(context),
            other => Err(format!("unexpected context response: {other:?}")),
        }
    }

    /// List managed jobs through the server transport.
    pub fn remote_jobs(&self, session_id: &str) -> Result<Vec<WireJob>, String> {
        match self.remote_request(HostRequest::Jobs {
            session_id: session_id.to_string(),
        })? {
            HostResponse::Jobs { jobs } => Ok(jobs),
            other => Err(format!("unexpected jobs response: {other:?}")),
        }
    }

    /// List managed jobs as view models through the server transport.
    pub fn remote_job_views(&self, session_id: &str) -> Result<Vec<JobView>, String> {
        Ok(self
            .remote_jobs(session_id)?
            .iter()
            .map(wire_job_to_view)
            .collect())
    }

    /// Tail one managed job's output through the server transport.
    pub fn remote_job_tail(
        &self,
        session_id: &str,
        job_id: u64,
        lines: usize,
    ) -> Result<(String, bool), String> {
        match self.remote_request(HostRequest::JobTail {
            session_id: session_id.to_string(),
            job_id,
            lines: Some(lines),
        })? {
            HostResponse::JobOutput { text, truncated } => Ok((text, truncated)),
            other => Err(format!("unexpected job tail response: {other:?}")),
        }
    }

    /// Read peers through the server transport.
    pub fn remote_peers(&self, session_id: &str) -> Result<HostResponse, String> {
        self.remote_request(HostRequest::Peers {
            session_id: session_id.to_string(),
        })
    }

    /// Read per-session stats scopes (plus the aggregate) through the server
    /// transport.
    pub fn remote_stats_scopes(
        &self,
        session_id: &str,
    ) -> Result<
        (
            crate::core::metrics::StatsSummary,
            Vec<crate::app::stats::SessionStatsScope>,
        ),
        String,
    > {
        match self.remote_request(HostRequest::StatsScopes {
            session_id: session_id.to_string(),
        })? {
            HostResponse::StatsScopes { summary, scopes } => Ok((summary, scopes)),
            other => Err(format!("unexpected stats scopes response: {other:?}")),
        }
    }

    /// Read session metric records through the server transport.
    pub fn remote_stats_records(&self, session_id: &str) -> Result<Vec<TurnMetrics>, String> {
        match self.remote_request(HostRequest::Stats {
            session: Some(session_id.to_string()),
            cwd: None,
        })? {
            HostResponse::Stats { records, .. } => Ok(records),
            other => Err(format!("unexpected stats response: {other:?}")),
        }
    }

    pub fn reset_jobs(&mut self) {
        self.job_monitor.reset();
        self.jobs_running.clear();
    }

    pub fn cancel_job(&self, id: u64) -> bool {
        if let Some(control) = self.jobs_control.clone() {
            crate::app::jobs::cancel(&control, id);
            return true;
        }
        if let Some(transport) = self.transport.as_ref()
            && let Some(session_id) = self.session_id.clone()
        {
            return transport
                .request(HostRequest::CancelJob {
                    session_id,
                    job_id: id,
                })
                .ok()
                .is_some_and(|response| matches!(response, HostResponse::Bool { value: true }));
        }
        false
    }

    // ---- peers ----

    pub fn peer_inbox(&self) -> &PeerInbox {
        &self.peer_inbox
    }

    pub fn peer_alerts(&self) -> &[String] {
        &self.peer_alerts
    }

    pub fn push_peer_alert(&mut self, alert: String) {
        self.peer_alerts.push(alert);
        if self.peer_alerts.len() > 20 {
            self.peer_alerts.remove(0);
        }
    }

    pub fn clear_peer_state(&mut self) {
        self.peer_inbox.members.clear();
        self.peer_inbox.messages.clear();
    }

    pub fn refresh_peers(
        &mut self,
        home: &Home,
        workspace: &Path,
        session_id: &str,
    ) -> (Vec<Message>, bool) {
        self.peer_inbox.refresh(home, workspace, session_id)
    }

    /// Apply a peers snapshot fetched through the server transport. The first
    /// call seeds the display baseline from `read_ids` so read history is not
    /// replayed as new.
    pub fn refresh_peers_remote(
        &mut self,
        members: Vec<crate::peering::MemberInfo>,
        messages: Vec<Message>,
        alerts: Vec<String>,
        read_ids: Vec<String>,
    ) -> (Vec<Message>, bool) {
        if !self.peer_seeded {
            self.peer_inbox.seed_from_read_ids(&read_ids);
            self.peer_seeded = true;
        } else {
            self.peer_inbox.set_read_ids(&read_ids);
        }
        for alert in alerts {
            if !self.peer_alerts.contains(&alert) {
                self.push_peer_alert(alert);
            }
        }
        self.peer_inbox.apply_remote(members, messages)
    }

    pub fn next_peer_wake(&mut self, max_turns: u32, session_dir: &Path) -> Option<Message> {
        self.peer_inbox
            .next_wake(self.is_running(), max_turns, session_dir)
    }

    /// Remote variant that uses the cached server-reported read state instead
    /// of reading `seen.json`.
    pub fn next_peer_wake_remote(&mut self, max_turns: u32) -> Option<Message> {
        self.peer_inbox
            .next_wake_cached(self.is_running(), max_turns)
    }

    pub fn reset_wake_budget(&mut self) {
        self.peer_inbox.reset_wake_budget();
    }

    // ---- tests ----

    #[cfg(test)]
    pub(crate) fn set_jobs_running_for_test(&mut self, jobs: Vec<JobView>) {
        self.jobs_running = jobs;
    }

    #[cfg(test)]
    pub(crate) fn set_jobs_control_for_test(&mut self, control: Option<JobControl>) {
        self.jobs_control = control;
    }

    #[cfg(test)]
    pub(crate) fn set_running_for_test(&mut self, turn: TurnTask) {
        self.turn = Some(turn);
    }

    #[cfg(test)]
    pub(crate) fn peer_inbox_mut_for_test(&mut self) -> &mut PeerInbox {
        &mut self.peer_inbox
    }
}

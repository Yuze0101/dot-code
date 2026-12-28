//! UI-agnostic per-session controller.
//!
//! Owns the live `Handle`, the active turn task, deferred settings, job
//! tracking and peer inbox state. Frontends drive it through methods instead of
//! holding the handle or spawning turn threads directly; a future daemon can
//! wrap this state machine with an event broadcaster and transport loop.
use crate::app::cell;
use crate::app::context;
use crate::app::history::{SessionHistory, load_session_history};
use crate::app::jobs::{JobMonitor, JobPoll};
use crate::app::protocol::{SessionSnapshot, WireJob};
use crate::app::session::{self, PendingApplyError, PendingSessionSettings};
use crate::core::code_mode::jobs::{JobControl, JobView};
use crate::core::images::PreparedImage;
use crate::core::steer::SteerMessage;
use crate::host::{Config, Home, SessionMeta};
use crate::peering::Message;
use crate::runtime::{self, Handle, PeerInbox, TurnTask, WorkerEvent};
use std::path::{Path, PathBuf};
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
}

impl SessionController {
    pub fn new() -> Self {
        Self::default()
    }

    // ---- handle / turn lifecycle ----

    pub fn has_handle(&self) -> bool {
        self.handle.is_some()
    }

    /// True when a session is installed (idle handle or a turn/user cell in flight).
    pub fn has_live_session(&self) -> bool {
        self.handle.is_some() || self.turn.is_some()
    }

    pub fn is_running(&self) -> bool {
        self.turn.is_some()
    }

    pub fn turn_started(&self) -> Option<Instant> {
        self.turn.as_ref().map(|turn| turn.started)
    }

    pub fn session_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }

    pub fn session_meta(&self) -> Option<&SessionMeta> {
        self.handle.as_ref().map(|handle| &handle.session.meta)
    }

    pub fn session_dir(&self) -> Option<&Path> {
        self.handle
            .as_ref()
            .map(|handle| handle.session.dir.as_path())
    }

    pub fn cached_session_dir(&self) -> Option<PathBuf> {
        self.cached_dir.clone()
    }

    pub fn cached_session_meta(&self) -> Option<&SessionMeta> {
        self.cached_meta.as_ref()
    }

    pub fn session_workspace(&self) -> Option<&Path> {
        self.handle
            .as_ref()
            .map(|handle| Path::new(&handle.session.meta.cwd))
    }

    pub fn identity(&self) -> Option<(Option<String>, Option<String>)> {
        self.handle
            .as_ref()
            .map(|handle| session::identity(&handle.session))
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
        self.handle.take()
    }

    pub fn take_turn(&mut self) -> Option<TurnTask> {
        self.turn.take()
    }

    pub fn cancel_turn(&self) {
        if let Some(turn) = &self.turn {
            turn.cancel.cancel();
        }
    }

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
        self.handle
            .as_ref()
            .is_some_and(|handle| cell::supports_tool(handle, tool))
    }

    /// Start `/run <tool> <code>` in a background thread owned by the controller.
    pub fn start_user_cell(
        &mut self,
        tool: String,
        code: String,
        call_id: String,
        tx: Sender<WorkerEvent>,
    ) -> Result<(), String> {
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
            true
        } else {
            false
        }
    }

    pub fn remove_queued_id(&self, id: u64) {
        if let Some(queue) = self.turn.as_ref().and_then(|turn| turn.queue.clone()) {
            queue.remove_id(id);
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
        self.turn.as_ref().is_some_and(|turn| turn.steer.is_some())
    }

    pub fn push_steer(&self, message: SteerMessage) -> bool {
        if let Some(steer) = self.turn.as_ref().and_then(|turn| turn.steer.clone()) {
            steer.push(message);
            true
        } else {
            false
        }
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
        } else {
            self.pending.tool = Some(tool.to_string());
            Ok(false)
        }
    }

    pub fn set_identity(&mut self, name: Option<&str>, role: Option<&str>) -> Result<(), String> {
        let Some(handle) = self.handle.as_mut() else {
            return Err("No active session".to_string());
        };
        session::set_identity(&mut handle.session, name, role)?;
        self.sync_cached_meta();
        Ok(())
    }

    pub fn set_context_window(&mut self, window: Option<u64>) -> Result<bool, String> {
        if let Some(handle) = self.handle.as_mut() {
            session::set_context_window(&mut handle.session, window)?;
            self.sync_cached_meta();
            Ok(true)
        } else {
            self.pending.window = Some(window);
            Ok(false)
        }
    }

    pub fn rename(&mut self, title: &str) -> Result<(), String> {
        let Some(handle) = self.handle.as_mut() else {
            return Err("No active session".to_string());
        };
        session::rename(&mut handle.session, title)?;
        self.sync_cached_meta();
        Ok(())
    }

    pub fn archive_current(&mut self, archived: bool) -> Result<(), String> {
        let Some(handle) = self.handle.as_mut() else {
            return Err("Wait for the current turn to finish".to_string());
        };
        session::archive_current(&mut handle.session, archived)?;
        self.sync_cached_meta();
        Ok(())
    }

    // ---- context operations ----

    pub fn refresh_context_items(
        &self,
        session_dir: &Path,
    ) -> Result<Vec<serde_json::Value>, String> {
        context::read_items(session_dir)
    }

    pub fn drop_context_item(&mut self, index: usize) -> Result<(), String> {
        let Some(handle) = self.handle.as_mut() else {
            return Err("Wait for the current turn to finish before editing context".to_string());
        };
        context::drop_item(&mut handle.session, index)
    }

    pub fn restore_context(&mut self) -> Result<SessionHistory, String> {
        let Some(handle) = self.handle.as_mut() else {
            return Err("Wait for the current turn to finish before restoring context".to_string());
        };
        context::restore(&mut handle.session)?;
        Ok(load_session_history(&handle.session.dir))
    }

    pub fn clear_context(&mut self) -> Result<(), String> {
        let Some(handle) = self.handle.as_mut() else {
            return Err("Wait for the current turn to finish before clearing context".to_string());
        };
        context::clear(&mut handle.session)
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
        let JobPoll {
            running,
            newly_finished,
        } = self.job_monitor.refresh(dir, now_ms);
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

    pub fn reset_jobs(&mut self) {
        self.job_monitor.reset();
        self.jobs_running.clear();
    }

    pub fn cancel_job(&self, id: u64) -> bool {
        let Some(control) = self.jobs_control.clone() else {
            return false;
        };
        crate::app::jobs::cancel(&control, id);
        true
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

    pub fn next_peer_wake(&mut self, max_turns: u32, session_dir: &Path) -> Option<Message> {
        self.peer_inbox
            .next_wake(self.is_running(), max_turns, session_dir)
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

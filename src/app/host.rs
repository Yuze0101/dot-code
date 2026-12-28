//! Transport-agnostic session host: the in-process half of a future local
//! daemon. It owns hosted session controllers, registers snapshots with the
//! event bus, pumps worker-thread events into ordered session streams, and
//! exposes the application commands a transport layer (Unix socket/JSON-RPC,
//! stdio, etc.) can dispatch without touching `Handle` directly.
use crate::app::bus::SessionEventBus;
use crate::app::controller::SessionController;
use crate::app::protocol::{
    AttachRequest, AttachResponse, EventEnvelope, SessionEvent, SessionSnapshot, event_from_worker,
};
use crate::app::session::{self, SessionSpec};
use crate::core::images::PreparedImage;
use crate::core::steer::SteerMessage;
use crate::host::{Config, Home, SessionMeta};
use crate::runtime::{Handle, WorkerEvent};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

pub struct SessionHost {
    home: Home,
    config: Config,
    extra_dirs: Vec<PathBuf>,
    controllers: HashMap<String, SessionController>,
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
    /// and a live event receiver.
    pub fn attach(
        &mut self,
        request: AttachRequest,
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
        self.bus.attach(
            AttachRequest {
                session_id: id,
                cursor: request.cursor,
            },
            fallback,
        )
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
    ) -> Result<(), String> {
        let home = self.home.clone();
        let config = self.config.clone();
        let tx = self.worker_tx.clone();
        {
            let controller = self
                .controllers
                .get_mut(id)
                .ok_or_else(|| format!("session {id} is not hosted"))?;
            controller.start_turn(&home, &config, text, images, pending_steers, Vec::new(), tx)?;
        }
        self.refresh_snapshot(id)?;
        Ok(())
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
                        controller.install_handle(*handle, &self.home, false);
                    } else {
                        let mut controller = SessionController::new();
                        controller.install_handle(*handle, &self.home, false);
                        self.controllers.insert(id.clone(), controller);
                    }
                    let _ = self.refresh_snapshot(&id);
                }
            }
        }
        drained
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
            .attach(AttachRequest {
                session_id: id.clone(),
                cursor: None,
            })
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
            .attach(AttachRequest {
                session_id: id.clone(),
                cursor: Some(0),
            })
            .unwrap();
        assert_eq!(response.snapshot.title, "after");
        assert_eq!(response.snapshot.model.as_deref(), Some("kimi-k2.5"));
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

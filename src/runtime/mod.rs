//! UI-agnostic worker runtime shared by every frontend.
//!
//! Owns the live worker handle (session + code-mode runtime + optional peer
//! session), peer inbox polling/auto-wake state and turn thread spawning.
use crate::core::agent::{AgentEvent, TurnOutcome};
use crate::core::cancel::CancelToken;
use crate::core::code_mode::CodeModeRuntime;
use crate::core::images::PreparedImage;
use crate::core::steer::{SteerMessage, SteerQueue};
use crate::host::{Config, Home, Session};
use crate::model::CellView;
use crate::peering::{
    MemberInfo, Message, PeerSession, peers_root, read_inbox, read_members_in, read_seen,
};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Instant;

pub struct Handle {
    pub session: Session,
    pub runtime: CodeModeRuntime,
    pub peer: Option<PeerSession>,
}

pub enum WorkerEvent {
    Agent(AgentEvent),
    Done {
        handle: Box<Handle>,
        result: Result<TurnOutcome, String>,
    },
    UserCell {
        handle: Box<Handle>,
        cell: Box<CellView>,
    },
    UpdateAvailable {
        version: String,
    },
}


pub struct TurnTask {
    pub cancel: CancelToken,
    pub steer: Option<SteerQueue>,
    pub queue: Option<SteerQueue>,
    pub started: Instant,
    pub _join: std::thread::JoinHandle<()>,
}


/// UI-agnostic peer inbox/wake-tracker state for one live session.
#[derive(Default)]
pub struct PeerInbox {
    pub members: Vec<MemberInfo>,
    pub messages: Vec<Message>,
    /// Peer message ids that already auto-woke this session.
    pub wake_seen: BTreeSet<String>,
    /// Auto-woken turns started since the last user input.
    pub wake_turns: u32,
    /// Peer message ids already reported for display.
    pub displayed: BTreeSet<String>,
}

impl PeerInbox {
    /// Seed display baseline from already-read messages so a fresh view does
    /// not replay old history.
    pub fn seed_session(home: &Home, session: &Session) -> Self {
        let seen = read_seen(&session.dir);
        let inbox = read_inbox(
            home.root(),
            Path::new(&session.meta.cwd),
            &session.meta.id,
        );
        let displayed = inbox
            .into_iter()
            .filter(|message| seen.message_read.contains(&message.id))
            .map(|message| message.id)
            .collect();
        Self {
            displayed,
            ..Self::default()
        }
    }

    /// Refresh members + inbox; return newly arrived messages for display.
    pub fn refresh(
        &mut self,
        home: &Home,
        workspace: &Path,
        session_id: &str,
        swarm: bool,
    ) -> Vec<Message> {
        let root = peers_root(home.root(), workspace);
        self.members = read_members_in(&root);
        self.messages = read_inbox(home.root(), workspace, session_id);
        let mut new_messages = Vec::new();
        if swarm {
            for message in &self.messages {
                if !self.displayed.contains(&message.id) {
                    self.displayed.insert(message.id.clone());
                    new_messages.push(message.clone());
                }
            }
        }
        new_messages
    }

    /// Newest unread message that should auto-wake the session, respecting
    /// the turn budget and one-wake-per-message dedupe.
    pub fn next_wake(
        &mut self,
        swarm: bool,
        running: bool,
        max_turns: u32,
        session_dir: &Path,
    ) -> Option<Message> {
        if running || !swarm || max_turns == 0 || self.wake_turns >= max_turns {
            return None;
        }
        let seen = read_seen(session_dir);
        let message = self
            .messages
            .iter()
            .rev()
            .find(|message| {
                !seen.message_read.contains(&message.id)
                    && !self.wake_seen.contains(&message.id)
            })?
            .clone();
        self.wake_seen.insert(message.id.clone());
        self.wake_turns = self.wake_turns.saturating_add(1);
        Some(message)
    }

    pub fn reset_wake_budget(&mut self) {
        self.wake_turns = 0;
    }
}

/// Spawn one agent turn in a background thread and report through the shared
/// worker event channel. Frontends only render events and send cancels/steers.
pub fn spawn_turn(
    handle: Handle,
    home: Home,
    config: Config,
    text: String,
    images: Vec<PreparedImage>,
    pending_steers: Vec<SteerMessage>,
    queued: Vec<SteerMessage>,
    tx: Sender<WorkerEvent>,
) -> TurnTask {
    let cancel = CancelToken::new();
    let cancel_thread = cancel.clone();
    let steer = SteerQueue::new();
    for message in pending_steers {
        steer.push(message);
    }
    let queue = SteerQueue::new();
    for message in queued {
        queue.push(message);
    }
    let steer_thread = steer.clone();
    let queue_thread = queue.clone();
    let started = Instant::now();
    let user_text = text;
    let join = thread::spawn(move || {
        let Handle {
            mut session,
            mut runtime,
            mut peer,
        } = handle;
        let model_override = session.meta.model.clone();
        let mut emit = |event: AgentEvent| {
            let _ = tx.send(WorkerEvent::Agent(event));
        };
        let result = session.run_turn(
            &home,
            &mut runtime,
            peer.as_mut(),
            &config,
            model_override.as_deref(),
            &user_text,
            &images,
            &cancel_thread,
            Some(&steer_thread),
            Some(&queue_thread),
            &mut emit,
        );
        let _ = tx.send(WorkerEvent::Done {
            handle: Box::new(Handle {
                session,
                runtime,
                peer,
            }),
            result,
        });
    });
    TurnTask {
        cancel,
        steer: Some(steer),
        queue: Some(queue),
        started,
        _join: join,
    }
}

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
use crate::peering::{
    MemberInfo, Message, PeerSession, peers_root, read_inbox, read_inbox_since, read_members_in,
    read_seen,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Instant;
use std::time::SystemTime;

pub struct Handle {
    pub session: Session,
    pub runtime: CodeModeRuntime,
    pub peer: PeerSession,
}

/// Structured outcome of a direct `/run` user cell, independent of any
/// frontend view model.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UserCellResult {
    pub call_id: String,
    pub tool: String,
    pub code: String,
    pub status: i32,
    pub output: String,
    pub output_path: String,
    pub duration_ms: u64,
    pub bindings: Vec<crate::protocol::Binding>,
    pub table: Option<crate::protocol::TablePreview>,
}

pub enum WorkerEvent {
    Agent {
        session_id: String,
        event: AgentEvent,
    },
    Done {
        handle: Box<Handle>,
        result: Result<TurnOutcome, String>,
    },
    UserCell {
        handle: Box<Handle>,
        cell: Box<UserCellResult>,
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

fn file_stamp(path: &Path) -> Option<(u64, Option<SystemTime>)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()))
}

fn members_changed(old: &[MemberInfo], new: &[MemberInfo]) -> bool {
    old != new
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
    /// Event cursor for incremental message reads (newest scanned message id).
    cursor: Option<String>,
    /// Cached `seen.json` content, refreshed only when the file stamp changes.
    seen_dir: Option<PathBuf>,
    seen_stamp: Option<(u64, Option<SystemTime>)>,
    seen_read: HashSet<String>,
}

impl PeerInbox {
    /// Seed display baseline from already-read messages so a fresh view does
    /// not replay old history.
    pub fn seed_session(home: &Home, session: &Session) -> Self {
        Self::seed_dir(
            home,
            &session.dir,
            Path::new(&session.meta.cwd),
            &session.meta.id,
        )
    }

    /// Seed the display baseline for a session known only by its id/paths
    /// (used by remote frontends that do not hold the session lock).
    pub fn seed_dir(home: &Home, session_dir: &Path, workspace: &Path, session_id: &str) -> Self {
        let seen = read_seen(session_dir);
        let inbox = read_inbox(home.root(), workspace, session_id);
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

    /// Refresh members + inbox; return newly arrived messages for display and
    /// whether any visible peer state changed.
    pub fn refresh(
        &mut self,
        home: &Home,
        workspace: &Path,
        session_id: &str,
    ) -> (Vec<Message>, bool) {
        let root = peers_root(home.root(), workspace);
        let members = read_members_in(&root);
        let members_differ = members_changed(&self.members, &members);
        self.members = members;
        let (batch, cursor) = read_inbox_since(&root, session_id, self.cursor.as_deref());
        if self.cursor.is_none() {
            self.messages = batch;
        } else {
            let known: BTreeSet<String> = self
                .messages
                .iter()
                .map(|message| message.id.clone())
                .collect();
            self.messages.extend(
                batch
                    .into_iter()
                    .filter(|message| !known.contains(&message.id)),
            );
        }
        self.cursor = cursor;
        let mut new_messages = Vec::new();
        for message in &self.messages {
            if !self.displayed.contains(&message.id) {
                self.displayed.insert(message.id.clone());
                new_messages.push(message.clone());
            }
        }
        let changed = members_differ || !new_messages.is_empty();
        (new_messages, changed)
    }

    /// Seed the display/read baseline from the server's `readIds` (used by
    /// remote frontends so they never read `seen.json` directly).
    pub fn seed_from_read_ids(&mut self, read_ids: &[String]) {
        self.displayed = read_ids.iter().cloned().collect();
        self.seen_read = read_ids.iter().cloned().collect();
    }

    /// Update the cached read-message ids reported by the server.
    pub fn set_read_ids(&mut self, read_ids: &[String]) {
        self.seen_read = read_ids.iter().cloned().collect();
    }

    /// Apply a server-side peers snapshot (members + messages) without touching
    /// the filesystem. Returns newly arrived messages and whether visible peer
    /// state changed, mirroring [`PeerInbox::refresh`].
    pub fn apply_remote(
        &mut self,
        members: Vec<MemberInfo>,
        messages: Vec<Message>,
    ) -> (Vec<Message>, bool) {
        let members_differ = members_changed(&self.members, &members);
        self.members = members;
        self.messages = messages;
        let mut new_messages = Vec::new();
        for message in &self.messages {
            if !self.displayed.contains(&message.id) {
                self.displayed.insert(message.id.clone());
                new_messages.push(message.clone());
            }
        }
        let changed = members_differ || !new_messages.is_empty();
        (new_messages, changed)
    }

    fn refresh_seen_cache(&mut self, session_dir: &Path) {
        let stamp = file_stamp(&session_dir.join("peer").join("seen.json"));
        if self.seen_dir.as_deref() == Some(session_dir) && self.seen_stamp == stamp {
            return;
        }
        let seen = read_seen(session_dir);
        self.seen_dir = Some(session_dir.to_path_buf());
        self.seen_stamp = stamp;
        self.seen_read = seen.message_read;
    }

    /// Newest unread message that should auto-wake the session, respecting
    /// the turn budget and one-wake-per-message dedupe.
    pub fn next_wake(
        &mut self,
        running: bool,
        max_turns: u32,
        session_dir: &Path,
    ) -> Option<Message> {
        if running || max_turns == 0 || self.wake_turns >= max_turns || self.messages.is_empty() {
            return None;
        }
        self.refresh_seen_cache(session_dir);
        self.next_wake_cached(running, max_turns)
    }

    /// Like [`PeerInbox::next_wake`] but using the cached read state (from a
    /// server-side peers snapshot) instead of reading `seen.json`.
    pub fn next_wake_cached(&mut self, running: bool, max_turns: u32) -> Option<Message> {
        if running || max_turns == 0 || self.wake_turns >= max_turns || self.messages.is_empty() {
            return None;
        }
        let message = self
            .messages
            .iter()
            .rev()
            .find(|message| {
                !self.seen_read.contains(&message.id) && !self.wake_seen.contains(&message.id)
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
        let session_id = session.meta.id.clone();
        let model_override = session.meta.model.clone();
        let mut emit = |event: AgentEvent| {
            let _ = tx.send(WorkerEvent::Agent {
                session_id: session_id.clone(),
                event,
            });
        };
        let result = session.run_turn(
            &home,
            &mut runtime,
            Some(&mut peer),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{Home, Session};
    use crate::peering::send_message;

    #[test]
    fn incremental_inbox_refresh_keeps_one_copy_and_reports_changes() {
        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path().join("home"));
        let session =
            Session::create(&home, temp.path(), Some("inbox"), Some("bash"), None).unwrap();
        let workspace = PathBuf::from(&session.meta.cwd);
        let session_id = session.meta.id.clone();
        let mut inbox = PeerInbox::seed_session(&home, &session);

        let (new, changed) = inbox.refresh(&home, &workspace, &session_id);
        assert!(new.is_empty());
        assert!(!changed, "no peers/events means no redraw needed");

        send_message(home.root(), &workspace, "peer-a", &session_id, "first").unwrap();
        let (new, changed) = inbox.refresh(&home, &workspace, &session_id);
        assert_eq!(new.len(), 1);
        assert!(changed);
        assert_eq!(inbox.messages.len(), 1);

        // A second refresh with no new events returns nothing and does not
        // duplicate already-known messages even though the scan uses a cursor.
        let (new, changed) = inbox.refresh(&home, &workspace, &session_id);
        assert!(new.is_empty());
        assert!(!changed);
        assert_eq!(inbox.messages.len(), 1);

        send_message(home.root(), &workspace, "peer-b", "*", "broadcast").unwrap();
        let (new, changed) = inbox.refresh(&home, &workspace, &session_id);
        assert_eq!(new.len(), 1);
        assert_eq!(new[0].text, "broadcast");
        assert!(changed);
        assert_eq!(inbox.messages.len(), 2);
        let texts: Vec<&str> = inbox.messages.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(texts, ["first", "broadcast"]);
    }
}

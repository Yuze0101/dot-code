//! Lock-free, file-based peering for concurrent sessions in one checkout.
//!
//! The environment is a workspace event field (immutable, one file per event,
//! hourly buckets) plus per-session member snapshots. There are no path
//! reservations and no cross-process locks. Each session owns and atomically
//! rewrites its own member file. Conflicts are detected optimistically by
//! checking declared editing paths against peer edit events after the request
//! cursor and against a lightweight file metadata snapshot; same-instant races
//! produce after-the-fact overlap warnings. Peer data is untrusted context,
//! never instructions.
//!
//! Module map:
//! - `events`: immutable event field storage and queries
//! - `field`: free-form shared field entries (append/read/wait/search)
//! - `model`: shared data types and event summaries
//! - `member`: member/profile/seen state, presence, plans and identity
//! - `messages`: persistent DM/broadcast messages
//! - `digest`: fixed-budget wire-only peer digest
//! - `conflict`: optimistic checks, declared baselines and edit publication
mod conflict;
mod digest;
pub mod events;
pub mod field;
mod member;
mod messages;
mod model;
mod util;

pub use conflict::{
    DeclaredBaseline, DeclaredEdit, capture_declared_baseline, collect_declared_edits,
    publish_declared_changes,
};
pub use events::{
    EVENT_TTL_MS, Event, EventQuery, cleanup_events, events_dir, latest_event_id, query_events,
    write_event, write_event_with_ts,
};
pub use field::{FIELD_KIND, append_field, read_field, search_field, wait_field};
pub use member::{
    list_members, member_label, read_members_in, read_profile, read_seen, remove_member,
    resolve_member, set_label, update_plan,
};
pub use messages::{mark_messages_read, read_inbox, send_message};
pub use model::{
    ChangeRecord, EditData, FileStamp, MemberInfo, Message, PathChange, PeerCapture, PeerConflict,
    Profile, SeenState, Watermark, summarize_event,
};
pub use util::{
    diff_snapshots, hash_file, now_ms, peers_root, snapshot_workspace, truncate_bytes,
    truncate_chars, workspace_hash,
};

use anyhow::Result;
use member::{
    member_path, read_member_file, read_outbox, save_seen, write_member_file, write_profile,
};
use serde_json::json;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use util::atomic_write;

pub struct PeerSession {
    pub(crate) root: PathBuf,
    pub(crate) session_dir: PathBuf,
    pub(crate) workspace: PathBuf,
    pub(crate) session_id: String,
    pub(crate) member: Arc<Mutex<MemberInfo>>,
    pub(crate) seen: SeenState,
    pub(crate) warned: HashSet<String>,
    pub(crate) last_cleanup_ms: u64,
    pub(crate) stop_tx: Option<Sender<()>>,
    pub(crate) heartbeat: Option<JoinHandle<()>>,
}

impl PeerSession {
    pub fn open(
        home: &Path,
        workspace: &Path,
        session_dir: &Path,
        session_id: &str,
    ) -> Result<Self> {
        Self::open_with_identity(home, workspace, session_dir, session_id, None, None)
    }

    pub fn open_with_identity(
        home: &Path,
        workspace: &Path,
        session_dir: &Path,
        session_id: &str,
        name: Option<&str>,
        role: Option<&str>,
    ) -> Result<Self> {
        let workspace = fs::canonicalize(workspace).unwrap_or_else(|_| workspace.to_path_buf());
        let root = peers_root(home, &workspace);
        fs::create_dir_all(root.join("members"))?;
        fs::create_dir_all(events_dir(&root))?;
        fs::create_dir_all(session_dir.join("peer"))?;
        let now = now_ms();
        let existing = read_member_file(&member_path(&root, session_id));
        let profile = read_profile(session_dir);
        let effective_name = profile
            .name
            .clone()
            .or_else(|| name.map(ToString::to_string))
            .unwrap_or_default();
        let effective_role = profile
            .role
            .clone()
            .or_else(|| role.map(ToString::to_string))
            .unwrap_or_default();
        let outbox = session_dir.join("outbox.md");
        let plan = read_outbox(&outbox);
        let started_at_ms = existing
            .as_ref()
            .map(|member| member.started_at_ms)
            .filter(|started| *started > 0)
            .unwrap_or(now);
        let generation = existing.as_ref().map(|m| m.generation).unwrap_or(0);
        let changes = existing.map(|m| m.changes).unwrap_or_default();
        let member_info = MemberInfo {
            session_id: session_id.to_string(),
            name: effective_name.clone(),
            role: effective_role.clone(),
            pid: std::process::id(),
            status: "idle".to_string(),
            plan,
            generation,
            updated_at_ms: now,
            started_at_ms,
            cwd: workspace.to_string_lossy().into_owned(),
            last_edit_summary: String::new(),
            changes,
        };
        let member = Arc::new(Mutex::new(member_info));
        let mut session = Self {
            root,
            session_dir: session_dir.to_path_buf(),
            workspace,
            session_id: session_id.to_string(),
            member,
            seen: read_seen(session_dir),
            warned: HashSet::new(),
            last_cleanup_ms: now,
            stop_tx: None,
            heartbeat: None,
        };
        session.cleanup_old_members();
        cleanup_events(&session.root, now);
        let join = write_event(
            &session.root,
            session_id,
            &effective_name,
            "join",
            None,
            json!({ "role": effective_role }),
        )?;
        if session.seen.digest_cursor.is_none() {
            session.seen.digest_cursor = Some(join.id.clone());
        }
        save_seen(&session.session_dir, &session.seen)?;
        session.write_state()?;
        session.start_heartbeat();
        Ok(session)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn workspace(&self) -> &Path {
        &self.workspace
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn session_dir(&self) -> &Path {
        &self.session_dir
    }

    pub fn name(&self) -> String {
        self.member
            .lock()
            .map(|member| member.name.clone())
            .unwrap_or_default()
    }

    pub fn role(&self) -> String {
        self.member
            .lock()
            .map(|member| member.role.clone())
            .unwrap_or_default()
    }

    pub fn outbox_path(&self) -> PathBuf {
        self.session_dir.join("outbox.md")
    }

    fn refresh_profile(&self, member: &mut MemberInfo) {
        let profile = read_profile(&self.session_dir);
        if let Some(name) = profile.name {
            member.name = name;
        }
        if let Some(role) = profile.role {
            member.role = role;
        }
    }

    pub fn write_plan(&mut self, plan: &str) -> Result<()> {
        let text = truncate_bytes(plan.trim(), member::MAX_PLAN_BYTES);
        atomic_write(&self.outbox_path(), text.as_bytes())?;
        let name = self.name();
        if self.seen.published_plan.as_deref() != Some(text.as_str()) {
            if !(text.is_empty() && self.seen.published_plan.is_none()) {
                write_event(
                    &self.root,
                    &self.session_id,
                    &name,
                    "plan",
                    None,
                    json!({ "text": text }),
                )?;
            }
            self.seen.published_plan = Some(text);
            save_seen(&self.session_dir, &self.seen)?;
        }
        self.write_state()
    }

    pub fn set_status(&mut self, status: &str) -> Result<()> {
        if let Ok(mut member) = self.member.lock() {
            member.status = status.to_string();
            member.updated_at_ms = now_ms();
        }
        self.write_state()
    }

    pub fn set_label(&mut self, name: Option<&str>, role: Option<&str>) -> Result<()> {
        let mut profile = read_profile(&self.session_dir);
        if let Some(name) = name {
            profile.name = Some(name.trim().to_string());
        }
        if let Some(role) = role {
            profile.role = Some(role.trim().to_string());
        }
        write_profile(&self.session_dir, &profile)?;
        self.write_state()
    }

    pub fn write_state(&mut self) -> Result<()> {
        let plan = read_outbox(&self.outbox_path());
        let member = {
            let mut member = self
                .member
                .lock()
                .map_err(|_| anyhow::anyhow!("member state lock poisoned"))?;
            self.refresh_profile(&mut member);
            member.plan = plan;
            member.updated_at_ms = now_ms();
            member.clone()
        };
        write_member_file(&self.root, &member)
    }
}

impl Drop for PeerSession {
    fn drop(&mut self) {
        if let Ok(mut member) = self.member.lock() {
            if member.status != "offline" {
                member.status = "offline".to_string();
                member.updated_at_ms = now_ms();
                let _ = write_member_file(&self.root, &member);
            }
        }
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.heartbeat.take() {
            let _ = handle.join();
        }
    }
}

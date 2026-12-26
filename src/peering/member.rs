//! Member projections, identity profile, seen state, plans and presence.
use crate::peering::PeerSession;
use crate::peering::events::{cleanup_events, write_event};
use crate::peering::model::{MemberInfo, Profile, SeenState};
use crate::peering::util::{atomic_write, now_ms, peers_root, short_id, truncate_bytes};
use anyhow::Result;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::thread;
use std::time::{Duration, UNIX_EPOCH};

pub(crate) const PRESENCE_TTL_MS: u64 = 90_000;
pub(crate) const MEMBER_TTL_MS: u64 = 24 * 60 * 60 * 1000;
pub(crate) const CLEANUP_INTERVAL_MS: u64 = 60 * 60 * 1000;
pub(crate) const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(5);
pub(crate) const MAX_PLAN_BYTES: usize = 1024;

pub(crate) fn member_path(root: &Path, session_id: &str) -> PathBuf {
    root.join("members").join(format!("{session_id}.json"))
}

pub(crate) fn read_member_file(path: &Path) -> Option<MemberInfo> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

pub(crate) fn write_member_file(root: &Path, member: &MemberInfo) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(member)?;
    atomic_write(&member_path(root, &member.session_id), &bytes)
}

pub(crate) fn read_outbox(path: &Path) -> String {
    fs::read_to_string(path)
        .ok()
        .map(|text| truncate_bytes(text.trim(), MAX_PLAN_BYTES))
        .unwrap_or_default()
}

fn profile_path(session_dir: &Path) -> PathBuf {
    session_dir.join("peer").join("profile.json")
}

fn seen_path(session_dir: &Path) -> PathBuf {
    session_dir.join("peer").join("seen.json")
}

pub fn read_profile(session_dir: &Path) -> Profile {
    fs::read_to_string(profile_path(session_dir))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub(crate) fn write_profile(session_dir: &Path, profile: &Profile) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(profile)?;
    atomic_write(&profile_path(session_dir), &bytes)
}

pub fn read_seen(session_dir: &Path) -> SeenState {
    fs::read_to_string(seen_path(session_dir))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub(crate) fn save_seen(session_dir: &Path, seen: &SeenState) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(seen)?;
    atomic_write(&seen_path(session_dir), &bytes)
}

pub fn member_label(member: &MemberInfo) -> String {
    if member.name.trim().is_empty() {
        short_id(&member.session_id)
    } else {
        member.name.trim().to_string()
    }
}

/// When the peer root lives under `<dot-code-home>/peers/<hash>`, verify that
/// the member still has a session directory (deleted sessions must not remain
/// visible as peers). Test/custom layouts that do not match are not filtered.
fn member_session_exists(root: &Path, session_id: &str) -> bool {
    let Some(peers) = root.parent() else {
        return true;
    };
    if peers.file_name().and_then(|name| name.to_str()) != Some("peers") {
        return true;
    }
    let Some(home) = peers.parent() else {
        return true;
    };
    let sessions = home.join("sessions");
    if !sessions.is_dir() {
        return true;
    }
    sessions.join(session_id).is_dir()
}

/// Read all member records in this workspace peer directory.
pub fn read_members_in(root: &Path) -> Vec<MemberInfo> {
    let mut members = Vec::new();
    let Ok(entries) = fs::read_dir(root.join("members")) else {
        return members;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        if let Some(member) = read_member_file(&path)
            && member_session_exists(root, &member.session_id)
        {
            members.push(member);
        }
    }
    members.sort_by(|a, b| {
        a.started_at_ms
            .cmp(&b.started_at_ms)
            .then(a.session_id.cmp(&b.session_id))
    });
    members
}

pub fn list_members(home: &Path, workspace: &Path) -> Vec<MemberInfo> {
    read_members_in(&peers_root(home, workspace))
}

/// Remove a deleted session's member projection from every workspace scope.
/// This only cleans peering state; historical events remain until TTL cleanup.
pub fn remove_member(home: &Path, session_id: &str) -> Result<()> {
    let peers = home.join("peers");
    let Ok(entries) = fs::read_dir(&peers) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let path = entry
            .path()
            .join("members")
            .join(format!("{session_id}.json"));
        if path.is_file() {
            let _ = fs::remove_file(&path);
        }
    }
    Ok(())
}

/// Resolve a peer by full session ID, exact name, or unique ID prefix.
pub fn resolve_member(members: &[MemberInfo], target: &str) -> Result<MemberInfo, String> {
    let target = target.trim();
    if target.is_empty() {
        return Err("Peer name or session ID is required".to_string());
    }
    if let Some(member) = members.iter().find(|member| member.session_id == target) {
        return Ok(member.clone());
    }
    let by_name: Vec<&MemberInfo> = members
        .iter()
        .filter(|member| {
            !member.name.trim().is_empty() && member.name.trim().eq_ignore_ascii_case(target)
        })
        .collect();
    if by_name.len() == 1 {
        return Ok(by_name[0].clone());
    }
    if by_name.len() > 1 {
        let candidates = by_name
            .iter()
            .map(|member| member.session_id.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!(
            "Ambiguous peer name {target:?}; candidates: {candidates}"
        ));
    }
    let by_prefix: Vec<&MemberInfo> = members
        .iter()
        .filter(|member| member.session_id.starts_with(target))
        .collect();
    if by_prefix.len() == 1 {
        return Ok(by_prefix[0].clone());
    }
    if by_prefix.len() > 1 {
        let candidates = by_prefix
            .iter()
            .map(|member| member.session_id.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!(
            "Ambiguous peer prefix {target:?}; candidates: {candidates}"
        ));
    }
    let available = members
        .iter()
        .map(|member| {
            if member.name.trim().is_empty() {
                short_id(&member.session_id)
            } else {
                format!(
                    "{} ({})",
                    member_label(member),
                    short_id(&member.session_id)
                )
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    Err(format!(
        "Unknown peer {target:?}; available: {}",
        if available.is_empty() {
            "(none)".to_string()
        } else {
            available
        }
    ))
}

pub(crate) fn pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(unix)]
    {
        // SAFETY: kill(pid, 0) only probes existence and sends no signal.
        let result = unsafe { libc::kill(pid as i32, 0) };
        result == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        false
    }
}

/// Update the owner-written identity profile and member snapshot (CLI label).
pub fn set_label(
    home: &Path,
    workspace: &Path,
    session_dir: &Path,
    session_id: &str,
    name: Option<&str>,
    role: Option<&str>,
) -> Result<Profile> {
    let mut profile = read_profile(session_dir);
    if let Some(name) = name {
        profile.name = Some(name.trim().to_string());
    }
    if let Some(role) = role {
        profile.role = Some(role.trim().to_string());
    }
    write_profile(session_dir, &profile)?;
    let root = peers_root(home, workspace);
    let path = member_path(&root, session_id);
    if let Some(mut member) = read_member_file(&path) {
        if let Some(name) = &profile.name {
            member.name = name.clone();
        }
        if let Some(role) = &profile.role {
            member.role = role.clone();
        }
        member.updated_at_ms = now_ms();
        write_member_file(&root, &member)?;
    }
    Ok(profile)
}

/// Write a plan to `$SESSION/outbox.md`, publish a `plan` event if changed, and
/// update the member snapshot (used by `peer plan`).
pub fn update_plan(
    home: &Path,
    workspace: &Path,
    session_dir: &Path,
    session_id: &str,
    plan: &str,
) -> Result<String> {
    let text = truncate_bytes(plan.trim(), MAX_PLAN_BYTES);
    atomic_write(&session_dir.join("outbox.md"), text.as_bytes())?;
    let root = peers_root(home, workspace);
    let profile = read_profile(session_dir);
    let member = read_member_file(&member_path(&root, session_id));
    let from_name = profile
        .name
        .or_else(|| member.as_ref().map(|member| member.name.clone()))
        .unwrap_or_default();
    let mut seen = read_seen(session_dir);
    if seen.published_plan.as_deref() != Some(text.as_str()) {
        if !(text.is_empty() && seen.published_plan.is_none()) {
            write_event(
                &root,
                session_id,
                &from_name,
                "plan",
                None,
                json!({ "text": text }),
            )?;
        }
        seen.published_plan = Some(text.clone());
        save_seen(session_dir, &seen)?;
    }
    if let Some(mut member) = member {
        member.plan = text.clone();
        member.updated_at_ms = now_ms();
        write_member_file(&root, &member)?;
    }
    Ok(text)
}

impl PeerSession {
    pub(crate) fn start_heartbeat(&mut self) {
        if self.heartbeat.is_some() {
            return;
        }
        let (tx, rx) = channel::<()>();
        let root = self.root.clone();
        let member = self.member.clone();
        let outbox = self.session_dir.join("outbox.md");
        let handle = thread::spawn(move || {
            loop {
                match rx.recv_timeout(HEARTBEAT_INTERVAL) {
                    Ok(()) | Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                let Ok(mut member) = member.lock() else {
                    break;
                };
                if member.status == "offline" {
                    continue;
                }
                member.updated_at_ms = now_ms();
                member.plan = read_outbox(&outbox);
                let _ = write_member_file(&root, &member);
            }
        });
        self.stop_tx = Some(tx);
        self.heartbeat = Some(handle);
    }

    pub fn members(&self) -> Vec<MemberInfo> {
        read_members_in(&self.root)
    }

    pub fn online(member: &MemberInfo, now: u64) -> bool {
        if member.status == "offline" {
            return false;
        }
        now.saturating_sub(member.updated_at_ms) < PRESENCE_TTL_MS || pid_alive(member.pid)
    }

    pub(crate) fn cleanup_old_members(&self) {
        let now = now_ms();
        let Ok(entries) = fs::read_dir(self.root.join("members")) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.file_stem().and_then(|stem| stem.to_str()) == Some(self.session_id.as_str()) {
                continue;
            }
            let Some(member) = read_member_file(&path) else {
                if let Ok(metadata) = fs::metadata(&path) {
                    let age = metadata
                        .modified()
                        .ok()
                        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                        .map(|duration| duration.as_millis() as u64)
                        .map(|modified| now.saturating_sub(modified))
                        .unwrap_or(0);
                    if age > MEMBER_TTL_MS {
                        let _ = fs::remove_file(&path);
                    }
                }
                continue;
            };
            if !member_session_exists(&self.root, &member.session_id) {
                let _ = fs::remove_file(&path);
                continue;
            }
            if !Self::online(&member, now)
                && now.saturating_sub(member.updated_at_ms) > MEMBER_TTL_MS
            {
                let _ = fs::remove_file(&path);
            }
        }
    }

    pub(crate) fn maybe_cleanup(&mut self) {
        let now = now_ms();
        if now.saturating_sub(self.last_cleanup_ms) < CLEANUP_INTERVAL_MS {
            return;
        }
        self.last_cleanup_ms = now;
        cleanup_events(&self.root, now);
        self.cleanup_old_members();
    }
}

//! Optimistic conflict checks and edit-event publication.
use crate::peering::PeerSession;
use crate::peering::events::{EventQuery, query_events, write_event};
use crate::peering::model::{ChangeRecord, EditData, PathChange, PeerConflict, Watermark};
use crate::peering::util::{
    file_stamp, hash_file, normalize_path, now_ms, paths_overlap, short_id, snapshot_workspace,
    truncate_bytes,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use similar::TextDiff;
use std::collections::BTreeMap;
use std::path::Path;

const MAX_RECENT_CHANGES: usize = 32;
const MAX_DIFF_BYTES: usize = 4096;
const MAX_EDIT_DIFF_BYTES: usize = 1024 * 1024;
const MAX_DIFF_SOURCE_BYTES: usize = 2 * 1024 * 1024;

impl PeerSession {
    /// Validate declared editing paths against the request watermark and
    /// peer edit events published after the request cursor.
    pub fn check_edit(
        &self,
        watermark: &Watermark,
        paths: &[String],
    ) -> std::result::Result<(), PeerConflict> {
        if paths.is_empty() {
            return Ok(());
        }
        let mut normalized = Vec::new();
        let mut invalid = Vec::new();
        for raw in paths {
            match normalize_path(raw) {
                Some(path) => {
                    if !normalized.contains(&path) {
                        normalized.push(path);
                    }
                }
                None => invalid.push(raw.clone()),
            }
        }
        if !invalid.is_empty() {
            return Err(PeerConflict {
                invalid_paths: invalid.clone(),
                external_paths: Vec::new(),
                peer_paths: Vec::new(),
                message: format!(
                    "[invalid editing paths] Paths must be relative to the workspace without '..': {}",
                    invalid.join(", ")
                ),
            });
        }
        let mut external = Vec::new();
        if let Some(snapshot) = &watermark.snapshot {
            for path in &normalized {
                if path == "." {
                    if let Some(current) = snapshot_workspace(&self.workspace)
                        && &current != snapshot
                    {
                        external.push(".".to_string());
                    }
                    continue;
                }
                let current = file_stamp(&self.workspace.join(path));
                let before = snapshot.get(path).copied();
                if current != before {
                    external.push(path.clone());
                }
            }
        }
        let mut peer_paths = Vec::new();
        let mut peer_diff = String::new();
        let events = query_events(
            &self.root,
            &EventQuery {
                since: watermark.request_cursor.clone(),
                limit: 0,
                kind: Some("edit".to_string()),
                from: None,
            },
        );
        for event in events {
            if event.from == self.session_id {
                continue;
            }
            let data = serde_json::from_value::<EditData>(event.data).unwrap_or_default();
            let overlaps: Vec<&PathChange> = data
                .paths
                .iter()
                .filter(|change| {
                    normalized
                        .iter()
                        .any(|requested| paths_overlap(requested, &change.path))
                })
                .collect();
            if overlaps.is_empty() {
                continue;
            }
            for change in overlaps {
                if !peer_paths.contains(&change.path) {
                    peer_paths.push(change.path.clone());
                }
            }
            if peer_diff.is_empty() && !data.diff.is_empty() {
                peer_diff = data.diff;
            }
        }
        if external.is_empty() && peer_paths.is_empty() {
            return Ok(());
        }
        let mut message = String::from("[conflict] ");
        if !external.is_empty() {
            message.push_str(&format!(
                "Changed on disk since you last saw them: {}. Re-read before editing. ",
                external.join(", ")
            ));
        }
        if !peer_paths.is_empty() {
            message.push_str(&format!(
                "A peer changed {}. Re-read before editing. ",
                peer_paths.join(", ")
            ));
        }
        if !peer_diff.is_empty() {
            message.push('\n');
            message.push_str(&truncate_bytes(&peer_diff, MAX_DIFF_BYTES));
        }
        Err(PeerConflict {
            invalid_paths: invalid,
            external_paths: external,
            peer_paths,
            message: message.trim_end().to_string(),
        })
    }

    /// Publish one verified edit batch as an immutable edit event and update
    /// the member snapshot. Returns an after-the-fact overlap warning.
    pub fn publish_change(
        &mut self,
        watermark: &mut Watermark,
        mut record: ChangeRecord,
    ) -> Option<String> {
        if record.paths.is_empty() && record.summary.trim().is_empty() {
            return None;
        }
        {
            let mut member = self.member.lock().ok()?;
            member.generation += 1;
            record.generation = member.generation;
            if record.timestamp_ms == 0 {
                record.timestamp_ms = now_ms();
            }
            record.diff = truncate_bytes(&record.diff, MAX_DIFF_BYTES);
            member.last_edit_summary = record.summary.clone();
            member.changes.insert(0, record.clone());
            member.changes.truncate(MAX_RECENT_CHANGES);
        }
        let _ = self.write_state();
        let name = self.name();
        let data = EditData {
            paths: record.paths.clone(),
            summary: record.summary.clone(),
            diff: record.diff.clone(),
            tool: record.tool.clone(),
            description: record.description.clone(),
        };
        let _ = write_event(
            &self.root,
            &self.session_id,
            &name,
            "edit",
            None,
            serde_json::to_value(&data).unwrap_or(Value::Null),
        );
        if let Some(snapshot) = watermark.snapshot.as_mut() {
            for change in &record.paths {
                let path = self.workspace.join(&change.path);
                match file_stamp(&path) {
                    Some(stamp) => {
                        snapshot.insert(change.path.clone(), stamp);
                    }
                    None => {
                        snapshot.remove(&change.path);
                    }
                }
            }
        }
        let mut warnings = Vec::new();
        let events = query_events(
            &self.root,
            &EventQuery {
                since: watermark.request_cursor.clone(),
                limit: 0,
                kind: Some("edit".to_string()),
                from: None,
            },
        );
        for event in events {
            if event.from == self.session_id {
                continue;
            }
            if !self.warned.insert(format!("post:{}", event.id)) {
                continue;
            }
            let data = serde_json::from_value::<EditData>(event.data).unwrap_or_default();
            let overlapping: Vec<String> = data
                .paths
                .iter()
                .filter(|peer_path| {
                    record
                        .paths
                        .iter()
                        .any(|own| paths_overlap(&own.path, &peer_path.path))
                })
                .map(|path| path.path.clone())
                .collect();
            if overlapping.is_empty() {
                continue;
            }
            let peer = if event.from_name.trim().is_empty() {
                short_id(&event.from)
            } else {
                event.from_name.trim().to_string()
            };
            warnings.push(format!(
                "Peer {peer} also changed {}. Re-read the current file.",
                overlapping.join(", ")
            ));
        }
        if warnings.is_empty() {
            None
        } else {
            Some(format!("[peer conflict] {}", warnings.join(" ")))
        }
    }

    /// Update the local snapshot after a cell that changed declared files.
    pub fn refresh_watermark_paths(&self, watermark: &mut Watermark, paths: &[String]) {
        let Some(snapshot) = watermark.snapshot.as_mut() else {
            return;
        };
        for path in paths {
            if let Some(path) = normalize_path(path) {
                match file_stamp(&self.workspace.join(&path)) {
                    Some(stamp) => {
                        snapshot.insert(path, stamp);
                    }
                    None => {
                        snapshot.remove(&path);
                    }
                }
            }
        }
    }
}

/// Baseline of one declared editing path captured immediately before a cell
/// runs. Only declared paths are read; no full-workspace scan is performed.
#[derive(Clone, Debug)]
pub struct DeclaredBaseline {
    existed: bool,
    contents: Option<String>,
    mtime_ns: u128,
    len: u64,
}

fn file_baseline(full: &Path) -> DeclaredBaseline {
    let Ok(metadata) = std::fs::metadata(full) else {
        return DeclaredBaseline {
            existed: false,
            contents: None,
            mtime_ns: 0,
            len: 0,
        };
    };
    let mtime_ns = metadata
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let contents = if metadata.is_file() && metadata.len() <= MAX_DIFF_SOURCE_BYTES as u64 {
        std::fs::read_to_string(full).ok()
    } else {
        None
    };
    DeclaredBaseline {
        existed: true,
        contents,
        mtime_ns,
        len: metadata.len(),
    }
}

/// Capture baselines for the declared `editing` paths before an eval cell.
pub fn capture_declared_baseline(
    workspace: &Path,
    paths: &[String],
) -> BTreeMap<String, DeclaredBaseline> {
    let mut baselines = BTreeMap::new();
    for raw in paths {
        let Some(path) = normalize_path(raw) else {
            continue;
        };
        if path == "." {
            continue;
        }
        let full = workspace.join(&path);
        baselines.insert(path, file_baseline(&full));
    }
    baselines
}

fn unified_diff(path: &str, old: &str, new: &str) -> String {
    if old == new {
        return String::new();
    }
    TextDiff::from_lines(old, new)
        .unified_diff()
        .context_radius(3)
        .header(&format!("a/{path}"), &format!("b/{path}"))
        .to_string()
}

/// Structured edit result for one changed declared path. Used by peering
/// publication and by the agent/TUI to show edited files and diff stats.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeclaredEdit {
    pub path: String,
    pub status: String,
    #[serde(default)]
    pub added: usize,
    #[serde(default)]
    pub removed: usize,
    #[serde(default)]
    pub diff: String,
}

fn diff_counts(diff: &str) -> (usize, usize) {
    let mut added = 0usize;
    let mut removed = 0usize;
    let mut in_hunk = false;
    for line in diff.lines() {
        if line.starts_with("@@") {
            in_hunk = true;
            continue;
        }
        if !in_hunk {
            continue;
        }
        if line.starts_with('+') {
            added += 1;
        } else if line.starts_with('-') {
            removed += 1;
        }
    }
    (added, removed)
}

fn normalized_declared(editing: &[String]) -> Vec<String> {
    let mut declared: Vec<String> = Vec::new();
    for raw in editing {
        let Some(path) = normalize_path(raw) else {
            continue;
        };
        if path == "." {
            continue;
        }
        if !declared.contains(&path) {
            declared.push(path);
        }
    }
    declared
}

/// Compare declared paths against their baselines and return per-file edit
/// details (status, added/removed line counts and unified diff).
pub fn collect_declared_edits(
    workspace: &Path,
    editing: &[String],
    baseline: &BTreeMap<String, DeclaredBaseline>,
) -> Vec<DeclaredEdit> {
    let mut edits = Vec::new();
    for path in normalized_declared(editing) {
        let full = workspace.join(&path);
        let before = baseline.get(&path).cloned().unwrap_or(DeclaredBaseline {
            existed: false,
            contents: None,
            mtime_ns: 0,
            len: 0,
        });
        let now = file_baseline(&full);
        let status = match (before.existed, now.existed) {
            (true, false) => Some("deleted"),
            (false, true) => Some("added"),
            (true, true) => {
                if before.contents.is_some() && now.contents.is_some() {
                    if before.contents == now.contents {
                        None
                    } else {
                        Some("modified")
                    }
                } else if before.mtime_ns != now.mtime_ns || before.len != now.len {
                    Some("modified")
                } else {
                    None
                }
            }
            _ => None,
        };
        let Some(status) = status else {
            continue;
        };
        let diff = match status {
            "modified" => match (&before.contents, &now.contents) {
                (Some(old), Some(new)) => unified_diff(&path, old, new),
                _ => String::new(),
            },
            "added" => now
                .contents
                .as_deref()
                .map(|new| unified_diff(&path, "", new))
                .unwrap_or_default(),
            "deleted" => before
                .contents
                .as_deref()
                .map(|old| unified_diff(&path, old, ""))
                .unwrap_or_default(),
            _ => String::new(),
        };
        let (added, removed) = diff_counts(&diff);
        edits.push(DeclaredEdit {
            path,
            status: status.to_string(),
            added,
            removed,
            diff: truncate_bytes(&diff, MAX_EDIT_DIFF_BYTES),
        });
    }
    edits
}

/// Compare declared paths against their baselines, publish an edit event for
/// changed paths, refresh the watermark and return any post-hoc overlap notice.
pub fn publish_declared_changes(
    session: &mut PeerSession,
    watermark: &mut Watermark,
    tool: &str,
    description: &str,
    editing: &[String],
    baseline: &BTreeMap<String, DeclaredBaseline>,
) -> Option<String> {
    let workspace = session.workspace().to_path_buf();
    let edits = collect_declared_edits(&workspace, editing, baseline);
    if edits.is_empty() {
        return None;
    }
    let changed: Vec<PathChange> = edits
        .iter()
        .map(|edit| PathChange {
            path: edit.path.clone(),
            status: edit.status.clone(),
            hash: hash_file(&workspace.join(&edit.path)),
        })
        .collect();
    let mut diff = String::new();
    for edit in &edits {
        if diff.len() + edit.diff.len() > 4000 {
            if diff.is_empty() {
                diff = edit.diff.chars().take(4000).collect();
            }
            break;
        }
        diff.push_str(&edit.diff);
    }
    let path_list = changed
        .iter()
        .map(|change| format!("{} ({})", change.path, change.status))
        .collect::<Vec<_>>();
    let summary = format!(
        "{} path{} changed: {}",
        changed.len(),
        if changed.len() == 1 { "" } else { "s" },
        path_list.join(", ")
    );
    let record = ChangeRecord {
        generation: 0,
        timestamp_ms: now_ms(),
        paths: changed,
        summary,
        diff,
        tool: tool.to_string(),
        description: description.to_string(),
    };
    let warning = session.publish_change(watermark, record);
    // Refresh the watermark for every declared path so later calls in the same
    // model response do not conflict with our own first edit.
    let declared = normalized_declared(editing);
    if !declared.is_empty() {
        session.refresh_watermark_paths(watermark, &declared);
    }
    warning
}

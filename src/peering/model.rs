//! Shared peering data types and wire/event payload shapes.
use crate::peering::events::Event;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileStamp {
    pub mtime_ns: u128,
    pub len: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PathChange {
    pub path: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
}

/// Legacy/display change record kept in the bounded member projection. The
/// immutable event field is the source of truth for edit history.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeRecord {
    pub generation: u64,
    pub timestamp_ms: u64,
    #[serde(default)]
    pub paths: Vec<PathChange>,
    #[serde(default)]
    pub summary: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub diff: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tool: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

/// Data stored in an `edit` event.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EditData {
    #[serde(default)]
    pub paths: Vec<PathChange>,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub diff: String,
    #[serde(default)]
    pub tool: String,
    #[serde(default)]
    pub description: String,
}

/// Owner-written member projection. `changes` is a bounded recent-edit cache
/// for display, not the edit history source of truth (that is the event field).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MemberInfo {
    pub session_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub pid: u32,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub plan: String,
    #[serde(default)]
    pub generation: u64,
    #[serde(default)]
    pub updated_at_ms: u64,
    #[serde(default)]
    pub started_at_ms: u64,
    #[serde(default)]
    pub cwd: String,
    #[serde(default)]
    pub last_edit_summary: String,
    #[serde(default)]
    pub changes: Vec<ChangeRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub from: String,
    #[serde(default)]
    pub from_name: String,
    pub to: String,
    pub text: String,
    pub timestamp_ms: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Profile {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SeenState {
    #[serde(default)]
    pub digest_cursor: Option<String>,
    #[serde(default)]
    pub message_read: HashSet<String>,
    #[serde(default)]
    pub published_plan: Option<String>,
}

#[derive(Clone, Debug)]
pub struct PeerConflict {
    pub invalid_paths: Vec<String>,
    pub external_paths: Vec<String>,
    pub peer_paths: Vec<String>,
    pub message: String,
}

impl PeerConflict {
    pub fn is_empty(&self) -> bool {
        self.invalid_paths.is_empty()
            && self.external_paths.is_empty()
            && self.peer_paths.is_empty()
    }
}

/// Snapshot of workspace file metadata taken before a model request.
#[derive(Clone, Debug, Default)]
pub struct Watermark {
    pub snapshot: Option<BTreeMap<String, FileStamp>>,
    pub request_cursor: Option<String>,
    pub captured_at_ms: u64,
}

#[derive(Clone, Debug)]
pub struct PeerCapture {
    pub digest: String,
    pub watermark: Watermark,
    pub message_ids: Vec<String>,
    pub members: Vec<MemberInfo>,
    pub digest_cursor: Option<String>,
}

pub fn summarize_event(event: &Event) -> String {
    match event.kind.as_str() {
        "edit" => {
            let data = serde_json::from_value::<EditData>(event.data.clone()).unwrap_or_default();
            let paths = data
                .paths
                .iter()
                .map(|path| path.path.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            if data.summary.trim().is_empty() {
                format!("edited {paths}")
            } else {
                format!("edited {paths} — {}", data.summary)
            }
        }
        "plan" => format!(
            "plan: {}",
            event.data.get("text").and_then(Value::as_str).unwrap_or("")
        ),
        "message" => format!(
            "message -> {}: {}",
            event.to.as_deref().unwrap_or("*"),
            event.data.get("text").and_then(Value::as_str).unwrap_or("")
        ),
        "join" => {
            let role = event.data.get("role").and_then(Value::as_str).unwrap_or("");
            if role.is_empty() {
                "joined".to_string()
            } else {
                format!("joined ({role})")
            }
        }
        "leave" => "left".to_string(),
        "spawn" => {
            let pid = event.data.get("pid").and_then(Value::as_u64).unwrap_or(0);
            let depth = event.data.get("depth").and_then(Value::as_u64).unwrap_or(0);
            let prompt = event
                .data
                .get("prompt")
                .and_then(Value::as_str)
                .unwrap_or("");
            format!("spawned worker pid {pid} (depth {depth}) — {prompt}")
        }
        "note" => event
            .data
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        other => format!("{other}"),
    }
}

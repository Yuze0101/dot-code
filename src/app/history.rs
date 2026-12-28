//! Load session history artifacts from disk (UI-agnostic).
use crate::core::context::ContextFile;
use crate::core::edits::{FileEdit, read_session_edits};
use crate::core::metrics::{TurnMetrics, read_session_metrics};
use crate::core::thinking::{TurnThinking, read_session_thinking};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// Raw persisted artifacts needed to rebuild a session view.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SessionHistory {
    pub transcript_items: Vec<serde_json::Value>,
    pub edits: BTreeMap<String, Vec<FileEdit>>,
    pub metrics: Vec<TurnMetrics>,
    pub thinking: Vec<TurnThinking>,
}

pub fn load_session_history(session_dir: &Path) -> SessionHistory {
    let transcript_items = std::fs::read_to_string(session_dir.join("transcript.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<ContextFile>(&text).ok())
        .map(|context| context.items)
        .unwrap_or_default();
    SessionHistory {
        transcript_items,
        edits: read_session_edits(session_dir),
        metrics: read_session_metrics(session_dir),
        thinking: read_session_thinking(session_dir),
    }
}

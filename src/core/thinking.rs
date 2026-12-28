//! Per-turn reasoning/thinking blocks persisted for session history restore.
//!
//! Reasoning deltas are streamed to frontends and shown inside the work trace,
//! but they are not part of the model-visible transcript. This sidecar keeps
//! them keyed by the turn's started_at_ms so resumed sessions can restore the
//! collapsible thinking blocks without sending them back to the provider.
use crate::core::session::write_atomic;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThinkingBlock {
    /// Number of tool calls that had completed when this reasoning block began.
    #[serde(default)]
    pub after_calls: usize,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnThinking {
    pub started_at_ms: u64,
    #[serde(default)]
    pub blocks: Vec<ThinkingBlock>,
}

pub fn thinking_path(session_dir: &Path) -> PathBuf {
    session_dir.join("thinking.json")
}

pub fn read_session_thinking(session_dir: &Path) -> Vec<TurnThinking> {
    let Ok(text) = std::fs::read_to_string(thinking_path(session_dir)) else {
        return Vec::new();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

pub fn record_turn_thinking(
    session_dir: &Path,
    started_at_ms: u64,
    blocks: &[ThinkingBlock],
) -> Result<(), String> {
    if started_at_ms == 0 || blocks.is_empty() {
        return Ok(());
    }
    let mut entries = read_session_thinking(session_dir);
    if let Some(existing) = entries
        .iter_mut()
        .find(|entry| entry.started_at_ms == started_at_ms)
    {
        existing.blocks = blocks.to_vec();
    } else {
        entries.push(TurnThinking {
            started_at_ms,
            blocks: blocks.to_vec(),
        });
    }
    entries.sort_by_key(|entry| entry.started_at_ms);
    let bytes = serde_json::to_vec(&entries).map_err(|error| error.to_string())?;
    write_atomic(&thinking_path(session_dir), &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thinking_sidecar_round_trips_and_updates_by_timestamp() {
        let temp = tempfile::tempdir().unwrap();
        let first = vec![ThinkingBlock {
            after_calls: 0,
            text: "first thought".into(),
        }];
        record_turn_thinking(temp.path(), 100, &first).unwrap();
        let second = vec![
            ThinkingBlock {
                after_calls: 0,
                text: "step one".into(),
            },
            ThinkingBlock {
                after_calls: 2,
                text: "step two".into(),
            },
        ];
        record_turn_thinking(temp.path(), 200, &second).unwrap();
        let entries = read_session_thinking(temp.path());
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].blocks, first);
        assert_eq!(entries[1].blocks, second);
        record_turn_thinking(temp.path(), 100, &[]).unwrap();
        assert_eq!(read_session_thinking(temp.path()).len(), 2);
        assert!(read_session_thinking(&temp.path().join("missing")).is_empty());
    }
}

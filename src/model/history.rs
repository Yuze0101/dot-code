//! Persisted session history -> view-model reconstruction (pure, no I/O).
use crate::app::history::SessionHistory;
use crate::core::context;
use crate::core::edits::parse_diff_edits;
use crate::core::images::{self, ImageSummary};
use crate::core::thinking::ThinkingBlock;
use crate::model::{CellView, Item, TurnView, WorkItem};
use crate::present::conflict_ui_output;
use std::collections::BTreeSet;

pub fn user_message_images(item: &serde_json::Value) -> Vec<ImageSummary> {
    let Some(parts) = item.get("content").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    let mut images = Vec::new();
    for part in parts {
        if part.get("type").and_then(serde_json::Value::as_str) != Some("input_image") {
            continue;
        }
        let index = images.len() + 1;
        let raw = part.get("image_url");
        let url = match raw {
            Some(serde_json::Value::String(url)) => Some(url.as_str()),
            Some(serde_json::Value::Object(source)) => {
                source.get("url").and_then(serde_json::Value::as_str)
            }
            _ => None,
        };
        let summary = match url.map(images::parse_image_url) {
            Some(Ok(images::ImageUrl::Data {
                mime, decoded_len, ..
            })) => ImageSummary {
                name: format!("image {index}"),
                mime: mime.to_string(),
                bytes: decoded_len as u64,
                original_bytes: 0,
                resized: false,
                width: 0,
                height: 0,
                data_url: url.map(str::to_string),
            },
            Some(Ok(images::ImageUrl::Remote(_))) => ImageSummary {
                name: format!("image {index}"),
                mime: "remote".to_string(),
                bytes: 0,
                original_bytes: 0,
                resized: false,
                width: 0,
                height: 0,
                data_url: None,
            },
            _ => ImageSummary {
                name: format!("image {index}"),
                mime: "unknown".to_string(),
                bytes: 0,
                original_bytes: 0,
                resized: false,
                width: 0,
                height: 0,
                data_url: None,
            },
        };
        images.push(summary);
    }
    images
}

pub(super) enum ParsedEntry {
    User {
        text: String,
        images: Vec<ImageSummary>,
    },
    PeerMessage {
        from: String,
        text: String,
    },
    Assistant(String),
    Cell(CellView),
}

const PEER_PROMPT_PREFIX: &str = "[peer message from ";

pub fn parse_peer_prompt(text: &str) -> Option<(String, String)> {
    let rest = text.strip_prefix(PEER_PROMPT_PREFIX)?;
    let (from, body) = rest.split_once("]\n")?;
    let from = from.trim();
    if from.is_empty() {
        return None;
    }
    Some((from.to_string(), body.to_string()))
}

pub fn history_from_snapshot(snapshot: &SessionHistory) -> Vec<Item> {
    let edits_map = &snapshot.edits;
    let mut entries: Vec<ParsedEntry> = Vec::new();
    for item in &snapshot.transcript_items {
        let kind = item
            .get("type")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        match kind {
            "message" => {
                let role = item
                    .get("role")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                let text = context::item_text(item);
                let images = user_message_images(item);
                if role == "user" && (!text.trim().is_empty() || !images.is_empty()) {
                    if let Some((from, body)) = parse_peer_prompt(&text) {
                        entries.push(ParsedEntry::PeerMessage { from, text: body });
                    } else {
                        entries.push(ParsedEntry::User { text, images });
                    }
                } else if role == "assistant" && !text.trim().is_empty() {
                    if let Some(ParsedEntry::Assistant(existing)) = entries.last_mut() {
                        existing.push_str(&text);
                    } else {
                        entries.push(ParsedEntry::Assistant(text));
                    }
                }
            }
            "function_call" => {
                let call_id = item
                    .get("call_id")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string();
                let tool = item
                    .get("name")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string();
                let arguments = item
                    .get("arguments")
                    .and_then(|value| value.as_str())
                    .unwrap_or("{}");
                let parsed = serde_json::from_str::<serde_json::Value>(arguments).ok();
                let action = parsed
                    .as_ref()
                    .and_then(|value| value.get("action"))
                    .and_then(|value| value.as_str())
                    .unwrap_or("eval")
                    .to_string();
                let description = parsed
                    .as_ref()
                    .and_then(|value| value.get("description"))
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string();
                let code = parsed
                    .as_ref()
                    .and_then(|value| value.get("code"))
                    .and_then(|value| value.as_str())
                    .map(ToString::to_string)
                    .unwrap_or_else(|| arguments.to_string());
                let editing = parsed
                    .as_ref()
                    .and_then(|value| value.get("editing"))
                    .and_then(|value| value.as_array())
                    .map(|values| {
                        values
                            .iter()
                            .filter_map(|value| value.as_str().map(ToString::to_string))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                entries.push(ParsedEntry::Cell(CellView {
                    call_id,
                    tool,
                    action,
                    description,
                    code,
                    editing,
                    edits: Vec::new(),
                    running: false,
                    status: 0,
                    output: String::new(),
                    output_path: String::new(),
                    duration_ms: 0,
                    bindings: Vec::new(),
                    table: None,
                    conflict: false,
                    expanded: false,
                    output_expanded: false,
                    expanded_diffs: BTreeSet::new(),
                }));
            }
            "function_call_output" => {
                let call_id = item
                    .get("call_id")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                let output = item
                    .get("output")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string();
                let conflict = output.starts_with("[conflict]");
                let failed = output.starts_with("[exit status")
                    || conflict
                    || output.starts_with("[worker error]")
                    || output.starts_with("[invalid editing paths]");
                if let Some(ParsedEntry::Cell(cell)) = entries.iter_mut().rev().find(
                    |entry| matches!(entry, ParsedEntry::Cell(cell) if cell.call_id == call_id),
                ) {
                    cell.status = if failed { 1 } else { 0 };
                    cell.output = conflict_ui_output(&output);
                    cell.conflict = conflict;
                    // `inspect` is read-only by protocol; never attribute
                    // stored or parsed edits to it.
                    cell.edits = if cell.action == "inspect" {
                        Vec::new()
                    } else {
                        edits_map
                            .get(call_id)
                            .cloned()
                            .unwrap_or_else(|| parse_diff_edits(&cell.output))
                    };
                    if failed || !cell.edits.is_empty() {
                        cell.expanded = true;
                    }
                }
            }
            _ => {}
        }
    }
    build_history_items(entries, &snapshot.metrics, &snapshot.thinking)
}

fn build_history_items(
    entries: Vec<ParsedEntry>,
    metrics: &[crate::core::metrics::TurnMetrics],
    thinking: &[crate::core::thinking::TurnThinking],
) -> Vec<Item> {
    let mut items = Vec::new();
    let mut metric_index = 0usize;
    let mut index = 0usize;
    while index < entries.len() {
        match &entries[index] {
            ParsedEntry::User { text, images } => {
                items.push(Item::User {
                    text: text.clone(),
                    images: images.clone(),
                });
                index += 1;
                continue;
            }
            ParsedEntry::PeerMessage { from, text } => {
                items.push(Item::PeerMessage {
                    from: from.clone(),
                    text: text.clone(),
                });
                index += 1;
                continue;
            }
            _ => {}
        }
        let start = index;
        while index < entries.len()
            && !matches!(
                entries[index],
                ParsedEntry::User { .. } | ParsedEntry::PeerMessage { .. }
            )
        {
            index += 1;
        }
        let segment = &entries[start..index];
        let mut work_end = segment.len();
        let mut final_text = String::new();
        if let Some(ParsedEntry::Assistant(text)) = segment.last() {
            final_text = text.clone();
            work_end = work_end.saturating_sub(1);
        }
        let metric = metrics.get(metric_index);
        metric_index += 1;
        let mut turn = TurnView::new(
            metric
                .map(|record| record.started_at_ms as i64)
                .unwrap_or(0),
            false,
        );
        let blocks: Vec<ThinkingBlock> = metric
            .and_then(|record| {
                thinking
                    .iter()
                    .find(|entry| entry.started_at_ms == record.started_at_ms)
            })
            .map(|entry| entry.blocks.clone())
            .unwrap_or_default();
        let mut block_index = 0usize;
        let mut cells_seen = 0usize;
        let push_blocks = |turn: &mut TurnView, cells_seen: usize, block_index: &mut usize| {
            while *block_index < blocks.len() && blocks[*block_index].after_calls <= cells_seen {
                turn.work.push(WorkItem::Reasoning {
                    text: blocks[*block_index].text.clone(),
                    expanded: false,
                });
                *block_index += 1;
            }
        };
        for entry in &segment[..work_end] {
            push_blocks(&mut turn, cells_seen, &mut block_index);
            match entry {
                ParsedEntry::Assistant(text) => {
                    if !text.trim().is_empty() {
                        turn.work.push(WorkItem::Narration(text.clone()));
                    }
                }
                ParsedEntry::Cell(cell) => {
                    turn.push_cell(cell.clone());
                    cells_seen += 1;
                }
                ParsedEntry::User { .. } | ParsedEntry::PeerMessage { .. } => {}
            }
        }
        while block_index < blocks.len() {
            turn.work.push(WorkItem::Reasoning {
                text: blocks[block_index].text.clone(),
                expanded: false,
            });
            block_index += 1;
        }
        turn.final_text = final_text;
        turn.running = false;
        turn.duration_ms = metric.map(|record| record.duration_ms).unwrap_or(0);
        turn.recompute_stats();
        let status = metric
            .map(|record| record.status.as_str())
            .unwrap_or("completed");
        turn.collapsed = turn.failures == 0 && status == "completed";
        items.push(Item::Turn(turn));
    }
    items
}

#[cfg(test)]
mod tests {
    use super::{history_from_snapshot, parse_peer_prompt};
    use crate::app::history::SessionHistory;
    use crate::core::edits::FileEdit;
    use crate::model::{Item, WorkItem};
    use std::collections::BTreeMap;

    #[test]
    fn peer_prompt_prefix_parses_from_and_body() {
        let (from, body) = parse_peer_prompt("[peer message from scout]\nhello\nworld").unwrap();
        assert_eq!(from, "scout");
        assert_eq!(body, "hello\nworld");
        assert!(parse_peer_prompt("normal user text").is_none());
        assert!(parse_peer_prompt("[peer message from ]\nbody").is_none());
    }

    #[test]
    fn inspect_cells_never_get_edits_from_history() {
        let fake = "--- history.rs 180-240 ---\n- bullet\n+plus\n";
        let mut edits = BTreeMap::new();
        edits.insert(
            "call_1".to_string(),
            vec![FileEdit {
                path: "fake.rs".into(),
                status: "modified".into(),
                added: 1,
                removed: 1,
                diff: "+plus".into(),
            }],
        );
        let snapshot = SessionHistory {
            transcript_items: vec![
                serde_json::json!({
                    "type": "function_call",
                    "call_id": "call_1",
                    "name": "bash",
                    "arguments": "{\"action\":\"inspect\",\"code\":\"sed -n 1p fake.rs\"}"
                }),
                serde_json::json!({
                    "type": "function_call_output",
                    "call_id": "call_1",
                    "output": fake
                }),
            ],
            edits,
            metrics: Vec::new(),
            thinking: Vec::new(),
        };
        let items = history_from_snapshot(&snapshot);
        let mut saw_cell = false;
        for item in &items {
            if let Item::Turn(turn) = item {
                for work in &turn.work {
                    if let WorkItem::Activity(activity) = work {
                        for cell in &activity.cells {
                            if cell.call_id == "call_1" {
                                saw_cell = true;
                                assert!(
                                    cell.edits.is_empty(),
                                    "inspect cell kept edits: {:?}",
                                    cell.edits
                                );
                            }
                        }
                    }
                }
            }
        }
        assert!(saw_cell);
    }
}

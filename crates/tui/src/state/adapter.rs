//! Domain -> view-model adapters: session history and picker rows.

use super::*;

pub(super) fn session_manager_items(
    sessions: &[SessionMeta],
    current_id: Option<&str>,
    home: &Home,
) -> Vec<PickerItem> {
    sessions
        .iter()
        .map(|meta| {
            let mut item = session_picker_item(meta, home);
            if meta.archived {
                item.label.push_str("  [archived]");
            }
            if current_id == Some(meta.id.as_str()) {
                item.label.push_str("  (current)");
            }
            item
        })
        .collect()
}

pub(super) fn context_picker_items(context_items: &[serde_json::Value]) -> Vec<PickerItem> {
    context_items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let kind = item
                .get("type")
                .and_then(|value| value.as_str())
                .unwrap_or("?");
            let label = match kind {
                "message" => format!(
                    "#{} message[{}]",
                    index + 1,
                    item.get("role")
                        .and_then(|value| value.as_str())
                        .unwrap_or("?")
                ),
                "function_call" => format!(
                    "#{} call {}",
                    index + 1,
                    item.get("name")
                        .and_then(|value| value.as_str())
                        .unwrap_or("?")
                ),
                "function_call_output" => format!("#{} output", index + 1),
                other => format!("#{} {other}", index + 1),
            };
            let preview = if kind == "message" {
                context::item_text(item)
            } else if kind == "function_call" {
                item.get("arguments")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string()
            } else {
                item.get("output")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            let tokens = context::estimate_tokens(std::slice::from_ref(item));
            PickerItem {
                value: index.to_string(),
                label,
                detail: format!("{tokens} tok · {}", preview.replace('\n', " ⏎ ")),
            }
        })
        .collect()
}

pub(super) fn session_picker_item(meta: &SessionMeta, home: &Home) -> PickerItem {
    let short = meta.id.chars().take(8).collect::<String>();
    let mut detail = format!("{short}");
    let profile = dot_code_peering::read_profile(&home.session_dir(&meta.id));
    let name = profile.name.or_else(|| meta.name.clone());
    let role = profile.role.or_else(|| meta.role.clone());
    if let Some(name) = name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        detail.push_str(&format!(" · name {name}"));
    }
    if let Some(role) = role
        .as_deref()
        .map(str::trim)
        .filter(|role| !role.is_empty())
    {
        detail.push_str(&format!(" · role {role}"));
    }
    detail.push_str(&format!(" · {}", meta.tool));
    if !meta.cwd.is_empty() {
        detail.push_str(&format!(" · {}", meta.cwd));
    }
    if let Some(model) = &meta.model {
        detail.push_str(&format!(" · {model}"));
    }
    if let Some(effort) = &meta.reasoning_effort {
        detail.push_str(&format!(" · effort {effort}"));
    }
    PickerItem {
        value: meta.id.clone(),
        label: meta.title.clone(),
        detail,
    }
}

pub(super) fn compact_count(value: u64) -> String {
    if value < 1000 {
        return value.to_string();
    }
    if value < 1_000_000 {
        let scaled = value as f64 / 1000.0;
        if (scaled.fract() * 10.0).round() == 0.0 {
            format!("{scaled:.0}k")
        } else {
            format!("{scaled:.1}k")
        }
    } else {
        let scaled = value as f64 / 1_000_000.0;
        if (scaled.fract() * 10.0).round() == 0.0 {
            format!("{scaled:.0}M")
        } else {
            format!("{scaled:.1}M")
        }
    }
}

pub(super) fn truncate_inline(text: &str, max_chars: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max_chars {
        line
    } else {
        let mut out: String = line.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

pub(super) fn user_message_images(item: &serde_json::Value) -> Vec<ImageSummary> {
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
    Assistant(String),
    Cell(CellView),
}

pub fn history_from_session(session: &Session) -> Vec<Item> {
    let text = match std::fs::read_to_string(session.dir.join("transcript.json")) {
        Ok(text) => text,
        Err(_) => return Vec::new(),
    };
    let Ok(context) = serde_json::from_str::<ContextFile>(&text) else {
        return Vec::new();
    };
    let edits_map = read_session_edits(&session.dir);
    let metrics = read_session_metrics(&session.dir);
    let thinking = read_session_thinking(&session.dir);
    let mut entries: Vec<ParsedEntry> = Vec::new();
    for item in &context.items {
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
                    entries.push(ParsedEntry::User { text, images });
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
                let failed = output.starts_with("[exit status")
                    || output.starts_with("[conflict]")
                    || output.starts_with("[worker error]")
                    || output.starts_with("[invalid editing paths]");
                if let Some(ParsedEntry::Cell(cell)) = entries.iter_mut().rev().find(
                    |entry| matches!(entry, ParsedEntry::Cell(cell) if cell.call_id == call_id),
                ) {
                    cell.status = if failed { 1 } else { 0 };
                    cell.output = output;
                    cell.conflict = cell.output.starts_with("[conflict]");
                    cell.edits = edits_map
                        .get(call_id)
                        .cloned()
                        .unwrap_or_else(|| parse_diff_edits(&cell.output));
                    if failed || !cell.edits.is_empty() {
                        cell.expanded = true;
                    }
                }
            }
            _ => {}
        }
    }
    build_history_items(entries, &metrics, &thinking)
}

pub(super) fn build_history_items(
    entries: Vec<ParsedEntry>,
    metrics: &[dot_code_core::metrics::TurnMetrics],
    thinking: &[dot_code_core::thinking::TurnThinking],
) -> Vec<Item> {
    let mut items = Vec::new();
    let mut metric_index = 0usize;
    let mut index = 0usize;
    while index < entries.len() {
        if let ParsedEntry::User { text, images } = &entries[index] {
            items.push(Item::User {
                text: text.clone(),
                images: images.clone(),
            });
            index += 1;
            continue;
        }
        let start = index;
        while index < entries.len() && !matches!(entries[index], ParsedEntry::User { .. }) {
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
                ParsedEntry::User { .. } => {}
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

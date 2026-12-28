//! Domain -> view-model adapters and small TUI view helpers.

use super::*;
use crate::model::history::history_from_snapshot;
use crate::runtime::UserCellResult;

pub use crate::present::{compact_count, truncate_inline};

/// Rebuild the TUI view history from a session's persisted files.
pub fn history_from_session(session: &Session) -> Vec<Item> {
    history_from_snapshot(&crate::app::history::load_session_history(&session.dir))
}

/// Convert a completed user cell (`/run`) into the transcript view model.
pub(crate) fn cell_view_from_user_cell(cell: UserCellResult) -> CellView {
    CellView {
        call_id: cell.call_id,
        tool: cell.tool,
        action: "eval".to_string(),
        description: "user cell".to_string(),
        code: cell.code,
        editing: Vec::new(),
        edits: Vec::new(),
        running: false,
        status: cell.status,
        output: cell.output,
        output_path: cell.output_path,
        duration_ms: cell.duration_ms,
        bindings: cell.bindings,
        table: cell.table,
        conflict: false,
        expanded: true,
        output_expanded: false,
        expanded_diffs: Default::default(),
    }
}

/// Initial running row shown immediately when `/run` starts a cell.
pub(crate) fn running_user_cell_view(call_id: String, tool: String, code: String) -> CellView {
    CellView {
        call_id,
        tool,
        action: "eval".to_string(),
        description: "user cell".to_string(),
        code,
        editing: Vec::new(),
        edits: Vec::new(),
        running: true,
        status: 0,
        output: String::new(),
        output_path: String::new(),
        duration_ms: 0,
        bindings: Vec::new(),
        table: None,
        conflict: false,
        expanded: true,
        output_expanded: false,
        expanded_diffs: Default::default(),
    }
}

/// Annotate session picker rows with live tab state (open / running / unseen).
pub(super) fn annotate_session_items(
    items: &mut [PickerItem],
    tabs: &[super::SessionTab],
    active_tab: usize,
) {
    for (index, tab) in tabs.iter().enumerate() {
        let Some(info) = tab.info.as_ref() else {
            continue;
        };
        let status = if tab.controller.is_running() {
            "● running"
        } else if tab.attention {
            "✓ new"
        } else {
            "open"
        };
        for item in items.iter_mut() {
            if item.value == info.session_id {
                item.detail
                    .push_str(&format!(" · tab {} {status}", index + 1));
                if index == active_tab && !item.label.contains("(current)") {
                    item.label.push_str("  (active)");
                }
            }
        }
    }
}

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
                crate::app::context::item_text(item)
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
            let tokens = crate::app::context::estimate_tokens(std::slice::from_ref(item));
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
    let (name, role) = crate::app::session::saved_identity(home, meta);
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

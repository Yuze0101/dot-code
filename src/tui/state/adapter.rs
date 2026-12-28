//! Domain -> view-model adapters: session history and picker rows.

use super::*;

pub use crate::model::history::history_from_session;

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
        let status = if tab.running.is_some() {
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
    let profile = crate::peering::read_profile(&home.session_dir(&meta.id));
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

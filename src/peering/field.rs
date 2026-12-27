//! Free-form shared field entries over the immutable workspace event field.
//!
//! The shared field is public workspace context, not a database: any session
//! may append text entries (claims, goals, conventions, findings, results)
//! and any session may read them incrementally by event-ID cursor. There is
//! no schema beyond the event envelope; usage is a convention among workers.
use crate::peering::events::{Event, EventQuery, latest_event_id, query_events, write_event};
use crate::peering::model::summarize_event;
use crate::peering::util::truncate_bytes;
use anyhow::Result;
use serde_json::json;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

/// Event kind used by free-form shared field entries.
pub const FIELD_KIND: &str = "note";
pub const MAX_FIELD_BYTES: usize = 16 * 1024;

/// Append a free-form text entry to the workspace shared field.
pub fn append_field(root: &Path, from: &str, from_name: &str, text: &str) -> Result<Event> {
    let text = truncate_bytes(text.trim(), MAX_FIELD_BYTES);
    if text.trim().is_empty() {
        anyhow::bail!("Field entry text is required");
    }
    write_event(
        root,
        from,
        from_name,
        FIELD_KIND,
        None,
        json!({ "text": text }),
    )
}

/// Read field entries in chronological order after an optional cursor.
///
/// `limit == 0` means all entries when `since` is set, otherwise a bounded
/// tail (100).
pub fn read_field(
    root: &Path,
    since: Option<&str>,
    limit: usize,
    kind: Option<&str>,
) -> Vec<Event> {
    query_events(
        root,
        &EventQuery {
            since: since.map(ToString::to_string),
            limit,
            kind: kind.map(ToString::to_string),
            from: None,
        },
    )
}

/// Search field entries (summary + text) for a case-insensitive substring.
pub fn search_field(
    root: &Path,
    since: Option<&str>,
    query: &str,
    limit: usize,
) -> Vec<Event> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let events = read_field(root, since, 0, None);
    let mut out = Vec::new();
    for event in events {
        let mut haystack = summarize_event(&event);
        if let Some(text) = event.data.get("text").and_then(|value| value.as_str()) {
            haystack.push('\n');
            haystack.push_str(text);
        }
        if haystack.to_lowercase().contains(&needle) {
            out.push(event);
            if limit > 0 && out.len() >= limit {
                break;
            }
        }
    }
    out
}

/// Wait for new field entries after `since` (or after the current tail when
/// `since` is omitted), polling until one appears or `timeout_ms` elapses.
pub fn wait_field(root: &Path, since: Option<&str>, timeout_ms: u64) -> Vec<Event> {
    let cursor = since
        .map(ToString::to_string)
        .or_else(|| latest_event_id(root));
    let started = Instant::now();
    loop {
        let events = query_events(
            root,
            &EventQuery {
                since: cursor.clone(),
                limit: 0,
                kind: None,
                from: None,
            },
        );
        if !events.is_empty() || started.elapsed().as_millis() as u64 >= timeout_ms {
            return events;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

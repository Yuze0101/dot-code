//! Persistent peer messages stored as immutable `message` events.
use crate::peering::PeerSession;
use crate::peering::events::{Event, EventQuery, query_events, write_event};
use crate::peering::member::{
    member_path, read_member_file, read_members_in, read_seen, resolve_member, save_seen,
};
use crate::peering::model::Message;
use crate::peering::util::{peers_root, truncate_bytes};
use anyhow::Result;
use serde_json::{Value, json};
use std::path::Path;

const MAX_MESSAGE_BYTES: usize = 4096;

fn event_to_message(event: &Event) -> Message {
    Message {
        id: event.id.clone(),
        from: event.from.clone(),
        from_name: event.from_name.clone(),
        to: event.to.clone().unwrap_or_else(|| "*".to_string()),
        text: event
            .data
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        timestamp_ms: event.ts_ms,
    }
}

/// Read message events after `since` (or all when `None`). Returns messages
/// addressed to `session_id` plus the newest message-event id scanned, which
/// can be used as the next `since` cursor.
pub(crate) fn read_inbox_since(
    root: &Path,
    session_id: &str,
    since: Option<&str>,
) -> (Vec<Message>, Option<String>) {
    let events = query_events(
        root,
        &EventQuery {
            since: since.map(ToString::to_string),
            limit: usize::MAX,
            kind: Some("message".to_string()),
            from: None,
        },
    );
    let cursor = events
        .last()
        .map(|event| event.id.clone())
        .or_else(|| since.map(ToString::to_string));
    let mut messages: Vec<Message> = events
        .into_iter()
        .filter(|event| event.from != session_id)
        .filter(|event| {
            event
                .to
                .as_deref()
                .is_some_and(|to| to == session_id || to == "*")
        })
        .map(|event| event_to_message(&event))
        .collect();
    messages.sort_by(|a, b| a.timestamp_ms.cmp(&b.timestamp_ms).then(a.id.cmp(&b.id)));
    (messages, cursor)
}

pub(crate) fn read_inbox_in(root: &Path, session_id: &str) -> Vec<Message> {
    read_inbox_since(root, session_id, None).0
}

/// Read messages addressed to a session (DMs and broadcasts) without opening
/// a live PeerSession. Messages persist until event TTL cleanup.
pub fn read_inbox(home: &Path, workspace: &Path, session_id: &str) -> Vec<Message> {
    read_inbox_in(&peers_root(home, workspace), session_id)
}

/// Mark message event IDs as read for a session (used by CLI/TUI inbox views).
pub fn mark_messages_read(session_dir: &Path, ids: &[String]) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let mut seen = read_seen(session_dir);
    for id in ids {
        seen.message_read.insert(id.clone());
    }
    save_seen(session_dir, &seen)
}

fn message_text(text: &str) -> Result<String> {
    let text = truncate_bytes(text.trim(), MAX_MESSAGE_BYTES);
    if text.trim().is_empty() {
        anyhow::bail!("Message text is required");
    }
    Ok(text)
}

fn write_message_event(
    root: &Path,
    from: &str,
    from_name: &str,
    to: &str,
    text: &str,
) -> Result<Event> {
    write_event(
        root,
        from,
        from_name,
        "message",
        Some(to),
        json!({ "text": text }),
    )
}

/// Send a peer message without opening a live PeerSession (used by the CLI).
pub fn send_message(home: &Path, workspace: &Path, from: &str, to: &str, text: &str) -> Result<()> {
    let from = from.trim();
    let to = to.trim();
    if from.is_empty() || to.is_empty() {
        anyhow::bail!("Both sender and recipient session IDs are required");
    }
    let text = message_text(text)?;
    let root = peers_root(home, workspace);
    let to = if to.eq_ignore_ascii_case("all") || to == "*" {
        "*".to_string()
    } else {
        let members = read_members_in(&root);
        match resolve_member(&members, to) {
            Ok(member) => member.session_id,
            Err(_) => to.to_string(),
        }
    };
    let from_name = read_member_file(&member_path(&root, from))
        .map(|member| member.name)
        .unwrap_or_default();
    write_message_event(&root, from, &from_name, &to, &text)?;
    Ok(())
}

impl PeerSession {
    pub fn inbox(&self) -> Vec<Message> {
        read_inbox_in(&self.root, &self.session_id)
    }

    pub fn send_message(&self, to: &str, text: &str) -> Result<()> {
        let to = to.trim();
        if to.is_empty() {
            anyhow::bail!("Recipient session ID is required");
        }
        let text = message_text(text)?;
        let to = if to.eq_ignore_ascii_case("all") || to == "*" {
            "*".to_string()
        } else {
            let members = self.members();
            match resolve_member(&members, to) {
                Ok(member) => member.session_id,
                Err(_) => to.to_string(),
            }
        };
        let name = self.name();
        write_message_event(&self.root, &self.session_id, &name, &to, &text)?;
        Ok(())
    }
}

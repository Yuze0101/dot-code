use crate::config::Config;
use crate::error::HostError;
use crate::host::Host;
use crate::session_store::{find_session, list_sessions, read_events};
use dot_code_core::event::Event;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxMessage {
    pub id: String,
    pub session_id: String,
    pub sender: String,
    pub body: String,
    pub time: String,
    pub unread: bool,
    pub kind: String,
    pub event_seq: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxStatus {
    pub available: bool,
    pub reason: Option<String>,
    pub unread_count: usize,
    pub messages: Vec<InboxMessage>,
}

impl Host {
    pub fn inbox(&self, active_session: Option<&str>) -> InboxStatus {
        let config = match Config::load(&self.home) {
            Ok(config) => config,
            Err(error) => {
                return InboxStatus {
                    available: false,
                    reason: Some(format!("Cross-session read state is unavailable: {error}")),
                    ..InboxStatus::default()
                };
            }
        };
        let sessions = match list_sessions(&self.home) {
            Ok(sessions) => sessions,
            Err(error) => {
                return InboxStatus {
                    available: false,
                    reason: Some(format!("Session list is unavailable: {error}")),
                    ..InboxStatus::default()
                };
            }
        };
        let mut messages = Vec::new();
        for meta in sessions {
            if meta.archived || Some(meta.id.as_str()) == active_session {
                continue;
            }
            let Ok(events) = read_events(&self.home.session_dir(&meta.id)) else {
                continue;
            };
            let Some(message) = latest_message(&meta, &events) else {
                continue;
            };
            let read_seq = config.session_reads.get(&meta.id).copied().unwrap_or(0);
            messages.push(InboxMessage {
                id: format!("inbox-{}-{}", meta.id, message.seq),
                session_id: meta.id.clone(),
                sender: if meta.title.trim().is_empty() {
                    "Session".to_string()
                } else {
                    meta.title.clone()
                },
                body: message.body,
                time: message.time,
                unread: message.seq > read_seq,
                kind: message.kind,
                event_seq: message.seq,
            });
        }
        messages.sort_by(|left, right| {
            right
                .time
                .cmp(&left.time)
                .then_with(|| right.id.cmp(&left.id))
        });
        messages.truncate(50);
        let unread_count = messages.iter().filter(|message| message.unread).count();
        InboxStatus {
            available: true,
            reason: None,
            unread_count,
            messages,
        }
    }

    pub fn mark_session_read(&self, id: &str) -> Result<(), HostError> {
        let (meta, dir) = find_session(&self.home, id)?;
        let last_seq = read_events(&dir)
            .ok()
            .and_then(|events| events.last().map(|event| event.seq))
            .unwrap_or(0);
        let mut config = Config::load(&self.home)?;
        config.session_reads.insert(meta.id, last_seq);
        config.save(&self.home)
    }
}

struct LatestMessage {
    seq: u64,
    time: String,
    kind: String,
    body: String,
}

fn latest_message(
    meta: &crate::session_store::SessionMeta,
    events: &[crate::session_store::StoredEvent],
) -> Option<LatestMessage> {
    let mut latest: Option<LatestMessage> = None;
    let mut pending: BTreeMap<String, LatestMessage> = BTreeMap::new();
    for stored in events {
        match &stored.event {
            Event::AssistantMessage { text, .. } if !text.trim().is_empty() => {
                latest = Some(LatestMessage {
                    seq: stored.seq,
                    time: stored.timestamp.clone(),
                    kind: "assistant".to_string(),
                    body: text.clone(),
                });
            }
            Event::ApprovalRequested { request, .. } => {
                pending.insert(
                    request.id.clone(),
                    LatestMessage {
                        seq: stored.seq,
                        time: stored.timestamp.clone(),
                        kind: "needs_input".to_string(),
                        body: format!("Approval needed: {}", request.title),
                    },
                );
            }
            Event::ApprovalResolved { resolution, .. } => {
                pending.remove(&resolution.request_id);
            }
            Event::QuestionRequested { request, .. } => {
                pending.insert(
                    request.id.clone(),
                    LatestMessage {
                        seq: stored.seq,
                        time: stored.timestamp.clone(),
                        kind: "needs_input".to_string(),
                        body: format!("Question: {}", request.title),
                    },
                );
            }
            Event::QuestionResolved { response, .. } => {
                pending.remove(&response.request_id);
            }
            Event::Error { message, .. } if !message.trim().is_empty() => {
                latest = Some(LatestMessage {
                    seq: stored.seq,
                    time: stored.timestamp.clone(),
                    kind: "error".to_string(),
                    body: message.clone(),
                });
            }
            _ => {}
        }
    }
    if let Some(latest_pending) = pending.into_values().max_by_key(|message| message.seq) {
        if latest
            .as_ref()
            .is_none_or(|current| latest_pending.seq >= current.seq)
        {
            latest = Some(latest_pending);
        }
    }
    latest.or_else(|| {
        (meta.status == "interrupted").then(|| LatestMessage {
            seq: events.last().map(|event| event.seq).unwrap_or(0),
            time: meta.updated_at.clone(),
            kind: "error".to_string(),
            body: "The session stopped before the turn finished.".to_string(),
        })
    })
}

#[cfg(test)]
mod tests {
    use crate::host::Host;
    use crate::session_store::{new_session_dir, save_session, EventLog, SessionMeta};
    use dot_code_core::event::Event;

    #[test]
    fn background_session_messages_are_unread_until_marked_read() {
        let home = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let (id, dir) = new_session_dir(&host.home).unwrap();
        let mut meta = SessionMeta::new(id.clone(), "/work".to_string());
        meta.title = "Background".to_string();
        save_session(&dir, &meta).unwrap();
        let mut log = EventLog::open(&dir).unwrap();
        log.append(Event::AssistantMessage {
            session_id: id.clone(),
            text: "Finished the background task.".to_string(),
        });
        let inbox = host.inbox(Some("another-session"));
        assert!(inbox.available);
        assert_eq!(inbox.unread_count, 1);
        assert_eq!(inbox.messages[0].sender, "Background");
        assert_eq!(inbox.messages[0].kind, "assistant");
        host.mark_session_read(&id).unwrap();
        let inbox = host.inbox(Some("another-session"));
        assert_eq!(inbox.unread_count, 0);
        assert!(!inbox.messages[0].unread);
        assert!(host.inbox(Some(&id)).messages.is_empty());
    }
}

//! Workspace peering snapshots for views (members, events, messages, alerts).
use crate::host::Home;
use crate::peering::{
    Event, EventQuery, MemberInfo, Message, PeerSession, now_ms, peers_root, query_events,
    read_seen,
};
use std::path::Path;

#[derive(Clone, Debug)]
pub struct PeerMessageEntry {
    pub message: Message,
    pub unread: bool,
}

#[derive(Clone, Debug)]
pub struct PeersSnapshot {
    /// Peers excluding the current session, online first then newest.
    pub members: Vec<MemberInfo>,
    pub self_id: Option<String>,
    pub now_ms: u64,
    pub events: Vec<Event>,
    pub messages: Vec<PeerMessageEntry>,
    pub alerts: Vec<String>,
}

pub fn snapshot(
    home: &Home,
    workspace: Option<&Path>,
    self_id: Option<&str>,
    session_dir: Option<&Path>,
    members: &[MemberInfo],
    messages: &[Message],
    alerts: &[String],
) -> PeersSnapshot {
    let now = now_ms();
    let mut peers: Vec<MemberInfo> = members
        .iter()
        .filter(|member| Some(member.session_id.as_str()) != self_id)
        .cloned()
        .collect();
    peers.sort_by(|a, b| {
        let online = |member: &MemberInfo| !PeerSession::online(member, now);
        online(a)
            .cmp(&online(b))
            .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
            .then_with(|| a.session_id.cmp(&b.session_id))
    });
    let events = match workspace {
        Some(workspace) => {
            let root = peers_root(home.root(), workspace);
            query_events(
                &root,
                &EventQuery {
                    since: None,
                    limit: 40,
                    kind: None,
                    from: None,
                },
            )
        }
        None => Vec::new(),
    };
    let seen = session_dir.map(read_seen).unwrap_or_default();
    let messages = messages
        .iter()
        .rev()
        .take(40)
        .map(|message| PeerMessageEntry {
            unread: !seen.message_read.contains(&message.id),
            message: message.clone(),
        })
        .collect();
    PeersSnapshot {
        members: peers,
        self_id: self_id.map(ToString::to_string),
        now_ms: now,
        events,
        messages,
        alerts: alerts.to_vec(),
    }
}

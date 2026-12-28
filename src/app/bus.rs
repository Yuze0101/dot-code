//! In-process pub/sub bus for session event streams.
//!
//! A future daemon wraps this bus with a transport loop: commands drive a
//! `SessionController`, worker events become `EventEnvelope`s with per-session
//! sequence numbers, and clients attach with a cursor to receive a snapshot
//! plus a replay window or live events. Fast/slow clients are decoupled by
//! bounded replay + per-subscriber channels; a stalled subscriber is dropped.
use crate::app::protocol::{
    AttachRequest, AttachResponse, Cursor, EventEnvelope, SessionEvent, SessionSnapshot,
};
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};

const DEFAULT_REPLAY_CAPACITY: usize = 1024;

struct SessionChannel {
    next_seq: Cursor,
    replay: VecDeque<EventEnvelope>,
    snapshot: Option<SessionSnapshot>,
    subscribers: Vec<Sender<EventEnvelope>>,
}

impl SessionChannel {
    fn new(snapshot: Option<SessionSnapshot>) -> Self {
        Self {
            next_seq: 1,
            replay: VecDeque::new(),
            snapshot,
            subscribers: Vec::new(),
        }
    }
}

pub struct SessionEventBus {
    inner: Mutex<HashMap<String, SessionChannel>>,
    replay_capacity: usize,
}

impl Default for SessionEventBus {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionEventBus {
    pub fn new() -> Self {
        Self::with_replay_capacity(DEFAULT_REPLAY_CAPACITY)
    }

    pub fn with_replay_capacity(replay_capacity: usize) -> Self {
        Self {
            inner: Mutex::new(HashMap::new()),
            replay_capacity: replay_capacity.max(1),
        }
    }

    /// Register or refresh the snapshot a client receives when attaching.
    pub fn register_session(&self, snapshot: SessionSnapshot) -> Cursor {
        let session_id = snapshot.session_id.clone();
        let mut inner = self.inner.lock().unwrap();
        let channel = inner
            .entry(session_id)
            .or_insert_with(|| SessionChannel::new(None));
        channel.snapshot = Some(snapshot);
        channel.next_seq.saturating_sub(1)
    }

    pub fn update_snapshot(&self, snapshot: SessionSnapshot) -> Cursor {
        self.register_session(snapshot)
    }

    /// Append an event to a session's ordered stream and fan it out to all
    /// attached subscribers. Returns the assigned envelope.
    pub fn publish(&self, session_id: &str, event: SessionEvent) -> EventEnvelope {
        let timestamp_ms = crate::peering::now_ms();
        let mut inner = self.inner.lock().unwrap();
        let channel = inner
            .entry(session_id.to_string())
            .or_insert_with(|| SessionChannel::new(None));
        let seq = channel.next_seq;
        channel.next_seq += 1;
        let envelope = EventEnvelope {
            seq,
            session_id: session_id.to_string(),
            timestamp_ms,
            event,
        };
        channel.replay.push_back(envelope.clone());
        while channel.replay.len() > self.replay_capacity {
            channel.replay.pop_front();
        }
        channel
            .subscribers
            .retain(|subscriber| subscriber.send(envelope.clone()).is_ok());
        envelope
    }

    /// Attach a client to a session, returning its snapshot and a replay of
    /// events after `cursor` when still inside the replay window plus a live
    /// receiver for future events.
    pub fn attach(
        &self,
        request: AttachRequest,
        fallback_snapshot: Option<SessionSnapshot>,
    ) -> Result<(AttachResponse, Receiver<EventEnvelope>), String> {
        let mut inner = self.inner.lock().unwrap();
        let channel = inner
            .entry(request.session_id.clone())
            .or_insert_with(|| SessionChannel::new(fallback_snapshot.clone()));
        if channel.snapshot.is_none() && fallback_snapshot.is_some() {
            channel.snapshot = fallback_snapshot;
        }
        let snapshot = channel
            .snapshot
            .clone()
            .ok_or_else(|| format!("unknown session {}", request.session_id))?;
        let current = channel.next_seq.saturating_sub(1);
        let mut replayed = Vec::new();
        let mut truncated = false;
        if let Some(cursor) = request.cursor {
            if cursor > current {
                truncated = true;
            } else if cursor < current {
                let earliest = channel.replay.front().map(|envelope| envelope.seq);
                match earliest {
                    Some(first) if first <= cursor + 1 => {
                        replayed = channel
                            .replay
                            .iter()
                            .filter(|envelope| envelope.seq > cursor)
                            .cloned()
                            .collect();
                    }
                    _ => {
                        truncated = true;
                    }
                }
            }
        }
        let (tx, rx) = mpsc::channel();
        channel.subscribers.push(tx);
        Ok((
            AttachResponse {
                session_id: request.session_id,
                snapshot,
                cursor: current,
                replayed,
                truncated,
                writer: false,
                writer_client: None,
            },
            rx,
        ))
    }

    pub fn latest_cursor(&self, session_id: &str) -> Option<Cursor> {
        let inner = self.inner.lock().unwrap();
        inner
            .get(session_id)
            .map(|channel| channel.next_seq.saturating_sub(1))
    }

    pub fn snapshot(&self, session_id: &str) -> Option<SessionSnapshot> {
        let inner = self.inner.lock().unwrap();
        inner
            .get(session_id)
            .and_then(|channel| channel.snapshot.clone())
    }

    pub fn subscriber_count(&self, session_id: &str) -> usize {
        let inner = self.inner.lock().unwrap();
        inner
            .get(session_id)
            .map(|channel| channel.subscribers.len())
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::agent::AgentEvent;

    fn snapshot(session_id: &str) -> SessionSnapshot {
        SessionSnapshot {
            session_id: session_id.to_string(),
            title: "demo".to_string(),
            cwd: "/tmp".to_string(),
            tool: "auto".to_string(),
            model: None,
            effort: None,
            name: None,
            role: None,
            context_window_override: None,
            archived: false,
            tools: Vec::new(),
            running: false,
            jobs_running: Vec::new(),
            peer_alerts: Vec::new(),
            history: None,
        }
    }

    fn notice(text: &str) -> SessionEvent {
        SessionEvent::Agent {
            event: AgentEvent::Notice {
                message: text.to_string(),
            },
        }
    }

    #[test]
    fn publishes_ordered_events_and_replays_after_cursor() {
        let bus = SessionEventBus::new();
        bus.register_session(snapshot("s1"));
        assert_eq!(bus.publish("s1", notice("one")).seq, 1);
        assert_eq!(bus.publish("s1", notice("two")).seq, 2);
        assert_eq!(bus.publish("s1", notice("three")).seq, 3);

        let (response, rx) = bus
            .attach(
                AttachRequest {
                    session_id: "s1".to_string(),
                    cursor: Some(1),
                    writer: false,
                },
                None,
            )
            .unwrap();
        assert_eq!(response.cursor, 3);
        assert!(!response.truncated);
        let seqs: Vec<u64> = response.replayed.iter().map(|event| event.seq).collect();
        assert_eq!(seqs, vec![2, 3]);

        let (head, _rx2) = bus
            .attach(
                AttachRequest {
                    session_id: "s1".to_string(),
                    cursor: None,
                    writer: false,
                },
                None,
            )
            .unwrap();
        assert_eq!(head.cursor, 3);
        assert!(head.replayed.is_empty());
        assert!(!head.truncated);

        let live = bus.publish("s1", notice("four"));
        assert_eq!(live.seq, 4);
        assert_eq!(rx.recv().unwrap().seq, 4);
        assert_eq!(bus.subscriber_count("s1"), 2);
    }

    #[test]
    fn attach_truncates_when_replay_window_was_exceeded() {
        let bus = SessionEventBus::with_replay_capacity(2);
        bus.register_session(snapshot("s1"));
        for index in 1..=3 {
            bus.publish("s1", notice(&format!("event {index}")));
        }
        let (response, _rx) = bus
            .attach(
                AttachRequest {
                    session_id: "s1".to_string(),
                    cursor: Some(0),
                    writer: false,
                },
                None,
            )
            .unwrap();
        assert!(response.truncated);
        assert!(response.replayed.is_empty());
        assert_eq!(response.cursor, 3);
        assert_eq!(response.snapshot.session_id, "s1");

        let (ahead, _rx2) = bus
            .attach(
                AttachRequest {
                    session_id: "s1".to_string(),
                    cursor: Some(10),
                    writer: false,
                },
                None,
            )
            .unwrap();
        assert!(ahead.truncated);
        assert!(ahead.replayed.is_empty());
        assert_eq!(ahead.cursor, 3);
    }

    #[test]
    fn attach_with_fallback_snapshot_and_unknown_session_error() {
        let bus = SessionEventBus::new();
        let err = bus
            .attach(
                AttachRequest {
                    session_id: "missing".to_string(),
                    cursor: None,
                    writer: false,
                },
                None,
            )
            .unwrap_err();
        assert!(err.contains("unknown session missing"));

        let (response, _rx) = bus
            .attach(
                AttachRequest {
                    session_id: "fresh".to_string(),
                    cursor: None,
                    writer: false,
                },
                Some(snapshot("fresh")),
            )
            .unwrap();
        assert_eq!(response.snapshot.session_id, "fresh");
        assert_eq!(response.cursor, 0);
    }

    #[test]
    fn publish_prunes_dropped_subscribers() {
        let bus = SessionEventBus::new();
        bus.register_session(snapshot("s1"));
        let (_response, rx) = bus
            .attach(
                AttachRequest {
                    session_id: "s1".to_string(),
                    cursor: None,
                    writer: false,
                },
                None,
            )
            .unwrap();
        assert_eq!(bus.subscriber_count("s1"), 1);
        drop(rx);
        bus.publish("s1", notice("after-detach"));
        assert_eq!(bus.subscriber_count("s1"), 0);
    }
}

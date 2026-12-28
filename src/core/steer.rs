//! Mid-turn user messages: queued follow-ups (delivered before the next tool call / step)
//! and steers (delivered immediately, interrupting in-flight provider or tool work).
use crate::core::images::PreparedImage;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug)]
pub struct SteerMessage {
    /// Queue-managed messages carry the frontend follow-up id so delivery/removal can be synced.
    pub id: Option<u64>,
    pub text: String,
    pub images: Vec<PreparedImage>,
}

#[derive(Clone, Debug, Default)]
pub struct SteerQueue {
    inner: Arc<Mutex<VecDeque<SteerMessage>>>,
    pending: Arc<AtomicBool>,
}

impl SteerQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&self, message: SteerMessage) {
        if let Ok(mut queue) = self.inner.lock() {
            queue.push_back(message);
            self.pending.store(true, Ordering::SeqCst);
        }
    }

    pub fn drain(&self) -> Vec<SteerMessage> {
        match self.inner.lock() {
            Ok(mut queue) => {
                let messages: Vec<SteerMessage> = queue.drain(..).collect();
                self.pending.store(!queue.is_empty(), Ordering::SeqCst);
                messages
            }
            Err(_) => Vec::new(),
        }
    }

    /// Remove a queued message by id (used when a queued message is withdrawn or steered).
    pub fn remove_id(&self, id: u64) -> Option<SteerMessage> {
        let mut queue = self.inner.lock().ok()?;
        let position = queue.iter().position(|message| message.id == Some(id))?;
        let removed = queue.remove(position)?;
        self.pending.store(!queue.is_empty(), Ordering::SeqCst);
        Some(removed)
    }

    /// Move a queued message by id by delta positions, clamped to the queue.
    pub fn move_id(&self, id: u64, delta: isize) -> Option<usize> {
        let mut queue = self.inner.lock().ok()?;
        let position = queue.iter().position(|message| message.id == Some(id))?;
        let len = queue.len();
        let target = (position as isize + delta).clamp(0, len as isize - 1) as usize;
        if target != position {
            let message = queue.remove(position)?;
            queue.insert(target, message);
        }
        Some(target)
    }

    /// Flag observed by derived cancel tokens to interrupt in-flight work for steers.
    pub fn pending_flag(&self) -> Arc<AtomicBool> {
        self.pending.clone()
    }

    pub fn is_empty(&self) -> bool {
        self.inner
            .lock()
            .map(|queue| queue.is_empty())
            .unwrap_or(true)
    }

    pub fn len(&self) -> usize {
        self.inner.lock().map(|queue| queue.len()).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(text: &str) -> SteerMessage {
        SteerMessage {
            id: None,
            text: text.into(),
            images: Vec::new(),
        }
    }

    #[test]
    fn drain_preserves_order_and_empties() {
        let queue = SteerQueue::new();
        queue.push(message("one"));
        queue.push(message("two"));
        assert_eq!(queue.len(), 2);
        assert!(queue.pending_flag().load(Ordering::SeqCst));
        let messages = queue.drain();
        assert_eq!(
            messages.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(),
            ["one", "two"]
        );
        assert!(queue.is_empty());
        assert!(!queue.pending_flag().load(Ordering::SeqCst));
    }

    #[test]
    fn remove_and_move_follow_up_ids() {
        let queue = SteerQueue::new();
        for (id, text) in [(1, "one"), (2, "two"), (3, "three")] {
            queue.push(SteerMessage {
                id: Some(id),
                text: text.into(),
                images: Vec::new(),
            });
        }
        assert_eq!(queue.move_id(3, -2), Some(0));
        assert_eq!(queue.remove_id(2).map(|m| m.text).as_deref(), Some("two"));
        let texts: Vec<String> = queue.drain().into_iter().map(|m| m.text).collect();
        assert_eq!(texts, ["three", "one"]);
        assert!(queue.remove_id(1).is_none());
    }
}

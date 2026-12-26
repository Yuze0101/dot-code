//! Mid-turn user steering messages drained by the agent at step boundaries.
use crate::core::images::PreparedImage;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug)]
pub struct SteerMessage {
    pub text: String,
    pub images: Vec<PreparedImage>,
}

#[derive(Clone, Debug, Default)]
pub struct SteerQueue {
    inner: Arc<Mutex<VecDeque<SteerMessage>>>,
}

impl SteerQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&self, message: SteerMessage) {
        if let Ok(mut queue) = self.inner.lock() {
            queue.push_back(message);
        }
    }

    pub fn drain(&self) -> Vec<SteerMessage> {
        self.inner
            .lock()
            .map(|mut queue| queue.drain(..).collect())
            .unwrap_or_default()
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

    #[test]
    fn drain_preserves_order_and_empties() {
        let queue = SteerQueue::new();
        queue.push(SteerMessage {
            text: "one".into(),
            images: Vec::new(),
        });
        queue.push(SteerMessage {
            text: "two".into(),
            images: Vec::new(),
        });
        assert_eq!(queue.len(), 2);
        let messages = queue.drain();
        assert_eq!(
            messages.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(),
            ["one", "two"]
        );
        assert!(queue.is_empty());
    }
}

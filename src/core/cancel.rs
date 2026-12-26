use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Debug)]
enum CancelLink {
    Flag(Arc<AtomicBool>),
    Token(CancelToken),
}

#[derive(Clone, Debug)]
pub struct CancelToken {
    inner: Arc<AtomicBool>,
    links: Vec<CancelLink>,
}

impl Default for CancelToken {
    fn default() -> Self {
        Self {
            inner: Arc::new(AtomicBool::new(false)),
            links: Vec::new(),
        }
    }
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.inner.store(true, Ordering::SeqCst);
    }

    /// A derived token that is cancelled when this token is cancelled or the
    /// external flag is set. Cancelling the derived token does not cancel the parent.
    pub fn linked_flag(&self, flag: Arc<AtomicBool>) -> Self {
        Self {
            inner: Arc::new(AtomicBool::new(false)),
            links: vec![CancelLink::Token(self.clone()), CancelLink::Flag(flag)],
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.inner.load(Ordering::SeqCst)
            || self.links.iter().any(|link| match link {
                CancelLink::Flag(flag) => flag.load(Ordering::SeqCst),
                CancelLink::Token(token) => token.is_cancelled(),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linked_token_follows_parent_and_flag() {
        let parent = CancelToken::new();
        let flag = Arc::new(AtomicBool::new(false));
        let linked = parent.linked_flag(flag.clone());
        assert!(!linked.is_cancelled());
        flag.store(true, Ordering::SeqCst);
        assert!(linked.is_cancelled());
        assert!(!parent.is_cancelled());
        flag.store(false, Ordering::SeqCst);
        assert!(!linked.is_cancelled());
        parent.cancel();
        assert!(linked.is_cancelled());
    }
}

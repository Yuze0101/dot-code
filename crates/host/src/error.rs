use dot_code_core::agent::AgentError;
use std::io;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum HostError {
    #[error("{0}")]
    Message(String),
    #[error("session is busy: {0}")]
    SessionBusy(String),
    #[error("session not found: {0}")]
    SessionNotFound(String),
    #[error("ambiguous session id: {0}")]
    AmbiguousSession(String),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Agent(#[from] AgentError),
    #[error("{0}")]
    Rewind(#[from] crate::rewind::RewindError),
}

impl HostError {
    pub fn message(message: impl Into<String>) -> Self {
        Self::Message(message.into())
    }
}

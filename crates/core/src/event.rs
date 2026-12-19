use crate::images::ImageSummary;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_tokens: u64,
}

impl Usage {
    pub fn add_assign(&mut self, other: Usage) {
        self.input_tokens += other.input_tokens;
        self.output_tokens += other.output_tokens;
        self.cached_tokens += other.cached_tokens;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeStatus {
    Added,
    Modified,
    Deleted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChange {
    pub path: String,
    pub status: ChangeStatus,
    pub added: u32,
    pub removed: u32,
    pub binary: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Session {
        session_id: String,
        title: String,
        cwd: String,
        resumed: bool,
    },
    UserMessage {
        session_id: String,
        text: String,
        #[serde(default)]
        images: Vec<ImageSummary>,
    },
    TurnStarted {
        session_id: String,
        turn: u32,
    },
    TextDelta {
        session_id: String,
        delta: String,
    },
    ReasoningDelta {
        session_id: String,
        delta: String,
    },
    AssistantMessage {
        session_id: String,
        text: String,
    },
    ToolStarted {
        session_id: String,
        call_id: String,
        command: String,
        #[serde(default)]
        description: String,
    },
    ToolFinished {
        session_id: String,
        call_id: String,
        #[serde(default)]
        description: String,
        exit_code: Option<i32>,
        status: String,
        duration_ms: u64,
        output_path: String,
        output_preview: String,
    },
    ContextEdited {
        session_id: String,
        accepted: bool,
        before_items: usize,
        after_items: usize,
        tokens_before: u64,
        tokens_after: u64,
        error: Option<String>,
    },
    UsageUpdated {
        session_id: String,
        usage: Usage,
        cost_usd: Option<f64>,
        context_tokens: u64,
        #[serde(default)]
        context_window: Option<u64>,
    },
    Changes {
        session_id: String,
        step: u32,
        call_id: String,
        patch_path: String,
        files: Vec<FileChange>,
    },
    Note {
        session_id: String,
        message: String,
        error: bool,
    },
    TurnFinished {
        session_id: String,
        status: String,
        reply: String,
        turns: u32,
        usage: Usage,
        cost_usd: Option<f64>,
        #[serde(default)]
        elapsed_ms: u64,
    },
    Error {
        session_id: String,
        message: String,
    },
}

impl Event {
    pub fn is_durable(&self) -> bool {
        !matches!(self, Event::TextDelta { .. } | Event::ReasoningDelta { .. })
    }
}

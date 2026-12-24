use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextBreakdown {
    pub system_tokens: u64,
    pub tool_schema_tokens: u64,
    pub tool_result_tokens: u64,
    pub message_tokens: u64,
    #[serde(default)]
    pub image_tokens: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextTokenSource {
    ProviderUsage,
    #[default]
    Estimated,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextDetails {
    pub estimated_tokens: u64,
    pub breakdown: ContextBreakdown,
    #[serde(default)]
    pub free_tokens: Option<u64>,
    #[serde(default)]
    pub cache_read_tokens: u64,
    #[serde(default)]
    pub compaction_threshold_tokens: Option<u64>,
    #[serde(default)]
    pub manual_compaction_available: bool,
    #[serde(default)]
    pub tokens_source: ContextTokenSource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReconnectPhase {
    Disconnected,
    Reconnecting,
    Recovered,
    Failed,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReconnectStage {
    Request,
    Stream,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReconnectStatus {
    pub phase: ReconnectPhase,
    pub stage: ReconnectStage,
    pub attempt: u32,
    pub max_attempts: u32,
    #[serde(default)]
    pub delay_ms: u64,
    pub message: String,
    pub resumes_turn: bool,
    pub can_retry_now: bool,
    pub can_cancel: bool,
}

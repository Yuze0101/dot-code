mod anthropic;
mod chat;
mod http;
mod responses;

use crate::cancel::CancelToken;
use crate::event::Usage;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderKind {
    #[serde(rename = "openai-responses")]
    Responses,
    #[serde(rename = "anthropic")]
    Anthropic,
    #[serde(rename = "openai-chat")]
    Chat,
}

impl ProviderKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ProviderKind::Responses => "openai-responses",
            ProviderKind::Anthropic => "anthropic",
            ProviderKind::Chat => "openai-chat",
        }
    }

    pub fn default_api_base(self) -> &'static str {
        match self {
            ProviderKind::Responses => "https://api.openai.com/v1",
            ProviderKind::Anthropic => "https://api.anthropic.com/v1",
            ProviderKind::Chat => "https://api.openai.com/v1",
        }
    }
}

impl fmt::Display for ProviderKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ProviderKind {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "openai-responses" | "responses" => Ok(ProviderKind::Responses),
            "anthropic" => Ok(ProviderKind::Anthropic),
            "openai-chat" | "chat" => Ok(ProviderKind::Chat),
            other => Err(format!(
                "unknown provider {other}; use openai-responses, anthropic, or openai-chat"
            )),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ProviderConfig {
    pub kind: ProviderKind,
    pub model: String,
    pub api_base: String,
    pub api_key: Option<String>,
    pub headers: BTreeMap<String, String>,
    pub max_output_tokens: Option<u32>,
    pub reasoning_effort: Option<String>,
    pub request_timeout: Duration,
    pub stream_timeout: Duration,
    pub extra: Option<Value>,
}

#[derive(Clone, Debug)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModelInfo {
    pub id: String,
    pub display_name: Option<String>,
}

pub trait TraceSink: Send + Sync {
    fn request(&self, payload: &Value);
    fn response(&self, payload: &Value);
}

pub struct ProviderRequest<'a> {
    pub instructions: &'a str,
    pub items: &'a [Value],
    pub tool: &'a ToolSpec,
    pub trace: Option<&'a dyn TraceSink>,
    pub cancel: &'a CancelToken,
}

#[derive(Clone, Debug)]
pub enum StreamEvent {
    TextDelta(String),
    ReasoningDelta(String),
}

#[derive(Clone, Debug)]
pub struct ProviderOutput {
    pub items: Vec<Value>,
    pub text: String,
    pub usage: Usage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderErrorKind {
    Cancelled,
    RateLimit,
    Retryable,
    Auth,
    InvalidRequest,
    Other,
}

#[derive(Clone, Debug)]
pub struct ProviderError {
    pub kind: ProviderErrorKind,
    pub message: String,
    pub retry_after: Option<Duration>,
    pub status: Option<u16>,
}

impl ProviderError {
    pub fn new(kind: ProviderErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            retry_after: None,
            status: None,
        }
    }

    pub fn cancelled() -> Self {
        Self::new(ProviderErrorKind::Cancelled, "request cancelled")
    }

    pub fn is_retryable(&self) -> bool {
        matches!(
            self.kind,
            ProviderErrorKind::RateLimit | ProviderErrorKind::Retryable
        )
    }
}

pub trait Provider: Send + Sync {
    fn name(&self) -> &'static str;
    fn list_models(&self) -> Result<Vec<ModelInfo>, ProviderError>;
    fn complete(
        &self,
        request: &ProviderRequest<'_>,
        emit: &mut dyn FnMut(StreamEvent),
    ) -> Result<ProviderOutput, ProviderError>;
}

pub fn build_provider(config: &ProviderConfig) -> Result<Box<dyn Provider>, ProviderError> {
    match config.kind {
        ProviderKind::Responses => Ok(Box::new(responses::ResponsesProvider::new(config.clone()))),
        ProviderKind::Anthropic => Ok(Box::new(anthropic::AnthropicProvider::new(config.clone()))),
        ProviderKind::Chat => Ok(Box::new(chat::ChatProvider::new(config.clone()))),
    }
}

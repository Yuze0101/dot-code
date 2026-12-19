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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
}

pub fn model_info_from_json(item: &Value) -> Option<ModelInfo> {
    let id = item.get("id").and_then(Value::as_str)?.to_string();
    let display_name = item
        .get("display_name")
        .and_then(Value::as_str)
        .map(ToString::to_string);
    let context_window = [
        "context_window",
        "context_length",
        "max_context_window",
        "max_model_len",
        "input_token_limit",
    ]
    .iter()
    .find_map(|key| item.get(*key).and_then(Value::as_u64));
    Some(ModelInfo {
        id,
        display_name,
        context_window,
    })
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
    pub truncated: Option<String>,
    pub refused: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorStage {
    Request,
    Stream,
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
    pub code: Option<String>,
    pub stage: ErrorStage,
}

impl ProviderError {
    pub fn new(kind: ProviderErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            retry_after: None,
            status: None,
            code: None,
            stage: ErrorStage::Request,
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

    pub fn in_stream(&self) -> bool {
        self.stage == ErrorStage::Stream
    }

    pub fn is_context_overflow(&self) -> bool {
        self.status == Some(413)
            || self.code.as_deref().is_some_and(is_context_overflow_code)
            || is_context_overflow_text(&self.message)
    }

    pub fn is_unpaired_tool_error(&self) -> bool {
        self.status == Some(400) && is_unpaired_tool_text(&self.message)
    }

    pub fn is_image_rejection(&self) -> bool {
        let lower = self.message.to_ascii_lowercase();
        let code = self.code.as_deref().unwrap_or("").to_ascii_lowercase();
        let named = code.contains("invalid_image")
            || lower.contains("input_image")
            || lower.contains("invalid_image")
            || lower.contains("invalid image")
            || lower.contains("could not process image")
            || lower.contains("could not process the image")
            || (lower.contains("image data")
                && (lower.contains("invalid")
                    || lower.contains("decode")
                    || lower.contains("valid image")));
        if named {
            return true;
        }
        let image_word = lower
            .split(|character: char| !character.is_ascii_alphanumeric())
            .any(|word| matches!(word, "image" | "images" | "vision" | "multimodal"));
        image_word && matches!(self.status, Some(400 | 422))
    }

    pub fn as_stream(mut self) -> Self {
        self.stage = ErrorStage::Stream;
        self
    }
}

pub fn is_context_overflow_code(code: &str) -> bool {
    let code = code.to_ascii_lowercase();
    code.contains("context_length")
        || code.contains("context_window")
        || code.contains("context_window_exceeded")
        || code.contains("maximum_context")
        || code.contains("model_context_window")
}

pub fn is_context_overflow_text(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if lower.contains("rate limit")
        || lower.contains("too many requests")
        || lower.contains("throttl")
    {
        return false;
    }
    [
        "context_length_exceeded",
        "context length exceeded",
        "context window exceeded",
        "context window exceeds",
        "exceeds the available context size",
        "exceeds the context window",
        "exceed the context window",
        "exceeded the model's context size",
        "exceeded model token limit",
        "maximum context length",
        "maximum context",
        "maximum prompt length",
        "prompt is too long",
        "prompt too long",
        "input token count",
        "input is too long",
        "input exceeds",
        "reduce the length of the messages",
        "context_length",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

pub fn is_unpaired_tool_text(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "`tool_use` ids were found without `tool_result` blocks",
        "no tool output found for function call",
        "no tool call found for function call output",
        "must be followed by tool messages responding to each",
        "number of function response parts",
        "not the same number of function calls and responses",
        "tool_use ids were found without tool_result",
        "tool_result blocks",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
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

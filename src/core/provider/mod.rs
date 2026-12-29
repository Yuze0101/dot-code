mod anthropic;
mod chat;
mod http;
mod responses;

use crate::core::cancel::CancelToken;
use crate::core::usage::Usage;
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

pub const REASONING_EFFORT_ORDER: &[&str] = &[
    "none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
];

pub fn normalize_reasoning_effort(value: &str) -> Option<String> {
    let trimmed = value.trim().to_ascii_lowercase();
    (!trimmed.is_empty()).then_some(trimmed)
}

pub fn normalize_reasoning_efforts(
    values: impl IntoIterator<Item = impl AsRef<str>>,
) -> Vec<String> {
    let mut levels: Vec<String> = Vec::new();
    for raw in values {
        let Some(value) = normalize_reasoning_effort(raw.as_ref()) else {
            continue;
        };
        if !levels.contains(&value) {
            levels.push(value);
        }
    }
    levels.sort_by_key(|value| {
        REASONING_EFFORT_ORDER
            .iter()
            .position(|level| level == value)
            .unwrap_or(REASONING_EFFORT_ORDER.len())
    });
    levels
}

pub fn clamp_reasoning_effort(requested: &str, supported: &[String]) -> Option<String> {
    if supported.is_empty() {
        return None;
    }
    let requested = normalize_reasoning_effort(requested)?;
    if supported.contains(&requested) {
        return Some(requested);
    }
    let rank = |value: &str| {
        REASONING_EFFORT_ORDER
            .iter()
            .position(|level| *level == value)
    };
    if let Some(requested_rank) = rank(&requested) {
        if let Some(best) = supported
            .iter()
            .filter_map(|level| rank(level).map(|value| (value, level)))
            .filter(|(value, _)| *value <= requested_rank)
            .max_by_key(|(value, _)| *value)
            .map(|(_, level)| level.clone())
        {
            return Some(best);
        }
        return supported
            .iter()
            .filter_map(|level| rank(level).map(|value| (value, level)))
            .min_by_key(|(value, _)| *value)
            .map(|(_, level)| level.clone());
    }
    None
}

fn effort_values(value: &Value) -> Option<Vec<String>> {
    let items = value.as_array()?;
    let levels: Vec<String> = items
        .iter()
        .filter_map(|item| match item {
            Value::String(level) => Some(level.clone()),
            Value::Object(object) => ["id", "name", "level", "effort"]
                .iter()
                .find_map(|key| object.get(*key).and_then(Value::as_str))
                .map(ToString::to_string),
            _ => None,
        })
        .collect();
    Some(normalize_reasoning_efforts(levels))
}

fn supported_map_levels(value: &Value) -> Option<Vec<String>> {
    let object = value.as_object()?;
    for key in ["levels", "available", "values", "efforts"] {
        if let Some(entry) = object.get(key) {
            if let Some(levels) = effort_values(entry) {
                return Some(levels);
            }
        }
    }
    let mut levels = Vec::new();
    for (name, entry) in object {
        if matches!(
            name.as_str(),
            "supported" | "enabled" | "default" | "default_effort"
        ) {
            continue;
        }
        let enabled = match entry {
            Value::Bool(enabled) => *enabled,
            Value::Object(details) => details
                .get("supported")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            _ => false,
        };
        if enabled {
            levels.push(name.clone());
        }
    }
    if levels.is_empty() && !object.is_empty() {
        return Some(Vec::new());
    }
    Some(normalize_reasoning_efforts(levels))
}

pub fn reasoning_efforts_from_json(item: &Value) -> Option<Vec<String>> {
    for key in [
        "reasoning_efforts",
        "supported_reasoning_efforts",
        "reasoning_levels",
        "supported_reasoning_levels",
        "reasoning_effort_levels",
        "thinking_levels",
    ] {
        let Some(entry) = item.get(key) else {
            continue;
        };
        if let Some(levels) = effort_values(entry) {
            return Some(levels);
        }
        if let Some(levels) = supported_map_levels(entry) {
            return Some(levels);
        }
    }
    let capabilities = item.get("capabilities")?;
    for key in [
        "reasoning_efforts",
        "supported_reasoning_efforts",
        "reasoning_levels",
        "thinking_levels",
        "effort",
        "reasoning_effort",
    ] {
        let Some(entry) = capabilities.get(key) else {
            continue;
        };
        if let Some(levels) = effort_values(entry) {
            return Some(levels);
        }
        if let Some(levels) = supported_map_levels(entry) {
            return Some(levels);
        }
    }
    None
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModelInfo {
    pub id: String,
    pub display_name: Option<String>,
    /// Provider/supplier name (magpie's `owned_by`, or an explicit `provider`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_efforts: Option<Vec<String>>,
}

pub fn model_info_from_json(item: &Value) -> Option<ModelInfo> {
    let id = item.get("id").and_then(Value::as_str)?.to_string();
    let display_name = item
        .get("display_name")
        .and_then(Value::as_str)
        .map(ToString::to_string);
    let provider = ["provider", "owned_by"]
        .iter()
        .find_map(|key| item.get(*key).and_then(Value::as_str))
        .map(str::trim)
        .filter(|value| !value.is_empty())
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
    let reasoning_efforts = reasoning_efforts_from_json(item);
    Some(ModelInfo {
        id,
        display_name,
        provider,
        context_window,
        reasoning_efforts,
    })
}

pub trait TraceSink: Send + Sync {
    fn request(&self, payload: &Value);
    fn response(&self, payload: &Value);
}

pub struct ProviderRequest<'a> {
    pub instructions: &'a str,
    pub items: &'a [Value],
    /// Ephemeral, wire-only context appended after the transcript (e.g. peer
    /// digest). Keeping it at the tail preserves the stable prefix for prompt
    /// caching while still showing it to the model.
    pub wire_context: Option<&'a str>,
    pub tools: &'a [ToolSpec],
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn model_info_passes_through_reported_reasoning_efforts() {
        let direct = model_info_from_json(&json!({
            "id": "model-a",
            "reasoning_efforts": ["HIGH", "low", "low"]
        }))
        .unwrap();
        assert_eq!(
            direct.reasoning_efforts,
            Some(vec!["low".to_string(), "high".to_string()])
        );

        let anthropic = model_info_from_json(&json!({
            "id": "claude-opus-5-5",
            "capabilities": {
                "effort": {
                    "low": {"supported": true},
                    "medium": {"supported": true},
                    "high": {"supported": true},
                    "xhigh": {"supported": false},
                    "max": {"supported": true}
                }
            }
        }))
        .unwrap();
        assert_eq!(
            anthropic.reasoning_efforts,
            Some(vec![
                "low".to_string(),
                "medium".to_string(),
                "high".to_string(),
                "max".to_string()
            ])
        );

        let absent = model_info_from_json(&json!({"id": "plain-model"})).unwrap();
        assert_eq!(absent.reasoning_efforts, None);
    }

    #[test]
    fn clamp_reasoning_effort_picks_nearest_supported_level() {
        let levels = normalize_reasoning_efforts(["low", "medium", "high"]);
        assert_eq!(
            clamp_reasoning_effort("xhigh", &levels).as_deref(),
            Some("high")
        );
        assert_eq!(
            clamp_reasoning_effort("minimal", &levels).as_deref(),
            Some("low")
        );
        assert_eq!(
            clamp_reasoning_effort("medium", &levels).as_deref(),
            Some("medium")
        );
        assert_eq!(clamp_reasoning_effort("high", &[]), None);
        assert_eq!(clamp_reasoning_effort("custom", &levels), None);
    }
}

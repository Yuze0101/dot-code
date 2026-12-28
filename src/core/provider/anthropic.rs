use super::http;
use super::{
    ModelInfo, Provider, ProviderConfig, ProviderError, ProviderErrorKind, ProviderOutput,
    ProviderRequest, StreamEvent, model_info_from_json,
};
use crate::core::context::{assistant_message, function_call, item_text};
use crate::core::images;
use crate::core::usage::Usage;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

pub struct AnthropicProvider {
    config: ProviderConfig,
}

impl AnthropicProvider {
    pub fn new(config: ProviderConfig) -> Self {
        Self { config }
    }
}

#[derive(Default)]
struct ToolAccumulator {
    id: String,
    name: String,
    arguments: String,
    initial_arguments: Option<String>,
}

impl Provider for AnthropicProvider {
    fn name(&self) -> &'static str {
        "anthropic"
    }

    fn list_models(&self) -> Result<Vec<ModelInfo>, ProviderError> {
        let value = http::get_json(&self.config, &http::endpoint(&self.config, "models"))?;
        Ok(value
            .get("data")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(model_info_from_json).collect())
            .unwrap_or_default())
    }

    fn complete(
        &self,
        request: &ProviderRequest<'_>,
        emit: &mut dyn FnMut(StreamEvent),
    ) -> Result<ProviderOutput, ProviderError> {
        let mut messages = to_anthropic_messages(request.items);
        if let Some(context) = request
            .wire_context
            .map(str::trim)
            .filter(|context| !context.is_empty())
        {
            push_block(
                &mut messages,
                "user",
                json!({"type": "text", "text": context}),
            );
        }
        let mut body = json!({
            "model": self.config.model,
            "max_tokens": self.config.max_output_tokens.unwrap_or(8192),
            "system": request.instructions,
            "messages": messages,
            "stream": true
        });
        if !request.tools.is_empty() {
            body["tools"] = Value::Array(
                request
                    .tools
                    .iter()
                    .map(|tool| {
                        json!({
                            "name": tool.name,
                            "description": tool.description,
                            "input_schema": tool.parameters
                        })
                    })
                    .collect(),
            );
        }
        if let Some(effort) = self
            .config
            .reasoning_effort
            .as_deref()
            .filter(|effort| *effort != "none")
        {
            body["output_config"] = json!({"effort": effort});
        }
        if let Some(Value::Object(extra)) = &self.config.extra {
            let target = body.as_object_mut().expect("object body");
            for (key, value) in extra {
                target.insert(key.clone(), value.clone());
            }
        }
        let url = http::endpoint(&self.config, "messages");
        if let Some(trace) = request.trace {
            trace.request(&json!({"provider": self.name(), "url": url, "body": body}));
        }
        let mut text = String::new();
        let mut tools: BTreeMap<usize, ToolAccumulator> = BTreeMap::new();
        let mut usage = Usage::default();
        let mut completed = false;
        let mut stop_reason: Option<String> = None;
        let mut refusal_text: Option<String> = None;
        let result = http::post_sse(
            &self.config,
            &url,
            &body,
            request.cancel,
            &mut |event_name, data| {
                if data.trim() == "[DONE]" {
                    return Ok(());
                }
                let value = http::parse_json(data)?;
                let kind = value
                    .get("type")
                    .and_then(Value::as_str)
                    .or(event_name)
                    .unwrap_or("");
                match kind {
                    "message_start" => {
                        if let Some(message_usage) = value.pointer("/message/usage") {
                            merge_anthropic_usage(&mut usage, message_usage);
                        }
                    }
                    "content_block_start" => {
                        let index =
                            value.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                        let block = value.get("content_block").cloned().unwrap_or(Value::Null);
                        match block.get("type").and_then(Value::as_str) {
                            Some("text") => {
                                if let Some(initial) = block.get("text").and_then(Value::as_str) {
                                    if !initial.is_empty() {
                                        text.push_str(initial);
                                        emit(StreamEvent::TextDelta(initial.to_string()));
                                    }
                                }
                            }
                            Some("tool_use") => {
                                let initial_arguments = block
                                    .get("input")
                                    .filter(|input| {
                                        input.as_object().is_some_and(|object| !object.is_empty())
                                    })
                                    .map(Value::to_string);
                                tools.insert(
                                    index,
                                    ToolAccumulator {
                                        id: block
                                            .get("id")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string(),
                                        name: block
                                            .get("name")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string(),
                                        arguments: String::new(),
                                        initial_arguments,
                                    },
                                );
                            }
                            Some("refusal") => {
                                if let Some(initial) = block.get("refusal").and_then(Value::as_str)
                                {
                                    refusal_text
                                        .get_or_insert_with(String::new)
                                        .push_str(initial);
                                }
                            }
                            _ => {}
                        }
                    }
                    "content_block_delta" => {
                        let index =
                            value.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                        let delta = value.get("delta").cloned().unwrap_or(Value::Null);
                        match delta.get("type").and_then(Value::as_str) {
                            Some("text_delta") => {
                                if let Some(part) = delta.get("text").and_then(Value::as_str) {
                                    text.push_str(part);
                                    if !part.is_empty() {
                                        emit(StreamEvent::TextDelta(part.to_string()));
                                    }
                                }
                            }
                            Some("thinking_delta") => {
                                if let Some(part) = delta.get("thinking").and_then(Value::as_str) {
                                    if !part.is_empty() {
                                        emit(StreamEvent::ReasoningDelta(part.to_string()));
                                    }
                                }
                            }
                            Some("input_json_delta") => {
                                if let Some(part) =
                                    delta.get("partial_json").and_then(Value::as_str)
                                {
                                    if let Some(tool) = tools.get_mut(&index) {
                                        tool.arguments.push_str(part);
                                    }
                                }
                            }
                            Some("refusal_delta") => {
                                if let Some(part) = delta
                                    .get("refusal")
                                    .or_else(|| delta.get("text"))
                                    .and_then(Value::as_str)
                                {
                                    refusal_text.get_or_insert_with(String::new).push_str(part);
                                }
                            }
                            _ => {}
                        }
                    }
                    "message_delta" => {
                        if let Some(delta_usage) = value.get("usage") {
                            merge_anthropic_usage(&mut usage, delta_usage);
                        }
                        if let Some(reason) =
                            value.pointer("/delta/stop_reason").and_then(Value::as_str)
                        {
                            stop_reason = Some(reason.to_string());
                        }
                    }
                    "message_stop" => completed = true,
                    "error" => return Err(http::error_from_payload(&value)),
                    _ => {}
                }
                Ok(())
            },
        );
        if let Err(error) = result {
            if let Some(trace) = request.trace {
                trace.response(&json!({"status": "error", "error": error.message}));
            }
            return Err(error);
        }
        if !completed {
            return Err(ProviderError::new(
                ProviderErrorKind::Retryable,
                "Anthropic stream ended before completion",
            )
            .as_stream());
        }
        let mut items = Vec::new();
        if !text.is_empty() {
            items.push(assistant_message(&text));
        }
        for (_, tool) in tools {
            let arguments = if !tool.arguments.is_empty() {
                if serde_json::from_str::<Value>(&tool.arguments).is_ok() {
                    tool.arguments
                } else {
                    tool.initial_arguments.unwrap_or_else(|| "{}".to_string())
                }
            } else {
                tool.initial_arguments.unwrap_or_else(|| "{}".to_string())
            };
            let call_id = if tool.id.is_empty() {
                format!("call_{}", &Uuid::new_v4().simple().to_string()[..12])
            } else {
                tool.id
            };
            let name = if tool.name.is_empty() {
                "unknown".to_string()
            } else {
                tool.name
            };
            items.push(function_call(&call_id, &name, &arguments));
        }
        let truncated = stop_reason.as_deref().and_then(|reason| {
            matches!(reason, "max_tokens" | "model_context_window_exceeded")
                .then(|| reason.to_string())
        });
        let refused = if stop_reason.as_deref() == Some("refusal") || refusal_text.is_some() {
            Some(refusal_text.unwrap_or_else(|| "safety classifier refusal".to_string()))
        } else {
            None
        };
        let output = ProviderOutput {
            items,
            text,
            usage,
            truncated,
            refused,
        };
        if let Some(trace) = request.trace {
            trace.response(&json!({
                "status": "completed",
                "text": output.text,
                "items": output.items,
                "usage": output.usage
            }));
        }
        Ok(output)
    }
}

/// Anthropic reports `input_tokens` as the **uncached** input only and lists
/// cache reads and cache writes separately. `Usage::input_tokens` is the total
/// prompt size (OpenAI semantics: cached tokens are a subset of the input), so
/// fold both cache counters into the total and keep `cached_tokens` as the
/// cache-read subset. Otherwise hit-rate and cost math treat the cached part
/// as missing and can report >100% cache hits.
fn merge_anthropic_usage(usage: &mut Usage, value: &Value) {
    let read = value
        .get("cache_read_input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let write = value
        .get("cache_creation_input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if let Some(input) = value.get("input_tokens").and_then(Value::as_u64) {
        usage.input_tokens = input + read + write;
    }
    if value.get("cache_read_input_tokens").is_some() {
        usage.cached_tokens = read;
    }
    if let Some(output) = value.get("output_tokens").and_then(Value::as_u64) {
        usage.output_tokens = output;
    }
}

fn push_block(messages: &mut Vec<Value>, role: &str, block: Value) {
    if let Some(last) = messages.last_mut() {
        if last.get("role").and_then(Value::as_str) == Some(role) {
            if let Some(content) = last.get_mut("content").and_then(Value::as_array_mut) {
                content.push(block);
                return;
            }
        }
    }
    messages.push(json!({"role": role, "content": [block]}));
}

fn to_anthropic_messages(items: &[Value]) -> Vec<Value> {
    let mut messages = Vec::new();
    for item in items {
        match item.get("type").and_then(Value::as_str) {
            Some("message") => {
                let role = if item.get("role").and_then(Value::as_str) == Some("assistant") {
                    "assistant"
                } else {
                    "user"
                };
                if role == "assistant" {
                    let text = item_text(item);
                    if !text.is_empty() {
                        push_block(&mut messages, role, json!({"type": "text", "text": text}));
                    }
                } else {
                    for block in anthropic_content_blocks(item) {
                        push_block(&mut messages, role, block);
                    }
                }
            }
            Some("function_call") => {
                let call_id = item.get("call_id").and_then(Value::as_str).unwrap_or("");
                let name = item.get("name").and_then(Value::as_str).unwrap_or("");
                let arguments = item
                    .get("arguments")
                    .and_then(Value::as_str)
                    .unwrap_or("{}");
                let input = serde_json::from_str::<Value>(arguments).unwrap_or_else(|_| json!({}));
                push_block(
                    &mut messages,
                    "assistant",
                    json!({
                        "type": "tool_use",
                        "id": call_id,
                        "name": name,
                        "input": input
                    }),
                );
            }
            Some("function_call_output") => {
                let call_id = item.get("call_id").and_then(Value::as_str).unwrap_or("");
                let output = item.get("output").and_then(Value::as_str).unwrap_or("");
                push_block(
                    &mut messages,
                    "user",
                    json!({
                        "type": "tool_result",
                        "tool_use_id": call_id,
                        "content": output
                    }),
                );
            }
            _ => {}
        }
    }
    if messages.is_empty() {
        messages.push(json!({"role": "user", "content": [{"type": "text", "text": "Continue."}]}));
    }
    messages
}

fn anthropic_content_blocks(item: &Value) -> Vec<Value> {
    let mut blocks = Vec::new();
    match item.get("content") {
        Some(Value::String(text)) if !text.is_empty() => {
            blocks.push(json!({"type": "text", "text": text}));
        }
        Some(Value::Array(parts)) => {
            for part in parts {
                match part.get("type").and_then(Value::as_str) {
                    Some("input_text" | "output_text" | "text") => {
                        if let Some(text) = part
                            .get("text")
                            .and_then(Value::as_str)
                            .filter(|text| !text.is_empty())
                        {
                            blocks.push(json!({"type": "text", "text": text}));
                        }
                    }
                    Some("input_image") => {
                        let raw = part.get("image_url");
                        let url = match raw {
                            Some(Value::String(url)) => Some(url.as_str()),
                            Some(Value::Object(source)) => {
                                source.get("url").and_then(Value::as_str)
                            }
                            _ => None,
                        };
                        let Some(url) = url else {
                            blocks.push(json!({
                                "type": "text",
                                "text": "[harness] image not sent: missing or invalid image URL."
                            }));
                            continue;
                        };
                        match images::parse_image_url(url) {
                            Ok(images::ImageUrl::Data { mime, payload, .. }) => {
                                blocks.push(json!({
                                    "type": "image",
                                    "source": {
                                        "type": "base64",
                                        "media_type": mime,
                                        "data": payload
                                    }
                                }));
                            }
                            Ok(images::ImageUrl::Remote(url)) => {
                                blocks.push(json!({
                                    "type": "image",
                                    "source": {"type": "url", "url": url}
                                }));
                            }
                            Err(reason) => {
                                blocks.push(json!({
                                    "type": "text",
                                    "text": format!("[harness] image not sent: {reason}")
                                }));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::context::{
        developer_message, function_call_output, user_message, user_message_with_images,
    };

    #[test]
    fn anthropic_usage_folds_cache_tokens_into_total_input() {
        let mut usage = Usage::default();
        merge_anthropic_usage(
            &mut usage,
            &json!({
                "input_tokens": 100,
                "output_tokens": 5,
                "cache_read_input_tokens": 900,
                "cache_creation_input_tokens": 50
            }),
        );
        assert_eq!(usage.input_tokens, 1050);
        assert_eq!(usage.cached_tokens, 900);
        assert_eq!(usage.output_tokens, 5);
        // Output-only message_delta keeps the input totals intact.
        merge_anthropic_usage(&mut usage, &json!({"output_tokens": 20}));
        assert_eq!(usage.input_tokens, 1050);
        assert_eq!(usage.cached_tokens, 900);
        assert_eq!(usage.output_tokens, 20);
    }

    #[test]
    fn canonical_items_become_anthropic_messages() {
        let items = vec![
            user_message("fix it"),
            function_call("call_1", "bash", r#"{"command":"pwd"}"#),
            function_call_output("call_1", "/repo"),
            assistant_message("done"),
        ];
        let messages = to_anthropic_messages(&items);
        assert_eq!(messages.len(), 4);
        assert_eq!(messages[0]["content"][0]["type"], "text");
        assert_eq!(messages[1]["role"], "assistant");
        assert_eq!(messages[1]["content"][0]["type"], "tool_use");
        assert_eq!(messages[2]["role"], "user");
        assert_eq!(messages[2]["content"][0]["type"], "tool_result");
        assert_eq!(messages[3]["role"], "assistant");
        assert_eq!(messages[3]["content"][0]["text"], "done");
    }

    #[test]
    fn developer_notes_become_user_messages() {
        let messages = to_anthropic_messages(&[developer_message("status")]);
        assert_eq!(messages[0]["role"], "user");
        assert_eq!(messages[0]["content"][0]["text"], "status");
    }

    #[test]
    fn canonical_images_become_anthropic_image_blocks() {
        let url = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";
        let messages =
            to_anthropic_messages(&[user_message_with_images("look", &[url.to_string()])]);
        assert_eq!(messages[0]["content"][0]["type"], "text");
        assert_eq!(messages[0]["content"][1]["type"], "image");
        assert_eq!(messages[0]["content"][1]["source"]["type"], "base64");
        assert_eq!(
            messages[0]["content"][1]["source"]["media_type"],
            "image/png"
        );
        assert!(
            !messages[0]["content"][1]["source"]["data"]
                .as_str()
                .unwrap()
                .is_empty()
        );

        let remote =
            user_message_with_images("remote", &["https://example.test/a.png".to_string()]);
        let messages = to_anthropic_messages(&[remote]);
        assert_eq!(messages[0]["content"][1]["source"]["type"], "url");
        assert_eq!(
            messages[0]["content"][1]["source"]["url"],
            "https://example.test/a.png"
        );
    }
}

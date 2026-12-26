use super::http;
use super::{
    ModelInfo, Provider, ProviderConfig, ProviderError, ProviderErrorKind, ProviderOutput,
    ProviderRequest, StreamEvent, model_info_from_json,
};
use crate::core::context::{assistant_message, estimate_tokens, function_call};
use crate::core::usage::Usage;
use serde_json::{Value, json};
use uuid::Uuid;

pub struct ResponsesProvider {
    config: ProviderConfig,
}

impl ResponsesProvider {
    pub fn new(config: ProviderConfig) -> Self {
        Self { config }
    }
}

impl Provider for ResponsesProvider {
    fn name(&self) -> &'static str {
        "openai-responses"
    }

    fn list_models(&self) -> Result<Vec<ModelInfo>, ProviderError> {
        let value = http::get_json(&self.config, &http::endpoint(&self.config, "models"))?;
        let models = value
            .get("data")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(model_info_from_json).collect())
            .unwrap_or_default();
        Ok(models)
    }

    fn complete(
        &self,
        request: &ProviderRequest<'_>,
        emit: &mut dyn FnMut(StreamEvent),
    ) -> Result<ProviderOutput, ProviderError> {
        let mut input = to_responses_input(request.items);
        if let Some(context) = request
            .wire_context
            .map(str::trim)
            .filter(|context| !context.is_empty())
        {
            input.push(json!({
                "type": "message",
                "role": "developer",
                "content": [{"type": "input_text", "text": context}]
            }));
        }
        let mut body = json!({
            "model": self.config.model,
            "instructions": request.instructions,
            "input": input,
            "stream": true
        });
        if !request.tools.is_empty() {
            body["tools"] = Value::Array(
                request
                    .tools
                    .iter()
                    .map(|tool| {
                        json!({
                            "type": "function",
                            "name": tool.name,
                            "description": tool.description,
                            "parameters": tool.parameters
                        })
                    })
                    .collect(),
            );
        }
        if let Some(max_tokens) = self.config.max_output_tokens {
            body["max_output_tokens"] = json!(max_tokens);
        }
        if let Some(effort) = self.config.reasoning_effort.as_deref() {
            body["reasoning"] = json!({"effort": effort});
        }
        if let Some(Value::Object(extra)) = &self.config.extra {
            let target = body.as_object_mut().expect("object body");
            for (key, value) in extra {
                target.insert(key.clone(), value.clone());
            }
        }
        if let Some(trace) = request.trace {
            trace.request(&json!({
                "provider": self.name(),
                "url": http::endpoint(&self.config, "responses"),
                "body": body
            }));
        }
        let url = http::endpoint(&self.config, "responses");
        let mut text = String::new();
        let mut done_items: Vec<Value> = Vec::new();
        let mut usage = Usage::default();
        let mut finished = false;
        let mut incomplete: Option<String> = None;
        let mut refusal_text: Option<String> = None;
        let mut refusal_flag = false;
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
                    "response.output_text.delta" => {
                        if let Some(delta) = value.get("delta").and_then(Value::as_str) {
                            text.push_str(delta);
                            if !delta.is_empty() {
                                emit(StreamEvent::TextDelta(delta.to_string()));
                            }
                        }
                    }
                    "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
                        if let Some(delta) = value.get("delta").and_then(Value::as_str) {
                            if !delta.is_empty() {
                                emit(StreamEvent::ReasoningDelta(delta.to_string()));
                            }
                        }
                    }
                    "response.refusal.delta" => {
                        refusal_flag = true;
                        if let Some(delta) = value
                            .get("delta")
                            .and_then(Value::as_str)
                            .filter(|delta| !delta.is_empty())
                        {
                            refusal_text.get_or_insert_with(String::new).push_str(delta);
                        }
                    }
                    "response.output_item.done" => {
                        if let Some(item) = value.get("item").filter(|item| item.is_object()) {
                            done_items.push(item.clone());
                        }
                    }
                    "response.completed" | "response.incomplete" => {
                        let response = value.get("response").unwrap_or(&value);
                        if done_items.is_empty() {
                            if let Some(output) = response.get("output").and_then(Value::as_array) {
                                done_items = output.clone();
                            }
                        }
                        usage = parse_usage(response.get("usage"));
                        if kind == "response.incomplete"
                            || response.get("status").and_then(Value::as_str) == Some("incomplete")
                        {
                            incomplete = Some(
                                response
                                    .get("incomplete_details")
                                    .filter(|details| !details.is_null())
                                    .map(Value::to_string)
                                    .unwrap_or_else(|| "incomplete".to_string()),
                            );
                        }
                        if response
                            .get("refusal")
                            .is_some_and(|refusal| !refusal.is_null())
                        {
                            refusal_flag = true;
                        }
                        finished = true;
                    }
                    "response.failed" => {
                        let error = value
                            .pointer("/response/error")
                            .or_else(|| value.get("error"))
                            .cloned()
                            .unwrap_or(value.clone());
                        return Err(http::error_from_payload(&json!({"error": error})));
                    }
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
        if !finished {
            return Err(ProviderError::new(
                ProviderErrorKind::Retryable,
                "response stream ended before completion",
            )
            .as_stream());
        }
        if text.is_empty() {
            text = output_text(&done_items);
            if !text.is_empty() {
                emit(StreamEvent::TextDelta(text.clone()));
            }
        }
        let refused = detect_refusal(&done_items, refusal_flag, refusal_text);
        let mut items = Vec::new();
        if !text.is_empty() {
            items.push(assistant_message(&text));
        }
        for item in &done_items {
            if item.get("type").and_then(Value::as_str) != Some("function_call") {
                continue;
            }
            let Some(name) = item
                .get("name")
                .and_then(Value::as_str)
                .filter(|name| !name.is_empty())
            else {
                continue;
            };
            let call_id = item
                .get("call_id")
                .and_then(Value::as_str)
                .or_else(|| item.get("id").and_then(Value::as_str))
                .map(ToString::to_string)
                .unwrap_or_else(|| format!("call_{}", &Uuid::new_v4().simple().to_string()[..12]));
            let arguments = item
                .get("arguments")
                .and_then(Value::as_str)
                .map(ToString::to_string)
                .or_else(|| item.get("arguments").map(Value::to_string))
                .unwrap_or_else(|| "{}".to_string());
            items.push(function_call(&call_id, name, &arguments));
        }
        let output = ProviderOutput {
            items,
            text,
            usage,
            truncated: incomplete,
            refused,
        };
        if let Some(trace) = request.trace {
            trace.response(&json!({
                "status": "completed",
                "text": output.text,
                "items": output.items,
                "usage": output.usage,
                "context_tokens_estimate": estimate_tokens(request.items)
            }));
        }
        Ok(output)
    }
}

fn detect_refusal(
    items: &[Value],
    refusal_flag: bool,
    refusal_text: Option<String>,
) -> Option<String> {
    if refusal_flag {
        return Some(refusal_text.unwrap_or_else(|| "safety classifier refusal".to_string()));
    }
    for item in items {
        if item.get("type").and_then(Value::as_str) == Some("refusal") {
            return Some(
                item.get("refusal")
                    .or_else(|| item.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or("safety classifier refusal")
                    .to_string(),
            );
        }
        if let Some(parts) = item.get("content").and_then(Value::as_array) {
            for part in parts {
                if part.get("type").and_then(Value::as_str) == Some("refusal") {
                    return Some(
                        part.get("refusal")
                            .or_else(|| part.get("text"))
                            .and_then(Value::as_str)
                            .unwrap_or("safety classifier refusal")
                            .to_string(),
                    );
                }
            }
        }
    }
    None
}

fn output_text(items: &[Value]) -> String {
    let mut text = String::new();
    for item in items {
        if item.get("type").and_then(Value::as_str) != Some("message") {
            continue;
        }
        if let Some(content) = item.get("content").and_then(Value::as_array) {
            for part in content {
                if let Some(value) = part.get("text").and_then(Value::as_str) {
                    text.push_str(value);
                }
            }
        } else if let Some(value) = item.get("content").and_then(Value::as_str) {
            text.push_str(value);
        }
    }
    text
}

fn parse_usage(value: Option<&Value>) -> Usage {
    let Some(value) = value else {
        return Usage::default();
    };
    let input = value
        .get("input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let output = value
        .get("output_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cached = value
        .pointer("/input_tokens_details/cached_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    Usage {
        input_tokens: input,
        output_tokens: output,
        cached_tokens: cached,
    }
}

fn to_responses_input(items: &[Value]) -> Vec<Value> {
    items
        .iter()
        .map(|item| {
            let Some(parts) = item.get("content").and_then(Value::as_array) else {
                return item.clone();
            };
            let content: Vec<Value> = parts
                .iter()
                .map(|part| {
                    if part.get("type").and_then(Value::as_str) != Some("input_image") {
                        return part.clone();
                    }
                    let raw = part.get("image_url");
                    let url = match raw {
                        Some(Value::String(url)) => Some(url.as_str()),
                        Some(Value::Object(source)) => source.get("url").and_then(Value::as_str),
                        _ => None,
                    };
                    let Some(url) = url else {
                        return part.clone();
                    };
                    let detail = part
                        .get("detail")
                        .and_then(Value::as_str)
                        .or_else(|| {
                            raw.and_then(|value| value.get("detail"))
                                .and_then(Value::as_str)
                        })
                        .filter(|detail| matches!(*detail, "auto" | "low" | "high"));
                    let mut normalized = json!({
                        "type": "input_image",
                        "image_url": url
                    });
                    if let Some(detail) = detail {
                        normalized["detail"] = json!(detail);
                    }
                    normalized
                })
                .collect();
            let mut normalized = item.clone();
            normalized["content"] = Value::Array(content);
            normalized
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::context::user_message_with_images;

    #[test]
    fn responses_keep_canonical_image_parts_and_normalize_object_urls() {
        let url = "data:image/png;base64,AAAA";
        let canonical = user_message_with_images("see", &[url.to_string()]);
        let input = to_responses_input(std::slice::from_ref(&canonical));
        assert_eq!(input[0], canonical);
        assert_eq!(input[0]["content"][1]["type"], "input_image");
        assert_eq!(input[0]["content"][1]["image_url"], url);
        assert_eq!(input[0]["content"][1]["detail"], "auto");

        let object_form = json!({
            "type": "message",
            "role": "user",
            "content": [{
                "type": "input_image",
                "image_url": {"url": url, "detail": "high"}
            }]
        });
        let normalized = to_responses_input(&[object_form]);
        assert_eq!(normalized[0]["content"][0]["image_url"], url);
        assert_eq!(normalized[0]["content"][0]["detail"], "high");
    }
}

use super::http;
use super::{
    ModelInfo, Provider, ProviderConfig, ProviderError, ProviderErrorKind, ProviderOutput,
    ProviderRequest, StreamEvent,
};
use crate::context::{assistant_message, estimate_tokens, function_call};
use crate::event::Usage;
use serde_json::{json, Value};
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
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let id = item.get("id").and_then(Value::as_str)?.to_string();
                        let display_name = item
                            .get("display_name")
                            .and_then(Value::as_str)
                            .map(ToString::to_string);
                        Some(ModelInfo { id, display_name })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(models)
    }

    fn complete(
        &self,
        request: &ProviderRequest<'_>,
        emit: &mut dyn FnMut(StreamEvent),
    ) -> Result<ProviderOutput, ProviderError> {
        let mut body = json!({
            "model": self.config.model,
            "instructions": request.instructions,
            "input": request.items,
            "tools": [{
                "type": "function",
                "name": request.tool.name,
                "description": request.tool.description,
                "parameters": request.tool.parameters
            }],
            "stream": true
        });
        if let Some(max_tokens) = self.config.max_output_tokens {
            body["max_output_tokens"] = json!(max_tokens);
        }
        if let Some(effort) = self
            .config
            .reasoning_effort
            .as_deref()
            .filter(|effort| *effort != "none")
        {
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
        let mut completed = false;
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
                        completed = true;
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
        if !completed && text.is_empty() && done_items.is_empty() {
            return Err(ProviderError::new(
                ProviderErrorKind::Other,
                "response stream ended before completion",
            ));
        }
        if text.is_empty() {
            text = output_text(&done_items);
            if !text.is_empty() {
                emit(StreamEvent::TextDelta(text.clone()));
            }
        }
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
        let output = ProviderOutput { items, text, usage };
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

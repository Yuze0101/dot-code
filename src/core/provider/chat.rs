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

pub struct ChatProvider {
    config: ProviderConfig,
}

impl ChatProvider {
    pub fn new(config: ProviderConfig) -> Self {
        Self { config }
    }
}

#[derive(Default)]
struct ToolAccumulator {
    id: String,
    name: String,
    arguments: String,
}

impl Provider for ChatProvider {
    fn name(&self) -> &'static str {
        "openai-chat"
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
        let mut messages = to_chat_messages(request.items, request.instructions);
        if let Some(context) = request
            .wire_context
            .map(str::trim)
            .filter(|context| !context.is_empty())
        {
            messages.push(json!({"role": "user", "content": context}));
        }
        let mut body = json!({
            "model": self.config.model,
            "messages": messages,
            "stream": true,
            "stream_options": {"include_usage": true}
        });
        if !request.tools.is_empty() {
            body["tools"] = Value::Array(
                request
                    .tools
                    .iter()
                    .map(|tool| {
                        json!({
                            "type": "function",
                            "function": {
                                "name": tool.name,
                                "description": tool.description,
                                "parameters": tool.parameters
                            }
                        })
                    })
                    .collect(),
            );
        }
        if let Some(max_tokens) = self.config.max_output_tokens {
            body["max_tokens"] = json!(max_tokens);
        }
        if let Some(effort) = self.config.reasoning_effort.as_deref() {
            body["reasoning_effort"] = json!(effort);
        }
        if let Some(Value::Object(extra)) = &self.config.extra {
            let target = body.as_object_mut().expect("object body");
            for (key, value) in extra {
                target.insert(key.clone(), value.clone());
            }
        }
        let url = http::endpoint(&self.config, "chat/completions");
        if let Some(trace) = request.trace {
            trace.request(&json!({"provider": self.name(), "url": url, "body": body}));
        }
        let mut text = String::new();
        let mut tools: BTreeMap<usize, ToolAccumulator> = BTreeMap::new();
        let mut usage = Usage::default();
        let mut done = false;
        let mut finish_reason: Option<String> = None;
        let mut refusal_text: Option<String> = None;
        let mut saw_event = false;
        let result = http::post_sse(
            &self.config,
            &url,
            &body,
            request.cancel,
            &mut |_event_name, data| {
                if data.trim() == "[DONE]" {
                    done = true;
                    return Ok(());
                }
                let value = http::parse_json(data)?;
                saw_event = true;
                if value.get("error").is_some() {
                    return Err(http::error_from_payload(&value));
                }
                if let Some(usage_value) = value.get("usage").filter(|value| value.is_object()) {
                    usage = parse_chat_usage(usage_value);
                }
                let Some(choice) = value.pointer("/choices/0") else {
                    return Ok(());
                };
                if let Some(delta) = choice.get("delta") {
                    if let Some(content) = delta.get("content") {
                        if let Some(part) = content.as_str() {
                            text.push_str(part);
                            if !part.is_empty() {
                                emit(StreamEvent::TextDelta(part.to_string()));
                            }
                        } else if let Some(parts) = content.as_array() {
                            for content_part in parts {
                                if content_part.get("type").and_then(Value::as_str)
                                    == Some("refusal")
                                {
                                    if let Some(part) = content_part
                                        .get("refusal")
                                        .or_else(|| content_part.get("text"))
                                        .and_then(Value::as_str)
                                        .filter(|part| !part.is_empty())
                                    {
                                        refusal_text.get_or_insert_with(String::new).push_str(part);
                                    }
                                    continue;
                                }
                                if let Some(part) = content_part.get("text").and_then(Value::as_str)
                                {
                                    text.push_str(part);
                                    if !part.is_empty() {
                                        emit(StreamEvent::TextDelta(part.to_string()));
                                    }
                                }
                            }
                        }
                    }
                    if let Some(refusal) = delta.get("refusal") {
                        if let Some(part) = refusal.as_str() {
                            if !part.is_empty() {
                                refusal_text.get_or_insert_with(String::new).push_str(part);
                            }
                        } else if !refusal.is_null() {
                            refusal_text.get_or_insert_with(String::new);
                        }
                    }
                    if let Some(reasoning) = delta
                        .get("reasoning_content")
                        .or_else(|| delta.get("reasoning"))
                        .and_then(Value::as_str)
                    {
                        if !reasoning.is_empty() {
                            emit(StreamEvent::ReasoningDelta(reasoning.to_string()));
                        }
                    }
                    if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
                        for call in calls {
                            let index =
                                call.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                            let entry = tools.entry(index).or_default();
                            if let Some(id) = call
                                .get("id")
                                .and_then(Value::as_str)
                                .filter(|id| !id.is_empty())
                            {
                                entry.id = id.to_string();
                            }
                            if let Some(function) = call.get("function") {
                                if let Some(name) = function
                                    .get("name")
                                    .and_then(Value::as_str)
                                    .filter(|name| !name.is_empty())
                                {
                                    entry.name = name.to_string();
                                }
                                if let Some(arguments) =
                                    function.get("arguments").and_then(Value::as_str)
                                {
                                    entry.arguments.push_str(arguments);
                                }
                            }
                        }
                    }
                }
                if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
                    finish_reason = Some(reason.to_string());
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
        if !saw_event && !done {
            return Err(ProviderError::new(
                ProviderErrorKind::Retryable,
                "Chat Completions stream was empty",
            )
            .as_stream());
        }
        if finish_reason.is_none() && !done {
            return Err(ProviderError::new(
                ProviderErrorKind::Retryable,
                "Chat Completions stream ended before completion",
            )
            .as_stream());
        }
        let mut items = Vec::new();
        if !text.is_empty() {
            items.push(assistant_message(&text));
        }
        for (_, tool) in tools {
            let arguments = if !tool.arguments.is_empty()
                && serde_json::from_str::<Value>(&tool.arguments).is_ok()
            {
                tool.arguments
            } else {
                "{}".to_string()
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
        let truncated = (finish_reason.as_deref() == Some("length")).then(|| "length".to_string());
        let refused = if finish_reason.as_deref() == Some("content_filter")
            || finish_reason.as_deref() == Some("refusal")
            || refusal_text.is_some()
        {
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

fn parse_chat_usage(value: &Value) -> Usage {
    let input = value
        .get("prompt_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let output = value
        .get("completion_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cached = value
        .pointer("/prompt_tokens_details/cached_tokens")
        .and_then(Value::as_u64)
        .or_else(|| value.get("prompt_cache_hit_tokens").and_then(Value::as_u64))
        .unwrap_or(0);
    Usage {
        input_tokens: input,
        output_tokens: output,
        cached_tokens: cached,
    }
}

fn flush_pending(messages: &mut Vec<Value>, pending: &mut Option<(String, Vec<Value>)>) {
    if let Some((text, calls)) = pending.take() {
        let mut message = serde_json::Map::new();
        message.insert("role".into(), json!("assistant"));
        if !text.is_empty() {
            message.insert("content".into(), json!(text));
        } else {
            message.insert("content".into(), Value::Null);
        }
        if !calls.is_empty() {
            message.insert("tool_calls".into(), json!(calls));
        }
        messages.push(Value::Object(message));
    }
}

fn to_chat_messages(items: &[Value], instructions: &str) -> Vec<Value> {
    let mut messages = vec![json!({"role": "system", "content": instructions})];
    let mut pending: Option<(String, Vec<Value>)> = None;
    for item in items {
        match item.get("type").and_then(Value::as_str) {
            Some("message") => match item.get("role").and_then(Value::as_str) {
                Some("assistant") => {
                    let entry = pending.get_or_insert_with(|| (String::new(), Vec::new()));
                    entry.0.push_str(&item_text(item));
                }
                _ => {
                    flush_pending(&mut messages, &mut pending);
                    messages.push(json!({"role": "user", "content": chat_user_content(item)}));
                }
            },
            Some("function_call") => {
                let entry = pending.get_or_insert_with(|| (String::new(), Vec::new()));
                entry.1.push(json!({
                    "id": item.get("call_id").and_then(Value::as_str).unwrap_or(""),
                    "type": "function",
                    "function": {
                        "name": item.get("name").and_then(Value::as_str).unwrap_or(""),
                        "arguments": item.get("arguments").and_then(Value::as_str).unwrap_or("{}")
                    }
                }));
            }
            Some("function_call_output") => {
                flush_pending(&mut messages, &mut pending);
                messages.push(json!({
                    "role": "tool",
                    "tool_call_id": item.get("call_id").and_then(Value::as_str).unwrap_or(""),
                    "content": item.get("output").and_then(Value::as_str).unwrap_or("")
                }));
            }
            _ => {}
        }
    }
    flush_pending(&mut messages, &mut pending);
    messages
}

fn chat_user_content(item: &Value) -> Value {
    let Some(parts) = item.get("content").and_then(Value::as_array) else {
        return json!(item_text(item));
    };
    if !parts
        .iter()
        .any(|part| part.get("type").and_then(Value::as_str) == Some("input_image"))
    {
        return json!(item_text(item));
    }
    let mut content = Vec::new();
    for part in parts {
        match part.get("type").and_then(Value::as_str) {
            Some("input_text" | "output_text" | "text") => {
                if let Some(text) = part
                    .get("text")
                    .and_then(Value::as_str)
                    .filter(|text| !text.is_empty())
                {
                    content.push(json!({"type": "text", "text": text}));
                }
            }
            Some("input_image") => {
                let raw = part.get("image_url");
                let url = match raw {
                    Some(Value::String(url)) => Some(url.as_str()),
                    Some(Value::Object(source)) => source.get("url").and_then(Value::as_str),
                    _ => None,
                };
                let Some(url) = url else {
                    content.push(json!({
                        "type": "text",
                        "text": "[harness] image not sent: missing or invalid image URL."
                    }));
                    continue;
                };
                match images::parse_image_url(url) {
                    Ok(images::ImageUrl::Data { .. } | images::ImageUrl::Remote(_)) => {
                        let detail = part
                            .get("detail")
                            .and_then(Value::as_str)
                            .or_else(|| {
                                raw.and_then(|value| value.get("detail"))
                                    .and_then(Value::as_str)
                            })
                            .filter(|detail| matches!(*detail, "auto" | "low" | "high"));
                        let mut image_url = json!({"url": url});
                        if let Some(detail) = detail {
                            image_url["detail"] = json!(detail);
                        }
                        content.push(json!({
                            "type": "image_url",
                            "image_url": image_url
                        }));
                    }
                    Err(reason) => {
                        content.push(json!({
                            "type": "text",
                            "text": format!("[harness] image not sent: {reason}")
                        }));
                    }
                }
            }
            _ => {}
        }
    }
    Value::Array(content)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::context::{developer_message, function_call_output, user_message_with_images};

    #[test]
    fn canonical_items_become_chat_messages() {
        let items = vec![
            crate::core::context::user_message("fix"),
            function_call("call_1", "bash", r#"{"command":"pwd"}"#),
            function_call_output("call_1", "/repo"),
            assistant_message("done"),
        ];
        let messages = to_chat_messages(&items, "system");
        assert_eq!(messages[0]["role"], "system");
        assert_eq!(messages[1]["role"], "user");
        assert_eq!(messages[2]["role"], "assistant");
        assert_eq!(messages[2]["tool_calls"][0]["function"]["name"], "bash");
        assert_eq!(messages[3]["role"], "tool");
        assert_eq!(messages[3]["tool_call_id"], "call_1");
        assert_eq!(messages[4]["role"], "assistant");
        assert_eq!(messages[4]["content"], "done");
    }

    #[test]
    fn developer_notes_become_user_messages() {
        let messages = to_chat_messages(&[developer_message("status")], "system");
        assert_eq!(messages[1]["role"], "user");
        assert_eq!(messages[1]["content"], "status");
    }

    #[test]
    fn chat_reasoning_content_and_reasoning_stream_as_deltas() {
        use crate::core::cancel::CancelToken;
        use crate::core::provider::ProviderKind;
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;
        use std::thread;
        use std::time::Duration;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            loop {
                line.clear();
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
            }
            let body = concat!(
                "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"Alpha \"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"reasoning\":\"Beta\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"Answer\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
                "data: [DONE]\n\n"
            );
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
            stream.flush().unwrap();
        });
        let config = ProviderConfig {
            kind: ProviderKind::Chat,
            model: "test-model".to_string(),
            api_base: format!("http://{address}/v1"),
            api_key: None,
            headers: BTreeMap::new(),
            max_output_tokens: None,
            reasoning_effort: None,
            request_timeout: Duration::from_secs(2),
            stream_timeout: Duration::from_secs(2),
            extra: None,
        };
        let cancel = CancelToken::new();
        let mut events = Vec::new();
        let output = ChatProvider::new(config)
            .complete(
                &ProviderRequest {
                    instructions: "",
                    items: &[],
                    wire_context: None,
                    tools: &[],
                    trace: None,
                    cancel: &cancel,
                },
                &mut |event| events.push(event),
            )
            .unwrap();
        server.join().unwrap();
        assert_eq!(output.text, "Answer");
        let reasoning: Vec<String> = events
            .into_iter()
            .filter_map(|event| match event {
                StreamEvent::ReasoningDelta(delta) => Some(delta),
                StreamEvent::TextDelta(_) => None,
            })
            .collect();
        assert_eq!(reasoning, vec!["Alpha ", "Beta"]);
    }

    #[test]
    fn canonical_images_become_chat_image_url_parts() {
        let url = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";
        let messages = to_chat_messages(
            &[user_message_with_images("look", &[url.to_string()])],
            "system",
        );
        let content = messages[1]["content"].as_array().unwrap();
        assert_eq!(content[0]["type"], "text");
        assert_eq!(content[0]["text"], "look");
        assert_eq!(content[1]["type"], "image_url");
        assert_eq!(content[1]["image_url"]["url"], url);
        assert_eq!(content[1]["image_url"]["detail"], "auto");
    }
}

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;

pub const CONTEXT_VERSION: u32 = 1;
pub const INTERRUPTED_TOOL_OUTPUT: &str = "[interrupted before this tool call finished]";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ContextFile {
    pub version: u32,
    pub items: Vec<Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolCall {
    pub call_id: String,
    pub name: String,
    pub arguments: String,
}

impl ContextFile {
    pub fn empty() -> Self {
        Self {
            version: CONTEXT_VERSION,
            items: Vec::new(),
        }
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let context: Self = serde_json::from_slice(bytes)
            .map_err(|error| format!("invalid context JSON: {error}"))?;
        context.validate()?;
        Ok(context)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.version != CONTEXT_VERSION {
            return Err(format!(
                "unsupported context version {}; expected {CONTEXT_VERSION}",
                self.version
            ));
        }
        validate_items(&self.items)
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        let mut bytes = serde_json::to_vec_pretty(self).map_err(|error| error.to_string())?;
        bytes.push(b'\n');
        Ok(bytes)
    }

    pub fn tokens_estimate(&self) -> u64 {
        estimate_tokens(&self.items)
    }
}

pub trait ContextStore {
    fn reload(&mut self) -> Result<ContextFile, String>;
    fn save(&mut self, context: &ContextFile) -> Result<(), String>;
}

pub fn validate_items(items: &[Value]) -> Result<(), String> {
    for (index, item) in items.iter().enumerate() {
        let object = item
            .as_object()
            .ok_or_else(|| format!("item {index} is not an object"))?;
        match object.get("type").and_then(Value::as_str) {
            Some("message") => {
                let role = object.get("role").and_then(Value::as_str);
                if !matches!(role, Some("user" | "assistant" | "developer")) {
                    return Err(format!("item {index} has an invalid message role"));
                }
                let content = object
                    .get("content")
                    .ok_or_else(|| format!("item {index} has no content"))?;
                if let Some(text) = content.as_str() {
                    let _ = text;
                } else if let Some(parts) = content.as_array() {
                    for (part_index, part) in parts.iter().enumerate() {
                        let part_object = part.as_object().ok_or_else(|| {
                            format!("item {index} content part {part_index} is not an object")
                        })?;
                        let part_type = part_object.get("type").and_then(Value::as_str);
                        if !matches!(part_type, Some("input_text" | "output_text" | "text")) {
                            return Err(format!("item {index} has an unsupported content part"));
                        }
                        if part_object.get("text").and_then(Value::as_str).is_none() {
                            return Err(format!(
                                "item {index} content part {part_index} has no text"
                            ));
                        }
                    }
                } else {
                    return Err(format!("item {index} content must be a string or array"));
                }
            }
            Some("function_call") => {
                let call_id = object.get("call_id").and_then(Value::as_str);
                let name = object.get("name").and_then(Value::as_str);
                let arguments = object.get("arguments").and_then(Value::as_str);
                if call_id.is_none_or(str::is_empty) {
                    return Err(format!("item {index} has no function call id"));
                }
                if name.is_none_or(str::is_empty) {
                    return Err(format!("item {index} has no function name"));
                }
                let Some(arguments) = arguments else {
                    return Err(format!("item {index} has no function arguments"));
                };
                serde_json::from_str::<Value>(arguments)
                    .map_err(|_| format!("item {index} function arguments are not valid JSON"))?;
            }
            Some("function_call_output") => {
                if object
                    .get("call_id")
                    .and_then(Value::as_str)
                    .is_none_or(str::is_empty)
                {
                    return Err(format!("item {index} has no function call id"));
                }
                if object.get("output").and_then(Value::as_str).is_none() {
                    return Err(format!("item {index} has no output string"));
                }
            }
            Some(other) => return Err(format!("item {index} has unsupported type {other}")),
            None => return Err(format!("item {index} has no type")),
        }
    }
    Ok(())
}

pub fn user_message(text: &str) -> Value {
    json!({
        "type": "message",
        "role": "user",
        "content": [{"type": "input_text", "text": text}]
    })
}

pub fn assistant_message(text: &str) -> Value {
    json!({
        "type": "message",
        "role": "assistant",
        "content": [{"type": "output_text", "text": text}]
    })
}

pub fn developer_message(text: &str) -> Value {
    json!({
        "type": "message",
        "role": "developer",
        "content": [{"type": "input_text", "text": text}]
    })
}

pub fn function_call(call_id: &str, name: &str, arguments: &str) -> Value {
    json!({
        "type": "function_call",
        "call_id": call_id,
        "name": name,
        "arguments": arguments
    })
}

pub fn function_call_output(call_id: &str, output: &str) -> Value {
    json!({
        "type": "function_call_output",
        "call_id": call_id,
        "output": output
    })
}

pub fn repair_open_calls(items: &mut Vec<Value>, output_text: &str) -> usize {
    let answered: HashSet<String> = items
        .iter()
        .filter(|item| item.get("type").and_then(Value::as_str) == Some("function_call_output"))
        .filter_map(|item| item.get("call_id").and_then(Value::as_str))
        .map(ToString::to_string)
        .collect();
    let original = std::mem::take(items);
    let mut out = Vec::with_capacity(original.len());
    let mut pending: Vec<String> = Vec::new();
    let mut added = 0;
    for item in original.into_iter().chain(std::iter::once(Value::Null)) {
        let item_type = item.get("type").and_then(Value::as_str);
        if !pending.is_empty()
            && !matches!(item_type, Some("function_call" | "function_call_output"))
        {
            for call_id in pending.drain(..) {
                out.push(function_call_output(&call_id, output_text));
                added += 1;
            }
        }
        if item.is_null() {
            continue;
        }
        if item_type == Some("function_call") {
            if let Some(call_id) = item.get("call_id").and_then(Value::as_str) {
                if !answered.contains(call_id) {
                    pending.push(call_id.to_string());
                }
            }
        }
        out.push(item);
    }
    *items = out;
    added
}

pub fn item_text(item: &Value) -> String {
    if item.get("type").and_then(Value::as_str) != Some("message") {
        return String::new();
    }
    let Some(content) = item.get("content") else {
        return String::new();
    };
    if let Some(text) = content.as_str() {
        return text.to_string();
    }
    let mut output = String::new();
    if let Some(parts) = content.as_array() {
        for part in parts {
            if let Some(text) = part.get("text").and_then(Value::as_str) {
                output.push_str(text);
            }
        }
    }
    output
}

pub fn function_calls(items: &[Value]) -> Vec<ToolCall> {
    items
        .iter()
        .filter_map(|item| {
            if item.get("type").and_then(Value::as_str) != Some("function_call") {
                return None;
            }
            let call_id = item.get("call_id").and_then(Value::as_str)?.to_string();
            let name = item.get("name").and_then(Value::as_str)?.to_string();
            let arguments = item
                .get("arguments")
                .and_then(Value::as_str)
                .unwrap_or("{}")
                .to_string();
            Some(ToolCall {
                call_id,
                name,
                arguments,
            })
        })
        .collect()
}

pub fn estimate_tokens(items: &[Value]) -> u64 {
    let bytes = serde_json::to_vec(items)
        .map(|bytes| bytes.len())
        .unwrap_or(0);
    (bytes as u64).div_ceil(4)
}

pub fn estimate_text_tokens(text: &str) -> u64 {
    (text.len() as u64).div_ceil(4)
}

pub fn classify_item_tokens(items: &[Value]) -> (u64, u64) {
    let mut tool_bytes = 0_u64;
    let mut message_bytes = 0_u64;
    for item in items {
        let bytes = serde_json::to_vec(item)
            .map(|bytes| bytes.len() as u64)
            .unwrap_or(0);
        if matches!(
            item.get("type").and_then(Value::as_str),
            Some("function_call" | "function_call_output")
        ) {
            tool_bytes += bytes;
        } else {
            message_bytes += bytes;
        }
    }
    (tool_bytes.div_ceil(4), message_bytes.div_ceil(4))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_context_round_trips() {
        let mut context = ContextFile::empty();
        context.items.push(user_message("hello"));
        context.items.push(assistant_message("hi"));
        context
            .items
            .push(function_call("call_1", "bash", r#"{"command":"pwd"}"#));
        context.items.push(function_call_output("call_1", "ok"));
        let bytes = context.to_bytes().unwrap();
        assert_eq!(ContextFile::parse(&bytes).unwrap(), context);
    }

    #[test]
    fn invalid_context_is_rejected() {
        let bytes = br#"{"version":1,"items":[{"type":"message","role":"user","content":[{"type":"text"}]}]}"#;
        assert!(ContextFile::parse(bytes).is_err());
        let bytes = br#"{"version":1,"items":[{"type":"function_call","call_id":"c","name":"bash","arguments":"{"}]}"#;
        assert!(ContextFile::parse(bytes).is_err());
        let bytes = br#"{"version":9,"items":[]}"#;
        assert!(ContextFile::parse(bytes).is_err());
    }

    #[test]
    fn function_calls_are_extracted_in_order() {
        let items = vec![
            function_call("one", "bash", r#"{"command":"true"}"#),
            user_message("ignored"),
            function_call("two", "bash", r#"{"command":"false"}"#),
        ];
        let calls = function_calls(&items);
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].call_id, "one");
        assert_eq!(calls[1].call_id, "two");
    }

    #[test]
    fn developer_messages_are_valid_context() {
        let mut context = ContextFile::empty();
        context.items.push(developer_message("harness note"));
        let bytes = context.to_bytes().unwrap();
        assert_eq!(ContextFile::parse(&bytes).unwrap(), context);
    }

    #[test]
    fn unanswered_function_calls_get_outputs_before_later_items() {
        let mut items = vec![
            user_message("run"),
            function_call("one", "bash", r#"{"command":"true"}"#),
            function_call("two", "bash", r#"{"command":"pwd"}"#),
            user_message("after"),
        ];
        assert_eq!(repair_open_calls(&mut items, "interrupted"), 2);
        let types: Vec<&str> = items
            .iter()
            .map(|item| item["type"].as_str().unwrap_or(""))
            .collect();
        assert_eq!(
            types,
            [
                "message",
                "function_call",
                "function_call",
                "function_call_output",
                "function_call_output",
                "message"
            ]
        );
        assert_eq!(items[3]["call_id"], "one");
        assert_eq!(items[4]["call_id"], "two");
    }

    #[test]
    fn context_token_estimates_separate_tool_and_message_items() {
        let items = vec![
            user_message("hello"),
            function_call("one", "bash", r#"{"command":"pwd"}"#),
            function_call_output("one", "work"),
        ];
        let (tools, messages) = classify_item_tokens(&items);
        assert!(tools > 0);
        assert!(messages > 0);
        assert_eq!(estimate_text_tokens("abcdefgh"), 2);
        assert_eq!(estimate_text_tokens("abcdefghi"), 3);
    }
}

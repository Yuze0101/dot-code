use crate::core::images;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;

pub const CONTEXT_VERSION: u32 = 1;
pub const INTERRUPTED_TOOL_OUTPUT: &str = "[interrupted before this tool call finished]";
pub const REJECTED_IMAGE_NOTE: &str =
    "[harness] an attached image was removed because the API rejected it as invalid image data";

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

    /// Compact JSON for internal checkpoint files that are never hand-edited.
    pub fn to_compact_bytes(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        serde_json::to_vec(self).map_err(|error| error.to_string())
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
    let mut total_images = 0usize;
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
                    let mut images_count = 0usize;
                    for (part_index, part) in parts.iter().enumerate() {
                        let part_object = part.as_object().ok_or_else(|| {
                            format!("item {index} content part {part_index} is not an object")
                        })?;
                        let part_type = part_object.get("type").and_then(Value::as_str);
                        match part_type {
                            Some("input_text" | "output_text" | "text") => {
                                if part_object.get("text").and_then(Value::as_str).is_none() {
                                    return Err(format!(
                                        "item {index} content part {part_index} has no text"
                                    ));
                                }
                            }
                            Some("input_image") => {
                                images_count += 1;
                                total_images += 1;
                                if images_count > images::MAX_IMAGES {
                                    return Err(format!(
                                        "message has more than {} images",
                                        images::MAX_IMAGES
                                    ));
                                }
                                if total_images > images::MAX_CONTEXT_IMAGES {
                                    return Err(format!(
                                        "context has more than {} images",
                                        images::MAX_CONTEXT_IMAGES
                                    ));
                                }
                                validate_image_part(part_object).map_err(|reason| {
                                    format!("item {index} content part {part_index}: {reason}")
                                })?;
                            }
                            _ => {
                                return Err(format!(
                                    "item {index} has an unsupported content part"
                                ));
                            }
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

fn validate_image_part(part: &serde_json::Map<String, Value>) -> Result<(), String> {
    if let Some(detail) = part.get("detail").and_then(Value::as_str) {
        validate_detail(detail)?;
    }
    match part.get("image_url") {
        Some(Value::String(url)) => inspect_image_url(url),
        Some(Value::Object(source)) => {
            if let Some(detail) = source.get("detail").and_then(Value::as_str) {
                validate_detail(detail)?;
            }
            let url = source
                .get("url")
                .and_then(Value::as_str)
                .ok_or_else(|| "image_url object has no url".to_string())?;
            inspect_image_url(url)
        }
        Some(_) => Err("image_url must be a string or object".to_string()),
        None => Err("image part has no image_url".to_string()),
    }
}

fn validate_detail(detail: &str) -> Result<(), String> {
    if matches!(detail, "auto" | "low" | "high") {
        Ok(())
    } else {
        Err(format!("unsupported image detail {detail}"))
    }
}

fn inspect_image_url(url: &str) -> Result<(), String> {
    images::parse_image_url(url).map(|_| ())
}

pub fn user_message(text: &str) -> Value {
    json!({
        "type": "message",
        "role": "user",
        "content": [{"type": "input_text", "text": text}]
    })
}

pub fn user_message_with_images(text: &str, image_urls: &[String]) -> Value {
    let mut content = Vec::with_capacity(image_urls.len() + 1);
    if !text.is_empty() {
        content.push(json!({"type": "input_text", "text": text}));
    }
    for url in image_urls {
        content.push(json!({
            "type": "input_image",
            "image_url": url,
            "detail": "auto"
        }));
    }
    json!({
        "type": "message",
        "role": "user",
        "content": content
    })
}

pub fn remove_image_parts(item: &mut Value) -> usize {
    let Some(parts) = item.get_mut("content").and_then(Value::as_array_mut) else {
        return 0;
    };
    let before = parts.len();
    parts.retain(|part| part.get("type").and_then(Value::as_str) != Some("input_image"));
    let removed = before - parts.len();
    if removed > 0 && parts.is_empty() {
        parts.push(json!({"type": "input_text", "text": "(see the image)"}));
    }
    removed
}

pub fn replace_image_parts(items: &mut [Value], note: &str) -> usize {
    let mut removed = 0usize;
    for item in items {
        let Some(parts) = item.get_mut("content").and_then(Value::as_array_mut) else {
            continue;
        };
        for part in parts {
            if part.get("type").and_then(Value::as_str) == Some("input_image") {
                *part = json!({"type": "input_text", "text": note});
                removed += 1;
            }
        }
    }
    removed
}

pub fn image_count(items: &[Value]) -> usize {
    items
        .iter()
        .filter_map(|item| item.get("content").and_then(Value::as_array))
        .flatten()
        .filter(|part| part.get("type").and_then(Value::as_str) == Some("input_image"))
        .count()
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

fn image_tokens(images: u64) -> u64 {
    images.saturating_mul(images::IMAGE_TOKENS_ESTIMATE)
}

/// Count the serialized length of the image-stripped JSON value without
/// allocating a stripped copy or a serialized string. `serde_json::to_string`
/// emits non-ASCII characters verbatim and escapes only quotes, backslashes
/// and control characters, so the token estimate only needs the ASCII/non-ASCII
/// character counts of that serialization.
#[derive(Default)]
struct SerializedCounter {
    ascii: u64,
    non_ascii: u64,
    images: u64,
}

impl SerializedCounter {
    fn push_char(&mut self, ch: char) {
        if ch.is_ascii() {
            self.ascii += 1;
        } else {
            self.non_ascii += 1;
        }
    }

    fn push_str(&mut self, text: &str) {
        for ch in text.chars() {
            self.push_char(ch);
        }
    }

    fn push_ascii(&mut self, len: u64) {
        self.ascii += len;
    }

    fn push_string(&mut self, text: &str) {
        self.push_ascii(1); // opening quote
        for ch in text.chars() {
            match ch {
                '"' | '\\' => self.push_ascii(2),
                '\u{08}' | '\u{0c}' | '\n' | '\r' | '\t' => self.push_ascii(2),
                '\u{0}'..='\u{1f}' => self.push_ascii(6), // \u00XX
                other => self.push_char(other),
            }
        }
        self.push_ascii(1); // closing quote
    }

    fn push_value(&mut self, value: &Value) {
        match value {
            Value::Object(map) => {
                if map.get("type").and_then(Value::as_str) == Some("input_image") {
                    self.images += 1;
                    self.push_str("{\"type\":\"input_image\"}");
                    return;
                }
                self.push_char('{');
                for (index, (key, item)) in map.iter().enumerate() {
                    if index > 0 {
                        self.push_char(',');
                    }
                    self.push_string(key);
                    self.push_char(':');
                    self.push_value(item);
                }
                self.push_char('}');
            }
            Value::Array(values) => {
                self.push_char('[');
                for (index, item) in values.iter().enumerate() {
                    if index > 0 {
                        self.push_char(',');
                    }
                    self.push_value(item);
                }
                self.push_char(']');
            }
            Value::String(text) => self.push_string(text),
            other => self.push_str(&other.to_string()),
        }
    }

    fn tokens(&self) -> u64 {
        self.ascii.div_ceil(4) + self.non_ascii
    }
}

pub fn estimate_tokens(items: &[Value]) -> u64 {
    let mut counter = SerializedCounter::default();
    counter.push_char('[');
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            counter.push_char(',');
        }
        counter.push_value(item);
    }
    counter.push_char(']');
    counter
        .tokens()
        .saturating_add(image_tokens(counter.images))
}

pub fn estimate_text_tokens(text: &str) -> u64 {
    let mut ascii_bytes = 0_u64;
    let mut non_ascii_chars = 0_u64;
    for character in text.chars() {
        if character.is_ascii() {
            ascii_bytes += 1;
        } else {
            non_ascii_chars += 1;
        }
    }
    ascii_bytes.div_ceil(4) + non_ascii_chars
}

pub fn classify_item_tokens(items: &[Value]) -> (u64, u64, u64) {
    let mut tool_tokens = 0_u64;
    let mut message_tokens = 0_u64;
    let mut image_tokens_total = 0_u64;
    for item in items {
        let mut counter = SerializedCounter::default();
        counter.push_value(item);
        let tokens = counter.tokens();
        image_tokens_total = image_tokens_total.saturating_add(image_tokens(counter.images));
        if matches!(
            item.get("type").and_then(Value::as_str),
            Some("function_call" | "function_call_output")
        ) {
            tool_tokens = tool_tokens.saturating_add(tokens);
        } else {
            message_tokens = message_tokens.saturating_add(tokens);
        }
    }
    (tool_tokens, message_tokens, image_tokens_total)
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
        let (tools, messages, images) = classify_item_tokens(&items);
        assert!(tools > 0);
        assert!(messages > 0);
        assert_eq!(images, 0);
        assert_eq!(estimate_text_tokens("abcdefgh"), 2);
        assert_eq!(estimate_text_tokens("abcdefghi"), 3);
    }

    #[test]
    fn token_estimate_counts_cjk_characters_closer_to_real_tokenizers() {
        let chinese = "中文上下文估算".repeat(10);
        let chars = chinese.chars().count() as u64;
        let ascii_only_bytes_estimate = (chinese.len() as u64).div_ceil(4);
        let estimated = estimate_text_tokens(&chinese);
        assert_eq!(estimated, chars);
        assert!(estimated > ascii_only_bytes_estimate);
        assert_eq!(estimate_text_tokens("abc中文"), 3);
    }

    const PNG_DATA_URL: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";

    #[test]
    fn image_count_walks_message_content() {
        let items = vec![json!({
            "type": "message",
            "role": "user",
            "content": [
                {"type": "input_text", "text": "see"},
                {"type": "input_image", "image_url": "https://example.test/a.png"},
                {"type": "input_image", "image_url": "https://example.test/b.png"}
            ]
        })];
        assert_eq!(image_count(&items), 2);
    }

    #[test]
    fn image_blocks_round_trip_through_context_validation() {
        let mut context = ContextFile::empty();
        context.items.push(user_message_with_images(
            "see this",
            &[PNG_DATA_URL.to_string()],
        ));
        let bytes = context.to_bytes().unwrap();
        let parsed = ContextFile::parse(&bytes).unwrap();
        assert_eq!(parsed, context);
        assert_eq!(image_count(&parsed.items), 1);
        assert_eq!(item_text(&parsed.items[0]), "see this");
    }

    #[test]
    fn invalid_image_blocks_are_rejected() {
        let mut context = ContextFile::empty();
        context.items.push(json!({
            "type": "message",
            "role": "user",
            "content": [
                {"type": "input_text", "text": "see"},
                {"type": "input_image", "image_url": "data:image/png;base64,AAAA"}
            ]
        }));
        assert!(context.validate().is_err());

        let mut bad_detail = ContextFile::empty();
        bad_detail.items.push(json!({
            "type": "message",
            "role": "user",
            "content": [
                {"type": "input_image", "image_url": PNG_DATA_URL, "detail": "huge"}
            ]
        }));
        assert!(bad_detail.validate().is_err());

        let mut missing = ContextFile::empty();
        missing.items.push(json!({
            "type": "message",
            "role": "user",
            "content": [{"type": "input_image"}]
        }));
        assert!(missing.validate().is_err());
    }

    #[test]
    fn contexts_accept_at_most_eight_images_per_message() {
        let mut context = ContextFile::empty();
        let urls = vec![PNG_DATA_URL.to_string(); 8];
        context.items.push(user_message_with_images("eight", &urls));
        assert!(context.validate().is_ok());
        context
            .items
            .push(user_message_with_images("eight more", &urls));
        assert!(context.validate().is_ok());
        let nine = vec![PNG_DATA_URL.to_string(); 9];
        context.items.push(user_message_with_images("nine", &nine));
        assert!(
            context
                .validate()
                .unwrap_err()
                .contains("more than 8 images")
        );
        let mut total = ContextFile::empty();
        for _ in 0..images::MAX_CONTEXT_IMAGES / images::MAX_IMAGES {
            total.items.push(user_message_with_images("batch", &urls));
        }
        assert!(total.validate().is_ok());
        total.items.push(user_message_with_images(
            "last",
            &vec![PNG_DATA_URL.to_string(); 1],
        ));
        assert!(
            total
                .validate()
                .unwrap_err()
                .contains("more than 64 images")
        );
    }

    #[test]
    fn image_placeholders_are_stripped_or_replaced() {
        let mut item = user_message_with_images("look", &[PNG_DATA_URL.to_string()]);
        assert_eq!(remove_image_parts(&mut item), 1);
        assert_eq!(image_count(std::slice::from_ref(&item)), 0);
        assert_eq!(item_text(&item), "look");

        let mut items = vec![user_message_with_images(
            "look",
            &[PNG_DATA_URL.to_string()],
        )];
        assert_eq!(replace_image_parts(&mut items, "[removed]"), 1);
        assert_eq!(image_count(&items), 0);
        assert!(items[0].to_string().contains("[removed]"));
    }

    #[test]
    fn token_estimate_counts_images_without_base64_bytes() {
        let text_only = vec![user_message("hello")];
        let with_image = vec![user_message_with_images(
            "hello",
            &[PNG_DATA_URL.to_string()],
        )];
        let delta = estimate_tokens(&with_image) - estimate_tokens(&text_only);
        assert!(delta >= images::IMAGE_TOKENS_ESTIMATE);
        assert!(delta < images::IMAGE_TOKENS_ESTIMATE + 100);
        let (_, messages, image_tokens) = classify_item_tokens(&with_image);
        assert!(messages < 100);
        assert_eq!(image_tokens, images::IMAGE_TOKENS_ESTIMATE);
    }

    #[test]
    fn streaming_token_estimate_matches_serialized_reference() {
        fn reference(value: &Value, images: &mut u64) -> String {
            fn strip(value: &Value, images: &mut u64) -> Value {
                match value {
                    Value::Object(map) => {
                        if map.get("type").and_then(Value::as_str) == Some("input_image") {
                            *images += 1;
                            return json!({"type": "input_image"});
                        }
                        Value::Object(
                            map.iter()
                                .map(|(key, item)| (key.clone(), strip(item, images)))
                                .collect(),
                        )
                    }
                    Value::Array(values) => {
                        Value::Array(values.iter().map(|item| strip(item, images)).collect())
                    }
                    other => other.clone(),
                }
            }
            serde_json::to_string(&strip(value, images)).unwrap()
        }
        let samples = vec![
            user_message("hello"),
            user_message("中文 \"quoted\" \\ back\nline\tfeed\u{7f}del"),
            function_call("one", "bash", r#"{"command":"pwd"}"#),
            function_call_output("one", "work"),
            user_message_with_images("look", &[PNG_DATA_URL.to_string()]),
        ];
        let mut images = 0;
        let serialized = reference(&Value::Array(samples.clone()), &mut images);
        assert_eq!(
            estimate_tokens(&samples),
            estimate_text_tokens(&serialized) + images::IMAGE_TOKENS_ESTIMATE * images
        );
        let mut image_total = 0;
        let serialized_item = reference(&samples[4], &mut image_total);
        let (_, messages, image_tokens) = classify_item_tokens(&samples[4..5]);
        assert_eq!(messages, estimate_text_tokens(&serialized_item));
        assert_eq!(image_tokens, images::IMAGE_TOKENS_ESTIMATE * image_total);
    }
}

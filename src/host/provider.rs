use crate::core::cancel::CancelToken;
use crate::core::config::Connection;
use crate::core::magpie::{self, Gateway};
use crate::core::provider::{ModelInfo, ProviderRequest, StreamEvent, build_provider};
use crate::host::Config;
use crate::host::SessionMeta;

/// Discover the local magpie gateway, with an optional URL from config.
pub fn discover_gateway(config: &Config) -> Result<Gateway, String> {
    if let Some(url) = config
        .gateway
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
    {
        let base = magpie::normalize_base(url);
        return magpie::probe(&base)
            .ok_or_else(|| format!("Cannot reach magpie gateway at {base}. Is `magpie` running?"));
    }
    magpie::discover().ok_or_else(|| {
        "Cannot reach the local magpie gateway (http://127.0.0.1:3425/v1). Start magpie or set MAGPIE_GATEWAY / config gateway.".to_string()
    })
}

pub fn list_models(config: &Config) -> Result<Vec<ModelInfo>, String> {
    Ok(discover_gateway(config)?.models)
}

pub fn resolve_model(
    config: &Config,
    meta: &SessionMeta,
    model_override: Option<&str>,
) -> Result<(Gateway, String), String> {
    let gateway = discover_gateway(config)?;
    let model = model_override
        .map(str::trim)
        .filter(|model| !model.is_empty())
        .map(ToString::to_string)
        .or_else(|| meta.model.clone())
        .or_else(|| config.default_model.clone())
        .or_else(|| gateway.first_model())
        .ok_or_else(|| "magpie returned no models".to_string())?;
    Ok((gateway, model))
}

pub fn resolve_connection(
    config: &Config,
    meta: &SessionMeta,
    model_override: Option<&str>,
) -> Result<Connection, String> {
    let (gateway, model) = resolve_model(config, meta, model_override)?;
    let mut connection = gateway.connection(model);
    connection.reasoning_effort = meta
        .reasoning_effort
        .clone()
        .or_else(|| config.reasoning_effort.clone());
    Ok(connection)
}

const SESSION_TITLE_INSTRUCTIONS: &str = "You name coding chat sessions. Reply with only a concise session title of 2-6 words (at most 48 characters) that summarizes the user's request. No quotes, Markdown, explanation, or trailing punctuation.";

/// Collapse a model-generated title to a single clean line of at most 60 chars.
pub fn clean_session_title(raw: &str) -> String {
    let line = raw
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    let mut title = line
        .trim_matches(|ch: char| matches!(ch, '"' | '\'' | '`' | '*' | '_' | ' '))
        .to_string();
    if let Some((prefix, rest)) = title.split_once(':') {
        if matches!(
            prefix.trim().to_ascii_lowercase().as_str(),
            "title" | "session title" | "name" | "session name"
        ) {
            title = rest
                .trim()
                .trim_matches(|ch: char| matches!(ch, '"' | '\'' | '`' | '*' | '_' | ' '))
                .to_string();
        }
    }
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = title
        .trim_end_matches(|ch: char| {
            matches!(
                ch,
                '.' | '!' | '?' | '。' | '！' | '？' | ':' | '：' | ',' | '，'
            )
        })
        .trim();
    truncate_title(title)
}

/// Fallback used when the title request fails or returns empty content.
pub fn fallback_session_title(prompt: &str) -> String {
    let collapsed = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = truncate_title(collapsed.trim());
    if title.is_empty() {
        "New session".to_string()
    } else {
        title
    }
}

fn truncate_title(text: &str) -> String {
    let mut chars = text.chars();
    let prefix: String = chars.by_ref().take(59).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}

/// Ask the session's model for a short title for the first user prompt.
pub fn generate_session_title(
    config: &Config,
    meta: &SessionMeta,
    model_override: Option<&str>,
    prompt: &str,
    cancel: &CancelToken,
) -> Result<String, String> {
    let mut connection = resolve_connection(config, meta, model_override)?;
    connection.reasoning_effort = None;
    connection.request_timeout_s = Some(connection.request_timeout_s.unwrap_or(30).clamp(1, 10));
    connection.stream_timeout_s = Some(connection.stream_timeout_s.unwrap_or(10).clamp(1, 10));
    connection.stream_idle_timeout_ms = Some(
        connection
            .stream_idle_timeout_ms
            .unwrap_or(10_000)
            .clamp(1_000, 10_000),
    );
    let provider = build_provider(&connection.provider_config()).map_err(|error| error.message)?;
    let ask = format!(
        "Summarize this user request as a session title:\n\n{}",
        prompt.trim()
    );
    let items = vec![crate::core::context::user_message(&ask)];
    let mut streamed = String::new();
    let mut on_event = |event: StreamEvent| {
        if let StreamEvent::TextDelta(delta) = event {
            streamed.push_str(&delta);
        }
    };
    let request = ProviderRequest {
        instructions: SESSION_TITLE_INSTRUCTIONS,
        items: &items,
        wire_context: None,
        tools: &[],
        trace: None,
        cancel,
    };
    let output = provider
        .complete(&request, &mut on_event)
        .map_err(|error| error.message)?;
    let raw = if output.text.trim().is_empty() {
        streamed
    } else {
        output.text
    };
    let title = clean_session_title(&raw);
    if title.is_empty() {
        Err("empty session title".to_string())
    } else {
        Ok(title)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_title_cleaning_and_prompt_fallback() {
        assert_eq!(clean_session_title("\"Fix parser bug.\""), "Fix parser bug");
        assert_eq!(
            clean_session_title("Title: **Add peering**\nDetails"),
            "Add peering"
        );
        assert_eq!(clean_session_title("  "), "");
        assert_eq!(
            fallback_session_title("  fix   the\nparser  "),
            "fix the parser"
        );
        let long = "word ".repeat(40);
        let fallback = fallback_session_title(&long);
        assert!(fallback.chars().count() <= 60);
        assert!(fallback.ends_with('…'));
    }
}

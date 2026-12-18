use super::{ProviderConfig, ProviderError, ProviderErrorKind};
use crate::cancel::CancelToken;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read};
use std::time::Duration;

type SseCallback<'a> = dyn FnMut(Option<&str>, &str) -> Result<(), ProviderError> + 'a;

pub(crate) fn endpoint(config: &ProviderConfig, path: &str) -> String {
    format!(
        "{}/{}",
        config.api_base.trim_end_matches('/'),
        path.trim_start_matches('/')
    )
}

pub(crate) fn authorize(mut request: ureq::Request, config: &ProviderConfig) -> ureq::Request {
    if let Some(key) = config.api_key.as_deref().filter(|key| !key.is_empty()) {
        if config.kind == super::ProviderKind::Anthropic {
            request = request.set("x-api-key", key);
            request = request.set("anthropic-version", "2023-06-01");
        } else {
            request = request.set("authorization", &format!("Bearer {key}"));
        }
    }
    for (name, value) in &config.headers {
        request = request.set(name, value);
    }
    request
}

fn agent(config: &ProviderConfig) -> ureq::Agent {
    let connect = config.request_timeout.max(Duration::from_millis(1));
    let stream = config.stream_timeout.max(Duration::from_millis(1));
    ureq::AgentBuilder::new()
        .timeout_connect(connect)
        .timeout_write(connect)
        .timeout_read(stream)
        .build()
}

fn user_agent() -> String {
    format!("dot-code/{}", env!("CARGO_PKG_VERSION"))
}

pub(crate) fn post_sse(
    config: &ProviderConfig,
    url: &str,
    body: &Value,
    cancel: &CancelToken,
    on_event: &mut SseCallback<'_>,
) -> Result<(), ProviderError> {
    if cancel.is_cancelled() {
        return Err(ProviderError::cancelled());
    }
    let request = agent(config)
        .post(url)
        .set("Content-Type", "application/json")
        .set("Accept", "text/event-stream")
        .set("User-Agent", &user_agent());
    let request = authorize(request, config);
    let response = match request.send_string(&body.to_string()) {
        Ok(response) => response,
        Err(ureq::Error::Status(status, response)) => {
            let retry_after = response
                .header("retry-after")
                .and_then(|value| value.trim().parse::<u64>().ok())
                .map(Duration::from_secs);
            let text = response.into_string().unwrap_or_default();
            return Err(status_error(status, text, retry_after));
        }
        Err(ureq::Error::Transport(error)) => {
            return Err(ProviderError::new(
                ProviderErrorKind::Retryable,
                format!("connection failed: {error}"),
            ));
        }
    };
    let reader = BufReader::new(response.into_reader());
    read_sse(reader, cancel, on_event)
}

fn read_sse<R: Read>(
    mut reader: BufReader<R>,
    cancel: &CancelToken,
    on_event: &mut SseCallback<'_>,
) -> Result<(), ProviderError> {
    let mut event_name: Option<String> = None;
    let mut data = String::new();
    loop {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        let mut line = String::new();
        let read = reader.read_line(&mut line).map_err(|error| {
            if cancel.is_cancelled() {
                ProviderError::cancelled()
            } else {
                ProviderError::new(
                    ProviderErrorKind::Retryable,
                    format!("stream read failed: {error}"),
                )
            }
        })?;
        if read == 0 {
            if !data.is_empty() {
                let payload = data.trim_end_matches('\n');
                if !payload.is_empty() {
                    on_event(event_name.as_deref(), payload)?;
                }
            }
            return Ok(());
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            if !data.is_empty() {
                let payload = data.trim_end_matches('\n');
                if !payload.is_empty() {
                    on_event(event_name.as_deref(), payload)?;
                }
                data.clear();
            }
            event_name = None;
        } else if line.starts_with(':') {
            continue;
        } else if let Some(rest) = line.strip_prefix("event:") {
            event_name = Some(rest.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(rest.trim_start());
        }
    }
}

pub(crate) fn get_json(config: &ProviderConfig, url: &str) -> Result<Value, ProviderError> {
    let request = agent(config)
        .get(url)
        .set("Accept", "application/json")
        .set("User-Agent", &user_agent());
    let request = authorize(request, config);
    let response = match request.call() {
        Ok(response) => response,
        Err(ureq::Error::Status(status, response)) => {
            let retry_after = response
                .header("retry-after")
                .and_then(|value| value.trim().parse::<u64>().ok())
                .map(Duration::from_secs);
            let text = response.into_string().unwrap_or_default();
            return Err(status_error(status, text, retry_after));
        }
        Err(ureq::Error::Transport(error)) => {
            return Err(ProviderError::new(
                ProviderErrorKind::Retryable,
                format!("connection failed: {error}"),
            ));
        }
    };
    let text = response
        .into_string()
        .map_err(|error| ProviderError::new(ProviderErrorKind::Other, error.to_string()))?;
    serde_json::from_str(&text).map_err(|error| {
        ProviderError::new(
            ProviderErrorKind::Other,
            format!("invalid JSON reply: {error}"),
        )
    })
}

pub(crate) fn status_error(
    status: u16,
    body: String,
    retry_after: Option<Duration>,
) -> ProviderError {
    let kind = match status {
        401 | 403 => ProviderErrorKind::Auth,
        408 | 409 | 425 | 500..=599 => ProviderErrorKind::Retryable,
        429 => ProviderErrorKind::RateLimit,
        400 | 404 | 422 => ProviderErrorKind::InvalidRequest,
        _ => ProviderErrorKind::Other,
    };
    let body = body.trim();
    let snippet: String = body.chars().take(2000).collect();
    let mut error = ProviderError::new(
        kind,
        if snippet.is_empty() {
            format!("HTTP {status}")
        } else {
            format!("HTTP {status}: {snippet}")
        },
    );
    error.retry_after = retry_after;
    error.status = Some(status);
    error
}

pub(crate) fn parse_error_payload(value: &Value) -> (Option<String>, Option<String>) {
    let error = value.get("error").unwrap_or(value);
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| error.as_str())
        .map(ToString::to_string);
    let code = error
        .get("code")
        .and_then(Value::as_str)
        .or_else(|| error.get("type").and_then(Value::as_str))
        .map(ToString::to_string);
    (message, code)
}

pub(crate) fn error_from_payload(value: &Value) -> ProviderError {
    let (message, code) = parse_error_payload(value);
    let message = message.unwrap_or_else(|| value.to_string());
    let code_text = code.unwrap_or_default().to_ascii_lowercase();
    let kind = if code_text.contains("rate_limit") || code_text.contains("usage_limit") {
        ProviderErrorKind::RateLimit
    } else if code_text.contains("invalid") || code_text.contains("context_length") {
        ProviderErrorKind::InvalidRequest
    } else if code_text.contains("authentication") || code_text.contains("permission") {
        ProviderErrorKind::Auth
    } else {
        ProviderErrorKind::Other
    };
    ProviderError::new(kind, message)
}

pub(crate) fn parse_json(data: &str) -> Result<Value, ProviderError> {
    serde_json::from_str(data).map_err(|error| {
        ProviderError::new(
            ProviderErrorKind::Other,
            format!("invalid stream JSON: {error}"),
        )
    })
}

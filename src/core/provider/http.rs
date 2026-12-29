use super::{ProviderConfig, ProviderError, ProviderErrorKind};
use crate::core::cancel::CancelToken;
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

type SseCallback<'a> = dyn FnMut(Option<&str>, &str) -> Result<(), ProviderError> + 'a;

const KEEPALIVE_GRACE_CYCLES: u32 = 4;

pub(crate) fn endpoint(config: &ProviderConfig, path: &str) -> String {
    format!(
        "{}/{}",
        config.api_base.trim_end_matches('/'),
        path.trim_start_matches('/')
    )
}

pub(crate) fn authorize<B>(
    mut request: ureq::RequestBuilder<B>,
    config: &ProviderConfig,
) -> ureq::RequestBuilder<B> {
    if let Some(key) = config.api_key.as_deref().filter(|key| !key.is_empty()) {
        if config.kind == super::ProviderKind::Anthropic {
            request = request.header("x-api-key", key);
            request = request.header("anthropic-version", "2023-06-01");
        } else {
            request = request.header("authorization", format!("Bearer {key}"));
        }
    }
    for (name, value) in &config.headers {
        request = request.header(name.as_str(), value.as_str());
    }
    request
}

fn tls_config() -> ureq::tls::TlsConfig {
    ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build()
}

fn agent_config() -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .tls_config(tls_config())
}

fn agent(config: &ProviderConfig) -> ureq::Agent {
    let connect = config.request_timeout.max(Duration::from_millis(1));
    let idle = config.stream_timeout.max(Duration::from_millis(1));
    agent_config()
        .timeout_connect(Some(connect))
        .timeout_per_write(Some(connect))
        .timeout_per_read(Some(idle))
        .build()
        .into()
}

fn user_agent() -> String {
    format!("dot-code/{}", env!("CARGO_PKG_VERSION"))
}

/// Run the blocking request send on a helper thread so cancellation returns
/// immediately instead of waiting for the connect/write/read timeouts.
fn send_cancellable(
    request: ureq::RequestBuilder<ureq::typestate::WithBody>,
    body: &str,
    cancel: &CancelToken,
) -> Result<ureq::http::Response<ureq::Body>, ProviderError> {
    let body = body.to_string();
    let (tx, rx) = mpsc::channel::<Result<ureq::http::Response<ureq::Body>, ProviderError>>();
    std::thread::spawn(move || {
        let result = (|| {
            let mut response = request.send(body.as_str()).map_err(|error| {
                ProviderError::new(
                    ProviderErrorKind::Retryable,
                    format!("connection failed: {error}"),
                )
            })?;
            let status = response.status().as_u16();
            if !(200..300).contains(&status) {
                let retry_after = response
                    .headers()
                    .get("retry-after")
                    .and_then(|value| value.to_str().ok())
                    .and_then(parse_retry_after);
                let text = response.body_mut().read_to_string().unwrap_or_default();
                return Err(status_error(status, text, retry_after));
            }
            Ok(response)
        })();
        let _ = tx.send(result);
    });
    loop {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        match rx.recv_timeout(Duration::from_millis(25)) {
            Ok(result) => return result,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => {
                return Err(ProviderError::new(
                    ProviderErrorKind::Retryable,
                    "connection failed: request thread stopped".to_string(),
                ));
            }
        }
    }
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
        .header("Content-Type", "application/json")
        .header("Accept", "text/event-stream")
        .header("User-Agent", user_agent());
    let request = authorize(request, config);
    let response = send_cancellable(request, &body.to_string(), cancel)?;
    let reader = BufReader::new(response.into_body().into_reader());
    // Read SSE lines on a worker thread so the agent can abort a blocked
    // stream promptly when a steer arrives (a socket read with the full idle
    // timeout would otherwise delay steering by up to stream_timeout).
    let (tx, rx) = mpsc::channel::<Result<Option<String>, std::io::Error>>();
    let _reader_thread = std::thread::spawn(move || {
        let mut reader = reader;
        loop {
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(0) => {
                    let _ = tx.send(Ok(None));
                    break;
                }
                Ok(_) => {
                    if tx.send(Ok(Some(line))).is_err() {
                        break;
                    }
                }
                Err(error) => {
                    let _ = tx.send(Err(error));
                    break;
                }
            }
        }
    });
    read_sse(rx, cancel, config.stream_timeout, on_event)
}

fn read_sse(
    rx: mpsc::Receiver<Result<Option<String>, std::io::Error>>,
    cancel: &CancelToken,
    idle_timeout: Duration,
    on_event: &mut SseCallback<'_>,
) -> Result<(), ProviderError> {
    let mut event_name: Option<String> = None;
    let mut data = String::new();
    let mut last_data = Instant::now();
    let mut last_activity = Instant::now();
    let grace = idle_timeout.saturating_mul(KEEPALIVE_GRACE_CYCLES);
    loop {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        let next = match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(next) => next,
            Err(RecvTimeoutError::Timeout) => {
                if last_activity.elapsed() >= idle_timeout {
                    return Err(ProviderError::new(
                        ProviderErrorKind::Retryable,
                        format!(
                            "stream idle for {:.3}s without data",
                            idle_timeout.as_secs_f64()
                        ),
                    )
                    .as_stream());
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => Ok(None),
        };
        let line = match next {
            Ok(Some(line)) => line,
            Ok(None) => {
                if !data.is_empty() {
                    let payload = data.trim_end_matches('\n');
                    if !payload.is_empty() {
                        on_event(event_name.as_deref(), payload)?;
                    }
                }
                return Ok(());
            }
            Err(error) => {
                if cancel.is_cancelled() {
                    return Err(ProviderError::cancelled());
                }
                let message = if matches!(
                    error.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) {
                    format!(
                        "stream idle for {:.3}s without data: {error}",
                        idle_timeout.as_secs_f64()
                    )
                } else {
                    format!("stream read failed: {error}")
                };
                return Err(ProviderError::new(ProviderErrorKind::Retryable, message).as_stream());
            }
        };
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        last_activity = Instant::now();
        let line = line.trim_end_matches(['\r', '\n']);
        if is_keepalive_line(line) {
            if last_data.elapsed() >= grace {
                return Err(ProviderError::new(
                    ProviderErrorKind::Retryable,
                    format!(
                        "stream sent keep-alives for {KEEPALIVE_GRACE_CYCLES} idle cycles without reply data; reconnecting"
                    ),
                )
                .as_stream());
            }
        } else {
            last_data = Instant::now();
        }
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
        .header("Accept", "application/json")
        .header("User-Agent", user_agent());
    let request = authorize(request, config);
    let mut response = match request.call() {
        Ok(response) => response,
        Err(error) => {
            return Err(ProviderError::new(
                ProviderErrorKind::Retryable,
                format!("connection failed: {error}"),
            ));
        }
    };
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok())
            .and_then(parse_retry_after);
        let text = response.body_mut().read_to_string().unwrap_or_default();
        return Err(status_error(status, text, retry_after));
    }
    let text = response
        .body_mut()
        .read_to_string()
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
    let trimmed = body.trim();
    let parsed = serde_json::from_str::<Value>(trimmed).ok();
    let (payload_message, code, payload_retry) = match &parsed {
        Some(value) => {
            let (message, code) = parse_error_payload(value);
            let retry = value
                .pointer("/error/retry_after_ms")
                .or_else(|| value.get("retry_after_ms"))
                .and_then(Value::as_u64)
                .map(Duration::from_millis)
                .or_else(|| {
                    value
                        .pointer("/error/retry_after")
                        .or_else(|| value.get("retry_after"))
                        .and_then(Value::as_f64)
                        .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
                        .map(Duration::from_secs_f64)
                });
            (message, code, retry)
        }
        None => (None, None, None),
    };
    let snippet: String = payload_message
        .unwrap_or_else(|| trimmed.to_string())
        .chars()
        .take(2000)
        .collect();
    let mut error = ProviderError::new(
        kind,
        if snippet.is_empty() {
            format!("HTTP {status}")
        } else {
            format!("HTTP {status}: {snippet}")
        },
    );
    error.retry_after = retry_after.or(payload_retry);
    error.status = Some(status);
    error.code = code;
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
    let code_text = code.as_deref().unwrap_or_default().to_ascii_lowercase();
    let kind = if code_text.contains("rate_limit") || code_text.contains("usage_limit") {
        ProviderErrorKind::RateLimit
    } else if code_text.contains("invalid")
        || code_text.contains("context_length")
        || code_text.contains("context_window")
        || code_text.contains("not_found")
    {
        ProviderErrorKind::InvalidRequest
    } else if code_text.contains("authentication")
        || code_text.contains("permission")
        || code_text.contains("api_key")
    {
        ProviderErrorKind::Auth
    } else if code_text.contains("overloaded")
        || code_text.contains("server_error")
        || code_text.contains("internal")
        || code_text.contains("timeout")
        || code_text.contains("unavailable")
        || code_text.contains("capacity")
        || code_text.contains("throttl")
    {
        ProviderErrorKind::Retryable
    } else {
        ProviderErrorKind::Other
    };
    let error_value = value.get("error").unwrap_or(value);
    let retry_after = error_value
        .get("retry_after_ms")
        .and_then(Value::as_u64)
        .map(Duration::from_millis)
        .or_else(|| {
            error_value
                .get("retry_after")
                .and_then(Value::as_f64)
                .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
                .map(Duration::from_secs_f64)
        });
    let mut error = ProviderError::new(kind, message).as_stream();
    error.code = code;
    error.retry_after = retry_after;
    error
}

pub(crate) fn parse_json(data: &str) -> Result<Value, ProviderError> {
    serde_json::from_str(data).map_err(|error| {
        ProviderError::new(
            ProviderErrorKind::Retryable,
            format!("invalid stream JSON: {error}"),
        )
        .as_stream()
    })
}

pub(crate) fn parse_retry_after(value: &str) -> Option<Duration> {
    let seconds = value.trim().parse::<f64>().ok()?;
    (seconds.is_finite() && seconds >= 0.0).then(|| Duration::from_secs_f64(seconds))
}

fn is_keepalive_line(line: &str) -> bool {
    if line.is_empty() || line.starts_with(':') {
        return true;
    }
    if let Some(rest) = line.strip_prefix("event:") {
        return matches!(rest.trim(), "ping" | "keepalive");
    }
    let Some(rest) = line.strip_prefix("data:") else {
        return false;
    };
    let value = rest.trim();
    if value.eq_ignore_ascii_case("ping") || value.eq_ignore_ascii_case("keepalive") {
        return true;
    }
    serde_json::from_str::<Value>(value)
        .ok()
        .and_then(|payload| {
            payload.get("type").and_then(Value::as_str).map(|kind| {
                matches!(
                    kind,
                    "ping" | "keepalive" | "response.ping" | "response.keepalive"
                )
            })
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::provider::ProviderErrorKind;
    use serde_json::json;

    #[test]
    fn retry_after_accepts_seconds_and_fractional_seconds() {
        assert_eq!(parse_retry_after("2"), Some(Duration::from_secs(2)));
        assert_eq!(parse_retry_after("0.25"), Some(Duration::from_millis(250)));
        assert_eq!(parse_retry_after("later"), None);
        assert_eq!(parse_retry_after("-1"), None);
    }

    #[test]
    fn status_errors_keep_code_retry_after_and_overflow_detection() {
        let retry = status_error(
            429,
            r#"{"error":{"message":"slow down","code":"rate_limit_exceeded","retry_after_ms":750}}"#
                .to_string(),
            None,
        );
        assert_eq!(retry.kind, ProviderErrorKind::RateLimit);
        assert_eq!(retry.retry_after, Some(Duration::from_millis(750)));
        assert_eq!(retry.code.as_deref(), Some("rate_limit_exceeded"));
        assert!(!retry.is_context_overflow());
        let overflow = status_error(
            400,
            r#"{"error":{"message":"too many tokens","code":"context_length_exceeded"}}"#
                .to_string(),
            None,
        );
        assert!(overflow.is_context_overflow());
        assert!(!overflow.is_retryable());
        let unpaired = status_error(
            400,
            r#"{"error":{"message":"No tool output found for function call call_1","code":"invalid_request_error"}}"#
                .to_string(),
            None,
        );
        assert!(unpaired.is_unpaired_tool_error());
        assert!(!unpaired.is_retryable());
    }

    #[test]
    fn stream_errors_are_marked_as_stream_and_retryable_when_transient() {
        let transient = error_from_payload(&json!({
            "error": {"message": "overloaded", "code": "server_overloaded", "retry_after_ms": 200}
        }));
        assert!(transient.in_stream());
        assert!(transient.is_retryable());
        assert_eq!(transient.retry_after, Some(Duration::from_millis(200)));
        let invalid = error_from_payload(&json!({
            "error": {"message": "bad input", "code": "invalid_request_error"}
        }));
        assert!(invalid.in_stream());
        assert!(!invalid.is_retryable());
    }

    #[test]
    fn post_sse_cancels_while_waiting_for_response_headers() {
        use std::net::TcpListener;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let release = Arc::new(AtomicBool::new(false));
        let release_server = release.clone();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            let mut request_body = String::new();
            let mut header_done = false;
            loop {
                line.clear();
                if reader.read_line(&mut line).unwrap() == 0 {
                    break;
                }
                if header_done {
                    request_body.push_str(&line);
                    if request_body.contains("\n\n") {
                        break;
                    }
                } else if line == "\r\n" {
                    header_done = true;
                }
            }
            while !release_server.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(10));
            }
            let _ = stream;
        });
        let config = ProviderConfig {
            kind: crate::core::provider::ProviderKind::Anthropic,
            model: "test-model".to_string(),
            api_base: format!("http://{address}"),
            api_key: None,
            headers: Default::default(),
            max_output_tokens: None,
            reasoning_effort: None,
            request_timeout: Duration::from_secs(5),
            stream_timeout: Duration::from_secs(5),
            extra: None,
        };
        let cancel = CancelToken::new();
        let cancel_thread = cancel.clone();
        let stopper = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            cancel_thread.cancel();
        });
        let started = Instant::now();
        let error = post_sse(
            &config,
            &format!("http://{address}"),
            &json!({}),
            &cancel,
            &mut |_, _| Ok(()),
        )
        .unwrap_err();
        let elapsed = started.elapsed();
        stopper.join().unwrap();
        release.store(true, Ordering::SeqCst);
        server.join().unwrap();
        assert_eq!(error.kind, ProviderErrorKind::Cancelled);
        assert!(elapsed < Duration::from_secs(2), "took {elapsed:?}");
    }

    #[test]
    fn keepalive_lines_are_recognized() {
        assert!(is_keepalive_line(""));
        assert!(is_keepalive_line(": ping"));
        assert!(is_keepalive_line("event: ping"));
        assert!(is_keepalive_line("data: {\"type\":\"keepalive\"}"));
        assert!(!is_keepalive_line(
            "data: {\"type\":\"response.output_text.delta\"}"
        ));
    }
}

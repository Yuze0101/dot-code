//! JSON-RPC 2.0 framing helpers for the local daemon transport.
//!
//! One JSON object per line. Requests carry a `HostRequest` in `params` under
//! the `"host.request"` method; results return a `HostResponse`; subscriber
//! events arrive as `"session/event"` notifications whose params are an
//! `EventEnvelope`.
use crate::app::host::{HostRequest, HostResponse};
use crate::app::protocol::{
    EventEnvelope, JSONRPC_VERSION, JsonRpcError, JsonRpcNotification, JsonRpcRequest,
    JsonRpcResponse, RPC_INTERNAL_ERROR, RPC_INVALID_PARAMS, RPC_METHOD_EVENT,
    RPC_METHOD_NOT_FOUND, RPC_METHOD_REQUEST, RPC_PARSE_ERROR, rpc_error_code,
};
use serde_json::Value;

/// Subscriber bookkeeping a transport must apply after a request.
pub enum SubscriberChange {
    /// A session subscription was created; forward its events to the client.
    Attach {
        session_id: String,
        rx: std::sync::mpsc::Receiver<EventEnvelope>,
    },
    /// The client detached from a session; drop its subscription.
    Detach { session_id: String },
}

/// Decode one newline-delimited request line and route it to the host.
/// Returns the response line plus an optional subscriber change (attach or
/// detach) for the transport to apply.
pub fn handle_line_dispatch(
    host: &mut crate::app::host::SessionHost,
    client: Option<&str>,
    line: &str,
) -> (String, Option<SubscriberChange>) {
    let request: JsonRpcRequest = match serde_json::from_str(line) {
        Ok(request) => request,
        Err(error) => {
            return (
                encode_response(JsonRpcResponse::error(
                    Value::Null,
                    RPC_PARSE_ERROR,
                    format!("parse error: {error}"),
                )),
                None,
            );
        }
    };
    let id = request.id.clone();
    if request.jsonrpc != JSONRPC_VERSION {
        return (
            encode_response(JsonRpcResponse::error(
                id,
                RPC_INVALID_PARAMS,
                format!("unsupported jsonrpc version {}", request.jsonrpc),
            )),
            None,
        );
    }
    if request.method != RPC_METHOD_REQUEST {
        return (
            encode_response(JsonRpcResponse::error(
                id,
                RPC_METHOD_NOT_FOUND,
                format!("unknown method {}", request.method),
            )),
            None,
        );
    }
    let host_request: HostRequest = match serde_json::from_value(request.params) {
        Ok(host_request) => host_request,
        Err(error) => {
            return (
                encode_response(JsonRpcResponse::error(
                    id,
                    RPC_INVALID_PARAMS,
                    format!("invalid host request: {error}"),
                )),
                None,
            );
        }
    };
    let detach_id = match &host_request {
        HostRequest::Detach { session_id } => Some(session_id.clone()),
        _ => None,
    };
    match host.dispatch_from(client, host_request) {
        Ok(dispatch) => {
            let change = match dispatch.response {
                HostResponse::Attached { ref attach } if dispatch.subscriber.is_some() => {
                    Some(SubscriberChange::Attach {
                        session_id: attach.session_id.clone(),
                        rx: dispatch.subscriber.unwrap(),
                    })
                }
                _ if detach_id.is_some() => Some(SubscriberChange::Detach {
                    session_id: detach_id.unwrap(),
                }),
                _ => None,
            };
            let response = match JsonRpcResponse::success(id.clone(), dispatch.response) {
                Ok(response) => response,
                Err(error) => JsonRpcResponse::error(id, RPC_INTERNAL_ERROR, error),
            };
            (encode_response(response), change)
        }
        Err(error) => {
            let code = rpc_error_code(&error);
            (
                encode_response(JsonRpcResponse::error(id, code, error)),
                None,
            )
        }
    }
}

/// Route one request line and discard any subscription receiver (used by
/// tests and one-shot callers; the daemon uses `handle_line_dispatch`).
pub fn handle_line(
    host: &mut crate::app::host::SessionHost,
    client: Option<&str>,
    line: &str,
) -> String {
    handle_line_dispatch(host, client, line).0
}

/// Decode a request line into a `HostRequest`, used by tests and clients that
/// want typed access without routing.
pub fn decode_host_request(line: &str) -> Result<(Value, HostRequest), String> {
    let request: JsonRpcRequest =
        serde_json::from_str(line).map_err(|error| format!("parse error: {error}"))?;
    if request.jsonrpc != JSONRPC_VERSION {
        return Err(format!("unsupported jsonrpc version {}", request.jsonrpc));
    }
    if request.method != RPC_METHOD_REQUEST {
        return Err(format!("unknown method {}", request.method));
    }
    let host_request = serde_json::from_value(request.params)
        .map_err(|error| format!("invalid host request: {error}"))?;
    Ok((request.id, host_request))
}

/// Encode a response for a line.
pub fn encode_response(response: JsonRpcResponse) -> String {
    serde_json::to_string(&response).unwrap_or_else(|_| {
        "{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{\"code\":-32603,\"message\":\"encoding error\"}}"
            .to_string()
    })
}

/// Encode an event notification line.
pub fn encode_event(envelope: &EventEnvelope) -> String {
    JsonRpcNotification::new(RPC_METHOD_EVENT, envelope)
        .map(|notification| {
            serde_json::to_string(&notification).unwrap_or_else(|_| {
                "{\"jsonrpc\":\"2.0\",\"method\":\"session/event\"}".to_string()
            })
        })
        .unwrap_or_else(|_| "{\"jsonrpc\":\"2.0\",\"method\":\"session/event\"}".to_string())
}

/// Parse a response line (response to a client request).
pub fn parse_response(line: &str) -> Result<Result<HostResponse, JsonRpcError>, String> {
    let response: JsonRpcResponse =
        serde_json::from_str(line).map_err(|error| format!("invalid response: {error}"))?;
    if let Some(error) = response.error {
        return Ok(Err(error));
    }
    let value = response
        .result
        .ok_or_else(|| "response has neither result nor error".to_string())?;
    let host_response: HostResponse =
        serde_json::from_value(value).map_err(|error| format!("invalid host response: {error}"))?;
    Ok(Ok(host_response))
}

/// Parse a notification line into an event envelope; returns `None` when the
/// line is not a session event notification.
pub fn parse_event(line: &str) -> Result<Option<EventEnvelope>, String> {
    let value: Value =
        serde_json::from_str(line).map_err(|error| format!("invalid line: {error}"))?;
    if value.get("method").and_then(Value::as_str) != Some(RPC_METHOD_EVENT) {
        return Ok(None);
    }
    let params = value.get("params").cloned().unwrap_or(Value::Null);
    serde_json::from_value(params)
        .map(Some)
        .map_err(|error| format!("invalid event notification: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::protocol::{RPC_SESSION_ERROR, SessionEvent};
    use crate::app::session::SessionSpec;
    use crate::core::agent::AgentEvent;
    use crate::host::{Config, Home};

    fn host() -> (tempfile::TempDir, crate::app::host::SessionHost) {
        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path().join("home"));
        let host = crate::app::host::SessionHost::new(home, Config::default(), Vec::new());
        (temp, host)
    }

    fn request_line(id: u64, request: &HostRequest) -> String {
        JsonRpcRequest::new(id, RPC_METHOD_REQUEST, request)
            .map(|request| serde_json::to_string(&request).unwrap())
            .unwrap()
    }

    #[test]
    fn valid_request_roundtrips_through_json_rpc_envelopes() {
        let (temp, mut host) = host();
        let line = request_line(
            1,
            &HostRequest::CreateSession {
                cwd: temp.path().to_string_lossy().into_owned(),
                title: Some("rpc".to_string()),
                tool: Some("bash".to_string()),
                model: None,
                effort: None,
                name: None,
                role: None,
            },
        );
        let response_line = handle_line(&mut host, Some("c1"), &line);
        let HostResponse::Snapshot { snapshot } = parse_response(&response_line).unwrap().unwrap()
        else {
            panic!("expected snapshot");
        };
        assert_eq!(snapshot.title, "rpc");

        let list_line = request_line(2, &HostRequest::ListSessions);
        let list_response = parse_response(&handle_line(&mut host, Some("c1"), &list_line))
            .unwrap()
            .unwrap();
        assert!(
            matches!(list_response, HostResponse::Sessions { sessions } if sessions.len() == 1)
        );
    }

    #[test]
    fn malformed_and_unknown_requests_return_json_rpc_errors() {
        let (_temp, mut host) = host();
        let parse_error = parse_response(&handle_line(&mut host, None, "{not json"))
            .unwrap()
            .unwrap_err();
        assert_eq!(parse_error.code, RPC_PARSE_ERROR);

        let wrong_method = r#"{"jsonrpc":"2.0","id":7,"method":"nope","params":{}}"#;
        let error = parse_response(&handle_line(&mut host, None, wrong_method))
            .unwrap()
            .unwrap_err();
        assert_eq!(error.code, RPC_METHOD_NOT_FOUND);

        let bad_params = r#"{"jsonrpc":"2.0","id":8,"method":"host.request","params":{"method":"no_such_command"}}"#;
        let error = parse_response(&handle_line(&mut host, None, bad_params))
            .unwrap()
            .unwrap_err();
        assert_eq!(error.code, RPC_INVALID_PARAMS);

        let missing_session = request_line(
            9,
            &HostRequest::Snapshot {
                session_id: "nope".to_string(),
            },
        );
        let error = parse_response(&handle_line(&mut host, None, &missing_session))
            .unwrap()
            .unwrap_err();
        assert_eq!(error.code, RPC_SESSION_ERROR);
    }

    #[test]
    fn event_notifications_roundtrip() {
        let envelope = EventEnvelope {
            seq: 4,
            session_id: "s1".to_string(),
            timestamp_ms: 99,
            event: SessionEvent::Agent {
                event: AgentEvent::Notice {
                    message: "hello".to_string(),
                },
            },
        };
        let line = encode_event(&envelope);
        let parsed = parse_event(&line).unwrap().unwrap();
        assert_eq!(parsed.seq, 4);
        assert_eq!(parsed.session_id, "s1");
        assert!(
            parse_event("{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}")
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn host_created_then_attached_request_returns_writer_lease() {
        let (temp, mut host) = host();
        let snapshot = host
            .create_session(
                temp.path(),
                SessionSpec {
                    title: Some("lease"),
                    tool: Some("bash"),
                    ..SessionSpec::default()
                },
            )
            .unwrap();
        let attach_line = request_line(
            3,
            &HostRequest::Attach(crate::app::protocol::AttachRequest {
                session_id: snapshot.session_id.clone(),
                cursor: None,
                writer: true,
            }),
        );
        // handle_line returns the response; subscriber wiring is daemon-side.
        let response = parse_response(&handle_line(&mut host, Some("c1"), &attach_line))
            .unwrap()
            .unwrap();
        let HostResponse::Attached { attach } = response else {
            panic!("expected attached");
        };
        assert!(attach.writer);
        assert_eq!(attach.writer_client.as_deref(), Some("c1"));

        // A second writer request is downgraded while c1 holds the lease.
        let second = parse_response(&handle_line(&mut host, Some("c2"), &attach_line))
            .unwrap()
            .unwrap();
        let HostResponse::Attached { attach } = second else {
            panic!("expected attached");
        };
        assert!(!attach.writer);
        assert_eq!(attach.writer_client.as_deref(), Some("c1"));

        // Leases are advisory: a non-owner mutating request is accepted and the
        // host applies commands in order.
        let rename_line = request_line(
            4,
            &HostRequest::Rename {
                session_id: snapshot.session_id.clone(),
                title: "new".to_string(),
            },
        );
        let renamed = parse_response(&handle_line(&mut host, Some("c2"), &rename_line))
            .unwrap()
            .unwrap();
        let HostResponse::Snapshot { snapshot } = renamed else {
            panic!("expected snapshot");
        };
        assert_eq!(snapshot.title, "new");
    }
}

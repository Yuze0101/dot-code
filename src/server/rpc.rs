//! JSON-RPC 2.0 framing helpers for the local daemon transport.
//!
//! One JSON object per line. Legacy clients carry a `HostRequest` in `params`
//! under the `"host.request"` method; Codex-style clients use the
//! `initialize`/`initialized` handshake followed by `thread/*`, `turn/*`,
//! `model/list` and the read-only methods. Subscriber events arrive as
//! `"session/event"` notifications (and Codex-style `item/*`/`turn/*`
//! notifications) whose params carry the session/thread id.
use crate::app::host::{HostDispatch, HostRequest, HostResponse};
use crate::app::protocol::{
    ClientInfo, EventEnvelope, InitializeParams, InitializeResponse, JSONRPC_VERSION, JsonRpcError,
    JsonRpcNotification, JsonRpcRequest, JsonRpcResponse, RPC_INTERNAL_ERROR, RPC_INVALID_PARAMS,
    RPC_METHOD_CONTEXT_READ, RPC_METHOD_EVENT, RPC_METHOD_HISTORY_READ, RPC_METHOD_INITIALIZE,
    RPC_METHOD_INITIALIZED, RPC_METHOD_JOBS_READ, RPC_METHOD_MODEL_LIST, RPC_METHOD_NOT_FOUND,
    RPC_METHOD_PEERS_READ, RPC_METHOD_REQUEST, RPC_METHOD_SERVER_INFO, RPC_METHOD_STATS_READ,
    RPC_METHOD_STATS_SCOPES, RPC_METHOD_THREAD_ARCHIVE, RPC_METHOD_THREAD_DELETE,
    RPC_METHOD_THREAD_LIST, RPC_METHOD_THREAD_READ, RPC_METHOD_THREAD_RESUME,
    RPC_METHOD_THREAD_START, RPC_METHOD_THREAD_TURNS_LIST, RPC_METHOD_THREAD_UNSUBSCRIBE,
    RPC_METHOD_TURN_INTERRUPT, RPC_METHOD_TURN_START, RPC_METHOD_TURN_STEER, RPC_NOT_INITIALIZED,
    RPC_PARSE_ERROR, WireImage, WireSteer, rpc_error_code,
};
use crate::core::agent::AgentEvent;
use serde_json::{Value, json};

/// Per-connection protocol state (the `initialize` handshake).
#[derive(Clone, Debug, Default)]
pub struct ConnectionState {
    pub initialized: bool,
    pub opt_out_notifications: Vec<String>,
}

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

/// Result of handling one line: an optional response (notifications produce
/// none) plus the subscription change the transport must apply.
pub struct RpcReply {
    pub response: Option<String>,
    pub change: Option<SubscriberChange>,
}

impl RpcReply {
    fn response(line: String) -> Self {
        Self {
            response: Some(line),
            change: None,
        }
    }

    fn error(id: Value, code: i64, message: impl Into<String>) -> Self {
        Self::response(encode_response(JsonRpcResponse::error(id, code, message)))
    }

    fn notification() -> Self {
        Self {
            response: None,
            change: None,
        }
    }
}

fn param_session_id(params: &Value) -> Option<String> {
    ["threadId", "sessionId", "session_id", "thread_id", "id"]
        .iter()
        .find_map(|key| params.get(*key).and_then(Value::as_str))
        .map(ToString::to_string)
}

fn param_str(params: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| params.get(*key).and_then(Value::as_str))
        .map(ToString::to_string)
}

fn require_session_id(params: &Value, method: &str) -> Result<String, String> {
    param_session_id(params).ok_or_else(|| format!("invalid params: {method} requires threadId"))
}

fn param_u32(params: &Value, key: &str) -> Option<u32> {
    params
        .get(key)
        .and_then(|value| value.as_u64())
        .map(|value| value.min(u32::MAX as u64) as u32)
}

fn param_bool(params: &Value, keys: &[&str]) -> Option<bool> {
    keys.iter()
        .find_map(|key| params.get(*key).and_then(Value::as_bool))
}

/// Extract the text/images of a Codex `turn/start` input array (or `text`).
fn turn_input(params: &Value) -> Result<(String, Vec<WireImage>), String> {
    let mut parts: Vec<String> = Vec::new();
    let mut images: Vec<WireImage> = Vec::new();
    match params.get("input") {
        Some(Value::String(text)) => parts.push(text.clone()),
        Some(Value::Array(items)) => {
            for item in items {
                if let Some(text) = item.get("text").and_then(Value::as_str) {
                    parts.push(text.to_string());
                }
                if item.get("type").and_then(Value::as_str) == Some("image")
                    && let Some(data) = item.get("dataBase64").and_then(Value::as_str)
                {
                    images.push(WireImage {
                        data_base64: data.to_string(),
                        name: item
                            .get("name")
                            .and_then(Value::as_str)
                            .map(ToString::to_string),
                    });
                }
            }
        }
        _ => {
            if let Some(text) = params.get("text").and_then(Value::as_str) {
                parts.push(text.to_string());
            }
        }
    }
    if parts.is_empty() && images.is_empty() {
        return Err("invalid params: turn/start requires input".to_string());
    }
    Ok((parts.join("\n"), images))
}

fn parse_steers(params: &Value) -> Result<Vec<WireSteer>, String> {
    match params.get("steers") {
        Some(Value::Array(items)) => items
            .iter()
            .cloned()
            .map(|value| {
                serde_json::from_value::<WireSteer>(value)
                    .map_err(|error| format!("invalid params: steers: {error}"))
            })
            .collect(),
        Some(Value::Null) | None => Ok(Vec::new()),
        _ => Err("invalid params: steers must be an array".to_string()),
    }
}

/// Encode a successful result value for `id`.
fn success(id: Value, result: Value) -> String {
    match JsonRpcResponse::success(id.clone(), result) {
        Ok(response) => encode_response(response),
        Err(error) => encode_response(JsonRpcResponse::error(id, RPC_INTERNAL_ERROR, error)),
    }
}

fn dispatch_error(id: Value, error: String) -> RpcReply {
    RpcReply::error(id, rpc_error_code(&error), error)
}

/// Shape a successful `HostDispatch` into a JSON result for a Codex-style
/// method. Some methods wrap the host response in a method-specific shape.
fn shape_result(method: &str, response: HostResponse, archived: Option<bool>) -> Value {
    match response {
        HostResponse::Snapshot { snapshot }
            if method == RPC_METHOD_THREAD_START
                || method == RPC_METHOD_THREAD_RESUME
                || method == RPC_METHOD_THREAD_READ
                || method == RPC_METHOD_THREAD_ARCHIVE =>
        {
            json!({ "thread": snapshot })
        }
        HostResponse::Sessions { sessions } => {
            let sessions: Vec<_> = sessions
                .into_iter()
                .filter(|meta| archived.is_none_or(|value| meta.archived == value))
                .collect();
            json!({ "data": sessions, "nextCursor": Value::Null })
        }
        HostResponse::History { page } => json!({
            "sessionId": page.session_id,
            "items": page.items,
            "cursor": page.cursor,
            "nextCursor": page.next_cursor.map(|cursor| cursor.to_string()),
            "total": page.total,
            "fromEnd": page.from_end,
        }),
        HostResponse::Context { context } => json!({
            "sessionId": context.session_id,
            "items": context.items,
            "tokens": context.tokens,
        }),
        HostResponse::Jobs { jobs } => json!({ "jobs": jobs }),
        HostResponse::WorkspaceFiles { files } => json!({
            "cwd": files.cwd,
            "entries": files.entries,
            "truncated": files.truncated,
        }),
        HostResponse::WorkspaceFileContent { path, text, truncated } => json!({
            "path": path,
            "text": text,
            "truncated": truncated,
        }),
        HostResponse::JobOutput { text, truncated } => {
            json!({ "text": text, "truncated": truncated })
        }
        HostResponse::Peers {
            self_id,
            members,
            messages,
            alerts,
            read_ids,
            now_ms,
        } => json!({
            "selfId": self_id,
            "members": members,
            "messages": messages,
            "alerts": alerts,
            "readIds": read_ids,
            "nowMs": now_ms,
        }),
        HostResponse::Models { models } => json!({ "data": models }),
        HostResponse::Stats { summary, records } => {
            json!({ "summary": summary, "records": records })
        }
        HostResponse::StatsScopes { summary, scopes } => {
            json!({ "summary": summary, "scopes": scopes })
        }
        HostResponse::ServerInfo { info, capabilities } => {
            json!({ "serverInfo": info, "capabilities": capabilities })
        }
        HostResponse::TurnSubmitted { ahead } => json!({
            "turnId": uuid::Uuid::new_v4().to_string(),
            "ahead": ahead,
        }),
        HostResponse::Bool { value } => json!({ "accepted": value }),
        HostResponse::Done => json!({}),
        other => serde_json::to_value(other).unwrap_or(Value::Null),
    }
}

/// Translate a Codex-style method/params pair into a legacy `HostRequest`.
fn translate_method(method: &str, params: &Value) -> Result<HostRequest, String> {
    match method {
        RPC_METHOD_THREAD_START => Ok(HostRequest::CreateSession {
            cwd: param_str(params, &["cwd"])
                .ok_or_else(|| "invalid params: thread/start requires cwd".to_string())?,
            title: param_str(params, &["title"]),
            tool: param_str(params, &["tool"]),
            model: param_str(params, &["model"]),
            effort: param_str(params, &["effort"]),
            name: param_str(params, &["name"]),
            role: param_str(params, &["role"]),
        }),
        RPC_METHOD_THREAD_RESUME | RPC_METHOD_THREAD_READ => Ok(HostRequest::OpenSession {
            session_id: require_session_id(params, method)?,
        }),
        RPC_METHOD_THREAD_LIST => Ok(HostRequest::ListSessions),
        RPC_METHOD_THREAD_ARCHIVE => Ok(HostRequest::ArchiveSession {
            session_id: require_session_id(params, method)?,
            archived: param_bool(params, &["archived"]).unwrap_or(true),
        }),
        RPC_METHOD_THREAD_DELETE => Ok(HostRequest::RemoveSession {
            session_id: require_session_id(params, method)?,
        }),
        RPC_METHOD_THREAD_UNSUBSCRIBE => Ok(HostRequest::Detach {
            session_id: require_session_id(params, method)?,
        }),
        RPC_METHOD_THREAD_TURNS_LIST => Ok(HostRequest::History {
            session_id: require_session_id(params, method)?,
            cursor: param_u32(params, "cursor"),
            limit: param_u32(params, "limit"),
            from_end: param_bool(params, &["fromEnd", "from_end"]).unwrap_or(false),
        }),
        RPC_METHOD_TURN_START => {
            let session_id = require_session_id(params, method)?;
            let (text, images) = turn_input(params)?;
            let steers = parse_steers(params)?;
            Ok(HostRequest::SubmitTurn {
                session_id,
                text,
                images,
                steers,
            })
        }
        RPC_METHOD_TURN_STEER => {
            let session_id = require_session_id(params, method)?;
            let images: Vec<WireImage> = match params.get("images") {
                Some(Value::Array(items)) => items
                    .iter()
                    .cloned()
                    .map(|value| {
                        serde_json::from_value(value)
                            .map_err(|error| format!("invalid params: {error}"))
                    })
                    .collect::<Result<Vec<_>, _>>()?,
                _ => Vec::new(),
            };
            let text = param_str(params, &["text"])
                .ok_or_else(|| "invalid params: turn/steer requires text".to_string())?;
            Ok(HostRequest::SteerMessage {
                session_id,
                text,
                images,
            })
        }
        RPC_METHOD_TURN_INTERRUPT => Ok(HostRequest::CancelTurn {
            session_id: require_session_id(params, method)?,
        }),
        RPC_METHOD_MODEL_LIST => Ok(HostRequest::ListModels),
        RPC_METHOD_HISTORY_READ => Ok(HostRequest::History {
            session_id: require_session_id(params, method)?,
            cursor: param_u32(params, "cursor"),
            limit: param_u32(params, "limit"),
            from_end: param_bool(params, &["fromEnd", "from_end"]).unwrap_or(false),
        }),
        RPC_METHOD_CONTEXT_READ => Ok(HostRequest::Context {
            session_id: require_session_id(params, method)?,
        }),
        RPC_METHOD_JOBS_READ => Ok(HostRequest::Jobs {
            session_id: require_session_id(params, method)?,
        }),
        RPC_METHOD_PEERS_READ => Ok(HostRequest::Peers {
            session_id: require_session_id(params, method)?,
        }),
        RPC_METHOD_STATS_READ => Ok(HostRequest::Stats {
            session: param_str(params, &["session", "sessionId", "session_id"]),
            cwd: param_str(params, &["cwd"]),
        }),
        RPC_METHOD_STATS_SCOPES => Ok(HostRequest::StatsScopes {
            session_id: require_session_id(params, method)?,
        }),
        RPC_METHOD_SERVER_INFO => Ok(HostRequest::ServerInfo),
        _ => Err(format!("unknown method {method}")),
    }
}

fn is_codex_method(method: &str) -> bool {
    matches!(
        method,
        RPC_METHOD_THREAD_START
            | RPC_METHOD_THREAD_RESUME
            | RPC_METHOD_THREAD_READ
            | RPC_METHOD_THREAD_LIST
            | RPC_METHOD_THREAD_ARCHIVE
            | RPC_METHOD_THREAD_DELETE
            | RPC_METHOD_THREAD_UNSUBSCRIBE
            | RPC_METHOD_THREAD_TURNS_LIST
            | RPC_METHOD_TURN_START
            | RPC_METHOD_TURN_STEER
            | RPC_METHOD_TURN_INTERRUPT
            | RPC_METHOD_MODEL_LIST
            | RPC_METHOD_HISTORY_READ
            | RPC_METHOD_CONTEXT_READ
            | RPC_METHOD_JOBS_READ
            | RPC_METHOD_PEERS_READ
            | RPC_METHOD_STATS_READ
            | RPC_METHOD_STATS_SCOPES
            | RPC_METHOD_SERVER_INFO
    )
}

/// Handle one line with explicit per-connection protocol state.
pub fn handle_line_with_state(
    host: &mut crate::app::host::SessionHost,
    client: Option<&str>,
    state: &mut ConnectionState,
    line: &str,
) -> RpcReply {
    let request: JsonRpcRequest = match serde_json::from_str(line) {
        Ok(request) => request,
        Err(error) => {
            return RpcReply::error(
                Value::Null,
                RPC_PARSE_ERROR,
                format!("parse error: {error}"),
            );
        }
    };
    let id = request.id.clone();
    let is_notification = id.is_null();
    if request.jsonrpc != JSONRPC_VERSION {
        return RpcReply::error(
            id,
            RPC_INVALID_PARAMS,
            format!("unsupported jsonrpc version {}", request.jsonrpc),
        );
    }
    if request.method == RPC_METHOD_INITIALIZED {
        state.initialized = true;
        if is_notification {
            return RpcReply::notification();
        }
        return RpcReply::response(success(id, json!({})));
    }
    if request.method == RPC_METHOD_INITIALIZE {
        let params: InitializeParams = if request.params.is_null() {
            InitializeParams::default()
        } else {
            match serde_json::from_value(request.params) {
                Ok(params) => params,
                Err(error) => {
                    return RpcReply::error(
                        id,
                        RPC_INVALID_PARAMS,
                        format!("invalid initialize params: {error}"),
                    );
                }
            }
        };
        if let Some(methods) = params.opt_out_notification_methods {
            state.opt_out_notifications = methods;
        }
        let _ = params.client_info.unwrap_or(ClientInfo {
            name: "unknown".to_string(),
            title: None,
            version: String::new(),
        });
        state.initialized = true;
        let (info, capabilities) = host.server_info();
        let response = InitializeResponse {
            user_agent: Some(format!("{} {}", info.name, info.version)),
            server_info: info,
            capabilities,
        };
        let result = serde_json::to_value(response).unwrap_or(Value::Null);
        if is_notification {
            return RpcReply::notification();
        }
        return RpcReply::response(success(id, result));
    }
    if request.method == RPC_METHOD_REQUEST {
        let host_request: HostRequest = match serde_json::from_value(request.params) {
            Ok(host_request) => host_request,
            Err(error) => {
                return RpcReply::error(
                    id,
                    RPC_INVALID_PARAMS,
                    format!("invalid host request: {error}"),
                );
            }
        };
        let detach_id = match &host_request {
            HostRequest::Detach { session_id } => Some(session_id.clone()),
            _ => None,
        };
        return match host.dispatch_from(client, host_request) {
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
                let response = JsonRpcResponse::success(id.clone(), dispatch.response)
                    .unwrap_or_else(|error| JsonRpcResponse::error(id, RPC_INTERNAL_ERROR, error));
                RpcReply {
                    response: Some(encode_response(response)),
                    change,
                }
            }
            Err(error) => dispatch_error(id, error),
        };
    }
    if is_codex_method(&request.method) {
        if !state.initialized {
            return RpcReply::error(id, RPC_NOT_INITIALIZED, "Not initialized");
        }
        let host_request = match translate_method(&request.method, &request.params) {
            Ok(request) => request,
            Err(error) => return RpcReply::error(id, RPC_INVALID_PARAMS, error),
        };
        let archived = if request.method == RPC_METHOD_THREAD_LIST {
            param_bool(&request.params, &["archived"])
        } else {
            None
        };
        let detach_id = match &host_request {
            HostRequest::Detach { session_id } => Some(session_id.clone()),
            _ => None,
        };
        return match host.dispatch_from(client, host_request) {
            Ok(HostDispatch {
                response,
                subscriber,
            }) => {
                let change = match (&response, subscriber) {
                    (HostResponse::Attached { attach }, Some(rx)) => {
                        Some(SubscriberChange::Attach {
                            session_id: attach.session_id.clone(),
                            rx,
                        })
                    }
                    _ if detach_id.is_some() => Some(SubscriberChange::Detach {
                        session_id: detach_id.unwrap(),
                    }),
                    _ => None,
                };
                let result = shape_result(&request.method, response, archived);
                let line = if is_notification {
                    None
                } else {
                    Some(success(id, result))
                };
                RpcReply {
                    response: line,
                    change,
                }
            }
            Err(error) => dispatch_error(id, error),
        };
    }
    if is_notification {
        return RpcReply::notification();
    }
    RpcReply::error(
        id,
        RPC_METHOD_NOT_FOUND,
        format!("unknown method {}", request.method),
    )
}

/// Decode one newline-delimited request line and route it to the host.
/// Returns the response line plus an optional subscriber change (attach or
/// detach) for the transport to apply.
pub fn handle_line_dispatch(
    host: &mut crate::app::host::SessionHost,
    client: Option<&str>,
    line: &str,
) -> (String, Option<SubscriberChange>) {
    let mut state = ConnectionState::default();
    let reply = handle_line_with_state(host, client, &mut state, line);
    (reply.response.unwrap_or_default(), reply.change)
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

/// Encode an event notification line (legacy `session/event` method).
pub fn encode_event(envelope: &EventEnvelope) -> String {
    JsonRpcNotification::new(RPC_METHOD_EVENT, envelope)
        .map(|notification| {
            serde_json::to_string(&notification).unwrap_or_else(|_| {
                "{\"jsonrpc\":\"2.0\",\"method\":\"session/event\"}".to_string()
            })
        })
        .unwrap_or_else(|_| "{\"jsonrpc\":\"2.0\",\"method\":\"session/event\"}".to_string())
}

fn codex_notification(method: &str, params: Value) -> Option<String> {
    let notification = JsonRpcNotification {
        jsonrpc: JSONRPC_VERSION.to_string(),
        method: method.to_string(),
        params,
    };
    serde_json::to_string(&notification).ok()
}

/// Encode an event as one legacy `session/event` line plus Codex-style
/// `turn/*`/`item/*` notifications. Legacy clients ignore the extra methods;
/// Codex-style clients can consume them directly.
pub fn encode_events(envelope: &EventEnvelope) -> Vec<String> {
    let mut lines = vec![encode_event(envelope)];
    let thread_id = envelope.session_id.clone();
    let turn_id = format!("turn-{}", envelope.seq);
    let mut extra = |method: &str, params: Value| {
        if let Some(line) = codex_notification(method, params) {
            lines.push(line);
        }
    };
    match &envelope.event {
        crate::app::protocol::SessionEvent::Agent { event } => match event {
            AgentEvent::TurnStarted { .. } => extra(
                "turn/started",
                json!({ "threadId": thread_id, "turnId": turn_id }),
            ),
            AgentEvent::TextDelta { delta } => extra(
                "item/agentMessage/delta",
                json!({ "threadId": thread_id, "delta": delta }),
            ),
            AgentEvent::ReasoningDelta { delta } => extra(
                "item/reasoning/delta",
                json!({ "threadId": thread_id, "delta": delta }),
            ),
            AgentEvent::AssistantMessage { text } => extra(
                "item/completed",
                json!({
                    "threadId": thread_id,
                    "item": { "type": "agentMessage", "text": text }
                }),
            ),
            AgentEvent::ToolStarted {
                call_id,
                tool,
                action,
                description,
                ..
            } => extra(
                "item/started",
                json!({
                    "threadId": thread_id,
                    "item": {
                        "id": call_id,
                        "type": "toolCall",
                        "tool": tool,
                        "action": action,
                        "description": description
                    }
                }),
            ),
            AgentEvent::ToolFinished {
                call_id,
                tool,
                action,
                status,
                ..
            } => extra(
                "item/completed",
                json!({
                    "threadId": thread_id,
                    "item": {
                        "id": call_id,
                        "type": "toolCall",
                        "tool": tool,
                        "action": action,
                        "status": status
                    }
                }),
            ),
            _ => {}
        },
        crate::app::protocol::SessionEvent::TurnFinished { status, error, .. } => extra(
            "turn/completed",
            json!({
                "threadId": thread_id,
                "turnId": turn_id,
                "status": status,
                "error": error
            }),
        ),
        _ => {}
    }
    lines
}

/// Protocol schema (Codex-style `generate-json-schema` equivalent).
pub fn schema() -> Value {
    crate::app::protocol::protocol_schema()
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

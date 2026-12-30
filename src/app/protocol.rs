//! Transport-agnostic wire protocol for serving live sessions.
//!
//! These types are serializable so a local daemon (Unix socket / JSON-RPC) or
//! any other transport can expose the same session contract to TUI, desktop,
//! CLI and ACP clients without depending on frontend code.
use crate::app::history::SessionHistory;
use crate::core::agent::{AgentEvent, TurnOutcome};
use crate::core::code_mode::jobs::JobView;
use crate::peering::{MemberInfo, Message};
use crate::protocol::JobLifetime;
use crate::runtime::{UserCellResult, WorkerEvent};
use serde::{Deserialize, Serialize};

pub type Cursor = u64;

/// Wire-safe job projection (JobView stores a borrowed state string/path).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WireJob {
    pub id: u64,
    pub command: String,
    pub state: String,
    pub lifetime: JobLifetime,
    pub exit_code: Option<i32>,
    pub pid: u32,
    pub elapsed_s: u64,
    pub finished_at_ms: Option<u64>,
    pub output_path: String,
}

impl From<&JobView> for WireJob {
    fn from(job: &JobView) -> Self {
        Self {
            id: job.id,
            command: job.command.clone(),
            state: job.state.to_string(),
            lifetime: job.lifetime,
            exit_code: job.exit_code,
            pid: job.pid,
            elapsed_s: job.elapsed_s,
            finished_at_ms: job.finished_at_ms,
            output_path: job.output_path.to_string_lossy().into_owned(),
        }
    }
}

/// Ordered event pushed to attached clients. Sequence numbers are per session
/// and strictly increasing starting at 1.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EventEnvelope {
    pub seq: Cursor,
    pub session_id: String,
    pub timestamp_ms: u64,
    pub event: SessionEvent,
}

/// Session events shared across frontends. Subscriptions carry these; clients
/// decide their own interactive expansion/scroll state locally.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SessionEvent {
    Agent {
        event: AgentEvent,
    },
    TurnFinished {
        status: String,
        outcome: Option<TurnOutcome>,
        error: Option<String>,
    },
    UserCell {
        cell: UserCellResult,
    },
    JobsChanged {
        running: Vec<WireJob>,
    },
    PeersChanged {
        members: Vec<MemberInfo>,
        messages: Vec<Message>,
    },
}

/// Full state sent when a client attaches. `history` is optional so a host can
/// skip loading large transcripts for lightweight clients.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionSnapshot {
    pub session_id: String,
    pub title: String,
    pub cwd: String,
    pub tool: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub context_window_override: Option<u64>,
    #[serde(default)]
    pub archived: bool,
    /// Code mode IDs available in this workspace (for frontend `/tool` pickers).
    #[serde(default)]
    pub tools: Vec<String>,
    pub running: bool,
    pub jobs_running: Vec<WireJob>,
    pub peer_alerts: Vec<String>,
    pub history: Option<SessionHistory>,
}

/// Wire-safe image payload sent by clients (base64-encoded raw bytes plus an
/// optional display name). Hosts run it through `core::images::prepare`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WireImage {
    pub data_base64: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl WireImage {
    pub fn from_prepared(image: &crate::core::images::PreparedImage, name: Option<String>) -> Self {
        use base64::Engine as _;
        Self {
            data_base64: base64::engine::general_purpose::STANDARD.encode(&image.bytes),
            name,
        }
    }

    pub fn to_prepared(&self) -> Result<crate::core::images::PreparedImage, String> {
        use base64::Engine as _;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(self.data_base64.as_bytes())
            .map_err(|error| format!("invalid image base64: {error}"))?;
        crate::core::images::prepare(&bytes, crate::core::images::MAX_OUTPUT_BYTES)
    }
}

/// Wire-safe steer/queued message (text + optional images).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WireSteer {
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<WireImage>,
}

impl WireSteer {
    pub fn to_message(&self, id: Option<u64>) -> Result<crate::core::steer::SteerMessage, String> {
        let mut images = Vec::with_capacity(self.images.len());
        for image in &self.images {
            images.push(image.to_prepared()?);
        }
        Ok(crate::core::steer::SteerMessage {
            id,
            text: self.text.clone(),
            images,
        })
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AttachRequest {
    pub session_id: String,
    /// Last event sequence the client already processed; `None` attaches at
    /// the current head without replay.
    #[serde(default)]
    pub cursor: Option<Cursor>,
    /// Ask for the single-writer lease for this session. Read-only attaches
    /// leave this false; only one client can hold the lease at a time.
    #[serde(default)]
    pub writer: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AttachResponse {
    pub session_id: String,
    pub snapshot: SessionSnapshot,
    /// Sequence of the latest event reflected by the snapshot/replay.
    pub cursor: Cursor,
    /// Events after the requested cursor, in order. Empty when the client had
    /// no cursor or the replay window was exceeded (`truncated`).
    pub replayed: Vec<EventEnvelope>,
    /// True when the requested cursor could not be fully replayed; the
    /// snapshot is authoritative and the client should reset local state.
    pub truncated: bool,
    /// True when this client owns the session writer lease after attaching.
    #[serde(default)]
    pub writer: bool,
    /// Connected client id that currently holds the writer lease, if any.
    #[serde(default)]
    pub writer_client: Option<String>,
}

/// Paginated transcript history for a thread/session. `cursor` is the number
/// of items already skipped from the start (or from the end when `from_end`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HistoryPage {
    pub session_id: String,
    pub items: Vec<serde_json::Value>,
    pub cursor: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<u32>,
    pub total: usize,
    pub from_end: bool,
}

/// Current transcript context items plus the token estimate for a session.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ContextSnapshot {
    pub session_id: String,
    pub items: Vec<serde_json::Value>,
    pub tokens: u64,
}

/// One node in the workspace file tree shown by desktop inspectors.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkspaceFileNode {
    /// Workspace-relative path using '/' separators.
    pub path: String,
    /// File or directory name (not a path).
    pub name: String,
    pub dir: bool,
    /// True when a directory had more entries than the traversal limits allow.
    #[serde(default)]
    pub truncated: bool,
}

/// Workspace file listing for a session's cwd.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WorkspaceFiles {
    pub cwd: String,
    pub entries: Vec<WorkspaceFileNode>,
    #[serde(default)]
    pub truncated: bool,
}

/// Server identity reported by `initialize` / `ServerInfo`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub name: String,
    pub version: String,
    pub protocol_version: String,
}

/// Capabilities advertised during the `initialize` handshake, modelled on the
/// Codex app-server handshake.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerCapabilities {
    /// Experimental methods (thread/turn lifecycle, paginated history).
    pub experimental_api: bool,
    /// Whether clients may opt out of individual notification methods.
    pub opt_out_notification_methods: bool,
    pub threads: bool,
    pub turns: bool,
    pub streaming: bool,
    pub history_pagination: bool,
    pub remote_transport: bool,
    pub thread_unload: bool,
}

impl Default for ServerCapabilities {
    fn default() -> Self {
        Self {
            experimental_api: true,
            opt_out_notification_methods: true,
            threads: true,
            turns: true,
            streaming: true,
            history_pagination: true,
            remote_transport: true,
            thread_unload: true,
        }
    }
}

/// Client identity sent with `initialize`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientInfo {
    pub name: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub version: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitializeParams {
    #[serde(default, alias = "client_info")]
    pub client_info: Option<ClientInfo>,
    #[serde(default)]
    pub capabilities: Option<serde_json::Value>,
    #[serde(default, alias = "opt_out_notification_methods")]
    pub opt_out_notification_methods: Option<Vec<String>>,
    /// Optional shared token for the TCP loopback local transport; unused by
    /// the Unix socket and remote WebSocket transports (the latter authenticates
    /// the HTTP upgrade instead).
    #[serde(default)]
    pub token: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitializeResponse {
    pub server_info: ServerInfo,
    pub capabilities: ServerCapabilities,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
}

/// JSON-RPC 2.0 envelope used by the local daemon transport. A request carries
/// a `HostRequest` value as its params under the `"host.request"` method;
/// event notices use the `"session/event"` notification method.
pub const JSONRPC_VERSION: &str = "2.0";
pub const RPC_METHOD_REQUEST: &str = "host.request";
pub const RPC_METHOD_EVENT: &str = "session/event";
pub const RPC_METHOD_INITIALIZE: &str = "initialize";
pub const RPC_METHOD_INITIALIZED: &str = "initialized";

/// Codex-style thread/turn/item method names, accepted as aliases by the RPC
/// layer alongside the legacy `host.request` command envelope.
pub const RPC_METHOD_THREAD_START: &str = "thread/start";
pub const RPC_METHOD_THREAD_RESUME: &str = "thread/resume";
pub const RPC_METHOD_THREAD_READ: &str = "thread/read";
pub const RPC_METHOD_THREAD_LIST: &str = "thread/list";
pub const RPC_METHOD_THREAD_ARCHIVE: &str = "thread/archive";
pub const RPC_METHOD_THREAD_DELETE: &str = "thread/delete";
pub const RPC_METHOD_THREAD_UNSUBSCRIBE: &str = "thread/unsubscribe";
pub const RPC_METHOD_THREAD_TURNS_LIST: &str = "thread/turns/list";
pub const RPC_METHOD_TURN_START: &str = "turn/start";
pub const RPC_METHOD_TURN_STEER: &str = "turn/steer";
pub const RPC_METHOD_TURN_INTERRUPT: &str = "turn/interrupt";
pub const RPC_METHOD_MODEL_LIST: &str = "model/list";
pub const RPC_METHOD_HISTORY_READ: &str = "history/read";
pub const RPC_METHOD_CONTEXT_READ: &str = "context/read";
pub const RPC_METHOD_JOBS_READ: &str = "jobs/read";
pub const RPC_METHOD_PEERS_READ: &str = "peers/read";
pub const RPC_METHOD_STATS_READ: &str = "stats/read";
pub const RPC_METHOD_STATS_SCOPES: &str = "stats/scopes";
pub const RPC_METHOD_SERVER_INFO: &str = "server/info";

pub const RPC_PARSE_ERROR: i64 = -32700;
pub const RPC_INVALID_REQUEST: i64 = -32600;
pub const RPC_METHOD_NOT_FOUND: i64 = -32601;
pub const RPC_INVALID_PARAMS: i64 = -32602;
pub const RPC_INTERNAL_ERROR: i64 = -32603;
pub const RPC_SESSION_ERROR: i64 = -32000;
/// The request queue or a bounded resource is saturated; retry with backoff.
pub const RPC_OVERLOADED: i64 = -32001;
/// A method that requires the `initialize`/`initialized` handshake was called
/// before the connection completed it.
pub const RPC_NOT_INITIALIZED: i64 = -32002;

/// Protocol version reported during `initialize`.
pub const PROTOCOL_VERSION: &str = "2026-12-29";

/// Portable JSON schema of the app-server protocol surface. Clients can
/// generate their own types from this (Codex exposes `generate-json-schema`).
pub fn protocol_schema() -> serde_json::Value {
    serde_json::json!({
        "protocolVersion": PROTOCOL_VERSION,
        "transport": {
            "framing": "newline-delimited JSON-RPC 2.0",
            "methods": {
                "initialize": {
                    "params": ["clientInfo?", "capabilities?", "optOutNotificationMethods?"],
                    "result": ["serverInfo", "capabilities", "userAgent?"]
                },
                "initialized": {"notification": true},
                "host.request": {"params": "HostRequest", "result": "HostResponse"},
                "thread/start": {"params": ["cwd", "title?", "tool?", "model?", "effort?", "name?", "role?"]},
                "thread/resume": {"params": ["threadId"]},
                "thread/read": {"params": ["threadId"]},
                "thread/list": {"params": ["archived?"]},
                "thread/archive": {"params": ["threadId", "archived?"]},
                "thread/delete": {"params": ["threadId"]},
                "thread/unsubscribe": {"params": ["threadId"]},
                "thread/turns/list": {"params": ["threadId", "cursor?", "limit?", "fromEnd?"]},
                "turn/start": {"params": ["threadId", "input", "steers?"]},
                "turn/steer": {"params": ["threadId", "text", "images?"]},
                "turn/interrupt": {"params": ["threadId"]},
                "model/list": {},
                "history/read": {"params": ["threadId", "cursor?", "limit?", "fromEnd?"]},
                "context/read": {"params": ["threadId"]},
                "jobs/read": {"params": ["threadId"]},
                "peers/read": {"params": ["threadId"]},
                "stats/read": {"params": ["session?", "cwd?"]},
                "stats/scopes": {"params": ["threadId"]},
                "server/info": {}
            },
            "notifications": {
                "session/event": "EventEnvelope",
                "turn/started": {"threadId": "string", "turnId": "string"},
                "turn/completed": {"threadId": "string", "status": "string"},
                "item/started": {"threadId": "string", "item": "object"},
                "item/completed": {"threadId": "string", "item": "object"},
                "item/agentMessage/delta": {"threadId": "string", "delta": "string"},
                "item/reasoning/delta": {"threadId": "string", "delta": "string"}
            },
            "errors": {
                "parse": RPC_PARSE_ERROR,
                "invalidRequest": RPC_INVALID_REQUEST,
                "methodNotFound": RPC_METHOD_NOT_FOUND,
                "invalidParams": RPC_INVALID_PARAMS,
                "internal": RPC_INTERNAL_ERROR,
                "session": RPC_SESSION_ERROR,
                "overloaded": RPC_OVERLOADED,
                "notInitialized": RPC_NOT_INITIALIZED
            }
        },
        "$defs": {
            "AttachRequest": {
                "type": "object",
                "properties": {
                    "session_id": {"type": "string"},
                    "cursor": {"type": "integer"},
                    "writer": {"type": "boolean"}
                },
                "required": ["session_id"]
            },
            "SessionSnapshot": {
                "type": "object",
                "properties": {
                    "session_id": {"type": "string"},
                    "title": {"type": "string"},
                    "cwd": {"type": "string"},
                    "tool": {"type": "string"},
                    "model": {"type": "string"},
                    "effort": {"type": "string"},
                    "running": {"type": "boolean"},
                    "history": {"type": "object"}
                }
            },
            "EventEnvelope": {
                "type": "object",
                "properties": {
                    "seq": {"type": "integer"},
                    "session_id": {"type": "string"},
                    "timestamp_ms": {"type": "integer"},
                    "event": {"type": "object"}
                }
            },
            "HistoryPage": {
                "type": "object",
                "properties": {
                    "session_id": {"type": "string"},
                    "items": {"type": "array"},
                    "cursor": {"type": "integer"},
                    "next_cursor": {"type": "integer"},
                    "total": {"type": "integer"},
                    "from_end": {"type": "boolean"}
                }
            }
        }
    })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    /// Absent or null for JSON-RPC notifications (`initialized`, etc.).
    #[serde(default)]
    pub id: serde_json::Value,
    pub method: String,
    #[serde(default)]
    pub params: serde_json::Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct JsonRpcError {
    pub code: i64,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    pub id: serde_json::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct JsonRpcNotification {
    pub jsonrpc: String,
    pub method: String,
    #[serde(default)]
    pub params: serde_json::Value,
}

impl JsonRpcRequest {
    pub fn new(id: u64, method: &str, params: impl Serialize) -> Result<Self, String> {
        Ok(Self {
            jsonrpc: JSONRPC_VERSION.to_string(),
            id: serde_json::Value::from(id),
            method: method.to_string(),
            params: serde_json::to_value(params).map_err(|error| error.to_string())?,
        })
    }
}

impl JsonRpcResponse {
    pub fn success(id: serde_json::Value, result: impl Serialize) -> Result<Self, String> {
        Ok(Self {
            jsonrpc: JSONRPC_VERSION.to_string(),
            id,
            result: Some(serde_json::to_value(result).map_err(|error| error.to_string())?),
            error: None,
        })
    }

    pub fn error(id: serde_json::Value, code: i64, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_string(),
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message: message.into(),
                data: None,
            }),
        }
    }
}

impl JsonRpcNotification {
    pub fn new(method: &str, params: impl Serialize) -> Result<Self, String> {
        Ok(Self {
            jsonrpc: JSONRPC_VERSION.to_string(),
            method: method.to_string(),
            params: serde_json::to_value(params).map_err(|error| error.to_string())?,
        })
    }
}

/// Classify transport-level dispatch failures into JSON-RPC error codes.
pub fn rpc_error_code(message: &str) -> i64 {
    if message.to_ascii_lowercase().contains("overloaded") {
        RPC_OVERLOADED
    } else if message.starts_with("invalid ") || message.starts_with("unknown host request") {
        RPC_INVALID_PARAMS
    } else if message.contains("session") || message.contains("write-leased") {
        RPC_SESSION_ERROR
    } else {
        RPC_INTERNAL_ERROR
    }
}

/// Convert a worker-thread event into a wire event. Returns `None` for
/// daemon-level notifications that are not scoped to a session event stream.
pub fn event_from_worker(event: &WorkerEvent) -> Option<SessionEvent> {
    match event {
        WorkerEvent::Agent { event, .. } => Some(SessionEvent::Agent {
            event: event.clone(),
        }),
        WorkerEvent::Done { result, .. } => match result {
            Ok(outcome) => Some(SessionEvent::TurnFinished {
                status: if outcome.cancelled {
                    "cancelled".to_string()
                } else {
                    "completed".to_string()
                },
                outcome: Some(outcome.clone()),
                error: None,
            }),
            Err(error) => Some(SessionEvent::TurnFinished {
                status: "error".to_string(),
                outcome: None,
                error: Some(error.clone()),
            }),
        },
        WorkerEvent::UserCell { cell, .. } => Some(SessionEvent::UserCell {
            cell: (**cell).clone(),
        }),
        WorkerEvent::UpdateAvailable { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_events_and_attach_messages_roundtrip_json() {
        let envelope = EventEnvelope {
            seq: 7,
            session_id: "s1".to_string(),
            timestamp_ms: 123,
            event: SessionEvent::Agent {
                event: AgentEvent::Notice {
                    message: "hello".to_string(),
                },
            },
        };
        let json = serde_json::to_string(&envelope).unwrap();
        assert!(json.contains("\"type\":\"agent\""));
        assert!(json.contains("\"message\":\"hello\""));
        let back: EventEnvelope = serde_json::from_str(&json).unwrap();
        assert_eq!(back.seq, 7);
        assert_eq!(back.session_id, "s1");
        assert!(matches!(
            back.event,
            SessionEvent::Agent {
                event: AgentEvent::Notice { message }
            } if message == "hello"
        ));

        let request: AttachRequest = serde_json::from_str(r#"{"session_id":"s1"}"#).unwrap();
        assert_eq!(request.session_id, "s1");
        assert_eq!(request.cursor, None);
        let request_json = serde_json::to_string(&AttachRequest {
            session_id: "s1".to_string(),
            cursor: Some(9),
            writer: true,
        })
        .unwrap();
        assert!(request_json.contains("\"cursor\":9"));

        let snapshot = SessionSnapshot {
            session_id: "s1".to_string(),
            title: "demo".to_string(),
            cwd: "/tmp".to_string(),
            tool: "auto".to_string(),
            model: None,
            effort: None,
            name: None,
            role: None,
            context_window_override: None,
            archived: false,
            tools: Vec::new(),
            running: false,
            jobs_running: Vec::new(),
            peer_alerts: Vec::new(),
            history: None,
        };
        let response = AttachResponse {
            session_id: "s1".to_string(),
            snapshot,
            cursor: 3,
            replayed: vec![envelope],
            truncated: false,
            writer: true,
            writer_client: Some("c1".to_string()),
        };
        let json = serde_json::to_string(&response).unwrap();
        let back: AttachResponse = serde_json::from_str(&json).unwrap();
        assert_eq!(back.cursor, 3);
        assert_eq!(back.replayed.len(), 1);
        assert!(!back.truncated);
    }

    #[test]
    fn worker_events_map_to_wire_events() {
        let worker = WorkerEvent::Agent {
            session_id: "s1".to_string(),
            event: AgentEvent::TextDelta {
                delta: "hi".to_string(),
            },
        };
        assert!(matches!(
            event_from_worker(&worker),
            Some(SessionEvent::Agent {
                event: AgentEvent::TextDelta { delta }
            }) if delta == "hi"
        ));
        assert!(
            event_from_worker(&WorkerEvent::UpdateAvailable {
                version: "1.0.0".to_string()
            })
            .is_none()
        );
    }
}

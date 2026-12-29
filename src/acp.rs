//! Lean Agent Client Protocol v1 stdio server backed by the local session
//! daemon. ACP is a thin adapter: control commands go through the daemon
//! client, and each prompt opens its own connection so live `session/update`
//! events can be forwarded while other ACP requests continue on the control
//! connection. This also means a TUI (or desktop client) attached to the same
//! daemon sees the same live session.
use crate::app::host::{HostRequest, HostResponse};
use crate::app::protocol::{AttachRequest, JsonRpcError, SessionEvent, SessionSnapshot};
use crate::core::agent::AgentEvent;
use crate::host::{Config, Home, SessionMeta};
use crate::server::client::Client;
use anyhow::Result;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const PAGE: usize = 50;
const EVENT_WAIT: Duration = Duration::from_millis(500);

#[derive(Clone)]
pub struct AcpDefaults {
    pub tool: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub name: Option<String>,
    pub role: Option<String>,
    pub extra_dirs: Vec<PathBuf>,
}

enum Event {
    Input(Option<Value>),
    Done {
        id: Value,
        reply: Result<Value, (i64, String)>,
        session_id: String,
    },
}

#[derive(Clone)]
struct Output {
    stdout: Arc<Mutex<std::io::Stdout>>,
}

impl Output {
    fn send(&self, message: &Value) {
        if let Ok(mut stdout) = self.stdout.lock() {
            if let Ok(line) = serde_json::to_string(message) {
                let _ = stdout.write_all(line.as_bytes());
                let _ = stdout.write_all(b"\n");
                let _ = stdout.flush();
            }
        }
    }

    fn reply(&self, id: &Value, result: Result<Value, (i64, String)>) {
        match result {
            Ok(result) => self.send(&json!({"jsonrpc":"2.0","id":id,"result":result})),
            Err((code, message)) => self.send(&json!({
                "jsonrpc":"2.0","id":id,
                "error":{"code":code,"message":message}
            })),
        }
    }

    fn update(&self, session_id: &str, update: Value) {
        self.send(&json!({
            "jsonrpc":"2.0",
            "method":"session/update",
            "params":{"sessionId":session_id,"update":update}
        }));
    }
}

pub fn serve(home: Home, config: Config, defaults: AcpDefaults) -> Result<()> {
    home.ensure()?;
    let output = Output {
        stdout: Arc::new(Mutex::new(std::io::stdout())),
    };
    let mut control = Client::connect_or_spawn_with_dirs(&home, &defaults.extra_dirs)
        .map_err(anyhow::Error::msg)?;
    let (tx, rx) = channel::<Event>();
    let input_tx = tx.clone();
    thread::spawn(move || {
        let stdin = std::io::stdin();
        let mut reader = stdin.lock();
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => {
                    let _ = input_tx.send(Event::Input(None));
                    break;
                }
                Ok(_) => {
                    let value = serde_json::from_str::<Value>(line.trim());
                    let _ = input_tx.send(Event::Input(value.ok()));
                }
            }
        }
    });

    let mut sessions: HashMap<String, SessionSnapshot> = HashMap::new();
    let mut busy: HashSet<String> = HashSet::new();
    let mut initialized = false;

    for event in rx {
        match event {
            Event::Input(None) => {
                for session_id in &busy {
                    let _ = control.request(HostRequest::CancelTurn {
                        session_id: session_id.clone(),
                    });
                }
                break;
            }
            Event::Input(Some(message)) => {
                let id = message.get("id").cloned();
                let method = message.get("method").and_then(Value::as_str).unwrap_or("");
                let params = message.get("params").cloned().unwrap_or(Value::Null);
                if id.is_none() {
                    if method == "session/cancel" {
                        if let Some(session_id) = params.get("sessionId").and_then(Value::as_str) {
                            let _ = control.request(HostRequest::CancelTurn {
                                session_id: session_id.to_string(),
                            });
                        }
                    }
                    continue;
                }
                let id = id.unwrap_or(Value::Null);
                if method == "initialize" {
                    if initialized
                        || params
                            .get("protocolVersion")
                            .and_then(Value::as_u64)
                            .unwrap_or(0)
                            == 0
                    {
                        output.reply(&id, Err((-32600, "Invalid request".to_string())));
                        continue;
                    }
                    initialized = true;
                    output.reply(
                        &id,
                        Ok(json!({
                            "protocolVersion": 1,
                            "agentInfo": {"name": "dot-code", "version": env!("CARGO_PKG_VERSION")},
                            "authMethods": [],
                            "agentCapabilities": {
                                "loadSession": true,
                                "promptCapabilities": {
                                    "image": false,
                                    "embeddedContext": true,
                                    "audio": false
                                },
                                "mcpCapabilities": {"http": false, "sse": false},
                                "sessionCapabilities": {
                                    "list": {},
                                    "resume": {},
                                    "close": {},
                                    "title": {},
                                    "delete": {}
                                }
                            }
                        })),
                    );
                    continue;
                }
                if !initialized {
                    output.reply(&id, Err((-32600, "Not initialized".to_string())));
                    continue;
                }
                match method {
                    "auth/status" => {
                        output.reply(&id, Ok(json!({"state":"authenticated"})));
                    }
                    "session/new" => match handle_new(&mut control, &config, &defaults, &params) {
                        Ok((session_id, snapshot, config_options)) => {
                            sessions.insert(session_id.clone(), snapshot);
                            output.reply(
                                &id,
                                Ok(json!({
                                    "sessionId": session_id,
                                    "configOptions": config_options
                                })),
                            );
                        }
                        Err(error) => output.reply(&id, Err(error)),
                    },
                    "session/load" | "session/resume" => {
                        let Some(session_id) = params
                            .get("sessionId")
                            .and_then(Value::as_str)
                            .map(ToString::to_string)
                        else {
                            output.reply(&id, Err((-32602, "Expected sessionId".to_string())));
                            continue;
                        };
                        match host_snapshot(&mut control, &session_id) {
                            Ok(snapshot) => {
                                let options = config_options(&config, &mut control, &snapshot);
                                sessions.insert(session_id.clone(), snapshot);
                                output.reply(&id, Ok(json!({"configOptions": options})));
                            }
                            Err(error) => output.reply(&id, Err((-32002, error))),
                        }
                    }
                    "session/list" => match handle_list(&mut control, &params) {
                        Ok(result) => output.reply(&id, Ok(result)),
                        Err((code, message)) => output.reply(&id, Err((code, message))),
                    },
                    "session/set_title" => match handle_set_title(&mut control, &params) {
                        Ok((title, snapshot)) => {
                            let session_id = snapshot.session_id.clone();
                            sessions.insert(session_id, snapshot);
                            output.reply(&id, Ok(json!({"title":title})));
                        }
                        Err(error) => output.reply(&id, Err(error)),
                    },
                    "session/set_config_option" => {
                        match handle_set_config(&mut control, &config, &mut sessions, &params) {
                            Ok(options) => output.reply(&id, Ok(json!({"configOptions": options}))),
                            Err(error) => output.reply(&id, Err(error)),
                        }
                    }
                    "session/close" => {
                        let Some(session_id) = params
                            .get("sessionId")
                            .and_then(Value::as_str)
                            .map(ToString::to_string)
                        else {
                            output.reply(&id, Err((-32602, "Invalid params".to_string())));
                            continue;
                        };
                        if busy.contains(&session_id) {
                            let _ = control.request(HostRequest::CancelTurn {
                                session_id: session_id.clone(),
                            });
                        }
                        sessions.remove(&session_id);
                        let _ = control.request(HostRequest::Detach {
                            session_id: session_id.clone(),
                        });
                        output.reply(&id, Ok(json!({})));
                    }
                    "session/delete" => {
                        let Some(session_id) = params
                            .get("sessionId")
                            .and_then(Value::as_str)
                            .map(ToString::to_string)
                        else {
                            output.reply(&id, Err((-32602, "Invalid params".to_string())));
                            continue;
                        };
                        if busy.contains(&session_id) {
                            output.reply(&id, Err((1001, "Session busy".to_string())));
                            continue;
                        }
                        sessions.remove(&session_id);
                        let _ = control.request(HostRequest::Detach {
                            session_id: session_id.clone(),
                        });
                        match control.request(HostRequest::RemoveSession {
                            session_id: session_id.clone(),
                        }) {
                            Ok(_) => output.reply(&id, Ok(json!({}))),
                            Err(error) => output.reply(&id, Err((-32603, error.message))),
                        }
                    }
                    "session/prompt" => {
                        let Some(session_id) = params
                            .get("sessionId")
                            .and_then(Value::as_str)
                            .map(ToString::to_string)
                        else {
                            output.reply(&id, Err((-32602, "Invalid params".to_string())));
                            continue;
                        };
                        if busy.contains(&session_id) {
                            output.reply(&id, Err((1001, "Session busy".to_string())));
                            continue;
                        }
                        if !sessions.contains_key(&session_id) {
                            output.reply(&id, Err((-32002, "Session not found".to_string())));
                            continue;
                        }
                        let text = prompt_text(&params);
                        if text.trim().is_empty() {
                            output.reply(
                                &id,
                                Err((-32602, "Prompt has no usable content".to_string())),
                            );
                            continue;
                        }
                        busy.insert(session_id.clone());
                        let tx = tx.clone();
                        let output_for_thread = output.clone();
                        let home = home.clone();
                        let extra_dirs = defaults.extra_dirs.clone();
                        let sid = session_id.clone();
                        thread::spawn(move || {
                            let reply =
                                run_prompt(&home, &extra_dirs, &sid, &text, &output_for_thread);
                            let _ = tx.send(Event::Done {
                                id,
                                reply,
                                session_id: sid,
                            });
                        });
                    }
                    _ => output.reply(&id, Err((-32601, "Method not found".to_string()))),
                }
            }
            Event::Done {
                id,
                reply,
                session_id,
            } => {
                busy.remove(&session_id);
                output.reply(&id, reply);
            }
        }
    }
    Ok(())
}

fn prompt_text(params: &Value) -> String {
    let mut parts = Vec::new();
    if let Some(blocks) = params.get("prompt").and_then(Value::as_array) {
        for block in blocks {
            match block.get("type").and_then(Value::as_str).unwrap_or("") {
                "text" => {
                    if let Some(text) = block.get("text").and_then(Value::as_str) {
                        parts.push(text.to_string());
                    }
                }
                "resource" => {
                    if let Some(text) = block.pointer("/resource/text").and_then(Value::as_str) {
                        parts.push(text.to_string());
                    }
                }
                "resource_link" => {
                    if let Some(uri) = block.get("uri").and_then(Value::as_str) {
                        parts.push(uri.to_string());
                    }
                }
                _ => {}
            }
        }
    }
    parts.join("\n")
}

/// Run one prompt: attach a dedicated connection to the session, submit the
/// turn, forward agent events as ACP updates until this turn's `TurnFinished`.
fn run_prompt(
    home: &Home,
    extra_dirs: &[PathBuf],
    session_id: &str,
    text: &str,
    output: &Output,
) -> Result<Value, (i64, String)> {
    let mut client =
        Client::connect_or_spawn_with_dirs(home, extra_dirs).map_err(|error| (-32603, error))?;
    client
        .attach(AttachRequest {
            session_id: session_id.to_string(),
            cursor: None,
            writer: true,
        })
        .map_err(|error| (-32603, error.message))?;
    let submitted = client
        .request(HostRequest::SubmitTurn {
            session_id: session_id.to_string(),
            text: text.to_string(),
            images: Vec::new(),
            steers: Vec::new(),
        })
        .map_err(|error| (-32603, error.message))?;
    let mut ahead = match submitted {
        HostResponse::TurnSubmitted { ahead } => ahead,
        other => {
            return Err((-32603, format!("unexpected submit response: {other:?}")));
        }
    };
    loop {
        match client.next_event_for(session_id, Some(EVENT_WAIT)) {
            Ok(Some(envelope)) => match envelope.event {
                SessionEvent::Agent { event } => {
                    acp_update(output, session_id, event);
                }
                SessionEvent::TurnFinished {
                    status,
                    outcome,
                    error,
                } => {
                    if ahead > 0 {
                        ahead -= 1;
                        continue;
                    }
                    let _ = client.detach(session_id);
                    if let Some(error) = error {
                        return Err((-32603, error));
                    }
                    let cancelled = outcome.as_ref().is_some_and(|outcome| outcome.cancelled)
                        || status == "cancelled";
                    return Ok(json!({
                        "stopReason": if cancelled { "cancelled" } else { "end_turn" }
                    }));
                }
                _ => {}
            },
            Ok(None) => continue,
            Err(error) => {
                let _ = client.detach(session_id);
                return Err((-32603, error));
            }
        }
    }
}

fn handle_new(
    control: &mut Client,
    config: &Config,
    defaults: &AcpDefaults,
    params: &Value,
) -> Result<(String, SessionSnapshot, Value), (i64, String)> {
    let cwd = params
        .get("cwd")
        .and_then(Value::as_str)
        .ok_or_else(|| (-32602, "Expected absolute cwd".to_string()))?;
    let cwd_path = Path::new(cwd);
    if !cwd_path.is_absolute() {
        return Err((-32602, "Expected absolute cwd".to_string()));
    }
    let tool = defaults
        .tool
        .clone()
        .or_else(|| config.tool.clone())
        .unwrap_or_else(|| "auto".to_string());
    let effort = defaults
        .effort
        .clone()
        .or_else(|| config.reasoning_effort.clone());
    let response = control
        .request(HostRequest::OpenOrCreateSession {
            cwd: cwd.to_string(),
            title: None,
            tool: Some(tool),
            model: defaults.model.clone(),
            effort,
            name: defaults.name.clone(),
            role: defaults.role.clone(),
        })
        .map_err(|error| (-32603, error.message))?;
    let HostResponse::Snapshot { snapshot } = response else {
        return Err((-32603, format!("unexpected create response: {response:?}")));
    };
    let options = config_options(config, control, &snapshot);
    let id = snapshot.session_id.clone();
    Ok((id, snapshot, options))
}

/// Fetch a session snapshot, hosting it on the daemon if it is only on disk.
fn host_snapshot(control: &mut Client, session_id: &str) -> Result<SessionSnapshot, String> {
    let opened = control
        .request(HostRequest::OpenSession {
            session_id: session_id.to_string(),
        })
        .map_err(|error| error.message)?;
    match opened {
        HostResponse::Snapshot { snapshot } => Ok(snapshot),
        other => Err(format!("unexpected open response: {other:?}")),
    }
}

fn handle_list(control: &mut Client, params: &Value) -> Result<Value, (i64, String)> {
    let cwd_filter = params.get("cwd").and_then(Value::as_str);
    let response = control
        .request(HostRequest::ListSessions)
        .map_err(|error| (-32603, error.message))?;
    let HostResponse::Sessions { sessions } = response else {
        return Err((-32603, format!("unexpected list response: {response:?}")));
    };
    let filtered: Vec<SessionMeta> = sessions
        .into_iter()
        .filter(|meta| {
            cwd_filter.is_none_or(|filter| {
                Path::new(filter)
                    .canonicalize()
                    .ok()
                    .map(|path| path.to_string_lossy() == meta.cwd)
                    .unwrap_or(filter == meta.cwd)
            })
        })
        .collect();
    let start = params
        .get("cursor")
        .and_then(Value::as_str)
        .and_then(|cursor| filtered.iter().position(|meta| meta.id == cursor))
        .map(|index| index + 1)
        .unwrap_or(0);
    let mut rows = Vec::new();
    for meta in filtered.iter().skip(start).take(PAGE) {
        let mut row = json!({"sessionId": meta.id, "cwd": meta.cwd});
        if !meta.title.is_empty() {
            row["title"] = json!(meta.title.chars().take(256).collect::<String>());
        }
        if let Some(time) =
            chrono::DateTime::from_timestamp_millis(meta.updated_at_ms.min(i64::MAX as u64) as i64)
        {
            row["updatedAt"] = json!(time.to_rfc3339());
        }
        rows.push(row);
    }
    let mut page = json!({"sessions": rows});
    if start + PAGE < filtered.len() {
        page["nextCursor"] = json!(filtered[start + PAGE - 1].id);
    }
    Ok(page)
}

fn handle_set_title(
    control: &mut Client,
    params: &Value,
) -> Result<(String, SessionSnapshot), (i64, String)> {
    let session_id = params
        .get("sessionId")
        .and_then(Value::as_str)
        .ok_or_else(|| (-32602, "Expected sessionId".to_string()))?;
    let title = params
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|title| {
            !title.is_empty()
                && title.chars().count() <= 256
                && !title.chars().any(char::is_control)
        })
        .ok_or_else(|| (-32602, "Invalid title".to_string()))?
        .to_string();
    let response = control
        .request(HostRequest::Rename {
            session_id: session_id.to_string(),
            title: title.clone(),
        })
        .map_err(|error| {
            if error.message.contains("session") {
                (-32002, error.message)
            } else {
                (-32603, error.message)
            }
        })?;
    let HostResponse::Snapshot { snapshot } = response else {
        return Err((-32603, format!("unexpected rename response: {response:?}")));
    };
    Ok((title, snapshot))
}

fn list_model_ids(control: &mut Client) -> Vec<String> {
    match control.request(HostRequest::ListModels) {
        Ok(HostResponse::Models { models }) => models.into_iter().map(|model| model.id).collect(),
        _ => Vec::new(),
    }
}

fn config_options(config: &Config, control: &mut Client, snapshot: &SessionSnapshot) -> Value {
    let model = snapshot
        .model
        .clone()
        .or_else(|| config.default_model.clone())
        .unwrap_or_default();
    let effort = snapshot
        .effort
        .clone()
        .or_else(|| config.reasoning_effort.clone())
        .unwrap_or_else(|| "auto".to_string());
    let models = list_model_ids(control);
    let mut model_values = models;
    if !model.is_empty() && !model_values.contains(&model) {
        model_values.push(model.clone());
    }
    let model_options: Vec<Value> = model_values
        .iter()
        .map(|value| json!({"value": value, "name": value}))
        .collect();
    let efforts = ["auto", "low", "medium", "high", "xhigh", "max"];
    let effort_options: Vec<Value> = efforts
        .iter()
        .map(|value| json!({"value": value, "name": value}))
        .collect();
    json!([
        {
            "id":"model", "name":"Model", "category":"model", "type":"select",
            "currentValue": model, "options": model_options
        },
        {
            "id":"effort", "name":"Reasoning effort", "category":"thought_level", "type":"select",
            "currentValue": effort, "options": effort_options
        }
    ])
}

fn handle_set_config(
    control: &mut Client,
    config: &Config,
    sessions: &mut HashMap<String, SessionSnapshot>,
    params: &Value,
) -> Result<Value, (i64, String)> {
    let session_id = params
        .get("sessionId")
        .and_then(Value::as_str)
        .ok_or_else(|| (-32602, "Expected sessionId".to_string()))?;
    let config_id = params
        .get("configId")
        .and_then(Value::as_str)
        .ok_or_else(|| (-32602, "Expected configId".to_string()))?;
    let value = match params.get("value") {
        Some(Value::String(value)) => value.clone(),
        Some(Value::Object(object)) => object
            .get("value")
            .and_then(Value::as_str)
            .map(ToString::to_string)
            .ok_or_else(|| (-32602, "Expected select value".to_string()))?,
        _ => return Err((-32602, "Expected config value".to_string())),
    };
    let current = sessions.get(session_id).cloned();
    let response = match config_id {
        "model" => {
            let models = list_model_ids(control);
            let current_model = current.as_ref().and_then(|snapshot| snapshot.model.clone());
            if !models.iter().any(|model| model == &value)
                && current_model.as_deref() != Some(value.as_str())
            {
                return Err((-32602, format!("Unknown model {value}")));
            }
            control.request(HostRequest::SetModel {
                session_id: session_id.to_string(),
                model: Some(value),
            })
        }
        "effort" => {
            let allowed = ["auto", "low", "medium", "high", "xhigh", "max", "ultra"];
            if !allowed.contains(&value.as_str()) {
                return Err((-32602, format!("Unsupported effort {value}")));
            }
            let effort = if value == "auto" { None } else { Some(value) };
            control.request(HostRequest::SetEffort {
                session_id: session_id.to_string(),
                effort,
            })
        }
        _ => return Err((-32602, format!("Unknown config option {config_id}"))),
    };
    let response = response.map_err(|error| {
        if error.message.contains("session") {
            (-32002, error.message)
        } else {
            (-32602, error.message)
        }
    })?;
    let HostResponse::Snapshot { snapshot } = response else {
        return Err((-32603, format!("unexpected config response: {response:?}")));
    };
    let options = config_options(config, control, &snapshot);
    sessions.insert(session_id.to_string(), snapshot);
    Ok(options)
}

fn acp_update(output: &Output, session_id: &str, event: AgentEvent) {
    match event {
        AgentEvent::TextDelta { delta } => output.update(
            session_id,
            json!({
                "sessionUpdate":"agent_message_chunk",
                "content":{"type":"text","text":delta}
            }),
        ),
        AgentEvent::ReasoningDelta { delta } => output.update(
            session_id,
            json!({
                "sessionUpdate":"agent_thought_chunk",
                "content":{"type":"text","text":delta}
            }),
        ),
        AgentEvent::ToolStarted {
            call_id,
            tool,
            action,
            description,
            ..
        } => {
            let title = if description.trim().is_empty() {
                format!("{tool} · {action}")
            } else {
                format!("{tool} · {description}")
            };
            output.update(
                session_id,
                json!({
                    "sessionUpdate":"tool_call",
                    "toolCallId":call_id,
                    "title":title.chars().take(200).collect::<String>(),
                    "kind":"execute",
                    "status":"in_progress",
                    "rawInput":{"tool":tool,"action":action}
                }),
            );
        }
        AgentEvent::ToolFinished {
            call_id,
            tool,
            action,
            status,
            duration_ms,
            output_path,
            output_preview,
            conflict,
            ..
        } => {
            let mut update = json!({
                "sessionUpdate":"tool_call_update",
                "toolCallId":call_id,
                "status": if status == 0 { "completed" } else { "failed" },
                "content":[{
                    "type":"content",
                    "content":{"type":"text","text":output_preview}
                }],
                "rawOutput":{
                    "tool":tool,"action":action,"exitCode":status,
                    "durationMs":duration_ms,"outputPath":output_path,"conflict":conflict
                }
            });
            if let Some(path) = Some(&output_path).filter(|path| !path.is_empty()) {
                update["locations"] = json!([{"path": path}]);
            }
            output.update(session_id, update);
        }
        AgentEvent::UsageUpdated {
            context_tokens,
            context_window,
            cost_usd,
            ..
        } => {
            let mut update = json!({
                "sessionUpdate":"usage_update",
                "used":context_tokens,
                "size":context_window.unwrap_or(context_tokens.max(1))
            });
            if let Some(cost) = cost_usd {
                update["cost"] = json!({"amount": cost, "currency": "USD"});
            }
            output.update(session_id, update);
        }
        AgentEvent::Notice { message } => {
            output.update(
                session_id,
                json!({
                    "sessionUpdate":"agent_message_chunk",
                    "content":{"type":"text","text":format!("\n[{message}]\n")}
                }),
            );
        }
        // Conflict guidance is model-facing tool output; the UI only shows the
        // tool call's conflict status.
        AgentEvent::PeerConflict { .. } => {}
        AgentEvent::ContextEdited {
            accepted, error, ..
        } => {
            if !accepted {
                output.update(
                    session_id,
                    json!({
                        "sessionUpdate":"agent_message_chunk",
                        "content":{"type":"text","text":format!(
                            "\n[context] {}\n",
                            error.unwrap_or_else(|| "External edit ignored".to_string())
                        )}
                    }),
                );
            }
        }
        AgentEvent::Error { message } => {
            output.update(
                session_id,
                json!({
                    "sessionUpdate":"agent_message_chunk",
                    "content":{"type":"text","text":format!("\n[error] {message}\n")}
                }),
            );
        }
        AgentEvent::EffortChanged { effort } => output.update(
            session_id,
            json!({
                "sessionUpdate":"agent_message_chunk",
                "content":{"type":"text","text":format!(
                    "\n[harness] next request reasoning effort: {}\n",
                    effort.unwrap_or_else(|| "auto".to_string())
                )}
            }),
        ),
        AgentEvent::TurnStarted { .. }
        | AgentEvent::UserMessage { .. }
        | AgentEvent::Steer { .. }
        | AgentEvent::Queued { .. }
        | AgentEvent::AssistantMessage { .. }
        | AgentEvent::TurnFinished { .. } => {}
    }
}

// Silence unused import warnings in minimal builds.
#[allow(dead_code)]
fn _unused(_: JsonRpcError) {}

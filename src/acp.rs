//! Lean Agent Client Protocol v1 stdio server.
use crate::core::agent::{AgentEvent, TurnOutcome};
use crate::core::cancel::CancelToken;
use crate::core::code_mode::CodeModeRuntime;
use crate::host::{Config, Home, Session, SessionMeta};
use crate::peering::PeerSession;
use anyhow::Result;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::thread;

const PAGE: usize = 50;

#[derive(Clone)]
pub struct AcpDefaults {
    pub tool: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub name: Option<String>,
    pub role: Option<String>,
    pub extra_dirs: Vec<PathBuf>,
}

struct Entry {
    session: Session,
    runtime: CodeModeRuntime,
    peer: PeerSession,
}

enum Event {
    Input(Option<Value>),
    Done {
        id: Value,
        reply: Result<Value, (i64, String)>,
        session_id: String,
        entry: Option<Entry>,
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

    let mut sessions: HashMap<String, Entry> = HashMap::new();
    let mut busy: HashMap<String, CancelToken> = HashMap::new();
    let mut pending_close: HashSet<String> = HashSet::new();
    let mut initialized = false;

    for event in rx {
        match event {
            Event::Input(None) => {
                for cancel in busy.values() {
                    cancel.cancel();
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
                            if let Some(cancel) = busy.get(session_id) {
                                cancel.cancel();
                            }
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
                    "session/new" => match handle_new(&home, &config, &defaults, &params) {
                        Ok((session_id, entry, config_options)) => {
                            sessions.insert(session_id.clone(), entry);
                            output.reply(
                                &id,
                                Ok(json!({"sessionId":session_id,"configOptions":config_options})),
                            );
                        }
                        Err((code, message)) => output.reply(&id, Err((code, message))),
                    },
                    "session/load" | "session/resume" => {
                        match handle_load(&home, &config, &defaults, &params) {
                            Ok((session_id, entry, config_options)) => {
                                sessions.insert(session_id.clone(), entry);
                                output.reply(&id, Ok(json!({"configOptions":config_options})));
                            }
                            Err((code, message)) => output.reply(&id, Err((code, message))),
                        }
                    }
                    "session/list" => {
                        let result = handle_list(&home, &params);
                        output.reply(&id, Ok(result));
                    }
                    "session/set_title" => match handle_set_title(&home, &mut sessions, &params) {
                        Ok(title) => output.reply(&id, Ok(json!({"title":title}))),
                        Err(error) => output.reply(&id, Err(error)),
                    },
                    "session/set_config_option" => {
                        match handle_set_config(&home, &config, &mut sessions, &params) {
                            Ok(options) => output.reply(&id, Ok(json!({"configOptions": options}))),
                            Err(error) => output.reply(&id, Err(error)),
                        }
                    }
                    "session/close" => {
                        if let Some(session_id) = params.get("sessionId").and_then(Value::as_str) {
                            if let Some(cancel) = busy.get(session_id) {
                                cancel.cancel();
                                pending_close.insert(session_id.to_string());
                                output.reply(&id, Ok(json!({})));
                            } else if sessions.remove(session_id).is_some() {
                                output.reply(&id, Ok(json!({})));
                            } else {
                                output.reply(&id, Ok(json!({})));
                            }
                        } else {
                            output.reply(&id, Err((-32602, "Invalid params".to_string())));
                        }
                    }
                    "session/delete" => {
                        if let Some(session_id) = params.get("sessionId").and_then(Value::as_str) {
                            if busy.contains_key(session_id) {
                                output.reply(&id, Err((1001, "Session busy".to_string())));
                            } else {
                                sessions.remove(session_id);
                                match Session::remove(&home, session_id) {
                                    Ok(()) => output.reply(&id, Ok(json!({}))),
                                    Err(error) => {
                                        output.reply(&id, Err((-32603, error.to_string())))
                                    }
                                }
                            }
                        } else {
                            output.reply(&id, Err((-32602, "Invalid params".to_string())));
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
                        if busy.contains_key(&session_id) {
                            output.reply(&id, Err((1001, "Session busy".to_string())));
                            continue;
                        }
                        let Some(entry) = sessions.remove(&session_id) else {
                            output.reply(&id, Err((-32002, "Session not found".to_string())));
                            continue;
                        };
                        let text = prompt_text(&params);
                        if text.trim().is_empty() {
                            sessions.insert(session_id.clone(), entry);
                            output.reply(
                                &id,
                                Err((-32602, "Prompt has no usable content".to_string())),
                            );
                            continue;
                        }
                        let cancel = CancelToken::new();
                        busy.insert(session_id.clone(), cancel.clone());
                        let tx = tx.clone();
                        let output_for_thread = output.clone();
                        let home = home.clone();
                        let config = config.clone();
                        let sid = session_id.clone();
                        thread::spawn(move || {
                            let Entry {
                                mut session,
                                mut runtime,
                                mut peer,
                            } = entry;
                            let model_override = session.meta.model.clone();
                            let mut emit = |event: AgentEvent| {
                                acp_update(&output_for_thread, &sid, event);
                            };
                            let result = session.run_turn(
                                &home,
                                &mut runtime,
                                Some(&mut peer),
                                &config,
                                model_override.as_deref(),
                                &text,
                                &[],
                                &cancel,
                                None,
                                None,
                                &mut emit,
                            );
                            let reply = match result {
                                Ok(outcome) => Ok(json!({
                                    "stopReason": if outcome.cancelled { "cancelled" } else { "end_turn" }
                                })),
                                Err(error) => Err((-32603, error)),
                            };
                            let _ = tx.send(Event::Done {
                                id,
                                reply,
                                session_id: sid,
                                entry: Some(Entry {
                                    session,
                                    runtime,
                                    peer,
                                }),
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
                entry,
            } => {
                busy.remove(&session_id);
                if let Some(entry) = entry {
                    if pending_close.remove(&session_id) {
                        drop(entry);
                    } else {
                        sessions.insert(session_id.clone(), entry);
                    }
                }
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

fn handle_new(
    home: &Home,
    config: &Config,
    defaults: &AcpDefaults,
    params: &Value,
) -> Result<(String, Entry, Value), (i64, String)> {
    let cwd = params
        .get("cwd")
        .and_then(Value::as_str)
        .ok_or_else(|| (-32602, "Expected absolute cwd".to_string()))?;
    let cwd = Path::new(cwd);
    if !cwd.is_absolute() {
        return Err((-32602, "Expected absolute cwd".to_string()));
    }
    let tool = defaults
        .tool
        .as_deref()
        .or(config.tool.as_deref())
        .unwrap_or("auto");
    let mut session = Session::create(home, cwd, None, Some(tool), defaults.model.as_deref())
        .map_err(|error| (-32603, error.to_string()))?;
    if defaults.name.is_some() || defaults.role.is_some() {
        session
            .set_identity(defaults.name.as_deref(), defaults.role.as_deref())
            .map_err(|error| (-32603, error.to_string()))?;
    }
    let effort = defaults
        .effort
        .as_deref()
        .or(config.reasoning_effort.as_deref());
    if effort.is_some() {
        session
            .set_reasoning_effort(effort)
            .map_err(|error| (-32603, error.to_string()))?;
    }
    let runtime = session
        .runtime(&defaults.extra_dirs)
        .map_err(|error| (-32603, error.to_string()))?;
    let peer = session
        .open_peer(home)
        .map_err(|error| (-32603, error.to_string()))?;
    let options = config_options(config, &session.meta);
    let id = session.meta.id.clone();
    Ok((
        id,
        Entry {
            session,
            runtime,
            peer,
        },
        options,
    ))
}

fn handle_load(
    home: &Home,
    config: &Config,
    defaults: &AcpDefaults,
    params: &Value,
) -> Result<(String, Entry, Value), (i64, String)> {
    let session_id = params
        .get("sessionId")
        .and_then(Value::as_str)
        .ok_or_else(|| (-32602, "Expected sessionId".to_string()))?;
    let session = Session::open(home, session_id).map_err(|error| (-32002, error.to_string()))?;
    let runtime = session
        .runtime(&defaults.extra_dirs)
        .map_err(|error| (-32603, error.to_string()))?;
    let peer = session
        .open_peer(home)
        .map_err(|error| (-32603, error.to_string()))?;
    let options = config_options(config, &session.meta);
    let id = session.meta.id.clone();
    Ok((
        id,
        Entry {
            session,
            runtime,
            peer,
        },
        options,
    ))
}

fn handle_list(home: &Home, params: &Value) -> Value {
    let cwd_filter = params.get("cwd").and_then(Value::as_str);
    let sessions = Session::list(home).unwrap_or_default();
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
    page
}

fn handle_set_title(
    home: &Home,
    sessions: &mut HashMap<String, Entry>,
    params: &Value,
) -> Result<String, (i64, String)> {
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
    if let Some(entry) = sessions.get_mut(session_id) {
        entry
            .session
            .set_title(&title)
            .map_err(|error| (-32603, error.to_string()))?;
    } else {
        let mut session =
            Session::open(home, session_id).map_err(|error| (-32002, error.to_string()))?;
        session
            .set_title(&title)
            .map_err(|error| (-32603, error.to_string()))?;
    }
    Ok(title)
}

fn config_options(config: &Config, meta: &SessionMeta) -> Value {
    let model = meta
        .model
        .clone()
        .or_else(|| config.default_model.clone())
        .unwrap_or_default();
    let effort = meta
        .reasoning_effort
        .clone()
        .or_else(|| config.reasoning_effort.clone())
        .unwrap_or_else(|| "auto".to_string());
    let models = crate::host::provider::list_models(config)
        .map(|models| models.into_iter().map(|model| model.id).collect::<Vec<_>>())
        .unwrap_or_default();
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
    home: &Home,
    config: &Config,
    sessions: &mut HashMap<String, Entry>,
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
    let apply = |session: &mut Session| -> Result<(), String> {
        match config_id {
            "model" => {
                let models = crate::host::provider::list_models(config)?;
                if !models.iter().any(|model| model.id == value)
                    && session.meta.model.as_deref() != Some(&value)
                {
                    return Err(format!("Unknown model {value}"));
                }
                session
                    .set_model(Some(&value))
                    .map_err(|error| error.to_string())
            }
            "effort" => {
                let allowed = ["auto", "low", "medium", "high", "xhigh", "max", "ultra"];
                if !allowed.contains(&value.as_str()) {
                    return Err(format!("Unsupported effort {value}"));
                }
                let effort = if value == "auto" {
                    None
                } else {
                    Some(value.as_str())
                };
                session
                    .set_reasoning_effort(effort)
                    .map_err(|error| error.to_string())
            }
            _ => Err(format!("Unknown config option {config_id}")),
        }
    };
    let meta = if let Some(entry) = sessions.get_mut(session_id) {
        apply(&mut entry.session).map_err(|message| (-32602, message))?;
        entry.session.meta.clone()
    } else {
        let mut session =
            Session::open(home, session_id).map_err(|error| (-32002, error.to_string()))?;
        apply(&mut session).map_err(|message| (-32602, message))?;
        session.meta.clone()
    };
    Ok(config_options(config, &meta))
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

// Silence an unused import warning in minimal builds.
#[allow(dead_code)]
fn _unused(_: TurnOutcome) {}

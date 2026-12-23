mod common;

use common::{login_local, sse_data, sse_events, FakeServer, Reply};
use dot_code_core::context::ContextFile;
use dot_code_core::progress::REMINDER;
use dot_code_host::{
    ApiLogin, ApprovalAction, ApprovalKind, ApprovalNote, ApprovalOption, ApprovalOutcome,
    ApprovalPolicy, ApprovalRequest, ApprovalResolution, ApprovalRisk, CancelToken, ChangeStatus,
    Checkpoint, Connection, ConnectionDraft, ContextTokenSource, ContextWindowSource, Event, Host,
    HostError, PermissionEffect, Plan, PlanFileAction, PlanFileEstimate, PlanRevision, PlanStatus,
    ProjectScript, ProviderKind, QuestionAnswer, QuestionKind, QuestionOption, QuestionOutcome,
    QuestionPrompt, QuestionRequest, QuestionResponse, ReconnectPhase, ReconnectStage, RunOptions,
    RunOutcome, RunSelection, StoredEvent, TaskItem, TaskList, TaskStatus, TraceOptions,
};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

fn base_options(task: &str, cwd: &Path, selection: RunSelection) -> RunOptions {
    RunOptions {
        task: task.to_string(),
        images: Vec::new(),
        cwd: cwd.to_path_buf(),
        selection,
        fork: false,
        model: None,
        provider: None,
        api_base: None,
        api_key_env: None,
        reasoning_effort: None,
        max_turns: None,
        interactive: false,
        cancel: CancelToken::new(),
        steer: None,
        environment: None,
    }
}

const PNG_BYTES: [u8; 68] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 4, 0,
    0, 0, 181, 28, 12, 2, 0, 0, 0, 11, 73, 68, 65, 84, 120, 218, 99, 100, 96, 0, 0, 0, 6, 0, 2, 48,
    129, 208, 47, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];
const PNG_BASE64: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";
const PNG_DATA_URL: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";

fn write_png(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, PNG_BYTES).unwrap();
    path
}

fn options_with_images(
    task: &str,
    cwd: &Path,
    selection: RunSelection,
    images: Vec<PathBuf>,
) -> RunOptions {
    let mut options = base_options(task, cwd, selection);
    options.images = images;
    options
}

fn function_call_reply(command: &str, call_id: &str) -> String {
    bash_call_reply(json!({"command": command}), call_id)
}

fn bash_call_reply(arguments: Value, call_id: &str) -> String {
    let arguments = arguments.to_string();
    let item = json!({
        "type": "function_call",
        "call_id": call_id,
        "name": "bash",
        "arguments": arguments
    });
    sse_events(&[
        (
            "response.output_item.done",
            json!({"type": "response.output_item.done", "item": item.clone()}),
        ),
        (
            "response.completed",
            json!({
                "type": "response.completed",
                "response": {
                    "output": [item],
                    "usage": {
                        "input_tokens": 12,
                        "output_tokens": 4,
                        "input_tokens_details": {"cached_tokens": 0}
                    }
                }
            }),
        ),
    ])
}

fn function_calls_reply(calls: &[(&str, &str)]) -> String {
    let items: Vec<Value> = calls
        .iter()
        .map(|(command, call_id)| {
            json!({
                "type": "function_call",
                "call_id": call_id,
                "name": "bash",
                "arguments": json!({"command": command}).to_string()
            })
        })
        .collect();
    let mut events: Vec<(&str, Value)> = items
        .iter()
        .map(|item| {
            (
                "response.output_item.done",
                json!({"type": "response.output_item.done", "item": item.clone()}),
            )
        })
        .collect();
    events.push((
        "response.completed",
        json!({
            "type": "response.completed",
            "response": {
                "output": items,
                "usage": {
                    "input_tokens": 12,
                    "output_tokens": 4,
                    "input_tokens_details": {"cached_tokens": 0}
                }
            }
        }),
    ));
    sse_events(&events)
}

fn empty_reply() -> String {
    sse_events(&[(
        "response.completed",
        json!({
            "type": "response.completed",
            "response": {"output": [], "usage": {"input_tokens": 1, "output_tokens": 0}}
        }),
    )])
}

fn text_reply(text: &str) -> String {
    sse_events(&[
        (
            "response.output_text.delta",
            json!({"type": "response.output_text.delta", "delta": text}),
        ),
        (
            "response.completed",
            json!({
                "type": "response.completed",
                "response": {
                    "output": [{
                        "type": "message",
                        "role": "assistant",
                        "content": [{"type": "output_text", "text": text}]
                    }],
                    "usage": {
                        "input_tokens": 20,
                        "output_tokens": 2,
                        "input_tokens_details": {"cached_tokens": 3}
                    }
                }
            }),
        ),
    ])
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn write_context_command(home: &Path, content: &str) -> String {
    let sessions = home.join("sessions");
    format!(
        "f=$(find {} -name context.json -print -quit); printf '%s' {} > \"$f\"",
        shell_quote(&sessions.to_string_lossy()),
        shell_quote(content)
    )
}

#[test]
fn responses_turn_runs_bash_and_persists_full_output() {
    let arguments = json!({"command": "seq 1 20000"}).to_string();
    let item = json!({
        "type": "function_call",
        "call_id": "call_1",
        "name": "bash",
        "arguments": arguments
    });
    let first = sse_events(&[
        (
            "response.output_item.done",
            json!({"type": "response.output_item.done", "item": item.clone()}),
        ),
        (
            "response.completed",
            json!({
                "type": "response.completed",
                "response": {
                    "output": [item],
                    "usage": {
                        "input_tokens": 12,
                        "output_tokens": 4,
                        "input_tokens_details": {"cached_tokens": 0}
                    }
                }
            }),
        ),
    ]);
    let server = FakeServer::start(vec![Reply::sse(first), Reply::sse(text_reply("Finished."))]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    let mut events = Vec::new();
    let outcome = host
        .run(
            base_options("run output test", work.path(), RunSelection::New),
            &mut |event| events.push(event),
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    assert_eq!(outcome.reply, "Finished.");
    assert_eq!(outcome.usage.input_tokens, 32);
    assert_eq!(outcome.usage.output_tokens, 6);
    assert_eq!(outcome.usage.cached_tokens, 3);
    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].method, "POST");
    assert_eq!(requests[0].path, "/v1/responses");
    assert_eq!(
        requests[0].headers.get("authorization").map(String::as_str),
        Some("Bearer offline-test-secret")
    );
    let first_body: Value = serde_json::from_str(&requests[0].body).unwrap();
    assert_eq!(first_body["tools"][0]["name"], "bash");
    assert!(first_body["tools"][0]["parameters"]["properties"]
        .get("description")
        .is_none());
    let second_body: Value = serde_json::from_str(&requests[1].body).unwrap();
    assert!(second_body["input"]
        .to_string()
        .contains("function_call_output"));
    assert!(second_body["input"].to_string().contains("outputs/"));
    assert!(second_body["input"]
        .to_string()
        .contains("[harness] turn 1"));
    let session_dir = home.path().join("sessions").join(&outcome.session_id);
    let context: Value =
        serde_json::from_str(&fs::read_to_string(session_dir.join("context.json")).unwrap())
            .unwrap();
    let tool_output = context["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["type"] == "function_call_output")
        .unwrap()["output"]
        .as_str()
        .unwrap();
    assert!(tool_output.contains("omitted"));
    assert!(tool_output.len() < 50_000);
    let output_file = fs::read_dir(session_dir.join("outputs"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let full_output = fs::read_to_string(output_file).unwrap();
    assert!(full_output.len() > 100_000);
    assert!(full_output.starts_with("1\n"));
    assert!(events.iter().any(
        |stored| matches!(&stored.event, Event::ToolFinished { status, .. } if status == "ok")
    ));
    assert!(events
        .iter()
        .any(|stored| matches!(&stored.event, Event::UsageUpdated { .. })));
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::TurnFinished {
            status,
            elapsed_ms,
            ..
        } if status == "completed" && *elapsed_ms > 0
    )));
    assert!(host.sessions().unwrap()[0].last_elapsed_ms > 0);
}

#[test]
fn model_can_edit_context_file_and_reload_before_next_call() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let edited = r#"{"version":1,"items":[{"type":"message","role":"user","content":[{"type":"input_text","text":"MARKER_FROM_BASH"}]}]}"#;
    let command = write_context_command(home.path(), edited);
    let server = FakeServer::start(vec![
        Reply::sse(function_call_reply(&command, "call_edit")),
        Reply::sse(text_reply("Edited.")),
    ]);
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    let mut events = Vec::new();
    let outcome = host
        .run(
            base_options("edit context", work.path(), RunSelection::New),
            &mut |event| events.push(event),
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    assert!(events
        .iter()
        .any(|stored| matches!(&stored.event, Event::ContextEdited { accepted: true, .. })));
    let requests = server.requests();
    let second: Value = serde_json::from_str(&requests[1].body).unwrap();
    assert!(second["input"].to_string().contains("MARKER_FROM_BASH"));
    assert!(second["input"]
        .to_string()
        .contains("loaded your edited context.json"));
    let session_dir = home.path().join("sessions").join(&outcome.session_id);
    let context: Value =
        serde_json::from_str(&fs::read_to_string(session_dir.join("context.json")).unwrap())
            .unwrap();
    let items = context["items"].as_array().unwrap();
    assert!(items
        .iter()
        .any(|item| item["type"] == "function_call" && item["call_id"] == "call_edit"));
    assert!(items
        .iter()
        .any(|item| item["type"] == "function_call_output" && item["call_id"] == "call_edit"));
}

#[test]
fn invalid_context_edit_restores_last_valid_context() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let command = write_context_command(home.path(), "not json");
    let server = FakeServer::start(vec![
        Reply::sse(function_call_reply(&command, "call_bad")),
        Reply::sse(text_reply("Recovered.")),
    ]);
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    let mut events = Vec::new();
    let outcome = host
        .run(
            base_options("keep working", work.path(), RunSelection::New),
            &mut |event| events.push(event),
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::ContextEdited {
            accepted: false,
            error: Some(_),
            ..
        }
    )));
    let requests = server.requests();
    let second_request: Value = serde_json::from_str(&requests[1].body).unwrap();
    assert!(second_request["input"]
        .to_string()
        .contains("function_call_output"));
    assert!(second_request["input"]
        .to_string()
        .contains("context edit rejected"));
    let session_dir = home.path().join("sessions").join(&outcome.session_id);
    let context: Value =
        serde_json::from_str(&fs::read_to_string(session_dir.join("context.json")).unwrap())
            .unwrap();
    assert_eq!(context["version"], 1);
    assert!(context["items"]
        .to_string()
        .contains("function_call_output"));
    let items = context["items"].as_array().unwrap();
    assert!(items
        .iter()
        .any(|item| item["type"] == "function_call" && item["call_id"] == "call_bad"));
    assert!(items
        .iter()
        .any(|item| item["type"] == "function_call_output" && item["call_id"] == "call_bad"));
}

#[test]
fn anthropic_and_chat_providers_stream_and_translate_requests() {
    let anthropic_events = sse_events(&[
        (
            "message_start",
            json!({"type": "message_start", "message": {"usage": {"input_tokens": 10, "cache_read_input_tokens": 2}}}),
        ),
        (
            "content_block_start",
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
        ),
        (
            "content_block_delta",
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "Hello from Claude"}}),
        ),
        (
            "content_block_stop",
            json!({"type": "content_block_stop", "index": 0}),
        ),
        (
            "message_delta",
            json!({"type": "message_delta", "usage": {"output_tokens": 3}}),
        ),
        ("message_stop", json!({"type": "message_stop"})),
    ]);
    let anthropic_server = FakeServer::start(vec![Reply::sse(anthropic_events)]);
    let anthropic_home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let anthropic_host = Host::at(anthropic_home.path().to_path_buf()).unwrap();
    login_local(
        &anthropic_host,
        "anthropic-test",
        ProviderKind::Anthropic,
        &anthropic_server.v1(),
        "claude-opus-5-5",
    );
    let mut anthropic_options = base_options("hello", work.path(), RunSelection::New);
    anthropic_options.reasoning_effort = Some("high".to_string());
    let anthropic = anthropic_host.run(anthropic_options, &mut |_| {}).unwrap();
    assert_eq!(anthropic.reply, "Hello from Claude");
    assert_eq!(anthropic.usage.input_tokens, 10);
    assert_eq!(anthropic.usage.output_tokens, 3);
    assert_eq!(anthropic.usage.cached_tokens, 2);
    let anthropic_requests = anthropic_server.requests();
    assert_eq!(anthropic_requests[0].path, "/v1/messages");
    assert_eq!(
        anthropic_requests[0]
            .headers
            .get("x-api-key")
            .map(String::as_str),
        Some("offline-test-secret")
    );
    let anthropic_body: Value = serde_json::from_str(&anthropic_requests[0].body).unwrap();
    assert_eq!(anthropic_body["tools"][0]["name"], "bash");
    assert_eq!(anthropic_body["output_config"]["effort"], "high");
    assert!(anthropic_body["system"]
        .as_str()
        .unwrap()
        .contains("Dot Code"));

    let chat_body = sse_data(&[
        json!({"choices": [{"delta": {"content": "Hello from Chat"}}]}),
        json!({
            "choices": [{"delta": {}, "finish_reason": "stop"}],
            "usage": {
                "prompt_tokens": 7,
                "completion_tokens": 4,
                "prompt_tokens_details": {"cached_tokens": 1}
            }
        }),
    ]);
    let chat_server = FakeServer::start(vec![Reply::sse(chat_body)]);
    let chat_home = tempfile::tempdir().unwrap();
    let chat_host = Host::at(chat_home.path().to_path_buf()).unwrap();
    login_local(
        &chat_host,
        "chat-test",
        ProviderKind::Chat,
        &chat_server.v1(),
        "chat-model",
    );
    let mut chat_options = base_options("hello", work.path(), RunSelection::New);
    chat_options.reasoning_effort = Some("high".to_string());
    let chat = chat_host.run(chat_options, &mut |_| {}).unwrap();
    assert_eq!(chat.reply, "Hello from Chat");
    assert_eq!(chat.usage.input_tokens, 7);
    assert_eq!(chat.usage.output_tokens, 4);
    assert_eq!(chat.usage.cached_tokens, 1);
    let chat_requests = chat_server.requests();
    assert_eq!(chat_requests[0].path, "/v1/chat/completions");
    let request_body: Value = serde_json::from_str(&chat_requests[0].body).unwrap();
    assert_eq!(request_body["messages"][0]["role"], "system");
    assert_eq!(request_body["tools"][0]["function"]["name"], "bash");
    assert_eq!(request_body["reasoning_effort"], "high");
}

#[test]
fn sessions_continue_fork_export_and_remove() {
    let server = FakeServer::start(vec![
        Reply::sse(text_reply("First answer")),
        Reply::sse(text_reply("Second answer")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    let first = host
        .run(
            base_options("first task", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    let second = host
        .run(
            base_options("second task", work.path(), RunSelection::Continue),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(first.session_id, second.session_id);
    assert_eq!(second.reply, "Second answer");
    let sessions = host.sessions().unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].user_turns, 2);
    let renamed = host
        .rename_session(&first.session_id, "Renamed session")
        .unwrap();
    assert_eq!(renamed.title, "Renamed session");
    let markdown = host.export_session(&first.session_id).unwrap();
    assert!(markdown.starts_with("# Renamed session"));
    assert!(markdown.contains("first task"));
    assert!(markdown.contains("First answer"));
    assert!(markdown.contains("second task"));
    assert!(markdown.contains("Second answer"));
    let forked = host.fork_session(&first.session_id).unwrap();
    assert_ne!(forked.id, first.session_id);
    assert!(forked.title.ends_with("(fork)"));
    assert_eq!(host.sessions().unwrap().len(), 2);
    host.remove_session(&first.session_id).unwrap();
    assert!(home.path().join("trash").join(&first.session_id).is_dir());
    let remaining = host.sessions().unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, forked.id);
}

#[test]
fn created_session_accepts_its_first_message_and_takes_its_title() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let (host, _server) = host_with_server(home.path(), vec![Reply::sse(text_reply("Ready"))]);

    let created = host.create_session(work.path()).unwrap();
    assert_eq!(created.title, "New chat");
    assert!(home
        .path()
        .join("sessions")
        .join(&created.id)
        .join("context.json")
        .is_file());
    assert!(host.events(&created.id).unwrap().is_empty());

    let outcome = host
        .run(
            base_options(
                "Inspect the workspace",
                work.path(),
                RunSelection::Resume(Some(created.id.clone())),
            ),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(outcome.session_id, created.id);

    let sessions = host.sessions().unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].title, "Inspect the workspace");
    assert_eq!(sessions[0].user_turns, 1);
    assert!(host
        .events(&created.id)
        .unwrap()
        .iter()
        .any(|stored| matches!(&stored.event, Event::UserMessage { text, .. } if text == "Inspect the workspace")));
}

#[test]
fn rate_limit_is_retried_before_streaming() {
    let server = FakeServer::start(vec![
        Reply {
            status: 429,
            headers: vec![
                ("Content-Type".to_string(), "application/json".to_string()),
                ("Retry-After".to_string(), "0".to_string()),
            ],
            body: r#"{"error":{"message":"slow down"}}"#.to_string(),
            chunks: None,
        },
        Reply::sse(text_reply("After retry")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    let mut events = Vec::new();
    let outcome = host
        .run(
            base_options("retry", work.path(), RunSelection::New),
            &mut |event| events.push(event),
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    assert_eq!(outcome.reply, "After retry");
    assert_eq!(server.requests().len(), 2);
    assert!(events
        .iter()
        .any(|stored| matches!(&stored.event, Event::Note { .. })));
}

#[test]
fn cancelled_run_stops_without_calling_the_provider() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        "http://127.0.0.1:9/v1",
        "test-model",
    );
    let cancel = CancelToken::new();
    cancel.cancel();
    let mut options = base_options("cancel me", work.path(), RunSelection::New);
    options.cancel = cancel;
    let mut events = Vec::new();
    let outcome = host.run(options, &mut |event| events.push(event)).unwrap();
    assert_eq!(outcome.status, "cancelled");
    assert!(events.iter().any(|stored| matches!(&stored.event, Event::TurnFinished { status, .. } if status == "cancelled")));
}

#[test]
fn login_models_status_and_logout_use_the_host_store() {
    let server = FakeServer::start(vec![Reply::json(json!({
        "data": [{"id": "model-b"}, {"id": "model-a"}]
    }))]);
    let home = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    let config = fs::read_to_string(home.path().join("config.json")).unwrap();
    assert!(!config.contains("offline-test-secret"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(home.path().join("auth.json"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }
    let status = host.status().unwrap();
    assert_eq!(status.default_connection.as_deref(), Some("local"));
    assert_eq!(
        status.connections[0].credential,
        "saved DOT_CODE_OFFLINE_TEST_KEY"
    );
    assert!(status
        .api_keys
        .contains(&"DOT_CODE_OFFLINE_TEST_KEY".to_string()));
    assert!(!serde_json::to_string(&status)
        .unwrap()
        .contains("offline-test-secret"));
    let models = host.models(None).unwrap();
    let ids: Vec<String> = models.into_iter().map(|model| model.id).collect();
    assert_eq!(ids, ["model-b", "model-a"]);
    let requests = server.requests();
    assert_eq!(requests[0].method, "GET");
    assert_eq!(requests[0].path, "/v1/models");
    assert_eq!(
        requests[0].headers.get("authorization").map(String::as_str),
        Some("Bearer offline-test-secret")
    );
    host.logout(Some("local")).unwrap();
    assert!(host.models(None).is_err());
}

#[test]
fn trace_can_be_inspected_and_verified() {
    let server = FakeServer::start(vec![Reply::sse(text_reply("Traced"))]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    let outcome = host
        .run(
            base_options("trace me", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    let report = host
        .trace(&TraceOptions {
            session: Some(outcome.session_id.clone()),
            request: true,
            verify: true,
        })
        .unwrap();
    assert!(report.verified);
    assert!(report.text.contains("Trace verification passed"));
    assert!(report.text.contains("\"model\": \"test-model\""));
    let request_file = home
        .path()
        .join("trace")
        .join(&outcome.session_id)
        .join("000001-request.json");
    fs::write(&request_file, b"tampered").unwrap();
    let report = host
        .trace(&TraceOptions {
            session: Some(outcome.session_id),
            request: false,
            verify: true,
        })
        .unwrap();
    assert!(!report.verified);
    assert!(report.text.contains("Trace verification failed"));
}

#[test]
fn empty_replies_are_retried_then_reported() {
    let server = FakeServer::start(vec![
        Reply::sse(empty_reply()),
        Reply::sse(empty_reply()),
        Reply::sse(empty_reply()),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    let mut events = Vec::new();
    let outcome = host
        .run(
            base_options("empty replies", work.path(), RunSelection::New),
            &mut |event| events.push(event),
        )
        .unwrap();
    assert_eq!(outcome.status, "error");
    assert!(outcome.error.unwrap().contains("3 responses"));
    assert_eq!(server.requests().len(), 3);
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::Note { message, .. } if message.contains("empty reply")
    )));
    assert!(events
        .iter()
        .any(|stored| matches!(&stored.event, Event::Error { .. })));
}

#[test]
fn cancellation_closes_unfinished_tool_calls() {
    let server = FakeServer::start(vec![Reply::sse(function_calls_reply(&[
        ("sleep 10", "call_1"),
        ("printf second", "call_2"),
    ]))]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    let cancel = CancelToken::new();
    let signal = cancel.clone();
    let canceller = thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        signal.cancel();
    });
    let mut options = base_options("cancel during tools", work.path(), RunSelection::New);
    options.cancel = cancel;
    let outcome = host.run(options, &mut |_| {}).unwrap();
    canceller.join().unwrap();
    assert_eq!(outcome.status, "cancelled");
    let session_dir = home.path().join("sessions").join(&outcome.session_id);
    let context: Value =
        serde_json::from_str(&fs::read_to_string(session_dir.join("context.json")).unwrap())
            .unwrap();
    let outputs: Vec<&Value> = context["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["type"] == "function_call_output")
        .collect();
    assert_eq!(outputs.len(), 2);
    assert!(outputs.iter().any(|item| item["call_id"] == "call_2"
        && item["output"].as_str().unwrap().contains("interrupted")));
}

#[test]
fn resume_repairs_unanswered_calls_before_calling_the_model() {
    let server = FakeServer::start(vec![
        Reply::sse(function_call_reply("true", "call_1")),
        Reply::sse(text_reply("done")),
        Reply::sse(text_reply("resumed")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    let first = host
        .run(
            base_options("first", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    let context_path = home
        .path()
        .join("sessions")
        .join(&first.session_id)
        .join("context.json");
    let mut context: Value =
        serde_json::from_str(&fs::read_to_string(&context_path).unwrap()).unwrap();
    context["items"] = Value::Array(
        context["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["type"] != "function_call_output")
            .cloned()
            .collect(),
    );
    fs::write(&context_path, serde_json::to_vec_pretty(&context).unwrap()).unwrap();
    let outcome = host
        .run(
            base_options("resume", work.path(), RunSelection::Continue),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    assert_eq!(outcome.reply, "resumed");
    let requests = server.requests();
    assert_eq!(requests.len(), 3);
    assert!(requests[2]
        .body
        .contains("interrupted before this tool call finished"));
    assert!(requests[2].body.contains("resume"));
}

#[test]
fn session_outputs_read_in_chunks_and_stay_inside_the_session_store() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    let session = host.create_session(work.path()).unwrap();
    let output_dir = home
        .path()
        .join("sessions")
        .join(&session.id)
        .join("outputs");
    fs::create_dir_all(&output_dir).unwrap();
    let output = output_dir.join("command.txt");
    let content = "    indented line\n  value: 😀\nlast line\n";
    fs::write(&output, content).unwrap();

    let mut offset = 0;
    let mut gathered = String::new();
    loop {
        let chunk = host.read_output(&output, offset, 9).unwrap();
        assert!(chunk.text.len() <= 9);
        assert_eq!(chunk.next_offset, offset + chunk.text.len() as u64);
        gathered.push_str(&chunk.text);
        offset = chunk.next_offset;
        if chunk.eof {
            assert_eq!(chunk.size, content.len() as u64);
            break;
        }
    }
    assert_eq!(gathered, content);

    let full = host.read_output(&output, 0, 4096).unwrap();
    assert!(full.eof);
    assert!(full.text.starts_with("    indented line"));

    let outside = work.path().join("outside.txt");
    fs::write(&outside, "private").unwrap();
    assert!(host.read_output(&outside, 0, 64).is_err());
    assert!(host.open_output(&outside).is_err());
    assert!(host
        .read_output(&output_dir.join("missing.txt"), 0, 64)
        .is_err());
}

#[test]
fn project_instructions_follow_the_trust_decision() {
    let server = FakeServer::start(vec![
        Reply::sse(text_reply("untrusted")),
        Reply::sse(text_reply("trusted")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    fs::create_dir_all(work.path().join(".git")).unwrap();
    fs::write(work.path().join("AGENTS.md"), "PROJECT_RULE").unwrap();
    fs::write(home.path().join("AGENTS.md"), "USER_RULE").unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    host.run(
        base_options("before trust", work.path(), RunSelection::New),
        &mut |_| {},
    )
    .unwrap();
    host.set_trust(work.path(), true).unwrap();
    host.run(
        base_options("after trust", work.path(), RunSelection::New),
        &mut |_| {},
    )
    .unwrap();
    let requests = server.requests();
    assert!(requests[0].body.contains("USER_RULE"));
    assert!(!requests[0].body.contains("PROJECT_RULE"));
    assert!(requests[1].body.contains("USER_RULE"));
    assert!(requests[1].body.contains("PROJECT_RULE"));
}

#[test]
fn profiles_models_recents_and_model_switching_use_the_host_store() {
    let server = FakeServer::start(vec![Reply::json(
        json!({"data": [{"id": "model-b"}, {"id": "model-a"}]}),
    )]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );

    let profiles = host.profiles().unwrap();
    let openai = profiles
        .iter()
        .find(|profile| profile.name == "openai")
        .unwrap();
    assert!(openai.built_in);
    assert!(!openai.saved);
    assert_eq!(openai.default_model.as_deref(), Some("gpt-6.1-sol"));
    let zai = profiles
        .iter()
        .find(|profile| profile.name == "zai")
        .unwrap();
    assert_eq!(zai.credential_kind, "missing");
    assert!(!zai.credential_ready);
    assert!(zai.guidance.as_deref().unwrap().contains("ZAI_API_KEY"));
    let local = profiles
        .iter()
        .find(|profile| profile.name == "local")
        .unwrap();
    assert!(!local.built_in);
    assert!(local.saved);
    assert!(local.default);
    assert_eq!(local.credential_kind, "saved");
    assert!(local.credential.contains("DOT_CODE_OFFLINE_TEST_KEY"));
    assert!(local.guidance.is_none());

    let ids: Vec<String> = host
        .models(Some("local"))
        .unwrap()
        .into_iter()
        .map(|model| model.id)
        .collect();
    assert_eq!(ids, ["model-b", "model-a"]);
    assert_eq!(server.requests()[0].path, "/v1/models");
    assert!(host.models(Some("missing")).is_err());

    let message = host.save_api_key("zai", "offline-zai-secret").unwrap();
    assert!(message.contains("ZAI_API_KEY"));
    let saved = fs::read_to_string(home.path().join("auth.json")).unwrap();
    assert!(saved.contains("offline-zai-secret"));
    let config = fs::read_to_string(home.path().join("config.json")).unwrap();
    assert!(!config.contains("offline-zai-secret"));
    let profiles = host.profiles().unwrap();
    let zai = profiles
        .iter()
        .find(|profile| profile.name == "zai")
        .unwrap();
    assert_eq!(zai.credential_kind, "saved");
    assert_eq!(zai.credential, "saved ZAI_API_KEY");
    assert!(zai.guidance.is_none());
    assert!(host.save_api_key("zai", "   ").is_err());
    assert!(host.save_api_key("missing", "key").is_err());

    host.select_model("zai", "glm-4.6-test", true).unwrap();
    let profiles = host.profiles().unwrap();
    let zai = profiles
        .iter()
        .find(|profile| profile.name == "zai")
        .unwrap();
    assert!(zai.saved);
    assert!(zai.default);
    assert_eq!(zai.model, "glm-4.6-test");

    let first = host.create_session(work.path()).unwrap();
    assert_eq!(first.connection.as_deref(), Some("zai"));
    assert_eq!(first.model, "glm-4.6-test");
    let second = host.create_session(other.path()).unwrap();
    host.create_session(other.path()).unwrap();
    let recents = host.recent_dirs().unwrap();
    assert_eq!(recents.len(), 2);
    assert_eq!(recents[0], second.cwd);
    assert_eq!(recents[1], first.cwd);
    assert!(host
        .create_session(&work.path().join("missing-directory"))
        .is_err());

    let updated = host
        .set_session_model(&first.id, "local", "model-a")
        .unwrap();
    assert_eq!(updated.connection.as_deref(), Some("local"));
    assert_eq!(updated.model, "model-a");
    assert_eq!(updated.api_base, server.v1());
    assert_eq!(
        updated.api_key_env.as_deref(),
        Some("DOT_CODE_OFFLINE_TEST_KEY")
    );
    let stored: Value = serde_json::from_str(
        &fs::read_to_string(
            home.path()
                .join("sessions")
                .join(&first.id)
                .join("session.json"),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(stored["model"], "model-a");
    assert_eq!(stored["connection"], "local");
    assert!(host.set_session_model(&first.id, "local", " ").is_err());
    assert!(host
        .set_session_model(&first.id, "missing", "model")
        .is_err());
}

#[test]
fn draft_model_probe_normalizes_models_without_saving_config_or_secrets() {
    let server = FakeServer::start(vec![
        Reply::json(json!({
            "data": [
                {"id": "vendor/custom-model", "display_name": "Custom", "reasoning_efforts": ["high", "low"]},
                {"id": "gpt-4o-mini"}
            ]
        })),
        Reply {
            status: 401,
            headers: vec![("Content-Type".to_string(), "application/json".to_string())],
            body: json!({
                "error": {"message": "rejected draft-secret-key-2 for header-secret-2"}
            })
            .to_string(),
            chunks: None,
        },
    ]);
    let home = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();

    let draft = ConnectionDraft {
        connection: None,
        provider: ProviderKind::Chat,
        api_base: server.v1(),
        api_key_env: None,
        api_key: Some("draft-secret-key".to_string()),
        oauth: None,
        max_output_tokens: None,
        request_timeout_s: None,
        stream_timeout_s: None,
        stream_idle_timeout_ms: None,
        headers: [("X-Draft-Header".to_string(), "header-secret".to_string())]
            .into_iter()
            .collect(),
        request_extra: Some(json!({"temperature": 0.2})),
    };
    let models = host.probe_models(&draft).unwrap();
    let custom = models
        .iter()
        .find(|model| model.id == "vendor/custom-model")
        .unwrap();
    assert_eq!(
        custom.reasoning_efforts,
        Some(vec!["low".to_string(), "high".to_string()])
    );
    let known = models
        .iter()
        .find(|model| model.id == "gpt-4o-mini")
        .unwrap();
    assert_eq!(known.context_window, Some(128_000));
    let requests = server.requests();
    assert_eq!(requests[0].path, "/v1/models");
    assert_eq!(
        requests[0].headers.get("authorization").map(String::as_str),
        Some("Bearer draft-secret-key")
    );
    assert_eq!(
        requests[0]
            .headers
            .get("x-draft-header")
            .map(String::as_str),
        Some("header-secret")
    );

    let rejected = ConnectionDraft {
        connection: None,
        provider: ProviderKind::Chat,
        api_base: server.v1(),
        api_key_env: None,
        api_key: Some("draft-secret-key-2".to_string()),
        oauth: None,
        max_output_tokens: None,
        request_timeout_s: None,
        stream_timeout_s: None,
        stream_idle_timeout_ms: None,
        headers: [("X-Draft-Header".to_string(), "header-secret-2".to_string())]
            .into_iter()
            .collect(),
        request_extra: None,
    };
    let error = host.probe_models(&rejected).unwrap_err().to_string();
    assert!(error.contains("failed to list models"));
    assert!(!error.contains("draft-secret-key-2"));
    assert!(!error.contains("header-secret-2"));
    assert!(error.contains("[redacted]"));

    for secret in [
        "draft-secret-key",
        "header-secret",
        "draft-secret-key-2",
        "header-secret-2",
    ] {
        for name in ["config.json", "auth.json"] {
            let path = home.path().join(name);
            if path.exists() {
                assert!(!fs::read_to_string(path).unwrap().contains(secret));
            }
        }
    }
    assert!(host.status().unwrap().connections.is_empty());
    assert!(host
        .profiles()
        .unwrap()
        .iter()
        .all(|profile| profile.name != "draft"));

    let invalid = ConnectionDraft {
        api_base: "not-a-url".to_string(),
        ..draft.clone()
    };
    assert!(host
        .probe_models(&invalid)
        .unwrap_err()
        .to_string()
        .contains("base URL must be a valid http:// or https:// URL"));
    let empty = ConnectionDraft {
        api_base: "   ".to_string(),
        ..draft.clone()
    };
    assert!(host
        .probe_models(&empty)
        .unwrap_err()
        .to_string()
        .contains("base URL is required"));
    let missing = ConnectionDraft {
        connection: None,
        provider: ProviderKind::Chat,
        api_base: "https://api.example.test/v1".to_string(),
        api_key_env: None,
        api_key: None,
        oauth: None,
        max_output_tokens: None,
        request_timeout_s: None,
        stream_timeout_s: None,
        stream_idle_timeout_ms: None,
        headers: Default::default(),
        request_extra: None,
    };
    assert!(host
        .probe_models(&missing)
        .unwrap_err()
        .to_string()
        .contains("No API key is configured for connection"));
}

#[test]
fn draft_model_probe_for_edited_connection_does_not_mutate_saved_connection() {
    let server = FakeServer::start(vec![
        Reply::json(json!({"data": [{"id": "draft-model"}]})),
        Reply::json(json!({"data": [{"id": "saved-model"}]})),
    ]);
    let home = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    host.login_api(ApiLogin {
        service: "local".to_string(),
        api_key: "saved-local-key".to_string(),
        default: true,
        provider: Some(ProviderKind::Chat),
        api_base: Some(server.v1()),
        model: Some("saved-model".to_string()),
        api_key_env: Some("DOT_CODE_SAVED_LOCAL_KEY".to_string()),
    })
    .unwrap();
    let config_before = fs::read_to_string(home.path().join("config.json")).unwrap();
    let auth_before = fs::read_to_string(home.path().join("auth.json")).unwrap();
    let draft = ConnectionDraft {
        connection: Some("local".to_string()),
        provider: ProviderKind::Chat,
        api_base: format!("{}/draft", server.base),
        api_key_env: None,
        api_key: Some("draft-override-key".to_string()),
        oauth: None,
        max_output_tokens: None,
        request_timeout_s: None,
        stream_timeout_s: None,
        stream_idle_timeout_ms: None,
        headers: Default::default(),
        request_extra: None,
    };
    let models = host.probe_models(&draft).unwrap();
    assert_eq!(models[0].id, "draft-model");
    assert_eq!(
        fs::read_to_string(home.path().join("config.json")).unwrap(),
        config_before
    );
    assert_eq!(
        fs::read_to_string(home.path().join("auth.json")).unwrap(),
        auth_before
    );
    let models = host.models(Some("local")).unwrap();
    assert_eq!(models[0].id, "saved-model");
    let requests = server.requests();
    assert_eq!(requests[0].path, "/draft/models");
    assert_eq!(
        requests[0].headers.get("authorization").map(String::as_str),
        Some("Bearer draft-override-key")
    );
    assert_eq!(requests[1].path, "/v1/models");
    assert_eq!(
        requests[1].headers.get("authorization").map(String::as_str),
        Some("Bearer saved-local-key")
    );
    let config_after: Value =
        serde_json::from_str(&fs::read_to_string(home.path().join("config.json")).unwrap())
            .unwrap();
    assert_eq!(
        config_after["connections"]["local"]["api_base"],
        server.v1()
    );
    assert!(!fs::read_to_string(home.path().join("config.json"))
        .unwrap()
        .contains("draft-override-key"));
}

#[test]
fn inspect_project_reports_trust_and_root() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    fs::write(work.path().join("README.md"), "project\n").unwrap();
    git(work.path(), &["init", "--quiet"]);
    git(
        work.path(),
        &["symbolic-ref", "HEAD", "refs/heads/feature/project"],
    );
    git(work.path(), &["add", "-A"]);
    git(work.path(), &["commit", "--quiet", "-m", "init"]);
    fs::create_dir_all(work.path().join("nested")).unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    let before = host.inspect_project(&work.path().join("nested")).unwrap();
    assert!(before.exists);
    assert!(!before.trusted);
    assert_eq!(before.branch.as_deref(), Some("feature/project"));
    assert_eq!(
        Path::new(&before.root),
        work.path().canonicalize().unwrap().as_path()
    );
    let remembered = host.remember_dir(&work.path().join("nested")).unwrap();
    assert_eq!(remembered.cwd, before.cwd);
    assert_eq!(host.recent_dirs().unwrap()[0], before.cwd);
    host.set_trust(&work.path().join("nested"), true).unwrap();
    let after = host.inspect_project(&work.path().join("nested")).unwrap();
    assert!(after.trusted);
    let missing = host.inspect_project(&work.path().join("missing")).unwrap();
    assert!(!missing.exists);
    assert!(!missing.trusted);
    assert!(missing.branch.is_none());
}

#[test]
fn forgetting_a_recent_directory_keeps_its_sessions_and_config_shape() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    let session = host.create_session(work.path()).unwrap();
    let remembered = host.remember_dir(other.path()).unwrap();
    assert_eq!(
        host.recent_dirs().unwrap(),
        [remembered.cwd.clone(), session.cwd.clone()]
    );

    host.forget_dir(other.path()).unwrap();
    assert_eq!(host.recent_dirs().unwrap(), vec![session.cwd.clone()]);
    assert_eq!(host.sessions().unwrap().len(), 1);

    host.forget_dir(work.path()).unwrap();
    assert!(host.recent_dirs().unwrap().is_empty());
    assert_eq!(host.sessions().unwrap()[0].id, session.id);
    let stored: Value =
        serde_json::from_str(&fs::read_to_string(home.path().join("config.json")).unwrap())
            .unwrap();
    assert_eq!(stored["version"], 1);
    assert_eq!(stored["recent_dirs"].as_array().unwrap().len(), 0);
}

#[test]
fn creating_sessions_in_an_existing_project_keeps_recent_order() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    let work_session = host.create_session(work.path()).unwrap();
    let other_session = host.create_session(other.path()).unwrap();
    host.create_session(work.path()).unwrap();
    host.remember_dir(work.path()).unwrap();
    assert_eq!(
        host.recent_dirs().unwrap(),
        [other_session.cwd.clone(), work_session.cwd.clone()]
    );
}

#[test]
fn forgetting_a_missing_directory_clears_trust_and_can_be_restored() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let project = work.path().join("project");
    fs::create_dir_all(&project).unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    let remembered = host.remember_dir(&project).unwrap();
    let session = host.create_session(&project).unwrap();
    host.set_trust(&project, true).unwrap();
    fs::remove_dir_all(&project).unwrap();

    host.forget_dir(Path::new(&remembered.cwd)).unwrap();
    assert!(host.recent_dirs().unwrap().is_empty());
    assert_eq!(
        host.ignored_projects().unwrap(),
        vec![remembered.cwd.clone()]
    );
    assert_eq!(host.sessions().unwrap()[0].id, session.id);
    let stored: Value =
        serde_json::from_str(&fs::read_to_string(home.path().join("config.json")).unwrap())
            .unwrap();
    assert!(stored["projects"].as_object().unwrap().is_empty());
    assert!(stored["ignored_projects"]
        .as_array()
        .unwrap()
        .iter()
        .any(|dir| dir == &remembered.cwd));
    let missing = host.inspect_project(Path::new(&remembered.cwd)).unwrap();
    assert!(!missing.exists);
    assert!(!missing.trusted);

    fs::create_dir_all(Path::new(&remembered.cwd)).unwrap();
    let restored = host.remember_dir(Path::new(&remembered.cwd)).unwrap();
    assert!(restored.exists);
    assert!(!restored.trusted);
    assert!(host.ignored_projects().unwrap().is_empty());
    assert_eq!(host.recent_dirs().unwrap(), vec![remembered.cwd.clone()]);
}

#[test]
fn session_archive_round_trips_and_reads_legacy_metadata() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    let session = host.create_session(work.path()).unwrap();
    let session_file = home
        .path()
        .join("sessions")
        .join(&session.id)
        .join("session.json");
    let mut stored: Value =
        serde_json::from_str(&fs::read_to_string(&session_file).unwrap()).unwrap();
    stored.as_object_mut().unwrap().remove("archived");
    fs::write(&session_file, serde_json::to_vec_pretty(&stored).unwrap()).unwrap();

    let legacy = host.sessions().unwrap();
    assert_eq!(legacy.len(), 1);
    assert!(!legacy[0].archived);
    let archived = host.archive_session(&session.id).unwrap();
    assert!(archived.archived);
    assert!(host.sessions().unwrap()[0].archived);
    assert!(home.path().join("sessions").join(&session.id).is_dir());
    let restored = host.restore_session(&session.id).unwrap();
    assert!(!restored.archived);
    assert!(!host.sessions().unwrap()[0].archived);
}

#[test]
fn explicit_default_model_and_sign_out_keep_the_connection() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    host.save_custom_connection("gateway", "http://127.0.0.1:9000/v1", "GATEWAY_API_KEY")
        .unwrap();
    host.set_default_connection("openai").unwrap();
    assert!(host.set_default_model("gateway", " ").is_err());
    assert!(host.set_default_model("missing", "model-x").is_err());
    host.set_default_model("gateway", "model-x").unwrap();
    let status = host.status().unwrap();
    assert_eq!(status.default_connection.as_deref(), Some("openai"));
    let gateway = host
        .profiles()
        .unwrap()
        .into_iter()
        .find(|profile| profile.name == "gateway")
        .unwrap();
    assert_eq!(gateway.model, "model-x");
    assert!(!gateway.default);

    host.save_api_key("gateway", "offline-gateway-secret")
        .unwrap();
    host.sign_out("gateway").unwrap();
    let after = host
        .profiles()
        .unwrap()
        .into_iter()
        .find(|profile| profile.name == "gateway")
        .unwrap();
    assert_eq!(after.model, "model-x");
    assert!(!after.credential_ready);
    assert_eq!(after.credential_kind, "missing");
    assert!(fs::read_to_string(home.path().join("config.json"))
        .unwrap()
        .contains("gateway"));
    assert!(!fs::read_to_string(home.path().join("auth.json"))
        .unwrap()
        .contains("offline-gateway-secret"));
    host.set_default_connection("gateway").unwrap();
    let session = host.create_session(work.path()).unwrap();
    assert_eq!(session.connection.as_deref(), Some("gateway"));
    assert_eq!(session.model, "model-x");
}

fn git(dir: &Path, args: &[&str]) {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.email=test@example.com", "-c", "user.name=Test"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn init_repo(dir: &Path) {
    git(dir, &["init", "--quiet"]);
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "--quiet", "-m", "init"]);
}

fn host_with_server(home: &Path, replies: Vec<Reply>) -> (Host, FakeServer) {
    let host = Host::at(home.to_path_buf()).unwrap();
    let server = FakeServer::start(replies);
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    (host, server)
}

fn run(host: &Host, cwd: &Path, selection: RunSelection) -> (RunOutcome, Vec<StoredEvent>) {
    let mut events = Vec::new();
    let outcome = host
        .run(
            base_options("change tracking", cwd, selection),
            &mut |event| events.push(event),
        )
        .unwrap();
    (outcome, events)
}

fn run_with_replies(
    home: &Path,
    cwd: &Path,
    selection: RunSelection,
    replies: Vec<Reply>,
) -> (Host, RunOutcome, Vec<StoredEvent>) {
    let (host, _server) = host_with_server(home, replies);
    let (outcome, events) = run(&host, cwd, selection);
    (host, outcome, events)
}

fn wait_for_session(host: &Host) -> String {
    for _ in 0..500 {
        if let Ok(sessions) = host.sessions() {
            if let Some(meta) = sessions.first() {
                return meta.id.clone();
            }
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for the interactive session");
}

fn wait_for_event<F, T>(host: &Host, session_id: &str, mut map: F) -> T
where
    F: FnMut(&Event) -> Option<T>,
{
    for _ in 0..500 {
        if let Ok(events) = host.events(session_id) {
            for stored in events {
                if let Some(value) = map(&stored.event) {
                    return value;
                }
            }
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for an event of the interactive run");
}

fn changes_of(
    events: &[StoredEvent],
) -> Vec<(u32, String, String, Vec<dot_code_host::FileChange>)> {
    events
        .iter()
        .filter_map(|stored| match &stored.event {
            Event::Changes {
                step,
                call_id,
                patch_path,
                files,
                ..
            } => Some((*step, call_id.clone(), patch_path.clone(), files.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn tool_call_edit_reports_a_change_step() {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    fs::write(repo.path().join("main.rs"), "one\ntwo\n").unwrap();
    init_repo(repo.path());
    let (host, outcome, events) = run_with_replies(
        home.path(),
        repo.path(),
        RunSelection::New,
        vec![
            Reply::sse(function_call_reply(
                "printf 'one\\ntwo\\nthree\\n' > main.rs",
                "call_edit",
            )),
            Reply::sse(text_reply("Edited.")),
        ],
    );
    assert_eq!(outcome.status, "completed");
    let changes = changes_of(&events);
    assert_eq!(changes.len(), 1);
    let (step, call_id, patch_path, files) = &changes[0];
    assert_eq!(*step, 1);
    assert_eq!(call_id, "call_edit");
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, "main.rs");
    assert_eq!(files[0].status, ChangeStatus::Modified);
    assert_eq!(files[0].added, 1);
    assert_eq!(files[0].removed, 0);
    assert!(!files[0].binary);
    let patch = fs::read_to_string(patch_path).unwrap();
    assert!(
        patch.starts_with("diff --git a/main.rs b/main.rs\n"),
        "{patch}"
    );
    assert!(patch.contains("+three"), "{patch}");
    let tool = events
        .iter()
        .position(|stored| matches!(&stored.event, Event::ToolFinished { call_id, .. } if call_id == "call_edit"))
        .unwrap();
    let reported = events
        .iter()
        .position(|stored| matches!(&stored.event, Event::Changes { .. }))
        .unwrap();
    assert_eq!(reported, tool + 1);
    let stored = host.events(&outcome.session_id).unwrap();
    let durable: Vec<u64> = events
        .iter()
        .filter(|stored| stored.event.is_durable())
        .map(|stored| stored.seq)
        .collect();
    assert_eq!(
        stored.iter().map(|stored| stored.seq).collect::<Vec<u64>>(),
        durable
    );
    assert!(stored
        .iter()
        .any(|stored| matches!(&stored.event, Event::Changes { step: 1, .. })));
}

#[test]
fn new_and_deleted_files_are_reported_in_one_step() {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    fs::write(repo.path().join("old.txt"), "gone\n").unwrap();
    init_repo(repo.path());
    let (host, outcome, events) = run_with_replies(
        home.path(),
        repo.path(),
        RunSelection::New,
        vec![
            Reply::sse(function_call_reply(
                "rm old.txt && printf 'new\\n' > 'new file.txt'",
                "call_swap",
            )),
            Reply::sse(text_reply("Swapped.")),
        ],
    );
    let changes = changes_of(&events);
    assert_eq!(changes.len(), 1);
    let (_, _, patch_path, files) = &changes[0];
    assert_eq!(files.len(), 2);
    let deleted = files
        .iter()
        .find(|file| file.path == "old.txt")
        .expect("old.txt");
    assert_eq!(deleted.status, ChangeStatus::Deleted);
    assert_eq!(deleted.removed, 1);
    assert_eq!(deleted.added, 0);
    let added = files
        .iter()
        .find(|file| file.path == "new file.txt")
        .expect("new file.txt");
    assert_eq!(added.status, ChangeStatus::Added);
    assert_eq!(added.added, 1);
    assert_eq!(added.removed, 0);
    let patch = fs::read_to_string(patch_path).unwrap();
    assert!(
        patch.contains("diff --git \"a/new file.txt\" \"b/new file.txt\"\n"),
        "{patch}"
    );
    host.revert_step(&outcome.session_id, 1).unwrap();
    assert_eq!(
        fs::read_to_string(repo.path().join("old.txt")).unwrap(),
        "gone\n"
    );
    assert!(!repo.path().join("new file.txt").exists());
}

#[test]
fn changes_from_before_the_run_are_not_reported() {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    fs::write(repo.path().join("main.rs"), "one\n").unwrap();
    init_repo(repo.path());
    fs::write(repo.path().join("main.rs"), "one\nlocal\n").unwrap();
    fs::write(repo.path().join("notes.txt"), "draft\n").unwrap();
    let (_, _, events) = run_with_replies(
        home.path(),
        repo.path(),
        RunSelection::New,
        vec![
            Reply::sse(function_calls_reply(&[
                ("true", "call_idle"),
                ("printf 'one\\nlocal\\nagent\\n' > main.rs", "call_edit"),
            ])),
            Reply::sse(text_reply("Edited.")),
        ],
    );
    let changes = changes_of(&events);
    assert_eq!(changes.len(), 1);
    let (_, call_id, _, files) = &changes[0];
    assert_eq!(call_id, "call_edit");
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, "main.rs");
    assert_eq!(files[0].status, ChangeStatus::Modified);
    assert_eq!(files[0].added, 1);
    assert_eq!(files[0].removed, 0);
}

#[test]
fn revert_step_restores_the_previous_content() {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    fs::write(repo.path().join("main.rs"), "one\n").unwrap();
    init_repo(repo.path());
    let (host, outcome, _) = run_with_replies(
        home.path(),
        repo.path(),
        RunSelection::New,
        vec![
            Reply::sse(function_call_reply(
                "printf 'one\\ntwo\\n' > main.rs",
                "call_edit",
            )),
            Reply::sse(text_reply("Edited.")),
        ],
    );
    assert_eq!(
        fs::read_to_string(repo.path().join("main.rs")).unwrap(),
        "one\ntwo\n"
    );
    host.revert_step(&outcome.session_id, 1).unwrap();
    assert_eq!(
        fs::read_to_string(repo.path().join("main.rs")).unwrap(),
        "one\n"
    );
    assert!(host.events(&outcome.session_id).unwrap().iter().any(
        |stored| matches!(&stored.event, Event::Note { message, .. } if message == "reverted step 1")
    ));
    assert!(host.revert_step(&outcome.session_id, 1).is_err());
    assert!(host.revert_step(&outcome.session_id, 2).is_err());
}

#[test]
fn preview_revert_classifies_files_without_writing() {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    fs::write(repo.path().join("main.rs"), "one\n").unwrap();
    fs::write(repo.path().join("notes.txt"), "a\n").unwrap();
    init_repo(repo.path());
    let (host, outcome, _) = run_with_replies(
        home.path(),
        repo.path(),
        RunSelection::New,
        vec![
            Reply::sse(function_call_reply(
                "printf 'one\\ntwo\\n' > main.rs; printf 'b\\n' > notes.txt; printf 'new\\n' > created.txt",
                "call_edit",
            )),
            Reply::sse(text_reply("Edited.")),
        ],
    );
    fs::write(repo.path().join("notes.txt"), "a\n").unwrap();
    fs::write(repo.path().join("created.txt"), "newer\n").unwrap();

    let preview = host.preview_revert(&outcome.session_id, 1).unwrap();
    let status = |path: &str| {
        preview
            .files
            .iter()
            .find(|file| file.path == path)
            .map(|file| file.status.as_str())
            .unwrap()
    };
    assert_eq!(status("main.rs"), "restore");
    assert_eq!(status("notes.txt"), "preserve");
    assert_eq!(status("created.txt"), "overwrite");
    assert_eq!(preview.overwrite_count, 1);
    assert!(preview.can_revert);
    assert_eq!(
        fs::read_to_string(repo.path().join("main.rs")).unwrap(),
        "one\ntwo\n"
    );
    assert_eq!(
        fs::read_to_string(repo.path().join("notes.txt")).unwrap(),
        "a\n"
    );
    assert_eq!(
        fs::read_to_string(repo.path().join("created.txt")).unwrap(),
        "newer\n"
    );
    assert!(host.preview_revert(&outcome.session_id, 9).is_err());
}

#[test]
fn interactive_run_waits_for_approval_and_continues() {
    let server = FakeServer::start(vec![
        Reply::sse(bash_call_reply(
            json!({"command": "rm -f marker.txt", "description": "Remove the marker file"}),
            "call_approval",
        )),
        Reply::sse(text_reply("Removed.")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    assert_eq!(host.approval_policy().unwrap(), ApprovalPolicy::AllowAll);
    host.set_approval_policy(ApprovalPolicy::Dangerous).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    fs::write(work.path().join("marker.txt"), "x\n").unwrap();
    let mut options = base_options("remove marker", work.path(), RunSelection::New);
    options.interactive = true;
    let running = {
        let host = host.clone();
        thread::spawn(move || {
            let mut events = Vec::new();
            let outcome = host.run(options, &mut |event| events.push(event)).unwrap();
            (outcome, events)
        })
    };

    let session_id = wait_for_session(&host);
    let approval = wait_for_event(&host, &session_id, |event| match event {
        Event::ApprovalRequested { request, .. } => Some(request.clone()),
        _ => None,
    });
    assert_eq!(approval.command.as_deref(), Some("rm -f marker.txt"));
    assert_eq!(approval.risk, ApprovalRisk::High);
    let allow_once = approval
        .options
        .iter()
        .find(|option| option.action == ApprovalAction::AllowOnce)
        .unwrap()
        .id
        .clone();
    host.resolve_approval(
        &session_id,
        ApprovalResolution {
            request_id: approval.id.clone(),
            outcome: ApprovalOutcome::AllowedOnce,
            option_id: Some(allow_once),
            note: None,
        },
    )
    .unwrap();

    let (outcome, events) = running.join().unwrap();
    assert_eq!(outcome.status, "completed");
    assert!(!work.path().join("marker.txt").exists());
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::ApprovalResolved { resolution, .. }
            if resolution.outcome == ApprovalOutcome::AllowedOnce
    )));
}

#[test]
fn denied_tool_permission_blocks_bash_without_prompting() {
    let server = FakeServer::start(vec![
        Reply::sse(bash_call_reply(
            json!({"command": "rm -f marker.txt", "description": "Remove the marker file"}),
            "call_denied",
        )),
        Reply::sse(text_reply("Bash was denied.")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    host.set_tool_permission("bash", PermissionEffect::Deny)
        .unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    fs::write(work.path().join("marker.txt"), "keep\n").unwrap();
    let mut options = base_options("remove marker", work.path(), RunSelection::New);
    options.interactive = true;
    let mut events = Vec::new();
    let outcome = host.run(options, &mut |event| events.push(event)).unwrap();
    assert_eq!(outcome.status, "completed");
    assert!(work.path().join("marker.txt").exists());
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::Note { message, error: true, .. }
            if message.contains("Bash is disabled by the tool permission policy")
    )));
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::ToolFinished { status, .. } if status == "denied"
    )));
}

#[test]
fn interactive_run_waits_for_question_and_continues() {
    let question = "I need one detail.\n\n```dot-code-question\n{\"title\":\"Pick scope\",\"questions\":[{\"id\":\"scope\",\"kind\":\"single_select\",\"prompt\":\"Which target?\",\"options\":[{\"id\":\"api\",\"label\":\"API\"},{\"id\":\"cli\",\"label\":\"CLI\"}],\"required\":true}],\"allow_skip\":true}\n```";
    let server = FakeServer::start(vec![
        Reply::sse(text_reply(question)),
        Reply::sse(text_reply("Understood.")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    let mut options = base_options("ask a question", work.path(), RunSelection::New);
    options.interactive = true;
    let running = {
        let host = host.clone();
        thread::spawn(move || {
            let mut events = Vec::new();
            let outcome = host.run(options, &mut |event| events.push(event)).unwrap();
            (outcome, events)
        })
    };

    let session_id = wait_for_session(&host);
    let request = wait_for_event(&host, &session_id, |event| match event {
        Event::QuestionRequested { request, .. } => Some(request.clone()),
        _ => None,
    });
    assert_eq!(request.questions.len(), 1);
    assert_eq!(request.questions[0].id, "scope");
    host.resolve_question(
        &session_id,
        QuestionResponse {
            request_id: request.id.clone(),
            outcome: QuestionOutcome::Answered,
            answers: vec![QuestionAnswer {
                question_id: "scope".to_string(),
                selected: vec!["api".to_string()],
                text: None,
                boolean: None,
                other: None,
                skipped: false,
            }],
        },
    )
    .unwrap();

    let (outcome, events) = running.join().unwrap();
    assert_eq!(outcome.status, "completed");
    assert_eq!(outcome.reply, "Understood.");
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::QuestionResolved { response, .. }
            if response.outcome == QuestionOutcome::Answered
                && response.answers[0].selected == ["api"]
    )));
}

#[test]
fn resumed_session_continues_step_numbers() {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    fs::write(repo.path().join("main.rs"), "one\n").unwrap();
    init_repo(repo.path());
    let (host, _server) = host_with_server(
        home.path(),
        vec![
            Reply::sse(function_call_reply(
                "printf 'one\\ntwo\\n' > main.rs",
                "call_first",
            )),
            Reply::sse(text_reply("First.")),
            Reply::sse(function_call_reply(
                "printf 'one\\ntwo\\nthree\\n' > main.rs",
                "call_second",
            )),
            Reply::sse(text_reply("Second.")),
        ],
    );
    let (outcome, first) = run(&host, repo.path(), RunSelection::New);
    let (_, second) = run(
        &host,
        repo.path(),
        RunSelection::Resume(Some(outcome.session_id.clone())),
    );
    let steps: Vec<u32> = changes_of(&first)
        .into_iter()
        .chain(changes_of(&second))
        .map(|(step, _, _, _)| step)
        .collect();
    assert_eq!(steps, vec![1, 2]);
}

#[test]
fn session_storage_inside_the_repository_is_not_tracked() {
    let repo = tempfile::tempdir().unwrap();
    fs::write(repo.path().join("main.rs"), "one\n").unwrap();
    init_repo(repo.path());
    let home = repo.path().join(".dot-code");
    let (_, _, events) = run_with_replies(
        &home,
        repo.path(),
        RunSelection::New,
        vec![
            Reply::sse(function_call_reply(
                "printf 'one\\ntwo\\n' > main.rs",
                "call_edit",
            )),
            Reply::sse(text_reply("Edited.")),
        ],
    );
    let changes = changes_of(&events);
    assert_eq!(changes.len(), 1);
    let (_, _, _, files) = &changes[0];
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, "main.rs");
}

#[test]
fn sessions_outside_a_git_repository_record_private_changes() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let (_, _, events) = run_with_replies(
        home.path(),
        work.path(),
        RunSelection::New,
        vec![
            Reply::sse(function_call_reply(
                "printf 'x\\n' > file.txt",
                "call_write",
            )),
            Reply::sse(text_reply("Wrote.")),
        ],
    );
    assert!(work.path().join("file.txt").exists());
    assert_eq!(changes_of(&events).len(), 1);
    assert!(events
        .iter()
        .any(|stored| matches!(stored.event, Event::CheckpointCreated { .. })));
}

#[test]
fn recorded_patch_and_context_file_are_available_read_only() {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    fs::write(repo.path().join("main.rs"), "one\n").unwrap();
    init_repo(repo.path());
    let (host, outcome, events) = run_with_replies(
        home.path(),
        repo.path(),
        RunSelection::New,
        vec![
            Reply::sse(function_call_reply(
                "printf 'two\\n\\nthree\\n' > main.rs",
                "call_edit",
            )),
            Reply::sse(text_reply("Edited.")),
        ],
    );
    let changes = changes_of(&events);
    assert_eq!(changes.len(), 1);
    let (step, _, _, _) = &changes[0];

    let mut patch = String::new();
    let mut offset = 0;
    loop {
        let chunk = host
            .read_patch(&outcome.session_id, *step, offset, 17)
            .unwrap();
        assert!(chunk.text.len() <= 17);
        patch.push_str(&chunk.text);
        offset = chunk.next_offset;
        if chunk.eof {
            break;
        }
    }
    assert!(patch.starts_with("diff --git a/main.rs b/main.rs\n"));
    assert!(patch.contains("-one"), "{patch}");
    assert!(patch.contains("+two"), "{patch}");
    assert!(patch.contains("+three"), "{patch}");
    assert!(host
        .read_patch(&outcome.session_id, *step + 1, 0, 64)
        .is_err());

    let mut context_text = String::new();
    let mut offset = 0;
    let context_path = loop {
        let chunk = host.read_context(&outcome.session_id, offset, 13).unwrap();
        context_text.push_str(&chunk.text);
        offset = chunk.next_offset;
        if chunk.eof {
            break chunk.path;
        }
    };
    assert!(Path::new(&context_path).is_file());
    assert!(Path::new(&context_path).ends_with("context.json"));
    let context: Value = serde_json::from_str(&context_text).unwrap();
    assert!(context["items"]
        .as_array()
        .is_some_and(|items| !items.is_empty()));
    assert!(host.read_context("missing-session", 0, 64).is_err());
}

#[test]
fn custom_connections_defaults_and_oauth_sign_out_use_host_store() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();

    assert!(host
        .save_custom_connection("gateway", "not-a-url", "GATEWAY_API_KEY")
        .is_err());
    assert!(host
        .save_custom_connection("gateway", "http://127.0.0.1:9000/v1", "1BAD")
        .is_err());
    assert!(host
        .save_custom_connection("openai", "http://127.0.0.1:9000/v1", "GATEWAY_API_KEY")
        .is_err());
    let message = host
        .save_custom_connection("gateway", "http://127.0.0.1:9000/v1", "GATEWAY_API_KEY")
        .unwrap();
    assert!(message.contains("openai-chat"));
    host.save_custom_connection("backup", "http://127.0.0.1:9001/v1", "BACKUP_API_KEY")
        .unwrap();
    assert!(host
        .save_custom_connection("gateway", "http://127.0.0.1:9000/v1", "GATEWAY_API_KEY")
        .is_err());

    let profiles = host.profiles().unwrap();
    let gateway = profiles
        .iter()
        .find(|profile| profile.name == "gateway")
        .unwrap();
    assert!(!gateway.built_in);
    assert!(gateway.saved);
    assert!(!gateway.default);
    assert_eq!(gateway.provider, ProviderKind::Chat);
    assert_eq!(gateway.api_key_env.as_deref(), Some("GATEWAY_API_KEY"));
    assert!(!gateway.credential_ready);

    host.set_default_connection("gateway").unwrap();
    assert_eq!(
        host.status().unwrap().default_connection.as_deref(),
        Some("gateway")
    );
    let session = host.create_session(work.path()).unwrap();
    assert_eq!(session.connection.as_deref(), Some("gateway"));
    assert!(session.model.is_empty());

    host.save_api_key("gateway", "offline-gateway-secret")
        .unwrap();
    let profiles = host.profiles().unwrap();
    let gateway = profiles
        .iter()
        .find(|profile| profile.name == "gateway")
        .unwrap();
    assert!(gateway.credential_ready);
    assert_eq!(gateway.credential, "saved GATEWAY_API_KEY");
    assert!(!fs::read_to_string(home.path().join("config.json"))
        .unwrap()
        .contains("offline-gateway-secret"));

    host.set_default_connection("openai").unwrap();
    host.select_model("gateway", "model-x", false).unwrap();
    assert_eq!(
        host.status().unwrap().default_connection.as_deref(),
        Some("openai")
    );
    host.logout(Some("gateway")).unwrap();
    assert!(host
        .profiles()
        .unwrap()
        .iter()
        .all(|profile| profile.name != "gateway"));
    assert!(!fs::read_to_string(home.path().join("auth.json"))
        .unwrap()
        .contains("offline-gateway-secret"));

    let oauth_home = tempfile::tempdir().unwrap();
    let oauth_host = Host::at(oauth_home.path().to_path_buf()).unwrap();
    fs::write(
        oauth_home.path().join("config.json"),
        serde_json::to_vec_pretty(&json!({
            "version": 1,
            "default_connection": "chatgpt",
            "connections": {
                "chatgpt": {
                    "provider": "openai-responses",
                    "api_base": "https://api.openai.com/v1",
                    "model": "gpt-chat",
                    "oauth": "chatgpt"
                }
            }
        }))
        .unwrap(),
    )
    .unwrap();
    fs::write(
        oauth_home.path().join("auth.json"),
        serde_json::to_vec_pretty(&json!({
            "version": 1,
            "oauth": {
                "chatgpt": {
                    "access_token": "offline-access",
                    "refresh_token": "offline-refresh",
                    "expires_at": 4_000_000_000_i64,
                    "client_id": "offline-client",
                    "account_id": "offline-account",
                    "email": "dev@example.com"
                }
            },
            "active_oauth": "chatgpt"
        }))
        .unwrap(),
    )
    .unwrap();
    let profiles = oauth_host.profiles().unwrap();
    let chatgpt = profiles
        .iter()
        .find(|profile| profile.name == "chatgpt")
        .unwrap();
    assert!(chatgpt.credential_ready);
    assert_eq!(chatgpt.oauth_account.as_deref(), Some("dev@example.com"));
    assert_eq!(
        oauth_host.status().unwrap().oauth[0].email.as_deref(),
        Some("dev@example.com")
    );
    let message = oauth_host.logout(Some("chatgpt")).unwrap();
    assert!(message.contains("Removed saved credentials"));
    assert!(oauth_host
        .profiles()
        .unwrap()
        .iter()
        .all(|profile| profile.name != "chatgpt"));
    assert!(oauth_host.status().unwrap().oauth.is_empty());
    assert!(!fs::read_to_string(oauth_home.path().join("auth.json"))
        .unwrap()
        .contains("dev@example.com"));
}

fn update_connection(home: &Path, service: &str, patch: Value) {
    let path = home.join("config.json");
    let mut config: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let connection = config["connections"][service].as_object_mut().unwrap();
    for (key, value) in patch.as_object().unwrap() {
        connection.insert(key.clone(), value.clone());
    }
    fs::write(&path, serde_json::to_vec_pretty(&config).unwrap()).unwrap();
}

fn update_config(home: &Path, patch: Value) {
    let path = home.join("config.json");
    let mut config: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let object = config.as_object_mut().unwrap();
    for (key, value) in patch.as_object().unwrap() {
        object.insert(key.clone(), value.clone());
    }
    fs::write(&path, serde_json::to_vec_pretty(&config).unwrap()).unwrap();
}

fn read_context(home: &Path, session_id: &str) -> Value {
    serde_json::from_str(
        &fs::read_to_string(home.join("sessions").join(session_id).join("context.json")).unwrap(),
    )
    .unwrap()
}

fn responses_refusal_reply(text: &str) -> String {
    let item = json!({
        "type": "message",
        "role": "assistant",
        "content": [{"type": "refusal", "refusal": text}]
    });
    sse_events(&[
        (
            "response.output_item.done",
            json!({"type": "response.output_item.done", "item": item.clone()}),
        ),
        (
            "response.completed",
            json!({
                "type": "response.completed",
                "response": {
                    "output": [item],
                    "usage": {"input_tokens": 12, "output_tokens": 0}
                }
            }),
        ),
    ])
}

fn responses_incomplete_reply(text: &str) -> String {
    let item = json!({
        "type": "message",
        "role": "assistant",
        "content": [{"type": "output_text", "text": text}]
    });
    sse_events(&[
        (
            "response.output_text.delta",
            json!({"type": "response.output_text.delta", "delta": text}),
        ),
        (
            "response.incomplete",
            json!({
                "type": "response.incomplete",
                "response": {
                    "status": "incomplete",
                    "incomplete_details": {"reason": "max_output_tokens"},
                    "output": [item],
                    "usage": {
                        "input_tokens": 10,
                        "output_tokens": 2,
                        "input_tokens_details": {"cached_tokens": 0}
                    }
                }
            }),
        ),
    ])
}

fn anthropic_reply(text: &str, stop_reason: &str) -> String {
    sse_events(&[
        (
            "message_start",
            json!({
                "type": "message_start",
                "message": {"usage": {"input_tokens": 10, "cache_read_input_tokens": 0}}
            }),
        ),
        (
            "content_block_start",
            json!({
                "type": "content_block_start",
                "index": 0,
                "content_block": {"type": "text", "text": ""}
            }),
        ),
        (
            "content_block_delta",
            json!({
                "type": "content_block_delta",
                "index": 0,
                "delta": {"type": "text_delta", "text": text}
            }),
        ),
        (
            "message_delta",
            json!({
                "type": "message_delta",
                "delta": {"stop_reason": stop_reason},
                "usage": {"output_tokens": 2}
            }),
        ),
        ("message_stop", json!({"type": "message_stop"})),
    ])
}

fn chat_reply(text: &str, finish_reason: &str) -> String {
    sse_data(&[
        json!({"choices": [{"delta": {"content": text}}]}),
        json!({
            "choices": [{"delta": {}, "finish_reason": finish_reason}],
            "usage": {"prompt_tokens": 7, "completion_tokens": 2}
        }),
    ])
}

#[test]
fn incomplete_response_keeps_partial_text_and_appends_truncation_note() {
    let server = FakeServer::start(vec![
        Reply::sse(responses_incomplete_reply("Partial answer")),
        Reply::sse(text_reply("Finished answer.")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "gpt-4o",
    );
    let mut events = Vec::new();
    let outcome = host
        .run(
            base_options("truncate this", work.path(), RunSelection::New),
            &mut |event| events.push(event),
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    assert_eq!(outcome.reply, "Finished answer.");
    assert_eq!(server.requests().len(), 2);
    let context = read_context(home.path(), &outcome.session_id);
    let serialized = context.to_string();
    assert!(serialized.contains("Partial answer"));
    assert!(serialized.contains("[harness] the model response was truncated"));
    assert!(serialized.contains("max_output_tokens"));
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::Note { message, .. }
            if message.contains("truncated") && message.contains("max_output_tokens")
    )));
    let second_request: Value = serde_json::from_str(&server.requests()[1].body).unwrap();
    assert!(second_request["input"]
        .to_string()
        .contains("the model response was truncated"));
}

#[test]
fn anthropic_and_chat_length_stops_save_partial_and_note_truncation() {
    let anthropic_server = FakeServer::start(vec![
        Reply::sse(anthropic_reply("Cut off Claude", "max_tokens")),
        Reply::sse(anthropic_reply("Done Claude", "end_turn")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "anthropic",
        ProviderKind::Anthropic,
        &anthropic_server.v1(),
        "claude-test",
    );
    let anthropic = host
        .run(
            base_options("truncate anthropic", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(anthropic.status, "completed");
    assert_eq!(anthropic.reply, "Done Claude");
    assert_eq!(anthropic_server.requests().len(), 2);
    let anthropic_context = read_context(home.path(), &anthropic.session_id).to_string();
    assert!(anthropic_context.contains("Cut off Claude"));
    assert!(anthropic_context.contains("the model response was truncated"));
    assert!(anthropic_context.contains("max_tokens"));

    let chat_server = FakeServer::start(vec![
        Reply::sse(chat_reply("Cut off Chat", "length")),
        Reply::sse(chat_reply("Done Chat", "stop")),
    ]);
    let chat_home = tempfile::tempdir().unwrap();
    let chat_host = Host::at(chat_home.path().to_path_buf()).unwrap();
    login_local(
        &chat_host,
        "chat",
        ProviderKind::Chat,
        &chat_server.v1(),
        "chat-test",
    );
    let chat = chat_host
        .run(
            base_options("truncate chat", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(chat.status, "completed");
    assert_eq!(chat.reply, "Done Chat");
    assert_eq!(chat_server.requests().len(), 2);
    let chat_context = read_context(chat_home.path(), &chat.session_id).to_string();
    assert!(chat_context.contains("Cut off Chat"));
    assert!(chat_context.contains("the model response was truncated"));
    assert!(chat_context.contains("length"));
}

#[test]
fn refusal_discards_the_turn_and_finishes_with_refused_status() {
    let server = FakeServer::start(vec![
        Reply::sse(responses_refusal_reply("I cannot help with that.")),
        Reply::sse(text_reply("Must not be requested.")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "gpt-4o",
    );
    let mut events = Vec::new();
    let outcome = host
        .run(
            base_options("refuse this", work.path(), RunSelection::New),
            &mut |event| events.push(event),
        )
        .unwrap();
    assert_eq!(outcome.status, "refused");
    assert_eq!(outcome.reply, "refused by safety classifier");
    assert!(outcome.error.is_none());
    assert_eq!(server.requests().len(), 1);
    let context = read_context(home.path(), &outcome.session_id);
    assert_eq!(context["items"].as_array().unwrap().len(), 1);
    assert!(!context.to_string().contains("cannot help"));
    assert_eq!(host.sessions().unwrap()[0].status, "refused");
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::Note { message, .. } if message == "refused by safety classifier"
    )));
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::TurnFinished { status, .. } if status == "refused"
    )));
}

#[test]
fn anthropic_refusal_stop_reason_discards_the_turn() {
    let server = FakeServer::start(vec![
        Reply::sse(anthropic_reply("I must decline.", "refusal")),
        Reply::sse(anthropic_reply("Must not be requested.", "end_turn")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "anthropic",
        ProviderKind::Anthropic,
        &server.v1(),
        "claude-test",
    );
    let outcome = host
        .run(
            base_options("refuse anthropic", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(outcome.status, "refused");
    assert_eq!(outcome.reply, "refused by safety classifier");
    assert_eq!(server.requests().len(), 1);
    let context = read_context(home.path(), &outcome.session_id);
    assert_eq!(context["items"].as_array().unwrap().len(), 1);
    assert!(!context.to_string().contains("must decline"));
}

#[test]
fn chat_empty_refusal_field_is_not_a_refusal() {
    let server = FakeServer::start(vec![Reply::sse(sse_data(&[
        json!({"choices": [{"delta": {"content": "Hello", "refusal": ""}}]}),
        json!({
            "choices": [{"delta": {"refusal": ""}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 7, "completion_tokens": 2}
        }),
    ]))]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(&host, "chat", ProviderKind::Chat, &server.v1(), "chat-test");
    let outcome = host
        .run(
            base_options("greet chat", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    assert_eq!(outcome.reply, "Hello");
}

#[test]
fn chat_empty_refusal_content_part_is_not_a_refusal() {
    let server = FakeServer::start(vec![Reply::sse(sse_data(&[
        json!({"choices": [{"delta": {"content": [
            {"type": "refusal", "refusal": ""},
            {"type": "text", "text": "Hello"}
        ]}}]}),
        json!({
            "choices": [{"delta": {}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 7, "completion_tokens": 2}
        }),
    ]))]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(&host, "chat", ProviderKind::Chat, &server.v1(), "chat-test");
    let outcome = host
        .run(
            base_options("greet chat", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    assert_eq!(outcome.reply, "Hello");
}

#[test]
fn chat_content_filter_discards_the_turn() {
    let server = FakeServer::start(vec![
        Reply::sse(chat_reply("I cannot help.", "content_filter")),
        Reply::sse(chat_reply("Must not be requested.", "stop")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(&host, "chat", ProviderKind::Chat, &server.v1(), "chat-test");
    let outcome = host
        .run(
            base_options("refuse chat", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(outcome.status, "refused");
    assert_eq!(outcome.reply, "refused by safety classifier");
    assert_eq!(server.requests().len(), 1);
    let context = read_context(home.path(), &outcome.session_id);
    assert_eq!(context["items"].as_array().unwrap().len(), 1);
    assert!(!context.to_string().contains("cannot help"));
}

#[test]
fn stream_resumes_after_idle_gap_without_reconnecting() {
    let first_chunk = sse_events(&[(
        "response.output_text.delta",
        json!({"type": "response.output_text.delta", "delta": "Hello "}),
    )]);
    let second_chunk = sse_events(&[
        (
            "response.output_text.delta",
            json!({"type": "response.output_text.delta", "delta": "world."}),
        ),
        (
            "response.completed",
            json!({
                "type": "response.completed",
                "response": {
                    "status": "completed",
                    "output": [{
                        "type": "message",
                        "role": "assistant",
                        "content": [{"type": "output_text", "text": "Hello world."}]
                    }],
                    "usage": {"input_tokens": 9, "output_tokens": 2}
                }
            }),
        ),
    ]);
    let reply = Reply::sse_chunks(vec![
        (Duration::ZERO, first_chunk),
        (Duration::from_millis(130), second_chunk),
    ]);
    let server = FakeServer::start(vec![reply]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "gpt-4o",
    );
    update_connection(home.path(), "local", json!({"stream_idle_timeout_ms": 300}));
    let outcome = host
        .run(
            base_options("resume after pause", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    assert_eq!(outcome.reply, "Hello world.");
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn keepalive_only_stream_reconnects() {
    let mut chunks = Vec::new();
    chunks.push((Duration::ZERO, ": keepalive\n\n".to_string()));
    for _ in 0..11 {
        chunks.push((Duration::from_millis(60), ": keepalive\n\n".to_string()));
    }
    let server = FakeServer::start(vec![
        Reply::sse_chunks(chunks),
        Reply::sse(text_reply("Recovered after keepalive")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "gpt-4o",
    );
    update_connection(home.path(), "local", json!({"stream_idle_timeout_ms": 100}));
    let mut events = Vec::new();
    let outcome = host
        .run(
            base_options("keepalive only", work.path(), RunSelection::New),
            &mut |event| events.push(event),
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    assert_eq!(outcome.reply, "Recovered after keepalive");
    assert_eq!(server.requests().len(), 2);
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::Note { message, .. } if message.contains("reconnecting model stream")
    )));
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::ReconnectChanged {
            status,
            ..
        } if status.phase == ReconnectPhase::Disconnected
            && status.stage == ReconnectStage::Stream
            && status.attempt == 1
            && status.max_attempts == 5
            && status.resumes_turn
            && status.can_cancel
    )));
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::ReconnectChanged {
            status,
            ..
        } if status.phase == ReconnectPhase::Reconnecting
            && status.attempt == 1
            && status.max_attempts == 5
    )));
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::ReconnectChanged {
            status,
            ..
        } if status.phase == ReconnectPhase::Recovered
            && status.stage == ReconnectStage::Stream
            && status.resumes_turn
    )));
    assert!(!host
        .events(&outcome.session_id)
        .unwrap()
        .iter()
        .any(|stored| matches!(&stored.event, Event::ReconnectChanged { .. })));
}

#[test]
fn cancelling_during_reconnect_records_a_cancelled_status() {
    let server = FakeServer::start(vec![
        Reply {
            status: 429,
            headers: vec![
                ("Content-Type".to_string(), "application/json".to_string()),
                ("Retry-After".to_string(), "10".to_string()),
            ],
            body: r#"{"error":{"message":"slow down","code":"rate_limit"}}"#.to_string(),
            chunks: None,
        },
        Reply::sse(text_reply("Must not be requested.")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "gpt-4o",
    );
    let cancel = CancelToken::new();
    let signal = cancel.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        signal.cancel();
    });
    let mut options = base_options("cancel reconnect", work.path(), RunSelection::New);
    options.cancel = cancel;
    let mut events = Vec::new();
    let outcome = host.run(options, &mut |event| events.push(event)).unwrap();
    assert_eq!(outcome.status, "cancelled");
    assert_eq!(server.requests().len(), 1);
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::ReconnectChanged {
            status,
            ..
        } if status.phase == ReconnectPhase::Cancelled
            && status.stage == ReconnectStage::Request
            && !status.resumes_turn
            && !status.can_cancel
    )));
}

#[test]
fn stream_break_and_idle_timeout_reconnect() {
    let server = FakeServer::start(vec![
        Reply::sse(sse_events(&[(
            "response.output_text.delta",
            json!({"type": "response.output_text.delta", "delta": "Partial"}),
        )])),
        Reply::sse(text_reply("Completed after break")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "gpt-4o",
    );
    let outcome = host
        .run(
            base_options("stream break", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    assert_eq!(outcome.reply, "Completed after break");
    assert_eq!(server.requests().len(), 2);

    let slow = Reply::sse_chunks(vec![
        (
            Duration::ZERO,
            sse_events(&[(
                "response.output_text.delta",
                json!({"type": "response.output_text.delta", "delta": "Late"}),
            )]),
        ),
        (
            Duration::from_millis(250),
            sse_events(&[(
                "response.output_text.delta",
                json!({"type": "response.output_text.delta", "delta": " too late"}),
            )]),
        ),
    ]);
    let idle_server = FakeServer::start(vec![
        slow,
        Reply::sse(text_reply("Completed after idle timeout")),
    ]);
    let idle_home = tempfile::tempdir().unwrap();
    let idle_host = Host::at(idle_home.path().to_path_buf()).unwrap();
    login_local(
        &idle_host,
        "local",
        ProviderKind::Responses,
        &idle_server.v1(),
        "gpt-4o",
    );
    update_connection(
        idle_home.path(),
        "local",
        json!({"stream_idle_timeout_ms": 150}),
    );
    let idle = idle_host
        .run(
            base_options("idle timeout", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(idle.status, "completed");
    assert_eq!(idle.reply, "Completed after idle timeout");
    assert_eq!(idle_server.requests().len(), 2);
}

#[test]
fn retry_after_controls_request_backoff_and_400_is_not_retried() {
    let server = FakeServer::start(vec![
        Reply {
            status: 500,
            headers: vec![
                ("Content-Type".to_string(), "application/json".to_string()),
                ("Retry-After".to_string(), "0.3".to_string()),
            ],
            body: r#"{"error":{"message":"server error","code":"server_error"}}"#.to_string(),
            chunks: None,
        },
        Reply {
            status: 429,
            headers: vec![
                ("Content-Type".to_string(), "application/json".to_string()),
                ("Retry-After".to_string(), "0.25".to_string()),
            ],
            body: r#"{"error":{"message":"slow down","code":"rate_limit_exceeded"}}"#.to_string(),
            chunks: None,
        },
        Reply::sse(text_reply("Recovered with backoff")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "gpt-4o",
    );
    let outcome = host
        .run(
            base_options("backoff", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    assert_eq!(outcome.reply, "Recovered with backoff");
    let requests = server.requests();
    assert_eq!(requests.len(), 3);
    assert!(requests[1].at.duration_since(requests[0].at) >= Duration::from_millis(250));
    assert!(requests[2].at.duration_since(requests[1].at) >= Duration::from_millis(200));

    let bad_server = FakeServer::start(vec![
        Reply {
            status: 400,
            headers: vec![("Content-Type".to_string(), "application/json".to_string())],
            body: r#"{"error":{"message":"invalid schema in edited transcript","code":"invalid_request_error"}}"#
                .to_string(),
            chunks: None,
        },
        Reply::sse(text_reply("Must not be requested.")),
    ]);
    let bad_home = tempfile::tempdir().unwrap();
    let bad_host = Host::at(bad_home.path().to_path_buf()).unwrap();
    login_local(
        &bad_host,
        "local",
        ProviderKind::Responses,
        &bad_server.v1(),
        "gpt-4o",
    );
    let bad = bad_host
        .run(
            base_options("bad request", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(bad.status, "error");
    assert_eq!(bad_server.requests().len(), 1);
}

#[test]
fn request_and_stream_retry_budgets_are_separate() {
    let request_server = FakeServer::start(vec![
        Reply {
            status: 500,
            headers: vec![("Content-Type".to_string(), "application/json".to_string())],
            body: r#"{"error":{"message":"still failing","code":"server_error"}}"#.to_string(),
            chunks: None,
        },
        Reply {
            status: 500,
            headers: vec![("Content-Type".to_string(), "application/json".to_string())],
            body: r#"{"error":{"message":"still failing","code":"server_error"}}"#.to_string(),
            chunks: None,
        },
        Reply::sse(text_reply("Must not be requested.")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &request_server.v1(),
        "gpt-4o",
    );
    update_connection(home.path(), "local", json!({"request_max_retries": 1}));
    let mut request_events = Vec::new();
    let request_outcome = host
        .run(
            base_options("request budget", work.path(), RunSelection::New),
            &mut |event| request_events.push(event),
        )
        .unwrap();
    assert_eq!(request_outcome.status, "error");
    assert_eq!(request_server.requests().len(), 2);
    assert!(request_events.iter().any(|stored| matches!(
        &stored.event,
        Event::ReconnectChanged {
            status,
            ..
        } if status.phase == ReconnectPhase::Failed
            && status.stage == ReconnectStage::Request
            && status.attempt == 1
            && status.max_attempts == 1
            && !status.resumes_turn
    )));

    let partial = sse_events(&[(
        "response.output_text.delta",
        json!({"type": "response.output_text.delta", "delta": "cut"}),
    )]);
    let stream_server = FakeServer::start(vec![
        Reply::sse(partial.clone()),
        Reply::sse(partial),
        Reply::sse(text_reply("Must not be requested.")),
    ]);
    let stream_home = tempfile::tempdir().unwrap();
    let stream_host = Host::at(stream_home.path().to_path_buf()).unwrap();
    login_local(
        &stream_host,
        "local",
        ProviderKind::Responses,
        &stream_server.v1(),
        "gpt-4o",
    );
    update_connection(
        stream_home.path(),
        "local",
        json!({"stream_max_retries": 1}),
    );
    let stream_outcome = stream_host
        .run(
            base_options("stream budget", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(stream_outcome.status, "error");
    assert_eq!(stream_server.requests().len(), 2);
}

#[test]
fn context_window_catalog_and_status_line_use_provider_input_tokens() {
    let server = FakeServer::start(vec![Reply::json(
        json!({"data": [{"id": "gpt-4o", "display_name": "GPT-4o"}]}),
    )]);
    let home = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "gpt-4o",
    );
    let models = host.models(None).unwrap();
    assert_eq!(models[0].context_window, Some(128_000));

    let status_server = FakeServer::start(vec![
        Reply::sse(function_call_reply("true", "call_status")),
        Reply::sse(text_reply("Status recorded.")),
    ]);
    let status_home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let status_host = Host::at(status_home.path().to_path_buf()).unwrap();
    login_local(
        &status_host,
        "local",
        ProviderKind::Responses,
        &status_server.v1(),
        "test-model",
    );
    update_connection(status_home.path(), "local", json!({"context_window": 5000}));
    let mut events = Vec::new();
    let outcome = status_host
        .run(
            base_options("status line", work.path(), RunSelection::New),
            &mut |event| events.push(event),
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    let context = read_context(status_home.path(), &outcome.session_id);
    assert!(context
        .to_string()
        .contains("[harness] turn 1 | context 12 / 5000 tokens"));
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::UsageUpdated {
            context_tokens: 12,
            context_window: Some(5000),
            ..
        }
    )));
    let details = events
        .iter()
        .rev()
        .find_map(|stored| match &stored.event {
            Event::UsageUpdated {
                context: Some(details),
                ..
            } => Some(details),
            _ => None,
        })
        .expect("usage details");
    assert_eq!(details.free_tokens, Some(4980));
    assert_eq!(details.cache_read_tokens, 3);
    assert_eq!(details.compaction_threshold_tokens, Some(5000));
    assert!(!details.manual_compaction_available);
    assert_ne!(details.estimated_tokens, 12);
    assert!(details.breakdown.system_tokens > 0);
    assert!(details.breakdown.tool_schema_tokens > 0);
    assert!(details.breakdown.message_tokens > 0);
    assert_eq!(
        details.estimated_tokens,
        details.breakdown.system_tokens
            + details.breakdown.tool_schema_tokens
            + details.breakdown.tool_result_tokens
            + details.breakdown.message_tokens
            + details.breakdown.image_tokens
    );
    assert_eq!(details.tokens_source, ContextTokenSource::ProviderUsage);
}

#[test]
fn model_list_context_window_beats_catalog_and_manual_override_refreshes_sessions() {
    let model = "opencode-go/deepseek-v4.1-flash-eco-1214";
    let server = FakeServer::start(vec![Reply::json(json!({
        "data": [{"id": model, "context_window": 1_048_000}]
    }))]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(&host, "local", ProviderKind::Chat, &server.v1(), model);

    let models = host.models(None).unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].context_window, Some(1_048_000));

    let created = host.create_session(work.path()).unwrap();
    assert_eq!(created.context_window, Some(1_048_000));
    assert_eq!(
        created.context_window_source,
        Some(ContextWindowSource::Model)
    );

    let session_path = home
        .path()
        .join("sessions")
        .join(&created.id)
        .join("session.json");
    let mut stored: Value =
        serde_json::from_str(&fs::read_to_string(&session_path).unwrap()).unwrap();
    stored["context_window"] = json!(128_000);
    stored["context_window_source"] = Value::Null;
    fs::write(&session_path, serde_json::to_vec_pretty(&stored).unwrap()).unwrap();

    let refreshed = host
        .sessions()
        .unwrap()
        .into_iter()
        .find(|meta| meta.id == created.id)
        .unwrap();
    assert_eq!(refreshed.context_window, Some(1_048_000));
    assert_eq!(
        refreshed.context_window_source,
        Some(ContextWindowSource::Model)
    );

    update_connection(home.path(), "local", json!({"context_window": 5000}));
    let overridden = host
        .sessions()
        .unwrap()
        .into_iter()
        .find(|meta| meta.id == created.id)
        .unwrap();
    assert_eq!(overridden.context_window, Some(5000));
    assert_eq!(
        overridden.context_window_source,
        Some(ContextWindowSource::Manual)
    );
}

#[test]
fn switching_model_updates_session_context_window_from_model_list() {
    let first = "opencode-go/deepseek-v4.1-flash-eco-1214";
    let second = "opencode-go/other-model";
    let server = FakeServer::start(vec![Reply::json(json!({
        "data": [
            {"id": first, "context_window": 1_048_000},
            {"id": second, "context_window": 200_000}
        ]
    }))]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(&host, "local", ProviderKind::Chat, &server.v1(), first);
    host.models(None).unwrap();

    let created = host.create_session(work.path()).unwrap();
    assert_eq!(created.context_window, Some(1_048_000));
    let updated = host
        .set_session_model(&created.id, "local", second)
        .unwrap();
    assert_eq!(updated.model, second);
    assert_eq!(updated.context_window, Some(200_000));
    assert_eq!(
        updated.context_window_source,
        Some(ContextWindowSource::Model)
    );
    let back = host.set_session_model(&created.id, "local", first).unwrap();
    assert_eq!(back.context_window, Some(1_048_000));
}

#[test]
fn unknown_model_has_no_context_window_and_estimated_usage_is_marked() {
    let server = FakeServer::start(vec![
        Reply::json(json!({"data": [{"id": "vendor/unknown-model"}]})),
        Reply::sse(sse_events(&[(
            "response.completed",
            json!({
                "type": "response.completed",
                "response": {
                    "output": [{
                        "type": "message",
                        "role": "assistant",
                        "content": [{"type": "output_text", "text": "好的"}]
                    }],
                    "usage": {"input_tokens": 0, "output_tokens": 0}
                }
            }),
        )])),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "vendor/unknown-model",
    );
    let models = host.models(None).unwrap();
    assert_eq!(models[0].context_window, None);

    let created = host.create_session(work.path()).unwrap();
    assert_eq!(created.context_window, None);
    assert_eq!(created.context_window_source, None);

    let mut events = Vec::new();
    let outcome = host
        .run(
            base_options(
                "请解释这个上下文估算在中文文本中的行为",
                work.path(),
                RunSelection::New,
            ),
            &mut |event| events.push(event),
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    let (context_tokens, context_window, details) = events
        .iter()
        .rev()
        .find_map(|stored| match &stored.event {
            Event::UsageUpdated {
                context_tokens,
                context_window,
                context: Some(details),
                ..
            } => Some((*context_tokens, *context_window, details.clone())),
            _ => None,
        })
        .expect("usage details");
    assert_eq!(context_window, None);
    assert_eq!(details.tokens_source, ContextTokenSource::Estimated);
    assert_eq!(context_tokens, details.estimated_tokens);
    assert!(details.free_tokens.is_none());
    assert!(details.compaction_threshold_tokens.is_none());
}

#[test]
fn over_window_session_compacts_with_summary_and_continues() {
    let server = FakeServer::start(vec![
        Reply::sse(function_call_reply("seq 1 4000", "call_big")),
        Reply::sse(text_reply("Summary of early work.")),
        Reply::sse(text_reply("Finished after summary.")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    update_connection(home.path(), "local", json!({"context_window": 500}));
    let mut events = Vec::new();
    let outcome = host
        .run(
            base_options("original task marker", work.path(), RunSelection::New),
            &mut |event| events.push(event),
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    assert_eq!(outcome.reply, "Finished after summary.");
    let requests = server.requests();
    assert_eq!(requests.len(), 3);
    assert!(requests[1].body.contains("summarization assistant"));
    assert!(requests[1].body.contains("seq 1 4000"));
    let compacted_request: Value = serde_json::from_str(&requests[2].body).unwrap();
    let compacted_input = compacted_request["input"].to_string();
    assert!(compacted_input.contains("compacted into the following summary"));
    assert!(compacted_input.contains("Summary of early work."));
    assert!(compacted_input.contains("original task marker"));
    assert!(!compacted_input.contains("seq 1 4000"));
    let context = read_context(home.path(), &outcome.session_id);
    assert!(context
        .to_string()
        .contains("compacted into the following summary"));
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::Note { message, .. } if message.contains("compacted context")
    )));
}

#[test]
fn overflow_400_compacts_and_continues() {
    let long_answer = "A".repeat(4000);
    let server = FakeServer::start(vec![
        Reply::sse(text_reply(&long_answer)),
        Reply {
            status: 400,
            headers: vec![("Content-Type".to_string(), "application/json".to_string())],
            body: json!({
                "error": {
                    "message": "This model's maximum context length is exceeded (context_length_exceeded)",
                    "code": "context_length_exceeded"
                }
            })
            .to_string(),
            chunks: None,
        },
        Reply::sse(text_reply("short summary")),
        Reply::sse(text_reply("Final after overflow")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "gpt-4o",
    );
    let first = host
        .run(
            base_options("first task", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(first.status, "completed");
    let second = host
        .run(
            base_options("second task", work.path(), RunSelection::Continue),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(second.status, "completed");
    assert_eq!(second.reply, "Final after overflow");
    let requests = server.requests();
    assert_eq!(requests.len(), 4);
    assert!(requests[2].body.contains("summarization assistant"));
    let final_request: Value = serde_json::from_str(&requests[3].body).unwrap();
    let final_input = final_request["input"].to_string();
    assert!(final_input.contains("compacted into the following summary"));
    assert!(final_input.contains("short summary"));
    assert!(!final_input.contains(&long_answer));
}

#[test]
fn failed_summary_returns_context_full_and_preserves_original_context() {
    let server = FakeServer::start(vec![
        Reply::sse(function_call_reply("seq 1 4000", "call_big")),
        Reply::sse(responses_refusal_reply("I cannot summarize that.")),
        Reply::sse(text_reply("Must not be requested.")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    update_connection(home.path(), "local", json!({"context_window": 500}));
    let mut events = Vec::new();
    let outcome = host
        .run(
            base_options("keep original task", work.path(), RunSelection::New),
            &mut |event| events.push(event),
        )
        .unwrap();
    assert_eq!(outcome.status, "context_full");
    assert!(outcome
        .error
        .as_deref()
        .is_some_and(|error| error.contains("context")));
    assert_eq!(server.requests().len(), 2);
    let context = read_context(home.path(), &outcome.session_id);
    let serialized = context.to_string();
    assert!(serialized.contains("keep original task"));
    assert!(serialized.contains("call_big"));
    assert!(serialized.contains("function_call_output"));
    assert!(serialized.contains("seq 1 4000"));
    assert!(!serialized.contains("compacted into the following summary"));
    assert_eq!(host.sessions().unwrap()[0].status, "context_full");
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::Note { message, .. } if message.contains("compaction failed")
    )));
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::TurnFinished { status, .. } if status == "context_full"
    )));
}

#[test]
fn corrupt_context_reports_one_rejection_note_and_restores_last_good() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let corrupt = write_context_command(home.path(), "not json");
    let server = FakeServer::start(vec![
        Reply::sse(function_call_reply(&corrupt, "call_corrupt")),
        Reply::sse(function_call_reply("true", "call_after")),
        Reply::sse(text_reply("Recovered after rejection.")),
    ]);
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "gpt-4o",
    );
    let mut events = Vec::new();
    let outcome = host
        .run(
            base_options("corrupt context", work.path(), RunSelection::New),
            &mut |event| events.push(event),
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    assert_eq!(outcome.reply, "Recovered after rejection.");
    let requests = server.requests();
    assert_eq!(requests.len(), 3);
    for request in &requests[1..] {
        assert_eq!(
            request.body.matches("context edit rejected").count(),
            1,
            "{}",
            request.body
        );
    }
    let context = read_context(home.path(), &outcome.session_id);
    assert_eq!(
        context.to_string().matches("context edit rejected").count(),
        1
    );
    let session_dir = home.path().join("sessions").join(&outcome.session_id);
    let last_good: Value = serde_json::from_str(
        &fs::read_to_string(session_dir.join("context.last-good.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(last_good, context);
    assert_eq!(
        events
            .iter()
            .filter(|stored| matches!(
                &stored.event,
                Event::ContextEdited {
                    accepted: false,
                    ..
                }
            ))
            .count(),
        1
    );
}

#[test]
fn unpaired_tool_error_repairs_and_retries_once() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let poisoned = json!({
        "version": 1,
        "items": [
            {
                "type": "function_call",
                "call_id": "call_1",
                "name": "bash",
                "arguments": "{\"command\":\"true\"}"
            },
            {
                "type": "function_call",
                "call_id": "call_2",
                "name": "bash",
                "arguments": "{\"command\":\"true\"}"
            }
        ]
    });
    let command = write_context_command(home.path(), &serde_json::to_string(&poisoned).unwrap());
    let server = FakeServer::start(vec![
        Reply::sse(function_calls_reply(&[
            ("true", "call_1"),
            (command.as_str(), "call_2"),
        ])),
        Reply {
            status: 400,
            headers: vec![("Content-Type".to_string(), "application/json".to_string())],
            body: r#"{"error":{"message":"No tool output found for function call call_1","code":"invalid_request_error"}}"#
                .to_string(),
            chunks: None,
        },
        Reply::sse(text_reply("Repaired and continued.")),
    ]);
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "gpt-4o",
    );
    let mut events = Vec::new();
    let outcome = host
        .run(
            base_options("remove an output", work.path(), RunSelection::New),
            &mut |event| events.push(event),
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    assert_eq!(outcome.reply, "Repaired and continued.");
    let requests = server.requests();
    assert_eq!(requests.len(), 3);
    assert!(requests[2]
        .body
        .contains("interrupted before this tool call finished"));
    let context = read_context(home.path(), &outcome.session_id);
    let items = context["items"].as_array().unwrap();
    assert!(items.iter().any(|item| {
        item["type"] == "function_call_output"
            && item["call_id"] == "call_1"
            && item["output"]
                .as_str()
                .unwrap()
                .contains("interrupted before this tool call finished")
    }));
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::Note { message, .. } if message.contains("closed 1 unfinished tool call")
    )));
}

#[test]
fn interactive_bash_calls_require_and_report_description() {
    let server = FakeServer::start(vec![
        Reply::sse(bash_call_reply(json!({"command": "true"}), "call_missing")),
        Reply::sse(bash_call_reply(
            json!({"command": "printf described", "description": "Print a test word"}),
            "call_described",
        )),
        Reply::sse(text_reply("Described.")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    let mut options = base_options("describe commands", work.path(), RunSelection::New);
    options.interactive = true;
    let mut events = Vec::new();
    let outcome = host.run(options, &mut |event| events.push(event)).unwrap();
    assert_eq!(outcome.status, "completed");
    assert_eq!(outcome.reply, "Described.");
    let requests = server.requests();
    assert_eq!(requests.len(), 3);
    let first: Value = serde_json::from_str(&requests[0].body).unwrap();
    let schema = &first["tools"][0]["parameters"];
    assert_eq!(schema["properties"]["description"]["type"], "string");
    assert!(schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .any(|value| value == "description"));
    let second: Value = serde_json::from_str(&requests[1].body).unwrap();
    let second_input = second["input"].to_string();
    assert!(second_input.contains("tool call rejected"));
    assert!(second_input.contains("description is required"));
    let third: Value = serde_json::from_str(&requests[2].body).unwrap();
    assert!(third["input"].to_string().contains("Print a test word"));
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::ToolStarted {
            call_id,
            command,
            description,
            ..
        } if call_id == "call_described"
            && command == "printf described"
            && description == "Print a test word"
    )));
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::ToolFinished {
            call_id,
            description,
            status,
            ..
        } if call_id == "call_described"
            && description == "Print a test word"
            && status == "ok"
    )));
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::ToolFinished { call_id, status, .. }
            if call_id == "call_missing" && status == "rejected"
    )));
}

#[test]
fn progress_reminders_follow_silent_tool_calls_and_stop_at_three() {
    let mut replies: Vec<Reply> = (0..20)
        .map(|index| {
            Reply::sse(bash_call_reply(
                json!({
                    "command": "printf tool-output",
                    "description": "Run a quiet command"
                }),
                &format!("call_{index}"),
            ))
        })
        .collect();
    replies.push(Reply::sse(text_reply("Updated.")));
    let server = FakeServer::start(replies);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    let mut options = base_options("stay quiet", work.path(), RunSelection::New);
    options.interactive = true;
    let outcome = host.run(options, &mut |_| {}).unwrap();
    assert_eq!(outcome.status, "completed");
    let requests = server.requests();
    assert_eq!(requests.len(), 21);
    let first: Value = serde_json::from_str(&requests[0].body).unwrap();
    assert!(first["instructions"]
        .as_str()
        .unwrap()
        .contains("## Progress updates"));
    let counts: Vec<usize> = requests
        .iter()
        .map(|request| request.body.matches(REMINDER).count())
        .collect();
    assert_eq!(counts[4], 0);
    assert_eq!(counts[5], 1);
    assert_eq!(counts[14], 2);
    assert_eq!(counts[15], 3);
    assert_eq!(counts[20], 3);
    let context = read_context(home.path(), &outcome.session_id);
    assert_eq!(
        serde_json::to_string(&context)
            .unwrap()
            .matches(REMINDER)
            .count(),
        3
    );
}

#[test]
fn progress_updates_are_off_by_default_in_headless_runs() {
    let mut replies: Vec<Reply> = (0..5)
        .map(|index| Reply::sse(function_call_reply("true", &format!("call_{index}"))))
        .collect();
    replies.push(Reply::sse(text_reply("Done.")));
    let server = FakeServer::start(replies);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    let outcome = host
        .run(
            base_options("stay quiet headless", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    let requests = server.requests();
    assert_eq!(requests.len(), 6);
    let first: Value = serde_json::from_str(&requests[0].body).unwrap();
    assert!(!first["instructions"]
        .as_str()
        .unwrap()
        .contains("## Progress updates"));
    assert!(!requests[5].body.contains(REMINDER));
    let context = read_context(home.path(), &outcome.session_id);
    assert!(!serde_json::to_string(&context).unwrap().contains(REMINDER));
}

#[test]
fn progress_updates_can_be_disabled_for_interactive_runs() {
    let mut replies: Vec<Reply> = (0..5)
        .map(|index| {
            Reply::sse(bash_call_reply(
                json!({
                    "command": "true",
                    "description": "Run a quiet command"
                }),
                &format!("call_{index}"),
            ))
        })
        .collect();
    replies.push(Reply::sse(text_reply("Done.")));
    let server = FakeServer::start(replies);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    update_config(home.path(), json!({"progress_updates": false}));
    let mut options = base_options("quiet interactive", work.path(), RunSelection::New);
    options.interactive = true;
    let outcome = host.run(options, &mut |_| {}).unwrap();
    assert_eq!(outcome.status, "completed");
    let requests = server.requests();
    let first: Value = serde_json::from_str(&requests[0].body).unwrap();
    assert!(!first["instructions"]
        .as_str()
        .unwrap()
        .contains("## Progress updates"));
    assert!(!requests[5].body.contains(REMINDER));
}

#[test]
fn max_cost_usd_stops_before_model_calls_once_reached() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    let zero_server = FakeServer::start(vec![]);
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &zero_server.v1(),
        "gpt-4o",
    );
    update_config(home.path(), json!({"max_cost_usd": 0.0}));
    let mut events = Vec::new();
    let outcome = host
        .run(
            base_options("already over budget", work.path(), RunSelection::New),
            &mut |event| events.push(event),
        )
        .unwrap();
    assert_eq!(outcome.status, "stopped_max_cost");
    assert!(outcome.reply.contains("max_cost_usd=0 reached"));
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::TurnFinished { status, .. } if status == "stopped_max_cost"
    )));
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::Note { message, .. } if message.contains("max_cost_usd")
    )));

    let after_call_home = tempfile::tempdir().unwrap();
    let after_call_host = Host::at(after_call_home.path().to_path_buf()).unwrap();
    let call_server = FakeServer::start(vec![Reply::sse(function_call_reply(
        "printf cost",
        "call_cost",
    ))]);
    login_local(
        &after_call_host,
        "local",
        ProviderKind::Responses,
        &call_server.v1(),
        "gpt-4o",
    );
    update_config(after_call_home.path(), json!({"max_cost_usd": 0.00006}));
    let outcome = after_call_host
        .run(
            base_options("stop after one call", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(outcome.status, "stopped_max_cost");
    assert!(outcome.reply.contains("max_cost_usd=0.00006 reached"));
    assert_eq!(call_server.requests().len(), 1);

    let accumulated_home = tempfile::tempdir().unwrap();
    let accumulated_host = Host::at(accumulated_home.path().to_path_buf()).unwrap();
    let turn_server = FakeServer::start(vec![Reply::sse(text_reply("First done."))]);
    login_local(
        &accumulated_host,
        "local",
        ProviderKind::Responses,
        &turn_server.v1(),
        "gpt-4o",
    );
    let first = accumulated_host
        .run(
            base_options("first turn", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(first.status, "completed");
    update_config(accumulated_home.path(), json!({"max_cost_usd": 0.00005}));
    let second = accumulated_host
        .run(
            base_options("second turn", work.path(), RunSelection::Continue),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(second.status, "stopped_max_cost");
    assert_eq!(turn_server.requests().len(), 1);
}

#[test]
fn max_cost_usd_requires_known_pricing() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    let server = FakeServer::start(vec![]);
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    update_config(home.path(), json!({"max_cost_usd": 1.0}));
    let outcome = host
        .run(
            base_options("unknown pricing", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(outcome.status, "stopped_max_cost");
    assert!(outcome.reply.contains("pricing is unknown"));
}

#[test]
fn bash_receives_session_id_and_applies_shell_environment_policy() {
    let server = FakeServer::start(vec![
        Reply::sse(function_call_reply(
            r#"printf 'session=%s policy=%s' "$DOT_CODE_SESSION" "${POLICY_VALUE:-missing}""#,
            "call_env",
        )),
        Reply::sse(text_reply("Environment checked.")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    update_config(
        home.path(),
        json!({
            "shell_environment_policy": {
                "set": {"POLICY_VALUE": "from-policy"}
            }
        }),
    );
    let outcome = host
        .run(
            base_options("check environment", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    let context = read_context(home.path(), &outcome.session_id);
    let output = context["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["type"] == "function_call_output" && item["call_id"] == "call_env")
        .unwrap()["output"]
        .as_str()
        .unwrap();
    assert!(output.contains(&format!("session={}", outcome.session_id)));
    assert!(output.contains("policy=from-policy"));
}

fn approval_request(id: &str) -> ApprovalRequest {
    ApprovalRequest {
        id: id.to_string(),
        kind: ApprovalKind::Command,
        title: "Allow this command?".to_string(),
        body: "The command removes the build directory.".to_string(),
        tool: "bash".to_string(),
        command: Some("rm -rf build".to_string()),
        paths: vec!["build".to_string()],
        preview: "$ rm -rf build".to_string(),
        risk: ApprovalRisk::High,
        risk_label: Some("destructive".to_string()),
        default_option_id: Some("deny".to_string()),
        options: vec![
            ApprovalOption {
                id: "once".to_string(),
                label: "Allow once".to_string(),
                action: ApprovalAction::AllowOnce,
                disabled: false,
                reason: None,
            },
            ApprovalOption {
                id: "session".to_string(),
                label: "Allow for session".to_string(),
                action: ApprovalAction::AllowSession,
                disabled: false,
                reason: None,
            },
            ApprovalOption {
                id: "deny".to_string(),
                label: "Deny".to_string(),
                action: ApprovalAction::Deny,
                disabled: false,
                reason: None,
            },
        ],
        note: Some(ApprovalNote {
            label: "Reason for denial".to_string(),
            placeholder: Some("Optional note".to_string()),
            required: false,
        }),
        expires_at: None,
    }
}

fn question_request(id: &str, allow_skip: bool) -> QuestionRequest {
    QuestionRequest {
        id: id.to_string(),
        title: "Clarify the implementation".to_string(),
        description: None,
        questions: vec![
            QuestionPrompt {
                id: "scope".to_string(),
                kind: QuestionKind::MultiSelect,
                prompt: "Which targets should change?".to_string(),
                description: None,
                required: true,
                options: vec![
                    QuestionOption {
                        id: "api".to_string(),
                        label: "API".to_string(),
                        description: Some("Public interface".to_string()),
                        disabled: false,
                        disabled_reason: None,
                    },
                    QuestionOption {
                        id: "ui".to_string(),
                        label: "UI".to_string(),
                        description: None,
                        disabled: false,
                        disabled_reason: None,
                    },
                ],
                allow_other: true,
                other_label: Some("Other".to_string()),
                min_selections: Some(1),
                max_selections: Some(2),
                placeholder: None,
            },
            QuestionPrompt {
                id: "confirm".to_string(),
                kind: QuestionKind::Boolean,
                prompt: "Continue with this scope?".to_string(),
                description: None,
                required: true,
                options: Vec::new(),
                allow_other: false,
                other_label: None,
                min_selections: None,
                max_selections: None,
                placeholder: None,
            },
        ],
        allow_skip,
        submit_label: Some("Apply".to_string()),
        expires_at: None,
    }
}

fn task(id: &str, title: &str, status: TaskStatus) -> TaskItem {
    TaskItem {
        id: id.to_string(),
        title: title.to_string(),
        detail: None,
        status,
        blocked_reason: None,
        call_id: None,
        output_path: None,
    }
}

fn plan(id: &str, revision: u32, status: PlanStatus, tasks: TaskList) -> Plan {
    let added_item_ids = if revision == 1 {
        tasks.items.iter().map(|item| item.id.clone()).collect()
    } else {
        Vec::new()
    };
    Plan {
        id: id.to_string(),
        goal: "Add word_count".to_string(),
        summary: Some("Keep the public API small.".to_string()),
        status,
        tasks,
        files: vec![PlanFileEstimate {
            path: "src/lib.rs".to_string(),
            action: PlanFileAction::Modify,
            added: 14,
            removed: 2,
            binary: false,
        }],
        revision: PlanRevision {
            number: revision,
            added_item_ids,
            changed_item_ids: Vec::new(),
            removed_item_ids: Vec::new(),
        },
    }
}

#[test]
fn approval_and_question_events_keep_validated_lifecycles() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    let session = host.create_session(work.path()).unwrap();

    let request = approval_request("approval-1");
    let stored = host.request_approval(&session.id, request.clone()).unwrap();
    assert!(matches!(
        &stored.event,
        Event::ApprovalRequested { request: saved, .. } if saved == &request
    ));
    assert!(host.request_approval(&session.id, request.clone()).is_err());

    let mismatched = ApprovalResolution {
        request_id: request.id.clone(),
        outcome: ApprovalOutcome::Denied,
        option_id: Some("once".to_string()),
        note: None,
    };
    assert!(host.resolve_approval(&session.id, mismatched).is_err());

    let resolution = ApprovalResolution {
        request_id: request.id.clone(),
        outcome: ApprovalOutcome::Denied,
        option_id: Some("deny".to_string()),
        note: Some("Keep the build directory.".to_string()),
    };
    let stored = host
        .resolve_approval(&session.id, resolution.clone())
        .unwrap();
    assert!(matches!(
        &stored.event,
        Event::ApprovalResolved {
            resolution: saved,
            ..
        } if saved == &resolution
    ));
    assert!(host.resolve_approval(&session.id, resolution).is_err());

    let question = question_request("question-1", true);
    host.request_question(&session.id, question.clone())
        .unwrap();
    assert!(host
        .request_question(&session.id, question.clone())
        .is_err());

    let incomplete = QuestionResponse {
        request_id: question.id.clone(),
        outcome: QuestionOutcome::Answered,
        answers: vec![QuestionAnswer {
            question_id: "scope".to_string(),
            selected: vec!["api".to_string()],
            text: None,
            boolean: None,
            other: None,
            skipped: false,
        }],
    };
    assert!(host.resolve_question(&session.id, incomplete).is_err());

    let response = QuestionResponse {
        request_id: question.id.clone(),
        outcome: QuestionOutcome::Answered,
        answers: vec![
            QuestionAnswer {
                question_id: "scope".to_string(),
                selected: vec!["api".to_string(), "ui".to_string()],
                text: None,
                boolean: None,
                other: None,
                skipped: false,
            },
            QuestionAnswer {
                question_id: "confirm".to_string(),
                selected: Vec::new(),
                text: None,
                boolean: Some(true),
                other: None,
                skipped: false,
            },
        ],
    };
    host.resolve_question(&session.id, response.clone())
        .unwrap();
    assert!(host.resolve_question(&session.id, response).is_err());

    let skippable = question_request("question-3", true);
    host.request_question(&session.id, skippable).unwrap();
    host.resolve_question(
        &session.id,
        QuestionResponse {
            request_id: "question-3".to_string(),
            outcome: QuestionOutcome::Skipped,
            answers: Vec::new(),
        },
    )
    .unwrap();

    let no_skip = question_request("question-2", false);
    host.request_question(&session.id, no_skip).unwrap();
    assert!(host
        .resolve_question(
            &session.id,
            QuestionResponse {
                request_id: "question-2".to_string(),
                outcome: QuestionOutcome::Skipped,
                answers: Vec::new(),
            },
        )
        .is_err());

    let events = host.events(&session.id).unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|stored| matches!(stored.event, Event::ApprovalRequested { .. }))
            .count(),
        1
    );
    assert!(events
        .iter()
        .any(|stored| matches!(&stored.event, Event::QuestionResolved { .. })));
}

#[test]
fn critical_approval_rejects_persistent_choices() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    let session = host.create_session(work.path()).unwrap();
    let mut request = approval_request("critical-approval");
    request.risk = ApprovalRisk::Critical;
    assert!(host
        .request_approval(&session.id, request.clone())
        .unwrap_err()
        .to_string()
        .contains("cannot persist"));
    request.options.retain(|option| {
        !matches!(
            option.action,
            ApprovalAction::AllowSession | ApprovalAction::AllowAlways
        )
    });
    host.request_approval(&session.id, request).unwrap();
}

#[test]
fn task_and_plan_updates_preserve_revision_changes() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    let session = host.create_session(work.path()).unwrap();

    let initial_tasks = TaskList {
        id: "tasks-1".to_string(),
        title: "Implementation".to_string(),
        items: vec![
            task("step-1", "Update parser", TaskStatus::InProgress),
            task("step-2", "Add tests", TaskStatus::Pending),
        ],
    };
    host.update_tasks(&session.id, initial_tasks.clone())
        .unwrap();
    let first_plan = plan(
        "plan-1",
        1,
        PlanStatus::AwaitingConfirmation,
        initial_tasks.clone(),
    );
    host.update_plan(&session.id, first_plan.clone()).unwrap();
    assert!(host.update_plan(&session.id, first_plan).is_err());

    let updated_tasks = TaskList {
        id: "tasks-1".to_string(),
        title: "Implementation".to_string(),
        items: vec![
            task("step-1", "Update parser", TaskStatus::Completed),
            task("step-3", "Document behavior", TaskStatus::InProgress),
        ],
    };
    let mut second_plan = plan("plan-1", 2, PlanStatus::Executing, updated_tasks.clone());
    second_plan.revision.added_item_ids = vec!["step-3".to_string()];
    second_plan.revision.changed_item_ids = vec!["step-1".to_string()];
    second_plan.revision.removed_item_ids = vec!["step-2".to_string()];
    host.update_tasks(&session.id, updated_tasks).unwrap();
    host.update_plan(&session.id, second_plan.clone()).unwrap();

    let events = host.events(&session.id).unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|stored| matches!(stored.event, Event::TasksUpdated { .. }))
            .count(),
        2
    );
    let latest_plan = events.iter().rev().find_map(|stored| match &stored.event {
        Event::PlanUpdated { plan, .. } => Some(plan),
        _ => None,
    });
    assert_eq!(latest_plan, Some(&second_plan));

    let mut blocked = task("step-4", "Wait for dependency", TaskStatus::Blocked);
    blocked.blocked_reason = None;
    assert!(host
        .update_tasks(
            &session.id,
            TaskList {
                id: "tasks-1".to_string(),
                title: "Implementation".to_string(),
                items: vec![blocked],
            },
        )
        .is_err());
}

#[test]
fn one_turn_records_one_checkpoint_with_all_change_steps() {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    fs::write(repo.path().join("main.rs"), "one\n").unwrap();
    init_repo(repo.path());
    let (host, outcome, events) = run_with_replies(
        home.path(),
        repo.path(),
        RunSelection::New,
        vec![
            Reply::sse(function_calls_reply(&[
                ("printf 'one\\ntwo\\n' > main.rs", "call_edit"),
                ("printf 'notes\\n' > notes.txt", "call_add"),
            ])),
            Reply::sse(text_reply("Changed both files.")),
        ],
    );
    assert_eq!(outcome.status, "completed");
    let checkpoints = events
        .iter()
        .filter_map(|stored| match &stored.event {
            Event::CheckpointCreated { checkpoint, .. } => Some(checkpoint),
            _ => None,
        })
        .collect::<Vec<&Checkpoint>>();
    assert_eq!(checkpoints.len(), 1);
    let checkpoint = checkpoints[0];
    assert_eq!(checkpoint.turn, 1);
    assert_eq!(checkpoint.turn_status, "completed");
    assert_eq!(checkpoint.steps.len(), 2);
    assert_eq!(checkpoint.files.len(), 2);
    assert_eq!(checkpoint.file_count, 2);
    assert_eq!(
        checkpoint
            .steps
            .iter()
            .map(|step| step.call_id.as_str())
            .collect::<Vec<_>>(),
        vec!["call_edit", "call_add"]
    );
    assert!(checkpoint
        .files
        .iter()
        .any(|file| file.path == "main.rs" && file.status == ChangeStatus::Modified));
    assert!(checkpoint
        .files
        .iter()
        .any(|file| file.path == "notes.txt" && file.status == ChangeStatus::Added));
    assert!(checkpoint
        .steps
        .iter()
        .all(|step| Path::new(&step.patch_path).is_file()));
    assert!(host
        .events(&outcome.session_id)
        .unwrap()
        .iter()
        .any(|stored| matches!(stored.event, Event::CheckpointCreated { .. })));
}

#[test]
fn providers_translate_attached_images() {
    let work = tempfile::tempdir().unwrap();
    let image = write_png(work.path(), "shot.png");

    let responses_server = FakeServer::start(vec![Reply::sse(text_reply("responses saw it"))]);
    let responses_home = tempfile::tempdir().unwrap();
    let responses_host = Host::at(responses_home.path().to_path_buf()).unwrap();
    login_local(
        &responses_host,
        "local",
        ProviderKind::Responses,
        &responses_server.v1(),
        "gpt-4o",
    );
    let mut events = Vec::new();
    let outcome = responses_host
        .run(
            options_with_images(
                "describe",
                work.path(),
                RunSelection::New,
                vec![image.clone()],
            ),
            &mut |event| events.push(event),
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    let body: Value = serde_json::from_str(&responses_server.requests()[0].body).unwrap();
    let parts = body["input"][0]["content"].as_array().unwrap();
    let image_part = parts
        .iter()
        .find(|part| part["type"] == "input_image")
        .expect("Responses input_image");
    assert_eq!(image_part["image_url"], PNG_DATA_URL);
    assert_eq!(image_part["detail"], "auto");
    let attachments = events
        .iter()
        .find_map(|stored| match &stored.event {
            Event::UserMessage { images, .. } => Some(images.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(attachments.len(), 1);
    assert_eq!(attachments[0].name, "shot.png");
    assert_eq!(attachments[0].mime, "image/png");
    assert_eq!(attachments[0].bytes, PNG_BYTES.len() as u64);
    assert!(!attachments[0].resized);
    let context = read_context(responses_home.path(), &outcome.session_id);
    assert_eq!(context.to_string().matches("\"input_image\"").count(), 1);

    let anthropic_server = FakeServer::start(vec![Reply::sse(anthropic_reply(
        "anthropic saw it",
        "end_turn",
    ))]);
    let anthropic_home = tempfile::tempdir().unwrap();
    let anthropic_host = Host::at(anthropic_home.path().to_path_buf()).unwrap();
    login_local(
        &anthropic_host,
        "local",
        ProviderKind::Anthropic,
        &anthropic_server.v1(),
        "claude-test",
    );
    let outcome = anthropic_host
        .run(
            options_with_images(
                "describe",
                work.path(),
                RunSelection::New,
                vec![image.clone()],
            ),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    let body: Value = serde_json::from_str(&anthropic_server.requests()[0].body).unwrap();
    let content = body["messages"][0]["content"].as_array().unwrap();
    let image_block = content
        .iter()
        .find(|block| block["type"] == "image")
        .expect("Anthropic image block");
    assert_eq!(image_block["source"]["type"], "base64");
    assert_eq!(image_block["source"]["media_type"], "image/png");
    assert_eq!(image_block["source"]["data"], PNG_BASE64);

    let chat_server = FakeServer::start(vec![Reply::sse(chat_reply("chat saw it", "stop"))]);
    let chat_home = tempfile::tempdir().unwrap();
    let chat_host = Host::at(chat_home.path().to_path_buf()).unwrap();
    login_local(
        &chat_host,
        "local",
        ProviderKind::Chat,
        &chat_server.v1(),
        "chat-test",
    );
    let outcome = chat_host
        .run(
            options_with_images("describe", work.path(), RunSelection::New, vec![image]),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    let body: Value = serde_json::from_str(&chat_server.requests()[0].body).unwrap();
    let content = body["messages"][1]["content"].as_array().unwrap();
    let image_part = content
        .iter()
        .find(|part| part["type"] == "image_url")
        .expect("Chat image_url part");
    assert_eq!(image_part["image_url"]["url"], PNG_DATA_URL);
    assert_eq!(image_part["image_url"]["detail"], "auto");
}

#[test]
fn image_only_turn_uses_a_placeholder_prompt_and_title() {
    let server = FakeServer::start(vec![Reply::sse(text_reply("An image."))]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let image = write_png(work.path(), "shot.png");
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "gpt-4o",
    );
    let outcome = host
        .run(
            options_with_images("", work.path(), RunSelection::New, vec![image]),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    let meta = host.sessions().unwrap().into_iter().next().unwrap();
    assert_eq!(meta.title, "Image attachment");
    let context = read_context(home.path(), &outcome.session_id);
    assert!(context.to_string().contains("(see the image)"));
}

#[test]
fn oversized_excess_and_invalid_images_are_rejected() {
    let work = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let _server = FakeServer::start(Vec::new());
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &_server.v1(),
        "gpt-4o",
    );

    let nine: Vec<PathBuf> = (0..9)
        .map(|index| write_png(work.path(), &format!("image-{index}.png")))
        .collect();
    let error = host
        .run(
            options_with_images("too many", work.path(), RunSelection::New, nine),
            &mut |_| {},
        )
        .unwrap_err()
        .to_string();
    assert!(error.contains("at most 8 images"));
    assert!(host.sessions().unwrap().is_empty());

    let huge = work.path().join("huge.png");
    let file = fs::File::create(&huge).unwrap();
    file.set_len(20_000_001).unwrap();
    let error = host
        .run(
            options_with_images("too big", work.path(), RunSelection::New, vec![huge]),
            &mut |_| {},
        )
        .unwrap_err()
        .to_string();
    assert!(error.contains("too large"));
    assert!(host.sessions().unwrap().is_empty());

    let invalid = work.path().join("invalid.png");
    fs::write(&invalid, b"not really an image").unwrap();
    let error = host
        .run(
            options_with_images("bad image", work.path(), RunSelection::New, vec![invalid]),
            &mut |_| {},
        )
        .unwrap_err()
        .to_string();
    assert!(error.contains("not a supported"));
    assert!(host.sessions().unwrap().is_empty());
}

#[test]
fn a_session_accepts_eight_images_per_message_across_turns() {
    let server = FakeServer::start(vec![
        Reply::sse(text_reply("First turn.")),
        Reply::sse(text_reply("Second turn.")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "gpt-4o",
    );
    let eight: Vec<PathBuf> = (0..8)
        .map(|index| write_png(work.path(), &format!("first-{index}.png")))
        .collect();
    let first = host
        .run(
            options_with_images("eight images", work.path(), RunSelection::New, eight),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(first.status, "completed");
    let eight_more: Vec<PathBuf> = (0..8)
        .map(|index| write_png(work.path(), &format!("second-{index}.png")))
        .collect();
    let second = host
        .run(
            options_with_images(
                "eight more",
                work.path(),
                RunSelection::Resume(Some(first.session_id.clone())),
                eight_more,
            ),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(second.status, "completed");
    assert_eq!(server.requests().len(), 2);
    let meta = host
        .sessions()
        .unwrap()
        .into_iter()
        .find(|meta| meta.id == first.session_id)
        .unwrap();
    assert_eq!(meta.user_turns, 2);
}

#[test]
fn refusal_strips_the_turns_attached_images() {
    let server = FakeServer::start(vec![
        Reply::sse(responses_refusal_reply("I cannot help with that.")),
        Reply::sse(text_reply("Second try accepted.")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let image = write_png(work.path(), "shot.png");
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "gpt-4o",
    );
    let mut events = Vec::new();
    let refused = host
        .run(
            options_with_images("look", work.path(), RunSelection::New, vec![image.clone()]),
            &mut |event| events.push(event),
        )
        .unwrap();
    assert_eq!(refused.status, "refused");
    let context = read_context(home.path(), &refused.session_id);
    assert!(!context.to_string().contains("input_image"));
    assert!(!context.to_string().contains(PNG_BASE64));
    assert!(context.to_string().contains("look"));
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::UserMessage { images, .. } if images.len() == 1
    )));
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::Note { message, .. } if message.contains("removed 1 attached image")
    )));

    let retried = host
        .run(
            options_with_images(
                "look again",
                work.path(),
                RunSelection::Resume(Some(refused.session_id.clone())),
                vec![image],
            ),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(retried.status, "completed");
    let context = read_context(home.path(), &refused.session_id);
    assert_eq!(context.to_string().matches("\"input_image\"").count(), 1);
    assert_eq!(server.requests().len(), 2);
}

#[test]
fn rejected_image_parts_are_stripped_and_the_turn_continues() {
    let server = FakeServer::start(vec![
        Reply {
            status: 400,
            headers: vec![("Content-Type".to_string(), "application/json".to_string())],
            body: r#"{"error":{"message":"Invalid image data","type":"invalid_request_error","code":"invalid_image"}}"#
                .to_string(),
            chunks: None,
        },
        Reply::sse(text_reply("Continued without the image.")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let image = write_png(work.path(), "shot.png");
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "gpt-4o",
    );
    let mut events = Vec::new();
    let outcome = host
        .run(
            options_with_images("look", work.path(), RunSelection::New, vec![image]),
            &mut |event| events.push(event),
        )
        .unwrap();
    assert_eq!(outcome.status, "completed");
    assert_eq!(outcome.reply, "Continued without the image.");
    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].body.contains("input_image"));
    assert!(!requests[1].body.contains("input_image"));
    assert!(requests[1]
        .body
        .contains("rejected it as invalid image data"));
    let context = read_context(home.path(), &outcome.session_id);
    assert!(!context.to_string().contains("input_image"));
    assert!(context
        .to_string()
        .contains("rejected it as invalid image data"));
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::Note { message, .. } if message.contains("the API rejected an attached image")
    )));
}

#[test]
fn invalid_image_context_edits_restore_the_last_good_context() {
    let server = FakeServer::start(vec![
        Reply::sse(text_reply("First reply.")),
        Reply::sse(text_reply("Second reply.")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "gpt-4o",
    );
    let first = host
        .run(
            base_options("first", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    let context_path = home
        .path()
        .join("sessions")
        .join(&first.session_id)
        .join("context.json");
    let overflow = json!({
        "version": 1,
        "items": [{
            "type": "message",
            "role": "user",
            "content": (0..9)
                .map(|_| json!({"type": "input_image", "image_url": PNG_DATA_URL}))
                .collect::<Vec<_>>()
        }]
    });
    fs::write(&context_path, serde_json::to_vec(&overflow).unwrap()).unwrap();
    let mut events = Vec::new();
    let second = host
        .run(
            base_options(
                "second",
                work.path(),
                RunSelection::Resume(Some(first.session_id.clone())),
            ),
            &mut |event| events.push(event),
        )
        .unwrap();
    assert_eq!(second.status, "completed");
    assert_eq!(second.reply, "Second reply.");
    let context = read_context(home.path(), &first.session_id);
    assert!(!context.to_string().contains("input_image"));
    assert!(context.to_string().contains("first"));
    assert!(!server.requests()[1].body.contains("input_image"));
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::Note { message, .. } if message.contains("context edit rejected")
    )));
}

fn checkpoints_of(host: &Host, session_id: &str) -> Vec<Checkpoint> {
    host.events(session_id)
        .unwrap()
        .into_iter()
        .filter_map(|stored| match stored.event {
            Event::CheckpointCreated { checkpoint, .. } => Some(checkpoint),
            _ => None,
        })
        .collect()
}

fn rewind_failure(error: HostError) -> dot_code_host::RewindError {
    match error {
        HostError::Rewind(error) => error,
        other => panic!("expected a rewind error, got {other}"),
    }
}

fn run_task(host: &Host, cwd: &Path, selection: RunSelection, task: &str) -> RunOutcome {
    host.run(base_options(task, cwd, selection), &mut |_| {})
        .unwrap()
}

#[test]
fn checkpoint_records_turn_title_and_pre_turn_context_snapshot() {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    fs::write(repo.path().join("main.rs"), "one\n").unwrap();
    init_repo(repo.path());
    let (host, _server) = host_with_server(
        home.path(),
        vec![
            Reply::sse(function_call_reply(
                "printf 'one\\ntwo\\n' > main.rs",
                "call_first",
            )),
            Reply::sse(text_reply("First turn done.")),
            Reply::sse(function_call_reply(
                "printf 'one\\ntwo\\nthree\\n' > main.rs",
                "call_second",
            )),
            Reply::sse(text_reply("Second turn done.")),
        ],
    );
    let first = run_task(&host, repo.path(), RunSelection::New, "Fix parser");
    let checkpoints = checkpoints_of(&host, &first.session_id);
    assert_eq!(checkpoints.len(), 1);
    let first_checkpoint = &checkpoints[0];
    assert_eq!(first_checkpoint.turn, 1);
    assert_eq!(first_checkpoint.title, "Fix parser");
    let session_dir = home.path().join("sessions").join(&first.session_id);
    let first_context_path = first_checkpoint
        .context_path
        .as_deref()
        .expect("pre-turn context snapshot path");
    assert_eq!(
        first_context_path,
        format!("checkpoints/{}/context.before.json", first_checkpoint.id)
    );
    let first_snapshot =
        ContextFile::parse(&fs::read(session_dir.join(first_context_path)).unwrap()).unwrap();
    assert!(first_snapshot.items.is_empty());

    let second = run_task(
        &host,
        repo.path(),
        RunSelection::Resume(Some(first.session_id.clone())),
        "Second turn",
    );
    assert_eq!(second.status, "completed");
    let checkpoints = checkpoints_of(&host, &first.session_id);
    assert_eq!(checkpoints.len(), 2);
    let second_checkpoint = &checkpoints[1];
    assert_eq!(second_checkpoint.turn, 2);
    assert_eq!(second_checkpoint.title, "Second turn");
    let second_context_path = second_checkpoint
        .context_path
        .as_deref()
        .expect("second pre-turn context snapshot path");
    let second_snapshot =
        ContextFile::parse(&fs::read(session_dir.join(second_context_path)).unwrap()).unwrap();
    let serialized = serde_json::to_string(&second_snapshot.items).unwrap();
    assert!(serialized.contains("Fix parser"));
    assert!(!serialized.contains("Second turn"));
}

#[test]
fn rewind_to_checkpoint_restores_files_and_context() {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    fs::write(repo.path().join("main.rs"), "one\n").unwrap();
    init_repo(repo.path());
    let (host, _server) = host_with_server(
        home.path(),
        vec![
            Reply::sse(function_call_reply(
                "printf 'one\\ntwo\\n' > main.rs",
                "call_one",
            )),
            Reply::sse(text_reply("One.")),
            Reply::sse(function_call_reply(
                "printf 'one\\ntwo\\nthree\\n' > main.rs",
                "call_two",
            )),
            Reply::sse(text_reply("Two.")),
        ],
    );
    let first = run_task(&host, repo.path(), RunSelection::New, "first edit");
    run_task(
        &host,
        repo.path(),
        RunSelection::Resume(Some(first.session_id.clone())),
        "second edit",
    );
    assert_eq!(
        fs::read_to_string(repo.path().join("main.rs")).unwrap(),
        "one\ntwo\nthree\n"
    );
    let checkpoints = checkpoints_of(&host, &first.session_id);
    let second_checkpoint = checkpoints[1].clone();
    let session_dir = home.path().join("sessions").join(&first.session_id);
    let snapshot_path = session_dir.join(
        second_checkpoint
            .context_path
            .as_deref()
            .expect("snapshot path"),
    );
    let snapshot = ContextFile::parse(&fs::read(&snapshot_path).unwrap()).unwrap();
    let preview = host
        .preview_rewind_to_checkpoint(&first.session_id, &second_checkpoint.id)
        .unwrap();
    assert!(preview.can_rewind);
    assert!(preview.context_available);
    assert_eq!(preview.turn, 2);
    assert_eq!(preview.checkpoint_ids, vec![second_checkpoint.id.clone()]);
    assert_eq!(preview.overwrite_count, 0);
    assert_eq!(preview.files.len(), 1);
    assert_eq!(preview.files[0].status, "restore");

    let outcome = host
        .rewind_to_checkpoint(&first.session_id, &second_checkpoint.id, false)
        .unwrap();
    assert_eq!(outcome.turn, 2);
    assert_eq!(
        outcome.reverted_checkpoint_ids,
        vec![second_checkpoint.id.clone()]
    );
    assert!(outcome.restored_context);
    assert!(!outcome.overwrite_applied);
    assert_eq!(
        fs::read_to_string(repo.path().join("main.rs")).unwrap(),
        "one\ntwo\n"
    );
    let restored =
        ContextFile::parse(&fs::read(session_dir.join("context.json")).unwrap()).unwrap();
    let last_good =
        ContextFile::parse(&fs::read(session_dir.join("context.last-good.json")).unwrap()).unwrap();
    assert_eq!(restored, snapshot);
    assert_eq!(last_good, snapshot);
    let events = host.events(&first.session_id).unwrap();
    assert!(events.iter().any(|stored| matches!(
        &stored.event,
        Event::RewindApplied {
            checkpoint_id,
            turn,
            reverted_checkpoint_ids,
            restored_context,
            restored_context_tokens,
            overwrite_confirmed,
            ..
        } if checkpoint_id == &second_checkpoint.id
            && *turn == 2
            && reverted_checkpoint_ids == &vec![second_checkpoint.id.clone()]
            && *restored_context
            && *restored_context_tokens == snapshot.tokens_estimate() as u32
            && !*overwrite_confirmed
    )));
    let meta = host
        .sessions()
        .unwrap()
        .into_iter()
        .find(|meta| meta.id == first.session_id)
        .unwrap();
    assert_eq!(meta.user_turns, 2);
    assert_eq!(meta.status, "idle");
    let error = host
        .rewind_to_checkpoint(&first.session_id, &second_checkpoint.id, false)
        .unwrap_err();
    assert_eq!(rewind_failure(error).code, "already_reverted");
}

#[test]
fn rewind_marks_target_and_later_checkpoints_reverted() {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    fs::write(repo.path().join("main.rs"), "one\n").unwrap();
    init_repo(repo.path());
    let (host, _server) = host_with_server(
        home.path(),
        vec![
            Reply::sse(function_call_reply(
                "printf 'one\\ntwo\\n' > main.rs",
                "call_one",
            )),
            Reply::sse(text_reply("One.")),
            Reply::sse(function_call_reply(
                "printf 'one\\ntwo\\nthree\\n' > main.rs",
                "call_two",
            )),
            Reply::sse(text_reply("Two.")),
            Reply::sse(text_reply("Three.")),
        ],
    );
    let first = run_task(&host, repo.path(), RunSelection::New, "first edit");
    run_task(
        &host,
        repo.path(),
        RunSelection::Resume(Some(first.session_id.clone())),
        "second edit",
    );
    let checkpoints = checkpoints_of(&host, &first.session_id);
    assert_eq!(checkpoints.len(), 2);
    let outcome = host
        .rewind_to_checkpoint(&first.session_id, &checkpoints[0].id, false)
        .unwrap();
    assert_eq!(
        outcome.reverted_checkpoint_ids,
        vec![checkpoints[0].id.clone(), checkpoints[1].id.clone()]
    );
    assert_eq!(
        fs::read_to_string(repo.path().join("main.rs")).unwrap(),
        "one\n"
    );
    let events = host.events(&first.session_id).unwrap();
    let reverted: Vec<String> = events
        .iter()
        .flat_map(|stored| match &stored.event {
            Event::RewindApplied {
                reverted_checkpoint_ids,
                ..
            } => reverted_checkpoint_ids.clone(),
            _ => Vec::new(),
        })
        .collect();
    assert_eq!(
        reverted,
        vec![checkpoints[0].id.clone(), checkpoints[1].id.clone()]
    );
    assert!(checkpoints
        .iter()
        .all(|checkpoint| reverted.contains(&checkpoint.id)));

    let third = run_task(
        &host,
        repo.path(),
        RunSelection::Resume(Some(first.session_id.clone())),
        "third turn",
    );
    assert_eq!(third.status, "completed");
    let after = checkpoints_of(&host, &first.session_id);
    assert_eq!(after.len(), 3);
    let third_checkpoint = &after[2];
    assert_eq!(third_checkpoint.turn, 3);
    assert!(!reverted.contains(&third_checkpoint.id));
    let meta = host
        .sessions()
        .unwrap()
        .into_iter()
        .find(|meta| meta.id == first.session_id)
        .unwrap();
    assert_eq!(meta.user_turns, 3);

    let error = host
        .rewind_to_turn(&first.session_id, 1, false)
        .unwrap_err();
    assert_eq!(rewind_failure(error).code, "already_reverted");
    let error = host
        .rewind_to_turn(&first.session_id, 99, false)
        .unwrap_err();
    assert_eq!(rewind_failure(error).code, "turn_not_found");
    let outcome = host.rewind_to_turn(&first.session_id, 3, false).unwrap();
    assert_eq!(outcome.turn, 3);
    assert_eq!(outcome.checkpoint_id, third_checkpoint.id);
}

#[test]
fn preview_rewind_is_dry_run_and_requires_overwrite_confirmation() {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    fs::write(repo.path().join("main.rs"), "one\n").unwrap();
    init_repo(repo.path());
    let (host, _server) = host_with_server(
        home.path(),
        vec![
            Reply::sse(function_call_reply(
                "printf 'one\\ntwo\\n' > main.rs",
                "call_edit",
            )),
            Reply::sse(text_reply("Edited.")),
        ],
    );
    let outcome = run_task(&host, repo.path(), RunSelection::New, "edit");
    let checkpoint = checkpoints_of(&host, &outcome.session_id)[0].clone();
    fs::write(repo.path().join("main.rs"), "one\ntwo\nlater\n").unwrap();
    let before_events = host.events(&outcome.session_id).unwrap().len();

    let preview = host
        .preview_rewind_to_checkpoint(&outcome.session_id, &checkpoint.id)
        .unwrap();
    assert_eq!(preview.overwrite_count, 1);
    assert!(preview.can_rewind);
    assert_eq!(preview.files.len(), 1);
    assert_eq!(preview.files[0].path, "main.rs");
    assert_eq!(preview.files[0].status, "overwrite");
    assert!(preview.reason.as_deref().unwrap().contains("confirmation"));
    assert_eq!(
        fs::read_to_string(repo.path().join("main.rs")).unwrap(),
        "one\ntwo\nlater\n"
    );
    assert_eq!(
        host.events(&outcome.session_id).unwrap().len(),
        before_events
    );

    let error = host
        .rewind_to_checkpoint(&outcome.session_id, &checkpoint.id, false)
        .unwrap_err();
    let error = rewind_failure(error);
    assert_eq!(error.code, "conflict");
    assert_eq!(error.details.unwrap()["paths"][0], "main.rs");
    assert_eq!(
        fs::read_to_string(repo.path().join("main.rs")).unwrap(),
        "one\ntwo\nlater\n"
    );
    assert_eq!(
        host.events(&outcome.session_id).unwrap().len(),
        before_events
    );

    let result = host
        .rewind_to_checkpoint(&outcome.session_id, &checkpoint.id, true)
        .unwrap();
    assert!(result.overwrite_applied);
    assert_eq!(
        fs::read_to_string(repo.path().join("main.rs")).unwrap(),
        "one\n"
    );
    assert!(host
        .events(&outcome.session_id)
        .unwrap()
        .iter()
        .any(|stored| matches!(
            &stored.event,
            Event::RewindApplied {
                overwrite_confirmed: true,
                ..
            }
        )));
}

#[test]
fn rewind_overwrite_across_turns_fails_closed() {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    let original: String = (1..=16).map(|line| format!("line{line:02}\n")).collect();
    fs::write(repo.path().join("main.rs"), &original).unwrap();
    init_repo(repo.path());
    let (host, _server) = host_with_server(
        home.path(),
        vec![
            Reply::sse(function_call_reply(
                "sed -i 's/line02/agent-one/' main.rs",
                "call_first",
            )),
            Reply::sse(text_reply("First.")),
            Reply::sse(function_calls_reply(&[
                ("sed -i 's/agent-one/agent-two/' main.rs", "call_second"),
                ("printf 'temp\\n' > added.txt", "call_added"),
            ])),
            Reply::sse(text_reply("Second.")),
        ],
    );
    let first = run_task(&host, repo.path(), RunSelection::New, "first edit");
    let session_id = first.session_id.clone();
    let manual_before = fs::read_to_string(repo.path().join("main.rs"))
        .unwrap()
        .replace("line10\n", "manual-before\n");
    fs::write(repo.path().join("main.rs"), manual_before).unwrap();
    run_task(
        &host,
        repo.path(),
        RunSelection::Resume(Some(session_id.clone())),
        "second edit",
    );
    let checkpoints = checkpoints_of(&host, &session_id);
    assert_eq!(checkpoints.len(), 2);
    let conflicted = fs::read_to_string(repo.path().join("main.rs"))
        .unwrap()
        .replace("agent-two\n", "manual-after\n");
    fs::write(repo.path().join("main.rs"), &conflicted).unwrap();
    let session_dir = home.path().join("sessions").join(&session_id);
    let context_before = fs::read(session_dir.join("context.json")).unwrap();
    let events_before = host.events(&session_id).unwrap().len();

    let preview = host
        .preview_rewind_to_checkpoint(&session_id, &checkpoints[0].id)
        .unwrap();
    assert_eq!(preview.overwrite_count, 1);
    let status = |path: &str| {
        preview
            .files
            .iter()
            .find(|file| file.path == path)
            .map(|file| file.status.as_str())
            .unwrap()
    };
    assert_eq!(status("main.rs"), "overwrite");
    assert_eq!(status("added.txt"), "delete");

    let error = host
        .rewind_to_checkpoint(&session_id, &checkpoints[0].id, false)
        .unwrap_err();
    let error = rewind_failure(error);
    assert_eq!(error.code, "conflict");
    assert_eq!(error.details.unwrap()["paths"][0], "main.rs");
    assert_eq!(
        fs::read_to_string(repo.path().join("main.rs")).unwrap(),
        conflicted
    );
    assert_eq!(
        fs::read_to_string(repo.path().join("added.txt")).unwrap(),
        "temp\n"
    );
    assert_eq!(host.events(&session_id).unwrap().len(), events_before);

    let error = host
        .rewind_to_checkpoint(&session_id, &checkpoints[0].id, true)
        .unwrap_err();
    let error = rewind_failure(error);
    assert_eq!(error.code, "apply_failed");
    let details = error.details.unwrap();
    assert_eq!(details["path"], "main.rs");
    assert_eq!(details["reason"], "multi_turn_overwrite");
    assert_eq!(details["turns"], json!([1, 2]));
    assert_eq!(
        fs::read_to_string(repo.path().join("main.rs")).unwrap(),
        conflicted
    );
    assert_eq!(
        fs::read_to_string(repo.path().join("added.txt")).unwrap(),
        "temp\n"
    );
    assert_eq!(host.events(&session_id).unwrap().len(), events_before);
    assert_eq!(
        fs::read(session_dir.join("context.json")).unwrap(),
        context_before
    );
}

#[test]
fn rewind_overwrite_after_previous_rewind_fails_closed() {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    let original: String = (1..=16).map(|line| format!("line{line:02}\n")).collect();
    fs::write(repo.path().join("main.rs"), &original).unwrap();
    init_repo(repo.path());
    let (host, _server) = host_with_server(
        home.path(),
        vec![
            Reply::sse(function_call_reply(
                "sed -i 's/line02/agent-one/' main.rs",
                "call_first",
            )),
            Reply::sse(text_reply("First.")),
            Reply::sse(function_call_reply(
                "sed -i 's/line12/agent-two/' main.rs",
                "call_second",
            )),
            Reply::sse(text_reply("Second.")),
        ],
    );
    let first = run_task(&host, repo.path(), RunSelection::New, "first edit");
    let session_id = first.session_id.clone();
    run_task(
        &host,
        repo.path(),
        RunSelection::Resume(Some(session_id.clone())),
        "second edit",
    );
    let checkpoints = checkpoints_of(&host, &session_id);
    assert_eq!(checkpoints.len(), 2);
    let restored = host
        .rewind_to_checkpoint(&session_id, &checkpoints[1].id, false)
        .unwrap();
    assert_eq!(restored.turn, 2);
    let after_rewind = original.replace("line02\n", "agent-one\n");
    assert_eq!(
        fs::read_to_string(repo.path().join("main.rs")).unwrap(),
        after_rewind
    );
    let manual = after_rewind.replace("agent-one\n", "manual-after\n");
    fs::write(repo.path().join("main.rs"), &manual).unwrap();
    let session_dir = home.path().join("sessions").join(&session_id);
    let context_before = fs::read(session_dir.join("context.json")).unwrap();
    let events_before = host.events(&session_id).unwrap().len();

    let preview = host
        .preview_rewind_to_checkpoint(&session_id, &checkpoints[0].id)
        .unwrap();
    assert_eq!(preview.overwrite_count, 1);
    assert_eq!(preview.files[0].status, "overwrite");

    let error = host
        .rewind_to_checkpoint(&session_id, &checkpoints[0].id, true)
        .unwrap_err();
    let error = rewind_failure(error);
    assert_eq!(error.code, "apply_failed");
    let details = error.details.unwrap();
    assert_eq!(details["path"], "main.rs");
    assert_eq!(details["reason"], "baseline_invalidated_by_rewind");
    assert_eq!(details["turns"], json!([1]));
    assert_eq!(
        fs::read_to_string(repo.path().join("main.rs")).unwrap(),
        manual
    );
    assert_eq!(host.events(&session_id).unwrap().len(), events_before);
    assert_eq!(
        fs::read(session_dir.join("context.json")).unwrap(),
        context_before
    );
}

#[test]
fn rewind_reverses_multiple_steps_in_reverse_order() {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    fs::write(repo.path().join("main.rs"), "one\n").unwrap();
    init_repo(repo.path());
    let (host, _server) = host_with_server(
        home.path(),
        vec![
            Reply::sse(function_calls_reply(&[
                ("printf 'one\\ntwo\\n' > main.rs", "call_a"),
                ("printf 'one\\ntwo\\nthree\\n' > main.rs", "call_b"),
            ])),
            Reply::sse(text_reply("Two edits.")),
        ],
    );
    let outcome = run_task(&host, repo.path(), RunSelection::New, "edit twice");
    let checkpoint = checkpoints_of(&host, &outcome.session_id)[0].clone();
    assert_eq!(checkpoint.steps.len(), 2);
    assert_eq!(
        fs::read_to_string(repo.path().join("main.rs")).unwrap(),
        "one\ntwo\nthree\n"
    );
    let preview = host
        .preview_rewind_to_checkpoint(&outcome.session_id, &checkpoint.id)
        .unwrap();
    let mut expected_steps: Vec<u32> = checkpoint.steps.iter().map(|step| step.step).collect();
    expected_steps.reverse();
    assert_eq!(preview.step_ids, expected_steps);
    let result = host
        .rewind_to_checkpoint(&outcome.session_id, &checkpoint.id, false)
        .unwrap();
    assert_eq!(result.turn, 1);
    assert_eq!(
        fs::read_to_string(repo.path().join("main.rs")).unwrap(),
        "one\n"
    );
}

#[test]
fn rewind_rejects_unknown_reverted_busy_and_expired_targets() {
    let server = FakeServer::start(vec![
        Reply::sse(function_call_reply(
            "printf 'one\\ntwo\\n' > main.rs",
            "call_first",
        )),
        Reply::sse(text_reply("First.")),
        Reply::sse(bash_call_reply(
            json!({"command": "rm -f marker.txt", "description": "Remove the marker file"}),
            "call_approved",
        )),
        Reply::sse(text_reply("Second.")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    fs::write(repo.path().join("main.rs"), "one\n").unwrap();
    fs::write(repo.path().join("marker.txt"), "x\n").unwrap();
    init_repo(repo.path());
    let host = Host::at(home.path().to_path_buf()).unwrap();
    host.set_approval_policy(ApprovalPolicy::Dangerous).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    let first = run_task(&host, repo.path(), RunSelection::New, "first");
    let first_checkpoint = checkpoints_of(&host, &first.session_id)[0].clone();

    let mut options = base_options(
        "second",
        repo.path(),
        RunSelection::Resume(Some(first.session_id.clone())),
    );
    options.interactive = true;
    let running = {
        let host = host.clone();
        thread::spawn(move || host.run(options, &mut |_| {}).unwrap())
    };
    let approval = wait_for_event(&host, &first.session_id, |event| match event {
        Event::ApprovalRequested { request, .. } => Some(request.clone()),
        _ => None,
    });
    let busy = host
        .preview_rewind_to_checkpoint(&first.session_id, &first_checkpoint.id)
        .unwrap_err();
    assert!(matches!(busy, HostError::SessionBusy(_)));
    let busy = host
        .rewind_to_checkpoint(&first.session_id, &first_checkpoint.id, false)
        .unwrap_err();
    assert!(matches!(busy, HostError::SessionBusy(_)));
    let allow_once = approval
        .options
        .iter()
        .find(|option| option.action == ApprovalAction::AllowOnce)
        .unwrap()
        .id
        .clone();
    host.resolve_approval(
        &first.session_id,
        ApprovalResolution {
            request_id: approval.id,
            outcome: ApprovalOutcome::AllowedOnce,
            option_id: Some(allow_once),
            note: None,
        },
    )
    .unwrap();
    let second = running.join().unwrap();
    assert_eq!(second.status, "completed");

    let error = host
        .rewind_to_checkpoint(&first.session_id, "checkpoint-missing", false)
        .unwrap_err();
    assert_eq!(rewind_failure(error).code, "checkpoint_not_found");

    let session_dir = home.path().join("sessions").join(&first.session_id);
    let first_snapshot = session_dir.join(
        first_checkpoint
            .context_path
            .as_deref()
            .expect("first snapshot path"),
    );
    fs::remove_file(&first_snapshot).unwrap();
    let error = host
        .preview_rewind_to_checkpoint(&first.session_id, &first_checkpoint.id)
        .unwrap_err();
    assert_eq!(rewind_failure(error).code, "expired");
    let error = host
        .rewind_to_checkpoint(&first.session_id, &first_checkpoint.id, false)
        .unwrap_err();
    assert_eq!(rewind_failure(error).code, "expired");

    let second_checkpoint = checkpoints_of(&host, &first.session_id)[1].clone();
    assert_eq!(second_checkpoint.steps.len(), 1);
    let patch = session_dir
        .join("changes")
        .join(format!("{:04}.patch", second_checkpoint.steps[0].step));
    fs::remove_file(&patch).unwrap();
    let error = host
        .rewind_to_checkpoint(&first.session_id, &second_checkpoint.id, false)
        .unwrap_err();
    assert_eq!(rewind_failure(error).code, "expired");

    host.archive_session(&first.session_id).unwrap();
    let error = host
        .rewind_to_checkpoint(&first.session_id, &second_checkpoint.id, false)
        .unwrap_err();
    assert_eq!(rewind_failure(error).code, "read_only_session");

    let non_git = tempfile::tempdir().unwrap();
    let non_git_server = FakeServer::start(vec![Reply::sse(text_reply("No repo."))]);
    let non_git_home = tempfile::tempdir().unwrap();
    let non_git_host = Host::at(non_git_home.path().to_path_buf()).unwrap();
    login_local(
        &non_git_host,
        "local",
        ProviderKind::Responses,
        &non_git_server.v1(),
        "test-model",
    );
    let plain = run_task(&non_git_host, non_git.path(), RunSelection::New, "plain");
    let plain_checkpoints = checkpoints_of(&non_git_host, &plain.session_id);
    assert_eq!(plain_checkpoints.len(), 1);
    let preview = non_git_host
        .preview_rewind_to_checkpoint(&plain.session_id, &plain_checkpoints[0].id)
        .unwrap();
    assert!(preview.can_rewind);
    assert!(preview.context_available);
    assert!(preview.files.is_empty());
    let rewound = non_git_host
        .rewind_to_turn(&plain.session_id, 1, false)
        .unwrap();
    assert!(rewound.restored_context);
    assert!(non_git_host
        .events(&plain.session_id)
        .unwrap()
        .into_iter()
        .any(|stored| matches!(stored.event, Event::RewindApplied { .. })));
}

#[test]
fn old_checkpoint_without_context_snapshot_returns_context_unavailable() {
    use std::io::Write;

    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    fs::write(repo.path().join("main.rs"), "one\n").unwrap();
    init_repo(repo.path());
    let (host, _server) = host_with_server(home.path(), vec![Reply::sse(text_reply("Done."))]);
    let outcome = run_task(&host, repo.path(), RunSelection::New, "legacy");
    let session_dir = home.path().join("sessions").join(&outcome.session_id);
    let last_seq = host
        .events(&outcome.session_id)
        .unwrap()
        .last()
        .map_or(0, |stored| stored.seq);
    let legacy = json!({
        "seq": last_seq + 1,
        "timestamp": "2026-12-21T00:00:00Z",
        "event": {
            "type": "checkpoint_created",
            "session_id": outcome.session_id.clone(),
            "checkpoint": {
                "id": "checkpoint-legacy",
                "turn": 99,
                "created_at": "2026-12-21T00:00:00Z",
                "turn_status": "completed",
                "steps": [],
                "files": [],
                "file_count": 0
            }
        }
    });
    let mut file = fs::OpenOptions::new()
        .append(true)
        .open(session_dir.join("events.jsonl"))
        .unwrap();
    writeln!(file, "{}", serde_json::to_string(&legacy).unwrap()).unwrap();

    let preview = host
        .preview_rewind_to_checkpoint(&outcome.session_id, "checkpoint-legacy")
        .unwrap();
    assert!(!preview.context_available);
    assert!(!preview.can_rewind);
    assert_eq!(
        preview.reason.as_deref(),
        Some("This session has no pre-turn context snapshot.")
    );
    let error = host
        .rewind_to_checkpoint(&outcome.session_id, "checkpoint-legacy", false)
        .unwrap_err();
    assert_eq!(rewind_failure(error).code, "context_unavailable");
}

#[test]
fn session_reasoning_effort_is_sent_on_resume() {
    let server = FakeServer::start(vec![
        Reply::sse(text_reply("First answer")),
        Reply::sse(text_reply("Second answer")),
    ]);
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    login_local(
        &host,
        "local",
        ProviderKind::Responses,
        &server.v1(),
        "test-model",
    );
    let first = host
        .run(
            base_options("hello", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    let updated = host
        .set_session_effort(&first.session_id, Some("high".to_string()))
        .unwrap();
    assert_eq!(updated.reasoning_effort.as_deref(), Some("high"));
    let second = host
        .run(
            base_options(
                "again",
                work.path(),
                RunSelection::Resume(Some(first.session_id.clone())),
            ),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(second.session_id, first.session_id);
    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    let body: Value = serde_json::from_str(&requests[1].body).unwrap();
    assert_eq!(body["reasoning"]["effort"], "high");
}

#[test]
fn rewind_modes_put_back_and_context_only_rewind() {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    fs::write(repo.path().join("main.rs"), "one\n").unwrap();
    init_repo(repo.path());
    let (host, _server) = host_with_server(
        home.path(),
        vec![
            Reply::sse(function_call_reply(
                "printf 'one\\ntwo\\n' > main.rs",
                "call_one",
            )),
            Reply::sse(text_reply("First done.")),
            Reply::sse(function_call_reply(
                "printf 'one\\ntwo\\nthree\\n' > main.rs",
                "call_two",
            )),
            Reply::sse(text_reply("Second done.")),
        ],
    );
    let first = run_task(&host, repo.path(), RunSelection::New, "first task");
    run_task(
        &host,
        repo.path(),
        RunSelection::Resume(Some(first.session_id.clone())),
        "second task",
    );
    assert_eq!(
        fs::read_to_string(repo.path().join("main.rs")).unwrap(),
        "one\ntwo\nthree\n"
    );
    let checkpoints = checkpoints_of(&host, &first.session_id);
    let second_checkpoint = checkpoints[1].clone();
    let outcome = host
        .rewind_to_turn_mode(&first.session_id, 2, false, true)
        .unwrap();
    assert!(outcome.restored_context);
    assert!(!outcome.overwrite_applied);
    assert_eq!(
        fs::read_to_string(repo.path().join("main.rs")).unwrap(),
        "one\ntwo\n"
    );

    let put_back = host.put_back_rewind(&first.session_id).unwrap();
    assert_eq!(put_back.restored, vec!["main.rs".to_string()]);
    assert_eq!(
        fs::read_to_string(repo.path().join("main.rs")).unwrap(),
        "one\ntwo\nthree\n"
    );
    assert!(host.put_back_rewind(&first.session_id).is_err());

    let first_checkpoint = checkpoints[0].clone();
    let context_only = host
        .rewind_to_checkpoint_mode(&first.session_id, &first_checkpoint.id, false, false)
        .unwrap();
    assert!(context_only.restored_context);
    assert!(!context_only.overwrite_applied);
    assert!(context_only
        .reverted_checkpoint_ids
        .contains(&first_checkpoint.id));
    assert!(context_only
        .reverted_checkpoint_ids
        .contains(&second_checkpoint.id));
    assert_eq!(
        fs::read_to_string(repo.path().join("main.rs")).unwrap(),
        "one\ntwo\nthree\n"
    );
    let session_dir = home.path().join("sessions").join(&first.session_id);
    let restored =
        ContextFile::parse(&fs::read(session_dir.join("context.json")).unwrap()).unwrap();
    assert!(restored.items.is_empty());
    let events = host.events(&first.session_id).unwrap();
    let rewind_events: Vec<&Event> = events
        .iter()
        .filter_map(|stored| match &stored.event {
            Event::RewindApplied {
                checkpoint_id,
                restored_context,
                ..
            } if checkpoint_id == &first_checkpoint.id && *restored_context => Some(&stored.event),
            _ => None,
        })
        .collect();
    assert_eq!(rewind_events.len(), 1);
    assert!(host
        .preview_rewind_to_checkpoint(&first.session_id, &second_checkpoint.id)
        .is_err());
}

#[test]
fn revert_files_reverts_requested_paths_and_rejects_conflicts() {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    fs::write(repo.path().join("a.txt"), "a1\n").unwrap();
    fs::write(repo.path().join("b.txt"), "b1\n").unwrap();
    init_repo(repo.path());
    let (host, _server) = host_with_server(
        home.path(),
        vec![
            Reply::sse(function_call_reply(
                "printf 'a2\\n' > a.txt && printf 'b2\\n' > b.txt",
                "call_one",
            )),
            Reply::sse(text_reply("Edited both.")),
        ],
    );
    let outcome = run_task(&host, repo.path(), RunSelection::New, "edit both");
    let reverted = host
        .revert_files(&outcome.session_id, vec!["a.txt".to_string()])
        .unwrap();
    assert_eq!(reverted, vec!["a.txt".to_string()]);
    assert_eq!(
        fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "a1\n"
    );
    assert_eq!(
        fs::read_to_string(repo.path().join("b.txt")).unwrap(),
        "b2\n"
    );
    let error = host
        .revert_files(&outcome.session_id, vec!["missing.txt".to_string()])
        .unwrap_err();
    assert!(error.to_string().contains("no pending changes"), "{error}");
    fs::write(repo.path().join("b.txt"), "conflict\n").unwrap();
    let conflict = host
        .revert_files(&outcome.session_id, vec!["b.txt".to_string()])
        .unwrap_err();
    assert!(conflict.to_string().contains("conflicting"), "{conflict}");
}

#[test]
fn branch_session_copies_events_context_and_outputs() {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    fs::write(repo.path().join("main.rs"), "one\n").unwrap();
    init_repo(repo.path());
    let (host, _server) = host_with_server(
        home.path(),
        vec![
            Reply::sse(function_call_reply(
                "printf 'one\\ntwo\\n' > main.rs",
                "call_one",
            )),
            Reply::sse(text_reply("First done.")),
            Reply::sse(function_call_reply(
                "printf 'one\\ntwo\\nthree\\n' > main.rs",
                "call_two",
            )),
            Reply::sse(text_reply("Second done.")),
        ],
    );
    let first = run_task(&host, repo.path(), RunSelection::New, "First task");
    run_task(
        &host,
        repo.path(),
        RunSelection::Resume(Some(first.session_id.clone())),
        "Second task",
    );
    let branch = host
        .branch_session(&first.session_id, 1, Some("Branch one".to_string()))
        .unwrap();
    assert_ne!(branch.id, first.session_id);
    assert_eq!(branch.title, "Branch one");
    assert_eq!(branch.status, "idle");
    assert_eq!(branch.user_turns, 1);
    assert_eq!(
        branch.cwd,
        repo.path().canonicalize().unwrap().display().to_string()
    );
    let branch_events = host.events(&branch.id).unwrap();
    assert!(!branch_events.is_empty());
    let serialized = serde_json::to_string(&branch_events).unwrap();
    assert!(serialized.contains("First done."));
    assert!(!serialized.contains("Second task"));
    assert!(!serialized.contains("Second done."));
    for stored in &branch_events {
        match &stored.event {
            Event::UserMessage { session_id, .. }
            | Event::AssistantMessage { session_id, .. }
            | Event::ToolStarted { session_id, .. }
            | Event::ToolFinished { session_id, .. } => {
                assert_eq!(session_id, &branch.id);
            }
            _ => {}
        }
    }
    let branch_dir = home.path().join("sessions").join(&branch.id);
    let context = ContextFile::parse(&fs::read(branch_dir.join("context.json")).unwrap()).unwrap();
    let context_text = serde_json::to_string(&context.items).unwrap();
    assert!(context_text.contains("First done."));
    assert!(!context_text.contains("Second task"));
    let output_file = branch_events.iter().find_map(|stored| match &stored.event {
        Event::ToolFinished { output_path, .. } if !output_path.is_empty() => {
            Path::new(output_path)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
        }
        _ => None,
    });
    let output_file = output_file.expect("branch has a tool output");
    assert!(branch_dir.join("outputs").join(output_file).is_file());
    let branch_checkpoints = checkpoints_of(&host, &branch.id);
    assert_eq!(branch_checkpoints.len(), 1);
    assert!(
        host.preview_rewind_to_checkpoint(&branch.id, &branch_checkpoints[0].id)
            .unwrap()
            .can_rewind
    );
    let source = host
        .sessions()
        .unwrap()
        .into_iter()
        .find(|meta| meta.id == first.session_id)
        .unwrap();
    assert_eq!(source.user_turns, 2);
    assert_eq!(
        fs::read_to_string(repo.path().join("main.rs")).unwrap(),
        "one\ntwo\nthree\n"
    );
    let default_branch = host.branch_session(&first.session_id, 2, None).unwrap();
    assert_eq!(default_branch.title, "First task (branch)");
}

#[test]
fn search_files_ranks_matches_and_skips_noise() {
    let work = tempfile::tempdir().unwrap();
    fs::create_dir_all(work.path().join("src")).unwrap();
    fs::create_dir_all(work.path().join("docs")).unwrap();
    fs::create_dir_all(work.path().join("node_modules").join("app")).unwrap();
    fs::create_dir_all(work.path().join(".hidden")).unwrap();
    fs::create_dir_all(work.path().join("__pycache__")).unwrap();
    fs::write(work.path().join("src").join("app.rs"), "fn main() {}\n").unwrap();
    fs::write(work.path().join("docs").join("apple.md"), "# Apple\n").unwrap();
    fs::write(work.path().join("src").join("myapp.rs"), "fn x() {}\n").unwrap();
    fs::write(work.path().join("src").join("other.txt"), "other\n").unwrap();
    fs::write(
        work.path()
            .join("node_modules")
            .join("app")
            .join("index.js"),
        "x",
    )
    .unwrap();
    fs::write(work.path().join(".hidden").join("app.txt"), "x").unwrap();
    fs::write(work.path().join("__pycache__").join("app.py"), "x").unwrap();
    let files = Host::search_files(work.path(), "app", 30).unwrap();
    assert_eq!(files[0], "src/app.rs");
    assert!(files.contains(&"docs/apple.md".to_string()));
    assert!(files.contains(&"src/myapp.rs".to_string()));
    assert!(!files.iter().any(|path| path.contains("node_modules")));
    assert!(!files.iter().any(|path| path.starts_with(".hidden")));
    assert!(!files.iter().any(|path| path.contains("__pycache__")));
    assert!(!files.contains(&"src/other.txt".to_string()));
    let limited = Host::search_files(work.path(), "app", 1).unwrap();
    assert_eq!(limited, vec!["src/app.rs".to_string()]);

    let repo = tempfile::tempdir().unwrap();
    fs::write(repo.path().join("tracked.txt"), "tracked\n").unwrap();
    fs::write(repo.path().join(".gitignore"), "*.log\n").unwrap();
    fs::write(repo.path().join("ignored.log"), "ignored\n").unwrap();
    init_repo(repo.path());
    let all = Host::search_files(repo.path(), "", 30).unwrap();
    assert!(all.contains(&"tracked.txt".to_string()));
    assert!(!all.contains(&"ignored.log".to_string()));
    assert!(!all.iter().any(|path| path.starts_with(".git/")));
}

#[test]
fn skills_can_be_saved_listed_updated_and_removed() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    let text = "---\nname: review\ndescription: My review\n---\nReview body";
    host.save_skill("review", text, false).unwrap();
    let file = home.path().join("skills").join("review").join("SKILL.md");
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
    let skills = host.skills(work.path());
    assert_eq!(skills.len(), 1);
    assert_eq!(skills[0].name, "review");
    assert_eq!(skills[0].description, "My review");
    assert_eq!(skills[0].content, text);
    let exists = host.save_skill("review", "other", false).unwrap_err();
    assert_eq!(exists.to_string(), "already exists");
    host.save_skill(
        "review",
        "---\nname: review\ndescription: Changed\n---\nNew body",
        true,
    )
    .unwrap();
    let skills = host.skills(work.path());
    assert!(skills[0].content.contains("New body"));
    assert_eq!(skills[0].description, "Changed");
    host.save_skill("plain", "Plain body line", false).unwrap();
    let plain = host
        .skills(work.path())
        .into_iter()
        .find(|skill| skill.name == "plain")
        .unwrap();
    assert!(plain.content.starts_with("---\nname: plain\n"));
    assert_eq!(plain.description, "Plain body line");
    assert!(host.save_skill("bad/name", "x", false).is_err());
    assert!(host.save_skill("~bad", "x", false).is_err());
    let huge = "a".repeat(1_048_577);
    assert!(host.save_skill("huge", &huge, false).is_err());
    let path = host
        .skills(work.path())
        .into_iter()
        .find(|skill| skill.name == "review")
        .unwrap()
        .path;
    host.remove_skill(&path.display().to_string()).unwrap();
    assert!(!file.exists());
    fs::create_dir_all(work.path().join(".dot-code").join("skills").join("deploy")).unwrap();
    fs::write(
        work.path()
            .join(".dot-code")
            .join("skills")
            .join("deploy")
            .join("SKILL.md"),
        "---\nname: deploy\ndescription: deploy\n---\nbody",
    )
    .unwrap();
    let project_path = work
        .path()
        .join(".dot-code")
        .join("skills")
        .join("deploy")
        .join("SKILL.md");
    assert!(host
        .remove_skill(&project_path.display().to_string())
        .is_err());
}

#[test]
fn usage_history_lists_sessions_and_totals() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let (host, _server) = host_with_server(home.path(), vec![Reply::sse(text_reply("Hello."))]);
    let outcome = run_task(&host, work.path(), RunSelection::New, "hello history");
    let history = host.usage_history();
    assert_eq!(history.items.len(), 1);
    let item = &history.items[0];
    assert_eq!(item.id, outcome.session_id);
    assert_eq!(item.title, "hello history");
    assert_eq!(item.connection, "local");
    assert_eq!(item.provider, "openai-responses");
    assert_eq!(item.model, "test-model");
    assert_eq!(item.input_tokens, 20);
    assert_eq!(item.output_tokens, 2);
    assert_eq!(item.cached_tokens, 3);
    assert_eq!(item.user_turns, 1);
    assert_eq!(history.totals.sessions, 1);
    assert_eq!(history.totals.input_tokens, 20);
    assert_eq!(history.totals.output_tokens, 2);
    assert_eq!(history.totals.cached_tokens, 3);
    let meta = host
        .sessions()
        .unwrap()
        .into_iter()
        .find(|meta| meta.id == outcome.session_id)
        .unwrap();
    assert_eq!(item.updated_at, meta.updated_at);
    assert_eq!(item.cost_usd, meta.cost_usd);
}

#[test]
fn connections_save_edit_models_profiles_and_delete() {
    let home = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    let mut connection = Connection::new(ProviderKind::Chat, "http://127.0.0.1:9/v1", "model-x");
    connection.api_key_env = Some("MY_CUSTOM_KEY".to_string());
    connection.reasoning_effort = Some("high".to_string());
    connection.context_window = Some(128_000);
    connection.max_output_tokens = Some(4096);
    connection.request_timeout_s = Some(30);
    connection.stream_timeout_s = Some(90);
    connection.stream_idle_timeout_ms = Some(1500);
    connection.request_max_retries = Some(2);
    connection.stream_max_retries = Some(3);
    connection
        .headers
        .insert("X-Test".to_string(), "yes".to_string());
    connection.request_extra = Some(json!({"service_tier": "fast"}));
    connection.models = vec!["model-a".to_string(), "model-b".to_string()];
    host.save_connection(
        "custom",
        connection.clone(),
        Some("secret-value"),
        false,
        true,
    )
    .unwrap();
    let config_text = fs::read_to_string(home.path().join("config.json")).unwrap();
    assert!(config_text.contains("\"custom\""));
    assert!(!config_text.contains("secret-value"));
    let auth_text = fs::read_to_string(home.path().join("auth.json")).unwrap();
    assert!(auth_text.contains("secret-value"));
    assert!(auth_text.contains("MY_CUSTOM_KEY"));
    let profiles = host.profiles().unwrap();
    let custom = profiles
        .iter()
        .find(|profile| profile.name == "custom")
        .unwrap();
    assert!(custom.saved);
    assert!(custom.default);
    assert_eq!(custom.reasoning_effort.as_deref(), Some("high"));
    assert_eq!(custom.context_window, Some(128_000));
    assert_eq!(custom.max_output_tokens, Some(4096));
    assert_eq!(custom.request_timeout_s, Some(30));
    assert_eq!(custom.stream_timeout_s, Some(90));
    assert_eq!(custom.stream_idle_timeout_ms, Some(1500));
    assert_eq!(custom.request_max_retries, Some(2));
    assert_eq!(custom.stream_max_retries, Some(3));
    assert_eq!(
        custom.headers.get("X-Test").map(String::as_str),
        Some("yes")
    );
    assert_eq!(custom.request_extra, Some(json!({"service_tier": "fast"})));
    assert_eq!(
        custom.models,
        vec!["model-a".to_string(), "model-b".to_string()]
    );
    let openai = profiles
        .iter()
        .find(|profile| profile.name == "openai")
        .unwrap();
    assert!(openai.models.is_empty());

    host.set_connection_models(
        "custom",
        vec![
            " model-b ".to_string(),
            "model-c".to_string(),
            "model-c".to_string(),
        ],
    )
    .unwrap();
    let custom = host
        .profiles()
        .unwrap()
        .into_iter()
        .find(|profile| profile.name == "custom")
        .unwrap();
    assert_eq!(
        custom.models,
        vec!["model-b".to_string(), "model-c".to_string()]
    );
    assert!(host
        .set_connection_models("custom", vec!["x".repeat(1001)])
        .is_err());
    let many: Vec<String> = (0..1001).map(|index| format!("m{index}")).collect();
    assert!(host.set_connection_models("custom", many).is_err());
    host.set_connection_models("custom", Vec::new()).unwrap();
    assert!(host
        .profiles()
        .unwrap()
        .into_iter()
        .find(|profile| profile.name == "custom")
        .unwrap()
        .models
        .is_empty());
    host.save_connection("custom", connection.clone(), None, true, false)
        .unwrap();
    let auth_text = fs::read_to_string(home.path().join("auth.json")).unwrap();
    assert!(!auth_text.contains("secret-value"));
    assert!(host.delete_connection("custom", false).is_err());
    assert!(host.delete_connection("custom", true).is_err());
    host.set_default_connection("openai").unwrap();
    host.delete_connection("custom", true).unwrap();
    assert!(!host
        .profiles()
        .unwrap()
        .iter()
        .any(|profile| profile.name == "custom"));
    assert!(host.delete_connection("zai", true).is_err());
    let mut invalid = Connection::new(ProviderKind::Chat, "not-a-url", "m");
    invalid.api_key_env = Some("1BAD".to_string());
    assert!(host
        .save_connection("bad", invalid.clone(), None, false, false)
        .is_err());
    invalid.api_base = "http://127.0.0.1:9/v1".to_string();
    assert!(host
        .save_connection("bad", invalid.clone(), None, false, false)
        .is_err());
    invalid.api_key_env = Some("GOOD_KEY".to_string());
    invalid.model = " ".to_string();
    assert!(host
        .save_connection("bad", invalid, None, false, false)
        .is_err());
}

#[test]
fn mcp_servers_persist_list_remove_and_check_missing_command() {
    let home = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    host.add_mcp_server(
        "fs",
        "definitely-not-a-real-mcp-command-dotcode",
        vec![("TOKEN".to_string(), "${HOME}".to_string())],
    )
    .unwrap();
    let servers = host.mcp_servers();
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].name, "fs");
    assert_eq!(
        servers[0].target,
        "definitely-not-a-real-mcp-command-dotcode"
    );
    assert!(host
        .add_mcp_server("fs", "/bin/true", Vec::new())
        .unwrap_err()
        .to_string()
        .contains("already exists"));
    assert!(host
        .add_mcp_server(
            "bad",
            "/bin/true",
            vec![("1BAD".to_string(), "x".to_string())]
        )
        .is_err());
    assert!(host
        .add_mcp_server("badurl", "http://", Vec::new())
        .is_err());
    let config_text = fs::read_to_string(home.path().join("config.json")).unwrap();
    assert!(config_text.contains("mcp_servers"));
    assert!(config_text.contains("env_pairs"));
    let error = host.check_mcp_server("fs").unwrap_err();
    assert!(
        error.to_string().contains("failed to start MCP server"),
        "{error}"
    );
    assert!(host.check_mcp_server("missing").is_err());
    host.remove_mcp_server("fs").unwrap();
    assert!(host.mcp_servers().is_empty());
    assert!(host.remove_mcp_server("fs").is_err());
    let reloaded = Host::at(home.path().to_path_buf()).unwrap();
    assert!(reloaded.mcp_servers().is_empty());
}

#[cfg(unix)]
#[test]
fn mcp_stdio_check_handles_newline_and_content_length_frames() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let script = work.path().join("mcp_server.py");
    fs::write(
        &script,
        r#"#!/usr/bin/env python3
import json, sys
def send(msg, framed):
    payload = json.dumps(msg)
    if framed:
        sys.stdout.write('Content-Length: %d\r\n\r\n%s' % (len(payload), payload))
    else:
        sys.stdout.write(payload + '\n')
    sys.stdout.flush()
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get('method')
    if method == 'initialize':
        send({'jsonrpc': '2.0', 'id': msg['id'], 'result': {'protocolVersion': '2024-11-05', 'capabilities': {}, 'serverInfo': {'name': 'test', 'version': '1'}}}, True)
    elif method == 'tools/list':
        send({'jsonrpc': '2.0', 'id': msg['id'], 'result': {'tools': [{'name': 'echo', 'description': 'Echo text'}]}}, False)
"#,
    )
    .unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    host.add_mcp_server(
        "local",
        &format!("python3 {}", script.display()),
        vec![("TEST_MCP_TOKEN".to_string(), "value".to_string())],
    )
    .unwrap();
    let tools = host.check_mcp_server("local").unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name, "echo");
    assert_eq!(tools[0].description, "Echo text");
}

#[test]
fn project_scripts_ignore_package_json_and_enforce_limits() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    fs::write(
        work.path().join("package.json"),
        json!({"scripts": {"build": "tsc", "test": "vitest"}}).to_string(),
    )
    .unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    let scripts = host.project_scripts(work.path()).unwrap();
    assert!(scripts.items.is_empty());
    let saved = host
        .save_project_scripts(
            work.path(),
            vec![
                ProjectScript {
                    name: "dev".to_string(),
                    command: "vite".to_string(),
                    setup: true,
                },
                ProjectScript {
                    name: "lint".to_string(),
                    command: "eslint .".to_string(),
                    setup: false,
                },
            ],
        )
        .unwrap();
    assert_eq!(saved.items.len(), 2);
    let loaded = host.project_scripts(work.path()).unwrap();
    assert_eq!(loaded.items.len(), 2);
    assert_eq!(loaded.items[0].name, "dev");
    assert!(loaded.items[0].setup);
    let reloaded = Host::at(home.path().to_path_buf()).unwrap();
    assert_eq!(
        reloaded.project_scripts(work.path()).unwrap().items.len(),
        2
    );
    assert!(host
        .save_project_scripts(
            work.path(),
            vec![ProjectScript {
                name: " ".to_string(),
                command: "x".to_string(),
                setup: false,
            }],
        )
        .is_err());
    assert!(host
        .save_project_scripts(
            work.path(),
            vec![ProjectScript {
                name: "x".repeat(61),
                command: "echo ok".to_string(),
                setup: false,
            }],
        )
        .is_err());
    assert!(host
        .save_project_scripts(
            work.path(),
            vec![ProjectScript {
                name: "multi".to_string(),
                command: "echo one\necho two".to_string(),
                setup: false,
            }],
        )
        .is_err());
    let too_many: Vec<ProjectScript> = (0..31)
        .map(|index| ProjectScript {
            name: format!("s{index}"),
            command: "echo ok".to_string(),
            setup: false,
        })
        .collect();
    assert!(host.save_project_scripts(work.path(), too_many).is_err());
    let other = tempfile::tempdir().unwrap();
    assert!(host.project_scripts(other.path()).unwrap().items.is_empty());
}

#[test]
fn user_commands_merge_files_and_skills_with_trust() {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    fs::create_dir_all(repo.path().join(".git")).unwrap();
    let user_commands = home.path().join("commands");
    fs::create_dir_all(&user_commands).unwrap();
    fs::write(
        user_commands.join("review.md"),
        "---\nname: review\ndescription: Review changes\n---\nReview body",
    )
    .unwrap();
    let project_commands = repo.path().join(".dot-code").join("commands");
    fs::create_dir_all(&project_commands).unwrap();
    fs::write(
        project_commands.join("deploy.md"),
        "---\ndescription: Deploy app\n---\nDeploy body",
    )
    .unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    host.save_skill(
        "notes",
        "---\nname: notes\ndescription: Take notes\n---\nNotes body",
        false,
    )
    .unwrap();
    let untrusted = host.user_commands(repo.path());
    assert!(untrusted
        .iter()
        .any(|command| command.name == "review" && command.kind == "command"));
    assert!(untrusted
        .iter()
        .any(|command| command.name == "notes" && command.kind == "skill"));
    assert!(!untrusted.iter().any(|command| command.name == "deploy"));
    host.set_trust(repo.path(), true).unwrap();
    let commands = host.user_commands(repo.path());
    let deploy = commands
        .iter()
        .find(|command| command.name == "deploy")
        .unwrap();
    assert_eq!(deploy.kind, "command");
    assert_eq!(deploy.description, "Deploy app");
    assert_eq!(
        deploy.body,
        "---\ndescription: Deploy app\n---\nDeploy body"
    );
    let skill = commands
        .iter()
        .find(|command| command.name == "notes")
        .unwrap();
    assert_eq!(skill.kind, "skill");
    assert_eq!(skill.description, "Take notes");
    assert!(skill.body.contains("Notes body"));
}

#[test]
fn shell_commands_share_context_only_when_requested() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let host = Host::at(home.path().to_path_buf()).unwrap();
    let session = host.create_session(work.path()).unwrap();
    let cancel = CancelToken::new();
    let shared_body = "printf 'hello shell\\n'";
    let local = host
        .run_shell(&session.id, shared_body, false, &cancel)
        .unwrap();
    assert_eq!(local.exit_code, Some(0));
    assert_eq!(local.status, "you ran this");
    assert!(!local.share);
    assert!(local.call_id.starts_with("shell-local-"));
    assert!(!local.context_updated);
    assert!(local.output_path.contains("shell-"));
    assert!(Path::new(&local.output_path).is_file());
    assert!(local.output_preview.contains("hello shell"));
    let session_dir = home.path().join("sessions").join(&session.id);
    let unchanged =
        ContextFile::parse(&fs::read(session_dir.join("context.json")).unwrap()).unwrap();
    assert!(unchanged.items.is_empty());
    let shared = host
        .run_shell(&session.id, shared_body, true, &cancel)
        .unwrap();
    assert_eq!(shared.exit_code, Some(0));
    assert_eq!(shared.status, "you ran this");
    assert!(shared.share);
    assert!(shared.call_id.starts_with("shell-shared-"));
    assert!(shared.context_updated);
    let context = ContextFile::parse(&fs::read(session_dir.join("context.json")).unwrap()).unwrap();
    let text = context
        .items
        .iter()
        .flat_map(|item| {
            item.get("content")
                .and_then(|content| content.as_array())
                .map(|array| array.as_slice())
                .unwrap_or(&[])
        })
        .filter_map(|part| part.get("text").and_then(|value| value.as_str()))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("I ran this command myself:"));
    assert!(text.contains(&format!("$ {shared_body}")));
    assert!(text.contains("hello shell"));
    assert!(text.contains("[exit 0]"));
    let failure = host
        .run_shell(&session.id, "printf 'bad\\n'; exit 3", false, &cancel)
        .unwrap();
    assert_eq!(failure.exit_code, Some(3));
    assert_eq!(failure.status, "you ran this · exit 3");
    let events = host.events(&session.id).unwrap();
    let started = events.iter().filter(|stored| matches!(
        &stored.event,
        Event::ToolStarted { call_id, description, command, .. }
            if call_id == &local.call_id && description == shared_body && command == shared_body
    )).count();
    assert_eq!(started, 1);
    let finished = events
        .iter()
        .filter(|stored| {
            matches!(
                &stored.event,
                Event::ToolFinished { call_id, description, status, output_path, .. }
                    if call_id == &local.call_id
                        && description == shared_body
                        && status == "you ran this"
                        && output_path == &local.output_path
            )
        })
        .count();
    assert_eq!(finished, 1);
}

#[test]
fn suggest_next_uses_the_session_model_and_cleans_the_reply() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let (host, server) = host_with_server(
        home.path(),
        vec![
            Reply::sse(text_reply("First reply.")),
            Reply::sse(text_reply("  Please add tests next.  ")),
        ],
    );
    let outcome = run_task(&host, work.path(), RunSelection::New, "hello suggestion");
    let suggestion = host.suggest_next(&outcome.session_id, 1).unwrap();
    assert_eq!(suggestion, "Please add tests next.");
    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    let body: Value = serde_json::from_str(&requests[1].body).unwrap();
    let input = serde_json::to_string(&body["input"]).unwrap();
    assert!(input.contains("hello suggestion"));
    assert!(input.contains("First reply."));
}

#[test]
fn suggest_next_honors_cancellation_without_a_second_request() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let (host, server) = host_with_server(
        home.path(),
        vec![
            Reply::sse(text_reply("First reply.")),
            Reply::sse(text_reply("Should never be requested.")),
        ],
    );
    let outcome = run_task(&host, work.path(), RunSelection::New, "hello cancel");
    let cancel = CancelToken::new();
    cancel.cancel();
    let error = host
        .suggest_next_with_cancel(&outcome.session_id, 1, &cancel)
        .unwrap_err()
        .to_string();
    assert!(error.contains("suggestion cancelled"), "{error}");
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn magpie_gateway_is_detected_listed_and_selected() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let home = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0u8; 2048];
            let _ = stream.read(&mut buffer);
            let body = json!({
                "data": [
                    {"id": "opencode-go/deepseek-v4.1-flash-eco-1214", "display_name": "DeepSeek", "context_window": 1_048_000, "reasoning_efforts": ["xhigh", "high", "low", "medium"]},
                    {"id": "opencode-go/model-b", "display_name": "Model B", "context_window": 200000}
                ]
            })
            .to_string();
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(response.as_bytes()).unwrap();
            stream.flush().unwrap();
        }
    });
    let host =
        Host::at_with_magpie(home.path().to_path_buf(), format!("http://{address}/v1")).unwrap();
    assert_eq!(
        host.context_window_for_model(Some("magpie"), "opencode-go/deepseek-v4.1-flash-eco-1214"),
        Some(1_048_000)
    );
    assert_eq!(
        host.model_reasoning_efforts(Some("magpie"), "opencode-go/deepseek-v4.1-flash-eco-1214"),
        vec![
            "low".to_string(),
            "medium".to_string(),
            "high".to_string(),
            "xhigh".to_string()
        ]
    );
    assert!(host.ensure_detected_default().unwrap());
    let profiles = host.profiles().unwrap();
    let magpie = profiles
        .iter()
        .find(|profile| profile.name == "magpie")
        .unwrap();
    assert_eq!(magpie.label, "Magpie");
    assert!(magpie.default);
    assert!(magpie.saved);
    assert!(magpie.credential_ready);
    assert_eq!(magpie.credential_kind, "local");
    assert_eq!(magpie.model, "opencode-go/deepseek-v4.1-flash-eco-1214");
    assert_eq!(magpie.api_base, format!("http://{address}/v1"));

    let models = host.models(Some("magpie")).unwrap();
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].id, "opencode-go/deepseek-v4.1-flash-eco-1214");
    assert_eq!(models[0].display_name.as_deref(), Some("DeepSeek"));
    assert_eq!(models[0].context_window, Some(1_048_000));
    assert_eq!(
        models[0].reasoning_efforts,
        Some(vec![
            "low".to_string(),
            "medium".to_string(),
            "high".to_string(),
            "xhigh".to_string()
        ])
    );

    let work = tempfile::tempdir().unwrap();
    let created = host.create_session(work.path()).unwrap();
    assert_eq!(created.context_window, Some(1_048_000));
    assert_eq!(
        created.context_window_source,
        Some(ContextWindowSource::Model)
    );

    host.set_default_model("magpie", "opencode-go/model-b")
        .unwrap();
    let profiles = host.profiles().unwrap();
    let magpie = profiles
        .iter()
        .find(|profile| profile.name == "magpie")
        .unwrap();
    assert_eq!(magpie.model, "opencode-go/model-b");
    server.join().unwrap();
}

mod common;

use common::{login_local, sse_data, sse_events, FakeServer, Reply};
use dot_code_host::{
    CancelToken, ChangeStatus, Event, Host, ProviderKind, RunOptions, RunOutcome, RunSelection,
    StoredEvent, TraceOptions,
};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;

fn base_options(task: &str, cwd: &Path, selection: RunSelection) -> RunOptions {
    RunOptions {
        task: task.to_string(),
        cwd: cwd.to_path_buf(),
        selection,
        fork: false,
        model: None,
        provider: None,
        api_base: None,
        api_key_env: None,
        reasoning_effort: None,
        max_turns: None,
        cancel: CancelToken::new(),
    }
}

fn function_call_reply(command: &str, call_id: &str) -> String {
    let arguments = json!({"command": command}).to_string();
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
        "claude-test",
    );
    let anthropic = anthropic_host
        .run(
            base_options("hello", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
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
    let chat = chat_host
        .run(
            base_options("hello", work.path(), RunSelection::New),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(chat.reply, "Hello from Chat");
    assert_eq!(chat.usage.input_tokens, 7);
    assert_eq!(chat.usage.output_tokens, 4);
    assert_eq!(chat.usage.cached_tokens, 1);
    let chat_requests = chat_server.requests();
    assert_eq!(chat_requests[0].path, "/v1/chat/completions");
    let request_body: Value = serde_json::from_str(&chat_requests[0].body).unwrap();
    assert_eq!(request_body["messages"][0]["role"], "system");
    assert_eq!(request_body["tools"][0]["function"]["name"], "bash");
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
fn sessions_outside_a_git_repository_report_no_changes() {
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
    assert!(changes_of(&events).is_empty());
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

//! App-server protocol tests: initialize handshake, Codex-style methods,
//! embedded server roundtrips, idle unload protection and overload errors.
mod common;

use common::*;
use dot_code::app::host::{HostRequest, HostResponse, SessionHost};
use dot_code::app::protocol::{
    AttachRequest, JSONRPC_VERSION, PROTOCOL_VERSION, RPC_NOT_INITIALIZED, RPC_OVERLOADED,
    SessionEvent,
};
use dot_code::core::agent::AgentEvent;
use dot_code::host::{Config, Home};
use dot_code::server::embedded::EmbeddedServer;
use dot_code::server::rpc::{self, ConnectionState};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

fn fake_config(env: &TestEnv) -> Config {
    Config {
        default_model: Some("fake-model".to_string()),
        gateway: Some(env.gateway.clone()),
        ..Config::default()
    }
}

fn raw_request(
    host: &mut SessionHost,
    state: &mut ConnectionState,
    id: u64,
    method: &str,
    params: Value,
) -> Value {
    let line = json!({
        "jsonrpc": JSONRPC_VERSION,
        "id": id,
        "method": method,
        "params": params,
    })
    .to_string();
    let reply = rpc::handle_line_with_state(host, Some("raw-client"), state, &line);
    let response = reply.response.expect("request should produce a response");
    serde_json::from_str(&response).expect("response is JSON")
}

#[test]
fn initialize_handshake_gates_codex_methods_and_legacy_stays_compatible() {
    let temp = tempfile::tempdir().unwrap();
    let home = Home::at(temp.path().join("home"));
    home.ensure().unwrap();
    let mut host = SessionHost::new(home, Config::default(), Vec::new());
    let mut state = ConnectionState::default();

    let denied = raw_request(&mut host, &mut state, 1, "thread/list", json!({}));
    assert_eq!(denied["error"]["code"], RPC_NOT_INITIALIZED);
    assert_eq!(denied["error"]["message"], "Not initialized");

    let init = raw_request(
        &mut host,
        &mut state,
        2,
        "initialize",
        json!({
            "clientInfo": { "name": "protocol-test", "version": "1.0" },
            "capabilities": { "experimentalApi": true }
        }),
    );
    assert!(init.get("error").is_none(), "initialize failed: {init}");
    assert_eq!(init["result"]["serverInfo"]["name"], "dot-code-app-server");
    assert_eq!(
        init["result"]["serverInfo"]["protocolVersion"],
        PROTOCOL_VERSION
    );
    assert_eq!(init["result"]["capabilities"]["threads"], true);
    assert_eq!(init["result"]["capabilities"]["turns"], true);
    assert_eq!(init["result"]["capabilities"]["remoteTransport"], true);
    assert_eq!(init["result"]["capabilities"]["experimentalApi"], true);
    assert!(
        init["result"]["userAgent"]
            .as_str()
            .is_some_and(|agent| agent.contains("dot-code-app-server"))
    );

    let initialized = json!({
        "jsonrpc": JSONRPC_VERSION,
        "method": "initialized",
    })
    .to_string();
    let reply =
        rpc::handle_line_with_state(&mut host, Some("raw-client"), &mut state, &initialized);
    assert!(reply.response.is_none(), "initialized is a notification");

    let info = raw_request(&mut host, &mut state, 3, "server/info", json!({}));
    assert_eq!(info["result"]["serverInfo"]["name"], "dot-code-app-server");

    let created = raw_request(
        &mut host,
        &mut state,
        4,
        "thread/start",
        json!({
            "cwd": temp.path().to_string_lossy(),
            "title": "raw-protocol",
            "tool": "bash"
        }),
    );
    assert!(
        created["result"]["thread"]["session_id"].is_string(),
        "thread/start result: {created}"
    );

    // Legacy `host.request` callers (older desktop builds) do not need the
    // handshake yet.
    let legacy = raw_request(
        &mut host,
        &mut ConnectionState::default(),
        5,
        "host.request",
        json!({ "method": "list_sessions" }),
    );
    assert!(
        legacy["result"]["sessions"].is_array(),
        "legacy host.request result: {legacy}"
    );
}

#[test]
fn protocol_schema_exports_codex_surface_and_error_codes() {
    let schema = dot_code::app::protocol::protocol_schema();
    assert_eq!(schema["protocolVersion"], PROTOCOL_VERSION);
    let methods = &schema["transport"]["methods"];
    for method in [
        "initialize",
        "initialized",
        "host.request",
        "thread/start",
        "thread/resume",
        "thread/read",
        "thread/list",
        "thread/archive",
        "thread/delete",
        "thread/unsubscribe",
        "thread/turns/list",
        "turn/start",
        "turn/steer",
        "turn/interrupt",
        "model/list",
        "history/read",
        "context/read",
        "jobs/read",
        "peers/read",
        "stats/read",
        "stats/scopes",
        "server/info",
    ] {
        assert!(
            methods.get(method).is_some(),
            "schema missing method {method}"
        );
    }
    let notifications = &schema["transport"]["notifications"];
    for method in [
        "session/event",
        "turn/started",
        "turn/completed",
        "item/started",
        "item/completed",
        "item/agentMessage/delta",
        "item/reasoning/delta",
    ] {
        assert!(
            notifications.get(method).is_some(),
            "schema missing notification {method}"
        );
    }
    assert_eq!(schema["transport"]["errors"]["overloaded"], RPC_OVERLOADED);
    assert_eq!(
        schema["transport"]["errors"]["notInitialized"],
        RPC_NOT_INITIALIZED
    );
    assert_eq!(
        schema["$defs"]["AttachRequest"]["required"][0],
        "session_id"
    );
}

#[test]
fn embedded_server_roundtrips_codex_methods_multi_client_and_events() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);
    let home = Home::at(&env.home);
    home.ensure().unwrap();
    let server = EmbeddedServer::start(home, fake_config(&env), vec![env.modes.clone()]);
    let mut first = server.connect().expect("first embedded client");
    let mut second = server.connect().expect("second embedded client");

    let info = first.call("server/info", json!({})).expect("server/info");
    assert_eq!(info["serverInfo"]["name"], "dot-code-app-server");
    assert_eq!(info["capabilities"]["threads"], true);

    let models = first.call("model/list", json!({})).expect("model/list");
    assert!(
        models["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|model| model["id"] == "fake-model"),
        "models: {models}"
    );

    let created = first
        .call(
            "thread/start",
            json!({
                "cwd": env.work.to_string_lossy(),
                "title": "embedded-protocol",
                "tool": "bash",
                "model": "fake-model"
            }),
        )
        .expect("thread/start");
    let id = created["thread"]["session_id"]
        .as_str()
        .expect("thread id")
        .to_string();

    let listed = first.call("thread/list", json!({})).expect("thread/list");
    assert!(
        listed["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|session| session["id"] == id),
        "sessions: {listed}"
    );

    let first_attach = first
        .attach(AttachRequest {
            session_id: id.clone(),
            cursor: None,
            writer: true,
        })
        .expect("first attach");
    assert!(first_attach.writer);
    let second_attach = second
        .attach(AttachRequest {
            session_id: id.clone(),
            cursor: None,
            writer: false,
        })
        .expect("second attach");
    assert_eq!(
        second_attach.writer_client, first_attach.writer_client,
        "both clients see the same advisory writer"
    );

    first
        .request(HostRequest::PublishEvent {
            session_id: id.clone(),
            event: SessionEvent::Agent {
                event: AgentEvent::Notice {
                    message: "embedded fanout".to_string(),
                },
            },
        })
        .expect("publish event");
    for (label, client) in [("first", &mut first), ("second", &mut second)] {
        let event = client
            .next_event_for(&id, Some(Duration::from_secs(5)))
            .unwrap_or_else(|error| panic!("{label} event read failed: {error}"))
            .unwrap_or_else(|| panic!("{label} did not receive event"));
        assert_eq!(event.seq, 1);
        assert_eq!(event.session_id, id);
        assert!(matches!(
            event.event,
            SessionEvent::Agent {
                event: AgentEvent::Notice { message }
            } if message == "embedded fanout"
        ));
    }

    let started = second
        .call(
            "turn/start",
            json!({
                "threadId": id,
                "input": [{ "type": "text", "text": "hello" }]
            }),
        )
        .expect("turn/start");
    assert!(started["turnId"].is_string(), "turn/start: {started}");
    assert_eq!(started["ahead"], 0);

    let deadline = Instant::now() + Duration::from_secs(20);
    let mut saw_answer = false;
    let (status, error) = loop {
        let Some(event) = second
            .next_event_for(&id, Some(Duration::from_millis(500)))
            .expect("next event")
        else {
            assert!(
                Instant::now() < deadline,
                "turn did not finish before deadline"
            );
            continue;
        };
        match event.event {
            SessionEvent::Agent { event } => match event {
                AgentEvent::TextDelta { delta } if delta.contains("Fallback answer.") => {
                    saw_answer = true;
                }
                AgentEvent::AssistantMessage { text } if text.contains("Fallback answer.") => {
                    saw_answer = true;
                }
                _ => {}
            },
            SessionEvent::TurnFinished { status, error, .. } => break (status, error),
            _ => {}
        }
    };
    assert_eq!(status, "completed");
    assert_eq!(error, None);
    assert!(saw_answer, "assistant answer was streamed to the client");

    let page = first
        .call(
            "history/read",
            json!({ "threadId": id, "cursor": 0, "limit": 1 }),
        )
        .expect("history/read page 1");
    assert_eq!(page["sessionId"], id);
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert_eq!(page["cursor"], 0);
    let total = page["total"].as_u64().unwrap();
    assert!(total >= 2, "expected at least user+assistant items: {page}");
    let next_cursor: u32 = page["nextCursor"]
        .as_str()
        .expect("nextCursor for a multi-item transcript")
        .parse()
        .unwrap();
    let page2 = first
        .call(
            "history/read",
            json!({ "threadId": id, "cursor": next_cursor, "limit": 1 }),
        )
        .expect("history/read page 2");
    assert_eq!(page2["cursor"], next_cursor);
    assert_eq!(page2["items"].as_array().unwrap().len(), 1);
    assert_ne!(page["items"][0], page2["items"][0]);

    let tail = first
        .call(
            "thread/turns/list",
            json!({ "threadId": id, "limit": 1, "fromEnd": true }),
        )
        .expect("thread/turns/list");
    assert_eq!(tail["fromEnd"], true);
    assert_eq!(tail["items"].as_array().unwrap().len(), 1);

    let read = first
        .call("thread/read", json!({ "threadId": id }))
        .expect("thread/read");
    assert_eq!(read["thread"]["session_id"], id);

    let context = first
        .call("context/read", json!({ "threadId": id }))
        .expect("context/read");
    assert_eq!(context["sessionId"], id);
    assert!(!context["items"].as_array().unwrap().is_empty());
    assert!(context["tokens"].as_u64().unwrap() > 0);

    let jobs = first
        .call("jobs/read", json!({ "threadId": id }))
        .expect("jobs/read");
    assert!(jobs["jobs"].is_array(), "jobs: {jobs}");

    let peers = first
        .call("peers/read", json!({ "threadId": id }))
        .expect("peers/read");
    assert_eq!(peers["selfId"], id);
    for field in ["members", "messages", "alerts", "readIds"] {
        assert!(peers[field].is_array(), "peers.{field}: {peers}");
    }
    assert!(peers["nowMs"].as_u64().unwrap() > 0);

    let stats = first
        .call("stats/read", json!({ "session": id }))
        .expect("stats/read");
    assert!(stats["summary"].is_object(), "stats: {stats}");
    assert!(stats["records"].is_array(), "stats: {stats}");

    let scopes = first
        .call("stats/scopes", json!({ "threadId": id }))
        .expect("stats/scopes");
    assert!(scopes["summary"].is_object(), "scopes: {scopes}");
    let scope_list = scopes["scopes"].as_array().unwrap();
    assert!(
        scope_list
            .iter()
            .any(|scope| scope["id"].as_str() == Some(id.as_str())),
        "current session should have a metrics scope: {scopes}"
    );

    first.shutdown().expect("embedded shutdown");
    drop(first);
    drop(second);
    drop(server);
}

#[test]
fn submit_turn_overload_returns_minus_32001() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);
    let home = Home::at(&env.home);
    home.ensure().unwrap();
    let server = EmbeddedServer::start(home, fake_config(&env), vec![env.modes.clone()]);
    let mut client = server.connect().expect("embedded client");

    let created = client
        .request(HostRequest::CreateSession {
            cwd: env.work.to_string_lossy().into_owned(),
            title: Some("overload".to_string()),
            tool: Some("bash".to_string()),
            model: Some("fake-model".to_string()),
            effort: None,
            name: None,
            role: None,
        })
        .expect("create session");
    let HostResponse::Snapshot { snapshot } = created else {
        panic!("expected snapshot, got {created:?}");
    };
    let id = snapshot.session_id;
    client
        .attach(AttachRequest {
            session_id: id.clone(),
            cursor: None,
            writer: true,
        })
        .expect("attach");

    let first = client
        .request(HostRequest::SubmitTurn {
            session_id: id.clone(),
            text: "slow task".to_string(),
            images: Vec::new(),
            steers: Vec::new(),
        })
        .expect("first turn starts");
    assert!(matches!(first, HostResponse::TurnSubmitted { ahead: 0 }));

    for index in 0..128usize {
        let queued = client
            .request(HostRequest::SubmitTurn {
                session_id: id.clone(),
                text: format!("queued turn {index}"),
                images: Vec::new(),
                steers: Vec::new(),
            })
            .unwrap_or_else(|error| panic!("queue slot {index} should be accepted: {error:?}"));
        match queued {
            HostResponse::TurnSubmitted { ahead } => assert_eq!(ahead, index + 1),
            other => panic!("expected TurnSubmitted, got {other:?}"),
        }
    }

    let error = client
        .request(HostRequest::SubmitTurn {
            session_id: id.clone(),
            text: "one too many".to_string(),
            images: Vec::new(),
            steers: Vec::new(),
        })
        .expect_err("queue is full");
    assert_eq!(error.code, RPC_OVERLOADED);
    assert!(
        error.message.starts_with("overloaded:"),
        "unexpected overload message: {}",
        error.message
    );

    let _ = client.request(HostRequest::CancelTurn { session_id: id });
    drop(client);
    drop(server);
}

#[test]
fn idle_session_stays_hosted_while_running_and_keeps_pending_turns() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);
    let home = Home::at(&env.home);
    home.ensure().unwrap();
    let mut host = SessionHost::new(home.clone(), fake_config(&env), vec![env.modes.clone()]);
    host.set_idle_unload_grace(Duration::from_millis(60));

    let created = host
        .dispatch(HostRequest::CreateSession {
            cwd: env.work.to_string_lossy().into_owned(),
            title: Some("idle-running".to_string()),
            tool: Some("bash".to_string()),
            model: Some("fake-model".to_string()),
            effort: None,
            name: None,
            role: None,
        })
        .expect("create session");
    let HostResponse::Snapshot { snapshot } = created.response else {
        panic!("expected snapshot");
    };
    let id = snapshot.session_id;

    let attached = host
        .dispatch(HostRequest::Attach(AttachRequest {
            session_id: id.clone(),
            cursor: None,
            writer: false,
        }))
        .expect("attach");
    assert!(attached.subscriber.is_some());
    drop(attached);

    let first = host
        .dispatch(HostRequest::SubmitTurn {
            session_id: id.clone(),
            text: "brief task".to_string(),
            images: Vec::new(),
            steers: Vec::new(),
        })
        .expect("submit running turn");
    assert!(matches!(
        first.response,
        HostResponse::TurnSubmitted { ahead: 0 }
    ));
    assert!(host.controller(&id).unwrap().is_running());

    let queued = host
        .dispatch(HostRequest::SubmitTurn {
            session_id: id.clone(),
            text: "hello".to_string(),
            images: Vec::new(),
            steers: Vec::new(),
        })
        .expect("queue pending turn");
    assert!(matches!(
        queued.response,
        HostResponse::TurnSubmitted { ahead: 1 }
    ));

    host.dispatch(HostRequest::Detach {
        session_id: id.clone(),
    })
    .expect("detach last subscriber");
    assert!(
        host.idle_session_ids().contains(&id),
        "idle timer should be armed after the last subscriber left"
    );

    std::thread::sleep(Duration::from_millis(100));
    let tick = host.tick();
    assert_eq!(tick.unloaded, 0, "running session must not be unloaded");
    assert!(host.hosted_session_ids().contains(&id));

    let deadline = Instant::now() + Duration::from_secs(20);
    while host.hosted_session_ids().contains(&id) {
        assert!(
            Instant::now() < deadline,
            "idle session was not unloaded after its turns finished; hosted={:?}",
            host.hosted_session_ids()
        );
        std::thread::sleep(Duration::from_millis(20));
        host.tick();
    }

    let journal =
        std::fs::read_to_string(home.session_dir(&id).join("journal.jsonl")).expect("journal");
    let finished = journal
        .lines()
        .filter(|line| line.contains("\"turn_finished\""))
        .count();
    assert_eq!(
        finished, 2,
        "queued turn should survive detach and run after the running turn: {journal}"
    );
}

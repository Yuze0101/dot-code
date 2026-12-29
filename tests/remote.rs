//! Remote WebSocket app-server tests: `/healthz`, token auth, shared sessions
//! and events, plus explicit-remote CLI behavior (no local fallback).
mod common;

use common::*;
use dot_code::app::host::{HostRequest, HostResponse};
use dot_code::app::protocol::{AttachRequest, SessionEvent};
use dot_code::core::agent::AgentEvent;
use dot_code::host::{Config, Home};
use dot_code::server::remote::{RemoteClient, RemoteServer};
use serde_json::Value;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::Duration;

fn http_get(addr: SocketAddr, path: &str) -> String {
    let mut stream = TcpStream::connect(addr).expect("connect http");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let request = format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).expect("write request");
    let mut response = String::new();
    stream.read_to_string(&mut response).expect("read response");
    response
}

fn json_body(response: &str) -> Value {
    let body = response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body)
        .unwrap_or("");
    serde_json::from_str(body).unwrap_or_else(|error| {
        panic!("invalid JSON body ({error}): {response}");
    })
}

#[test]
fn remote_server_health_auth_and_event_roundtrip() {
    let temp = tempfile::tempdir().unwrap();
    let home = Home::at(temp.path().join("home"));
    home.ensure().unwrap();
    let token = "remote-secret".to_string();
    let server = RemoteServer::start(
        "127.0.0.1:0",
        token.clone(),
        home,
        Config::default(),
        Vec::new(),
    )
    .expect("start remote server");
    let addr = server.local_addr();
    let url = format!("ws://{addr}/ws");

    let health = http_get(addr, "/healthz");
    assert!(health.starts_with("HTTP/1.1 200"), "health: {health}");
    let health_json = json_body(&health);
    assert_eq!(health_json["status"], "ok");
    assert_eq!(health_json["name"], "dot-code-app-server");
    assert!(health_json["protocolVersion"].is_string());
    assert!(health_json["version"].is_string());

    let no_upgrade = http_get(addr, "/ws");
    assert!(
        no_upgrade.starts_with("HTTP/1.1 426"),
        "plain HTTP /ws should require upgrade: {no_upgrade}"
    );

    let secure = RemoteClient::connect("wss://example.invalid/ws", Some("x"))
        .err()
        .expect("wss is rejected by the built-in client");
    assert!(secure.contains("wss://"), "unexpected error: {secure}");

    let missing_token = RemoteClient::connect(&url, None)
        .err()
        .expect("token is required");
    assert!(
        missing_token.contains("401"),
        "unexpected error: {missing_token}"
    );
    let wrong_token = RemoteClient::connect(&url, Some("wrong-token"))
        .err()
        .expect("wrong token is rejected");
    assert!(
        wrong_token.contains("401"),
        "unexpected error: {wrong_token}"
    );

    // Query-string token auth is supported for clients that cannot set headers.
    let mut observer =
        RemoteClient::connect(&format!("{url}?token={token}"), None).expect("query token accepted");
    let mut client = RemoteClient::connect(&url, Some(&token)).expect("bearer token accepted");

    let info = client
        .request(HostRequest::ServerInfo)
        .expect("server info");
    match info {
        HostResponse::ServerInfo { info, .. } => {
            assert_eq!(info.name, "dot-code-app-server");
        }
        other => panic!("unexpected response: {other:?}"),
    }

    let created = client
        .request(HostRequest::CreateSession {
            cwd: temp.path().to_string_lossy().into_owned(),
            title: Some("remote".to_string()),
            tool: Some("bash".to_string()),
            model: None,
            effort: None,
            name: None,
            role: None,
        })
        .expect("create session over websocket");
    let HostResponse::Snapshot { snapshot } = created else {
        panic!("expected snapshot");
    };
    let id = snapshot.session_id;

    let first_attach = client
        .attach(AttachRequest {
            session_id: id.clone(),
            cursor: None,
            writer: true,
        })
        .expect("writer attach over websocket");
    assert!(first_attach.writer);
    let second_attach = observer
        .attach(AttachRequest {
            session_id: id.clone(),
            cursor: None,
            writer: false,
        })
        .expect("observer attach over websocket");
    assert_eq!(second_attach.snapshot.session_id, id);
    assert_eq!(second_attach.writer_client, first_attach.writer_client);

    client
        .request(HostRequest::PublishEvent {
            session_id: id.clone(),
            event: SessionEvent::Agent {
                event: AgentEvent::Notice {
                    message: "over websocket".to_string(),
                },
            },
        })
        .expect("publish event");
    for (label, connection) in [("client", &mut client), ("observer", &mut observer)] {
        let event = connection
            .next_event_for(&id, Some(Duration::from_secs(5)))
            .unwrap_or_else(|error| panic!("{label} event read failed: {error}"))
            .unwrap_or_else(|| panic!("{label} did not receive the event"));
        assert_eq!(event.session_id, id);
        assert!(matches!(
            event.event,
            SessionEvent::Agent {
                event: AgentEvent::Notice { message }
            } if message == "over websocket"
        ));
    }

    client.shutdown().expect("remote shutdown");
    server.wait().expect("remote server exits");
    assert!(
        RemoteClient::connect(&url, Some(&token)).is_err(),
        "server no longer listening after shutdown"
    );
}

#[test]
fn cli_exec_remote_fails_loudly_and_runs_against_remote_server() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);

    // A closed loopback port: explicit remote must error and must not create a
    // local session as a fallback.
    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    let dead_addr = probe.local_addr().unwrap();
    drop(probe);
    let dead_url = format!("ws://{dead_addr}/ws");
    let failed = env.run(&[
        "exec",
        "--remote",
        &dead_url,
        "--remote-token",
        "any-token",
        "hello",
    ]);
    assert!(!failed.status.success(), "unreachable remote must fail");
    let stderr = String::from_utf8_lossy(&failed.stderr);
    assert!(
        stderr.contains("cannot connect to remote server"),
        "stderr: {stderr}"
    );
    assert!(
        env.sessions().is_empty(),
        "explicit remote failure must not fall back to a local session"
    );

    let home = Home::at(&env.home);
    home.ensure().unwrap();
    let config = Config {
        default_model: Some("fake-model".to_string()),
        gateway: Some(env.gateway.clone()),
        ..Config::default()
    };
    let server = RemoteServer::start(
        "127.0.0.1:0",
        "remote-secret".to_string(),
        home,
        config,
        vec![env.modes.clone()],
    )
    .expect("start remote server");
    let url = format!("ws://{}/ws", server.local_addr());

    let denied = env.run(&[
        "exec",
        "--remote",
        &url,
        "--remote-token",
        "wrong-token",
        "hello",
    ]);
    assert!(!denied.status.success(), "bad token must fail");
    let denied_stderr = String::from_utf8_lossy(&denied.stderr);
    assert!(denied_stderr.contains("401"), "stderr: {denied_stderr}");
    assert!(
        env.sessions().is_empty(),
        "auth failure must not create a local session"
    );

    let ok = env.run(&[
        "exec",
        "--remote",
        &url,
        "--remote-token",
        "remote-secret",
        "--model",
        "fake-model",
        "--tool",
        "bash",
        "bash task",
    ]);
    assert!(
        ok.status.success(),
        "remote exec failed: stdout={} stderr={}",
        String::from_utf8_lossy(&ok.stdout),
        String::from_utf8_lossy(&ok.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&ok.stdout).trim(), "Bash done.");
    assert_eq!(
        std::fs::read_to_string(env.work.join("out.txt")).unwrap(),
        "hello-from-bash\n"
    );
    assert_eq!(env.sessions().len(), 1, "turn ran on the remote server");

    let mut admin = RemoteClient::connect(&url, Some("remote-secret")).expect("admin connection");
    admin.shutdown().expect("shutdown remote server");
    server.wait().expect("remote server exits");
}

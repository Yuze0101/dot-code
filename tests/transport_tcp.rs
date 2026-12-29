//! Local daemon TCP loopback transport (token auth) tests.
//!
//! Kept in its own integration binary because it sets
//! `DOT_CODE_DAEMON_TRANSPORT=tcp` process-wide.
use dot_code::app::host::{HostRequest, HostResponse};
use dot_code::app::protocol::{AttachRequest, JSONRPC_VERSION, RPC_SESSION_ERROR, SessionEvent};
use dot_code::core::agent::AgentEvent;
use dot_code::host::{Config, Home};
use dot_code::server::client::Client;
use dot_code::server::{daemon, local};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::time::Duration;

fn raw_initialize(address: &str, params: Value) -> Value {
    let mut stream = TcpStream::connect(address).expect("connect to tcp daemon");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let line = json!({
        "jsonrpc": JSONRPC_VERSION,
        "id": 7,
        "method": "initialize",
        "params": params,
    })
    .to_string();
    stream
        .write_all(format!("{line}\n").as_bytes())
        .expect("write initialize");
    let mut reader = BufReader::new(stream);
    let mut response = String::new();
    reader
        .read_line(&mut response)
        .expect("read initialize reply");
    serde_json::from_str(response.trim()).expect("JSON-RPC response")
}

#[test]
fn tcp_loopback_daemon_requires_token_and_roundtrips() {
    // SAFETY: this dedicated test binary contains one test; the transport
    // choice is set before the daemon or client is created.
    unsafe {
        std::env::set_var("DOT_CODE_DAEMON_TRANSPORT", "tcp");
    }
    assert!(local::use_tcp(), "TCP transport selected");

    let temp = tempfile::tempdir().unwrap();
    let home = Home::at(temp.path().join("home"));
    home.ensure().unwrap();
    let daemon_home = home.clone();
    let handle =
        std::thread::spawn(move || daemon::serve(daemon_home, Config::default(), Vec::new()));
    daemon::wait_ready(&home, Duration::from_secs(10)).expect("TCP daemon ready");

    let endpoint_path = local::endpoint_file(&home);
    let token_path = local::token_file(&home);
    assert!(endpoint_path.is_file(), "endpoint file published");
    assert!(token_path.is_file(), "token file published");
    assert!(
        !daemon::socket_path(&home).exists(),
        "Unix socket must not be created in TCP mode"
    );
    let address = std::fs::read_to_string(&endpoint_path)
        .unwrap()
        .trim()
        .to_string();
    assert!(address.starts_with("127.0.0.1:"), "endpoint: {address}");
    let token = local::read_token(&home).expect("token readable");

    let missing = raw_initialize(&address, json!({}));
    assert_eq!(missing["error"]["code"], RPC_SESSION_ERROR);
    assert!(
        missing["error"]["message"]
            .as_str()
            .unwrap()
            .contains("unauthorized"),
        "missing token response: {missing}"
    );

    let wrong = raw_initialize(&address, json!({ "token": "not-the-token" }));
    assert_eq!(wrong["error"]["code"], RPC_SESSION_ERROR);
    assert!(
        wrong["error"]["message"]
            .as_str()
            .unwrap()
            .contains("unauthorized"),
        "wrong token response: {wrong}"
    );

    // A client fails clearly when the published token is missing instead of
    // silently connecting without authentication.
    let backup = token_path.with_file_name("daemon.token.bak");
    std::fs::rename(&token_path, &backup).unwrap();
    let missing_token = Client::connect(&home).err().expect("token file required");
    assert!(
        missing_token.contains("daemon token file"),
        "unexpected error: {missing_token}"
    );
    std::fs::rename(&backup, &token_path).unwrap();

    let mut client = Client::connect(&home).expect("connect with TCP token");
    let info = client
        .request(HostRequest::ServerInfo)
        .expect("server info");
    match info {
        HostResponse::ServerInfo { info, .. } => {
            assert_eq!(info.name, "dot-code-app-server");
        }
        other => panic!("unexpected server info response: {other:?}"),
    }

    let created = client
        .request(HostRequest::CreateSession {
            cwd: temp.path().to_string_lossy().into_owned(),
            title: Some("tcp-loopback".to_string()),
            tool: Some("bash".to_string()),
            model: None,
            effort: None,
            name: None,
            role: None,
        })
        .expect("create session over TCP");
    let HostResponse::Snapshot { snapshot } = created else {
        panic!("expected snapshot");
    };
    let id = snapshot.session_id;
    let attach = client
        .attach(AttachRequest {
            session_id: id.clone(),
            cursor: None,
            writer: true,
        })
        .expect("attach over TCP");
    assert!(attach.writer);

    client
        .request(HostRequest::PublishEvent {
            session_id: id.clone(),
            event: SessionEvent::Agent {
                event: AgentEvent::Notice {
                    message: "over tcp".to_string(),
                },
            },
        })
        .expect("publish over TCP");
    let event = client
        .next_event(Some(Duration::from_secs(5)))
        .expect("read event")
        .expect("event arrived over TCP");
    assert_eq!(event.session_id, id);
    assert!(matches!(
        event.event,
        SessionEvent::Agent {
            event: AgentEvent::Notice { message }
        } if message == "over tcp"
    ));

    let status = daemon::status(&home);
    assert!(status.running);
    assert_eq!(
        status.socket,
        endpoint_path.display().to_string(),
        "status reports the TCP endpoint artifact"
    );
    assert!(status.pid.is_some());
    assert_eq!(token.len(), 36, "generated token is a UUID");

    client.shutdown().expect("shutdown TCP daemon");
    handle.join().unwrap().expect("daemon thread exits cleanly");
    assert!(!endpoint_path.exists(), "endpoint cleaned up");
    assert!(!token_path.exists(), "token cleaned up");
    assert!(!daemon::status(&home).running);
}

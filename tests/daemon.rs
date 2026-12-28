//! Local daemon transport end-to-end tests (Unix socket + JSON-RPC lines).
#![cfg(unix)]

use dot_code::app::host::{HostRequest, HostResponse};
use dot_code::app::protocol::{AttachRequest, SessionEvent};
use dot_code::core::agent::AgentEvent;
use dot_code::host::{Config, Home};
use dot_code::server::client::Client;
use dot_code::server::daemon;
use std::time::Duration;

fn spawn_daemon(home: Home) -> std::thread::JoinHandle<Result<(), String>> {
    std::thread::spawn(move || daemon::serve(home, Config::default(), Vec::new()))
}

fn wait_for_daemon(home: &Home) {
    daemon::wait_ready(home, Duration::from_secs(10)).expect("daemon socket ready");
}

#[test]
fn daemon_serves_create_attach_and_forwards_events_over_socket() {
    let temp = tempfile::tempdir().unwrap();
    let home = Home::at(temp.path().join("home"));
    home.ensure().unwrap();
    let handle = spawn_daemon(home.clone());
    wait_for_daemon(&home);

    let mut client = Client::connect(&home).expect("connect");
    let create = client
        .request(HostRequest::CreateSession {
            cwd: temp.path().to_string_lossy().into_owned(),
            title: Some("socketed".to_string()),
            tool: Some("bash".to_string()),
            model: None,
            effort: None,
            name: None,
            role: None,
        })
        .expect("create session");
    let HostResponse::Snapshot { snapshot } = create else {
        panic!("expected snapshot, got {create:?}");
    };
    let id = snapshot.session_id.clone();
    assert_eq!(snapshot.title, "socketed");

    let attached = client
        .attach(AttachRequest {
            session_id: id.clone(),
            cursor: None,
            writer: true,
        })
        .expect("attach");
    assert_eq!(attached.session_id, id);
    assert!(attached.writer, "first writer attach owns the lease");
    assert!(attached.writer_client.is_some());

    // Publish an event through the daemon and receive it as a notification.
    let published = client
        .request(HostRequest::PublishEvent {
            session_id: id.clone(),
            event: SessionEvent::Agent {
                event: AgentEvent::Notice {
                    message: "over the wire".to_string(),
                },
            },
        })
        .expect("publish");
    let HostResponse::Event { envelope } = published else {
        panic!("expected event");
    };
    assert_eq!(envelope.seq, 1);

    let event = client
        .next_event(Some(Duration::from_secs(5)))
        .expect("read event")
        .expect("event arrived");
    assert_eq!(event.seq, 1);
    assert_eq!(event.session_id, id);
    assert!(matches!(
        event.event,
        SessionEvent::Agent {
            event: AgentEvent::Notice { message }
        } if message == "over the wire"
    ));

    // Reattach from cursor 0 replays the missed event.
    let replay = client
        .attach(AttachRequest {
            session_id: id.clone(),
            cursor: Some(0),
            writer: false,
        })
        .expect("reattach");
    assert_eq!(replay.cursor, 1);
    assert_eq!(replay.replayed.len(), 1);
    assert_eq!(replay.replayed[0].seq, 1);
    assert!(!replay.truncated);

    client.shutdown().expect("shutdown");
    let result = handle.join().unwrap();
    assert!(result.is_ok(), "daemon exit: {result:?}");
    assert!(!daemon::socket_exists(&home));
}

#[test]
fn daemon_enforces_single_writer_lease_and_releases_on_detach() {
    let temp = tempfile::tempdir().unwrap();
    let home = Home::at(temp.path().join("home"));
    home.ensure().unwrap();
    let handle = spawn_daemon(home.clone());
    wait_for_daemon(&home);

    let mut first = Client::connect(&home).expect("connect first");
    let mut second = Client::connect(&home).expect("connect second");
    let HostResponse::Snapshot { snapshot } = first
        .request(HostRequest::CreateSession {
            cwd: temp.path().to_string_lossy().into_owned(),
            title: Some("leased".to_string()),
            tool: Some("bash".to_string()),
            model: None,
            effort: None,
            name: None,
            role: None,
        })
        .expect("create")
    else {
        panic!("expected snapshot");
    };
    let id = snapshot.session_id.clone();

    let attach_first = first
        .attach(AttachRequest {
            session_id: id.clone(),
            cursor: None,
            writer: true,
        })
        .expect("attach first");
    assert!(attach_first.writer);
    let owner = attach_first.writer_client.clone().expect("owner id");

    // Second writer request is attached read-only.
    let attach_second = second
        .attach(AttachRequest {
            session_id: id.clone(),
            cursor: None,
            writer: true,
        })
        .expect("attach second");
    assert!(!attach_second.writer);
    assert_eq!(attach_second.writer_client.as_deref(), Some(owner.as_str()));

    // Second client cannot rename while first owns the lease.
    let denied = second
        .request(HostRequest::Rename {
            session_id: id.clone(),
            title: "nope".to_string(),
        })
        .expect_err("read-only client rejected");
    assert!(denied.message.contains("write-leased"), "{denied:?}");

    // Owner can rename.
    let renamed = first
        .request(HostRequest::Rename {
            session_id: id.clone(),
            title: "renamed".to_string(),
        })
        .expect("owner rename");
    let HostResponse::Snapshot { snapshot } = renamed else {
        panic!("expected snapshot");
    };
    assert_eq!(snapshot.title, "renamed");

    // Detach releases the lease; second client can claim it.
    first
        .request(HostRequest::Detach {
            session_id: id.clone(),
        })
        .expect("detach");
    let attach_second = second
        .attach(AttachRequest {
            session_id: id.clone(),
            cursor: Some(0),
            writer: true,
        })
        .expect("attach second writer");
    assert!(attach_second.writer);

    second.shutdown().expect("shutdown");
    handle.join().unwrap().unwrap();
}

#[test]
fn daemon_cleans_stale_socket_and_rejects_duplicate_instance() {
    let temp = tempfile::tempdir().unwrap();
    let home = Home::at(temp.path().join("home"));
    home.ensure().unwrap();
    // Leave a stale socket file behind from a crashed daemon.
    let dir = daemon::ensure_run_dir(&home).unwrap();
    let socket = dir.join("dot-code.sock");
    let _stale = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    drop(_stale);
    assert!(socket.exists());

    let handle = spawn_daemon(home.clone());
    wait_for_daemon(&home);
    // A second daemon for the same home must fail on the instance lock.
    let duplicate = daemon::serve(home.clone(), Config::default(), Vec::new());
    assert!(duplicate.is_err());

    let mut client = Client::connect(&home).expect("connect");
    client.shutdown().expect("shutdown");
    handle.join().unwrap().unwrap();
    assert!(!socket.exists());
}

#[test]
fn client_connect_fails_without_running_daemon() {
    let temp = tempfile::tempdir().unwrap();
    let home = Home::at(temp.path().join("home"));
    home.ensure().unwrap();
    let err = Client::connect(&home).err().expect("no daemon yet");
    assert!(err.contains("cannot connect"), "{err}");
}

#[test]
fn client_connect_or_spawn_starts_real_daemon_and_roundtrips() {
    let temp = tempfile::tempdir().unwrap();
    let home = Home::at(temp.path().join("home"));
    home.ensure().unwrap();
    // Cargo exposes the built CLI binary to integration tests; point the
    // client's auto-spawn resolver at it.
    let daemon_bin = env!("CARGO_BIN_EXE_dot-code");
    // SAFETY: this test is the only place that sets the variable in this
    // process; it is read synchronously by connect_or_spawn below.
    unsafe {
        std::env::set_var("DOT_CODE_DAEMON_BIN", daemon_bin);
    }
    let mut client = Client::connect_or_spawn(&home).expect("auto-spawn daemon");
    let created = client
        .request(HostRequest::CreateSession {
            cwd: temp.path().to_string_lossy().into_owned(),
            title: Some("autospawn".to_string()),
            tool: Some("bash".to_string()),
            model: None,
            effort: None,
            name: None,
            role: None,
        })
        .expect("create after auto-spawn");
    let HostResponse::Snapshot { snapshot } = created else {
        panic!("expected snapshot");
    };
    assert_eq!(snapshot.title, "autospawn");
    client.shutdown().expect("shutdown");
    daemon::wait_ready(&home, Duration::from_secs(0)).ok();
    // Socket file is cleaned up once the daemon exits; poll briefly.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while daemon::socket_exists(&home) && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(
        !daemon::socket_exists(&home),
        "daemon socket cleaned up after shutdown"
    );
}

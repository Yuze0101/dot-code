//! Local daemon transport end-to-end tests (Unix socket + JSON-RPC lines).
#![cfg(unix)]

mod common;
use common::*;
use dot_code::app::host::{HostRequest, HostResponse};
use dot_code::app::protocol::{AttachRequest, SessionEvent};
use dot_code::core::agent::AgentEvent;
use dot_code::host::{Config, Home};
use dot_code::server::client::{self, Client};
use dot_code::server::daemon;
use std::sync::{Arc, Barrier};
use std::time::Duration;

struct DaemonGuard {
    home: Home,
}

impl Drop for DaemonGuard {
    fn drop(&mut self) {
        let _ = client::stop_daemon(&self.home, Duration::from_secs(5));
    }
}

fn spawn_daemon(home: Home) -> std::thread::JoinHandle<Result<(), String>> {
    std::thread::spawn(move || daemon::serve(home, Config::default(), Vec::new()))
}

fn wait_for_daemon(home: &Home) {
    daemon::wait_ready(home, Duration::from_secs(10)).expect("daemon socket ready");
}

#[test]
fn daemon_workspace_files_loads_two_levels_by_default_and_deeper_on_demand() {

    let temp = tempfile::tempdir().unwrap();
    let home = Home::at(temp.path().join("home"));
    home.ensure().unwrap();
    let cwd = temp.path().join("workspace");
    std::fs::create_dir_all(cwd.join("desktop/src/ui")).unwrap();
    std::fs::write(cwd.join("desktop/App.tsx"), "app").unwrap();
    std::fs::write(cwd.join("desktop/src/ui/Thread.tsx"), "thread").unwrap();
    let handle = spawn_daemon(home.clone());
    wait_for_daemon(&home);

    let mut client = Client::connect(&home).expect("connect");
    let HostResponse::Snapshot { snapshot } = client
        .request(HostRequest::CreateSession {
            cwd: cwd.to_string_lossy().into_owned(),
            title: Some("files".to_string()),
            tool: None,
            model: None,
            effort: None,
            name: None,
            role: None,
        })
        .expect("create session")
    else {
        panic!("expected snapshot");
    };
    let session_id = snapshot.session_id;

    let HostResponse::WorkspaceFiles { files } = client
        .request(HostRequest::WorkspaceFiles {
            session_id: session_id.clone(),
            depth: None,
        })
        .expect("default workspace files")
    else {
        panic!("expected workspace files");
    };
    let paths: Vec<&str> = files.entries.iter().map(|entry| entry.path.as_str()).collect();
    assert!(paths.contains(&"desktop"), "{paths:?}");
    assert!(paths.contains(&"desktop/App.tsx"), "{paths:?}");
    assert!(paths.contains(&"desktop/src"), "{paths:?}");
    assert!(paths.contains(&"desktop/src/ui"), "{paths:?}");
    assert!(!paths.contains(&"desktop/src/ui/Thread.tsx"), "{paths:?}");
    let ui = files.entries.iter().find(|entry| entry.path == "desktop/src/ui").unwrap();
    assert!(ui.truncated, "desktop/src/ui should signal deeper children");

    let HostResponse::WorkspaceFiles { files } = client
        .request(HostRequest::WorkspaceFiles {
            session_id: session_id.clone(),
            depth: Some(3),
        })
        .expect("deeper workspace files")
    else {
        panic!("expected workspace files");
    };
    let paths: Vec<&str> = files.entries.iter().map(|entry| entry.path.as_str()).collect();
    assert!(paths.contains(&"desktop/src/ui"), "{paths:?}");
    assert!(paths.contains(&"desktop/src/ui/Thread.tsx"), "{paths:?}");

    let HostResponse::WorkspaceFileContent { path, text, truncated } = client
        .request(HostRequest::WorkspaceFileRead {
            session_id: session_id.clone(),
            path: "desktop/src/ui/Thread.tsx".to_string(),
        })
        .expect("read workspace file")
    else {
        panic!("expected workspace file content");
    };
    assert_eq!(path, "desktop/src/ui/Thread.tsx");
    assert_eq!(text, "thread");
    assert!(!truncated);
    let outside = client.request(HostRequest::WorkspaceFileRead {
        session_id: session_id.clone(),
        path: "../outside.txt".to_string(),
    });
    assert!(outside.is_err(), "parent traversal must be rejected");

    let _ = client.request(HostRequest::Shutdown);
    let _ = handle.join();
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
fn daemon_lease_is_advisory_and_host_serializes_commands_from_any_client() {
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

    // Second writer request reports the lease holder, but does not block it
    // from sending commands: the host serializes all client input.
    let attach_second = second
        .attach(AttachRequest {
            session_id: id.clone(),
            cursor: None,
            writer: true,
        })
        .expect("attach second");
    assert!(!attach_second.writer);
    assert_eq!(attach_second.writer_client.as_deref(), Some(owner.as_str()));

    // A non-owner client can still rename; the host applies it in order.
    let renamed_by_second = second
        .request(HostRequest::Rename {
            session_id: id.clone(),
            title: "renamed-by-second".to_string(),
        })
        .expect("non-owner rename accepted");
    let HostResponse::Snapshot { snapshot } = renamed_by_second else {
        panic!("expected snapshot");
    };
    assert_eq!(snapshot.title, "renamed-by-second");

    // The owner can rename too and sees the latest state.
    let renamed_by_owner = first
        .request(HostRequest::Rename {
            session_id: id.clone(),
            title: "renamed-by-owner".to_string(),
        })
        .expect("owner rename");
    let HostResponse::Snapshot { snapshot } = renamed_by_owner else {
        panic!("expected snapshot");
    };
    assert_eq!(snapshot.title, "renamed-by-owner");

    // Detach releases the lease; the second client can claim it.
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

#[test]
fn daemon_restart_replaces_the_running_process() {
    let temp = tempfile::tempdir().unwrap();
    let home = Home::at(temp.path().join("home"));
    home.ensure().unwrap();
    let daemon_bin = env!("CARGO_BIN_EXE_dot-code");
    // SAFETY: the value is the same one the auto-spawn test sets; this test
    // reads it synchronously through the restart below.
    unsafe {
        std::env::set_var("DOT_CODE_DAEMON_BIN", daemon_bin);
    }
    let mut client = Client::connect_or_spawn(&home).expect("auto-spawn daemon");
    assert!(client.request(HostRequest::ListSessions).is_ok());
    client::restart_daemon(&home, &[]).expect("restart daemon");
    let mut fresh = Client::connect(&home).expect("connect after restart");
    assert!(fresh.request(HostRequest::ListSessions).is_ok());
    assert!(client::stop_daemon(&home, Duration::from_secs(5)).expect("stop"));
    assert!(!client::stop_daemon(&home, Duration::from_secs(1)).expect("stop when stopped"));
}

#[test]
fn two_clients_share_one_live_turn_and_stats_models_over_daemon() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);
    let home = Home::at(&env.home);
    let config = Config {
        default_model: Some("fake-model".to_string()),
        gateway: Some(env.gateway.clone()),
        ..Config::default()
    };
    home.ensure().unwrap();
    let handle = {
        let home = home.clone();
        let modes = env.modes.clone();
        std::thread::spawn(move || daemon::serve(home, config, vec![modes]))
    };
    wait_for_daemon(&home);

    let mut writer = Client::connect(&home).expect("writer connect");
    let mut observer = Client::connect(&home).expect("observer connect");

    // Model catalog is exposed over the daemon and proxied to the gateway.
    let models = writer.request(HostRequest::ListModels).expect("models");
    let HostResponse::Models { models } = models else {
        panic!("expected models, got {models:?}");
    };
    assert!(
        models.iter().any(|model| model.id == "fake-model"),
        "{models:?}"
    );

    let created = writer
        .request(HostRequest::CreateSession {
            cwd: env.work.to_string_lossy().into_owned(),
            title: Some("shared live".to_string()),
            tool: Some("bash".to_string()),
            model: Some("fake-model".to_string()),
            effort: None,
            name: None,
            role: None,
        })
        .expect("create");
    let HostResponse::Snapshot { snapshot } = created else {
        panic!("expected snapshot");
    };
    let id = snapshot.session_id.clone();

    let writer_attach = writer
        .attach(AttachRequest {
            session_id: id.clone(),
            cursor: None,
            writer: true,
        })
        .expect("writer attach");
    assert!(writer_attach.writer);
    let observer_attach = observer
        .attach(AttachRequest {
            session_id: id.clone(),
            cursor: None,
            writer: false,
        })
        .expect("observer attach");
    assert!(!observer_attach.writer);

    writer
        .request(HostRequest::SubmitTurn {
            session_id: id.clone(),
            text: "bash task".to_string(),
            images: Vec::new(),
            steers: Vec::new(),
        })
        .expect("submit turn");

    // Both clients receive the same ordered live stream and finish event.
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let mut observer_saw_agent = false;
    let mut observer_seq = Vec::new();
    let mut finished = false;
    while std::time::Instant::now() < deadline && !finished {
        match observer
            .next_event(Some(Duration::from_millis(500)))
            .unwrap()
        {
            Some(envelope) => {
                observer_seq.push(envelope.seq);
                match envelope.event {
                    SessionEvent::Agent { .. } => observer_saw_agent = true,
                    SessionEvent::TurnFinished { status, error, .. } => {
                        assert!(error.is_none(), "turn error: {error:?}");
                        assert_eq!(status, "completed");
                        finished = true;
                    }
                    _ => {}
                }
            }
            None => {}
        }
    }
    assert!(finished, "observer did not see TurnFinished");
    assert!(observer_saw_agent, "observer saw no agent events");
    let mut previous = 0;
    for seq in &observer_seq {
        assert!(*seq > previous, "event seq must increase: {observer_seq:?}");
        previous = *seq;
    }

    // The writer sees the same finished stream (possibly buffered).
    let mut writer_finished = false;
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while std::time::Instant::now() < deadline && !writer_finished {
        for envelope in writer.take_events() {
            if matches!(envelope.event, SessionEvent::TurnFinished { .. }) {
                writer_finished = true;
            }
        }
        if !writer_finished {
            match writer.next_event(Some(Duration::from_millis(200))).unwrap() {
                Some(envelope) if matches!(envelope.event, SessionEvent::TurnFinished { .. }) => {
                    writer_finished = true;
                }
                _ => {}
            }
        }
    }
    assert!(writer_finished, "writer did not see TurnFinished");

    // The transcript on disk has the real tool output and the turn is idle.
    let snapshot = writer
        .request(HostRequest::Snapshot {
            session_id: id.clone(),
        })
        .expect("snapshot");
    let HostResponse::Snapshot { snapshot } = snapshot else {
        panic!("expected snapshot");
    };
    assert!(!snapshot.running, "turn should be finished");
    let dir = home.session_dir(&id);
    let transcript = std::fs::read_to_string(dir.join("transcript.json")).unwrap();
    assert!(transcript.contains("hello-from-bash"), "{transcript}");
    assert_eq!(
        std::fs::read_to_string(env.work.join("out.txt")).unwrap(),
        "hello-from-bash\n"
    );

    // Stats now reports the recorded turn.
    let stats = writer
        .request(HostRequest::Stats {
            session: Some(id.clone()),
            cwd: None,
        })
        .expect("stats");
    let HostResponse::Stats { summary, records } = stats else {
        panic!("expected stats");
    };
    assert_eq!(records.len(), 1, "one recorded turn");
    assert!(summary.turns >= 1, "summary: {summary:?}");

    // The observer (read-only attach) can submit too; the session is idle so
    // it starts immediately. This is what lets TUI and desktop share a session.
    let submitted = observer
        .request(HostRequest::SubmitTurn {
            session_id: id.clone(),
            text: "bash task".to_string(),
            images: Vec::new(),
            steers: Vec::new(),
        })
        .expect("observer submit accepted");
    let HostResponse::TurnSubmitted { ahead } = submitted else {
        panic!("expected TurnSubmitted, got {submitted:?}");
    };
    assert_eq!(ahead, 0, "idle session starts the turn immediately");

    // Wait for the observer's turn to finish.
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let mut finishes = 0;
    while std::time::Instant::now() < deadline && finishes < 1 {
        match observer
            .next_event_for(&id, Some(Duration::from_millis(500)))
            .unwrap()
        {
            Some(envelope) => {
                if let SessionEvent::TurnFinished { status, error, .. } = envelope.event {
                    assert!(error.is_none(), "turn error: {error:?}");
                    assert_eq!(status, "completed");
                    finishes += 1;
                }
            }
            None => {}
        }
    }
    assert_eq!(finishes, 1, "observer saw its turn complete");

    // The transcript now has two recorded turns.
    let stats = writer
        .request(HostRequest::Stats {
            session: Some(id.clone()),
            cwd: None,
        })
        .expect("stats after observer turn");
    let HostResponse::Stats { records, .. } = stats else {
        panic!("expected stats");
    };
    assert_eq!(records.len(), 2, "two recorded turns");

    writer.shutdown().expect("shutdown");
    handle.join().unwrap().unwrap();
}

#[test]
fn remote_controller_drives_daemon_hosted_session_like_the_tui() {
    use dot_code::app::controller::SessionController;
    use dot_code::app::transport::HostTransport;
    use dot_code::server::client::SharedClient;
    use std::sync::Arc;

    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);
    let home = Home::at(&env.home);
    let config = Config {
        default_model: Some("fake-model".to_string()),
        gateway: Some(env.gateway.clone()),
        ..Config::default()
    };
    home.ensure().unwrap();
    let handle = {
        let home = home.clone();
        let modes = env.modes.clone();
        std::thread::spawn(move || daemon::serve(home, config, vec![modes]))
    };
    wait_for_daemon(&home);

    // Request connection (like App::remote_request) and an event subscription
    // (like the TUI's background event thread).
    let request_client = Client::connect(&home).expect("connect request");
    let shared = Arc::new(SharedClient::new(request_client));
    let mut events_client = Client::connect(&home).expect("connect events");

    let created = shared
        .request(HostRequest::CreateSession {
            cwd: env.work.to_string_lossy().into_owned(),
            title: Some("remote-ctrl".to_string()),
            tool: Some("bash".to_string()),
            model: Some("fake-model".to_string()),
            effort: None,
            name: None,
            role: None,
        })
        .expect("create");
    let HostResponse::Snapshot { snapshot } = created else {
        panic!("expected snapshot");
    };
    let id = snapshot.session_id.clone();
    let attach = events_client
        .attach(AttachRequest {
            session_id: id.clone(),
            cursor: None,
            writer: true,
        })
        .expect("attach events");
    assert!(attach.snapshot.history.is_some());

    // The UI installs a remote snapshot into a controller (what the TUI does
    // once it receives Attached).
    let transport: Arc<dyn HostTransport> = shared.clone();
    let mut controller = SessionController::new();
    controller.install_remote(&attach.snapshot, &home, transport, true);
    assert!(controller.has_handle(), "remote install counts as a handle");
    assert!(controller.is_remote());
    assert_eq!(controller.session_id(), Some(id.as_str()));
    assert_eq!(
        controller.session_meta().map(|meta| meta.title.as_str()),
        Some("remote-ctrl")
    );
    assert!(!controller.is_running());

    // Remote setting changes hit the daemon and update the cached meta.
    controller.set_model(Some("fake-model")).expect("set model");
    assert_eq!(
        controller
            .session_meta()
            .and_then(|meta| meta.model.clone())
            .as_deref(),
        Some("fake-model")
    );
    controller.set_tool("bash").expect("set tool");
    controller
        .set_effort(Some("high"), None)
        .expect("set effort");
    controller
        .set_context_window(Some(128_000))
        .expect("set window");
    controller.rename("renamed-remote").expect("rename");
    assert_eq!(
        controller.session_meta().map(|meta| meta.title.as_str()),
        Some("renamed-remote")
    );

    // Starting a turn goes through the transport; events arrive on the
    // subscription connection and mark the controller running.
    controller
        .start_turn(
            &home,
            &Config::default(),
            "bash task".to_string(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            std::sync::mpsc::channel().0,
        )
        .expect("remote start turn");
    assert!(
        controller.is_running(),
        "remote turn starts the running state"
    );

    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let mut saw_turn_started = false;
    let mut saw_agent_output = false;
    let mut finished = None;
    while std::time::Instant::now() < deadline && finished.is_none() {
        match events_client
            .next_event_for(&id, Some(Duration::from_millis(500)))
            .unwrap()
        {
            Some(envelope) => match envelope.event {
                SessionEvent::Agent {
                    event: AgentEvent::TurnStarted { .. },
                } => saw_turn_started = true,
                SessionEvent::Agent {
                    event: AgentEvent::TextDelta { .. } | AgentEvent::ToolFinished { .. },
                } => saw_agent_output = true,
                SessionEvent::TurnFinished { status, error, .. } => {
                    finished = Some((status, error));
                }
                _ => {}
            },
            None => {}
        }
    }
    assert!(saw_turn_started, "saw TurnStarted");
    let (status, error) = finished.expect("turn finished event");
    assert_eq!(status, "completed", "error: {error:?}");
    assert!(error.is_none());
    assert!(saw_agent_output, "saw agent streaming/tool events");
    controller.note_remote_turn_finished();
    assert!(!controller.is_running());

    // The real tool ran inside the daemon's turn.
    assert_eq!(
        std::fs::read_to_string(env.work.join("out.txt")).unwrap(),
        "hello-from-bash\n"
    );

    // Context operations work remotely too: drop one transcript item through
    // the daemon, then clear the context and see it empty on disk.
    let dir = controller.cached_session_dir().unwrap();
    let before = controller.refresh_context_items(&dir).unwrap().len();
    assert!(before > 0, "turn recorded transcript items");
    controller.drop_context_item(0).expect("drop context item");
    let after_drop = controller.refresh_context_items(&dir).unwrap().len();
    assert_eq!(after_drop, before - 1, "one item dropped through daemon");
    controller.clear_context().expect("clear context");
    assert_eq!(
        controller.refresh_context_items(&dir).unwrap().len(),
        0,
        "context cleared through the daemon"
    );

    // Detach + remove through the transport, as /drop does.
    controller
        .archive_current(true)
        .expect("archive through daemon");
    events_client.detach(&id).expect("detach");
    shared
        .request(HostRequest::RemoveSession {
            session_id: id.clone(),
        })
        .expect("remove");
    let list = shared.request(HostRequest::ListSessions).expect("list");
    let HostResponse::Sessions { sessions } = list else {
        panic!("expected sessions");
    };
    assert!(sessions.is_empty(), "session removed");

    events_client.shutdown().expect("shutdown");
    handle.join().unwrap().unwrap();
}

#[test]
fn cli_exec_uses_a_running_daemon_and_shares_the_session() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);
    let home = Home::at(&env.home);
    let config = Config {
        default_model: Some("fake-model".to_string()),
        gateway: Some(env.gateway.clone()),
        ..Config::default()
    };
    home.ensure().unwrap();
    let handle = {
        let home = home.clone();
        let modes = env.modes.clone();
        std::thread::spawn(move || daemon::serve(home, config, vec![modes]))
    };
    wait_for_daemon(&home);

    // First exec creates a session through the daemon.
    let first = env.run(&[
        "exec",
        "--model",
        "fake-model",
        "--tool",
        "bash",
        "bash task",
    ]);
    assert!(
        first.status.success(),
        "exec via daemon failed: {}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&first.stdout).trim(), "Bash done.");
    assert_eq!(
        std::fs::read_to_string(env.work.join("out.txt")).unwrap(),
        "hello-from-bash\n"
    );
    let sessions = env.sessions();
    assert_eq!(sessions.len(), 1, "one session created through the daemon");
    let id = sessions[0]
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();

    // The daemon still hosts that session; a second exec targeting it shares
    // the same transcript instead of opening a second lock.
    let second = env.run(&[
        "exec",
        "--session",
        &id,
        "--model",
        "fake-model",
        "bash task",
    ]);
    assert!(
        second.status.success(),
        "second exec via daemon failed: {}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&second.stdout).trim(), "Bash done.");
    assert_eq!(env.sessions().len(), 1, "still the same session");

    let journal = std::fs::read_to_string(sessions[0].join("journal.jsonl")).unwrap();
    let turns = journal
        .lines()
        .filter(|line| line.contains("\"turn_finished\""))
        .count();
    assert_eq!(turns, 2, "both exec turns recorded in the same session");

    // Shut the daemon down through the socket so the test exits.
    let mut client = Client::connect(&home).expect("connect");
    client.shutdown().expect("shutdown");
    handle.join().unwrap().unwrap();
}

#[test]
fn cli_daemon_lifecycle_status_and_version_json() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);

    let before = env.run(&["daemon", "status", "--json"]);
    assert!(
        before.status.success(),
        "status failed: {}",
        String::from_utf8_lossy(&before.stderr)
    );
    let before_json: serde_json::Value = serde_json::from_slice(&before.stdout).unwrap();
    assert_eq!(before_json["running"], false);
    assert!(before_json["pid"].is_null());
    assert!(
        before_json["socket"]
            .as_str()
            .unwrap()
            .ends_with("dot-code.sock")
    );
    assert_eq!(before_json["version"], env!("CARGO_PKG_VERSION"));

    let version = env.run(&["daemon", "version", "--json"]);
    assert!(
        version.status.success(),
        "version failed: {}",
        String::from_utf8_lossy(&version.stderr)
    );
    let version_json: serde_json::Value = serde_json::from_slice(&version.stdout).unwrap();
    assert_eq!(version_json["name"], "dot-code-app-server");
    assert_eq!(version_json["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(
        version_json["protocolVersion"],
        dot_code::app::protocol::PROTOCOL_VERSION
    );

    let start = env.run(&["daemon", "start"]);
    assert!(
        start.status.success(),
        "daemon start failed: stdout={} stderr={}",
        String::from_utf8_lossy(&start.stdout),
        String::from_utf8_lossy(&start.stderr)
    );
    assert!(
        String::from_utf8_lossy(&start.stdout).contains("daemon started"),
        "start output: {}",
        String::from_utf8_lossy(&start.stdout)
    );
    let _guard = DaemonGuard {
        home: Home::at(&env.home),
    };

    let running = env.run(&["daemon", "status", "--json"]);
    assert!(running.status.success());
    let running_json: serde_json::Value = serde_json::from_slice(&running.stdout).unwrap();
    assert_eq!(running_json["running"], true);
    assert!(running_json["pid"].as_u64().is_some_and(|pid| pid > 0));
    let status_text = env.run(&["daemon", "status"]);
    assert!(
        String::from_utf8_lossy(&status_text.stdout).contains("daemon running (pid"),
        "status text: {}",
        String::from_utf8_lossy(&status_text.stdout)
    );

    let stop = env.run(&["daemon", "stop"]);
    assert!(
        stop.status.success(),
        "daemon stop failed: stdout={} stderr={}",
        String::from_utf8_lossy(&stop.stdout),
        String::from_utf8_lossy(&stop.stderr)
    );
    assert!(
        String::from_utf8_lossy(&stop.stdout).contains("daemon stopped"),
        "stop output: {}",
        String::from_utf8_lossy(&stop.stdout)
    );

    let after = env.run(&["daemon", "status", "--json"]);
    let after_json: serde_json::Value = serde_json::from_slice(&after.stdout).unwrap();
    assert_eq!(after_json["running"], false);

    let again = env.run(&["daemon", "stop"]);
    assert!(again.status.success());
    assert!(
        String::from_utf8_lossy(&again.stdout).contains("no daemon running"),
        "second stop output: {}",
        String::from_utf8_lossy(&again.stdout)
    );
}

#[test]
fn concurrent_daemon_start_and_stop_are_serialized() {
    let temp = tempfile::tempdir().unwrap();
    let home = Home::at(temp.path().join("home"));
    home.ensure().unwrap();
    let daemon_bin = env!("CARGO_BIN_EXE_dot-code");
    // SAFETY: the value matches the one used by the other auto-spawn tests.
    unsafe {
        std::env::set_var("DOT_CODE_DAEMON_BIN", daemon_bin);
    }
    let _guard = DaemonGuard { home: home.clone() };

    let barrier = Arc::new(Barrier::new(4));
    let starters: Vec<_> = (0..4)
        .map(|_| {
            let home = home.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                client::start_daemon(&home, &[])
            })
        })
        .collect();
    for starter in starters {
        starter.join().unwrap().expect("concurrent start succeeds");
    }
    assert!(
        daemon::status(&home).running,
        "exactly one daemon is listening"
    );

    let barrier = Arc::new(Barrier::new(4));
    let stoppers: Vec<_> = (0..4)
        .map(|_| {
            let home = home.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                client::stop_daemon(&home, Duration::from_secs(10))
            })
        })
        .collect();
    let mut stopped = 0;
    for stopper in stoppers {
        if stopper.join().unwrap().expect("concurrent stop succeeds") {
            stopped += 1;
        }
    }
    assert_eq!(
        stopped, 1,
        "only the first stop should find a daemon running"
    );
    assert!(!daemon::status(&home).running, "daemon stopped");
    assert!(
        !client::stop_daemon(&home, Duration::from_secs(1)).expect("stop when stopped"),
        "no daemon left to stop"
    );
}

#[test]
fn client_falls_back_to_legacy_host_request_when_daemon_lacks_initialize() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    let temp = tempfile::tempdir().unwrap();
    let home = Home::at(temp.path().join("home"));
    home.ensure().unwrap();
    let dir = daemon::ensure_run_dir(&home).unwrap();
    let socket = daemon::socket_path(&home);
    let listener = UnixListener::bind(&socket).unwrap();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut writer = stream.try_clone().unwrap();
        let mut reader = BufReader::new(stream);
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                break;
            }
            let request: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
            let id = request["id"].clone();
            let method = request["method"].as_str().unwrap_or_default();
            let (response, stop) = match method {
                "initialize" => (
                    serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {
                            "code": -32601,
                            "message": "unknown method initialize"
                        }
                    }),
                    false,
                ),
                "host.request" => {
                    let request_method = request["params"]["method"].as_str().unwrap_or_default();
                    match request_method {
                        "list_sessions" => (
                            serde_json::json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": { "kind": "sessions", "sessions": [] }
                            }),
                            false,
                        ),
                        "shutdown" => (
                            serde_json::json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": { "kind": "done" }
                            }),
                            true,
                        ),
                        other => panic!("unexpected host.request: {other}"),
                    }
                }
                other => panic!("unexpected method from new client: {other}"),
            };
            writeln!(writer, "{response}").unwrap();
            writer.flush().unwrap();
            if stop {
                break;
            }
        }
    });

    let mut client = Client::connect(&home).expect("legacy daemon connects without handshake");
    let listed = client
        .request(HostRequest::ListSessions)
        .expect("legacy request works");
    assert!(matches!(listed, HostResponse::Sessions { sessions } if sessions.is_empty()));

    // Shutdown is also a legacy host.request; the fake server exits after it.
    client.shutdown().expect("legacy shutdown works");
    drop(client);
    server.join().unwrap();
    let _ = dir;
}

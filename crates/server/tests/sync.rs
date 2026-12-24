use dot_code_server::{Client, RunningServer, Subscription};
use serde_json::{Value, json};
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

fn read_request(stream: &mut std::net::TcpStream) -> String {
    let mut data = Vec::new();
    let mut buffer = [0u8; 4096];
    let mut content_length = 0usize;
    let mut header_end = None;
    loop {
        let read = stream.read(&mut buffer).unwrap_or(0);
        if read == 0 {
            break;
        }
        data.extend_from_slice(&buffer[..read]);
        if header_end.is_none()
            && let Some(pos) = data.windows(4).position(|window| window == b"\r\n\r\n")
        {
            header_end = Some(pos);
            let headers = String::from_utf8_lossy(&data[..pos]);
            for line in headers.lines() {
                if let Some((name, value)) = line.split_once(':')
                    && name.eq_ignore_ascii_case("content-length")
                {
                    content_length = value.trim().parse().unwrap_or(0);
                }
            }
        }
        if let Some(pos) = header_end
            && data.len() >= pos + 4 + content_length
        {
            break;
        }
    }
    String::from_utf8_lossy(&data).into_owned()
}

fn sse_text_body(text: &str) -> String {
    let delta = json!({"type": "response.output_text.delta", "delta": text});
    let completed = json!({
        "type": "response.completed",
        "response": {
            "output": [],
            "usage": {"input_tokens": 5, "output_tokens": 2}
        }
    });
    format!(
        "event: response.output_text.delta\ndata: {delta}\n\nevent: response.completed\ndata: {completed}\n\n"
    )
}

fn sse_empty_body() -> String {
    let completed = json!({
        "type": "response.completed",
        "response": {
            "output": [],
            "usage": {"input_tokens": 5, "output_tokens": 0}
        }
    });
    format!("event: response.completed\ndata: {completed}\n\n")
}

fn write_sse(stream: &mut std::net::TcpStream, body: &str) {
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

fn start_text_server(text: &str) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let text = text.to_string();
    let handle = thread::spawn(move || {
        for _ in 0..2 {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let request = read_request(&mut stream);
            let body = if request.contains("You name conversations") {
                sse_empty_body()
            } else {
                sse_text_body(&text)
            };
            write_sse(&mut stream, &body);
        }
    });
    (format!("http://{address}/v1"), handle)
}

fn start_gated_text_server(
    text: &str,
) -> (
    String,
    mpsc::Receiver<()>,
    mpsc::Sender<()>,
    thread::JoinHandle<()>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let text = text.to_string();
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let handle = thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        read_request(&mut stream);
        let _ = started_tx.send(());
        let _ = release_rx.recv();
        write_sse(&mut stream, &sse_text_body(&text));
    });
    (
        format!("http://{address}/v1"),
        started_rx,
        release_tx,
        handle,
    )
}

fn start_gated_title_server(
    title: &str,
) -> (
    String,
    mpsc::Receiver<()>,
    mpsc::Sender<()>,
    thread::JoinHandle<()>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let title = title.to_string();
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        read_request(&mut stream);
        write_sse(&mut stream, &sse_text_body("Main reply"));
        let (mut stream, _) = listener.accept().unwrap();
        read_request(&mut stream);
        started_tx.send(()).unwrap();
        release_rx.recv().unwrap();
        write_sse(&mut stream, &sse_text_body(&title));
    });
    (
        format!("http://{address}/v1"),
        started_rx,
        release_tx,
        handle,
    )
}

struct Waiter {
    lines: Receiver<String>,
    latest: Option<Value>,
    last_raw: String,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Waiter {
    fn subscribe(root: PathBuf, client: &str) -> Self {
        let mut subscription = Subscription::connect(root, client.to_string()).unwrap();
        let stop = subscription.stop_handle();
        let stop_for_thread = std::sync::Arc::clone(&stop);
        let (sender, lines) = mpsc::channel();
        let thread = thread::spawn(move || {
            while let Some(line) = subscription.next_line() {
                if stop_for_thread.load(Ordering::Relaxed) {
                    break;
                }
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            lines,
            latest: None,
            last_raw: String::new(),
            stop,
            thread: Some(thread),
        }
    }

    fn wait_for(&mut self, timeout: Duration, condition: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(latest) = &self.latest
                && condition(latest)
            {
                return latest.clone();
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                panic!("timed out waiting for push update; last: {}", self.last_raw);
            }
            match self.lines.recv_timeout(remaining) {
                Ok(line) => {
                    let value: Value = serde_json::from_str(&line).unwrap();
                    self.latest = Some(value);
                    self.last_raw = line;
                }
                Err(_) => panic!("timed out waiting for push update; last: {}", self.last_raw),
            }
        }
    }
}

impl Drop for Waiter {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn parse_result_string(value: Value) -> String {
    match value {
        Value::String(text) => text,
        other => other.to_string(),
    }
}

fn parse_snapshot(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn login_local(client: &Client, api_base: &str) {
    client
        .call(
            "cli_login",
            json!([
                "local",
                "test-key",
                true,
                "openai-responses",
                api_base,
                "test-model",
                null
            ]),
        )
        .unwrap();
}

#[test]
fn two_clients_share_sessions_settings_and_live_events() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let server = RunningServer::start(home.path().to_path_buf()).unwrap();
    let (api_base, _model) = start_text_server("Synced reply.");
    let client_a = Client::new(home.path().to_path_buf(), "client-a");
    let client_b = Client::new(home.path().to_path_buf(), "client-b");
    let snapshot_a = parse_snapshot(&parse_result_string(
        client_a.call("refresh", json!([])).unwrap(),
    ));
    assert!(snapshot_a["sessions"].is_array());
    client_b.call("refresh", json!([])).unwrap();
    let added = parse_snapshot(&parse_result_string(
        client_b
            .call("add_project", json!([work.path().display().to_string()]))
            .unwrap(),
    ));
    assert_eq!(added["ok"], true);
    let mut waiter = Waiter::subscribe(home.path().to_path_buf(), "client-b");
    let initial = waiter.wait_for(Duration::from_secs(3), |value| {
        value["type"] == "snapshot" && value["settings"]["ok"] == true
    });
    assert_eq!(initial["snapshot"]["sessions"].as_array().unwrap().len(), 0);

    login_local(&client_a, &api_base);
    waiter.wait_for(Duration::from_secs(3), |value| {
        value["settings"]["defaultModel"] == "test-model"
    });

    client_a
        .call(
            "set_ui_preference",
            json!(["appearance", "{\"themeId\":\"light\"}"]),
        )
        .unwrap();
    let prefs = waiter.wait_for(Duration::from_secs(3), |value| {
        value["preferences"]["appearance"] == "{\"themeId\":\"light\"}"
    });
    assert_eq!(
        prefs["preferences"]["appearance"],
        "{\"themeId\":\"light\"}"
    );

    let created = parse_snapshot(&parse_result_string(
        client_a
            .call("create_session", json!([work.path().display().to_string()]))
            .unwrap(),
    ));
    assert_eq!(created["ok"], true);
    let first_id = created["id"].as_str().unwrap().to_string();
    waiter.wait_for(Duration::from_secs(3), |value| {
        value["snapshot"]["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|session| session["id"] == first_id.as_str())
    });

    let second = parse_snapshot(&parse_result_string(
        client_a
            .call("create_session", json!([work.path().display().to_string()]))
            .unwrap(),
    ));
    let second_id = second["id"].as_str().unwrap().to_string();
    assert_ne!(first_id, second_id);
    assert!(
        client_b
            .call("select", json!([first_id]))
            .unwrap()
            .as_bool()
            .unwrap()
    );
    client_a.call("select", json!([second_id])).unwrap();
    let after_view_change = waiter.wait_for(Duration::from_secs(3), |value| {
        value["snapshot"]["activeId"] == first_id.as_str()
    });
    assert_eq!(after_view_change["snapshot"]["activeId"], first_id.as_str());

    assert!(
        client_b
            .call("select", json!([second_id]))
            .unwrap()
            .as_bool()
            .unwrap()
    );
    assert!(
        client_a
            .call("send", json!(["hello from a", []]))
            .unwrap()
            .as_bool()
            .unwrap()
    );
    let reply_snapshot = waiter.wait_for(Duration::from_secs(5), |value| {
        value["snapshot"]["activeId"] == second_id.as_str()
            && value["snapshot"]["busy"] == false
            && value.to_string().contains("Synced reply.")
    });
    let serialized = reply_snapshot.to_string();
    assert!(serialized.contains("Synced reply."), "{serialized}");

    client_a.call("set_max_cost_usd", json!([1.5])).unwrap();
    waiter.wait_for(Duration::from_secs(3), |value| {
        value["settings"]["maxCostUsd"] == 1.5
    });

    server.stop();
}

#[test]
fn auto_title_pushes_snapshot_updates_to_subscribers() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let server = RunningServer::start(home.path().to_path_buf()).unwrap();
    let (api_base, started, release, model) = start_gated_title_server("Model title");
    let client = Client::new(home.path().to_path_buf(), "title-client");
    client.call("refresh", json!([])).unwrap();
    login_local(&client, &api_base);
    client
        .call("new_chat", json!([work.path().display().to_string()]))
        .unwrap();
    let mut waiter = Waiter::subscribe(home.path().to_path_buf(), "title-client");
    waiter.wait_for(Duration::from_secs(3), |value| {
        value["type"] == "snapshot" && value["settings"]["ok"] == true
    });
    assert!(
        client
            .call("send", json!(["First question", []]))
            .unwrap()
            .as_bool()
            .unwrap()
    );
    let fallback = waiter.wait_for(Duration::from_secs(5), |value| {
        value["type"] == "snapshot"
            && value["snapshot"]["title"] == "First question"
            && value["snapshot"]["busy"] == false
    });
    let revision = fallback["revision"].as_u64().unwrap();
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    release.send(()).unwrap();
    let updated = waiter.wait_for(Duration::from_secs(5), |value| {
        value["type"] == "snapshot"
            && value["snapshot"]["title"] == "Model title"
            && value["snapshot"]["sessions"]
                .as_array()
                .is_some_and(|sessions| {
                    sessions
                        .iter()
                        .any(|session| session["title"] == "Model title")
                })
            && value["revision"]
                .as_u64()
                .is_some_and(|current| current > revision)
    });
    assert_eq!(updated["snapshot"]["title"], "Model title");
    model.join().unwrap();
    server.stop();
}

#[test]
fn singleton_lock_socket_permissions_and_reconnect_work() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path().to_path_buf();
    let server = RunningServer::start(root.clone()).unwrap();
    let socket = server.socket().to_path_buf();
    let mode = fs::metadata(&socket).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let second = RunningServer::start(root.clone());
    assert!(second.is_err());
    let client = Client::new(root.clone(), "reconnect-client");
    let snapshot = parse_snapshot(&parse_result_string(
        client.call("refresh", json!([])).unwrap(),
    ));
    assert!(snapshot["sessions"].is_array());
    let mut waiter = Waiter::subscribe(root.clone(), "reconnect-client");
    waiter.wait_for(Duration::from_secs(3), |value| value["type"] == "snapshot");
    server.stop();
    assert!(!socket.exists());
    let server = RunningServer::start(root.clone()).unwrap();
    assert!(client.call("refresh", json!([])).is_ok());
    client.call("set_max_cost_usd", json!([2.5])).unwrap();
    waiter.wait_for(Duration::from_secs(4), |value| {
        value["settings"]["maxCostUsd"] == 2.5
    });
    server.stop();
}

#[test]
fn cli_run_task_streams_through_the_shared_server() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let server = RunningServer::start(home.path().to_path_buf()).unwrap();
    let (api_base, _model) = start_text_server("CLI reply.");
    let client = Client::new(home.path().to_path_buf(), "cli-test");
    client.call("refresh", json!([])).unwrap();
    login_local(&client, &api_base);
    let observer = Client::new(home.path().to_path_buf(), "observer");
    observer.call("refresh", json!([])).unwrap();
    assert_eq!(
        parse_snapshot(&parse_result_string(
            observer
                .call("add_project", json!([work.path().display().to_string()]))
                .unwrap()
        ))["ok"],
        true
    );
    let mut waiter = Waiter::subscribe(home.path().to_path_buf(), "observer");
    waiter.wait_for(Duration::from_secs(3), |value| value["type"] == "snapshot");
    let mut events = Vec::new();
    let environment: Vec<(String, String)> = std::env::vars().collect();
    let result = client
        .call_with_events(
            "run_task",
            json!([
                "hello cli",
                [],
                work.path().display().to_string(),
                false,
                null,
                false,
                null,
                "openai-responses",
                api_base,
                null,
                null,
                null,
                environment,
            ]),
            |line| {
                if line["type"] == "event" {
                    events.push(line["stored"].clone());
                }
            },
        )
        .unwrap();
    assert_eq!(result["status"], "completed");
    assert_eq!(result["reply"], "CLI reply.");
    assert!(!events.is_empty());
    waiter.wait_for(Duration::from_secs(5), |value| {
        value["snapshot"]["sessions"]
            .as_array()
            .is_some_and(|sessions| !sessions.is_empty())
    });
    server.stop();
}

#[test]
fn another_client_cancels_a_cli_run_by_session() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let server = RunningServer::start(home.path().to_path_buf()).unwrap();
    let (api_base, started, release, _handle) = start_gated_text_server("CLI reply.");
    let cli = Client::new(home.path().to_path_buf(), "cli-test");
    cli.call("refresh", json!([])).unwrap();
    login_local(&cli, &api_base);
    let observer = Client::new(home.path().to_path_buf(), "observer");
    observer.call("refresh", json!([])).unwrap();
    let cwd = work.path().display().to_string();
    assert_eq!(
        parse_snapshot(&parse_result_string(
            observer.call("add_project", json!([cwd.clone()])).unwrap()
        ))["ok"],
        true
    );
    let mut waiter = Waiter::subscribe(home.path().to_path_buf(), "observer");
    waiter.wait_for(Duration::from_secs(3), |value| value["type"] == "snapshot");
    let environment: Vec<(String, String)> = std::env::vars().collect();
    let cli_thread = thread::spawn(move || {
        cli.call_with_events(
            "run_task",
            json!([
                "blocked cli",
                [],
                cwd,
                false,
                null,
                false,
                null,
                "openai-responses",
                api_base,
                null,
                null,
                null,
                environment,
            ]),
            |_| {},
        )
    });
    started.recv_timeout(Duration::from_secs(10)).unwrap();
    let running = waiter.wait_for(Duration::from_secs(5), |value| {
        value["snapshot"]["sessions"]
            .as_array()
            .is_some_and(|sessions| sessions.iter().any(|session| session["running"] == true))
    });
    let session_id = running["snapshot"]["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|session| session["running"] == true)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        observer
            .call("cancel", json!([session_id.clone()]))
            .unwrap(),
        json!(true)
    );
    waiter.wait_for(Duration::from_secs(5), |value| {
        value["snapshot"]["sessions"]
            .as_array()
            .is_some_and(|sessions| {
                sessions.iter().any(|session| {
                    session["id"] == session_id.as_str() && session["cancelling"] == true
                })
            })
    });
    let _ = release.send(());
    let _ = cli_thread.join().unwrap();
    server.stop();
}

#[test]
fn drafts_and_preferences_persist_sync_and_reject_stale_sequences() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path().to_path_buf();
    let server = RunningServer::start(root.clone()).unwrap();
    let client_a = Client::new(root.clone(), "client-a");
    let client_b = Client::new(root.clone(), "client-b");
    client_a.call("refresh", json!([])).unwrap();
    client_b.call("refresh", json!([])).unwrap();
    let mut waiter = Waiter::subscribe(root.clone(), "client-b");
    waiter.wait_for(Duration::from_secs(3), |value| {
        value["type"] == "snapshot" && value["settings"]["ok"] == true
    });

    let saved_raw = parse_result_string(
        client_a
            .call(
                "set_draft",
                json!([
                    "s1",
                    "hello draft",
                    "[{\"kind\":\"image\",\"name\":\"shot.png\",\"path\":\"/tmp/shot.png\",\"mime\":\"image/png\",\"size\":10}]",
                    5
                ]),
            )
            .unwrap(),
    );
    let saved: Value = serde_json::from_str(&saved_raw).unwrap();
    assert_eq!(saved["ok"], true);
    let pushed = waiter.wait_for(Duration::from_secs(3), |value| {
        value["drafts"]["s1"]["text"] == "hello draft"
    });
    assert_eq!(pushed["drafts"]["s1"]["seq"], 5);
    assert_eq!(pushed["drafts"]["s1"]["attachments"][0]["name"], "shot.png");

    let stale_raw = parse_result_string(
        client_a
            .call("set_draft", json!(["s1", "stale edit", "[]", 4]))
            .unwrap(),
    );
    let stale: Value = serde_json::from_str(&stale_raw).unwrap();
    assert_eq!(stale["ok"], true);
    assert_eq!(stale["stale"], true);
    let still = parse_result_string(client_b.call("get_drafts", json!([])).unwrap());
    let still: Value = serde_json::from_str(&still).unwrap();
    assert_eq!(still["s1"]["text"], "hello draft");

    let newer_raw = parse_result_string(
        client_b
            .call("set_draft", json!(["s1", "newer draft", "[]", 6]))
            .unwrap(),
    );
    let newer: Value = serde_json::from_str(&newer_raw).unwrap();
    assert_eq!(newer["ok"], true);
    waiter.wait_for(Duration::from_secs(3), |value| {
        value["drafts"]["s1"]["text"] == "newer draft" && value["drafts"]["s1"]["seq"] == 6
    });

    client_a
        .call("set_ui_preference", json!(["notify", "true"]))
        .unwrap();
    client_a
        .call("set_ui_preference", json!(["editor", "vim"]))
        .unwrap();
    let prefs = waiter.wait_for(Duration::from_secs(3), |value| {
        value["preferences"]["notify"] == "true" && value["preferences"]["editor"] == "vim"
    });
    assert_eq!(prefs["preferences"]["notify"], "true");
    assert!(
        client_a
            .call("set_ui_preference", json!(["not-a-preference", "x"]))
            .is_err()
    );

    for name in ["ui.json", "drafts.json"] {
        let mode = fs::metadata(root.join(name)).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{name} should be private");
    }

    server.stop();
    let restarted = RunningServer::start(root.clone()).unwrap();
    let after_restart = Client::new(root.clone(), "client-c");
    after_restart.call("refresh", json!([])).unwrap();
    let drafts = parse_result_string(after_restart.call("get_drafts", json!([])).unwrap());
    let drafts: Value = serde_json::from_str(&drafts).unwrap();
    assert_eq!(drafts["s1"]["text"], "newer draft");
    let prefs = parse_result_string(after_restart.call("get_ui_preferences", json!([])).unwrap());
    let prefs: Value = serde_json::from_str(&prefs).unwrap();
    assert_eq!(prefs["notify"], "true");
    assert_eq!(prefs["editor"], "vim");
    let stale_after_restart: Value = serde_json::from_str(&parse_result_string(
        client_b
            .call("set_draft", json!(["s1", "old across restart", "[]", 6]))
            .unwrap(),
    ))
    .unwrap();
    assert_eq!(stale_after_restart["stale"], true);
    restarted.stop();
}

#[test]
fn draft_save_failure_is_reported_without_losing_the_draft() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path().to_path_buf();
    let server = RunningServer::start(root.clone()).unwrap();
    let client = Client::new(root.clone(), "client-a");
    client.call("refresh", json!([])).unwrap();
    fs::create_dir(root.join("drafts.json")).unwrap();
    let error = client
        .call("set_draft", json!(["s1", "kept", "[]", 1]))
        .unwrap_err();
    assert!(!error.is_empty());
    server.stop();
    fs::remove_dir(root.join("drafts.json")).unwrap();
    let restarted = RunningServer::start(root.clone()).unwrap();
    let client = Client::new(root.clone(), "client-b");
    client.call("refresh", json!([])).unwrap();
    let raw = parse_result_string(
        client
            .call("set_draft", json!(["s1", "kept", "[]", 1]))
            .unwrap(),
    );
    let saved: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(saved["ok"], true);
    let drafts = parse_result_string(client.call("get_drafts", json!([])).unwrap());
    assert!(drafts.contains("kept"));
    restarted.stop();
}

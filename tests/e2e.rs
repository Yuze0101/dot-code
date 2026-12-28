mod common;
use common::*;
use serde_json::Value;
use std::fs;
use std::process::Stdio;
use std::thread;
use std::time::Duration;

#[test]
fn exec_runs_all_three_code_modes_through_magpie_shim() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);

    let bash = env.run(&[
        "exec",
        "--model",
        "fake-model",
        "--tool",
        "auto",
        "bash task",
    ]);
    assert!(
        bash.status.success(),
        "bash exec failed: {}",
        String::from_utf8_lossy(&bash.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&bash.stdout).trim(), "Bash done.");
    assert_eq!(
        fs::read_to_string(env.work.join("out.txt")).unwrap(),
        "hello-from-bash\n"
    );
    let transcript = env.latest_transcript();
    let parsed: Value = serde_json::from_str(&transcript).unwrap();
    let items = parsed["items"].as_array().unwrap();
    assert!(
        items
            .iter()
            .any(|item| item["type"] == "function_call" && item["name"] == "bash")
    );
    assert!(items.iter().any(|item| {
        item["type"] == "function_call_output"
            && item["output"]
                .as_str()
                .is_some_and(|text| text.contains("hello-from-bash"))
    }));
    assert!(!transcript.contains("<environment>"));
    assert!(!transcript.contains("<field>"));
    let dir = env.sessions().pop().unwrap();
    let journal = fs::read_to_string(dir.join("journal.jsonl")).unwrap();
    assert!(journal.contains("turn_finished"));
    assert!(fs::read_dir(dir.join("outputs")).unwrap().flatten().count() >= 1);

    let js = env.run(&[
        "exec",
        "--model",
        "fake-model",
        "--tool",
        "javascript",
        "js task",
    ]);
    assert!(
        js.status.success(),
        "js exec failed: {}",
        String::from_utf8_lossy(&js.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&js.stdout).trim(), "JS done.");
    assert!(env.latest_transcript().contains("42"));

    let sql = env.run(&["exec", "--model", "fake-model", "--tool", "sql", "sql task"]);
    assert!(
        sql.status.success(),
        "sql exec failed: {}",
        String::from_utf8_lossy(&sql.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&sql.stdout).trim(), "SQL done.");
    assert!(env.latest_transcript().contains("42"));

    let list = env.run(&["sessions", "list"]);
    assert!(list.status.success());
    let listing = String::from_utf8_lossy(&list.stdout);
    assert_eq!(listing.lines().count(), 3, "{listing}");
}

#[cfg(unix)]
#[test]
fn exec_sigint_cancels_a_long_bash_cell() {
    use std::io::{BufRead, BufReader};
    use std::time::Instant;

    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);
    let mut child = env
        .command(&[
            "exec",
            "--model",
            "fake-model",
            "--tool",
            "bash",
            "cancel task",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stderr = child.stderr.take().unwrap();
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let reader = thread::spawn(move || {
        let mut started_tx = Some(started_tx);
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if line.contains("long sleep that must be cancellable")
                && let Some(tx) = started_tx.take()
            {
                let _ = tx.send(());
            }
        }
    });
    started_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("long bash cell did not start");
    let killed = std::process::Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(killed.success(), "failed to send SIGINT");
    let deadline = Instant::now() + Duration::from_secs(3);
    let exit = loop {
        if let Some(exit) = child.try_wait().unwrap() {
            break exit;
        }
        assert!(
            Instant::now() < deadline,
            "SIGINT did not cancel the long bash cell within 3s"
        );
        thread::sleep(Duration::from_millis(25));
    };
    reader.join().unwrap();
    assert_eq!(exit.code(), Some(130), "cancelled exec must exit 130");
    assert!(
        !env.work.join("cancelled-marker.txt").exists(),
        "cancelled command must never reach its trailing write"
    );
}

#[test]
fn first_turn_generates_session_title_with_prompt_fallback() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);

    let generated = env.run(&[
        "exec",
        "--model",
        "fake-model",
        "--tool",
        "bash",
        "bash task",
    ]);
    assert!(
        generated.status.success(),
        "{}",
        String::from_utf8_lossy(&generated.stderr)
    );
    let dir = env.sessions().pop().unwrap();
    let meta: Value =
        serde_json::from_str(&fs::read_to_string(dir.join("meta.json")).unwrap()).unwrap();
    assert_eq!(meta["title"], "Fake Session Title");
    assert_eq!(meta["title_auto"], false);

    let fallback = env.run(&[
        "exec",
        "--model",
        "fake-model",
        "--tool",
        "bash",
        "no title task",
    ]);
    assert!(
        fallback.status.success(),
        "{}",
        String::from_utf8_lossy(&fallback.stderr)
    );
    let dir = env.sessions().pop().unwrap();
    let meta: Value =
        serde_json::from_str(&fs::read_to_string(dir.join("meta.json")).unwrap()).unwrap();
    assert_eq!(meta["title"], "no title task");

    let explicit = env.run(&[
        "exec",
        "--title",
        "Manual Title",
        "--model",
        "fake-model",
        "--tool",
        "bash",
        "bash task",
    ]);
    assert!(
        explicit.status.success(),
        "{}",
        String::from_utf8_lossy(&explicit.stderr)
    );
    let dir = env.sessions().pop().unwrap();
    let meta: Value =
        serde_json::from_str(&fs::read_to_string(dir.join("meta.json")).unwrap()).unwrap();
    assert_eq!(meta["title"], "Manual Title");
    assert_eq!(meta["title_auto"], false);
}

#[test]
fn peering_rejects_stale_edit_and_agent_replans() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);
    fs::write(env.work.join("shared.txt"), "base\n").unwrap();

    // Session B captures its watermark, then waits in its first model request.
    let session_b = env
        .command(&[
            "exec",
            "--model",
            "fake-model",
            "--tool",
            "bash",
            "stale task",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    thread::sleep(Duration::from_millis(350));

    // Session A edits shared.txt while B is thinking.
    let session_a = env.run(&[
        "exec",
        "--model",
        "fake-model",
        "--tool",
        "bash",
        "edit task",
    ]);
    assert!(
        session_a.status.success(),
        "session A failed: {}",
        String::from_utf8_lossy(&session_a.stderr)
    );
    assert_eq!(
        fs::read_to_string(env.work.join("shared.txt")).unwrap(),
        "from-a\n"
    );

    let output_b = session_b.wait_with_output().unwrap();
    assert!(
        output_b.status.success(),
        "session B failed: {}",
        String::from_utf8_lossy(&output_b.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output_b.stdout).trim(),
        "Resolved conflict."
    );
    // The stale call was rejected; the retry after a fresh model step succeeded.
    assert_eq!(
        fs::read_to_string(env.work.join("shared.txt")).unwrap(),
        "from-b\n"
    );
    let sessions = env.sessions();
    let transcripts: Vec<String> = sessions
        .iter()
        .map(|dir| fs::read_to_string(dir.join("transcript.json")).unwrap())
        .collect();
    assert!(
        transcripts.iter().any(|text| text.contains("[conflict]")),
        "expected a stale-write conflict in a transcript"
    );
    assert!(
        transcripts
            .iter()
            .any(|text| text.contains("retry edit after conflict")),
        "expected the agent to retry after the conflict"
    );
    let log = provider.log.lock().unwrap();
    assert!(log.iter().any(|request| {
        request["instructions"]
            .as_str()
            .is_some_and(|text| text.contains("peer say --session"))
    }));
    // Dynamic shared field snapshot is appended as trailing wire context, not into the
    // stable instructions prefix (keeps prompt caching viable).
    assert!(log.iter().any(|request| {
        request["input"].as_array().is_some_and(|items| {
            items.iter().any(|item| {
                item.get("content")
                    .and_then(Value::as_array)
                    .is_some_and(|parts| {
                        parts.iter().any(|part| {
                            part.get("text")
                                .and_then(Value::as_str)
                                .is_some_and(|text| text.contains("<field>"))
                        })
                    })
            })
        })
    }));
    assert!(log.iter().all(|request| {
        !request["instructions"]
            .as_str()
            .unwrap_or("")
            .contains("<field>")
    }));
}

#[test]
fn provider_rejection_restores_last_good_and_keeps_current_turn() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);
    let first = env.run(&[
        "exec",
        "--model",
        "fake-model",
        "--tool",
        "bash",
        "bash task",
    ]);
    assert!(first.status.success());
    let session_dir = env.sessions().pop().unwrap();
    let session_id = session_dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string();
    let transcript_path = session_dir.join("transcript.json");
    let mut transcript: Value =
        serde_json::from_str(&std::fs::read_to_string(&transcript_path).unwrap()).unwrap();
    transcript["items"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "type":"function_call",
            "call_id":"orphan",
            "name":"bash",
            "arguments":"{\"action\":\"eval\",\"code\":\"echo orphan\"}"
        }));
    std::fs::write(
        &transcript_path,
        serde_json::to_vec_pretty(&transcript).unwrap(),
    )
    .unwrap();

    let second = env.run(&[
        "exec",
        "--session",
        &session_id,
        "--model",
        "fake-model",
        "rollback task",
    ]);
    assert!(
        second.status.success(),
        "rollback exec failed: {}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&second.stdout).trim(), "Recovered.");
    let repaired = std::fs::read_to_string(&transcript_path).unwrap();
    assert!(
        !repaired.contains("\"orphan\""),
        "orphan call should be rolled back"
    );
    assert!(
        repaired.contains("rollback task"),
        "current user turn must survive rollback"
    );
    assert!(repaired.contains("Recovered."));
    // First request was rejected with 400 and a repaired retry succeeded.
    let log = provider.log.lock().unwrap();
    let rollback_requests = log
        .iter()
        .filter(|body| {
            let text = body.to_string();
            text.contains("rollback task") && !text.contains("Recovered.")
        })
        .count();
    assert!(
        rollback_requests >= 2,
        "expected a rejected attempt and a retry"
    );
}

#[test]
fn valid_external_transcript_edits_are_adopted() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);
    let first = env.run(&[
        "exec",
        "--model",
        "fake-model",
        "--tool",
        "bash",
        "bash task",
    ]);
    assert!(first.status.success());
    let session_dir = env.sessions().pop().unwrap();
    let session_id = session_dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string();
    let transcript_path = session_dir.join("transcript.json");
    let mut transcript: Value =
        serde_json::from_str(&std::fs::read_to_string(&transcript_path).unwrap()).unwrap();
    transcript["items"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "type":"message",
            "role":"user",
            "content":[{"type":"input_text","text":"extra-context-marker"}]
        }));
    std::fs::write(
        &transcript_path,
        serde_json::to_vec_pretty(&transcript).unwrap(),
    )
    .unwrap();

    let second = env.run(&[
        "exec",
        "--session",
        &session_id,
        "--model",
        "fake-model",
        "--tool",
        "bash",
        "bash task",
    ]);
    assert!(
        second.status.success(),
        "external edit exec failed: {}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&second.stdout).trim(), "Bash done.");
    let log = provider.log.lock().unwrap();
    assert!(
        log.iter()
            .any(|body| body.to_string().contains("extra-context-marker")),
        "provider request should include the externally added context"
    );
}

#[test]
fn model_can_manage_effort_knob_file_without_new_tools() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);
    let output = env.run(&[
        "exec",
        "--model",
        "fake-model",
        "--tool",
        "bash",
        "effort task",
    ]);
    assert!(
        output.status.success(),
        "effort exec failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "Effort set."
    );
    // The tool wrote $SESSION/effort=high; the next request must carry it.
    let log = provider.log.lock().unwrap();
    let last = log.last().expect("second provider request");
    assert_eq!(
        last.get("reasoning")
            .and_then(|reasoning| reasoning.get("effort"))
            .and_then(Value::as_str),
        Some("high"),
        "request: {last}"
    );
    assert!(log.iter().any(|request| {
        request["input"]
            .to_string()
            .contains("model-managed reasoning effort")
    }));
}

#[test]
fn peer_environment_cli_and_worker_env_work_from_a_cell() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);
    let run = env.run(&[
        "exec",
        "--name",
        "initial",
        "--role",
        "worker",
        "--model",
        "fake-model",
        "--tool",
        "bash",
        "swarm task",
    ]);
    assert!(
        run.status.success(),
        "swarm exec failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "Swarm done.");

    let whoami: Value =
        serde_json::from_str(&fs::read_to_string(env.work.join("whoami.json")).unwrap()).unwrap();
    let session_id = whoami["session_id"].as_str().unwrap();
    assert!(!session_id.is_empty());
    assert_eq!(whoami["name"], "scout");
    assert_eq!(whoami["role"], "tester");
    assert!(whoami["outbox"].as_str().unwrap().ends_with("outbox.md"));
    assert!(whoami["tmp"].as_str().unwrap().ends_with("tmp"));

    let env_line = fs::read_to_string(env.work.join("env.txt")).unwrap();
    let parts: Vec<&str> = env_line.split('|').collect();
    assert_eq!(parts.len(), 4, "{env_line}");
    assert_eq!(parts[0], session_id);
    assert!(parts[1].ends_with(session_id));
    assert!(parts[3].ends_with("tmp"));
    assert!(std::path::Path::new(parts[3]).is_dir());

    let session_dir = env.sessions().pop().unwrap();
    assert_eq!(
        fs::read_to_string(session_dir.join("outbox.md")).unwrap(),
        "check swarm"
    );

    let log = env.run(&["peer", "log", "--json", "--cwd", env.work.to_str().unwrap()]);
    assert!(
        log.status.success(),
        "{}",
        String::from_utf8_lossy(&log.stderr)
    );
    let events: Vec<Value> = serde_json::from_slice(&log.stdout).unwrap();
    assert!(events.iter().any(|event| event["kind"] == "join"));
    assert!(
        events
            .iter()
            .any(|event| event["kind"] == "plan" && event["data"]["text"] == "check swarm")
    );
    assert!(events.iter().any(|event| {
        event["kind"] == "message"
            && event["to"] == "*"
            && event["data"]["text"] == "hello swarm"
            && event["from_name"] == "scout"
    }));

    let list = env.run(&[
        "peer",
        "list",
        "--all",
        "--json",
        "--cwd",
        env.work.to_str().unwrap(),
    ]);
    assert!(list.status.success());
    let members: Value = serde_json::from_slice(&list.stdout).unwrap();
    let member = members
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["session_id"] == session_id)
        .unwrap();
    assert_eq!(member["name"], "scout");
    assert_eq!(member["role"], "tester");

    let show = env.run(&[
        "peer",
        "show",
        "scout",
        "--json",
        "--cwd",
        env.work.to_str().unwrap(),
    ]);
    assert!(
        show.status.success(),
        "{}",
        String::from_utf8_lossy(&show.stderr)
    );
    let shown: Value = serde_json::from_slice(&show.stdout).unwrap();
    assert_eq!(shown["member"]["session_id"], session_id);

    let help = env.run(&["peer", "help"]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("peer inbox"));

    let log = provider.log.lock().unwrap();
    assert!(log.iter().any(|request| {
        request["instructions"].as_str().is_some_and(|text| {
            text.contains("peer say --session")
                && text.contains("peer inbox")
                && text.contains("DOT_CODE_SESSION_TMP")
                && text.contains("包括完全相同的会话")
                && text.contains("多个并发会话之一")
                && text.contains("没有固定流程")
        })
    }));
    let transcript = env.latest_transcript();
    assert!(!transcript.contains("此工作区已启用 peering"));
}

#[test]
fn exec_cwd_sets_the_worker_working_directory() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);
    let sub = env.work.join("sub");
    fs::create_dir_all(&sub).unwrap();
    let run = env.run(&[
        "exec",
        "--cwd",
        sub.to_str().unwrap(),
        "--model",
        "fake-model",
        "--tool",
        "bash",
        "bash task",
    ]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        fs::read_to_string(sub.join("out.txt")).unwrap(),
        "hello-from-bash\n"
    );
    assert!(!env.work.join("out.txt").exists());
}

#[test]
fn harness_metrics_record_code_mode_usage_and_stats_cli_aggregates() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);
    for (tool, prompt) in [
        ("bash", "bash task"),
        ("javascript", "js task"),
        ("sql", "sql task"),
    ] {
        let run = env.run(&["exec", "--model", "fake-model", "--tool", tool, prompt]);
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
    }

    let sessions = env.sessions();
    assert_eq!(sessions.len(), 3);
    let mut seen_tools = Vec::new();
    for dir in &sessions {
        let meta: Value =
            serde_json::from_str(&fs::read_to_string(dir.join("meta.json")).unwrap()).unwrap();
        assert_eq!(meta["calls"], 1, "meta calls must count real tool calls");
        let metrics_file = dir.join("metrics").join("turns.jsonl");
        let text = fs::read_to_string(&metrics_file).unwrap();
        let lines: Vec<&str> = text.lines().filter(|line| !line.is_empty()).collect();
        assert_eq!(lines.len(), 1, "one turn record per session");
        let record: Value = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(record["version"], 1);
        assert_eq!(record["model"], "fake-model");
        assert_eq!(record["status"], "completed");
        assert_eq!(record["turn"], 1);
        assert_eq!(record["requests"].as_array().unwrap().len(), 2);
        assert_eq!(record["steps"], 2);
        assert!(record["duration_ms"].as_u64().is_some());
        assert!(record["requests"][1]["first_delta_ms"].as_u64().is_some());
        let calls = record["tool_calls"].as_array().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0]["status"], 0);
        assert_eq!(calls[0]["action"], "eval");
        assert!(calls[0]["duration_ms"].as_u64().is_some());
        seen_tools.push(calls[0]["tool"].as_str().unwrap().to_string());
        assert_eq!(record["usage"]["input_tokens"], 24);
        assert_eq!(record["usage"]["output_tokens"], 12);
    }
    seen_tools.sort();
    assert_eq!(seen_tools, vec!["bash", "javascript", "sql"]);

    let stats = env.run(&["stats", "--json"]);
    assert!(
        stats.status.success(),
        "{}",
        String::from_utf8_lossy(&stats.stderr)
    );
    let summary: Value = serde_json::from_slice(&stats.stdout).unwrap();
    assert_eq!(summary["turns"], 3);
    assert_eq!(summary["completed"], 3);
    assert_eq!(summary["model_requests"], 6);
    assert_eq!(summary["tool_calls"], 3);
    assert_eq!(summary["input_tokens"], 72);
    assert_eq!(summary["output_tokens"], 36);
    assert_eq!(summary["by_model"]["fake-model"]["turns"], 3);
    for tool in ["bash", "javascript", "sql"] {
        assert_eq!(summary["by_tool"][tool]["calls"], 1, "tool {tool}");
        assert_eq!(
            summary["by_tool_action"][format!("{tool}:eval")]["calls"],
            1
        );
    }
    assert_eq!(summary["by_tool_selection"]["bash"], 1);
    assert_eq!(summary["by_tool_selection"]["javascript"], 1);
    assert_eq!(summary["by_tool_selection"]["sql"], 1);

    let text = env.run(&["stats"]);
    assert!(text.status.success());
    let text = String::from_utf8_lossy(&text.stdout);
    assert!(text.contains("turns 3 · ok 3"), "{text}");
    assert!(text.contains("models:"), "{text}");
    assert!(text.contains("fake-model"), "{text}");
    assert!(text.contains("action categories:"), "{text}");
    assert!(text.contains("work"), "{text}");
    for tool in ["bash", "javascript", "sql"] {
        assert!(text.contains(tool), "{tool}: {text}");
    }

    let session_id = sessions[0].file_name().unwrap().to_str().unwrap();
    let one = env.run(&["stats", "--session", session_id, "--json"]);
    assert!(
        one.status.success(),
        "{}",
        String::from_utf8_lossy(&one.stderr)
    );
    let one: Value = serde_json::from_slice(&one.stdout).unwrap();
    assert_eq!(one["turns"], 1);
    assert_eq!(one["tool_calls"], 1);
    assert_eq!(one["by_tool"].as_object().unwrap().len(), 1);
}

#[test]
fn deleting_a_session_removes_its_peer_member_record() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);
    let run = env.run(&[
        "exec",
        "--name",
        "ephemeral",
        "--model",
        "fake-model",
        "--tool",
        "bash",
        "bash task",
    ]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let sessions = env.sessions();
    assert_eq!(sessions.len(), 1);
    let id = sessions[0]
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let peers_root = env.home.join("peers");
    let member_path = std::fs::read_dir(&peers_root)
        .unwrap()
        .flatten()
        .map(|entry| entry.path().join("members").join(format!("{id}.json")))
        .find(|path| path.is_file())
        .expect("peer member record should exist before deletion");
    let rm = env.run(&["sessions", "rm", &id, "--yes"]);
    assert!(
        rm.status.success(),
        "{}",
        String::from_utf8_lossy(&rm.stderr)
    );
    assert!(
        !member_path.exists(),
        "deleted session member must be removed"
    );
    let list = env.run(&[
        "peer",
        "list",
        "--all",
        "--json",
        "--cwd",
        env.work.to_str().unwrap(),
    ]);
    assert!(list.status.success());
    let members: Value = serde_json::from_slice(&list.stdout).unwrap();
    assert!(
        !members
            .as_array()
            .unwrap()
            .iter()
            .any(|member| member["session_id"] == id.as_str())
    );
}

fn start_fake_web() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let base = format!("http://{addr}");
    let thread_base = base.clone();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let base = thread_base.clone();
            thread::spawn(move || {
                use std::io::{Read as _, Write as _};
                let mut stream = stream;
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]);
                let path = request
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");
                let _ = base;
                let (content_type, body) = if path == "/page" {
                    (
                        "text/html; charset=utf-8",
                        "<!doctype html><html><head><title>Fake Web Article</title></head><body><main><article><h1>Fake Web Article</h1><p>Hello from fake web page. This page has enough text for the readability extractor to keep the article body and strip navigation. More filler words follow here.</p><p>Second paragraph with extra detail about web fetch caching and previews.</p></article></main></body></html>".to_string(),
                    )
                } else {
                    ("text/plain", "missing".to_string())
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
            });
        }
    });
    base
}

#[test]
fn web_fetch_saves_extracted_text_through_javascript_worker() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);
    let web = start_fake_web();
    let task = format!("web task {web}/page");
    let run = env.run(&[
        "exec",
        "--model",
        "fake-model",
        "--tool",
        "javascript",
        &task,
    ]);
    assert!(
        run.status.success(),
        "web exec failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "Web done.");
    let result: Value = serde_json::from_str(
        &fs::read_to_string(env.work.join("web-result.json")).expect("web result file"),
    )
    .unwrap();
    assert_eq!(result["title"], "Fake Web Article");
    assert!(result["chars"].as_u64().unwrap() > 50);
    assert!(
        result["preview"]
            .as_str()
            .unwrap()
            .contains("Hello from fake web page")
    );
    assert_eq!(result["truncated"], false);
    let path = result["path"].as_str().unwrap();
    assert!(std::path::Path::new(path).is_file(), "{path}");
    assert!(path.contains("web"), "{path}");
}

#[test]
fn field_cli_appends_reads_searches_and_waits() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);

    let first = env.run(&["field", "append", "claim: parser.rs is mine"]);
    assert!(
        first.status.success(),
        "field append failed: {}",
        String::from_utf8_lossy(&first.stderr)
    );
    let cursor = String::from_utf8_lossy(&first.stdout).trim().to_string();
    assert!(
        !cursor.is_empty(),
        "field append should print the entry cursor"
    );

    let second = env.run(&["field", "append", "found: tests pass"]);
    assert!(
        second.status.success(),
        "field append failed: {}",
        String::from_utf8_lossy(&second.stderr)
    );
    let cursor2 = String::from_utf8_lossy(&second.stdout).trim().to_string();

    let read = env.run(&["field", "read", "--since", &cursor]);
    assert!(
        read.status.success(),
        "field read failed: {}",
        String::from_utf8_lossy(&read.stderr)
    );
    let text = String::from_utf8_lossy(&read.stdout);
    assert!(text.contains("found: tests pass"), "{text}");
    assert!(!text.contains("claim: parser.rs is mine"), "{text}");

    let search = env.run(&["field", "search", "parser"]);
    assert!(search.status.success());
    let text = String::from_utf8_lossy(&search.stdout);
    assert!(text.contains("claim: parser.rs is mine"), "{text}");

    let wait = env.run(&["field", "wait", "--since", &cursor2, "--timeout", "0"]);
    assert!(
        wait.status.success(),
        "field wait failed: {}",
        String::from_utf8_lossy(&wait.stderr)
    );
    assert!(String::from_utf8_lossy(&wait.stdout).trim().is_empty());
}

#[test]
fn field_cli_spawn_starts_isomorphic_worker_in_same_workspace() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);

    let spawn = env.run(&[
        "field",
        "spawn",
        "--name",
        "scout",
        "--role",
        "tester",
        "--tool",
        "bash",
        "--model",
        "fake-model",
        "bash task",
    ]);
    assert!(
        spawn.status.success(),
        "field spawn failed: {}",
        String::from_utf8_lossy(&spawn.stderr)
    );
    assert!(
        String::from_utf8_lossy(&spawn.stdout).contains("spawned worker pid"),
        "{}",
        String::from_utf8_lossy(&spawn.stdout)
    );

    let mut spawned = false;
    for _ in 0..100 {
        if env.work.join("out.txt").is_file() {
            spawned = true;
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    assert!(spawned, "spawned worker did not run in the same workspace");
    assert_eq!(
        fs::read_to_string(env.work.join("out.txt")).unwrap(),
        "hello-from-bash\n"
    );
}

fn write_workers_config(env: &TestEnv, workers: serde_json::Value) {
    fs::write(
        env.home.join("config.json"),
        serde_json::json!({ "workers": workers }).to_string(),
    )
    .unwrap();
}

#[test]
fn field_spawn_enforces_workers_budget_settings() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);

    write_workers_config(&env, serde_json::json!({"spawn_enabled": false}));
    let disabled = env.run(&[
        "field",
        "spawn",
        "--tool",
        "bash",
        "--model",
        "fake-model",
        "bash task",
    ]);
    assert!(!disabled.status.success());
    let stderr = String::from_utf8_lossy(&disabled.stderr);
    assert!(stderr.contains("spawn_enabled"), "{stderr}");

    write_workers_config(&env, serde_json::json!({"max_depth": 0}));
    let depth_zero = env.run(&[
        "field",
        "spawn",
        "--tool",
        "bash",
        "--model",
        "fake-model",
        "bash task",
    ]);
    assert!(!depth_zero.status.success());
    let stderr = String::from_utf8_lossy(&depth_zero.stderr);
    assert!(stderr.contains("max_depth"), "{stderr}");

    write_workers_config(&env, serde_json::json!({"max_depth": 2}));
    let nested = env
        .command(&[
            "field",
            "spawn",
            "--tool",
            "bash",
            "--model",
            "fake-model",
            "bash task",
        ])
        .env("DOT_CODE_SPAWN_DEPTH", "2")
        .output()
        .unwrap();
    assert!(!nested.status.success());
    let stderr = String::from_utf8_lossy(&nested.stderr);
    assert!(stderr.contains("max_depth"), "{stderr}");

    write_workers_config(&env, serde_json::json!({"max_concurrent": 0}));
    let concurrent = env.run(&[
        "field",
        "spawn",
        "--tool",
        "bash",
        "--model",
        "fake-model",
        "bash task",
    ]);
    assert!(!concurrent.status.success());
    let stderr = String::from_utf8_lossy(&concurrent.stderr);
    assert!(stderr.contains("max_concurrent"), "{stderr}");

    write_workers_config(&env, serde_json::json!({"max_children": 1}));
    let first = env.run(&[
        "field",
        "spawn",
        "--tool",
        "bash",
        "--model",
        "fake-model",
        "bash task",
    ]);
    assert!(
        first.status.success(),
        "first spawn failed: {}",
        String::from_utf8_lossy(&first.stderr)
    );
    let second = env.run(&[
        "field",
        "spawn",
        "--tool",
        "bash",
        "--model",
        "fake-model",
        "bash task",
    ]);
    assert!(!second.status.success());
    let stderr = String::from_utf8_lossy(&second.stderr);
    assert!(stderr.contains("max_children"), "{stderr}");
}

#[cfg(unix)]
#[test]
fn field_spawn_timeout_cancels_spawned_worker() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);
    write_workers_config(&env, serde_json::json!({"timeout_secs": 1}));
    let spawn = env.run(&[
        "field",
        "spawn",
        "--json",
        "--tool",
        "bash",
        "--model",
        "fake-model",
        "cancel task",
    ]);
    assert!(
        spawn.status.success(),
        "field spawn failed: {}",
        String::from_utf8_lossy(&spawn.stderr)
    );
    let info: Value = serde_json::from_slice(&spawn.stdout).unwrap();
    assert_eq!(info["depth"], 1);

    let started = std::time::Instant::now();
    let mut cancelled = false;
    while started.elapsed() < Duration::from_secs(15) {
        if let Some(dir) = env.sessions().pop()
            && let Ok(journal) = fs::read_to_string(dir.join("journal.jsonl"))
            && journal.contains("\"cancelled\"")
        {
            cancelled = true;
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    if !cancelled {
        let sessions: Vec<String> = env
            .sessions()
            .into_iter()
            .map(|dir| {
                let journal = fs::read_to_string(dir.join("journal.jsonl"))
                    .unwrap_or_else(|_| "<no journal>".to_string());
                format!("{}: {journal}", dir.display())
            })
            .collect();
        let logs: Vec<String> = fs::read_dir(env.home.join("spawn"))
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| {
                        let text = fs::read_to_string(entry.path()).unwrap_or_default();
                        format!("{}: {text}", entry.path().display())
                    })
                    .collect()
            })
            .unwrap_or_default();
        panic!(
            "spawned worker was not cancelled by workers.timeout_secs\nsessions:\n{}\nspawn logs:\n{}",
            sessions.join("\n"),
            logs.join("\n")
        );
    }
}

#[test]
fn bash_managed_jobs_round_trip_through_host_supervisor() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);
    let result = env.run(&[
        "exec",
        "--model",
        "fake-model",
        "--tool",
        "bash",
        "bash jobs task",
    ]);
    assert!(
        result.status.success(),
        "bash jobs exec failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&result.stdout).trim(),
        "Bash jobs done."
    );
    let job_id = fs::read_to_string(env.work.join("job-id.txt")).unwrap();
    assert!(!job_id.trim().is_empty(), "job id missing");
    let listed = fs::read_to_string(env.work.join("job-list.json")).unwrap();
    let jobs: Value = serde_json::from_str(&listed).unwrap();
    let job = jobs
        .as_array()
        .and_then(|rows| rows.first())
        .expect("job list entry");
    assert_eq!(job["state"], "exited", "{listed}");
    assert_eq!(job["lifetime"], "session", "{listed}");
    assert_eq!(job["exit_code"], 3, "{listed}");
    let session = env.sessions().pop().unwrap();
    let record: Value =
        serde_json::from_str(&fs::read_to_string(session.join("jobs/j0001.json")).unwrap())
            .unwrap();
    assert_eq!(record["state"], "exited");
    assert_eq!(record["lifetime"], "session");
    let events = fs::read_to_string(session.join("jobs/events.jsonl")).unwrap();
    assert!(events.contains("\"event\":\"started\""), "{events}");
    assert!(events.contains("\"event\":\"exited\""), "{events}");
    let transcript = env.latest_transcript();
    assert!(transcript.contains("from-bash-job"), "{transcript}");
    assert!(transcript.contains("wait-rc=3"), "{transcript}");
}

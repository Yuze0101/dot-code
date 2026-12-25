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
    assert!(!transcript.contains("<peers>"));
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

#[test]
fn peering_rejects_stale_edit_and_agent_replans() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);
    fs::write(env.work.join("shared.txt"), "base\n").unwrap();

    // Session B captures its watermark, then waits in its first model request.
    let session_b = env
        .command(&[
            "exec",
            "--peer",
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
        "--peer",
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
        "--peer",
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
                && text.contains("including identical ones")
                && text.contains("one of several concurrent sessions")
                && text.contains("no required workflow")
        })
    }));
    let transcript = env.latest_transcript();
    assert!(!transcript.contains("Peering is active"));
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

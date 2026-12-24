mod common;
use common::*;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::Stdio;
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::Duration;

fn recv_until(rx: &Receiver<Value>, id: i64, seen: &mut Vec<Value>) -> Value {
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    loop {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        assert!(
            !remaining.is_zero(),
            "timed out waiting for response id {id}; seen {seen:?}"
        );
        let message = rx
            .recv_timeout(remaining)
            .unwrap_or_else(|_| panic!("ACP stream closed waiting for id {id}; seen {seen:?}"));
        if message.get("id").and_then(Value::as_i64) == Some(id) {
            return message;
        }
        seen.push(message);
    }
}

#[test]
fn acp_initialize_prompt_updates_and_management() {
    let provider = start_fake_provider();
    let env = TestEnv::new(&provider);
    let mut child = env
        .command(&["acp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = channel::<Value>();
    thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            if let Ok(value) = serde_json::from_str::<Value>(line.trim()) {
                if tx.send(value).is_err() {
                    break;
                }
            }
        }
    });
    let send = |stdin: &mut std::process::ChildStdin, value: Value| {
        writeln!(stdin, "{}", serde_json::to_string(&value).unwrap()).unwrap();
        stdin.flush().unwrap();
    };

    send(
        &mut stdin,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1,"clientCapabilities":{}}}),
    );
    let mut seen = Vec::new();
    let init = recv_until(&rx, 1, &mut seen);
    assert_eq!(init["result"]["protocolVersion"], 1);
    assert_eq!(init["result"]["agentInfo"]["name"], "dot-code");
    assert!(init["result"]["agentCapabilities"]["sessionCapabilities"]["list"].is_object());

    let cwd = env.work.to_string_lossy().to_string();
    send(
        &mut stdin,
        json!({"jsonrpc":"2.0","id":2,"method":"session/new","params":{"cwd":cwd,"mcpServers":[]}}),
    );
    let mut seen = Vec::new();
    let new_session = recv_until(&rx, 2, &mut seen);
    let session_id = new_session["result"]["sessionId"]
        .as_str()
        .expect("session id")
        .to_string();
    assert!(
        new_session["result"]["configOptions"]
            .as_array()
            .is_some_and(|options| options.len() == 2)
    );

    send(
        &mut stdin,
        json!({"jsonrpc":"2.0","id":3,"method":"session/set_title","params":{"sessionId":session_id,"title":"ACP Session"}}),
    );
    let title = recv_until(&rx, 3, &mut Vec::new());
    assert_eq!(title["result"]["title"], "ACP Session");

    // Run a Bash turn and collect streamed updates.
    send(
        &mut stdin,
        json!({"jsonrpc":"2.0","id":4,"method":"session/prompt","params":{
            "sessionId":session_id,
            "prompt":[{"type":"text","text":"bash task"}]
        }}),
    );
    let mut updates = Vec::new();
    let prompt_result = recv_until(&rx, 4, &mut updates);
    assert_eq!(
        prompt_result["result"]["stopReason"], "end_turn",
        "{prompt_result}"
    );
    assert_eq!(
        std::fs::read_to_string(env.work.join("out.txt")).unwrap(),
        "hello-from-bash\n"
    );
    let updates_json = serde_json::to_string(&updates).unwrap();
    assert!(updates_json.contains("tool_call"), "{updates_json}");
    assert!(updates_json.contains("tool_call_update"), "{updates_json}");
    assert!(
        updates_json.contains("agent_message_chunk"),
        "{updates_json}"
    );
    assert!(updates_json.contains("Bash done."), "{updates_json}");
    assert!(updates_json.contains("hello-from-bash"), "{updates_json}");
    assert!(updates_json.contains("usage_update"), "{updates_json}");

    // Same session can call JavaScript in Auto mode.
    send(
        &mut stdin,
        json!({"jsonrpc":"2.0","id":5,"method":"session/prompt","params":{
            "sessionId":session_id,
            "prompt":[{"type":"text","text":"js task"}]
        }}),
    );
    let mut updates = Vec::new();
    let js_result = recv_until(&rx, 5, &mut updates);
    assert_eq!(js_result["result"]["stopReason"], "end_turn", "{js_result}");
    let updates_json = serde_json::to_string(&updates).unwrap();
    assert!(updates_json.contains("JS done."), "{updates_json}");
    assert!(updates_json.contains("42"), "{updates_json}");

    send(
        &mut stdin,
        json!({"jsonrpc":"2.0","id":6,"method":"session/list","params":{"cwd":cwd}}),
    );
    let list = recv_until(&rx, 6, &mut Vec::new());
    let sessions = list["result"]["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0]["sessionId"], session_id.as_str());
    assert_eq!(sessions[0]["title"], "ACP Session");

    send(
        &mut stdin,
        json!({"jsonrpc":"2.0","id":7,"method":"session/set_config_option","params":{
            "sessionId":session_id,"configId":"effort","value":"high"
        }}),
    );
    let config = recv_until(&rx, 7, &mut Vec::new());
    assert_eq!(config["result"]["configOptions"][1]["currentValue"], "high");

    send(
        &mut stdin,
        json!({"jsonrpc":"2.0","id":8,"method":"session/close","params":{"sessionId":session_id}}),
    );
    let closed = recv_until(&rx, 8, &mut Vec::new());
    assert!(closed["result"].is_object(), "{closed}");

    send(
        &mut stdin,
        json!({"jsonrpc":"2.0","id":9,"method":"session/delete","params":{"sessionId":session_id}}),
    );
    let deleted = recv_until(&rx, 9, &mut Vec::new());
    assert!(deleted["result"].is_object(), "{deleted}");

    send(
        &mut stdin,
        json!({"jsonrpc":"2.0","id":10,"method":"session/list","params":{}}),
    );
    let list = recv_until(&rx, 10, &mut Vec::new());
    assert_eq!(list["result"]["sessions"].as_array().unwrap().len(), 0);

    drop(stdin);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "acp exited with {status}");
            break;
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            panic!("acp did not exit after stdin closed");
        }
        thread::sleep(Duration::from_millis(25));
    }
}

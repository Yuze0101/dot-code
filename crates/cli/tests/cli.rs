use serde_json::Value;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Output, Stdio};
use std::thread::{self, JoinHandle};
use std::time::Duration;

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_dot-code")
}

fn run(home: &std::path::Path, args: &[&str]) -> Output {
    Command::new(binary())
        .args(args)
        .env("DOT_CODE_HOME", home)
        .output()
        .unwrap()
}

fn run_with_env(home: &std::path::Path, args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut command = Command::new(binary());
    command.args(args).env("DOT_CODE_HOME", home);
    for (key, value) in envs {
        command.env(key, value);
    }
    command.output().unwrap()
}

fn run_with_input(home: &std::path::Path, args: &[&str], input: &str) -> Output {
    let mut child = Command::new(binary())
        .args(args)
        .env("DOT_CODE_HOME", home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

struct TestServer {
    base: String,
    handle: JoinHandle<()>,
}

fn read_request(stream: &mut std::net::TcpStream) -> String {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut data = Vec::new();
    let mut buffer = [0u8; 4096];
    let mut body_start = None;
    let mut content_length = 0;
    loop {
        let read = match stream.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(read) => read,
        };
        data.extend_from_slice(&buffer[..read]);
        if let (None, Some(position)) = (
            body_start,
            data.windows(4).position(|window| window == b"\r\n\r\n"),
        ) {
            body_start = Some(position + 4);
            let headers = String::from_utf8_lossy(&data[..position]);
            content_length = headers
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);
        }
        if body_start.is_some_and(|start| data.len() >= start + content_length) {
            break;
        }
    }
    body_start
        .map(|start| {
            let end = (start + content_length).min(data.len());
            String::from_utf8_lossy(&data[start..end]).into_owned()
        })
        .unwrap_or_default()
}

impl TestServer {
    fn start() -> Self {
        let body = concat!(
            "event: response.output_text.delta\n",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Hello from CLI\"}\n\n",
            "event: response.completed\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"output\":[],\"usage\":{\"input_tokens\":5,\"output_tokens\":2}}}\n\n"
        )
        .to_string();
        Self::start_with(vec![body])
    }

    fn start_with(bodies: Vec<String>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let mut next = 0;
            while next < bodies.len() {
                let (mut stream, _) = listener.accept().unwrap();
                let request = read_request(&mut stream);
                let body = if request.contains("You name conversations") {
                    let completed = serde_json::json!({
                        "type": "response.completed",
                        "response": {
                            "output": [],
                            "usage": {"input_tokens": 5, "output_tokens": 0}
                        }
                    });
                    format!("event: response.completed\ndata: {completed}\n\n")
                } else {
                    let body = bodies[next].clone();
                    next += 1;
                    body
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        Self {
            base: format!("http://{address}/v1"),
            handle,
        }
    }

    fn join(self) {
        self.handle.join().unwrap();
    }
}

fn cli_text_reply(text: &str) -> String {
    let delta = serde_json::json!({"type": "response.output_text.delta", "delta": text});
    let completed = serde_json::json!({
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

fn cli_bash_call_reply(command: &str, call_id: &str) -> String {
    let item = serde_json::json!({
        "type": "function_call",
        "call_id": call_id,
        "name": "bash",
        "arguments": serde_json::json!({"command": command}).to_string()
    });
    let done = serde_json::json!({"type": "response.output_item.done", "item": item});
    let completed = serde_json::json!({
        "type": "response.completed",
        "response": {
            "output": [item],
            "usage": {
                "input_tokens": 12,
                "output_tokens": 4,
                "input_tokens_details": {"cached_tokens": 0}
            }
        }
    });
    format!(
        "event: response.output_item.done\ndata: {done}\n\nevent: response.completed\ndata: {completed}\n\n"
    )
}

fn tool_output_preview(stdout: &[u8]) -> String {
    String::from_utf8_lossy(stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|line| line["event"]["type"] == "tool_finished")
        .and_then(|line| {
            line["event"]["output_preview"]
                .as_str()
                .map(ToString::to_string)
        })
        .unwrap_or_default()
}

#[test]
fn no_args_and_help_print_usage() {
    let home = tempfile::tempdir().unwrap();
    let bare = run(home.path(), &[]);
    assert!(bare.status.success());
    let stdout = String::from_utf8_lossy(&bare.stdout);
    assert!(stdout.contains("Usage: dot-code"));
    let help = run(home.path(), &["--help"]);
    assert!(help.status.success());
    let stdout = String::from_utf8_lossy(&help.stdout);
    assert!(stdout.contains("login"));
    assert!(stdout.contains("sessions"));
}

#[test]
fn login_status_and_run_json_events() {
    let home = tempfile::tempdir().unwrap();
    let server = TestServer::start();
    let login = run(
        home.path(),
        &[
            "login",
            "local",
            "--api-key",
            "cli-secret",
            "--provider",
            "openai-responses",
            "--api-base",
            &server.base,
            "--model",
            "test-model",
            "--default",
        ],
    );
    assert!(
        login.status.success(),
        "{}",
        String::from_utf8_lossy(&login.stderr)
    );
    assert!(String::from_utf8_lossy(&login.stdout).contains("Saved credentials"));
    let status = run(home.path(), &["status"]);
    assert!(status.status.success());
    let status_text = String::from_utf8_lossy(&status.stdout);
    assert!(status_text.contains("saved DOT_CODE_LOCAL_API_KEY"));
    assert!(!status_text.contains("cli-secret"));
    let run_result = run(home.path(), &["-p", "say hi", "--json"]);
    assert!(
        run_result.status.success(),
        "{}",
        String::from_utf8_lossy(&run_result.stderr)
    );
    let lines: Vec<Value> = String::from_utf8_lossy(&run_result.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let kinds: Vec<&str> = lines
        .iter()
        .map(|line| line["event"]["type"].as_str().unwrap_or(""))
        .collect();
    assert!(kinds.contains(&"session"));
    assert!(kinds.contains(&"user_message"));
    assert!(kinds.contains(&"text_delta"));
    let finished = lines
        .iter()
        .find(|line| line["event"]["type"] == "turn_finished")
        .unwrap();
    assert_eq!(finished["event"]["status"], "completed");
    assert_eq!(finished["event"]["reply"], "Hello from CLI");
    let sessions = run(home.path(), &["sessions", "list", "--json"]);
    assert!(sessions.status.success());
    let list: Value = serde_json::from_slice(&sessions.stdout).unwrap();
    assert_eq!(list.as_array().unwrap().len(), 1);
    server.join();
}

#[test]
fn stdin_task_starts_a_session() {
    let home = tempfile::tempdir().unwrap();
    let server = TestServer::start();
    let login = run(
        home.path(),
        &[
            "login",
            "local",
            "--api-key",
            "cli-secret",
            "--provider",
            "openai-responses",
            "--api-base",
            &server.base,
            "--model",
            "test-model",
            "--default",
        ],
    );
    assert!(login.status.success());
    let run_result = run_with_input(home.path(), &["-p", "-"], "task from standard input\n");
    assert!(
        run_result.status.success(),
        "{}",
        String::from_utf8_lossy(&run_result.stderr)
    );
    assert!(String::from_utf8_lossy(&run_result.stdout).contains("Hello from CLI"));
    let sessions = run(home.path(), &["sessions", "list", "--json"]);
    let list: Value = serde_json::from_slice(&sessions.stdout).unwrap();
    assert_eq!(list[0]["title"], "task from standard input");
    let id = list[0]["id"].as_str().unwrap().to_string();
    let rename = run(home.path(), &["sessions", "rename", &id, "CLI title"]);
    assert!(
        rename.status.success(),
        "{}",
        String::from_utf8_lossy(&rename.stderr)
    );
    let sessions = run(home.path(), &["sessions", "list", "--json"]);
    let list: Value = serde_json::from_slice(&sessions.stdout).unwrap();
    assert_eq!(list[0]["title"], "CLI title");
    let remove = run(home.path(), &["sessions", "rm", &id, "--yes"]);
    assert!(
        remove.status.success(),
        "{}",
        String::from_utf8_lossy(&remove.stderr)
    );
    assert!(String::from_utf8_lossy(&remove.stdout).contains("trash"));
    assert!(!home.path().join("sessions").join(&id).exists());
    assert!(home.path().join("trash").join(&id).is_dir());
    server.join();
}

#[test]
fn skills_lists_project_and_user_skills() {
    let home = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let project_skill = project.path().join(".dot-code/skills/verify");
    let user_skill = home.path().join("skills/review");
    std::fs::create_dir_all(&project_skill).unwrap();
    std::fs::create_dir_all(&user_skill).unwrap();
    std::fs::write(
        project_skill.join("SKILL.md"),
        "# Verify\n\nRun focused checks before finishing.\n",
    )
    .unwrap();
    std::fs::write(
        user_skill.join("SKILL.md"),
        "# Review\n\nReview changes for regressions.\n",
    )
    .unwrap();
    let untrusted = run(
        home.path(),
        &[
            "--cwd",
            project.path().to_str().unwrap(),
            "skills",
            "--json",
        ],
    );
    assert!(untrusted.status.success());
    let skills: Value = serde_json::from_slice(&untrusted.stdout).unwrap();
    assert_eq!(skills.as_array().unwrap().len(), 1);
    assert_eq!(skills[0]["scope"], "user");
    let trust = run(home.path(), &["trust", project.path().to_str().unwrap()]);
    assert!(
        trust.status.success(),
        "{}",
        String::from_utf8_lossy(&trust.stderr)
    );
    let output = run(
        home.path(),
        &[
            "--cwd",
            project.path().to_str().unwrap(),
            "skills",
            "--json",
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let skills: Value = serde_json::from_slice(&output.stdout).unwrap();
    let skills = skills.as_array().unwrap();
    assert_eq!(skills.len(), 2);
    assert_eq!(skills[0]["scope"], "project");
    assert_eq!(skills[0]["name"], "verify");
    assert_eq!(skills[1]["scope"], "user");
    assert_eq!(skills[1]["name"], "review");
}

#[test]
fn bash_environment_defaults_exclude_secrets_and_honor_policy() {
    let home = tempfile::tempdir().unwrap();
    let command = r#"printf 'visible=%s secret=%s token=%s custom=%s session=%s policy=%s' "${DOT_CODE_VISIBLE:-missing}" "${DOT_CODE_SECRET:-missing}" "${DOT_CODE_TOKEN:-missing}" "${DOT_CODE_CUSTOM:-missing}" "${DOT_CODE_SESSION:-missing}" "${POLICY_SET:-missing}""#;
    let server = TestServer::start_with(vec![
        cli_bash_call_reply(command, "call_env"),
        cli_text_reply("Environment checked."),
        cli_bash_call_reply(command, "call_env"),
        cli_text_reply("Environment checked."),
    ]);
    let login = run(
        home.path(),
        &[
            "login",
            "local",
            "--api-key",
            "cli-secret",
            "--provider",
            "openai-responses",
            "--api-base",
            &server.base,
            "--model",
            "test-model",
            "--default",
        ],
    );
    assert!(
        login.status.success(),
        "{}",
        String::from_utf8_lossy(&login.stderr)
    );
    let envs = [
        ("DOT_CODE_VISIBLE", "kept"),
        ("DOT_CODE_SECRET", "leaked2."),
        ("DOT_CODE_TOKEN", "token-leak"),
        ("DOT_CODE_CUSTOM", "custom-leak"),
    ];
    let default_run = run_with_env(home.path(), &["-p", "show environment", "--json"], &envs);
    assert!(
        default_run.status.success(),
        "{}",
        String::from_utf8_lossy(&default_run.stderr)
    );
    let default_preview = tool_output_preview(&default_run.stdout);
    assert!(
        default_preview.contains("visible=kept"),
        "{default_preview}"
    );
    assert!(
        default_preview.contains("secret=missing"),
        "{default_preview}"
    );
    assert!(
        default_preview.contains("token=missing"),
        "{default_preview}"
    );
    assert!(
        default_preview.contains("custom=custom-leak"),
        "{default_preview}"
    );
    assert!(
        !default_preview.contains("session=missing"),
        "{default_preview}"
    );
    assert!(
        default_preview.contains("policy=missing"),
        "{default_preview}"
    );

    let config_path = home.path().join("config.json");
    let mut config: Value =
        serde_json::from_str(&std::fs::read_to_string(&config_path).unwrap()).unwrap();
    config["shell_environment_policy"] = serde_json::json!({
        "include_only": ["DOT_CODE_VISIBLE", "DOT_CODE_CUSTOM"],
        "exclude": ["DOT_CODE_CUSTOM"],
        "set": {"POLICY_SET": "yes"}
    });
    std::fs::write(&config_path, serde_json::to_vec_pretty(&config).unwrap()).unwrap();
    let policy_run = run_with_env(
        home.path(),
        &["-p", "show environment again", "--json"],
        &envs,
    );
    assert!(
        policy_run.status.success(),
        "{}",
        String::from_utf8_lossy(&policy_run.stderr)
    );
    let policy_preview = tool_output_preview(&policy_run.stdout);
    assert!(policy_preview.contains("visible=kept"), "{policy_preview}");
    assert!(
        policy_preview.contains("secret=missing"),
        "{policy_preview}"
    );
    assert!(policy_preview.contains("token=missing"), "{policy_preview}");
    assert!(
        policy_preview.contains("custom=missing"),
        "{policy_preview}"
    );
    assert!(
        !policy_preview.contains("session=missing"),
        "{policy_preview}"
    );
    assert!(policy_preview.contains("policy=yes"), "{policy_preview}");
    server.join();
}

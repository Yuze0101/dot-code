use serde_json::Value;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Output, Stdio};
use std::thread::{self, JoinHandle};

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

impl TestServer {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0u8; 8192];
            let _ = stream.read(&mut buffer);
            let body = concat!(
                "event: response.output_text.delta\n",
                "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Hello from CLI\"}\n\n",
                "event: response.completed\n",
                "data: {\"type\":\"response.completed\",\"response\":{\"output\":[],\"usage\":{\"input_tokens\":5,\"output_tokens\":2}}}\n\n"
            );
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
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

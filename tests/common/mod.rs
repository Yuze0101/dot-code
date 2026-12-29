#![allow(dead_code)]
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

pub struct FakeProvider {
    pub addr: String,
    pub log: Arc<std::sync::Mutex<Vec<Value>>>,
}

fn sse(event: &str, payload: Value) -> String {
    format!(
        "event: {event}\ndata: {}\n\n",
        serde_json::to_string(&payload).unwrap()
    )
}

fn message_item(text: &str) -> Value {
    json!({"type":"message","role":"assistant","content":[{"type":"output_text","text":text}]})
}

fn function_call(call_id: &str, name: &str, args: Value) -> Value {
    json!({"type":"function_call","call_id":call_id,"name":name,"arguments":args.to_string()})
}

fn completed(output: Vec<Value>) -> String {
    sse(
        "response.completed",
        json!({
            "type":"response.completed",
            "response":{
                "output":output,
                "usage":{"input_tokens":12,"output_tokens":6,"input_tokens_details":{"cached_tokens":0}}
            }
        }),
    )
}

fn text_reply(text: &str) -> String {
    format!(
        "{}{}",
        sse(
            "response.output_text.delta",
            json!({"type":"response.output_text.delta","delta":text})
        ),
        completed(vec![message_item(text)])
    )
}

fn call_reply(call_id: &str, name: &str, args: Value) -> String {
    let item = function_call(call_id, name, args);
    format!(
        "{}{}",
        sse(
            "response.output_item.done",
            json!({"type":"response.output_item.done","item":item})
        ),
        completed(vec![item])
    )
}

fn last_user_and_outputs(body: &Value) -> (String, Vec<String>) {
    let mut text = String::new();
    let mut outputs = Vec::new();
    if let Some(items) = body.get("input").and_then(Value::as_array) {
        let mut after_last_user = false;
        for item in items {
            let kind = item.get("type").and_then(Value::as_str).unwrap_or("");
            if kind == "message" && item.get("role").and_then(Value::as_str) == Some("user") {
                text.clear();
                outputs.clear();
                after_last_user = true;
                match item.get("content") {
                    Some(Value::String(value)) => text = value.clone(),
                    Some(Value::Array(parts)) => {
                        text = parts
                            .iter()
                            .filter_map(|part| part.get("text").and_then(Value::as_str))
                            .collect::<Vec<_>>()
                            .join("");
                    }
                    _ => {}
                }
            } else if after_last_user && kind == "function_call_output" {
                if let Some(output) = item.get("output").and_then(Value::as_str) {
                    outputs.push(output.to_string());
                }
            }
        }
    }
    (text, outputs)
}

fn respond(body: &Value) -> String {
    let (prompt, outputs) = last_user_and_outputs(body);
    let last_output = outputs.last().cloned().unwrap_or_default();
    let instructions = body
        .get("instructions")
        .and_then(Value::as_str)
        .unwrap_or("");
    if instructions.contains("你为编码聊天会话命名") {
        if prompt.contains("no title task") {
            return completed(vec![message_item("")]);
        }
        return text_reply("Fake Session Title");
    }
    if prompt.contains("rollback task") {
        return text_reply("Recovered.");
    }
    if prompt.contains("effort task") {
        if outputs.is_empty() {
            let dictation = body
                .get("instructions")
                .and_then(Value::as_str)
                .unwrap_or("");
            let path = dictation
                .split_whitespace()
                .find(|word| {
                    let word = word.trim_end_matches('.');
                    word.ends_with("/effort") || word.ends_with("\\effort")
                })
                .map(|word| {
                    word.trim_end_matches('.')
                        .trim_matches(|ch| ch == '"' || ch == '\'')
                        .replace('\\', "/")
                })
                .unwrap_or_default();
            if !path.is_empty() {
                return call_reply(
                    "call_effort",
                    "bash",
                    json!({
                        "action":"eval",
                        "code": format!("printf 'high' > '{}'", path.replace('\'', "")),
                        "description":"set model-managed reasoning effort"
                    }),
                );
            }
        }
        return text_reply("Effort set.");
    }
    if prompt.contains("stale task") {
        if outputs.is_empty() {
            thread::sleep(Duration::from_millis(1500));
            return call_reply(
                "call_stale",
                "bash",
                json!({
                    "action":"eval",
                    "code":"printf 'from-b\\n' > shared.txt",
                    "description":"stale edit from session B",
                    "editing":["shared.txt"]
                }),
            );
        }
        if last_output.contains("[conflict]") {
            return call_reply(
                "call_retry",
                "bash",
                json!({
                    "action":"eval",
                    "code":"printf 'from-b\\n' > shared.txt",
                    "description":"retry edit after conflict",
                    "editing":["shared.txt"]
                }),
            );
        }
        return text_reply("Resolved conflict.");
    }
    if prompt.contains("edit task") {
        if outputs.is_empty() {
            return call_reply(
                "call_edit",
                "bash",
                json!({
                    "action":"eval",
                    "code":"printf 'from-a\\n' > shared.txt",
                    "description":"edit from session A",
                    "editing":["shared.txt"]
                }),
            );
        }
        return text_reply("Edit done.");
    }
    if prompt.contains("swarm task") {
        if outputs.is_empty() {
            return call_reply(
                "call_swarm",
                "bash",
                json!({
                    "action":"eval",
                    "code":"\"$DOT_CODE_EXE\" peer label --name scout --role tester && \"$DOT_CODE_EXE\" peer whoami --json > whoami.json && printf '%s|%s|%s|%s' \"$DOT_CODE_SESSION_ID\" \"$DOT_CODE_SESSION_DIR\" \"$DOT_CODE_WORKSPACE\" \"$DOT_CODE_SESSION_TMP\" > env.txt && \"$DOT_CODE_EXE\" peer plan \"check swarm\" && \"$DOT_CODE_EXE\" peer say --to all \"hello swarm\"",
                    "description":"exercise peer environment from a bash cell",
                    "editing":["whoami.json","env.txt"]
                }),
            );
        }
        return text_reply("Swarm done.");
    }
    if prompt.contains("web task") {
        if outputs.is_empty() {
            let url = prompt
                .split_whitespace()
                .find(|word| word.starts_with("http://") || word.starts_with("https://"))
                .unwrap_or("https://example.invalid/");
            let code = format!(
                "const page = web_fetch({url:?});\nconst first = read_lines(page.path, 1, 1);\nwrite(\"web-result.json\", JSON.stringify({{ title: page.title, path: page.path, chars: page.chars, preview: page.preview, truncated: page.truncated, first }}));\nprint(\"web helper ok\");"
            );
            return call_reply(
                "call_web",
                "javascript",
                json!({
                    "action":"eval",
                    "description":"fetch a page with web helper",
                    "code": code
                }),
            );
        }
        return text_reply("Web done.");
    }
    if prompt.contains("slow task") {
        thread::sleep(Duration::from_millis(4000));
        return text_reply("Slow done.");
    }
    if prompt.contains("brief task") {
        thread::sleep(Duration::from_millis(500));
        return text_reply("Brief done.");
    }
    if prompt.contains("cancel task") {
        if outputs.is_empty() {
            return call_reply(
                "call_cancel",
                "bash",
                json!({
                    "action":"eval",
                    "code":"sleep 5; printf 'done\\n' > cancelled-marker.txt",
                    "description":"long sleep that must be cancellable"
                }),
            );
        }
        return text_reply("Cancelled.");
    }
    if prompt.contains("bash jobs task") {
        if outputs.is_empty() {
            return call_reply(
                "call_bash_jobs",
                "bash",
                json!({
                    "action":"eval",
                    "description":"spawn and inspect a managed bash job",
                    "code":"id=$(job spawn --session --timeout 10 -- sh -c 'echo from-bash-job; sleep 0.2; exit 3')\nprintf '%s' \"$id\" > job-id.txt\njob wait \"$id\"\nrc=$?\nprintf 'wait-rc=%s\\n' \"$rc\"\njob tail \"$id\" 10\njob list > job-list.json",
                    "editing":["job-id.txt","job-list.json"]
                }),
            );
        }
        return text_reply("Bash jobs done.");
    }
    if prompt.contains("bash") {
        if outputs.is_empty() {
            return call_reply(
                "call_bash",
                "bash",
                json!({
                    "action":"eval",
                    "code":"printf 'hello-from-bash\\n' > out.txt && cat out.txt",
                    "description":"write and read out.txt",
                    "editing":["out.txt"]
                }),
            );
        }
        return text_reply("Bash done.");
    }
    if prompt.contains("js") {
        if outputs.is_empty() {
            return call_reply(
                "call_js",
                "javascript",
                json!({"action":"eval","code":"const x = 6 * 7; print(x)","description":"compute in js"}),
            );
        }
        return text_reply("JS done.");
    }
    if prompt.contains("sql") {
        if outputs.is_empty() {
            return call_reply(
                "call_sql",
                "sql",
                json!({"action":"eval","code":"SELECT 21 * 2 AS answer;","description":"query in sql"}),
            );
        }
        return text_reply("SQL done.");
    }
    text_reply("Fallback answer.")
}

pub fn start_fake_provider() -> FakeProvider {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let log = Arc::new(std::sync::Mutex::new(Vec::new()));
    let log_thread = log.clone();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let log = log_thread.clone();
            thread::spawn(move || handle_connection(stream, log));
        }
    });
    FakeProvider { addr, log }
}

fn read_request(stream: &mut TcpStream) -> Option<(String, String, Value)> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line).ok()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let mut content_length = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            break;
        }
        if line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse().unwrap_or(0);
            }
        }
    }
    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body).ok()?;
    }
    let json = serde_json::from_slice(&body).unwrap_or(Value::Null);
    Some((method, path, json))
}

fn handle_connection(mut stream: TcpStream, log: Arc<std::sync::Mutex<Vec<Value>>>) {
    let Some((method, path, body)) = read_request(&mut stream) else {
        return;
    };
    let mut status = "200 OK";
    let (content_type, payload) = if method == "GET" && path.trim_end_matches('/') == "/v1/models" {
        (
            "application/json",
            serde_json::to_string(&json!({
                "data":[{
                    "id":"fake-model",
                    "display_name":"Fake Model",
                    "context_window":100000,
                    "reasoning_efforts":["low","high"]
                }]
            }))
            .unwrap(),
        )
    } else if method == "POST" && path.trim_end_matches('/') == "/v1/responses" {
        log.lock().unwrap().push(body.clone());
        let (prompt, _) = last_user_and_outputs(&body);
        let has_orphan = body
            .get("input")
            .and_then(Value::as_array)
            .is_some_and(|items| {
                items.iter().any(|item| {
                    item.get("type").and_then(Value::as_str) == Some("function_call")
                        && item.get("call_id").and_then(Value::as_str) == Some("orphan")
                })
            });
        if has_orphan && prompt.contains("rollback task") {
            status = "400 Bad Request";
            (
                "application/json",
                json!({"error":{"message":"No tool output found for function call orphan","type":"invalid_request_error"}}).to_string(),
            )
        } else {
            ("text/event-stream", respond(&body))
        }
    } else {
        status = "404 Not Found";
        (
            "application/json",
            r#"{"error":{"message":"not found","type":"invalid_request_error"}}"#.to_string(),
        )
    };
    let headers = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    let _ = stream.write_all(headers.as_bytes());
    let _ = stream.write_all(payload.as_bytes());
    let _ = stream.flush();
}

fn target_profile_dir() -> PathBuf {
    let binary = PathBuf::from(env!("CARGO_BIN_EXE_dot-code"));
    let dir = binary.parent().unwrap().to_path_buf();
    if dir.join("dot-code-bash").is_file() || dir.join("dot-code-bash.exe").is_file() {
        return dir;
    }
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for profile in ["debug", "release"] {
        let candidate = workspace.join("target").join(profile);
        if candidate.join("dot-code-bash").is_file()
            || candidate.join("dot-code-bash.exe").is_file()
        {
            return candidate;
        }
    }
    panic!("worker binaries not found; run `cargo build --workspace` before tests");
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

fn setup_code_modes(root: &Path, profile_dir: &Path) -> PathBuf {
    let modes = root.join("code_modes");
    fs::create_dir_all(&modes).unwrap();
    for worker in ["bash", "javascript", "sql"] {
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("src/workers")
            .join(worker)
            .join("plugin.toml");
        let text = fs::read_to_string(&source).unwrap();
        let binary = profile_dir.join(exe(&format!("dot-code-{worker}")));
        let replaced = text
            .lines()
            .map(|line| {
                if line.starts_with("command =") {
                    format!(
                        "command = {}",
                        serde_json::to_string(binary.to_string_lossy().as_ref()).unwrap()
                    )
                } else {
                    line.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        fs::write(modes.join(format!("{worker}.toml")), replaced).unwrap();
    }
    modes
}

pub struct TestEnv {
    pub _temp: tempfile::TempDir,
    pub home: PathBuf,
    pub work: PathBuf,
    pub modes: PathBuf,
    pub gateway: String,
}

impl TestEnv {
    pub fn new(provider: &FakeProvider) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let work = temp.path().join("work");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&work).unwrap();
        let modes = setup_code_modes(temp.path(), &target_profile_dir());
        Self {
            _temp: temp,
            home,
            work,
            modes,
            gateway: format!("http://{}/v1", provider.addr),
        }
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_dot-code"));
        command
            .args(args)
            .current_dir(&self.work)
            .env("DOT_CODE_HOME", &self.home)
            .env("MAGPIE_GATEWAY", &self.gateway)
            .env("DOT_CODE_CODE_MODES_DIR", &self.modes)
            .env_remove("MAGPIE_ADDR")
            .env_remove("OPENAI_API_KEY")
            // The harness/agent that runs tests may itself be a dot-code session; never let
            // its identity leak into CLI invocations under test.
            .env_remove("DOT_CODE_SESSION_ID")
            .env_remove("DOT_CODE_SESSION_DIR")
            .env_remove("DOT_CODE_WORKSPACE")
            .env_remove("DOT_CODE_SESSION_TMP");
        command
    }

    pub fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    pub fn sessions(&self) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = fs::read_dir(self.home.join("sessions"))
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| path.is_dir())
                    .collect()
            })
            .unwrap_or_default();
        dirs.sort_by_key(|path| {
            fs::metadata(path.join("meta.json"))
                .and_then(|metadata| metadata.modified())
                .ok()
        });
        dirs
    }

    pub fn latest_transcript(&self) -> String {
        let dir = self.sessions().pop().unwrap();
        fs::read_to_string(dir.join("transcript.json")).unwrap()
    }
}

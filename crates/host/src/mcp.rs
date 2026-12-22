use crate::config::{Config, McpServerConfig};
use crate::error::HostError;
use crate::host::Host;
use serde::Serialize;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const MCP_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerInfo {
    pub name: String,
    pub target: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolInfo {
    pub name: String,
    pub description: String,
}

impl Host {
    pub fn mcp_servers(&self) -> Vec<McpServerInfo> {
        Config::load(&self.home)
            .map(|config| {
                config
                    .mcp_servers
                    .into_values()
                    .map(|server| McpServerInfo {
                        name: server.name,
                        target: server.target,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn add_mcp_server(
        &self,
        name: &str,
        target: &str,
        pairs: Vec<(String, String)>,
    ) -> Result<String, HostError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(HostError::message("MCP server name is required"));
        }
        if name.chars().count() > 120 || name.chars().any(char::is_control) {
            return Err(HostError::message("MCP server name is invalid"));
        }
        let target = target.trim();
        if target.is_empty() {
            return Err(HostError::message("MCP server target is required"));
        }
        if target.starts_with("http://") || target.starts_with("https://") {
            let parsed = url::Url::parse(target).map_err(|_| {
                HostError::message("MCP server URL must be a valid http:// or https:// URL")
            })?;
            if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
                return Err(HostError::message(
                    "MCP server URL must be a valid http:// or https:// URL",
                ));
            }
        } else if parse_command(&expand_env(target)).is_none() {
            return Err(HostError::message("MCP server command is invalid"));
        }
        let mut env_pairs = Vec::with_capacity(pairs.len());
        for (key, value) in pairs {
            let key = key.trim();
            if !valid_env_name(key) {
                return Err(HostError::message(format!(
                    "invalid environment variable name: {key}"
                )));
            }
            if value.contains('\0') {
                return Err(HostError::message(
                    "environment variable values cannot contain NUL bytes",
                ));
            }
            env_pairs.push((key.to_string(), value));
        }
        let mut config = Config::load(&self.home)?;
        if config.mcp_servers.contains_key(name) {
            return Err(HostError::message(format!(
                "MCP server {name} already exists"
            )));
        }
        config.mcp_servers.insert(
            name.to_string(),
            McpServerConfig {
                name: name.to_string(),
                target: target.to_string(),
                env_pairs,
            },
        );
        config.save(&self.home)?;
        Ok(format!("Added MCP server {name}."))
    }

    pub fn remove_mcp_server(&self, name: &str) -> Result<String, HostError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(HostError::message("MCP server name is required"));
        }
        let mut config = Config::load(&self.home)?;
        if config.mcp_servers.remove(name).is_none() {
            return Err(HostError::message(format!("unknown MCP server {name}")));
        }
        config.save(&self.home)?;
        Ok(format!("Removed MCP server {name}."))
    }

    pub fn check_mcp_server(&self, name: &str) -> Result<Vec<McpToolInfo>, HostError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(HostError::message("MCP server name is required"));
        }
        let config = Config::load(&self.home)?;
        let server = config
            .mcp_servers
            .get(name)
            .cloned()
            .ok_or_else(|| HostError::message(format!("unknown MCP server {name}")))?;
        if server.target.starts_with("http://") || server.target.starts_with("https://") {
            check_http(&server)
        } else {
            check_command(&server)
        }
    }
}

fn valid_env_name(name: &str) -> bool {
    !name.is_empty()
        && !name
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_digit())
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
}

fn expand_env(value: &str) -> String {
    let mut output = String::new();
    let mut rest = value;
    while let Some(start) = rest.find("${") {
        output.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        if let Some(end) = after.find('}') {
            let name = &after[..end];
            if let Ok(found) = std::env::var(name) {
                output.push_str(&found);
            }
            rest = &after[end + 1..];
        } else {
            output.push_str(&rest[start..]);
            rest = "";
        }
    }
    output.push_str(rest);
    output
}

fn parse_command(target: &str) -> Option<(String, Vec<String>)> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for character in target.chars() {
        if escaped {
            current.push(character);
            escaped = false;
            continue;
        }
        if quote.is_some() && character == '\\' {
            escaped = true;
            continue;
        }
        match quote {
            Some(marker) if character == marker => quote = None,
            Some(_) => current.push(character),
            None if character == '"' || character == '\'' => quote = Some(character),
            None if character.is_whitespace() => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            None => current.push(character),
        }
    }
    if quote.is_some() {
        return None;
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    let (program, args) = tokens.split_first()?;
    Some((program.clone(), args.to_vec()))
}

fn read_frames<R: BufRead>(reader: &mut R, sender: &mpsc::Sender<std::io::Result<String>>) {
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) => return,
            Err(error) => {
                let _ = sender.send(Err(error));
                return;
            }
            Ok(_) => {}
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("content-length:") {
            let length = trimmed[15..].trim().parse::<usize>().ok();
            loop {
                let mut header = String::new();
                match reader.read_line(&mut header) {
                    Ok(0) => return,
                    Ok(_) => {
                        if header.trim().is_empty() {
                            break;
                        }
                    }
                    Err(error) => {
                        let _ = sender.send(Err(error));
                        return;
                    }
                }
            }
            let Some(length) = length else {
                continue;
            };
            let mut bytes = vec![0_u8; length];
            match reader.read_exact(&mut bytes) {
                Ok(()) => {
                    let _ = sender.send(Ok(String::from_utf8_lossy(&bytes).into_owned()));
                }
                Err(error) => {
                    let _ = sender.send(Err(error));
                    return;
                }
            }
            continue;
        }
        let _ = sender.send(Ok(trimmed.to_string()));
    }
}

fn write_message(stdin: &mut dyn Write, value: &Value) -> Result<(), HostError> {
    let line = serde_json::to_string(value)?;
    stdin
        .write_all(line.as_bytes())
        .map_err(|error| HostError::message(format!("failed to write to MCP server: {error}")))?;
    stdin
        .write_all(b"\n")
        .and_then(|_| stdin.flush())
        .map_err(|error| HostError::message(format!("failed to write to MCP server: {error}")))
}

fn wait_response(
    receiver: &mpsc::Receiver<std::io::Result<String>>,
    id: u64,
    deadline: Instant,
    stderr: &Arc<Mutex<String>>,
) -> Result<Value, HostError> {
    loop {
        let now = Instant::now();
        if now >= deadline {
            return Err(HostError::message(format!(
                "MCP server timed out after {}s{}",
                MCP_TIMEOUT.as_secs(),
                stderr_suffix(stderr)
            )));
        }
        match receiver.recv_timeout(deadline.saturating_duration_since(now)) {
            Ok(Ok(frame)) => {
                let value: Value = serde_json::from_str(&frame).map_err(|error| {
                    HostError::message(format!("MCP server sent invalid JSON: {error}"))
                })?;
                if value.get("id").and_then(Value::as_u64) != Some(id) {
                    continue;
                }
                check_rpc_error(&value)?;
                return Ok(value);
            }
            Ok(Err(error)) => {
                return Err(HostError::message(format!(
                    "MCP server output error: {error}"
                )));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                return Err(HostError::message(format!(
                    "MCP server timed out after {}s{}",
                    MCP_TIMEOUT.as_secs(),
                    stderr_suffix(stderr)
                )));
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(HostError::message(format!(
                    "MCP server exited before responding{}",
                    stderr_suffix(stderr)
                )));
            }
        }
    }
}

fn stderr_suffix(stderr: &Arc<Mutex<String>>) -> String {
    let text = stderr
        .lock()
        .map(|slot| slot.trim().chars().take(300).collect::<String>())
        .unwrap_or_default();
    if text.is_empty() {
        String::new()
    } else {
        format!(": {text}")
    }
}

fn check_rpc_error(value: &Value) -> Result<(), HostError> {
    if let Some(error) = value.get("error") {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("unknown error");
        return Err(HostError::message(format!("MCP error: {message}")));
    }
    Ok(())
}

fn extract_tools(response: &Value) -> Vec<McpToolInfo> {
    response
        .pointer("/result/tools")
        .and_then(Value::as_array)
        .map(|tools| {
            tools
                .iter()
                .filter_map(|tool| {
                    let name = tool.get("name")?.as_str()?;
                    Some(McpToolInfo {
                        name: name.to_string(),
                        description: tool
                            .get("description")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn check_command(server: &McpServerConfig) -> Result<Vec<McpToolInfo>, HostError> {
    let expanded_target = expand_env(&server.target);
    let (program, args) = parse_command(&expanded_target)
        .ok_or_else(|| HostError::message("MCP server command is invalid"))?;
    let env_pairs: Vec<(String, String)> = server
        .env_pairs
        .iter()
        .map(|(key, value)| (key.clone(), expand_env(value)))
        .collect();
    let mut command = Command::new(&program);
    command
        .args(&args)
        .envs(env_pairs)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| {
        HostError::message(format!(
            "failed to start MCP server {}: {error}",
            server.name
        ))
    })?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| HostError::message("failed to open MCP server stdin"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| HostError::message("failed to open MCP server stdout"))?;
    let stderr_pipe = child
        .stderr
        .take()
        .ok_or_else(|| HostError::message("failed to open MCP server stderr"))?;
    let (sender, receiver) = mpsc::channel::<std::io::Result<String>>();
    let stderr_text = Arc::new(Mutex::new(String::new()));
    let stderr_capture = Arc::clone(&stderr_text);
    let stderr_thread = thread::spawn(move || {
        let mut reader = BufReader::new(stderr_pipe);
        let mut buffer = String::new();
        if reader.read_to_string(&mut buffer).is_ok() {
            if let Ok(mut slot) = stderr_capture.lock() {
                slot.push_str(&buffer);
            }
        }
    });
    let stdout_thread = thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        read_frames(&mut reader, &sender);
    });
    let deadline = Instant::now() + MCP_TIMEOUT;
    let result = (|| -> Result<Vec<McpToolInfo>, HostError> {
        write_message(
            &mut stdin,
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": {},
                    "clientInfo": {"name": "dot-code", "version": env!("CARGO_PKG_VERSION")}
                }
            }),
        )?;
        let _initialize = wait_response(&receiver, 1, deadline, &stderr_text)?;
        write_message(
            &mut stdin,
            &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        )?;
        write_message(
            &mut stdin,
            &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}),
        )?;
        let response = wait_response(&receiver, 2, deadline, &stderr_text)?;
        Ok(extract_tools(&response))
    })();
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    let _ = stdout_thread.join();
    let _ = stderr_thread.join();
    result
}

fn curl_post(
    url: &str,
    body: &str,
    session_id: Option<&str>,
) -> Result<(u16, Option<String>, String), HostError> {
    let mut command = Command::new("curl");
    command
        .arg("-sS")
        .arg("-i")
        .arg("--max-time")
        .arg(MCP_TIMEOUT.as_secs().to_string())
        .arg("-X")
        .arg("POST")
        .arg("-H")
        .arg("Content-Type: application/json")
        .arg("-H")
        .arg("Accept: application/json, text/event-stream")
        .arg("-H")
        .arg("MCP-Protocol-Version: 2024-11-05");
    if let Some(session) = session_id {
        command.arg("-H").arg(format!("Mcp-Session-Id: {session}"));
    }
    command.arg("--data-binary").arg(body).arg(url);
    let output = command.output().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            HostError::message("curl is not available to check HTTP MCP servers")
        } else {
            HostError::message(format!("failed to run curl: {error}"))
        }
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let snippet: String = stderr.trim().chars().take(300).collect();
        return Err(HostError::message(format!(
            "HTTP MCP server is unreachable{}",
            if snippet.is_empty() {
                format!(" (curl exit {})", output.status.code().unwrap_or(-1))
            } else {
                format!(": {snippet}")
            }
        )));
    }
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let (header, body) = if let Some(position) = text.find("\r\n\r\n") {
        (&text[..position], text[position + 4..].to_string())
    } else if let Some(position) = text.find("\n\n") {
        (&text[..position], text[position + 2..].to_string())
    } else {
        (text.as_str(), String::new())
    };
    let mut lines = header.lines();
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| HostError::message("HTTP MCP server returned an invalid response"))?;
    let mut session = None;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("mcp-session-id") {
                session = Some(value.trim().to_string());
            }
        }
    }
    if !(200..300).contains(&status) {
        let snippet: String = body.trim().chars().take(300).collect();
        return Err(HostError::message(format!(
            "HTTP MCP server returned status {status}{}",
            if snippet.is_empty() {
                String::new()
            } else {
                format!(": {snippet}")
            }
        )));
    }
    Ok((status, session, body))
}

fn parse_rpc_body(body: &str, id: u64) -> Result<Value, HostError> {
    let trimmed = body.trim();
    let mut candidates: Vec<Value> = Vec::new();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        let value: Value = serde_json::from_str(trimmed).map_err(|error| {
            HostError::message(format!("invalid JSON from HTTP MCP server: {error}"))
        })?;
        match value {
            Value::Array(items) => candidates.extend(items),
            other => candidates.push(other),
        }
    } else {
        for line in trimmed.lines() {
            let line = line.trim();
            if let Some(payload) = line.strip_prefix("data:") {
                let payload = payload.trim();
                if payload == "[DONE]" || payload.is_empty() {
                    continue;
                }
                if let Ok(value) = serde_json::from_str::<Value>(payload) {
                    candidates.push(value);
                }
            }
        }
    }
    if let Some(response) = candidates
        .iter()
        .find(|value| value.get("id").and_then(Value::as_u64) == Some(id))
    {
        check_rpc_error(response)?;
        return Ok(response.clone());
    }
    if let Some(response) = candidates
        .iter()
        .find(|value| value.get("result").is_some() || value.get("error").is_some())
    {
        check_rpc_error(response)?;
        return Ok(response.clone());
    }
    Err(HostError::message(
        "HTTP MCP server returned an unsupported response",
    ))
}

fn check_http(server: &McpServerConfig) -> Result<Vec<McpToolInfo>, HostError> {
    let url = &server.target;
    let initialize = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": {"name": "dot-code", "version": env!("CARGO_PKG_VERSION")}
        }
    });
    let (_, mut session, body) = curl_post(url, &initialize.to_string(), None)?;
    let _init = parse_rpc_body(&body, 1)?;
    let initialized = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    let (_, next_session, _) = curl_post(url, &initialized.to_string(), session.as_deref())?;
    if session.is_none() {
        session = next_session;
    }
    let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}});
    let (_, _, body) = curl_post(url, &list.to_string(), session.as_deref())?;
    let response = parse_rpc_body(&body, 2)?;
    Ok(extract_tools(&response))
}

use crate::cancel::CancelToken;
use crate::shellenv::{filter_env, ShellEnvironmentPolicy};
use serde::Deserialize;
use serde_json::Value;
use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use thiserror::Error;

#[derive(Clone, Debug)]
pub struct BashOptions {
    pub cwd: PathBuf,
    pub output_path: PathBuf,
    pub default_timeout: Duration,
    pub max_timeout: Duration,
    pub preview_bytes: usize,
    pub session_id: String,
    pub env_policy: Option<ShellEnvironmentPolicy>,
    pub environment: Option<Vec<(String, String)>>,
}

#[derive(Clone, Debug)]
pub struct BashResult {
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub cancelled: bool,
    pub duration_ms: u64,
    pub output_path: PathBuf,
    pub preview_content: String,
    pub preview: String,
    pub total_bytes: usize,
}

#[derive(Debug, Error)]
pub enum BashError {
    #[error("command is empty")]
    EmptyCommand,
    #[error("failed to run bash: {0}")]
    Spawn(#[source] io::Error),
    #[error("failed to persist bash output: {0}")]
    Output(#[source] io::Error),
}

#[derive(Debug, Deserialize)]
struct RawBashArgs {
    command: String,
    #[serde(default)]
    timeout_s: Option<u64>,
    #[serde(default)]
    description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BashCall {
    pub command: String,
    pub timeout_s: Option<u64>,
    pub description: String,
}

struct Capture {
    file: File,
    head: Vec<u8>,
    tail: VecDeque<u8>,
    total: usize,
    preview_bytes: usize,
}

impl Capture {
    fn new(file: File, preview_bytes: usize) -> Self {
        Self {
            file,
            head: Vec::new(),
            tail: VecDeque::new(),
            total: 0,
            preview_bytes,
        }
    }

    fn push(&mut self, data: &[u8]) -> io::Result<()> {
        self.file.write_all(data)?;
        self.total += data.len();
        let head_room = self.preview_bytes.saturating_sub(self.head.len());
        if head_room > 0 {
            let take = head_room.min(data.len());
            self.head.extend_from_slice(&data[..take]);
        }
        if data.len() >= self.preview_bytes {
            self.tail.clear();
            self.tail.extend(&data[data.len() - self.preview_bytes..]);
        } else {
            let overflow = (self.tail.len() + data.len()).saturating_sub(self.preview_bytes);
            for _ in 0..overflow {
                self.tail.pop_front();
            }
            self.tail.extend(data);
        }
        Ok(())
    }

    fn preview_content(&mut self) -> String {
        if self.total <= self.preview_bytes {
            return String::from_utf8_lossy(&self.head).into_owned();
        }
        let head_len = self.preview_bytes / 2;
        let tail_len = self.preview_bytes.saturating_sub(head_len);
        let head = &self.head[..self.head.len().min(head_len)];
        let tail_vec = self.tail.make_contiguous();
        let tail_start = tail_vec.len().saturating_sub(tail_len);
        let tail = &tail_vec[tail_start..];
        let omitted = self.total.saturating_sub(head_len + tail_len);
        format!(
            "{}\n...[omitted {omitted} bytes]...\n{}",
            String::from_utf8_lossy(head),
            String::from_utf8_lossy(tail)
        )
    }
}

pub fn execute_bash(
    command: &str,
    timeout_s: Option<u64>,
    options: &BashOptions,
    cancel: &CancelToken,
) -> Result<BashResult, BashError> {
    if command.trim().is_empty() {
        return Err(BashError::EmptyCommand);
    }
    if let Some(parent) = options.output_path.parent() {
        fs::create_dir_all(parent).map_err(BashError::Output)?;
    }
    let file = create_output_file(&options.output_path).map_err(BashError::Output)?;
    let requested = timeout_s
        .map(Duration::from_secs)
        .unwrap_or(options.default_timeout)
        .max(Duration::from_secs(1));
    let timeout = requested.min(options.max_timeout);
    let started = Instant::now();
    let mut command_builder = Command::new("bash");
    let mut env = match &options.environment {
        Some(environment) => filter_env(environment.iter().cloned(), options.env_policy.as_ref()),
        None => filter_env(
            std::env::vars_os().filter_map(|(key, value)| {
                Some((key.into_string().ok()?, value.into_string().ok()?))
            }),
            options.env_policy.as_ref(),
        ),
    };
    env.insert("DOT_CODE_SESSION".to_string(), options.session_id.clone());
    command_builder
        .arg("-lc")
        .arg(command)
        .current_dir(&options.cwd)
        .env_clear()
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command_builder.process_group(0);
    }
    let mut child = command_builder.spawn().map_err(BashError::Spawn)?;
    let capture = Arc::new(Mutex::new(Capture::new(file, options.preview_bytes)));
    let stdout = child.stdout.take().expect("stdout pipe");
    let stderr = child.stderr.take().expect("stderr pipe");
    let stdout_capture = Arc::clone(&capture);
    let stderr_capture = Arc::clone(&capture);
    let stdout_thread = thread::spawn(move || pump(stdout, stdout_capture));
    let stderr_thread = thread::spawn(move || pump(stderr, stderr_capture));
    let mut timed_out = false;
    let mut cancelled = false;
    let exit_status = loop {
        if cancel.is_cancelled() {
            cancelled = true;
            kill_process_tree(&mut child);
            break child.wait().map_err(BashError::Spawn)?;
        }
        if started.elapsed() >= timeout {
            timed_out = true;
            kill_process_tree(&mut child);
            break child.wait().map_err(BashError::Spawn)?;
        }
        match child.try_wait().map_err(BashError::Spawn)? {
            Some(status) => break status,
            None => thread::sleep(Duration::from_millis(20)),
        }
    };
    stdout_thread
        .join()
        .map_err(|_| BashError::Output(io::Error::other("stdout reader failed")))?
        .map_err(BashError::Output)?;
    stderr_thread
        .join()
        .map_err(|_| BashError::Output(io::Error::other("stderr reader failed")))?
        .map_err(BashError::Output)?;
    let duration_ms = started.elapsed().as_millis() as u64;
    let mut capture = capture.lock().expect("capture lock");
    capture.file.flush().map_err(BashError::Output)?;
    let total_bytes = capture.total;
    let preview_content = capture.preview_content();
    let status_text = if cancelled {
        "cancelled".to_string()
    } else if timed_out {
        "timed out".to_string()
    } else if let Some(code) = exit_status.code() {
        format!("exit {code}")
    } else {
        "terminated".to_string()
    };
    let preview = if preview_content.is_empty() {
        format!(
            "[status: {status_text}; duration: {duration_ms}ms; output: {}]",
            options.output_path.display()
        )
    } else {
        format!(
            "{preview_content}\n[status: {status_text}; duration: {duration_ms}ms; output: {}]",
            options.output_path.display()
        )
    };
    Ok(BashResult {
        exit_code: exit_status.code(),
        timed_out,
        cancelled,
        duration_ms,
        output_path: options.output_path.clone(),
        preview_content,
        preview,
        total_bytes,
    })
}

fn pump<R: Read>(mut reader: R, capture: Arc<Mutex<Capture>>) -> io::Result<()> {
    let mut buffer = [0u8; 8192];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            return Ok(());
        }
        capture
            .lock()
            .expect("capture lock")
            .push(&buffer[..read])?;
    }
}

fn create_output_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

#[cfg(unix)]
fn kill_process_tree(child: &mut Child) {
    use nix::sys::signal::{killpg, Signal};
    use nix::unistd::Pid;
    let pid = child.id();
    if pid != 0 {
        let _ = killpg(Pid::from_raw(pid as i32), Signal::SIGKILL);
    }
}

#[cfg(not(unix))]
fn kill_process_tree(child: &mut Child) {
    let _ = child.kill();
}

pub fn parse_bash_arguments(arguments: &str, interactive: bool) -> Result<BashCall, String> {
    let args: RawBashArgs = serde_json::from_str(arguments)
        .map_err(|error| format!("invalid bash arguments: {error}"))?;
    if args.command.trim().is_empty() {
        return Err("bash command is empty".to_string());
    }
    if let Some(timeout) = args.timeout_s {
        if timeout == 0 || timeout > 86_400 {
            return Err("bash timeout_s must be between 1 and 86400".to_string());
        }
    }
    let description = args.description.unwrap_or_default().trim().to_string();
    if interactive && description.is_empty() {
        return Err(
            "bash description is required; give a short sentence describing what the command does"
                .to_string(),
        );
    }
    Ok(BashCall {
        command: args.command,
        timeout_s: args.timeout_s,
        description,
    })
}

pub fn bash_description(arguments: &str) -> String {
    serde_json::from_str::<Value>(arguments)
        .ok()
        .and_then(|value| {
            value
                .get("description")
                .and_then(Value::as_str)
                .map(ToString::to_string)
        })
        .unwrap_or_default()
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(dir: &Path, preview_bytes: usize) -> BashOptions {
        BashOptions {
            cwd: dir.to_path_buf(),
            output_path: dir.join("outputs").join("test.log"),
            default_timeout: Duration::from_secs(10),
            max_timeout: Duration::from_secs(60),
            preview_bytes,
            session_id: "session-test".to_string(),
            env_policy: None,
            environment: None,
        }
    }

    #[test]
    fn bash_output_is_persisted_and_preview_is_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let opts = options(dir.path(), 512);
        let result = execute_bash("seq 1 5000", None, &opts, &CancelToken::new()).unwrap();
        assert_eq!(result.exit_code, Some(0));
        assert!(!result.timed_out);
        assert!(result.total_bytes > 5_000);
        let full = fs::read(&result.output_path).unwrap();
        assert_eq!(full.len(), result.total_bytes);
        assert!(
            result.preview_content.len() < 700,
            "{}",
            result.preview_content.len()
        );
        assert!(result.preview.contains("omitted"));
        assert!(result
            .preview
            .contains(&result.output_path.display().to_string()));
    }

    #[test]
    fn bash_timeout_kills_the_command() {
        let dir = tempfile::tempdir().unwrap();
        let opts = options(dir.path(), 512);
        let result = execute_bash("sleep 3", Some(1), &opts, &CancelToken::new()).unwrap();
        assert!(result.timed_out);
        assert!(result.duration_ms < 2_500);
    }

    #[test]
    fn bash_arguments_are_validated() {
        assert!(parse_bash_arguments(r#"{"command":"pwd"}"#, false).is_ok());
        assert!(parse_bash_arguments(r#"{"command":""}"#, false).is_err());
        assert!(parse_bash_arguments(r#"{"command":"pwd","timeout_s":0}"#, false).is_err());
        assert!(parse_bash_arguments(r#"{"command":"pwd"}"#, true).is_err());
        let parsed = parse_bash_arguments(
            r#"{"command":"pwd","description":"Show current directory"}"#,
            true,
        )
        .unwrap();
        assert_eq!(parsed.description, "Show current directory");
    }

    #[test]
    fn bash_receives_session_id_and_policy_values() {
        let dir = tempfile::tempdir().unwrap();
        let policy = ShellEnvironmentPolicy {
            inherit: Some("none".to_string()),
            set: std::collections::BTreeMap::from([
                ("VISIBLE_VALUE".to_string(), Some("kept".to_string())),
                ("SET_VALUE".to_string(), Some("from-policy".to_string())),
            ]),
            ..ShellEnvironmentPolicy::default()
        };
        let mut opts = options(dir.path(), 512);
        opts.session_id = "session-42".to_string();
        opts.env_policy = Some(policy);
        let result = execute_bash(
            r#"printf 'session=%s visible=%s set=%s' "$DOT_CODE_SESSION" "${VISIBLE_VALUE:-missing}" "${SET_VALUE:-missing}""#,
            None,
            &opts,
            &CancelToken::new(),
        )
        .unwrap();
        assert_eq!(result.exit_code, Some(0));
        assert!(result
            .preview_content
            .contains("session=session-42 visible=kept set=from-policy"));
    }
}

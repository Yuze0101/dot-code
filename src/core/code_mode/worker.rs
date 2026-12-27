//! Host-side code mode worker process management, jobs and protocol exchange.
use super::manifest::Manifest;
use crate::core::cancel::CancelToken;
use crate::protocol::{
    Action, Capabilities, Diagnostic, Host, Reply, Request, TablePreview, VERSION, Worker,
};
use anyhow::{Result, bail, ensure};
use serde::Deserialize;
use std::borrow::Cow;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const PROMPT_TIMEOUT: Duration = Duration::from_secs(10);
const CHECK_TIMEOUT: Duration = Duration::from_secs(3);
const CANCEL_POLL_INTERVAL: Duration = Duration::from_millis(25);
const MAX_CAPTURE: usize = 4 * 1024 * 1024;
const MAX_JOBS: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CellAction {
    #[default]
    Eval,
    Inspect,
    Stack,
    Pop,
    Help,
}

impl CellAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Eval => "eval",
            Self::Inspect => "inspect",
            Self::Stack => "stack",
            Self::Pop => "pop",
            Self::Help => "help",
        }
    }
    pub fn protocol(self) -> Option<Action> {
        match self {
            Self::Eval => Some(Action::Eval),
            Self::Inspect => Some(Action::Inspect),
            Self::Stack => Some(Action::Stack),
            Self::Pop => Some(Action::Pop),
            Self::Help => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CellArgs {
    pub action: CellAction,
    pub code: String,
    pub description: String,
    pub editing: Vec<String>,
    pub timeout_s: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCell {
    #[serde(default)]
    action: Option<String>,
    #[serde(default)]
    code: String,
    /// Some models naturally call the bash payload `command`; accept it as an
    /// alias for `code` instead of failing the whole tool call.
    #[serde(default)]
    command: Option<String>,
    #[serde(default)]
    description: String,
    #[serde(default)]
    editing: Vec<String>,
    #[serde(default)]
    timeout_s: Option<u64>,
}

impl CellArgs {
    pub fn parse(json: &str, manifest: &Manifest) -> Result<Self, String> {
        let raw: RawCell = serde_json::from_str(json).map_err(|error| error.to_string())?;
        let action_name = raw.action.as_deref().unwrap_or("eval");
        let action = match action_name {
            "eval" => CellAction::Eval,
            "inspect" => CellAction::Inspect,
            "stack" => CellAction::Stack,
            "pop" => CellAction::Pop,
            "help" => CellAction::Help,
            other => return Err(format!("Unknown action {other:?}")),
        };
        let raw = RawCell {
            action: raw.action,
            code: if raw.code.trim().is_empty() {
                raw.command.unwrap_or_default()
            } else {
                raw.code
            },
            command: None,
            description: raw.description,
            editing: raw.editing,
            timeout_s: raw.timeout_s,
        };
        let caps = manifest.capabilities;
        if let Some(worker_action) = action.protocol()
            && !caps.supports(worker_action)
        {
            return Err(format!(
                "{} does not support {}",
                manifest.name,
                action.as_str()
            ));
        }
        match action {
            CellAction::Eval | CellAction::Inspect => {
                if raw.code.trim().is_empty() {
                    return Err("Provide code for eval or inspect".to_string());
                }
                if !manifest.terminator.is_empty()
                    && !raw.code.trim_end().ends_with(&manifest.terminator)
                {
                    return Err(format!(
                        "Submit one phrase ending in {}",
                        manifest.terminator
                    ));
                }
                if action == CellAction::Inspect && !raw.editing.is_empty() {
                    return Err("Use eval for edits; inspect is read-only".to_string());
                }
            }
            CellAction::Stack | CellAction::Pop => {
                if !raw.code.is_empty() || !raw.editing.is_empty() {
                    return Err("stack and pop accept neither code nor edits".to_string());
                }
            }
            CellAction::Help => {
                if !raw.code.trim().is_empty() || !raw.editing.is_empty() {
                    return Err("help accepts neither code nor edits".to_string());
                }
            }
        }
        let timeout_s = raw.timeout_s.map(|value| value.clamp(1, 86_400));
        Ok(Self {
            action,
            code: raw.code,
            description: raw.description,
            editing: raw.editing,
            timeout_s,
        })
    }
}

#[derive(Debug)]
pub enum WorkerError {
    Timeout(String),
    Cancelled(String),
    Closed(String),
    Protocol(String),
    Remote(String),
    Io(String),
}

impl WorkerError {
    pub fn message(&self) -> &str {
        match self {
            Self::Timeout(message)
            | Self::Cancelled(message)
            | Self::Closed(message)
            | Self::Protocol(message)
            | Self::Remote(message)
            | Self::Io(message) => message,
        }
    }
    pub fn is_timeout(&self) -> bool {
        matches!(self, Self::Timeout(_))
    }
    pub fn is_cancelled(&self) -> bool {
        matches!(self, Self::Cancelled(_))
    }
}
impl std::fmt::Display for WorkerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}
impl std::error::Error for WorkerError {}

#[derive(Clone, Debug, Default)]
pub struct PromptInfo {
    pub instructions: String,
    pub jobs: String,
}

pub struct CompletedData {
    pub status: i32,
    pub launches: Vec<crate::protocol::Launch>,
    pub depth: usize,
    pub bindings: Vec<crate::protocol::Binding>,
    pub table: Option<TablePreview>,
}

enum FrameMsg {
    Frame(Vec<u8>),
    Eof,
    Failed(String),
}

/// Per-session environment injected into workers (inherited by Bash/JS jobs).
#[derive(Clone, Debug, Default)]
pub struct WorkerEnv {
    pub session_id: Option<String>,
    pub session_dir: Option<PathBuf>,
    pub workspace: Option<PathBuf>,
    pub session_tmp: Option<PathBuf>,
}

pub struct WorkerProcess {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    rx: Receiver<FrameMsg>,
    pid: u32,
    name: String,
    expected_caps: Capabilities,
    stderr: Arc<Mutex<Vec<u8>>>,
}

impl WorkerProcess {
    pub fn spawn(manifest: &Manifest) -> Result<Self, WorkerError> {
        Self::spawn_with_env(manifest, None)
    }

    pub fn spawn_with_env(
        manifest: &Manifest,
        env: Option<&WorkerEnv>,
    ) -> Result<Self, WorkerError> {
        if !manifest.command.is_file() {
            return Err(WorkerError::Io(format!(
                "Missing code mode executable {}",
                manifest.command.display()
            )));
        }
        let mut command = Command::new(&manifest.command);
        command
            .args(&manifest.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Ok(exe) = std::env::current_exe() {
            command.env("DOT_CODE_EXE", exe);
        }
        if let Some(env) = env {
            if let Some(session_id) = &env.session_id {
                command.env("DOT_CODE_SESSION_ID", session_id);
            }
            if let Some(session_dir) = &env.session_dir {
                command.env("DOT_CODE_SESSION_DIR", session_dir);
            }
            if let Some(workspace) = &env.workspace {
                command.env("DOT_CODE_WORKSPACE", workspace);
                command.current_dir(workspace);
            }
            if let Some(session_tmp) = &env.session_tmp {
                let _ = std::fs::create_dir_all(session_tmp);
                command.env("DOT_CODE_SESSION_TMP", session_tmp);
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt as _;
            command.process_group(0);
        }
        let mut child = command
            .spawn()
            .map_err(|error| WorkerError::Io(format!("Cannot start {}: {error}", manifest.name)))?;
        let pid = child.id();
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| WorkerError::Io("Missing worker stdin".to_string()))?;
        let mut stdout = child
            .stdout
            .take()
            .ok_or_else(|| WorkerError::Io("Missing worker stdout".to_string()))?;
        let mut stderr_pipe = child
            .stderr
            .take()
            .ok_or_else(|| WorkerError::Io("Missing worker stderr".to_string()))?;
        let stderr = Arc::new(Mutex::new(Vec::new()));
        let stderr_clone = stderr.clone();
        thread::spawn(move || {
            let mut buffer = [0u8; 2048];
            loop {
                match stderr_pipe.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => {
                        if let Ok(mut guard) = stderr_clone.lock() {
                            let room = 16 * 1024usize.saturating_sub(guard.len());
                            guard.extend_from_slice(&buffer[..count.min(room)]);
                        }
                    }
                }
            }
        });
        let (tx, rx): (Sender<FrameMsg>, Receiver<FrameMsg>) = channel();
        thread::spawn(move || {
            loop {
                let mut buf = Vec::new();
                match crate::protocol::receive(&mut stdout, &mut buf) {
                    Ok(true) => {
                        if tx.send(FrameMsg::Frame(buf)).is_err() {
                            break;
                        }
                    }
                    Ok(false) => {
                        let _ = tx.send(FrameMsg::Eof);
                        break;
                    }
                    Err(error) => {
                        let _ = tx.send(FrameMsg::Failed(error.to_string()));
                        break;
                    }
                }
            }
        });
        // Touch stdin so it is captured; kept alive with the process.
        let _ = stdin.flush();
        Ok(Self {
            child: Some(child),
            stdin: Some(stdin),
            rx,
            pid,
            name: manifest.name.clone(),
            expected_caps: manifest.capabilities,
            stderr,
        })
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    fn stderr_tail(&self) -> String {
        self.stderr
            .lock()
            .map(|bytes| String::from_utf8_lossy(&bytes).trim().to_string())
            .unwrap_or_default()
    }

    fn send_host(&mut self, message: &Host<'_>) -> Result<(), WorkerError> {
        let frame = crate::protocol::encode(message, crate::protocol::HOST_LIMIT)
            .map_err(|error| WorkerError::Protocol(error.to_string()))?;
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| WorkerError::Closed("Worker input is closed".to_string()))?;
        stdin
            .write_all(&frame)
            .and_then(|_| stdin.flush())
            .map_err(|error| WorkerError::Closed(format!("Cannot write to worker: {error}")))
    }

    fn receive_cancellable(
        &mut self,
        deadline: Instant,
        cancel: Option<&CancelToken>,
    ) -> Result<Worker, WorkerError> {
        loop {
            if cancel.is_some_and(CancelToken::is_cancelled) {
                self.kill();
                return Err(WorkerError::Cancelled(format!(
                    "{} worker cancelled",
                    self.name
                )));
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            let wait = if cancel.is_some() {
                remaining.min(CANCEL_POLL_INTERVAL)
            } else {
                remaining
            };
            match self.rx.recv_timeout(wait) {
                Ok(FrameMsg::Frame(buf)) => match serde_json::from_slice::<Worker>(&buf) {
                    Ok(Worker::Error { message }) => return Err(WorkerError::Remote(message)),
                    Ok(frame) => return Ok(frame),
                    Err(error) => {
                        let tail = self.stderr_tail();
                        return Err(WorkerError::Protocol(format!(
                            "Invalid frame from {}: {error}{}",
                            self.name,
                            if tail.is_empty() {
                                String::new()
                            } else {
                                format!(" ({tail})")
                            }
                        )));
                    }
                },
                Ok(FrameMsg::Eof) => {
                    let tail = self.stderr_tail();
                    self.kill();
                    return Err(WorkerError::Closed(format!(
                        "{} worker exited{}",
                        self.name,
                        if tail.is_empty() {
                            String::new()
                        } else {
                            format!(": {tail}")
                        }
                    )));
                }
                Ok(FrameMsg::Failed(error)) => return Err(WorkerError::Protocol(error)),
                Err(RecvTimeoutError::Timeout) if wait < remaining => continue,
                Err(RecvTimeoutError::Timeout) => {
                    let stderr = self.stderr_tail();
                    self.kill();
                    return Err(WorkerError::Timeout(format!(
                        "{} worker timed out{}",
                        self.name,
                        if stderr.is_empty() {
                            String::new()
                        } else {
                            format!(" ({stderr})")
                        }
                    )));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    self.kill();
                    return Err(WorkerError::Closed(format!("{} worker stopped", self.name)));
                }
            }
        }
    }

    pub fn initialize(
        &mut self,
        manifest: &Manifest,
        check_only: bool,
        cancel: Option<&CancelToken>,
    ) -> Result<(), WorkerError> {
        let deadline = Instant::now() + manifest.startup_timeout();
        self.send_host(&Host::Initialize {
            protocol: VERSION,
            check_only,
        })?;
        match self.receive_cancellable(deadline, cancel)? {
            Worker::Ready {
                protocol,
                name,
                capabilities,
                ..
            } => {
                if protocol != VERSION || name != self.name {
                    self.kill();
                    return Err(WorkerError::Protocol(format!(
                        "Worker handshake mismatch: got {name} protocol {protocol}"
                    )));
                }
                if capabilities != self.expected_caps {
                    self.kill();
                    return Err(WorkerError::Protocol(format!(
                        "Worker {} announced capabilities {capabilities:?}, manifest declares {:?}",
                        self.name, self.expected_caps
                    )));
                }
                Ok(())
            }
            other => {
                self.kill();
                Err(WorkerError::Protocol(format!(
                    "Unexpected reply to initialize: {other:?}"
                )))
            }
        }
    }

    pub fn check_draft(
        &mut self,
        code: &str,
        cancel: Option<&CancelToken>,
    ) -> Result<Vec<Diagnostic>, WorkerError> {
        let deadline = Instant::now() + CHECK_TIMEOUT;
        self.send_host(&Host::Check {
            code: Cow::Borrowed(code),
        })?;
        match self.receive_cancellable(deadline, cancel)? {
            Worker::Diagnostics { errors } => Ok(errors),
            other => Err(WorkerError::Protocol(format!(
                "Unexpected reply to check: {other:?}"
            ))),
        }
    }

    pub fn execute(
        &mut self,
        args: &CellArgs,
        output: &Path,
        table_path: Option<&Path>,
        timeout: Duration,
        jobs: &mut JobManager,
        workspace: &Path,
        cancel: &CancelToken,
    ) -> Result<CompletedData, WorkerError> {
        if cancel.is_cancelled() {
            self.kill();
            return Err(WorkerError::Cancelled(format!(
                "{} worker cancelled",
                self.name
            )));
        }
        let deadline = Instant::now() + timeout;
        let action = args
            .action
            .protocol()
            .ok_or_else(|| WorkerError::Protocol("help is host-only".to_string()))?;
        let output_text = output.to_string_lossy().into_owned();
        let table_text = table_path.map(|path| path.to_string_lossy().into_owned());
        self.send_host(&Host::Execute {
            action,
            code: Cow::Borrowed(&args.code),
            description: Cow::Borrowed(&args.description),
            output: Cow::Borrowed(&output_text),
            table_path: table_text.as_deref().map(Cow::Borrowed),
            env: Vec::new(),
        })?;
        loop {
            match self.receive_cancellable(deadline, Some(cancel))? {
                Worker::Completed {
                    status,
                    launches,
                    depth,
                    bindings,
                    table,
                } => {
                    return Ok(CompletedData {
                        status,
                        launches,
                        depth,
                        bindings,
                        table,
                    });
                }
                Worker::Job { request } => {
                    let reply = jobs.handle(request, workspace, Some(deadline), Some(cancel));
                    if cancel.is_cancelled() {
                        jobs.cancel_all();
                        self.kill();
                        return Err(WorkerError::Cancelled(format!(
                            "{} worker cancelled",
                            self.name
                        )));
                    }
                    self.send_host(&Host::JobResult { result: reply })?;
                }
                other => {
                    return Err(WorkerError::Protocol(format!(
                        "Unexpected reply to execute: {other:?}"
                    )));
                }
            }
        }
    }

    /// Kill the whole worker process tree.
    pub fn kill(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        #[cfg(unix)]
        // SAFETY: the worker was spawned as its own process group leader.
        unsafe {
            libc::kill(-(self.pid as i32), libc::SIGKILL);
        }
        let _ = child.kill();
        let _ = child.wait();
        #[cfg(unix)]
        // SAFETY: reap any background children that outlived the leader.
        unsafe {
            libc::kill(-(self.pid as i32), libc::SIGKILL);
        }
        self.stdin.take();
    }
}

impl Drop for WorkerProcess {
    fn drop(&mut self) {
        self.kill();
    }
}

pub fn probe_prompt(manifest: &Manifest, cancel: Option<&CancelToken>) -> Result<PromptInfo> {
    let mut worker = WorkerProcess::spawn(manifest).map_err(|error| anyhow::anyhow!(error))?;
    let deadline = Instant::now() + PROMPT_TIMEOUT;
    worker
        .send_host(&Host::Prompt { protocol: VERSION })
        .map_err(|error| anyhow::anyhow!(error))?;
    match worker
        .receive_cancellable(deadline, cancel)
        .map_err(|error| anyhow::anyhow!(error))?
    {
        Worker::Prompt {
            protocol,
            name,
            instructions,
            jobs,
        } => {
            ensure!(
                protocol == VERSION && name == manifest.name,
                "Prompt reply mismatch for {}",
                manifest.name
            );
            ensure!(
                !instructions.trim().is_empty(),
                "Empty instructions for {}",
                manifest.name
            );
            Ok(PromptInfo { instructions, jobs })
        }
        other => bail!("Unexpected prompt reply for {}: {other:?}", manifest.name),
    }
}

pub fn check_draft(
    manifest: &Manifest,
    code: &str,
    cancel: Option<&CancelToken>,
) -> Result<Vec<Diagnostic>> {
    let mut worker = WorkerProcess::spawn(manifest).map_err(|error| anyhow::anyhow!(error))?;
    worker
        .initialize(manifest, true, cancel)
        .map_err(|error| anyhow::anyhow!(error))?;
    worker
        .check_draft(code, cancel)
        .map_err(|error| anyhow::anyhow!(error))
}

/// Read up to `MAX_CAPTURE` bytes from a cell/job output file.
pub fn read_bounded(path: &Path) -> String {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) => return format!("[cannot read output {}: {error}]", path.display()),
    };
    let mut bytes = Vec::new();
    if let Err(error) = std::io::Read::by_ref(&mut file)
        .take((MAX_CAPTURE + 1) as u64)
        .read_to_end(&mut bytes)
    {
        return format!("[cannot read output {}: {error}]", path.display());
    }
    let truncated = bytes.len() > MAX_CAPTURE;
    if truncated {
        bytes.truncate(MAX_CAPTURE);
        while std::str::from_utf8(&bytes).is_err() {
            bytes.pop();
        }
    }
    let raw = String::from_utf8_lossy(&bytes);
    let mut clean = crate::protocol::clean(&raw);
    if truncated {
        clean.push_str("\n[output truncated; full output is in the file]");
    }
    clean
}

struct ManagedJob {
    child: Child,
    output_path: PathBuf,
    deadline: Instant,
    result: Option<(i32, String)>,
}

impl ManagedJob {
    /// Returns true once the job is finished and its result is available.
    fn poll(&mut self, kill_tree: bool) -> bool {
        if self.result.is_some() {
            return true;
        }
        match self.child.try_wait() {
            Ok(Some(status)) => {
                let code = status.code().unwrap_or(-1);
                let output = read_bounded(&self.output_path);
                self.result = Some((code, output));
                true
            }
            Ok(None) if Instant::now() >= self.deadline => {
                kill_child(&mut self.child, kill_tree, true);
                let output = read_bounded(&self.output_path);
                self.result = Some((124, format!("Job timed out.\n{output}")));
                true
            }
            Ok(None) => false,
            Err(error) => {
                kill_child(&mut self.child, kill_tree, false);
                self.result = Some((-1, format!("Cannot inspect job: {error}")));
                true
            }
        }
    }
}

fn kill_child(child: &mut Child, kill_tree: bool, already_reaped: bool) {
    #[cfg(unix)]
    if kill_tree {
        // SAFETY: the child was spawned as its own process group leader.
        unsafe {
            libc::kill(-(child.id() as i32), libc::SIGKILL);
        }
    }
    if !already_reaped {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Tracks managed jobs requested by workers during a cell.
pub struct JobManager {
    next_id: u64,
    jobs: HashMap<u64, ManagedJob>,
    dir: PathBuf,
}

impl JobManager {
    pub fn new(dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&dir);
        Self {
            next_id: 1,
            jobs: HashMap::new(),
            dir,
        }
    }

    pub fn handle(
        &mut self,
        request: Request,
        workspace: &Path,
        _cell_deadline: Option<Instant>,
        cancel: Option<&CancelToken>,
    ) -> Reply {
        if cancel.is_some_and(CancelToken::is_cancelled) {
            return Reply::Error {
                error: "cancelled".to_string(),
            };
        }
        match request {
            Request::Spawn {
                program,
                args,
                timeout_s,
            } => {
                if self.jobs.len() >= MAX_JOBS {
                    return Reply::Error {
                        error: "Too many outstanding jobs".to_string(),
                    };
                }
                let id = self.next_id;
                self.next_id += 1;
                let output_path = self.dir.join(format!("job-{id}.out"));
                let output = match File::create(&output_path) {
                    Ok(file) => file,
                    Err(error) => {
                        return Reply::Error {
                            error: format!("Cannot create job output: {error}"),
                        };
                    }
                };
                let Ok(stdout_file) = output.try_clone() else {
                    return Reply::Error {
                        error: "Cannot clone job output handle".to_string(),
                    };
                };
                let mut command = Command::new(&program);
                command
                    .args(&args)
                    .current_dir(workspace)
                    .stdin(Stdio::null())
                    .stdout(Stdio::from(stdout_file))
                    .stderr(Stdio::from(output));
                #[cfg(unix)]
                {
                    use std::os::unix::process::CommandExt as _;
                    command.process_group(0);
                }
                match command.spawn() {
                    Ok(child) => {
                        self.jobs.insert(
                            id,
                            ManagedJob {
                                child,
                                output_path,
                                deadline: Instant::now()
                                    + Duration::from_secs(timeout_s.clamp(1, 86_400)),
                                result: None,
                            },
                        );
                        Reply::Spawned(id)
                    }
                    Err(error) => Reply::Error {
                        error: format!("Cannot start {program}: {error}"),
                    },
                }
            }
            Request::Poll { id } => match self.jobs.get_mut(&id) {
                Some(job) => Reply::Finished(job.poll(true)),
                None => Reply::Error {
                    error: "Unknown job".to_string(),
                },
            },
            Request::Await { id } => {
                loop {
                    if cancel.is_some_and(CancelToken::is_cancelled) {
                        if let Some(mut job) = self.jobs.remove(&id)
                            && job.result.is_none()
                        {
                            kill_child(&mut job.child, true, false);
                        }
                        return Reply::Error {
                            error: "cancelled".to_string(),
                        };
                    }
                    let Some(job) = self.jobs.get_mut(&id) else {
                        return Reply::Error {
                            error: "Unknown job".to_string(),
                        };
                    };
                    if job.poll(true) {
                        break;
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                match self.jobs.remove(&id).and_then(|job| job.result) {
                    Some((code, output)) => Reply::Collected { code, output },
                    None => Reply::Error {
                        error: "Job produced no result".to_string(),
                    },
                }
            }
            Request::Cancel { id } => {
                if let Some(mut job) = self.jobs.remove(&id) {
                    if job.result.is_none() {
                        kill_child(&mut job.child, true, false);
                    }
                    Reply::Cancelled
                } else {
                    Reply::Error {
                        error: "Unknown job".to_string(),
                    }
                }
            }
        }
    }

    pub fn cancel_all(&mut self) {
        for (_, mut job) in self.jobs.drain() {
            if job.result.is_none() {
                kill_child(&mut job.child, true, false);
            }
        }
    }
}

impl Drop for JobManager {
    fn drop(&mut self) {
        self.cancel_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::code_mode::manifest::Manifest;
    use crate::protocol::Capabilities;

    fn bash_manifest() -> Manifest {
        Manifest {
            name: "bash".into(),
            protocol: crate::protocol::VERSION,
            command: std::path::PathBuf::from("bash"),
            args: Vec::new(),
            startup_timeout_s: None,
            prewarm_inspect: false,
            table_cache: false,
            label: None,
            description: None,
            auto_description: None,
            command_description: None,
            turn_scoped: true,
            priority: 0,
            terminator: String::new(),
            capabilities: Capabilities {
                inspect: true,
                ..Default::default()
            },
            editor: Default::default(),
        }
    }

    #[test]
    fn initialize_returns_promptly_when_cancelled_during_handshake() {
        let manifest = Manifest {
            name: "stall".into(),
            protocol: crate::protocol::VERSION,
            command: std::path::PathBuf::from("/bin/sh"),
            args: vec!["-c".into(), "sleep 30".into()],
            startup_timeout_s: Some(30),
            ..bash_manifest()
        };
        let cancel = CancelToken::new();
        let flag = cancel.clone();
        let stopper = thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            flag.cancel();
        });
        let mut worker = WorkerProcess::spawn(&manifest).unwrap();
        let started = Instant::now();
        let error = worker
            .initialize(&manifest, false, Some(&cancel))
            .unwrap_err();
        let elapsed = started.elapsed();
        stopper.join().unwrap();
        assert!(error.is_cancelled(), "{error:?}");
        assert!(elapsed < Duration::from_secs(2), "took {elapsed:?}");
        assert!(worker.child.is_none(), "cancelled worker should be killed");
    }

    #[test]
    fn bash_command_field_is_accepted_as_code_alias() {
        let manifest = bash_manifest();
        let args = CellArgs::parse(
            r#"{"action":"eval","command":"echo hi","description":"say hi"}"#,
            &manifest,
        )
        .unwrap();
        assert_eq!(args.action, CellAction::Eval);
        assert_eq!(args.code, "echo hi");
        assert_eq!(args.description, "say hi");

        let args = CellArgs::parse(r#"{"command":"sed -n '1p' README.md"}"#, &manifest).unwrap();
        assert_eq!(args.action, CellAction::Eval);
        assert_eq!(args.code, "sed -n '1p' README.md");

        let args = CellArgs::parse(
            r#"{"action":"eval","code":"pwd","description":""}"#,
            &manifest,
        )
        .unwrap();
        assert_eq!(args.code, "pwd");

        let args = CellArgs::parse(
            r#"{"action":"inspect","command":"git status","description":"status"}"#,
            &manifest,
        )
        .unwrap();
        assert_eq!(args.action, CellAction::Inspect);
        assert_eq!(args.code, "git status");
    }
}

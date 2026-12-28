//! Session-scoped managed jobs: a supervisor thread owns child processes, writes
//! `$SESSION/jobs/` records + events, and services worker job requests.
//!
//! Turn-scoped jobs are cancelled at turn end (existing behaviour). Session
//! jobs survive turn end as suspended background jobs until cancelled, their
//! timeout expires, or the session closes.
use super::worker::read_bounded;
use crate::core::cancel::CancelToken;
use crate::protocol::{JobInfo, JobLifetime, Reply, Request};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command as ProcessCommand, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_JOBS: usize = 8;
const TICK: Duration = Duration::from_millis(50);
const MAX_RECORDS: usize = 64;
const MAX_TAIL_BYTES: u64 = 64 * 1024;
const MAX_DIGEST_CHARS: usize = 1000;
const MAX_DIGEST_LINES: usize = 8;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn display_command(program: &str, args: &[String]) -> String {
    let mut text = String::new();
    for part in std::iter::once(program).chain(args.iter().map(String::as_str)) {
        if text.len() + part.len() + 1 > 300 {
            text.push('…');
            break;
        }
        if !text.is_empty() {
            text.push(' ');
        }
        if part.is_empty()
            || part.contains(char::is_whitespace)
            || part.contains('"')
            || part.contains('\'')
        {
            text.push_str(&format!("{part:?}"));
        } else {
            text.push_str(part);
        }
    }
    text
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum JobState {
    Running,
    Exited,
    TimedOut,
    Cancelled,
    Lost,
}

impl JobState {
    fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Exited => "exited",
            Self::TimedOut => "timed_out",
            Self::Cancelled => "cancelled",
            Self::Lost => "lost",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct JobRecord {
    id: u64,
    command: String,
    lifetime: JobLifetime,
    state: JobState,
    exit_code: Option<i32>,
    started_ms: u64,
    finished_ms: Option<u64>,
    timeout_s: u64,
    pid: u32,
    start_ticks: Option<u64>,
    output: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct JobEventRecord {
    seq: u64,
    #[allow(dead_code)]
    ts_ms: u64,
    id: u64,
    event: String,
    command: String,
    lifetime: JobLifetime,
    code: Option<i32>,
    elapsed_s: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct SeenState {
    #[serde(default)]
    seq: u64,
}

struct ManagedJob {
    record: JobRecord,
    child: Option<Child>,
    record_path: PathBuf,
    output_path: PathBuf,
    deadline: Option<Instant>,
}

impl ManagedJob {
    fn output_path(&self) -> &Path {
        &self.output_path
    }
}

fn write_record(job: &ManagedJob) {
    let Ok(bytes) = serde_json::to_vec_pretty(&job.record) else {
        return;
    };
    let tmp = job.record_path.with_extension("json.tmp");
    if std::fs::write(&tmp, bytes).is_ok() {
        let _ = std::fs::rename(&tmp, &job.record_path);
    }
}

#[cfg(target_os = "linux")]
fn process_start_ticks(pid: u32) -> Option<u64> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let end = text.rfind(')')?;
    text.get(end + 1..)?
        .split_whitespace()
        .nth(19)?
        .parse()
        .ok()
}

#[cfg(not(target_os = "linux"))]
fn process_start_ticks(_pid: u32) -> Option<u64> {
    None
}

#[cfg(unix)]
fn process_alive(pid: u32, start_ticks: Option<u64>) -> bool {
    if pid == 0 {
        return false;
    }
    if let Some(expected) = start_ticks
        && let Some(actual) = process_start_ticks(pid)
    {
        return actual == expected;
    }
    let rc = unsafe { libc::kill(pid as i32, 0) };
    rc == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(not(unix))]
fn process_alive(_pid: u32, _start_ticks: Option<u64>) -> bool {
    false
}

fn kill_group(pid: u32) {
    #[cfg(unix)]
    if pid != 0 {
        // SAFETY: jobs are spawned as their own process-group leader.
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
    }
    #[cfg(not(unix))]
    let _ = pid;
}

fn poll_running(job: &mut ManagedJob) -> Option<(JobState, Option<i32>)> {
    if job.record.state != JobState::Running {
        return None;
    }
    if let Some(child) = job.child.as_mut() {
        match child.try_wait() {
            Ok(Some(status)) => return Some((JobState::Exited, Some(status.code().unwrap_or(-1)))),
            Ok(None) => {
                if job
                    .deadline
                    .is_some_and(|deadline| Instant::now() >= deadline)
                {
                    kill_group(job.record.pid);
                    if let Some(mut child) = job.child.take() {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                    return Some((JobState::TimedOut, Some(124)));
                }
                return None;
            }
            Err(_) => {
                kill_group(job.record.pid);
                if let Some(mut child) = job.child.take() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                return Some((JobState::Exited, Some(-1)));
            }
        }
    }
    // Adopted (foreign) process from a previous host process: liveness only.
    if !process_alive(job.record.pid, job.record.start_ticks) {
        return Some((JobState::Exited, None));
    }
    if job
        .deadline
        .is_some_and(|deadline| Instant::now() >= deadline)
    {
        kill_group(job.record.pid);
        return Some((JobState::TimedOut, Some(124)));
    }
    None
}

enum JobCommand {
    Spawn {
        program: String,
        args: Vec<String>,
        timeout_s: u64,
        lifetime: JobLifetime,
        reply: Sender<Reply>,
    },
    Poll {
        id: u64,
        reply: Sender<Reply>,
    },
    Await {
        id: u64,
        timeout_ms: Option<u64>,
        cancel: Option<CancelToken>,
        reply: Sender<Reply>,
    },
    Cancel {
        id: u64,
        reply: Sender<Reply>,
    },
    List {
        reply: Sender<Reply>,
    },
    Tail {
        id: u64,
        lines: Option<u64>,
        reply: Sender<Reply>,
    },
    CancelScope {
        lifetime: JobLifetime,
        reply: Sender<Reply>,
    },
    Shutdown {
        reply: Sender<Reply>,
    },
}

struct Waiter {
    id: u64,
    reply: Sender<Reply>,
    deadline: Option<Instant>,
    cancel: Option<CancelToken>,
}

struct Supervisor {
    dir: PathBuf,
    workspace: PathBuf,
    cmd_rx: Receiver<JobCommand>,
    jobs: HashMap<u64, ManagedJob>,
    waiters: Vec<Waiter>,
    next_id: u64,
    event_seq: u64,
}

impl Supervisor {
    fn load(dir: PathBuf, workspace: PathBuf, cmd_rx: Receiver<JobCommand>) -> Self {
        let mut jobs: HashMap<u64, ManagedJob> = HashMap::new();
        let mut record_files: Vec<(u64, PathBuf)> = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                let Some(id) = name
                    .strip_prefix('j')
                    .and_then(|rest| rest.strip_suffix(".json"))
                    .and_then(|rest| rest.parse::<u64>().ok())
                else {
                    continue;
                };
                record_files.push((id, entry.path()));
            }
        }
        record_files.sort_by_key(|(id, _)| *id);
        if record_files.len() > MAX_RECORDS {
            let drop_count = record_files.len() - MAX_RECORDS;
            let mut kept = Vec::new();
            for (index, (id, path)) in record_files.into_iter().enumerate() {
                if index >= drop_count {
                    kept.push((id, path));
                    continue;
                }
                let record = std::fs::read_to_string(&path)
                    .ok()
                    .and_then(|text| serde_json::from_str::<JobRecord>(&text).ok());
                let running = record
                    .as_ref()
                    .is_some_and(|record| record.state == JobState::Running);
                if running {
                    kept.push((id, path));
                } else if let Some(record) = record {
                    let _ = std::fs::remove_file(&path);
                    let _ = std::fs::remove_file(dir.join(&record.output));
                }
            }
            record_files = kept;
        }

        let mut next_id = 1u64;
        let mut lost: Vec<JobRecord> = Vec::new();
        for (id, path) in &record_files {
            next_id = next_id.max(id + 1);
            let Ok(text) = std::fs::read_to_string(path) else {
                continue;
            };
            let Ok(mut record) = serde_json::from_str::<JobRecord>(&text) else {
                continue;
            };
            let output_path = dir.join(&record.output);
            let mut foreign = false;
            if record.state == JobState::Running {
                if process_alive(record.pid, record.start_ticks) {
                    foreign = true;
                } else {
                    record.state = JobState::Lost;
                    record.exit_code = None;
                    record.finished_ms = Some(now_ms());
                    let job = ManagedJob {
                        record: record.clone(),
                        child: None,
                        record_path: path.clone(),
                        output_path: output_path.clone(),
                        deadline: None,
                    };
                    write_record(&job);
                    lost.push(record.clone());
                }
            }
            if record.state != JobState::Running || foreign {
                let deadline = if record.state == JobState::Running && record.timeout_s > 0 {
                    let end_ms = record
                        .started_ms
                        .saturating_add(record.timeout_s.saturating_mul(1000));
                    Some(Instant::now() + Duration::from_millis(end_ms.saturating_sub(now_ms())))
                } else {
                    None
                };
                jobs.insert(
                    *id,
                    ManagedJob {
                        record,
                        child: None,
                        record_path: path.clone(),
                        output_path,
                        deadline,
                    },
                );
            }
        }

        let event_seq = read_last_event_seq(&dir);
        let mut supervisor = Self {
            dir,
            workspace,
            cmd_rx,
            jobs,
            waiters: Vec::new(),
            next_id,
            event_seq,
        };
        for record in &lost {
            supervisor.append_event(record, "lost");
        }
        supervisor
    }

    fn run(mut self) {
        loop {
            let mut stop = false;
            let active = self.waiters.len() > 0
                || self
                    .jobs
                    .values()
                    .any(|job| job.record.state == JobState::Running);
            let received = if active {
                match self.cmd_rx.recv_timeout(TICK) {
                    Ok(command) => Some(Some(command)),
                    Err(RecvTimeoutError::Timeout) => Some(None),
                    Err(RecvTimeoutError::Disconnected) => None,
                }
            } else {
                // Idle session: block until a command arrives (no polling).
                match self.cmd_rx.recv() {
                    Ok(command) => Some(Some(command)),
                    Err(_) => None,
                }
            };
            match received {
                None => break,
                Some(Some(command)) => stop = self.handle_command(command),
                Some(None) => {}
            }
            if stop {
                break;
            }
            self.tick();
            self.resolve_waiters();
        }
        self.cancel_all();
    }

    fn handle_command(&mut self, command: JobCommand) -> bool {
        match command {
            JobCommand::Spawn {
                program,
                args,
                timeout_s,
                lifetime,
                reply,
            } => {
                let reply_value = self.spawn(&program, args, timeout_s, lifetime);
                let _ = reply.send(reply_value);
            }
            JobCommand::Poll { id, reply } => {
                let reply_value = if self.jobs.contains_key(&id) {
                    self.refresh_one(id);
                    let done = self
                        .jobs
                        .get(&id)
                        .is_some_and(|job| job.record.state != JobState::Running);
                    Reply::Finished(done)
                } else {
                    Reply::Error {
                        error: "Unknown job".to_string(),
                    }
                };
                let _ = reply.send(reply_value);
            }
            JobCommand::Await {
                id,
                timeout_ms,
                cancel,
                reply,
            } => {
                let state = self.jobs.get(&id).map(|job| job.record.state);
                match state {
                    None => {
                        let _ = reply.send(Reply::Error {
                            error: "Unknown job".to_string(),
                        });
                    }
                    Some(state) if state != JobState::Running => {
                        let reply_value = self.collected_reply(id);
                        let _ = reply.send(reply_value);
                    }
                    Some(_) => {
                        self.refresh_one(id);
                        let still_running = self
                            .jobs
                            .get(&id)
                            .is_some_and(|job| job.record.state == JobState::Running);
                        if !still_running {
                            let reply_value = self.collected_reply(id);
                            let _ = reply.send(reply_value);
                        } else if timeout_ms == Some(0) {
                            let _ = reply.send(Reply::Pending { pending: true });
                        } else {
                            let deadline =
                                timeout_ms.map(|ms| Instant::now() + Duration::from_millis(ms));
                            self.waiters.push(Waiter {
                                id,
                                reply,
                                deadline,
                                cancel,
                            });
                        }
                    }
                }
            }
            JobCommand::Cancel { id, reply } => {
                let reply_value = if self.jobs.contains_key(&id) {
                    self.cancel_job(id);
                    Reply::Cancelled
                } else {
                    Reply::Error {
                        error: "Unknown job".to_string(),
                    }
                };
                let _ = reply.send(reply_value);
            }
            JobCommand::List { reply } => {
                let _ = reply.send(self.list_reply());
            }
            JobCommand::Tail { id, lines, reply } => {
                let reply_value = self.tail_reply(id, lines);
                let _ = reply.send(reply_value);
            }
            JobCommand::CancelScope { lifetime, reply } => {
                self.cancel_scope(lifetime);
                let _ = reply.send(Reply::Cancelled);
            }
            JobCommand::Shutdown { reply } => {
                self.cancel_all();
                let _ = reply.send(Reply::Cancelled);
                return true;
            }
        }
        false
    }

    fn spawn(
        &mut self,
        program: &str,
        args: Vec<String>,
        timeout_s: u64,
        lifetime: JobLifetime,
    ) -> Reply {
        let running = self
            .jobs
            .values()
            .filter(|job| job.record.state == JobState::Running)
            .count();
        if running >= MAX_JOBS {
            return Reply::Error {
                error: "Too many outstanding jobs".to_string(),
            };
        }
        let id = self.next_id;
        let output_name = format!("j{id:04}.out");
        let output_path = self.dir.join(&output_name);
        let record_path = self.dir.join(format!("j{id:04}.json"));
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
        let mut command = ProcessCommand::new(program);
        command
            .args(&args)
            .current_dir(&self.workspace)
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
                self.next_id += 1;
                let pid = child.id();
                let started_ms = now_ms();
                let deadline = if timeout_s == 0 {
                    None
                } else {
                    Some(Instant::now() + Duration::from_secs(timeout_s.clamp(1, 86_400)))
                };
                let record = JobRecord {
                    id,
                    command: display_command(program, &args),
                    lifetime,
                    state: JobState::Running,
                    exit_code: None,
                    started_ms,
                    finished_ms: None,
                    timeout_s,
                    pid,
                    start_ticks: process_start_ticks(pid),
                    output: output_name,
                };
                let job = ManagedJob {
                    record: record.clone(),
                    child: Some(child),
                    record_path,
                    output_path,
                    deadline,
                };
                write_record(&job);
                self.jobs.insert(id, job);
                self.append_event(&record, "started");
                Reply::Spawned(id)
            }
            Err(error) => {
                let _ = std::fs::remove_file(&output_path);
                Reply::Error {
                    error: format!("Cannot start {program}: {error}"),
                }
            }
        }
    }

    fn tick(&mut self) {
        let ids: Vec<u64> = self
            .jobs
            .iter()
            .filter(|(_, job)| job.record.state == JobState::Running)
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.refresh_one(id);
        }
    }

    fn refresh_one(&mut self, id: u64) {
        let outcome = match self.jobs.get_mut(&id) {
            Some(job) => poll_running(job),
            None => None,
        };
        if let Some((state, code)) = outcome {
            self.finish_job(id, state, code);
        }
    }

    fn finish_job(&mut self, id: u64, state: JobState, code: Option<i32>) {
        let record = {
            let Some(job) = self.jobs.get_mut(&id) else {
                return;
            };
            if job.record.state != JobState::Running {
                return;
            }
            job.record.state = state;
            job.record.exit_code = code;
            job.record.finished_ms = Some(now_ms());
            job.deadline = None;
            write_record(job);
            job.record.clone()
        };
        let event = match state {
            JobState::Exited => "exited",
            JobState::TimedOut => "timed_out",
            JobState::Cancelled => "cancelled",
            JobState::Lost => "lost",
            JobState::Running => "running",
        };
        self.append_event(&record, event);
    }

    fn cancel_job(&mut self, id: u64) {
        let Some(job) = self.jobs.get_mut(&id) else {
            return;
        };
        if job.record.state != JobState::Running {
            return;
        }
        kill_group(job.record.pid);
        if let Some(mut child) = job.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        job.record.state = JobState::Cancelled;
        job.record.exit_code = None;
        job.record.finished_ms = Some(now_ms());
        job.deadline = None;
        write_record(job);
        let record = job.record.clone();
        self.append_event(&record, "cancelled");
    }

    fn cancel_scope(&mut self, lifetime: JobLifetime) {
        let ids: Vec<u64> = self
            .jobs
            .iter()
            .filter(|(_, job)| {
                job.record.state == JobState::Running && job.record.lifetime == lifetime
            })
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.cancel_job(id);
        }
    }

    fn cancel_all(&mut self) {
        let ids: Vec<u64> = self
            .jobs
            .iter()
            .filter(|(_, job)| job.record.state == JobState::Running)
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.cancel_job(id);
        }
    }

    fn append_event(&mut self, record: &JobRecord, event: &str) {
        self.event_seq += 1;
        let line = JobEventRecord {
            seq: self.event_seq,
            ts_ms: now_ms(),
            id: record.id,
            event: event.to_string(),
            command: record.command.clone(),
            lifetime: record.lifetime,
            code: record.exit_code,
            elapsed_s: record
                .finished_ms
                .unwrap_or_else(now_ms)
                .saturating_sub(record.started_ms)
                / 1000,
        };
        let Ok(mut text) = serde_json::to_string(&line) else {
            return;
        };
        text.push('\n');
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join("events.jsonl"))
        {
            let _ = file.write_all(text.as_bytes());
        }
    }

    fn resolve_waiters(&mut self) {
        let waiters = std::mem::take(&mut self.waiters);
        let mut remaining = Vec::new();
        for waiter in waiters {
            let state = self.jobs.get(&waiter.id).map(|job| job.record.state);
            let reply = match state {
                None => Some(Reply::Error {
                    error: "Unknown job".to_string(),
                }),
                Some(JobState::Running) => {
                    if waiter
                        .cancel
                        .as_ref()
                        .is_some_and(CancelToken::is_cancelled)
                    {
                        Some(Reply::Error {
                            error: "cancelled".to_string(),
                        })
                    } else if waiter
                        .deadline
                        .is_some_and(|deadline| Instant::now() >= deadline)
                    {
                        Some(Reply::Pending { pending: true })
                    } else {
                        None
                    }
                }
                Some(_) => Some(self.collected_reply(waiter.id)),
            };
            match reply {
                Some(reply) => {
                    let _ = waiter.reply.send(reply);
                }
                None => remaining.push(waiter),
            }
        }
        self.waiters = remaining;
    }

    fn collected_reply(&self, id: u64) -> Reply {
        let Some(job) = self.jobs.get(&id) else {
            return Reply::Error {
                error: "Unknown job".to_string(),
            };
        };
        let output = read_bounded(job.output_path());
        match job.record.state {
            JobState::Cancelled => Reply::Error {
                error: "Job was cancelled".to_string(),
            },
            JobState::TimedOut => Reply::Collected {
                code: 124,
                output: format!("Job timed out.\n{output}"),
            },
            JobState::Lost => Reply::Collected {
                code: -1,
                output: format!(
                    "Job process is no longer running (exit status unknown).\n{output}"
                ),
            },
            _ => match job.record.exit_code {
                Some(code) => Reply::Collected { code, output },
                None => Reply::Collected {
                    code: -1,
                    output: format!("[exit status unknown]\n{output}"),
                },
            },
        }
    }

    fn list_reply(&self) -> Reply {
        let mut infos: Vec<JobInfo> = self
            .jobs
            .values()
            .map(|job| {
                let record = &job.record;
                let end = record.finished_ms.unwrap_or_else(now_ms);
                JobInfo {
                    id: record.id,
                    command: record.command.clone(),
                    state: record.state.as_str().to_string(),
                    lifetime: record.lifetime,
                    elapsed_s: end.saturating_sub(record.started_ms) / 1000,
                    exit_code: record.exit_code,
                    output: job.output_path.display().to_string(),
                }
            })
            .collect();
        infos.sort_by_key(|info| info.id);
        Reply::Jobs(infos)
    }

    fn tail_reply(&self, id: u64, lines: Option<u64>) -> Reply {
        let Some(job) = self.jobs.get(&id) else {
            return Reply::Error {
                error: "Unknown job".to_string(),
            };
        };
        let lines = lines.unwrap_or(80).clamp(1, 1000) as usize;
        let (text, truncated) = read_tail(job.output_path(), lines);
        Reply::Tail { text, truncated }
    }
}

fn read_last_event_seq(dir: &Path) -> u64 {
    let Ok(text) = std::fs::read_to_string(dir.join("events.jsonl")) else {
        return 0;
    };
    text.lines()
        .filter_map(|line| serde_json::from_str::<JobEventRecord>(line).ok())
        .map(|event| event.seq)
        .max()
        .unwrap_or(0)
}

fn read_tail(path: &Path, lines: usize) -> (String, bool) {
    let Ok(mut file) = File::open(path) else {
        return (String::new(), false);
    };
    let len = file.metadata().map(|meta| meta.len()).unwrap_or(0);
    let start = len.saturating_sub(MAX_TAIL_BYTES);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return (String::new(), false);
    }
    let mut bytes = Vec::new();
    if file.take(MAX_TAIL_BYTES).read_to_end(&mut bytes).is_err() {
        return (String::new(), false);
    }
    let raw = String::from_utf8_lossy(&bytes);
    let clean = crate::protocol::clean(&raw);
    let total_lines = clean.lines().count();
    let mut all: Vec<&str> = clean.lines().collect();
    if start > 0 && !all.is_empty() {
        all.remove(0);
    }
    let truncated = start > 0 || all.len() > lines;
    if all.len() > lines {
        let drop_count = all.len() - lines;
        all.drain(..drop_count);
    }
    let text = all.join("\n");
    let truncated = truncated || total_lines > lines;
    (text, truncated)
}

/// UI-agnostic handle used by workers during cells and by the runtime.
pub struct JobHandle {
    tx: Sender<JobCommand>,
    join: Option<JoinHandle<()>>,
}

impl JobHandle {
    pub fn start(dir: PathBuf, workspace: PathBuf) -> std::io::Result<Self> {
        std::fs::create_dir_all(&dir)?;
        let (tx, rx) = channel();
        let supervisor = Supervisor::load(dir, workspace, rx);
        let join = thread::spawn(move || supervisor.run());
        Ok(Self {
            tx,
            join: Some(join),
        })
    }

    pub fn handle(&mut self, request: Request, cancel: Option<&CancelToken>) -> Reply {
        let (reply_tx, reply_rx) = channel();
        let command = match request {
            Request::Spawn {
                program,
                args,
                timeout_s,
                lifetime,
            } => JobCommand::Spawn {
                program,
                args,
                timeout_s,
                lifetime,
                reply: reply_tx,
            },
            Request::Poll { id } => JobCommand::Poll {
                id,
                reply: reply_tx,
            },
            Request::Await { id, timeout_ms } => JobCommand::Await {
                id,
                timeout_ms,
                cancel: cancel.cloned(),
                reply: reply_tx,
            },
            Request::Cancel { id } => JobCommand::Cancel {
                id,
                reply: reply_tx,
            },
            Request::List => JobCommand::List { reply: reply_tx },
            Request::Tail { id, lines } => JobCommand::Tail {
                id,
                lines,
                reply: reply_tx,
            },
        };
        if self.tx.send(command).is_err() {
            return Reply::Error {
                error: "Job supervisor stopped".to_string(),
            };
        }
        reply_rx.recv().unwrap_or_else(|_| Reply::Error {
            error: "Job supervisor stopped".to_string(),
        })
    }

    pub fn cancel_scope(&mut self, lifetime: JobLifetime) {
        let (reply_tx, reply_rx) = channel();
        if self
            .tx
            .send(JobCommand::CancelScope {
                lifetime,
                reply: reply_tx,
            })
            .is_ok()
        {
            let _ = reply_rx.recv();
        }
    }

    pub fn cancel_all(&mut self) {
        self.cancel_scope(JobLifetime::Turn);
        self.cancel_scope(JobLifetime::Session);
    }

    pub fn shutdown(&mut self) {
        if let Some(join) = self.join.take() {
            let (reply_tx, reply_rx) = channel();
            let _ = self.tx.send(JobCommand::Shutdown { reply: reply_tx });
            let _ = reply_rx.recv_timeout(Duration::from_secs(2));
            let _ = join.join();
        }
    }
}

impl JobHandle {
    /// Cloneable control handle usable by frontends while a turn owns the runtime.
    pub fn control(&self) -> JobControl {
        JobControl {
            tx: self.tx.clone(),
        }
    }
}

/// Frontend-side job control: clones of the supervisor command channel.
#[derive(Clone)]
pub struct JobControl {
    tx: Sender<JobCommand>,
}

impl JobControl {
    /// Fire-and-forget cancellation of one job.
    pub fn cancel(&self, id: u64) {
        let (reply, _rx) = channel();
        let _ = self.tx.send(JobCommand::Cancel { id, reply });
    }
}

/// UI-agnostic job row read from `$SESSION/jobs/` records.
#[derive(Clone, Debug)]
pub struct JobView {
    pub id: u64,
    pub command: String,
    pub state: &'static str,
    pub lifetime: JobLifetime,
    pub exit_code: Option<i32>,
    pub pid: u32,
    pub elapsed_s: u64,
    pub finished_at_ms: Option<u64>,
    pub output_path: PathBuf,
}

/// Read all persisted job records, sorted by id.
pub fn list_jobs(session_dir: &Path) -> Vec<JobView> {
    let dir = jobs_dir(session_dir);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut views = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !(name.starts_with('j') && name.ends_with(".json")) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(entry.path()) else {
            continue;
        };
        let Ok(record) = serde_json::from_str::<JobRecord>(&text) else {
            continue;
        };
        let end = record.finished_ms.unwrap_or_else(now_ms);
        views.push(JobView {
            id: record.id,
            command: record.command,
            state: record.state.as_str(),
            lifetime: record.lifetime,
            exit_code: record.exit_code,
            pid: record.pid,
            elapsed_s: end.saturating_sub(record.started_ms) / 1000,
            finished_at_ms: record.finished_ms,
            output_path: dir.join(record.output),
        });
    }
    views.sort_by_key(|view| view.id);
    views
}

/// Tail the output file of one persisted job. `None` when the job is unknown.
pub fn tail_job(session_dir: &Path, id: u64, lines: usize) -> Option<(String, bool)> {
    let dir = jobs_dir(session_dir);
    let text = std::fs::read_to_string(dir.join(format!("j{id:04}.json"))).ok()?;
    let record = serde_json::from_str::<JobRecord>(&text).ok()?;
    Some(read_tail(&dir.join(record.output), lines.max(1)))
}

impl Drop for JobHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn jobs_dir(session_dir: &Path) -> PathBuf {
    session_dir.join("jobs")
}

fn read_seen_seq(dir: &Path) -> u64 {
    std::fs::read_to_string(dir.join("seen.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<SeenState>(&text).ok())
        .map(|seen| seen.seq)
        .unwrap_or(0)
}

/// Advance the wire-digest cursor after a successful model request.
pub fn ack_digest(session_dir: &Path, seq: u64) {
    let dir = jobs_dir(session_dir);
    let _ = std::fs::create_dir_all(&dir);
    let Ok(bytes) = serde_json::to_vec_pretty(&SeenState { seq }) else {
        return;
    };
    let tmp = dir.join(format!("seen.tmp-{}", std::process::id()));
    if std::fs::write(&tmp, bytes).is_ok() {
        let _ = std::fs::rename(&tmp, dir.join("seen.json"));
    }
}

#[derive(Clone, Debug, Default)]
pub struct JobsDigest {
    /// Wire-only tail block (never written into transcript.json).
    pub text: Option<String>,
    /// Highest event sequence fully represented in `text`.
    pub ack_seq: Option<u64>,
}

fn read_events(dir: &Path, seen: u64) -> Vec<JobEventRecord> {
    let Ok(text) = std::fs::read_to_string(dir.join("events.jsonl")) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| serde_json::from_str::<JobEventRecord>(line).ok())
        .filter(|event| event.seq > seen)
        .collect()
}

/// Build the bounded wire-only `<jobs>` digest: currently running jobs plus
/// terminal transitions not yet acknowledged by the model.
pub fn build_digest(session_dir: &Path) -> JobsDigest {
    let dir = jobs_dir(session_dir);
    if !dir.is_dir() {
        return JobsDigest::default();
    }
    let seen = read_seen_seq(&dir);
    let mut running: Vec<JobRecord> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !(name.starts_with('j') && name.ends_with(".json")) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(entry.path()) else {
                continue;
            };
            let Ok(record) = serde_json::from_str::<JobRecord>(&text) else {
                continue;
            };
            if record.state == JobState::Running {
                running.push(record);
            }
        }
    }
    running.sort_by_key(|record| record.id);
    let events = read_events(&dir, seen);
    if running.is_empty() && events.is_empty() {
        return JobsDigest::default();
    }

    let mut text = String::from(
        "<jobs>\n$DOT_CODE_SESSION_DIR/jobs · javascript: jobs() | tail(id, lines) | wait(id, timeout_ms) | cancel(id) · bash: job list | tail ID [LINES] | wait ID [MS] | cancel ID\n",
    );
    let mut lines_left = MAX_DIGEST_LINES;
    if !running.is_empty() {
        text.push_str("running:\n");
        let mut shown = 0usize;
        for record in &running {
            if lines_left == 0 {
                break;
            }
            let elapsed = now_ms().saturating_sub(record.started_ms) / 1000;
            let line = format!(
                "- j{:04} {} · {} · {}s · {}\n",
                record.id,
                truncate(&record.command, 80),
                record.lifetime.as_str(),
                elapsed,
                record.output
            );
            if text.chars().count() + line.chars().count() > MAX_DIGEST_CHARS {
                break;
            }
            text.push_str(&line);
            shown += 1;
            lines_left -= 1;
        }
        let omitted = running.len().saturating_sub(shown);
        if omitted > 0 {
            let line = format!("... {omitted} more running job(s); see jobs dir\n");
            if text.chars().count() + line.chars().count() <= MAX_DIGEST_CHARS {
                text.push_str(&line);
            }
        }
    }

    let mut processed_seq = seen;
    let mut omitted_events = 0usize;
    if !events.is_empty() {
        let mut header_written = false;
        for event in &events {
            if event.event == "started" {
                processed_seq = event.seq;
                continue;
            }
            if !header_written {
                let header = "events:\n";
                if text.chars().count() + header.chars().count() <= MAX_DIGEST_CHARS {
                    text.push_str(header);
                    header_written = true;
                } else {
                    omitted_events += 1;
                    continue;
                }
            }
            let status = match event.event.as_str() {
                "exited" => match event.code {
                    Some(code) => format!("exited({code})"),
                    None => "exited(unknown)".to_string(),
                },
                "timed_out" => "timed_out(124)".to_string(),
                "cancelled" => "cancelled".to_string(),
                "lost" => "lost".to_string(),
                other => other.to_string(),
            };
            let line = format!(
                "- j{:04} {} · {} · {}s · j{:04}.out\n",
                event.id,
                truncate(&event.command, 80),
                status,
                event.elapsed_s,
                event.id
            );
            if lines_left == 0 || text.chars().count() + line.chars().count() > MAX_DIGEST_CHARS {
                omitted_events += 1;
                continue;
            }
            text.push_str(&line);
            lines_left -= 1;
            processed_seq = event.seq;
        }
        if omitted_events > 0 {
            let line = format!("... {omitted_events} more job event(s); see jobs/events.jsonl\n");
            if text.chars().count() + line.chars().count() <= MAX_DIGEST_CHARS {
                text.push_str(&line);
            }
        }
    }
    text.push_str("</jobs>");

    let ack_seq = (processed_seq > seen).then_some(processed_seq);
    JobsDigest {
        text: Some(text),
        ack_seq,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Reply;
    use tempfile::tempdir;

    fn setup() -> (tempfile::TempDir, PathBuf, PathBuf, JobHandle) {
        let temp = tempdir().unwrap();
        let session_dir = temp.path().join("session");
        let jobs_dir = session_dir.join("jobs");
        let workspace = temp.path().join("workspace");
        std::fs::create_dir_all(&workspace).unwrap();
        let handle = JobHandle::start(jobs_dir, workspace.clone()).unwrap();
        (temp, session_dir, workspace, handle)
    }

    fn spawn(
        handle: &mut JobHandle,
        program: &str,
        args: &[&str],
        timeout_s: u64,
        lifetime: JobLifetime,
    ) -> u64 {
        let args = args.iter().map(|arg| arg.to_string()).collect();
        match handle.handle(
            Request::Spawn {
                program: program.to_string(),
                args,
                timeout_s,
                lifetime,
            },
            None,
        ) {
            Reply::Spawned(id) => id,
            other => panic!("spawn failed: {other:?}"),
        }
    }

    fn await_job(handle: &mut JobHandle, id: u64) -> Reply {
        handle.handle(
            Request::Await {
                id,
                timeout_ms: None,
            },
            None,
        )
    }

    fn list(handle: &mut JobHandle) -> Vec<JobInfo> {
        match handle.handle(Request::List, None) {
            Reply::Jobs(jobs) => jobs,
            other => panic!("list failed: {other:?}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn job_runs_reports_records_events_and_tail() {
        let (_temp, session_dir, _workspace, mut handle) = setup();
        let id = spawn(
            &mut handle,
            "/bin/sh",
            &["-c", "echo hello; exit 3"],
            0,
            JobLifetime::Turn,
        );
        match await_job(&mut handle, id) {
            Reply::Collected { code, output } => {
                assert_eq!(code, 3);
                assert!(output.contains("hello"), "output={output}");
            }
            other => panic!("expected collected, got {other:?}"),
        }
        let jobs = list(&mut handle);
        let job = jobs.iter().find(|job| job.id == id).unwrap();
        assert_eq!(job.state, "exited");
        assert_eq!(job.exit_code, Some(3));
        assert_eq!(job.lifetime, JobLifetime::Turn);

        let record: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(session_dir.join(format!("jobs/j{id:04}.json"))).unwrap(),
        )
        .unwrap();
        assert_eq!(record["state"], "exited");
        let events = std::fs::read_to_string(session_dir.join("jobs/events.jsonl")).unwrap();
        assert!(events.contains("\"event\":\"started\""));
        assert!(events.contains("\"event\":\"exited\""));
        match handle.handle(
            Request::Tail {
                id,
                lines: Some(10),
            },
            None,
        ) {
            Reply::Tail { text, truncated } => {
                assert!(text.contains("hello"), "tail={text}");
                assert!(!truncated);
            }
            other => panic!("tail failed: {other:?}"),
        }
        handle.shutdown();
    }

    #[cfg(unix)]
    #[test]
    fn timeouts_pending_cancel_and_unknown_jobs() {
        let (_temp, _session_dir, _workspace, mut handle) = setup();
        let id = spawn(
            &mut handle,
            "/bin/sh",
            &["-c", "sleep 5"],
            1,
            JobLifetime::Turn,
        );
        match handle.handle(
            Request::Await {
                id,
                timeout_ms: Some(0),
            },
            None,
        ) {
            Reply::Pending { pending: true } => {}
            other => panic!("expected pending, got {other:?}"),
        }
        match await_job(&mut handle, id) {
            Reply::Collected { code, output } => {
                assert_eq!(code, 124);
                assert!(output.contains("Job timed out."), "output={output}");
            }
            other => panic!("expected timeout, got {other:?}"),
        }

        let id = spawn(
            &mut handle,
            "/bin/sh",
            &["-c", "sleep 30"],
            0,
            JobLifetime::Turn,
        );
        match handle.handle(
            Request::Await {
                id,
                timeout_ms: Some(20),
            },
            None,
        ) {
            Reply::Pending { pending: true } => {}
            other => panic!("expected pending after timeout, got {other:?}"),
        }
        match handle.handle(Request::Cancel { id }, None) {
            Reply::Cancelled => {}
            other => panic!("cancel failed: {other:?}"),
        }
        match await_job(&mut handle, id) {
            Reply::Error { error } => assert!(error.contains("cancelled"), "error={error}"),
            other => panic!("expected cancelled error, got {other:?}"),
        }
        match handle.handle(Request::Poll { id: 99 }, None) {
            Reply::Error { error } => assert!(error.contains("Unknown job"), "error={error}"),
            other => panic!("expected unknown, got {other:?}"),
        }
        handle.shutdown();
    }

    #[cfg(unix)]
    #[test]
    fn turn_scope_cancels_only_turn_jobs_on_finish() {
        let (_temp, _session_dir, _workspace, mut handle) = setup();
        let turn_id = spawn(
            &mut handle,
            "/bin/sh",
            &["-c", "sleep 30"],
            0,
            JobLifetime::Turn,
        );
        let session_id = spawn(
            &mut handle,
            "/bin/sh",
            &["-c", "sleep 30"],
            0,
            JobLifetime::Session,
        );
        handle.cancel_scope(JobLifetime::Turn);
        let jobs = list(&mut handle);
        let turn_job = jobs.iter().find(|job| job.id == turn_id).unwrap();
        let session_job = jobs.iter().find(|job| job.id == session_id).unwrap();
        assert_eq!(turn_job.state, "cancelled");
        assert_eq!(session_job.state, "running");
        handle.cancel_scope(JobLifetime::Session);
        let jobs = list(&mut handle);
        assert_eq!(
            jobs.iter().find(|job| job.id == session_id).unwrap().state,
            "cancelled"
        );
        handle.shutdown();
    }

    #[cfg(unix)]
    #[test]
    fn digest_lists_running_jobs_and_unacked_events() {
        let (_temp, session_dir, _workspace, mut handle) = setup();
        let dev = spawn(
            &mut handle,
            "/bin/sh",
            &["-c", "sleep 30"],
            0,
            JobLifetime::Session,
        );
        let quick = spawn(
            &mut handle,
            "/bin/sh",
            &["-c", "echo done; exit 0"],
            0,
            JobLifetime::Turn,
        );
        match await_job(&mut handle, quick) {
            Reply::Collected { code, output } => {
                assert_eq!(code, 0);
                assert!(output.contains("done"));
            }
            other => panic!("expected collected, got {other:?}"),
        }
        let digest = build_digest(&session_dir);
        let text = digest.text.expect("digest present");
        assert!(text.contains("<jobs>"), "digest={text}");
        assert!(text.contains("running:"), "digest={text}");
        assert!(text.contains(&format!("j{dev:04}")), "digest={text}");
        assert!(text.contains("session"), "digest={text}");
        assert!(text.contains("exited(0)"), "digest={text}");
        assert!(!text.contains("started"), "digest={text}");
        let ack_seq = digest.ack_seq.expect("ack sequence");
        ack_digest(&session_dir, ack_seq);

        // After ack, only the running job summary remains; no duplicate event.
        let digest = build_digest(&session_dir);
        let text = digest.text.expect("running digest present");
        assert!(text.contains("running:"), "digest={text}");
        assert!(!text.contains("exited(0)"), "digest={text}");
        assert!(digest.ack_seq.is_none());

        handle.cancel_scope(JobLifetime::Session);
        let digest = build_digest(&session_dir);
        let text = digest.text.expect("cancel event present");
        assert!(text.contains("cancelled"), "digest={text}");
        ack_digest(&session_dir, digest.ack_seq.unwrap());
        assert!(build_digest(&session_dir).text.is_none());
        handle.shutdown();
    }

    #[cfg(unix)]
    #[test]
    fn restart_reconciles_dead_and_live_foreign_jobs() {
        let temp = tempdir().unwrap();
        let session_dir = temp.path().join("session");
        let jobs_dir = session_dir.join("jobs");
        std::fs::create_dir_all(&jobs_dir).unwrap();
        let workspace = temp.path().join("workspace");
        std::fs::create_dir_all(&workspace).unwrap();

        // Dead running record -> lost.
        let dead = JobRecord {
            id: 1,
            command: "gone".into(),
            lifetime: JobLifetime::Session,
            state: JobState::Running,
            exit_code: None,
            started_ms: now_ms(),
            finished_ms: None,
            timeout_s: 0,
            pid: 999_999,
            start_ticks: None,
            output: "j0001.out".into(),
        };
        std::fs::write(
            jobs_dir.join("j0001.json"),
            serde_json::to_vec_pretty(&dead).unwrap(),
        )
        .unwrap();

        // Live process not owned by this handle -> adopted as foreign running.
        let mut child = ProcessCommand::new("/bin/sh");
        child.args(["-c", "sleep 30"]);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt as _;
            child.process_group(0);
        }
        let mut child = child.spawn().unwrap();
        let live = JobRecord {
            id: 2,
            command: "sleep 30".into(),
            lifetime: JobLifetime::Session,
            state: JobState::Running,
            exit_code: None,
            started_ms: now_ms(),
            finished_ms: None,
            timeout_s: 0,
            pid: child.id(),
            start_ticks: process_start_ticks(child.id()),
            output: "j0002.out".into(),
        };
        std::fs::write(
            jobs_dir.join("j0002.json"),
            serde_json::to_vec_pretty(&live).unwrap(),
        )
        .unwrap();

        let mut handle = JobHandle::start(jobs_dir.clone(), workspace).unwrap();
        let jobs = list(&mut handle);
        let dead_job = jobs.iter().find(|job| job.id == 1).unwrap();
        assert_eq!(dead_job.state, "lost");
        let live_job = jobs.iter().find(|job| job.id == 2).unwrap();
        assert_eq!(live_job.state, "running");
        // Cancel the adopted foreign job (kills its process group).
        assert!(matches!(
            handle.handle(Request::Cancel { id: 2 }, None),
            Reply::Cancelled
        ));
        let status = child.wait().unwrap();
        assert!(!status.success());
        let events = std::fs::read_to_string(jobs_dir.join("events.jsonl")).unwrap();
        assert!(events.contains("\"event\":\"lost\""), "events={events}");
        handle.shutdown();
    }
}

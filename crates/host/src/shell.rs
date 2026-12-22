use crate::config::Config;
use crate::error::HostError;
use crate::home::ensure_dir;
use crate::host::Host;
use crate::session_store::{
    find_session, now_string, outputs_dir, save_session, try_load_session, DiskContextStore,
    EventLog, SessionLock, StoredEvent,
};
use dot_code_core::bash::{execute_bash, BashOptions};
use dot_code_core::cancel::CancelToken;
use dot_code_core::context::{user_message, ContextStore};
use dot_code_core::event::Event;
use std::path::Path;
use std::time::Duration;
use uuid::Uuid;

#[derive(Clone, Debug)]
pub struct ShellOutcome {
    pub session_id: String,
    pub command: String,
    pub share: bool,
    pub call_id: String,
    pub exit_code: Option<i32>,
    pub status: String,
    pub duration_ms: u64,
    pub output_path: String,
    pub output_preview: String,
    pub total_bytes: usize,
    pub cancelled: bool,
    pub timed_out: bool,
    pub context_updated: bool,
    pub started: StoredEvent,
    pub finished: StoredEvent,
}

impl Host {
    pub fn run_shell(
        &self,
        session_id: &str,
        command: &str,
        share: bool,
        cancel: &CancelToken,
    ) -> Result<ShellOutcome, HostError> {
        let command = command.trim();
        if command.is_empty() {
            return Err(HostError::message("shell command is empty"));
        }
        let (meta, dir) = find_session(&self.home, session_id)?;
        let session_id_text = meta.id.clone();
        if share && (meta.status == "running" || SessionLock::is_locked(&dir)) {
            return Err(HostError::message(
                "session is running; wait for the current turn to finish before sharing this command",
            ));
        }
        let cwd = Path::new(&meta.cwd).to_path_buf();
        if !cwd.is_dir() {
            return Err(HostError::message(format!(
                "working directory is unavailable: {}",
                cwd.display()
            )));
        }
        let config = Config::load(&self.home)?;
        let uuid = Uuid::new_v4().simple().to_string();
        let call_id = if share {
            format!("shell-shared-{uuid}")
        } else {
            format!("shell-local-{uuid}")
        };
        let output_dir = outputs_dir(&dir);
        ensure_dir(&output_dir, true)?;
        let output_path = output_dir.join(format!("shell-{uuid}.txt"));
        let timeout = config.bash_timeout_s.unwrap_or(120).clamp(1, 86_400);
        let options = BashOptions {
            cwd,
            output_path: output_path.clone(),
            default_timeout: Duration::from_secs(timeout),
            max_timeout: Duration::from_secs(86_400),
            preview_bytes: 40_000,
            session_id: meta.id.clone(),
            env_policy: config.shell_environment_policy.clone(),
            environment: None,
        };
        let bash = execute_bash(command, None, &options, cancel)
            .map_err(|error| HostError::message(format!("failed to run shell command: {error}")))?;
        let status = if bash.cancelled {
            "you ran this · cancelled".to_string()
        } else if bash.timed_out {
            "you ran this · timed out".to_string()
        } else {
            match bash.exit_code {
                Some(0) | None => "you ran this".to_string(),
                Some(code) => format!("you ran this · exit {code}"),
            }
        };
        let description = command.to_string();
        let exit_label = bash
            .exit_code
            .map(|code| code.to_string())
            .unwrap_or_else(|| {
                if bash.cancelled {
                    "cancelled".to_string()
                } else if bash.timed_out {
                    "timed out".to_string()
                } else {
                    "none".to_string()
                }
            });
        let output_path_text = bash.output_path.display().to_string();
        let preview = bash.preview_content.clone();
        let (started, finished, context_updated) = match SessionLock::acquire(&dir, &meta.id) {
            Ok(_guard) => {
                let mut meta_latest = try_load_session(&dir)?.unwrap_or_else(|| meta.clone());
                let mut log = EventLog::open(&dir)?;
                let started = log.append(Event::ToolStarted {
                    session_id: meta_latest.id.clone(),
                    call_id: call_id.clone(),
                    command: command.to_string(),
                    description: description.clone(),
                });
                let finished = log.append(Event::ToolFinished {
                    session_id: meta_latest.id.clone(),
                    call_id: call_id.clone(),
                    description: description.clone(),
                    exit_code: bash.exit_code,
                    status: status.clone(),
                    duration_ms: bash.duration_ms,
                    output_path: output_path_text.clone(),
                    output_preview: preview.clone(),
                });
                if let Some(error) = log.write_error() {
                    return Err(HostError::message(format!(
                        "failed to write the session event log: {error}"
                    )));
                }
                let mut context_updated = false;
                if share {
                    let mut store = DiskContextStore::new(&dir);
                    let (mut context, _restored) = store.reload_or_restore().map_err(|error| {
                        HostError::message(format!("failed to load context: {error}"))
                    })?;
                    let body = bash.preview_content.trim_end_matches('\n');
                    context.items.push(user_message(&format!(
                        "I ran this command myself:\n$ {command}\n{body}\n[exit {exit_label}]"
                    )));
                    store.save(&context).map_err(|error| {
                        HostError::message(format!("failed to save context: {error}"))
                    })?;
                    context_updated = true;
                }
                meta_latest.updated_at = now_string();
                save_session(&dir, &meta_latest)?;
                (started, finished, context_updated)
            }
            Err(HostError::SessionBusy(_)) if !share => {
                let mut log = EventLog::open(&dir)?;
                let started = log.append(Event::ToolStarted {
                    session_id: session_id_text.clone(),
                    call_id: call_id.clone(),
                    command: command.to_string(),
                    description: description.clone(),
                });
                let finished = log.append(Event::ToolFinished {
                    session_id: session_id_text.clone(),
                    call_id: call_id.clone(),
                    description,
                    exit_code: bash.exit_code,
                    status: status.clone(),
                    duration_ms: bash.duration_ms,
                    output_path: output_path_text.clone(),
                    output_preview: preview.clone(),
                });
                if let Some(error) = log.write_error() {
                    return Err(HostError::message(format!(
                        "failed to write the session event log: {error}"
                    )));
                }
                (started, finished, false)
            }
            Err(HostError::SessionBusy(_)) => {
                return Err(HostError::message(
                    "session is running; wait for the current turn to finish before sharing this command",
                ));
            }
            Err(error) => return Err(error),
        };
        Ok(ShellOutcome {
            session_id: session_id_text,
            command: command.to_string(),
            share,
            call_id,
            exit_code: bash.exit_code,
            status,
            duration_ms: bash.duration_ms,
            output_path: output_path_text,
            output_preview: preview,
            total_bytes: bash.total_bytes,
            cancelled: bash.cancelled,
            timed_out: bash.timed_out,
            context_updated,
            started,
            finished,
        })
    }
}

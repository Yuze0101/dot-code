//! Code mode manifests, tool schemas and the per-session worker runtime.
pub mod jobs;
pub mod manifest;
pub mod worker;

pub use manifest::{Manifest, discover, discover_map, is_valid_mode_id, validate_mode_id};
pub use worker::{
    CellAction, CellArgs, CompletedData, PromptInfo, WorkerEnv, WorkerError, WorkerProcess,
    check_draft, probe_prompt, read_bounded,
};

use crate::core::cancel::CancelToken;
use crate::core::provider::ToolSpec;
use crate::protocol::{Binding, Diagnostic, JobLifetime, TablePreview};
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Build the model-facing tool schemas for the selected modes.
pub fn tool_specs(manifests: &[Manifest], auto: bool) -> Vec<ToolSpec> {
    manifests
        .iter()
        .map(|manifest| {
            let caps = manifest.capabilities;
            let mut actions = vec!["eval"];
            if caps.inspect {
                actions.push("inspect");
            }
            if caps.stack {
                actions.push("stack");
            }
            if caps.pop {
                actions.push("pop");
            }
            actions.push("help");
            let mut source = format!("{} 用于 eval 的源码", manifest.label());
            if caps.inspect {
                source.push_str(" 或 inspect");
            }
            source.push('。');
            if !manifest.terminator.is_empty() {
                source.push_str(&format!(" 以 {} 结束。", manifest.terminator));
            }
            if actions.len() > 2 {
                source.push_str(" stack、pop 和 help 使用空字符串。");
            }
            let timeout_description = if caps.persistent {
                if caps.inspect {
                    "超时秒数。默认：120。inspect 超时仅丢弃该 worker。其他超时重置 notebook。"
                } else {
                    "超时秒数。默认：120。超时重置 notebook。"
                }
            } else {
                "超时秒数。默认：120。"
            };
            let parameters = json!({
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": actions,
                        "description": "实时状态和修改使用 eval，独立的只读工作使用 inspect（在全新 worker 中），notebook 使用 stack/pop，完整说明使用 help。"
                    },
                    "code": {
                        "type": "string",
                        "description": source
                    },
                    "description": {
                        "type": "string",
                        "description": "简要描述此 cell 或它开始的批次的目的，使用用户的语言。每次调用可选。"
                    },
                    "editing": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "此 cell 故意创建、修改、重命名或删除的相对工作区路径。读取时省略。"
                    },
                    "timeout_s": {
                        "type": "integer",
                        "description": timeout_description
                    }
                },
                "required": ["action"],
                "additionalProperties": false
            });
            let mut description = manifest.description(auto);
            if !description.contains("action=help") && !description.contains("help") {
                description.push_str(" 使用 action=help 查看完整说明。");
            }
            ToolSpec {
                name: manifest.name.clone(),
                description,
                parameters,
            }
        })
        .collect()
}

#[derive(Clone, Debug, Default)]
pub struct CellOutcome {
    pub tool: String,
    pub action: CellAction,
    pub status: i32,
    pub output: String,
    pub output_path: PathBuf,
    pub duration_ms: u64,
    pub depth: usize,
    pub bindings: Vec<Binding>,
    pub table: Option<TablePreview>,
    pub conflict: bool,
}

impl CellOutcome {
    pub fn failed(tool: &str, action: CellAction, message: impl Into<String>) -> Self {
        Self {
            tool: tool.to_string(),
            action,
            status: 1,
            output: message.into(),
            ..Default::default()
        }
    }

    /// Text placed into the model transcript for this tool result.
    pub fn model_output(&self) -> String {
        let body = self.output.trim_end();
        if self.status == 0 {
            if body.is_empty() {
                "(no output)".to_string()
            } else {
                body.to_string()
            }
        } else if body.is_empty() {
            format!("[exit status {}]", self.status)
        } else {
            format!("[exit status {}]\n{body}", self.status)
        }
    }
}

/// Owns the live workers and managed jobs for one session.
pub struct CodeModeRuntime {
    workspace: PathBuf,
    session_dir: PathBuf,
    outputs_dir: PathBuf,
    manifests: BTreeMap<String, Manifest>,
    live: HashMap<String, WorkerProcess>,
    jobs: jobs::JobHandle,
    prompt_cache: HashMap<String, PromptInfo>,
    counter: u64,
}

impl CodeModeRuntime {
    pub fn new(
        workspace: impl Into<PathBuf>,
        session_dir: impl Into<PathBuf>,
        manifests: BTreeMap<String, Manifest>,
    ) -> std::io::Result<Self> {
        let workspace = workspace.into();
        let session_dir = session_dir.into();
        let outputs_dir = session_dir.join("outputs");
        let jobs_dir = session_dir.join("jobs");
        std::fs::create_dir_all(&outputs_dir)?;
        std::fs::create_dir_all(&jobs_dir)?;
        std::fs::create_dir_all(session_dir.join("tmp"))?;
        let jobs = jobs::JobHandle::start(jobs_dir, workspace.clone())?;
        Ok(Self {
            workspace,
            session_dir,
            outputs_dir,
            manifests,
            live: HashMap::new(),
            jobs,
            prompt_cache: HashMap::new(),
            counter: 0,
        })
    }

    pub fn manifests(&self) -> &BTreeMap<String, Manifest> {
        &self.manifests
    }

    pub fn manifest(&self, tool: &str) -> Option<&Manifest> {
        self.manifests.get(tool)
    }

    pub fn workspace(&self) -> &Path {
        &self.workspace
    }

    pub fn session_dir(&self) -> &Path {
        &self.session_dir
    }

    pub fn help(&mut self, tool: &str, cancel: Option<&CancelToken>) -> Result<String, String> {
        if let Some(info) = self.prompt_cache.get(tool) {
            return Ok(format_prompt(info));
        }
        let manifest = self
            .manifests
            .get(tool)
            .ok_or_else(|| format!("Unknown code mode {tool}"))?
            .clone();
        let info = probe_prompt(&manifest, cancel).map_err(|error| format!("{error:#}"))?;
        let text = format_prompt(&info);
        self.prompt_cache.insert(tool.to_string(), info);
        Ok(text)
    }

    pub fn check_draft(
        &self,
        tool: &str,
        code: &str,
        cancel: Option<&CancelToken>,
    ) -> Result<Vec<Diagnostic>, String> {
        let manifest = self
            .manifests
            .get(tool)
            .ok_or_else(|| format!("Unknown code mode {tool}"))?;
        if !manifest.capabilities.diagnostics {
            return Ok(Vec::new());
        }
        if code.trim().is_empty() || code.len() > 32 * 1024 {
            return Ok(Vec::new());
        }
        check_draft(manifest, code, cancel).map_err(|error| format!("{error:#}"))
    }

    fn worker_env(&self) -> WorkerEnv {
        WorkerEnv {
            session_id: self
                .session_dir
                .file_name()
                .and_then(|name| name.to_str())
                .map(ToString::to_string),
            session_dir: Some(self.session_dir.clone()),
            workspace: Some(self.workspace.clone()),
            session_tmp: Some(self.session_dir.join("tmp")),
        }
    }

    pub fn execute(&mut self, tool: &str, args: &CellArgs, cancel: &CancelToken) -> CellOutcome {
        let start = Instant::now();
        let mut outcome = CellOutcome {
            tool: tool.to_string(),
            action: args.action,
            ..Default::default()
        };
        let Some(manifest) = self.manifests.get(tool).cloned() else {
            outcome.status = 1;
            outcome.output = format!("Unknown code mode {tool}");
            return outcome;
        };
        if args.action == CellAction::Help {
            match self.help(tool, Some(cancel)) {
                Ok(text) => {
                    outcome.status = 0;
                    outcome.output = text;
                }
                Err(error) => {
                    outcome.status = 1;
                    outcome.output = error;
                }
            }
            outcome.duration_ms = start.elapsed().as_millis() as u64;
            return outcome;
        }

        self.counter += 1;
        let output_path = self
            .outputs_dir
            .join(format!("c{:04}-{}.txt", self.counter, tool));
        outcome.output_path = output_path.clone();
        let table_path = if manifest.table_cache
            && manifest.capabilities.persistent
            && args.action == CellAction::Eval
        {
            Some(
                self.outputs_dir
                    .join(format!("c{:04}-{}.tables.ndjson", self.counter, tool)),
            )
        } else {
            None
        };
        let timeout = Duration::from_secs(args.timeout_s.unwrap_or(120));
        let disposable = !manifest.capabilities.persistent || args.action == CellAction::Inspect;

        let worker_env = self.worker_env();
        let result = if disposable {
            let mut worker = match WorkerProcess::spawn_with_env(&manifest, Some(&worker_env)) {
                Ok(worker) => worker,
                Err(error) => {
                    outcome.status = 1;
                    outcome.output = error.message().to_string();
                    outcome.duration_ms = start.elapsed().as_millis() as u64;
                    return outcome;
                }
            };
            let result = worker
                .initialize(&manifest, false, Some(cancel))
                .and_then(|_| {
                    worker.execute(
                        args,
                        &output_path,
                        table_path.as_deref(),
                        timeout,
                        &mut self.jobs,
                        cancel,
                    )
                });
            worker.kill();
            result
        } else {
            let manifest_for_spawn = manifest.clone();
            let worker = match self.live.entry(tool.to_string()) {
                std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    let mut worker =
                        match WorkerProcess::spawn_with_env(&manifest_for_spawn, Some(&worker_env))
                        {
                            Ok(worker) => worker,
                            Err(error) => {
                                outcome.status = 1;
                                outcome.output = error.message().to_string();
                                outcome.duration_ms = start.elapsed().as_millis() as u64;
                                return outcome;
                            }
                        };
                    if let Err(error) = worker.initialize(&manifest_for_spawn, false, Some(cancel))
                    {
                        outcome.status = 1;
                        outcome.output = error.message().to_string();
                        outcome.duration_ms = start.elapsed().as_millis() as u64;
                        return outcome;
                    }
                    entry.insert(worker)
                }
            };
            let result = worker.execute(
                args,
                &output_path,
                table_path.as_deref(),
                timeout,
                &mut self.jobs,
                cancel,
            );
            if result.is_err() {
                // A timeout, lost worker or fatal worker error discards the notebook.
                self.live.remove(tool);
            }
            result
        };

        match result {
            Ok(completed) => {
                outcome.status = completed.status;
                outcome.output = read_bounded(&output_path);
                outcome.depth = completed.depth;
                outcome.bindings = completed.bindings;
                outcome.table = completed.table;
            }
            Err(error) if error.is_cancelled() => {
                self.jobs.cancel_scope(JobLifetime::Turn);
                outcome.status = 130;
                outcome.output = "[cancelled]".to_string();
            }
            Err(error) => {
                outcome.status = 1;
                outcome.output = format!("[worker error] {}", error.message());
            }
        }
        outcome.duration_ms = start.elapsed().as_millis() as u64;
        outcome
    }

    /// Cancel turn-scoped managed jobs at turn end; session jobs stay suspended.
    pub fn finish_turn(&mut self) {
        self.jobs.cancel_scope(JobLifetime::Turn);
    }

    /// Stop workers and all jobs completely (session close).
    pub fn shutdown(&mut self) {
        self.jobs.shutdown();
        self.live.clear();
    }

    /// Wire-only `<jobs>` digest built from `$SESSION/jobs/` state and events.
    pub fn jobs_digest(&self) -> jobs::JobsDigest {
        jobs::build_digest(&self.session_dir)
    }

    /// Advance the jobs digest cursor after a successful model request.
    pub fn ack_jobs_digest(&self, seq: u64) {
        jobs::ack_digest(&self.session_dir, seq);
    }

    /// Cloneable job control channel for frontends (survives turn handoff).
    pub fn jobs_control(&self) -> jobs::JobControl {
        self.jobs.control()
    }
}

fn format_prompt(info: &PromptInfo) -> String {
    if info.jobs.trim().is_empty() {
        info.instructions.trim().to_string()
    } else {
        format!("{}\n\n{}", info.instructions.trim(), info.jobs.trim())
    }
}

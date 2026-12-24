use crate::model::{
    ModelCatalog, ModelProbe, OAuthState, ReviewState, RevisionSignal, SessionData, ShellState,
    State, UiSuggestion, snapshot_json,
};
use crate::run::{ActiveRun, RunJob, run_blocking, spawn_run};
use crate::sync::{
    apply_project, apply_session_windows, host_metadata, lock_run, lock_state, open_session,
    open_workspace_session, project_for, read_session, refresh_capabilities, refresh_metadata,
    refresh_projects, resolve_image_path, spawn_connection_models, spawn_models,
    spawn_models_probe, spawn_oauth, spawn_shell, spawn_suggestion,
};
use dot_code_host::{
    ApprovalOutcome, ApprovalPolicy, ApprovalResolution, CancelToken, Connection, ConnectionDraft,
    GitAction, Host, HostError, ImageSummary, PermissionEffect, ProjectScript, ProviderKind,
    QuestionAnswer, QuestionOutcome, QuestionResponse, ReviewStatus, SteerInput,
    clamp_reasoning_effort, normalize_reasoning_effort, workspace_files,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub(crate) struct Core {
    pub(crate) host: Result<Host, String>,
    pub(crate) state: Arc<Mutex<State>>,
    pub(crate) active_run: Arc<Mutex<BTreeMap<String, ActiveRun>>>,
    pub(crate) next_run: u64,
    pub(crate) oauth_base: Option<String>,
    pub(crate) request_client: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct QuestionResponseInput {
    request_id: String,
    outcome: String,
    #[serde(default)]
    answers: Vec<QuestionAnswerInput>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct QuestionAnswerInput {
    question_id: String,
    #[serde(default)]
    selected: Vec<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    boolean: Option<bool>,
    #[serde(default)]
    other: Option<String>,
    #[serde(default)]
    skipped: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConnectionConfigInput {
    provider: String,
    #[serde(default)]
    api_base: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    api_key_env: Option<String>,
    #[serde(default)]
    oauth: Option<String>,
    #[serde(default)]
    reasoning_effort: Option<String>,
    #[serde(default)]
    max_output_tokens: Option<u32>,
    #[serde(default)]
    request_timeout_s: Option<u64>,
    #[serde(default)]
    stream_timeout_s: Option<u64>,
    #[serde(default)]
    stream_idle_timeout_ms: Option<u64>,
    #[serde(default)]
    context_window: Option<u64>,
    #[serde(default)]
    request_max_retries: Option<u32>,
    #[serde(default)]
    stream_max_retries: Option<u32>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default)]
    request_extra: Option<Value>,
    #[serde(default)]
    models: Vec<String>,
    #[serde(default)]
    image_max_bytes: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelDraftInput {
    #[serde(default)]
    connection: Option<String>,
    provider: String,
    #[serde(default)]
    api_base: String,
    #[serde(default)]
    api_key_env: Option<String>,
    #[serde(default)]
    api_key: Option<String>,
    #[serde(default)]
    oauth: Option<String>,
    #[serde(default)]
    max_output_tokens: Option<u32>,
    #[serde(default)]
    request_timeout_s: Option<u64>,
    #[serde(default)]
    stream_timeout_s: Option<u64>,
    #[serde(default)]
    stream_idle_timeout_ms: Option<u64>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default)]
    request_extra: Option<Value>,
}

impl Core {
    pub(crate) fn with_host(host: Result<Host, String>) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .signal = Some(Arc::new(RevisionSignal::default()));
        Self {
            host,
            state,
            active_run: Arc::new(Mutex::new(BTreeMap::new())),
            next_run: 0,
            oauth_base: None,
            request_client: None,
        }
    }

    pub fn refresh(&mut self) -> String {
        let result = match &self.host {
            Ok(host) => self.load(host),
            Err(error) => Err(error.clone()),
        };
        let mut state = lock_state(&self.state);
        if let Err(error) = result {
            state.error = Some(error);
        } else {
            state.error = None;
        }
        state.loading_sessions.clear();
        state.bump();
        snapshot_json(&state)
    }

    pub fn set_query(&mut self, query: String) -> bool {
        let mut state = lock_state(&self.state);
        state.query = query;
        state.bump();
        true
    }

    pub fn cancel(&mut self) -> bool {
        self.cancel_matching(None)
    }

    pub fn cancel_session(&mut self, session_id: String) -> bool {
        let matches = {
            let state = lock_state(&self.state);
            state.running.contains(&session_id)
                || state
                    .shell
                    .as_ref()
                    .is_some_and(|shell| shell.session_id == session_id)
        };
        if !matches {
            return false;
        }
        self.cancel_matching(Some(&session_id))
    }

    fn cancel_matching(&mut self, target: Option<&str>) -> bool {
        let (running, shell) = {
            let state = lock_state(&self.state);
            (
                state
                    .running
                    .iter()
                    .filter(|id| target.is_none_or(|target| target == id.as_str()))
                    .cloned()
                    .collect::<Vec<_>>(),
                state
                    .shell
                    .as_ref()
                    .filter(|shell| target.is_none_or(|target| target == shell.session_id))
                    .map(|shell| (shell.session_id.clone(), shell.cancel.clone())),
            )
        };
        let mut cancelled = false;
        let mut cancelled_sessions = Vec::new();
        if !running.is_empty() {
            let run = lock_run(&self.active_run);
            for session_id in &running {
                if let Some(active) = run.get(session_id) {
                    active.cancel.cancel();
                    if let Ok(mut queue) = active.steer.lock() {
                        queue.clear();
                    }
                    cancelled = true;
                    cancelled_sessions.push(session_id.clone());
                }
            }
        }
        if let Some((_, token)) = shell {
            token.cancel();
            cancelled = true;
        }
        if !cancelled {
            return false;
        }
        let mut state = lock_state(&self.state);
        for session_id in cancelled_sessions {
            if state.running.contains(&session_id) {
                state.cancelling.insert(session_id);
            }
        }
        state.bump();
        true
    }

    pub fn rename_session(&mut self, id: String, title: String) -> bool {
        let title = title.trim().to_string();
        if title.is_empty() || lock_state(&self.state).running.contains(&id) {
            return false;
        }
        let result = match &self.host {
            Ok(host) => host
                .rename_session(&id, &title)
                .map_err(|error| error.to_string()),
            Err(error) => Err(error.clone()),
        };
        let mut state = lock_state(&self.state);
        match result {
            Ok(meta) => {
                if let Some(existing) = state
                    .sessions
                    .iter_mut()
                    .find(|existing| existing.id == meta.id)
                {
                    *existing = meta;
                } else {
                    state.sessions.insert(0, meta);
                }
                state.error = None;
                state.bump();
                true
            }
            Err(error) => {
                state.error = Some(error);
                state.bump();
                false
            }
        }
    }

    pub fn delete_session(&mut self, id: String) -> bool {
        if lock_state(&self.state).running.contains(&id) {
            return false;
        }
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => {
                let mut state = lock_state(&self.state);
                state.error = Some(error.clone());
                state.bump();
                return false;
            }
        };
        if let Err(error) = host.remove_session(&id) {
            let mut state = lock_state(&self.state);
            state.error = Some(error.to_string());
            state.bump();
            return false;
        }
        let next = {
            let mut state = lock_state(&self.state);
            state.sessions.retain(|meta| meta.id != id);
            state.cache.remove(&id);
            if state.active.as_deref() == Some(id.as_str()) {
                state.active = None;
                let project = state.current_project.clone();
                state
                    .sessions
                    .iter()
                    .find(|meta| meta.cwd == project && !meta.archived)
                    .or_else(|| state.sessions.iter().find(|meta| !meta.archived))
                    .cloned()
            } else {
                None
            }
        };
        let loaded = next.as_ref().map(|meta| read_session(&host, &meta.id));
        let mut state = lock_state(&self.state);
        match loaded {
            Some(Ok((meta, data))) => {
                let no_project = meta.no_project || host.is_workspace_dir(Path::new(&meta.cwd));
                state.active = Some(meta.id.clone());
                state.current_project = if no_project {
                    String::new()
                } else {
                    meta.cwd.clone()
                };
                state.cwd = meta.cwd.clone();
                if no_project {
                    state.project_root.clear();
                    state.trusted = false;
                }
                state.cache.insert(meta.id.clone(), data);
                state.error = None;
            }
            Some(Err(error)) => {
                state.error = Some(error);
            }
            None => {
                state.error = None;
            }
        }
        if let Ok(host) = &self.host {
            refresh_capabilities(host, &mut state);
        }
        state.bump();
        true
    }

    pub fn load_output(&self, path: String, offset: u64, limit: u32) -> String {
        let result = match &self.host {
            Ok(host) => host.read_output(Path::new(&path), offset, limit as usize),
            Err(error) => Err(HostError::message(error.clone())),
        };
        match result {
            Ok(chunk) => serde_json::json!({
                "ok": true,
                "text": chunk.text,
                "nextOffset": chunk.next_offset,
                "eof": chunk.eof,
                "size": chunk.size,
            })
            .to_string(),
            Err(error) => serde_json::json!({
                "ok": false,
                "error": error.to_string(),
            })
            .to_string(),
        }
    }

    pub fn open_output(&self, path: String) -> bool {
        self.host
            .as_ref()
            .is_ok_and(|host| host.open_output(Path::new(&path)).is_ok())
    }

    pub fn load_patch(&self, session_id: String, step: u32, offset: u64, limit: u32) -> String {
        let result = match &self.host {
            Ok(host) => host.read_patch(&session_id, step, offset, limit as usize),
            Err(error) => Err(HostError::message(error.clone())),
        };
        match result {
            Ok(chunk) => json!({
                "ok": true,
                "text": chunk.text,
                "nextOffset": chunk.next_offset,
                "eof": chunk.eof,
                "size": chunk.size,
            })
            .to_string(),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn open_patch(&self, session_id: String, step: u32) -> bool {
        self.host
            .as_ref()
            .is_ok_and(|host| host.open_patch(&session_id, step).is_ok())
    }

    pub fn load_context(&self, session_id: String, offset: u64, limit: u32) -> String {
        let result = match &self.host {
            Ok(host) => host.read_context(&session_id, offset, limit as usize),
            Err(error) => Err(HostError::message(error.clone())),
        };
        match result {
            Ok(chunk) => json!({
                "ok": true,
                "path": chunk.path,
                "text": chunk.text,
                "nextOffset": chunk.next_offset,
                "eof": chunk.eof,
                "size": chunk.size,
            })
            .to_string(),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn resolve_approval(
        &mut self,
        session_id: String,
        request_id: String,
        option_id: String,
        note: Option<String>,
    ) -> String {
        let action = {
            let state = lock_state(&self.state);
            state
                .cache
                .get(&session_id)
                .and_then(|data| {
                    data.approvals.iter().find(|approval| {
                        approval.request.id == request_id && approval.resolution.is_none()
                    })
                })
                .and_then(|approval| {
                    approval
                        .request
                        .options
                        .iter()
                        .find(|option| option.id == option_id)
                })
                .map(|option| option.action.clone())
        };
        let Some(action) = action else {
            return error_json("approval request or option is no longer available");
        };
        let outcome = match action.as_str() {
            "allow_once" => ApprovalOutcome::AllowedOnce,
            "allow_session" => ApprovalOutcome::AllowedSession,
            "allow_always" => ApprovalOutcome::AllowedAlways,
            "deny" => ApprovalOutcome::Denied,
            other => return error_json(format!("unsupported approval action: {other}")),
        };
        let resolution = ApprovalResolution {
            request_id,
            outcome,
            option_id: Some(option_id),
            note: note.filter(|note| !note.trim().is_empty()),
        };
        let host = match &self.host {
            Ok(host) => host,
            Err(error) => return error_json(error.clone()),
        };
        match host.resolve_approval(&session_id, resolution) {
            Ok(_) => json!({"ok": true}).to_string(),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn resolve_question(&mut self, session_id: String, response_json: String) -> String {
        let input: QuestionResponseInput = match serde_json::from_str(&response_json) {
            Ok(input) => input,
            Err(error) => return error_json(format!("invalid question response: {error}")),
        };
        let outcome = match input.outcome.as_str() {
            "answered" => QuestionOutcome::Answered,
            "skipped" => QuestionOutcome::Skipped,
            "cancelled" => QuestionOutcome::Cancelled,
            other => return error_json(format!("unsupported question outcome: {other}")),
        };
        let response = QuestionResponse {
            request_id: input.request_id,
            outcome,
            answers: input
                .answers
                .into_iter()
                .map(|answer| QuestionAnswer {
                    question_id: answer.question_id,
                    selected: answer.selected,
                    text: answer.text,
                    boolean: answer.boolean,
                    other: answer.other,
                    skipped: answer.skipped,
                })
                .collect(),
        };
        let host = match &self.host {
            Ok(host) => host,
            Err(error) => return error_json(error.clone()),
        };
        match host.resolve_question(&session_id, response) {
            Ok(_) => json!({"ok": true}).to_string(),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn preview_revert(&self, session_id: String, step: u32) -> String {
        let host = match &self.host {
            Ok(host) => host,
            Err(error) => return error_json(error.clone()),
        };
        match host.preview_revert(&session_id, step) {
            Ok(preview) => json!({"ok": true, "preview": preview}).to_string(),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn revert_step(&mut self, session_id: String, step: u32) -> String {
        let host = match &self.host {
            Ok(host) => host,
            Err(error) => return error_json(error.clone()),
        };
        match host.revert_step(&session_id, step) {
            Ok(()) => {
                self.refresh();
                json!({"ok": true}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn preview_rewind_to_checkpoint(
        &self,
        session_id: String,
        checkpoint_id: String,
    ) -> String {
        let host = match &self.host {
            Ok(host) => host,
            Err(error) => return error_json(error.clone()),
        };
        match host.preview_rewind_to_checkpoint(&session_id, &checkpoint_id) {
            Ok(preview) => json!({"ok": true, "preview": preview}).to_string(),
            Err(error) => host_error_json(error),
        }
    }

    pub fn rewind_to_checkpoint(
        &mut self,
        session_id: String,
        checkpoint_id: String,
        overwrite_confirmed: bool,
    ) -> String {
        let host = match &self.host {
            Ok(host) => host,
            Err(error) => return error_json(error.clone()),
        };
        match host.rewind_to_checkpoint(&session_id, &checkpoint_id, overwrite_confirmed) {
            Ok(result) => {
                self.refresh();
                json!({"ok": true, "result": result}).to_string()
            }
            Err(error) => host_error_json(error),
        }
    }

    pub fn rewind_to_turn(
        &mut self,
        session_id: String,
        turn: u32,
        overwrite_confirmed: bool,
    ) -> String {
        let host = match &self.host {
            Ok(host) => host,
            Err(error) => return error_json(error.clone()),
        };
        match host.rewind_to_turn(&session_id, turn, overwrite_confirmed) {
            Ok(result) => {
                self.refresh();
                json!({"ok": true, "result": result}).to_string()
            }
            Err(error) => host_error_json(error),
        }
    }

    pub fn set_approval_policy(&mut self, policy: String) -> String {
        let parsed: ApprovalPolicy = match policy.parse() {
            Ok(policy) => policy,
            Err(error) => return error_json(error),
        };
        let host = match &self.host {
            Ok(host) => host,
            Err(error) => return error_json(error.clone()),
        };
        if let Err(error) = host.set_approval_policy(parsed) {
            return error_json(error.to_string());
        }
        let mut state = lock_state(&self.state);
        state.approval_policy = parsed;
        state.bump();
        json!({
            "ok": true,
            "message": format!("Approval policy set to {}.", parsed.as_str())
        })
        .to_string()
    }

    pub fn git_action(&mut self, cwd: String, action: String) -> String {
        let cwd = match self.resolved_cwd(&cwd) {
            Ok(cwd) => cwd,
            Err(error) => return error_json(error),
        };
        let action: GitAction = match action.parse() {
            Ok(action) => action,
            Err(error) => return error_json(error),
        };
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.git_action(&cwd, action) {
            Ok(message) => {
                self.reload_capabilities();
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn git_files(&mut self, cwd: String) -> String {
        let cwd = match self.resolved_cwd(&cwd) {
            Ok(cwd) => cwd,
            Err(error) => return error_json(error),
        };
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.git_files(&cwd) {
            Ok(files) => json!({"ok": true, "files": files}).to_string(),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn git_diff(&mut self, cwd: String, path: String, staged: bool) -> String {
        let cwd = match self.resolved_cwd(&cwd) {
            Ok(cwd) => cwd,
            Err(error) => return error_json(error),
        };
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.git_diff(&cwd, &path, staged) {
            Ok(diff) => json!({"ok": true, "patch": diff.patch, "cut": diff.cut}).to_string(),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn stage_paths(&mut self, cwd: String, paths: Vec<String>) -> String {
        let cwd = match self.resolved_cwd(&cwd) {
            Ok(cwd) => cwd,
            Err(error) => return error_json(error),
        };
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.stage_paths(&cwd, &paths) {
            Ok(message) => {
                self.reload_capabilities();
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn discard_paths(&mut self, cwd: String, paths: Vec<String>, confirmed: bool) -> String {
        if !confirmed {
            return json!({
                "ok": false,
                "code": "confirm_required",
                "error": "Discarding changes needs confirmation."
            })
            .to_string();
        }
        let cwd = match self.resolved_cwd(&cwd) {
            Ok(cwd) => cwd,
            Err(error) => return error_json(error),
        };
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.discard_paths(&cwd, &paths, confirmed) {
            Ok(message) => {
                self.reload_capabilities();
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn git_log(&mut self, cwd: String, limit: u32) -> String {
        let cwd = match self.resolved_cwd(&cwd) {
            Ok(cwd) => cwd,
            Err(error) => return error_json(error),
        };
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.git_log(&cwd, limit) {
            Ok(entries) => json!({"ok": true, "entries": entries}).to_string(),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn git_commit(&mut self, cwd: String, revision: String, offset: u64, limit: u32) -> String {
        let cwd = match self.resolved_cwd(&cwd) {
            Ok(cwd) => cwd,
            Err(error) => return error_json(error),
        };
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.git_show(&cwd, &revision, offset, limit as usize) {
            Ok(detail) => ok_json(detail),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn create_pr(&mut self, cwd: String, title: String, body: String) -> String {
        let cwd = match self.resolved_cwd(&cwd) {
            Ok(cwd) => cwd,
            Err(error) => return error_json(error),
        };
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.create_pr(&cwd, &title, &body) {
            Ok(result) => {
                self.reload_capabilities();
                ok_json(result)
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn git_branches(&mut self, cwd: String) -> String {
        let cwd = match self.resolved_cwd(&cwd) {
            Ok(cwd) => cwd,
            Err(error) => return error_json(error),
        };
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.git_branches(&cwd) {
            Ok(branches) => json!({"ok": true, "branches": branches}).to_string(),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn git_branch_action(&mut self, cwd: String, action: String, branch: String) -> String {
        let cwd = match self.resolved_cwd(&cwd) {
            Ok(cwd) => cwd,
            Err(error) => return error_json(error),
        };
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.git_branch_action(&cwd, &action, &branch) {
            Ok(message) => {
                self.reload_capabilities();
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn git_remotes(&mut self, cwd: String) -> String {
        let cwd = match self.resolved_cwd(&cwd) {
            Ok(cwd) => cwd,
            Err(error) => return error_json(error),
        };
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.git_remotes(&cwd) {
            Ok(remotes) => json!({"ok": true, "remotes": remotes}).to_string(),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn git_remote_action(
        &mut self,
        cwd: String,
        action: String,
        name: String,
        url: Option<String>,
    ) -> String {
        let cwd = match self.resolved_cwd(&cwd) {
            Ok(cwd) => cwd,
            Err(error) => return error_json(error),
        };
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.git_remote_action(&cwd, &action, &name, url.as_deref()) {
            Ok(message) => {
                self.reload_capabilities();
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn commit(&mut self, cwd: String, message: String) -> String {
        let cwd = match self.resolved_cwd(&cwd) {
            Ok(cwd) => cwd,
            Err(error) => return error_json(error),
        };
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.commit(&cwd, &message) {
            Ok(commit) => {
                self.reload_capabilities();
                json!({
                    "ok": true,
                    "message": format!("Committed {}: {}", commit.short_hash, commit.subject),
                    "commit": commit,
                })
                .to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn unstage(&mut self, cwd: String, paths: Vec<String>) -> String {
        let cwd = match self.resolved_cwd(&cwd) {
            Ok(cwd) => cwd,
            Err(error) => return error_json(error),
        };
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.unstage(&cwd, &paths) {
            Ok(message) => {
                self.reload_capabilities();
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn undo_commit(&mut self, cwd: String) -> String {
        let cwd = match self.resolved_cwd(&cwd) {
            Ok(cwd) => cwd,
            Err(error) => return error_json(error),
        };
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.undo_last_commit(&cwd) {
            Ok(message) => {
                self.reload_capabilities();
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn create_worktree(&mut self, cwd: String, branch: String, path: Option<String>) -> String {
        let cwd = match self.resolved_cwd(&cwd) {
            Ok(cwd) => cwd,
            Err(error) => return error_json(error),
        };
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        let target = path.and_then(|path| {
            let path = path.trim();
            (!path.is_empty()).then(|| PathBuf::from(path))
        });
        match host.create_worktree(&cwd, &branch, target.as_deref()) {
            Ok(worktree) => {
                let _ = host.remember_dir(Path::new(&worktree.path));
                if let Ok(host) = &self.host {
                    let mut state = lock_state(&self.state);
                    refresh_projects(host, &mut state);
                    refresh_capabilities(host, &mut state);
                    state.bump();
                }
                json!({
                    "ok": true,
                    "message": format!("Created worktree at {}", worktree.path),
                    "worktree": worktree,
                })
                .to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn merge_worktree(&mut self, cwd: String, worktree_path: String) -> String {
        let cwd = match self.resolved_cwd(&cwd) {
            Ok(cwd) => cwd,
            Err(error) => return error_json(error),
        };
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.merge_worktree(&cwd, Path::new(&worktree_path)) {
            Ok(message) => {
                self.reload_capabilities();
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn remove_worktree(&mut self, cwd: String, worktree_path: String) -> String {
        let cwd = match self.resolved_cwd(&cwd) {
            Ok(cwd) => cwd,
            Err(error) => return error_json(error),
        };
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.remove_worktree(&cwd, Path::new(&worktree_path)) {
            Ok(message) => {
                self.reload_capabilities();
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn load_review(&mut self, cwd: String) -> bool {
        let cwd_text = match self.resolved_cwd(&cwd) {
            Ok(cwd) => cwd.canonicalize().unwrap_or(cwd).display().to_string(),
            Err(error) => {
                let mut state = lock_state(&self.state);
                state.review = ReviewState {
                    status: ReviewStatus {
                        reason: Some(error),
                        ..ReviewStatus::default()
                    },
                    ..ReviewState::default()
                };
                state.bump();
                return false;
            }
        };
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => {
                let mut state = lock_state(&self.state);
                state.review = ReviewState {
                    cwd: cwd_text,
                    status: ReviewStatus {
                        reason: Some(error),
                        ..ReviewStatus::default()
                    },
                    ..ReviewState::default()
                };
                state.bump();
                return false;
            }
        };
        {
            let mut state = lock_state(&self.state);
            state.review = ReviewState {
                loading: true,
                cwd: cwd_text.clone(),
                status: ReviewStatus {
                    reason: Some("Loading PR status...".to_string()),
                    ..ReviewStatus::default()
                },
                error: None,
            };
            state.bump();
        }
        let state = Arc::clone(&self.state);
        run_blocking(move || {
            let status = host.review_status(Path::new(&cwd_text));
            let mut state = lock_state(&state);
            if state.review.cwd != cwd_text {
                return;
            }
            state.review = ReviewState {
                loading: false,
                cwd: cwd_text,
                status,
                error: None,
            };
            state.bump();
        });
        true
    }

    pub fn set_tool_permission(&mut self, tool: String, effect: String) -> String {
        let parsed: PermissionEffect = match effect.parse() {
            Ok(effect) => effect,
            Err(error) => return error_json(error),
        };
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.set_tool_permission(&tool, parsed) {
            Ok(()) => {
                self.refresh();
                json!({
                    "ok": true,
                    "message": format!("Permission for {tool} set to {}.", parsed.as_str()),
                })
                .to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn mark_message_read(&mut self, session_id: String) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.mark_session_read(&session_id) {
            Ok(()) => {
                self.reload_capabilities();
                json!({"ok": true}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn recover_from_backup(&mut self) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.recover_from_backup() {
            Ok(message) => {
                self.refresh();
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn reset_config(&mut self) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.reset_config() {
            Ok(message) => {
                self.refresh();
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn export_diagnostics(&mut self) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.export_diagnostics() {
            Ok(path) => json!({"ok": true, "path": path, "message": format!("Exported diagnostics to {path}")}).to_string(),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn open_data_dir(&mut self) -> bool {
        self.host_or_error()
            .is_ok_and(|host| host.open_data_dir().is_ok())
    }

    pub fn set_highlights_hidden(&mut self, version: String, hidden: bool) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.set_highlights_hidden(&version, hidden) {
            Ok(()) => {
                self.refresh();
                json!({"ok": true}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn select(&mut self, id: String) -> bool {
        let already_live = {
            let state = lock_state(&self.state);
            state.running.contains(&id)
                && state.cache.contains_key(&id)
                && state.sessions.iter().any(|meta| meta.id == id)
        };
        if already_live {
            let (cwd, meta_no_project) = {
                let state = lock_state(&self.state);
                state
                    .sessions
                    .iter()
                    .find(|meta| meta.id == id)
                    .map(|meta| (meta.cwd.clone(), meta.no_project))
                    .unwrap_or_default()
            };
            let no_project = meta_no_project
                || self
                    .host
                    .as_ref()
                    .is_ok_and(|host| host.is_workspace_dir(Path::new(&cwd)));
            let project = project_for(&self.host, &cwd);
            let mut state = lock_state(&self.state);
            state.active = Some(id.clone());
            state.current_project = if no_project {
                String::new()
            } else {
                cwd.clone()
            };
            state.cwd = cwd;
            state.loading_sessions.remove(&id);
            state.initialized = true;
            if no_project {
                state.project_root.clear();
                state.trusted = false;
            } else if let Some(project) = project {
                state
                    .project_meta
                    .insert(project.cwd.clone(), project.clone());
                apply_project(&mut state, project);
            }
            if let Ok(host) = &self.host {
                refresh_capabilities(host, &mut state);
            }
            state.bump();
            drop(state);
            if let Ok(host) = &self.host {
                let _ = host.mark_session_read(&id);
            }
            self.reload_capabilities();
            return true;
        }
        let result = match &self.host {
            Ok(host) => read_session(host, &id),
            Err(error) => Err(error.clone()),
        };
        let project = result
            .as_ref()
            .ok()
            .and_then(|(meta, _)| project_for(&self.host, &meta.cwd));
        let mut state = lock_state(&self.state);
        let selected = match result {
            Ok((meta, data)) => {
                let no_project = meta.no_project
                    || self
                        .host
                        .as_ref()
                        .is_ok_and(|host| host.is_workspace_dir(Path::new(&meta.cwd)));
                state.active = Some(meta.id.clone());
                state.current_project = if no_project {
                    String::new()
                } else {
                    meta.cwd.clone()
                };
                state.cwd = meta.cwd.clone();
                state.initialized = true;
                state.cache.insert(meta.id.clone(), data);
                if let Some(existing) = state
                    .sessions
                    .iter_mut()
                    .find(|existing| existing.id == meta.id)
                {
                    *existing = meta;
                } else {
                    state.sessions.insert(0, meta);
                }
                if no_project {
                    state.project_root.clear();
                    state.trusted = false;
                } else if let Some(project) = project {
                    state
                        .project_meta
                        .insert(project.cwd.clone(), project.clone());
                    apply_project(&mut state, project);
                }
                if let Ok(host) = &self.host {
                    refresh_capabilities(host, &mut state);
                }
                state.error = None;
                state.loading_sessions.remove(&id);
                state.bump();
                true
            }
            Err(error) => {
                state.error = Some(error);
                state.bump();
                false
            }
        };
        drop(state);
        if selected {
            if let Ok(host) = &self.host {
                let _ = host.mark_session_read(&id);
            }
            self.reload_capabilities();
        }
        selected
    }

    pub fn set_all_sessions(&mut self, enabled: bool) -> bool {
        let mut state = lock_state(&self.state);
        state.all_sessions = enabled;
        state.bump();
        true
    }

    pub fn set_archived_view(&mut self, enabled: bool) -> bool {
        let mut state = lock_state(&self.state);
        state.archived_view = enabled;
        state.bump();
        true
    }

    pub fn new_chat(&mut self, cwd: String) -> bool {
        let cwd = cwd.trim();
        let host = match &self.host {
            Ok(host) => host,
            Err(_) => return false,
        };
        let (default_connection, default_model, profiles) = host_metadata(host);
        if cwd.is_empty() {
            let mut state = lock_state(&self.state);
            state.current_project.clear();
            state.active = None;
            state.archived_view = false;
            state.initialized = true;
            state.cwd.clear();
            state.project_root.clear();
            state.trusted = false;
            state.default_connection = default_connection;
            state.default_model = default_model;
            state.profiles = profiles;
            refresh_projects(host, &mut state);
            refresh_capabilities(host, &mut state);
            state.error = None;
            state.bump();
            return true;
        }
        let project = match host.remember_dir(Path::new(cwd)) {
            Ok(project) if project.exists => project,
            _ => return false,
        };
        let mut state = lock_state(&self.state);
        state.current_project = project.cwd.clone();
        state.active = None;
        state.archived_view = false;
        state.initialized = true;
        state.cwd = project.cwd.clone();
        state.project_root = project.root.clone();
        state.trusted = project.trusted;
        state.default_connection = default_connection;
        state.default_model = default_model;
        state.profiles = profiles;
        state.project_meta.insert(project.cwd.clone(), project);
        refresh_projects(host, &mut state);
        refresh_capabilities(host, &mut state);
        state.error = None;
        state.bump();
        true
    }

    pub fn add_project(&mut self, path: String) -> String {
        let path = path.trim();
        if path.is_empty() {
            return error_json("project directory is required");
        }
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => return error_json(error.clone()),
        };
        let project = match host.remember_dir(Path::new(path)) {
            Ok(project) => project,
            Err(error) => return error_json(error.to_string()),
        };
        let (active_in_project, next_active) = {
            let state = lock_state(&self.state);
            let active_in_project = state.active.as_deref().is_some_and(|id| {
                state
                    .sessions
                    .iter()
                    .any(|meta| meta.id == id && meta.cwd == project.cwd)
            });
            let next_active = if active_in_project {
                state.active.clone()
            } else {
                state
                    .sessions
                    .iter()
                    .find(|meta| meta.cwd == project.cwd && !meta.archived)
                    .map(|meta| meta.id.clone())
            };
            (active_in_project, next_active)
        };
        let loaded = if active_in_project {
            None
        } else {
            next_active.as_deref().map(|id| read_session(&host, id))
        };
        let (default_connection, default_model, profiles) = host_metadata(&host);
        let mut state = lock_state(&self.state);
        state.current_project = project.cwd.clone();
        state.archived_view = false;
        state.initialized = true;
        state.default_connection = default_connection;
        state.default_model = default_model;
        state.profiles = profiles;
        state
            .project_meta
            .insert(project.cwd.clone(), project.clone());
        refresh_projects(&host, &mut state);
        if !active_in_project {
            match loaded {
                Some(Ok((meta, data))) => {
                    state.active = Some(meta.id.clone());
                    state.cache.insert(meta.id.clone(), data);
                }
                Some(Err(error)) => {
                    state.active = None;
                    state.error = Some(error);
                }
                None => {
                    state.active = None;
                }
            }
        }
        state.cwd = project.cwd.clone();
        state.project_root = project.root.clone();
        state.trusted = project.trusted;
        refresh_capabilities(&host, &mut state);
        state.bump();
        json!({"ok": true, "cwd": project.cwd}).to_string()
    }

    pub fn select_project(&mut self, path: String) -> String {
        let path = path.trim();
        if path.is_empty() {
            return error_json("project directory is required");
        }
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => return error_json(error.clone()),
        };
        let project = match host.inspect_project(Path::new(path)) {
            Ok(project) if project.exists => project,
            Ok(project) => {
                return error_json(format!("working directory not found: {}", project.cwd));
            }
            Err(error) => return error_json(error.to_string()),
        };
        let (active_in_project, next_active) = {
            let state = lock_state(&self.state);
            let active_in_project = state.active.as_deref().is_some_and(|id| {
                state
                    .sessions
                    .iter()
                    .any(|meta| meta.id == id && meta.cwd == project.cwd)
            });
            let next_active = if active_in_project {
                None
            } else {
                state
                    .sessions
                    .iter()
                    .find(|meta| meta.cwd == project.cwd && meta.archived == state.archived_view)
                    .map(|meta| meta.id.clone())
            };
            (active_in_project, next_active)
        };
        let loaded = next_active.as_deref().map(|id| read_session(&host, id));
        let (default_connection, default_model, profiles) = host_metadata(&host);
        let mut state = lock_state(&self.state);
        state.current_project = project.cwd.clone();
        state.all_sessions = false;
        state.initialized = true;
        state.default_connection = default_connection;
        state.default_model = default_model;
        state.profiles = profiles;
        state
            .project_meta
            .insert(project.cwd.clone(), project.clone());
        refresh_projects(&host, &mut state);
        if !active_in_project {
            match loaded {
                Some(Ok((meta, data))) => {
                    state.active = Some(meta.id.clone());
                    state.cache.insert(meta.id.clone(), data);
                    state.error = None;
                }
                Some(Err(error)) => {
                    state.active = None;
                    state.error = Some(error);
                }
                None => {
                    state.active = None;
                    state.error = None;
                }
            }
        }
        apply_project(&mut state, project);
        refresh_capabilities(&host, &mut state);
        let branch = state
            .project_meta
            .get(&state.current_project)
            .and_then(|info| info.branch.clone())
            .unwrap_or_default();
        state.bump();
        json!({"ok": true, "cwd": state.current_project, "branch": branch}).to_string()
    }

    pub fn forget_project(&mut self, path: String) -> String {
        let path = path.trim();
        if path.is_empty() {
            return error_json("project directory is required");
        }
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => return error_json(error.clone()),
        };
        if let Err(error) = host.forget_dir(Path::new(path)) {
            return error_json(error.to_string());
        }
        let project = host.inspect_project(Path::new(path)).ok();
        let key = project
            .as_ref()
            .filter(|project| project.exists)
            .map(|project| project.cwd.clone())
            .unwrap_or_else(|| path.to_string());
        let recents = host.recent_dirs().unwrap_or_default();
        let (default_connection, default_model, profiles) = host_metadata(&host);
        let missing = project.as_ref().is_none_or(|project| !project.exists);
        let mut state = lock_state(&self.state);
        let has_sessions = state.sessions.iter().any(|session| session.cwd == key);
        if state.current_project == key && (!has_sessions || missing) {
            let active_cwd = state.active.as_deref().and_then(|id| {
                state
                    .sessions
                    .iter()
                    .find(|session| session.id == id && !session.no_project)
                    .map(|session| session.cwd.clone())
            });
            let replacement = active_cwd
                .filter(|cwd| {
                    !cwd.is_empty() && cwd != &key && !host.is_workspace_dir(Path::new(cwd))
                })
                .or_else(|| recents.iter().find(|dir| !dir.is_empty()).cloned())
                .or_else(|| {
                    state
                        .sessions
                        .iter()
                        .find(|session| {
                            !session.archived
                                && !session.no_project
                                && !host.is_workspace_dir(Path::new(&session.cwd))
                                && session.cwd != key
                        })
                        .map(|session| session.cwd.clone())
                })
                .or_else(|| {
                    state
                        .sessions
                        .iter()
                        .find(|session| {
                            !session.no_project
                                && !host.is_workspace_dir(Path::new(&session.cwd))
                                && session.cwd != key
                        })
                        .map(|session| session.cwd.clone())
                })
                .unwrap_or_default();
            state.current_project = replacement;
        }
        state.default_connection = default_connection;
        state.default_model = default_model;
        state.profiles = profiles;
        refresh_projects(&host, &mut state);
        if let Some(info) = state.project_meta.get(&state.current_project).cloned() {
            apply_project(&mut state, info);
        } else if state.current_project.is_empty() {
            let active_workspace = state
                .active
                .as_deref()
                .and_then(|id| state.sessions.iter().find(|meta| meta.id == id))
                .filter(|meta| meta.no_project)
                .map(|meta| meta.cwd.clone());
            match active_workspace {
                Some(cwd) => {
                    state.cwd = cwd;
                    state.project_root.clear();
                    state.trusted = false;
                }
                None => {
                    state.cwd.clear();
                    state.project_root.clear();
                    state.trusted = false;
                    state.active = None;
                }
            }
        }
        refresh_capabilities(&host, &mut state);
        state.error = None;
        state.bump();
        json!({"ok": true, "cwd": state.current_project}).to_string()
    }

    pub fn inspect_image(&mut self, path: String) -> String {
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => return error_json(error.clone()),
        };
        let resolved = {
            let state = lock_state(&self.state);
            resolve_image_path(&state, &path)
        };
        match host.inspect_image(&resolved) {
            Ok(info) => json!({"ok": true, "image": info}).to_string(),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn archive_session(&mut self, id: String) -> bool {
        self.set_session_archived(&id, true)
    }

    pub fn restore_session(&mut self, id: String) -> bool {
        self.set_session_archived(&id, false)
    }

    pub fn set_session_pinned(&mut self, id: String, pinned: bool) -> bool {
        if lock_state(&self.state).running.contains(&id) {
            return false;
        }
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => {
                let mut state = lock_state(&self.state);
                state.error = Some(error.clone());
                state.bump();
                return false;
            }
        };
        match host.set_session_pinned(&id, pinned) {
            Ok(meta) => {
                let mut state = lock_state(&self.state);
                if let Some(existing) = state
                    .sessions
                    .iter_mut()
                    .find(|existing| existing.id == meta.id)
                {
                    *existing = meta.clone();
                } else {
                    state.sessions.insert(0, meta.clone());
                }
                if let Ok(host) = &self.host {
                    refresh_capabilities(host, &mut state);
                }
                state.error = None;
                state.bump();
                true
            }
            Err(error) => {
                let mut state = lock_state(&self.state);
                state.error = Some(error.to_string());
                state.bump();
                false
            }
        }
    }

    fn set_session_archived(&mut self, id: &str, archived: bool) -> bool {
        if lock_state(&self.state).running.contains(id) {
            return false;
        }
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => {
                let mut state = lock_state(&self.state);
                state.error = Some(error.clone());
                state.bump();
                return false;
            }
        };
        let result = if archived {
            host.archive_session(id)
        } else {
            host.restore_session(id)
        };
        let mut state = lock_state(&self.state);
        match result {
            Ok(meta) => {
                if let Some(existing) = state
                    .sessions
                    .iter_mut()
                    .find(|existing| existing.id == meta.id)
                {
                    *existing = meta.clone();
                }
                if archived && state.active.as_deref() == Some(meta.id.as_str()) {
                    state.active = None;
                }
                if !archived {
                    state.archived_view = false;
                }
                state.error = None;
                state.bump();
                true
            }
            Err(error) => {
                state.error = Some(error.to_string());
                state.bump();
                false
            }
        }
    }

    pub fn search_sessions(&mut self, query: String) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.search_sessions(&query) {
            Ok(results) => ok_json(results),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn browse_files(&mut self, root: String, path: String) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        let label = root.trim().to_string();
        let root_path = match self.workspace_root(&label, &host) {
            Ok(root_path) => root_path,
            Err(error) => return error_json(error),
        };
        match workspace_files::browse(&label, &root_path, &path) {
            Ok(result) => ok_json(result),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn read_file(&mut self, root: String, path: String) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        let label = root.trim().to_string();
        let root_path = match self.workspace_root(&label, &host) {
            Ok(root_path) => root_path,
            Err(error) => return error_json(error),
        };
        match workspace_files::read_file(&label, &root_path, &path) {
            Ok(result) => ok_json(result),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn inspect_attachment(&mut self, path: String) -> String {
        let resolved = {
            let state = lock_state(&self.state);
            resolve_image_path(&state, &path)
        };
        match workspace_files::inspect_attachment(&resolved) {
            Ok(info) => json!({"ok": true, "attachment": info}).to_string(),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn file_action(
        &mut self,
        root: String,
        path: String,
        action: String,
        editor: Option<String>,
        line: Option<u32>,
    ) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        let label = root.trim().to_string();
        let action_label = action.trim().to_lowercase();
        if action_label == "editor" && label != "work" {
            return error_json("the editor action is only available for the working folder");
        }
        let root_path = match self.workspace_root(&label, &host) {
            Ok(root_path) => root_path,
            Err(error) => return error_json(error),
        };
        match workspace_files::file_action(
            &root_path,
            &path,
            &action_label,
            editor.as_deref(),
            line,
        ) {
            Ok(message) => json!({"ok": true, "message": message}).to_string(),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn save_file_as(&mut self, root: String, path: String, destination: String) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        let label = root.trim().to_string();
        let root_path = match self.workspace_root(&label, &host) {
            Ok(root_path) => root_path,
            Err(error) => return error_json(error),
        };
        match workspace_files::save_file(&root_path, &path, &destination) {
            Ok(message) => json!({"ok": true, "message": message}).to_string(),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn export_session(
        &mut self,
        id: String,
        format: String,
        destination: Option<String>,
    ) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        let format = format.trim().to_lowercase();
        if format != "md" && format != "markdown" && format != "html" {
            return error_json(format!("unsupported export format: {format}"));
        }
        let markdown = match host.export_session(&id) {
            Ok(text) => text,
            Err(error) => return error_json(error.to_string()),
        };
        let meta = host
            .sessions()
            .ok()
            .and_then(|sessions| sessions.into_iter().find(|meta| meta.id == id));
        let title = meta
            .as_ref()
            .map(|meta| meta.title.clone())
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| id.clone());
        let (extension, content) = if format == "html" {
            ("html", html_document(&title, &markdown))
        } else {
            ("md", markdown)
        };
        let filename = export_filename(&title, &id, extension);
        match destination {
            Some(destination) if !destination.trim().is_empty() => {
                let path = PathBuf::from(destination);
                if let Err(error) = write_atomic_file(&path, content.as_bytes()) {
                    return error_json(format!("could not write {}: {error}", path.display()));
                }
                json!({
                    "ok": true,
                    "filename": filename,
                    "path": path.display().to_string(),
                })
                .to_string()
            }
            _ => json!({
                "ok": true,
                "filename": filename,
                "text": content,
            })
            .to_string(),
        }
    }

    pub fn promote_workspace(
        &mut self,
        session_id: String,
        destination: String,
        move_files: bool,
    ) -> String {
        let blocked = {
            let state = lock_state(&self.state);
            let cwd = state
                .sessions
                .iter()
                .find(|meta| meta.id == session_id)
                .map(|meta| meta.cwd.clone());
            state.running.iter().any(|running_id| {
                running_id == &session_id
                    || state
                        .sessions
                        .iter()
                        .any(|meta| meta.id == *running_id && Some(meta.cwd.clone()) == cwd)
            })
        };
        if blocked {
            return error_json("Stop the current turn before changing workspace files.");
        }
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => return error_json(error.clone()),
        };
        match host.promote_workspace(&session_id, &destination, move_files) {
            Ok((path, original_kept)) => {
                let _ = self.refresh();
                json!({
                    "ok": true,
                    "path": path,
                    "originalKept": original_kept,
                })
                .to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn list_trash(&self) -> String {
        let host = match &self.host {
            Ok(host) => host,
            Err(error) => return error_json(error.clone()),
        };
        match host.list_trash() {
            Ok(items) => json!({"ok": true, "items": items}).to_string(),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn restore_trash(&mut self, id: String) -> String {
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => return error_json(error.clone()),
        };
        match host.restore_trash(&id) {
            Ok(meta) => {
                let _ = self.refresh();
                json!({"ok": true, "id": meta.id}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn purge_trash(&mut self, id: String) -> String {
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => return error_json(error.clone()),
        };
        match host.purge_trash(&id) {
            Ok(()) => json!({"ok": true}).to_string(),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn workspace_inventory(&self) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.workspace_inventory() {
            Ok(inventory) => {
                let mut value = serde_json::to_value(inventory).unwrap_or_else(|_| json!({}));
                if let Some(object) = value.as_object_mut() {
                    object.insert("ok".to_string(), json!(true));
                }
                value.to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn remove_workspace(&self, id: String, confirm: String) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.remove_workspace(&id, &confirm) {
            Ok(message) => json!({"ok": true, "message": message}).to_string(),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn transfer_workspace(
        &mut self,
        id: String,
        destination: String,
        mode: String,
        confirm_move: bool,
    ) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.transfer_workspace(&id, &destination, &mode, confirm_move) {
            Ok(transfer) => {
                let mut value = serde_json::to_value(transfer).unwrap_or_else(|_| json!({}));
                if let Some(object) = value.as_object_mut() {
                    object.insert("ok".to_string(), json!(true));
                }
                value.to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn get_settings(&self) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.settings() {
            Ok(settings) => ok_json(settings),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn set_progress_updates(&mut self, enabled: bool) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.set_progress_updates(enabled) {
            Ok(()) => {
                let mut state = lock_state(&self.state);
                state.bump();
                json!({
                    "ok": true,
                    "message": if enabled {
                        "Progress updates enabled."
                    } else {
                        "Progress updates disabled."
                    },
                })
                .to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn set_max_cost_usd(&mut self, value: Option<f64>) -> String {
        if value.is_some_and(|limit| !limit.is_finite() || limit < 0.0) {
            return error_json("maximum cost must be a non-negative number");
        }
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.set_max_cost_usd(value) {
            Ok(()) => {
                let mut state = lock_state(&self.state);
                state.bump();
                json!({"ok": true}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn set_reasoning_effort(&mut self, effort: Option<String>) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        let normalized = effort
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| normalize_reasoning_effort(value).unwrap_or_else(|| value.to_lowercase()));
        let (running, active, meta, pending) = {
            let state = lock_state(&self.state);
            let active = state.active.clone();
            let meta = active
                .as_deref()
                .and_then(|id| state.sessions.iter().find(|meta| meta.id == id))
                .cloned();
            let pending = active
                .as_deref()
                .and_then(|id| state.pending_models.get(id))
                .cloned();
            (state.running.clone(), active, meta, pending)
        };
        if let Some(active_id) = active.clone()
            && running.contains(&active_id)
        {
            let Some(meta) = meta else {
                return error_json("select a session before choosing reasoning effort");
            };
            let model = pending
                .as_ref()
                .and_then(|value| value.model.clone())
                .unwrap_or(meta.model);
            let connection = pending
                .as_ref()
                .and_then(|value| value.connection.clone())
                .or(meta.connection);
            let supported = host.model_reasoning_efforts(connection.as_deref(), &model);
            if let Some(level) = normalized.as_deref()
                && (supported.is_empty() || !supported.contains(&level.to_string()))
            {
                let available = if supported.is_empty() {
                    "none".to_string()
                } else {
                    supported.join(", ")
                };
                return error_json(format!(
                    "reasoning effort {level} is not supported by model {model}; supported: {available}"
                ));
            }
            let mut state = lock_state(&self.state);
            state.pending_models.entry(active_id).or_default().effort = Some(normalized.clone());
            state.error = None;
            state.bump();
            let message = match &normalized {
                Some(value) => format!("Reasoning effort set to {value} for the next message."),
                None => "Reasoning effort cleared for the next message.".to_string(),
            };
            return json!({
                "ok": true,
                "message": message,
                "pending": true,
                "reasoningEffort": normalized,
            })
            .to_string();
        }
        match active {
            Some(active_id) => match host.set_session_effort(&active_id, normalized.clone()) {
                Ok(meta) => {
                    let message = match &meta.reasoning_effort {
                        Some(value) => format!("Reasoning effort set to {value} for this session."),
                        None => "Reasoning effort cleared for this session.".to_string(),
                    };
                    let mut state = lock_state(&self.state);
                    state.pending_models.remove(&active_id);
                    if let Some(existing) = state
                        .sessions
                        .iter_mut()
                        .find(|existing| existing.id == meta.id)
                    {
                        *existing = meta.clone();
                    } else {
                        state.sessions.insert(0, meta.clone());
                    }
                    state.error = None;
                    state.bump();
                    json!({
                        "ok": true,
                        "message": message,
                        "reasoningEffort": meta.reasoning_effort,
                    })
                    .to_string()
                }
                Err(error) => error_json(error.to_string()),
            },
            None => match host.set_default_effort(normalized) {
                Ok(message) => {
                    let mut state = lock_state(&self.state);
                    refresh_metadata(&host, &mut state);
                    state.error = None;
                    state.bump();
                    json!({"ok": true, "message": message}).to_string()
                }
                Err(error) => error_json(error.to_string()),
            },
        }
    }

    pub fn inspect_dir(&self, path: String) -> String {
        let path = path.trim();
        if path.is_empty() {
            return error_json("working directory is required");
        }
        match &self.host {
            Ok(host) => match host.inspect_project(Path::new(path)) {
                Ok(project) => json!({
                    "ok": true,
                    "cwd": project.cwd,
                    "root": project.root,
                    "branch": project.branch,
                    "trusted": project.trusted,
                    "exists": project.exists,
                })
                .to_string(),
                Err(error) => error_json(error.to_string()),
            },
            Err(error) => error_json(error.clone()),
        }
    }

    pub fn trust_project(&mut self, path: String) -> String {
        let path = path.trim();
        if path.is_empty() {
            return error_json("working directory is required");
        }
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => return error_json(error.clone()),
        };
        match host.set_trust(Path::new(path), true) {
            Ok(root) => {
                let current_cwd = {
                    let state = lock_state(&self.state);
                    state
                        .active
                        .as_deref()
                        .and_then(|id| state.sessions.iter().find(|meta| meta.id == id))
                        .filter(|meta| !meta.no_project)
                        .map(|meta| meta.cwd.clone())
                        .filter(|cwd| !cwd.is_empty())
                        .unwrap_or_else(|| state.current_project.clone())
                };
                let current_cwd =
                    if current_cwd.is_empty() || host.is_workspace_dir(Path::new(&current_cwd)) {
                        String::new()
                    } else {
                        current_cwd
                    };
                let root_text = root.display().to_string();
                let target = host.inspect_project(Path::new(path)).ok();
                let current = if current_cwd.is_empty() {
                    None
                } else {
                    host.inspect_project(Path::new(&current_cwd)).ok()
                };
                let mut state = lock_state(&self.state);
                for project in state.project_meta.values_mut() {
                    if project.root == root_text {
                        project.trusted = true;
                    }
                }
                if let Some(project) = target {
                    state.project_meta.insert(project.cwd.clone(), project);
                }
                if let Some(project) = current {
                    state
                        .project_meta
                        .insert(project.cwd.clone(), project.clone());
                    apply_project(&mut state, project);
                }
                refresh_capabilities(&host, &mut state);
                state.error = None;
                state.bump();
                json!({"ok": true, "root": root.display().to_string()}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn load_models(&mut self, connection: String) -> bool {
        let connection = connection.trim().to_string();
        if connection.is_empty() {
            return false;
        }
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => {
                let mut state = lock_state(&self.state);
                state.model_probes.remove(&connection);
                state.models = ModelCatalog {
                    connection,
                    loading: false,
                    models: Vec::new(),
                    error: Some(error.clone()),
                    request: 0,
                };
                state.bump();
                return false;
            }
        };
        let request;
        {
            let mut state = lock_state(&self.state);
            request = state.next_model_request.wrapping_add(1);
            state.next_model_request = request;
            state.model_probes.remove(&connection);
            state.models = ModelCatalog {
                connection: connection.clone(),
                loading: true,
                models: Vec::new(),
                error: None,
                request,
            };
            state.bump();
        }
        spawn_models(host, Arc::clone(&self.state), connection, request);
        true
    }

    pub fn load_connection_models(&mut self, connection: String) -> bool {
        let connection = connection.trim().to_string();
        if connection.is_empty() {
            return false;
        }
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => {
                let mut state = lock_state(&self.state);
                state.model_catalogs.insert(
                    connection.clone(),
                    ModelCatalog {
                        connection,
                        loading: false,
                        models: Vec::new(),
                        error: Some(error.clone()),
                        request: 0,
                    },
                );
                state.bump();
                return false;
            }
        };
        let request = {
            let mut state = lock_state(&self.state);
            let request = state.next_model_request.wrapping_add(1);
            state.next_model_request = request;
            state.model_catalogs.insert(
                connection.clone(),
                ModelCatalog {
                    connection: connection.clone(),
                    loading: true,
                    models: Vec::new(),
                    error: None,
                    request,
                },
            );
            state.bump();
            request
        };
        spawn_connection_models(host, Arc::clone(&self.state), connection, request);
        true
    }

    pub fn probe_models(&mut self, key: String, draft_json: String) -> String {
        let key = key.trim().to_string();
        if key.is_empty() || key.chars().count() > 200 || key.chars().any(char::is_control) {
            return "0".to_string();
        }
        let mut state = lock_state(&self.state);
        let request = state.next_model_request.wrapping_add(1);
        state.next_model_request = request;
        let parsed = serde_json::from_str::<ModelDraftInput>(&draft_json);
        let provider = parsed
            .as_ref()
            .map_err(|error| format!("invalid connection draft JSON: {error}"))
            .and_then(|input| {
                input
                    .provider
                    .parse::<ProviderKind>()
                    .map_err(|error| error.to_string())
                    .map(|provider| (input, provider))
            });
        let (draft, error) = match (&self.host, provider) {
            (Err(error), _) => (None, Some(error.clone())),
            (Ok(_), Err(error)) => (None, Some(error)),
            (Ok(_), Ok((input, provider))) => (
                Some(ConnectionDraft {
                    connection: input.connection.clone(),
                    provider,
                    api_base: input.api_base.clone(),
                    api_key_env: input.api_key_env.clone(),
                    api_key: input.api_key.clone(),
                    oauth: input.oauth.clone(),
                    max_output_tokens: input.max_output_tokens,
                    request_timeout_s: input.request_timeout_s,
                    stream_timeout_s: input.stream_timeout_s,
                    stream_idle_timeout_ms: input.stream_idle_timeout_ms,
                    headers: input.headers.clone(),
                    request_extra: input.request_extra.clone(),
                }),
                None,
            ),
        };
        if let Some(error) = error {
            state.model_probes.insert(
                key.clone(),
                ModelProbe {
                    key,
                    request,
                    loading: false,
                    models: Vec::new(),
                    error: Some(error),
                },
            );
            state.bump();
            return request.to_string();
        }
        let Some(draft) = draft else {
            return "0".to_string();
        };
        state.model_probes.insert(
            key.clone(),
            ModelProbe {
                key: key.clone(),
                request,
                loading: true,
                models: Vec::new(),
                error: None,
            },
        );
        state.bump();
        drop(state);
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(_) => return "0".to_string(),
        };
        spawn_models_probe(host, Arc::clone(&self.state), key, draft, request);
        request.to_string()
    }

    pub fn save_api_key(&mut self, service: String, api_key: String) -> String {
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => return error_json(error.clone()),
        };
        match host.save_api_key(&service, &api_key) {
            Ok(message) => {
                let mut state = lock_state(&self.state);
                refresh_metadata(&host, &mut state);
                state.bump();
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn set_default_connection(&mut self, connection: String) -> String {
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => return error_json(error.clone()),
        };
        match host.set_default_connection(&connection) {
            Ok(message) => {
                let mut state = lock_state(&self.state);
                refresh_metadata(&host, &mut state);
                state.bump();
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn save_custom_connection(
        &mut self,
        name: String,
        api_base: String,
        api_key_env: String,
    ) -> String {
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => return error_json(error.clone()),
        };
        match host.save_custom_connection(&name, &api_base, &api_key_env) {
            Ok(message) => {
                let mut state = lock_state(&self.state);
                refresh_metadata(&host, &mut state);
                state.bump();
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn sign_out(&mut self, service: String) -> String {
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => return error_json(error.clone()),
        };
        match host.sign_out(&service) {
            Ok(message) => {
                let mut state = lock_state(&self.state);
                refresh_metadata(&host, &mut state);
                if state.models.connection == service {
                    state.models = ModelCatalog::default();
                }
                state.model_probes.remove(&service);
                state.bump();
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn select_model(&mut self, connection: String, model: String) -> String {
        let connection = connection.trim().to_string();
        let model = model.trim().to_string();
        if model.is_empty() {
            return error_json("model is empty");
        }
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => return error_json(error.clone()),
        };
        let (running, active, meta, pending) = {
            let state = lock_state(&self.state);
            let active = state.active.clone();
            let meta = active
                .as_deref()
                .and_then(|id| state.sessions.iter().find(|meta| meta.id == id))
                .cloned();
            let pending = active
                .as_deref()
                .and_then(|id| state.pending_models.get(id))
                .cloned();
            (state.running.clone(), active, meta, pending)
        };
        let Some(active_id) = active else {
            return error_json("select a session before choosing a model");
        };
        if running.contains(&active_id) {
            let Some(meta) = meta else {
                return error_json("select a session before choosing a model");
            };
            let known = lock_state(&self.state)
                .profiles
                .iter()
                .any(|profile| profile.name == connection);
            if !known {
                return error_json(format!("unknown connection: {connection}"));
            }
            let previous_effort = pending
                .as_ref()
                .and_then(|value| value.effort.clone())
                .unwrap_or(meta.reasoning_effort);
            let supported = host.model_reasoning_efforts(Some(&connection), &model);
            let next_effort = previous_effort
                .as_deref()
                .and_then(|effort| clamp_reasoning_effort(effort, &supported));
            let context_window = host.context_window_for_model(Some(&connection), &model);
            let mut state = lock_state(&self.state);
            let entry = state.pending_models.entry(active_id.clone()).or_default();
            entry.connection = Some(connection.clone());
            entry.model = Some(model.clone());
            entry.effort = Some(next_effort.clone());
            if let Some(existing) = state
                .sessions
                .iter_mut()
                .find(|existing| existing.id == meta.id)
            {
                existing.connection = Some(connection.clone());
                existing.model = model.clone();
                existing.reasoning_effort = next_effort.clone();
                existing.context_window = context_window;
            }
            if let Some(data) = state.cache.get_mut(&active_id) {
                data.set_context_window(context_window);
            }
            state.error = None;
            state.bump();
            return json!({
                "ok": true,
                "message": format!("Model set to {model} for the next message on {connection}."),
                "pending": true,
                "model": model,
                "connection": connection,
                "reasoningEffort": next_effort,
                "previousEffort": previous_effort,
                "contextWindow": context_window,
            })
            .to_string();
        }
        let previous_effort = meta.and_then(|meta| meta.reasoning_effort);
        match host.set_session_model(&active_id, &connection, &model) {
            Ok(updated_meta) => {
                let message = format!(
                    "Model set to {} for this session on {connection}.",
                    updated_meta.model
                );
                let next_effort = updated_meta.reasoning_effort.clone();
                let context_window = updated_meta.context_window;
                let mut state = lock_state(&self.state);
                state.pending_models.remove(&active_id);
                if let Some(existing) = state
                    .sessions
                    .iter_mut()
                    .find(|existing| existing.id == updated_meta.id)
                {
                    *existing = updated_meta;
                }
                if let Some(data) = state.cache.get_mut(&active_id) {
                    data.set_context_window(context_window);
                }
                state.error = None;
                state.bump();
                json!({
                    "ok": true,
                    "message": message,
                    "model": model,
                    "connection": connection,
                    "reasoningEffort": next_effort,
                    "previousEffort": previous_effort,
                    "contextWindow": context_window,
                })
                .to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn apply_model_effort(
        &mut self,
        connection: String,
        model: String,
        effort: Option<String>,
        clamp_previous: bool,
    ) -> String {
        let connection = connection.trim().to_string();
        let model = model.trim().to_string();
        if connection.is_empty() {
            return error_json("connection name is required");
        }
        if model.is_empty() {
            return error_json("model is empty");
        }
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => return error_json(error.clone()),
        };
        let requested = effort
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| normalize_reasoning_effort(value).unwrap_or_else(|| value.to_lowercase()));
        let (running, active, meta, pending, profiles) = {
            let state = lock_state(&self.state);
            let active = state.active.clone();
            let meta = active
                .as_deref()
                .and_then(|id| state.sessions.iter().find(|meta| meta.id == id))
                .cloned();
            let pending = active
                .as_deref()
                .and_then(|id| state.pending_models.get(id))
                .cloned();
            (
                state.running.clone(),
                active,
                meta,
                pending,
                state.profiles.clone(),
            )
        };
        let profile_effort = |name: &str| {
            profiles
                .iter()
                .find(|profile| profile.name == name)
                .and_then(|profile| profile.reasoning_effort.clone())
        };
        let previous_effort = pending
            .as_ref()
            .and_then(|value| value.effort.clone().flatten())
            .or_else(|| {
                meta.as_ref()
                    .and_then(|value| value.reasoning_effort.clone())
            })
            .or_else(|| {
                active
                    .is_none()
                    .then(|| profile_effort(&connection))
                    .flatten()
            });
        let base_effort = pending
            .as_ref()
            .and_then(|value| value.effort.clone().flatten())
            .or_else(|| {
                meta.as_ref().and_then(|value| {
                    value
                        .reasoning_effort
                        .clone()
                        .or_else(|| profile_effort(&connection))
                })
            })
            .or_else(|| profile_effort(&connection));
        let supported = host.model_reasoning_efforts(Some(&connection), &model);
        let next_effort = if clamp_previous {
            base_effort
                .as_deref()
                .and_then(|value| clamp_reasoning_effort(value, &supported))
        } else {
            if let Some(level) = requested.as_deref()
                && (supported.is_empty() || !supported.contains(&level.to_string()))
            {
                let available = if supported.is_empty() {
                    "none".to_string()
                } else {
                    supported.join(", ")
                };
                return error_json(format!(
                    "reasoning effort {level} is not supported by model {model}; supported: {available}"
                ));
            }
            requested.clone()
        };
        let previous_model = pending
            .as_ref()
            .and_then(|value| value.model.clone())
            .or_else(|| meta.as_ref().map(|value| value.model.clone()));
        let previous_connection = pending
            .as_ref()
            .and_then(|value| value.connection.clone())
            .or_else(|| meta.as_ref().and_then(|value| value.connection.clone()));
        let clamped = clamp_previous && previous_effort.is_some() && next_effort != previous_effort;
        if let Some(active_id) = active.clone() {
            let pending_run = running.contains(&active_id);
            if pending_run {
                if !profiles.iter().any(|profile| profile.name == connection) {
                    return error_json(format!("unknown connection: {connection}"));
                }
                let message = format!("Model set to {model} for the next message on {connection}.");
                let context_window = host.context_window_for_model(Some(&connection), &model);
                let mut state = lock_state(&self.state);
                let entry = state.pending_models.entry(active_id.clone()).or_default();
                entry.connection = Some(connection.clone());
                entry.model = Some(model.clone());
                entry.effort = Some(next_effort.clone());
                if let Some(meta) = meta
                    && let Some(existing) = state
                        .sessions
                        .iter_mut()
                        .find(|existing| existing.id == meta.id)
                {
                    existing.connection = Some(connection.clone());
                    existing.model = model.clone();
                    existing.reasoning_effort = next_effort.clone();
                    existing.context_window = context_window;
                }
                if let Some(data) = state.cache.get_mut(&active_id) {
                    data.set_context_window(context_window);
                }
                state.error = None;
                state.bump();
                return json!({
                    "ok": true,
                    "message": message,
                    "pending": true,
                    "model": model,
                    "connection": connection,
                    "reasoningEffort": next_effort,
                    "previousEffort": previous_effort,
                    "previousModel": previous_model,
                    "previousConnection": previous_connection,
                    "clamped": clamped,
                    "contextWindow": context_window,
                })
                .to_string();
            }
            let message = format!("Model set to {model} for this session on {connection}.");
            return match host.set_session_model_effort(
                &active_id,
                &connection,
                &model,
                next_effort.clone(),
            ) {
                Ok(updated) => {
                    let context_window = updated.context_window;
                    let mut state = lock_state(&self.state);
                    state.pending_models.remove(&active_id);
                    if let Some(existing) = state
                        .sessions
                        .iter_mut()
                        .find(|existing| existing.id == updated.id)
                    {
                        *existing = updated;
                    }
                    if let Some(data) = state.cache.get_mut(&active_id) {
                        data.context_window = context_window;
                    }
                    state.error = None;
                    state.bump();
                    json!({
                        "ok": true,
                        "message": message,
                        "model": model,
                        "connection": connection,
                        "reasoningEffort": next_effort,
                        "previousEffort": previous_effort,
                        "previousModel": previous_model,
                        "previousConnection": previous_connection,
                        "clamped": clamped,
                        "contextWindow": context_window,
                    })
                    .to_string()
                }
                Err(error) => error_json(error.to_string()),
            };
        }
        match host.set_default_model_effort(&connection, &model, next_effort.clone()) {
            Ok(message) => {
                let mut state = lock_state(&self.state);
                refresh_metadata(&host, &mut state);
                state.error = None;
                state.bump();
                json!({
                    "ok": true,
                    "message": message,
                    "model": model,
                    "connection": connection,
                    "reasoningEffort": next_effort,
                    "previousEffort": previous_effort,
                    "previousModel": previous_model,
                    "previousConnection": previous_connection,
                    "clamped": clamped,
                })
                .to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn set_default_model(&mut self, connection: String, model: String) -> String {
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => return error_json(error.clone()),
        };
        match host.set_default_model(&connection, &model) {
            Ok(message) => {
                let mut state = lock_state(&self.state);
                refresh_metadata(&host, &mut state);
                state.bump();
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn start_oauth(&mut self, no_browser: bool) -> bool {
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => {
                let mut state = lock_state(&self.state);
                state.oauth = OAuthState {
                    pending: false,
                    url: None,
                    message: None,
                    error: Some(error.clone()),
                };
                state.bump();
                return false;
            }
        };
        {
            let mut state = lock_state(&self.state);
            if state.oauth.pending {
                return false;
            }
            state.oauth = OAuthState {
                pending: true,
                url: None,
                message: Some("Starting ChatGPT sign-in...".to_string()),
                error: None,
            };
            state.bump();
        }
        spawn_oauth(
            host,
            Arc::clone(&self.state),
            no_browser,
            self.oauth_base.clone(),
        );
        true
    }

    pub fn retry(&mut self) -> bool {
        let Some((session_id, target)) = lock_state(&self.state).retry_target_for_active() else {
            return false;
        };
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(_) => return false,
        };
        if let Some(turn) = target.turn
            && host
                .rewind_to_turn_mode(&session_id, turn, true, false)
                .is_err()
        {
            return false;
        }
        let mut images = Vec::new();
        for image in &target.images {
            let Some(data_url) = image.data_url.as_deref() else {
                continue;
            };
            let Ok(path) = host.stage_retry_image(&image.name, data_url) else {
                continue;
            };
            images.push(path.display().to_string());
        }
        let _ = self.refresh();
        self.send(target.text, images)
    }

    pub fn shutdown(&mut self) -> bool {
        let closed = false;
        let cancelled_sessions: Vec<(String, CancelToken)> = {
            let run = lock_run(&self.active_run);
            run.iter()
                .filter(|(_, run)| {
                    run.owner.is_none() || run.owner.as_deref() == self.request_client.as_deref()
                })
                .map(|(session_id, run)| (session_id.clone(), run.cancel.clone()))
                .collect()
        };
        let shell_token = lock_state(&self.state)
            .shell
            .as_ref()
            .map(|shell| shell.cancel.clone());
        let mut any = false;
        let mut cancelled_ids = Vec::new();
        for (session_id, token) in cancelled_sessions {
            token.cancel();
            cancelled_ids.push(session_id);
            any = true;
        }
        if let Some(token) = shell_token {
            token.cancel();
            any = true;
        }
        if !any {
            return closed;
        }
        let mut state = lock_state(&self.state);
        for session_id in cancelled_ids {
            if state.running.contains(&session_id) {
                state.cancelling.insert(session_id);
            }
        }
        state.bump();
        true
    }

    pub fn send(&mut self, text: String, images: Vec<String>) -> bool {
        let text = text.trim().to_string();
        if text.is_empty() && images.is_empty() {
            return false;
        }
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => {
                let mut state = lock_state(&self.state);
                state.error = Some(error.clone());
                state.bump();
                return false;
            }
        };
        if lock_state(&self.state).active.is_none() {
            let project = lock_state(&self.state).current_project.clone();
            let title = if text.is_empty() {
                "Image attachment"
            } else {
                text.as_str()
            };
            let created = if project.is_empty() {
                open_workspace_session(&host, &self.state, Some(title))
            } else {
                open_session(&host, &self.state, Path::new(&project), Some(title))
            };
            if let Err(error) = created {
                let mut state = lock_state(&self.state);
                state.error = Some(error);
                state.bump();
                return false;
            }
        }
        let (session_id, mut meta) = {
            let state = lock_state(&self.state);
            let Some(session_id) = state.active.clone() else {
                return false;
            };
            let Some(meta) = state
                .sessions
                .iter()
                .find(|meta| meta.id == session_id)
                .cloned()
            else {
                return false;
            };
            (session_id, meta)
        };
        if lock_state(&self.state).running.contains(&session_id) {
            return false;
        }
        let pending = lock_state(&self.state).pending_models.remove(&session_id);
        if let Some(pending) = pending {
            let mut applied = Some(meta.clone());
            if let Some(model) = pending.model.as_deref() {
                let connection = pending
                    .connection
                    .as_deref()
                    .or(meta.connection.as_deref())
                    .unwrap_or_default();
                match host.set_session_model(&session_id, connection, model) {
                    Ok(updated) => applied = Some(updated),
                    Err(error) => {
                        let mut state = lock_state(&self.state);
                        let entry = state.pending_models.entry(session_id.clone()).or_default();
                        if entry.model.is_none() {
                            entry.model = pending.model;
                            entry.connection = pending.connection;
                        }
                        if entry.effort.is_none() {
                            entry.effort = pending.effort;
                        }
                        state.error = Some(error.to_string());
                        state.bump();
                        return false;
                    }
                }
            }
            if let Some(effort) = pending.effort.as_ref() {
                match host.set_session_effort(&session_id, effort.clone()) {
                    Ok(updated) => applied = Some(updated),
                    Err(error) => {
                        let mut state = lock_state(&self.state);
                        let entry = state.pending_models.entry(session_id.clone()).or_default();
                        if entry.effort.is_none() {
                            entry.effort = pending.effort;
                        }
                        state.error = Some(error.to_string());
                        state.bump();
                        return false;
                    }
                }
            }
            if let Some(updated) = applied {
                meta = updated;
                let mut state = lock_state(&self.state);
                if let Some(existing) = state
                    .sessions
                    .iter_mut()
                    .find(|existing| existing.id == session_id)
                {
                    *existing = meta.clone();
                }
            }
        }
        let cwd = PathBuf::from(&meta.cwd);
        let image_paths: Vec<PathBuf> = images
            .into_iter()
            .map(|raw| {
                let path = PathBuf::from(raw);
                if path.is_absolute() {
                    path
                } else {
                    cwd.join(path)
                }
            })
            .collect();
        let token = CancelToken::new();
        {
            let mut state = lock_state(&self.state);
            if !state.running.insert(session_id.clone()) {
                return false;
            }
            state
                .cache
                .entry(session_id.clone())
                .or_insert_with(|| SessionData::from_meta(&meta));
            if let Some(data) = state.cache.get_mut(&session_id) {
                data.error = None;
            }
            if let Some(existing) = state
                .sessions
                .iter_mut()
                .find(|existing| existing.id == session_id)
            {
                existing.status = "running".to_string();
            }
            state.cancelling.remove(&session_id);
            state.loading_sessions.insert(session_id.clone());
            state.error = None;
            state.bump();
        }
        self.next_run = self.next_run.wrapping_add(1);
        let run_id = self.next_run;
        let steer = Arc::new(Mutex::new(Vec::new()));
        {
            let mut run = lock_run(&self.active_run);
            run.insert(
                session_id.clone(),
                ActiveRun {
                    owner: self.request_client.clone(),
                    run_id,
                    cancel: token.clone(),
                    steer: Arc::clone(&steer),
                },
            );
        }
        spawn_run(RunJob {
            host,
            state: Arc::clone(&self.state),
            active_run: Arc::clone(&self.active_run),
            session_id,
            cwd,
            text,
            images: image_paths,
            cancel: token,
            steer,
            run_id,
        });
        true
    }

    pub fn create_session(&mut self, cwd: String) -> String {
        let cwd = cwd.trim();
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        let created = if cwd.is_empty() {
            open_workspace_session(&host, &self.state, None)
        } else {
            open_session(&host, &self.state, Path::new(cwd), None)
        };
        match created {
            Ok(meta) => json!({
                "ok": true,
                "id": meta.id,
                "title": meta.title,
                "cwd": meta.cwd,
            })
            .to_string(),
            Err(error) => error_json(error),
        }
    }

    pub fn rewind_to_checkpoint_mode(
        &mut self,
        session_id: String,
        checkpoint_id: String,
        overwrite_confirmed: bool,
        revert_files: bool,
    ) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.rewind_to_checkpoint_mode(
            &session_id,
            &checkpoint_id,
            overwrite_confirmed,
            revert_files,
        ) {
            Ok(result) => {
                self.refresh();
                json!({"ok": true, "result": result}).to_string()
            }
            Err(error) => host_error_json(error),
        }
    }

    pub fn rewind_to_turn_mode(
        &mut self,
        session_id: String,
        turn: u32,
        overwrite_confirmed: bool,
        revert_files: bool,
    ) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.rewind_to_turn_mode(&session_id, turn, overwrite_confirmed, revert_files) {
            Ok(result) => {
                self.refresh();
                json!({"ok": true, "result": result}).to_string()
            }
            Err(error) => host_error_json(error),
        }
    }

    pub fn put_back_rewind(&mut self, session_id: String) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.put_back_rewind(&session_id) {
            Ok(outcome) => {
                self.refresh();
                let mut value = json!({"ok": true, "restored": outcome.restored});
                if let Some(message) = outcome.message {
                    value["message"] = json!(message);
                }
                value.to_string()
            }
            Err(error) => host_error_json(error),
        }
    }

    pub fn revert_files(&mut self, session_id: String, paths: Vec<String>) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.revert_files(&session_id, paths) {
            Ok(reverted) => {
                self.refresh();
                json!({
                    "ok": true,
                    "reverted": reverted,
                    "message": format!("Reverted {} file(s).", reverted.len()),
                })
                .to_string()
            }
            Err(error) => host_error_json(error),
        }
    }

    pub fn branch_session(
        &mut self,
        session_id: String,
        turn: u32,
        name: Option<String>,
    ) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.branch_session(&session_id, turn, name) {
            Ok(meta) => {
                self.refresh();
                json!({
                    "ok": true,
                    "id": meta.id,
                    "title": meta.title,
                    "cwd": meta.cwd,
                })
                .to_string()
            }
            Err(error) => host_error_json(error),
        }
    }

    pub fn search_files(&self, cwd: String, query: String) -> String {
        let cwd = if cwd.trim().is_empty() {
            lock_state(&self.state).current_project.clone()
        } else {
            cwd.trim().to_string()
        };
        if cwd.is_empty() {
            return error_json("working directory is required");
        }
        match Host::search_files(Path::new(&cwd), &query, 30) {
            Ok(files) => ok_json(json!({"files": files})),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn run_shell(&mut self, session_id: String, command: String, share: bool) -> bool {
        let command = command.trim().to_string();
        if command.is_empty() {
            return false;
        }
        let session_id = if session_id.trim().is_empty() {
            match lock_state(&self.state).active.clone() {
                Some(id) => id,
                None => return false,
            }
        } else {
            session_id.trim().to_string()
        };
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(_) => return false,
        };
        let (already_shell, missing, busy_share) = {
            let state = lock_state(&self.state);
            (
                state.shell.is_some(),
                !state.sessions.iter().any(|meta| meta.id == session_id),
                share && state.running.contains(&session_id),
            )
        };
        if already_shell || missing {
            return false;
        }
        if busy_share {
            let mut state = lock_state(&self.state);
            if state.active.as_deref() == Some(session_id.as_str()) {
                state.error = Some(
                    "Wait for the current turn to finish before sharing this shell command."
                        .to_string(),
                );
                state.bump();
            }
            return false;
        }
        let token = CancelToken::new();
        self.next_run = self.next_run.wrapping_add(1);
        let run_id = self.next_run;
        {
            let mut state = lock_state(&self.state);
            state.shell = Some(ShellState {
                session_id: session_id.clone(),
                command: command.clone(),
                share,
                run_id,
                cancel: token.clone(),
            });
            if state.active.as_deref() == Some(session_id.as_str()) {
                state.error = None;
            }
            state.bump();
        }
        spawn_shell(
            host,
            Arc::clone(&self.state),
            session_id,
            command,
            share,
            token,
            run_id,
        );
        true
    }

    pub fn steer(&mut self, text: String, images: Vec<String>) -> bool {
        let text = text.trim().to_string();
        if text.is_empty() && images.is_empty() {
            return false;
        }
        let (active, cwd) = {
            let state = lock_state(&self.state);
            let Some(active) = state.active.clone() else {
                return false;
            };
            let cwd = state
                .sessions
                .iter()
                .find(|meta| meta.id == active)
                .map(|meta| meta.cwd.clone())
                .unwrap_or_default();
            (active, cwd)
        };
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(_) => return false,
        };
        let cwd = PathBuf::from(cwd);
        let mut summaries = Vec::with_capacity(images.len());
        for raw in images {
            let path = {
                let raw = PathBuf::from(raw);
                if raw.is_absolute() {
                    raw
                } else {
                    cwd.join(raw)
                }
            };
            let Ok(info) = host.inspect_image(&path) else {
                return false;
            };
            summaries.push(ImageSummary {
                name: info.name,
                mime: info.mime,
                bytes: info.bytes,
                original_bytes: info.original_bytes,
                resized: info.resized,
                data_url: Some(info.data_url),
            });
        }
        let run = lock_run(&self.active_run);
        let Some(active_run) = run.get(&active) else {
            return false;
        };
        let mut queue = active_run
            .steer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        queue.push(SteerInput {
            text,
            images: summaries,
        });
        true
    }

    pub fn request_suggestion(&mut self, session_id: String, turn: u32) -> bool {
        let session_id = session_id.trim().to_string();
        if session_id.is_empty() || turn == 0 {
            return false;
        }
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(_) => return false,
        };
        let key = (session_id.clone(), turn);
        let cancel = CancelToken::new();
        {
            let mut state = lock_state(&self.state);
            if state.suggestion_cache.contains_key(&key) {
                return false;
            }
            if !state.sessions.iter().any(|meta| meta.id == session_id) {
                return false;
            }
            let entry = UiSuggestion {
                session_id: session_id.clone(),
                turn,
                status: "pending".to_string(),
                text: String::new(),
                error: None,
            };
            state.suggestion_cache.insert(key.clone(), entry.clone());
            state.suggestion_cancels.insert(key, cancel.clone());
            state.suggestion_last = Some(entry);
            state.bump();
        }
        spawn_suggestion(host, Arc::clone(&self.state), session_id, turn, cancel);
        true
    }

    pub fn cancel_suggestion(&mut self, session_id: String, turn: u32) -> bool {
        let session_id = session_id.trim().to_string();
        let key = (session_id.clone(), turn);
        let mut state = lock_state(&self.state);
        let cancellable = state
            .suggestion_cache
            .get(&key)
            .is_some_and(|entry| matches!(entry.status.as_str(), "pending" | "ready"));
        if !cancellable {
            return false;
        }
        if let Some(cancel) = state.suggestion_cancels.remove(&key) {
            cancel.cancel();
        }
        let Some(entry) = state.suggestion_cache.get_mut(&key) else {
            return false;
        };
        entry.status = "cancelled".to_string();
        entry.text.clear();
        entry.error = None;
        let updated = entry.clone();
        let current = state.suggestion_last.as_ref().is_some_and(|suggestion| {
            suggestion.session_id == session_id && suggestion.turn == turn
        });
        if current || state.active.as_deref() == Some(session_id.as_str()) {
            state.suggestion_last = Some(updated);
        }
        state.bump();
        true
    }

    pub fn save_skill(&mut self, name: String, text: String, replace: bool) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.save_skill(&name, &text, replace) {
            Ok(message) => {
                self.refresh();
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn remove_skill(&mut self, path: String) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.remove_skill(&path) {
            Ok(message) => {
                self.refresh();
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn usage_history(&self) -> String {
        match self.host_or_error() {
            Ok(host) => ok_json(host.usage_history()),
            Err(error) => error_json(error),
        }
    }

    pub fn save_connection(
        &mut self,
        name: String,
        config_json: String,
        api_key: Option<String>,
        remove_key: bool,
        make_default: bool,
    ) -> String {
        let parsed: ConnectionConfigInput = match serde_json::from_str(&config_json) {
            Ok(parsed) => parsed,
            Err(error) => return error_json(format!("invalid connection JSON: {error}")),
        };
        let provider: ProviderKind = match parsed.provider.parse() {
            Ok(provider) => provider,
            Err(error) => return error_json(error),
        };
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        let mut connection = Connection::new(provider, parsed.api_base, parsed.model);
        connection.api_key_env = parsed.api_key_env;
        connection.oauth = parsed.oauth;
        connection.reasoning_effort = parsed.reasoning_effort;
        connection.max_output_tokens = parsed.max_output_tokens;
        connection.request_timeout_s = parsed.request_timeout_s;
        connection.stream_timeout_s = parsed.stream_timeout_s;
        connection.stream_idle_timeout_ms = parsed.stream_idle_timeout_ms;
        connection.context_window = parsed.context_window;
        connection.request_max_retries = parsed.request_max_retries;
        connection.stream_max_retries = parsed.stream_max_retries;
        connection.headers = parsed.headers;
        connection.request_extra = parsed.request_extra;
        connection.models = parsed.models;
        connection.image_max_bytes = parsed.image_max_bytes;
        match host.save_connection(
            &name,
            connection,
            api_key.as_deref(),
            remove_key,
            make_default,
        ) {
            Ok(message) => {
                let sessions = host.sessions().ok();
                let mut state = lock_state(&self.state);
                refresh_metadata(&host, &mut state);
                if let Some(sessions) = sessions {
                    apply_session_windows(&mut state, &sessions);
                    state.sessions = sessions;
                }
                state.model_probes.remove(name.trim());
                state.error = None;
                state.bump();
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn delete_connection(&mut self, name: String, confirm: bool) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.delete_connection(&name, confirm) {
            Ok(message) => {
                let sessions = host.sessions().ok();
                let mut state = lock_state(&self.state);
                refresh_metadata(&host, &mut state);
                if let Some(sessions) = sessions {
                    apply_session_windows(&mut state, &sessions);
                    state.sessions = sessions;
                }
                if state.models.connection == name.trim() {
                    state.models = ModelCatalog::default();
                }
                state.model_probes.remove(name.trim());
                state.error = None;
                state.bump();
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn set_connection_models(&mut self, name: String, models: Vec<String>) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.set_connection_models(&name, models) {
            Ok(message) => {
                let sessions = host.sessions().ok();
                let mut state = lock_state(&self.state);
                refresh_metadata(&host, &mut state);
                if let Some(sessions) = sessions {
                    state.sessions = sessions;
                }
                state.error = None;
                state.bump();
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn set_advanced(&mut self, values_json: String) -> String {
        let value: Value = match serde_json::from_str(&values_json) {
            Ok(value) => value,
            Err(error) => return error_json(format!("invalid advanced settings JSON: {error}")),
        };
        if !value.is_object() {
            return error_json("advanced settings must be a JSON object");
        }
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.set_advanced(&value) {
            Ok(message) => {
                let mut state = lock_state(&self.state);
                state.error = None;
                state.bump();
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn set_session_progress_updates(
        &mut self,
        session_id: String,
        enabled: Option<bool>,
    ) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.set_session_progress_updates(&session_id, enabled) {
            Ok(meta) => {
                let message = match meta.progress_updates {
                    Some(true) => "Progress updates enabled for this session.",
                    Some(false) => "Progress updates disabled for this session.",
                    None => "Session progress update override cleared.",
                };
                let mut state = lock_state(&self.state);
                if let Some(existing) = state.sessions.iter_mut().find(|item| item.id == meta.id) {
                    *existing = meta;
                } else {
                    state.sessions.insert(0, meta);
                }
                state.error = None;
                state.bump();
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn get_mcp_servers(&self) -> String {
        match self.host_or_error() {
            Ok(host) => ok_json(json!({"items": host.mcp_servers()})),
            Err(error) => error_json(error),
        }
    }

    pub fn add_mcp_server(
        &mut self,
        name: String,
        target: String,
        pairs: String,
        replace: bool,
    ) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        let pairs = match parse_mcp_pairs(&pairs) {
            Ok(pairs) => pairs,
            Err(error) => return error_json(error),
        };
        let name = name.trim();
        if replace && host.mcp_servers().iter().any(|server| server.name == name) {
            let removal = host.remove_mcp_server(name).err();
            if let Some(error) = removal {
                return error_json(error.to_string());
            }
        }
        match host.add_mcp_server(name, &target, pairs) {
            Ok(message) => {
                let items = host.mcp_servers();
                let mut state = lock_state(&self.state);
                state.error = None;
                state.bump();
                json!({"ok": true, "message": message, "items": items}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn remove_mcp_server(&mut self, name: String) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.remove_mcp_server(&name) {
            Ok(message) => {
                let items = host.mcp_servers();
                let mut state = lock_state(&self.state);
                state.error = None;
                state.bump();
                json!({"ok": true, "message": message, "items": items}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn check_mcp_server(&self, name: String) -> String {
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.check_mcp_server(&name) {
            Ok(tools) => json!({
                "ok": true,
                "tools": tools,
                "message": format!("Connected to {} ({} tools).", name.trim(), tools.len()),
            })
            .to_string(),
            Err(error) => json!({"ok": false, "tools": [], "error": error.to_string()}).to_string(),
        }
    }

    pub fn get_project_scripts(&self, cwd: String) -> String {
        let cwd = if cwd.trim().is_empty() {
            lock_state(&self.state).current_project.clone()
        } else {
            cwd.trim().to_string()
        };
        if cwd.is_empty() {
            return error_json("working directory is required");
        }
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.project_scripts(Path::new(&cwd)) {
            Ok(result) => ok_json(result),
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn save_project_scripts(&mut self, cwd: String, items_json: String) -> String {
        let cwd = if cwd.trim().is_empty() {
            lock_state(&self.state).current_project.clone()
        } else {
            cwd.trim().to_string()
        };
        if cwd.is_empty() {
            return error_json("working directory is required");
        }
        let items = match parse_project_scripts(&items_json) {
            Ok(items) => items,
            Err(error) => return error_json(error),
        };
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        match host.save_project_scripts(Path::new(&cwd), items) {
            Ok(result) => {
                let mut state = lock_state(&self.state);
                state.error = None;
                state.bump();
                ok_json(result)
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn get_commands(&self, cwd: String) -> String {
        let cwd = if cwd.trim().is_empty() {
            lock_state(&self.state).current_project.clone()
        } else {
            cwd.trim().to_string()
        };
        if cwd.is_empty() {
            return error_json("working directory is required");
        }
        let host = match self.host_or_error() {
            Ok(host) => host,
            Err(error) => return error_json(error),
        };
        let commands = host.user_commands(Path::new(&cwd));
        ok_json(json!({"commands": commands}))
    }

    fn load(&self, host: &Host) -> Result<(), String> {
        let mut sessions = host.sessions().map_err(|error| error.to_string())?;
        let (default_connection, default_model, profiles) = host_metadata(host);
        for meta in &mut sessions {
            if host.is_workspace_dir(Path::new(&meta.cwd)) {
                meta.no_project = true;
                continue;
            }
            if meta.no_project {
                continue;
            }
            if let Ok(project) = host.inspect_project(Path::new(&meta.cwd))
                && project.exists
            {
                meta.cwd = project.cwd;
            }
        }
        let (previous_active, previous_project, initialized) = {
            let state = lock_state(&self.state);
            (
                state.active.clone(),
                state.current_project.clone(),
                state.initialized,
            )
        };
        let active = if initialized {
            previous_active.filter(|id| sessions.iter().any(|meta| meta.id == *id))
        } else {
            sessions
                .iter()
                .find(|meta| !meta.archived)
                .map(|meta| meta.id.clone())
        };
        let active_meta = active
            .as_deref()
            .and_then(|id| sessions.iter().find(|meta| meta.id == id));
        let active_cwd = active_meta.map(|meta| meta.cwd.clone());
        let active_no_project = active_meta.is_some_and(|meta| meta.no_project);
        let projectless =
            active_no_project || (initialized && previous_project.is_empty() && active.is_none());
        let mut current_project = if initialized {
            previous_project
        } else {
            String::new()
        };
        if active_no_project || host.is_workspace_dir(Path::new(&current_project)) {
            current_project.clear();
        }
        if current_project.is_empty() && !projectless {
            current_project = active_cwd.clone().unwrap_or_default();
        }
        if current_project.is_empty() && !projectless {
            current_project = host
                .recent_dirs()
                .unwrap_or_default()
                .into_iter()
                .next()
                .unwrap_or_default();
        }
        if current_project.is_empty() && !projectless {
            current_project = sessions
                .iter()
                .find(|meta| !meta.no_project)
                .map(|meta| meta.cwd.clone())
                .unwrap_or_default();
        }
        let loaded = if let Some(id) = active.as_deref() {
            let meta = sessions
                .iter()
                .find(|meta| meta.id == id)
                .expect("active session is present");
            let events = host.events(id).map_err(|error| error.to_string())?;
            Some((id.to_string(), SessionData::from_events(meta, &events)))
        } else {
            None
        };
        let mut state = lock_state(&self.state);
        state.sessions = sessions;
        state.default_model = default_model;
        state.default_connection = default_connection;
        state.profiles = profiles;
        state.approval_policy = host.approval_policy().unwrap_or_default();
        state.active = active;
        state.current_project = current_project;
        state.initialized = true;
        if let Some((id, data)) = loaded {
            state.cache.insert(id, data);
        }
        refresh_projects(host, &mut state);
        if let Some(project) = state.project_meta.get(&state.current_project).cloned() {
            apply_project(&mut state, project);
        } else {
            state.cwd = active_cwd.unwrap_or_else(|| state.current_project.clone());
            state.project_root.clear();
            state.trusted = false;
        }
        refresh_capabilities(host, &mut state);
        Ok(())
    }
}

impl Core {
    pub fn session_cwd(&self, session_id: String) -> String {
        let state = lock_state(&self.state);
        match state
            .sessions
            .iter()
            .find(|meta| meta.id == session_id)
            .map(|meta| meta.cwd.clone())
            .filter(|cwd| !cwd.is_empty())
        {
            Some(cwd) => json!({"ok": true, "cwd": cwd}).to_string(),
            None if !state.current_project.is_empty() => {
                json!({"ok": true, "cwd": state.current_project.clone()}).to_string()
            }
            None => error_json("Session not found."),
        }
    }

    fn resolved_cwd(&self, raw: &str) -> Result<PathBuf, String> {
        let raw = raw.trim();
        let value = if raw.is_empty() {
            let state = lock_state(&self.state);
            if !state.current_project.is_empty() {
                state.current_project.clone()
            } else {
                state
                    .active
                    .as_deref()
                    .and_then(|id| state.sessions.iter().find(|meta| meta.id == id))
                    .map(|meta| meta.cwd.clone())
                    .unwrap_or_default()
            }
        } else {
            raw.to_string()
        };
        if value.is_empty() {
            return Err("Select a project before using this action.".to_string());
        }
        Ok(PathBuf::from(value))
    }

    fn host_or_error(&self) -> Result<Host, String> {
        self.host.clone().map_err(|error| error.clone())
    }

    fn workspace_root(&self, root: &str, host: &Host) -> Result<PathBuf, String> {
        match root.trim() {
            "work" => {
                let state = lock_state(&self.state);
                let cwd = state
                    .active
                    .as_deref()
                    .and_then(|id| state.sessions.iter().find(|meta| meta.id == id))
                    .map(|meta| meta.cwd.clone())
                    .filter(|cwd| !cwd.is_empty())
                    .unwrap_or_else(|| state.current_project.clone());
                if cwd.is_empty() {
                    Err("select a project or session before browsing files".to_string())
                } else {
                    Ok(PathBuf::from(cwd))
                }
            }
            "session" => {
                let state = lock_state(&self.state);
                let id = state
                    .active
                    .clone()
                    .ok_or_else(|| "select a session before browsing session files".to_string())?;
                Ok(host.home().session_dir(&id))
            }
            other => Err(format!("unknown file root: {other}")),
        }
    }

    fn reload_capabilities(&mut self) {
        if let Ok(host) = &self.host {
            let mut state = lock_state(&self.state);
            refresh_capabilities(host, &mut state);
            state.bump();
        }
    }
}

fn parse_mcp_pairs(raw: &str) -> Result<Vec<(String, String)>, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    if raw.starts_with('[') || raw.starts_with('{') {
        let value: Value = serde_json::from_str(raw)
            .map_err(|error| format!("invalid environment pairs JSON: {error}"))?;
        let mut pairs = Vec::new();
        match value {
            Value::Array(items) => {
                for item in items {
                    match item {
                        Value::Array(parts) if parts.len() == 2 => {
                            let name = parts[0].as_str().ok_or_else(|| {
                                "environment pair name must be a string".to_string()
                            })?;
                            let value = parts[1].as_str().ok_or_else(|| {
                                "environment pair value must be a string".to_string()
                            })?;
                            pairs.push((name.to_string(), value.to_string()));
                        }
                        Value::String(text) => {
                            let (name, value) = text.split_once('=').ok_or_else(|| {
                                format!("environment pair must be NAME=VALUE: {text}")
                            })?;
                            pairs.push((name.trim().to_string(), value.to_string()));
                        }
                        Value::Object(object) => {
                            let name = object
                                .get("name")
                                .or_else(|| object.get("key"))
                                .and_then(Value::as_str)
                                .ok_or_else(|| "environment pair name is required".to_string())?;
                            let value = object
                                .get("value")
                                .and_then(Value::as_str)
                                .ok_or_else(|| "environment pair value is required".to_string())?;
                            pairs.push((name.to_string(), value.to_string()));
                        }
                        _ => {
                            return Err(
                                "environment pairs must be [name, value] entries".to_string()
                            );
                        }
                    }
                }
            }
            Value::Object(object) => {
                for (name, value) in object {
                    let value = value
                        .as_str()
                        .ok_or_else(|| format!("environment value for {name} must be a string"))?;
                    pairs.push((name, value.to_string()));
                }
            }
            _ => return Err("environment pairs must be a JSON array or object".to_string()),
        }
        return Ok(pairs);
    }
    let mut pairs = Vec::new();
    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (name, value) = line
            .split_once('=')
            .ok_or_else(|| format!("environment pair must be NAME=VALUE: {line}"))?;
        pairs.push((name.trim().to_string(), value.to_string()));
    }
    Ok(pairs)
}

fn parse_project_scripts(raw: &str) -> Result<Vec<ProjectScript>, String> {
    let value: Value = serde_json::from_str(raw)
        .map_err(|error| format!("invalid project scripts JSON: {error}"))?;
    let array = match value {
        Value::Array(items) => items,
        Value::Object(mut object) => match object.remove("items") {
            Some(Value::Array(items)) => items,
            _ => return Err("project scripts must be an array or an object with items".to_string()),
        },
        _ => return Err("project scripts must be an array".to_string()),
    };
    serde_json::from_value::<Vec<ProjectScript>>(Value::Array(array))
        .map_err(|error| format!("invalid project script: {error}"))
}

fn error_json(message: impl Into<String>) -> String {
    json!({"ok": false, "error": message.into()}).to_string()
}

fn ok_json<T: Serialize>(value: T) -> String {
    match serde_json::to_value(value) {
        Ok(mut value) => {
            if let Some(object) = value.as_object_mut() {
                object.insert("ok".to_string(), json!(true));
            }
            value.to_string()
        }
        Err(error) => error_json(error.to_string()),
    }
}

fn escape_html(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

fn html_document(title: &str, markdown: &str) -> String {
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n<style>body{{font-family:system-ui,-apple-system,sans-serif;max-width:900px;margin:2rem auto;padding:0 1rem;line-height:1.5;color:#1f2328;background:#fff}}pre{{white-space:pre-wrap;word-break:break-word;font-family:ui-monospace,SFMono-Regular,Menlo,monospace;font-size:0.9rem}}</style>\n</head>\n<body>\n<h1>{}</h1>\n<pre>{}</pre>\n</body>\n</html>\n",
        escape_html(title),
        escape_html(title),
        escape_html(markdown)
    )
}

fn export_filename(title: &str, id: &str, extension: &str) -> String {
    let base: String = title
        .trim()
        .chars()
        .take(60)
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '_' {
                character
            } else {
                '-'
            }
        })
        .collect();
    let base = base.trim_matches('-');
    let base = if base.is_empty() { id } else { base };
    format!("{base}.{extension}")
}

fn write_atomic_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "destination has no file name",
            )
        })?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let temp = parent.join(format!(".{name}.{}-{nanos}.tmp", std::process::id()));
    std::fs::write(&temp, bytes)?;
    if let Err(error) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(error);
    }
    Ok(())
}

fn host_error_json(error: HostError) -> String {
    let (code, details) = match &error {
        HostError::SessionNotFound(_) => (Some("session_not_found"), None),
        HostError::AmbiguousSession(_) => (Some("ambiguous_session"), None),
        HostError::SessionBusy(_) => (Some("session_busy"), None),
        HostError::Rewind(error) => (Some(error.code), error.details.clone()),
        _ => (None, None),
    };
    let mut value = json!({"ok": false, "error": error.to_string()});
    if let Some(code) = code {
        value["code"] = json!(code);
    }
    if let Some(details) = details {
        value["details"] = details;
    }
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dot_code_host::{ApiLogin, ProviderKind};
    use serde_json::{Value, json};
    use std::fs;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::thread;
    use std::time::{Duration, Instant};

    fn read_snapshot(workbench: &Core) -> Value {
        let raw = {
            let state = lock_state(&workbench.state);
            snapshot_json(&state)
        };
        serde_json::from_str(&raw).unwrap()
    }

    fn wait_for(workbench: &Core, condition: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let snapshot = read_snapshot(workbench);
            if condition(&snapshot) {
                return snapshot;
            }
            assert!(Instant::now() < deadline, "timed out with {snapshot}");
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn session_management_and_output_reads_use_isolated_host_data() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        fs::create_dir_all(work.path().join(".git")).unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let mut workbench = Core::with_host(Ok(host));

        workbench.refresh();
        let initial_meta = read_snapshot(&workbench);
        assert!(
            initial_meta["profiles"]
                .as_array()
                .unwrap()
                .iter()
                .any(|profile| profile["name"] == "openai" && profile["builtIn"] == true)
        );
        assert_eq!(initial_meta["trusted"], false);
        assert_eq!(initial_meta["currentProject"]["cwd"], "");
        assert!(initial_meta["sessions"].as_array().unwrap().is_empty());

        let inspected: Value =
            serde_json::from_str(&workbench.inspect_dir(work.path().display().to_string()))
                .unwrap();
        assert_eq!(inspected["ok"], true);
        assert_eq!(inspected["exists"], true);
        assert!(inspected["branch"].is_null());
        assert_eq!(inspected["trusted"], false);
        let cwd = work.path().canonicalize().unwrap().display().to_string();
        let added: Value =
            serde_json::from_str(&workbench.add_project(work.path().display().to_string()))
                .unwrap();
        assert_eq!(added["ok"], true);
        assert_eq!(added["cwd"], cwd);
        let project_snapshot = read_snapshot(&workbench);
        assert_eq!(project_snapshot["currentProject"]["cwd"], cwd);
        assert_eq!(project_snapshot["trusted"], false);
        assert_eq!(project_snapshot["projects"].as_array().unwrap().len(), 1);
        assert!(project_snapshot["sessions"].as_array().unwrap().is_empty());

        let trusted: Value =
            serde_json::from_str(&workbench.trust_project(work.path().display().to_string()))
                .unwrap();
        assert_eq!(trusted["ok"], true);
        let trusted_snapshot = read_snapshot(&workbench);
        assert_eq!(trusted_snapshot["trusted"], true);
        assert_eq!(trusted_snapshot["projects"][0]["trusted"], true);
        let inspected: Value =
            serde_json::from_str(&workbench.inspect_dir(work.path().display().to_string()))
                .unwrap();
        assert_eq!(inspected["trusted"], true);

        let saved: Value = serde_json::from_str(
            &workbench.save_api_key("openai".to_string(), "offline-openai-key".to_string()),
        )
        .unwrap();
        assert_eq!(saved["ok"], true);
        let after_key = read_snapshot(&workbench);
        let openai = after_key["profiles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|profile| profile["name"] == "openai")
            .unwrap();
        assert_eq!(openai["credentialKind"], "saved");
        assert_eq!(openai["credentialReady"], true);
        assert!(!after_key.to_string().contains("offline-openai-key"));

        let defaulted: Value =
            serde_json::from_str(&workbench.set_default_connection("openai".to_string())).unwrap();
        assert_eq!(defaulted["ok"], true);
        assert_eq!(
            read_snapshot(&workbench)["profiles"]
                .as_array()
                .unwrap()
                .iter()
                .find(|profile| profile["name"] == "openai")
                .unwrap()["default"],
            true
        );

        assert!(workbench.new_chat(work.path().display().to_string()));
        let empty_chat = read_snapshot(&workbench);
        assert!(empty_chat["activeId"].is_null());
        assert!(empty_chat["sessions"].as_array().unwrap().is_empty());
        assert_eq!(empty_chat["title"], "NEW CHAT");
        assert_eq!(empty_chat["currentProject"]["cwd"], cwd);
        assert_eq!(empty_chat["recentDirs"][0], cwd);

        let created = workbench
            .host
            .as_ref()
            .unwrap()
            .create_session(Path::new(&cwd))
            .unwrap();
        workbench.refresh();
        assert!(workbench.select(created.id.clone()));
        let initial = read_snapshot(&workbench);
        assert_eq!(initial["activeId"], created.id);
        assert_eq!(initial["trusted"], true);
        assert_eq!(initial["model"], "gpt-6.1-sol");
        assert_eq!(initial["connection"], "openai");
        assert_eq!(initial["recentDirs"][0], cwd);
        assert_eq!(initial["sessions"][0]["cwd"], cwd);
        let id = initial["activeId"].as_str().unwrap().to_string();
        let switched: Value = serde_json::from_str(
            &workbench.select_model("openai".to_string(), "gpt-test-model".to_string()),
        )
        .unwrap();
        assert_eq!(switched["ok"], true);
        let updated = read_snapshot(&workbench);
        assert_eq!(updated["model"], "gpt-test-model");
        assert_eq!(updated["sessions"][0]["model"], "gpt-test-model");
        let output = home
            .path()
            .join("sessions")
            .join(&id)
            .join("outputs")
            .join("full.txt");
        let content = "    indented\n  another line\nlast line\n";
        fs::write(&output, content).unwrap();

        let mut offset = 0;
        let mut gathered = String::new();
        loop {
            let raw = workbench.load_output(output.display().to_string(), offset, 7);
            let chunk: Value = serde_json::from_str(&raw).unwrap();
            assert_eq!(chunk["ok"], true);
            let text = chunk["text"].as_str().unwrap();
            assert!(text.len() <= 7);
            gathered.push_str(text);
            offset = chunk["nextOffset"].as_u64().unwrap();
            if chunk["eof"].as_bool().unwrap() {
                break;
            }
        }
        assert_eq!(gathered, content);

        let long_title = "A renamed session title that stays readable";
        assert!(workbench.rename_session(id.clone(), long_title.to_string()));
        assert_eq!(
            read_snapshot(&workbench)["title"].as_str(),
            Some(long_title)
        );
        assert!(workbench.set_query("renamed".to_string()));
        let filtered = read_snapshot(&workbench);
        assert_eq!(filtered["sessions"].as_array().unwrap().len(), 1);
        assert_eq!(filtered["totalSessions"].as_u64(), Some(1));
        assert!(workbench.set_query("missing".to_string()));
        assert!(
            read_snapshot(&workbench)["sessions"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        workbench.set_query(String::new());

        assert!(workbench.delete_session(id.clone()));
        assert!(home.path().join("trash").join(&id).is_dir());
        let deleted = read_snapshot(&workbench);
        assert!(deleted["activeId"].is_null());
        assert!(deleted["sessions"].as_array().unwrap().is_empty());
    }

    #[test]
    fn projects_group_chats_by_cwd_show_branches_and_archive_sessions() {
        let (api_base, server) = start_text_server();
        let home = tempfile::tempdir().unwrap();
        let alpha = tempfile::tempdir().unwrap();
        let beta = tempfile::tempdir().unwrap();
        for (dir, branch) in [
            (alpha.path(), "feature/alpha"),
            (beta.path(), "release/beta"),
        ] {
            assert!(
                std::process::Command::new("git")
                    .arg("-C")
                    .arg(dir)
                    .args(["init", "-q"])
                    .status()
                    .unwrap()
                    .success()
            );
            let target = format!("refs/heads/{branch}");
            assert!(
                std::process::Command::new("git")
                    .arg("-C")
                    .arg(dir)
                    .args(["symbolic-ref", "HEAD", &target])
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let host = Host::at(home.path().to_path_buf()).unwrap();
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "offline-test-secret".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some(api_base),
            model: Some("test-model".to_string()),
            api_key_env: Some("DOT_CODE_UI_TEST_KEY".to_string()),
        })
        .unwrap();
        let mut workbench = Core::with_host(Ok(host));
        workbench.refresh();

        let alpha_cwd = alpha.path().canonicalize().unwrap().display().to_string();
        let beta_cwd = beta.path().canonicalize().unwrap().display().to_string();
        let added: Value = serde_json::from_str(&workbench.add_project(alpha_cwd.clone())).unwrap();
        assert_eq!(added["ok"], true);
        let project = read_snapshot(&workbench);
        assert_eq!(project["projects"].as_array().unwrap().len(), 1);
        assert_eq!(project["projects"][0]["cwd"], alpha_cwd);
        assert_eq!(project["projects"][0]["branch"], "feature/alpha");
        assert!(project["sessions"].as_array().unwrap().is_empty());

        assert!(workbench.new_chat(alpha_cwd.clone()));
        assert!(
            workbench
                .host
                .as_ref()
                .unwrap()
                .sessions()
                .unwrap()
                .is_empty()
        );
        assert!(workbench.send("First project task".to_string(), Vec::new()));
        let sent = wait_for(&workbench, |snapshot| {
            snapshot["running"] == false && snapshot["sessions"].as_array().unwrap().len() == 1
        });
        server.join().unwrap();
        assert_eq!(sent["title"], "First project task");
        assert_eq!(sent["sessions"][0]["cwd"], alpha_cwd);
        assert_eq!(sent["sessions"][0]["branch"], "feature/alpha");
        assert_eq!(sent["projects"][0]["branch"], "feature/alpha");
        assert_eq!(sent["projects"][0]["sessions"].as_array().unwrap().len(), 1);
        let id = sent["activeId"].as_str().unwrap().to_string();

        let added: Value = serde_json::from_str(&workbench.add_project(beta_cwd.clone())).unwrap();
        assert_eq!(added["ok"], true);
        let switched = read_snapshot(&workbench);
        assert_eq!(switched["currentProject"]["cwd"], beta_cwd);
        assert_eq!(switched["projects"].as_array().unwrap().len(), 1);
        assert_eq!(switched["projects"][0]["branch"], "release/beta");
        assert!(switched["sessions"].as_array().unwrap().is_empty());

        assert!(workbench.set_all_sessions(true));
        let all = read_snapshot(&workbench);
        let projects = all["projects"].as_array().unwrap();
        assert_eq!(projects.len(), 2);
        let alpha_project = projects
            .iter()
            .find(|project| project["cwd"] == alpha_cwd)
            .unwrap();
        assert_eq!(alpha_project["sessions"][0]["id"], id);

        assert!(workbench.set_query("first project".to_string()));
        let filtered = read_snapshot(&workbench);
        assert_eq!(filtered["projects"].as_array().unwrap().len(), 1);
        assert_eq!(filtered["projects"][0]["cwd"], alpha_cwd);
        assert!(workbench.set_query(String::new()));

        assert!(workbench.select(id.clone()));
        assert!(workbench.archive_session(id.clone()));
        let archived = read_snapshot(&workbench);
        assert!(archived["activeId"].is_null());
        assert!(
            archived["sessions"]
                .as_array()
                .unwrap()
                .iter()
                .all(|session| session["id"] != id)
        );
        assert!(workbench.host.as_ref().unwrap().sessions().unwrap()[0].archived);

        assert!(workbench.set_archived_view(true));
        let archived_view = read_snapshot(&workbench);
        assert_eq!(archived_view["projects"].as_array().unwrap().len(), 1);
        assert_eq!(archived_view["projects"][0]["cwd"], alpha_cwd);
        assert_eq!(archived_view["sessions"][0]["archived"], true);
        assert!(workbench.select(id.clone()));
        assert_eq!(read_snapshot(&workbench)["activeArchived"], true);
        assert!(workbench.restore_session(id.clone()));
        let restored = read_snapshot(&workbench);
        assert_eq!(restored["archivedView"], false);
        assert_eq!(restored["activeArchived"], false);
        assert_eq!(restored["activeId"], id);
        assert!(
            restored["sessions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|session| session["id"] == id && session["archived"] == false)
        );

        assert!(workbench.set_all_sessions(false));
        assert_eq!(read_snapshot(&workbench)["projects"][0]["cwd"], alpha_cwd);
        assert!(workbench.delete_session(id.clone()));
        assert!(home.path().join("trash").join(&id).is_dir());
        assert!(
            read_snapshot(&workbench)["sessions"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn reasoning_deltas_merge_into_one_finished_thinking_event() {
        let (api_base, server) = start_reasoning_server();
        let home = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "offline-test-secret".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some(api_base),
            model: Some("test-model".to_string()),
            api_key_env: Some("DOT_CODE_UI_TEST_KEY".to_string()),
        })
        .unwrap();
        let mut workbench = Core::with_host(Ok(host));
        workbench.refresh();
        assert!(workbench.new_chat(String::new()));
        assert!(workbench.send("Think".to_string(), Vec::new()));
        let snapshot = wait_for(&workbench, |snapshot| {
            snapshot["running"] == false
                && snapshot["events"]
                    .as_array()
                    .is_some_and(|events| events.iter().any(|event| event["text"] == "Answer"))
        });
        let events = snapshot["events"].as_array().unwrap();
        let thinking: Vec<&Value> = events
            .iter()
            .filter(|event| event["kind"] == "thinking")
            .collect();
        assert_eq!(thinking.len(), 1);
        assert_eq!(thinking[0]["text"], "First second");
        assert_eq!(thinking[0]["streaming"], false);
        server.join().unwrap();
    }

    #[test]
    fn projectless_conversations_use_workspaces_and_stay_out_of_projects() {
        let (api_base, server) = start_text_server();
        let home = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "offline-test-secret".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some(api_base),
            model: Some("test-model".to_string()),
            api_key_env: Some("DOT_CODE_UI_TEST_KEY".to_string()),
        })
        .unwrap();
        let mut workbench = Core::with_host(Ok(host));
        workbench.refresh();
        assert!(workbench.new_chat(String::new()));
        let draft = read_snapshot(&workbench);
        assert!(draft["activeId"].is_null());
        assert_eq!(draft["currentProject"]["cwd"], "");
        assert!(draft["recentDirs"].as_array().unwrap().is_empty());
        assert!(workbench.send("Projectless task".to_string(), Vec::new()));
        let sent = wait_for(&workbench, |snapshot| {
            snapshot["running"] == false && snapshot["sessions"].as_array().unwrap().len() == 1
        });
        server.join().unwrap();
        let id = sent["activeId"].as_str().unwrap().to_string();
        let expected = home.path().join("workspaces").join(&id);
        assert_eq!(
            sent["sessions"][0]["cwd"].as_str().unwrap(),
            expected.canonicalize().unwrap().display().to_string()
        );
        assert!(expected.is_dir());
        assert_eq!(sent["sessions"][0]["noProject"], true);
        assert_eq!(sent["conversations"].as_array().unwrap().len(), 1);
        assert_eq!(sent["conversations"][0]["id"], id);
        assert!(sent["projects"].as_array().unwrap().is_empty());
        assert!(sent["projectCatalog"].as_array().unwrap().is_empty());
        assert!(sent["recentDirs"].as_array().unwrap().is_empty());
        assert_eq!(sent["currentProject"]["cwd"], "");

        let marker = expected.join("marker.txt");
        fs::write(&marker, "keep").unwrap();
        assert!(workbench.delete_session(id.clone()));
        assert!(home.path().join("trash").join(&id).is_dir());
        assert!(marker.is_file());
        let after_delete = read_snapshot(&workbench);
        assert!(after_delete["conversations"].as_array().unwrap().is_empty());
        assert!(after_delete["sessions"].as_array().unwrap().is_empty());

        let raw = workbench.create_session(String::new());
        let created: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(created["ok"], true);
        let after_create = read_snapshot(&workbench);
        assert_eq!(after_create["conversations"].as_array().unwrap().len(), 1);
        assert!(after_create["projects"].as_array().unwrap().is_empty());
        assert!(after_create["recentDirs"].as_array().unwrap().is_empty());
    }

    #[test]
    fn projectless_draft_and_conversation_stay_projectless_after_refresh_switch_and_delete() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let mut workbench = Core::with_host(Ok(host));
        workbench.refresh();
        let project_cwd = project.path().canonicalize().unwrap().display().to_string();
        let added: Value =
            serde_json::from_str(&workbench.add_project(project_cwd.clone())).unwrap();
        assert_eq!(added["ok"], true);
        assert_eq!(
            read_snapshot(&workbench)["currentProject"]["cwd"],
            project_cwd
        );

        assert!(workbench.new_chat(String::new()));
        let draft = read_snapshot(&workbench);
        assert!(draft["activeId"].is_null());
        assert_eq!(draft["currentProject"]["cwd"], "");
        assert_eq!(draft["currentProject"]["name"], "");
        assert_eq!(draft["cwd"], "");
        assert!(
            draft["recentDirs"]
                .as_array()
                .unwrap()
                .iter()
                .any(|dir| dir == project_cwd.as_str())
        );

        workbench.refresh();
        let refreshed = read_snapshot(&workbench);
        assert!(refreshed["activeId"].is_null());
        assert_eq!(refreshed["currentProject"]["cwd"], "");
        assert_eq!(refreshed["cwd"], "");
        assert!(workbench.set_all_sessions(true));
        let with_projects = read_snapshot(&workbench);
        assert_eq!(with_projects["currentProject"]["cwd"], "");
        assert!(
            with_projects["projects"]
                .as_array()
                .unwrap()
                .iter()
                .any(|project| project["cwd"] == project_cwd.as_str())
        );

        let raw = workbench.create_session(String::new());
        let created: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(created["ok"], true);
        let id = created["id"].as_str().unwrap().to_string();
        workbench.refresh();
        let active = read_snapshot(&workbench);
        assert_eq!(active["activeId"], id);
        assert_eq!(active["currentProject"]["cwd"], "");
        assert_eq!(active["conversations"][0]["id"], id);
        assert_eq!(active["conversations"][0]["noProject"], true);

        assert!(workbench.new_chat(project_cwd.clone()));
        let project_draft = read_snapshot(&workbench);
        assert!(project_draft["activeId"].is_null());
        assert_eq!(project_draft["currentProject"]["cwd"], project_cwd);
        assert!(workbench.new_chat(String::new()));
        workbench.refresh();
        let draft_again = read_snapshot(&workbench);
        assert!(draft_again["activeId"].is_null());
        assert_eq!(draft_again["currentProject"]["cwd"], "");

        assert!(workbench.select(id.clone()));
        workbench.refresh();
        let selected = read_snapshot(&workbench);
        assert_eq!(selected["activeId"], id);
        assert_eq!(selected["currentProject"]["cwd"], "");
        assert_eq!(selected["conversations"][0]["id"], id);
        let workspace_cwd = selected["cwd"].as_str().unwrap().to_string();

        let forgotten: Value =
            serde_json::from_str(&workbench.forget_project(project_cwd.clone())).unwrap();
        assert_eq!(forgotten["ok"], true);
        let after_forget = read_snapshot(&workbench);
        assert_eq!(after_forget["activeId"], id);
        assert_eq!(after_forget["currentProject"]["cwd"], "");
        assert_eq!(after_forget["cwd"], workspace_cwd);

        assert!(workbench.delete_session(id.clone()));
        workbench.refresh();
        let after_delete = read_snapshot(&workbench);
        assert!(after_delete["activeId"].is_null());
        assert_eq!(after_delete["currentProject"]["cwd"], "");
        assert_eq!(after_delete["cwd"], "");
        assert!(after_delete["conversations"].as_array().unwrap().is_empty());
    }

    #[test]
    fn forgetting_a_missing_project_clears_sources_and_allows_readding_after_restore() {
        let home = tempfile::tempdir().unwrap();
        let base = tempfile::tempdir().unwrap();
        let project = base.path().join("project");
        fs::create_dir_all(&project).unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let session = host.create_session(&project).unwrap();
        host.set_trust(&project, true).unwrap();
        let cwd = session.cwd.clone();
        let stored: Value =
            serde_json::from_str(&fs::read_to_string(home.path().join("config.json")).unwrap())
                .unwrap();
        assert!(stored["projects"].as_object().unwrap().contains_key(&cwd));
        fs::remove_dir_all(&project).unwrap();

        let mut workbench = Core::with_host(Ok(host));
        workbench.refresh();
        let before = read_snapshot(&workbench);
        assert_eq!(before["currentProject"]["cwd"], cwd);
        assert_eq!(before["currentProject"]["exists"], false);
        assert!(
            before["projects"]
                .as_array()
                .unwrap()
                .iter()
                .any(|project| project["cwd"] == cwd && project["exists"] == false)
        );

        let forgotten: Value =
            serde_json::from_str(&workbench.forget_project(cwd.clone())).unwrap();
        assert_eq!(forgotten["ok"], true);
        let after = read_snapshot(&workbench);
        assert_ne!(after["currentProject"]["cwd"], cwd);
        assert!(after["projects"].as_array().unwrap().is_empty());
        assert!(after["projectCatalog"].as_array().unwrap().is_empty());
        assert_eq!(after["totalSessions"], 1);
        assert_eq!(
            workbench.host.as_ref().unwrap().sessions().unwrap().len(),
            1
        );

        assert!(workbench.set_all_sessions(true));
        let all_sessions = read_snapshot(&workbench);
        assert_eq!(all_sessions["totalSessions"], 1);
        assert!(all_sessions["projects"].as_array().unwrap().is_empty());
        assert!(
            all_sessions["projectCatalog"]
                .as_array()
                .unwrap()
                .is_empty()
        );

        let stored: Value =
            serde_json::from_str(&fs::read_to_string(home.path().join("config.json")).unwrap())
                .unwrap();
        assert!(stored["projects"].as_object().unwrap().is_empty());
        assert!(
            stored["ignored_projects"]
                .as_array()
                .unwrap()
                .iter()
                .any(|dir| dir == &cwd)
        );

        let host = Host::at(home.path().to_path_buf()).unwrap();
        let mut restarted = Core::with_host(Ok(host));
        restarted.refresh();
        let reloaded = read_snapshot(&restarted);
        assert!(reloaded["projects"].as_array().unwrap().is_empty());
        assert!(reloaded["projectCatalog"].as_array().unwrap().is_empty());

        fs::create_dir_all(Path::new(&cwd)).unwrap();
        let added: Value = serde_json::from_str(&restarted.add_project(cwd.clone())).unwrap();
        assert_eq!(added["ok"], true);
        let restored = read_snapshot(&restarted);
        assert_eq!(restored["currentProject"]["cwd"], cwd);
        assert_eq!(restored["currentProject"]["exists"], true);
        assert_eq!(restored["projects"][0]["cwd"], cwd);
        assert_eq!(restored["projects"][0]["exists"], true);
        assert!(
            restarted
                .host
                .as_ref()
                .unwrap()
                .ignored_projects()
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn projects_switch_refresh_branches_combine_archives_and_forget_recents() {
        let home = tempfile::tempdir().unwrap();
        let alpha = tempfile::tempdir().unwrap();
        let beta = tempfile::tempdir().unwrap();
        let gamma = tempfile::tempdir().unwrap();
        for (dir, branch) in [
            (alpha.path(), "feature/alpha"),
            (beta.path(), "release/beta"),
            (gamma.path(), "chore/gamma"),
        ] {
            assert!(
                std::process::Command::new("git")
                    .arg("-C")
                    .arg(dir)
                    .args(["init", "-q"])
                    .status()
                    .unwrap()
                    .success()
            );
            assert!(
                std::process::Command::new("git")
                    .arg("-C")
                    .arg(dir)
                    .args(["symbolic-ref", "HEAD", &format!("refs/heads/{branch}")])
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let alpha_cwd = alpha.path().canonicalize().unwrap().display().to_string();
        let beta_cwd = beta.path().canonicalize().unwrap().display().to_string();
        let gamma_cwd = gamma.path().canonicalize().unwrap().display().to_string();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let alpha_active = host.create_session(Path::new(&alpha_cwd)).unwrap();
        let alpha_archived = host.create_session(Path::new(&alpha_cwd)).unwrap();
        host.archive_session(&alpha_archived.id).unwrap();
        host.create_session(Path::new(&beta_cwd)).unwrap();
        let beta_archived = host.create_session(Path::new(&beta_cwd)).unwrap();
        host.archive_session(&beta_archived.id).unwrap();
        host.remember_dir(Path::new(&gamma_cwd)).unwrap();
        let mut workbench = Core::with_host(Ok(host));
        workbench.refresh();

        let selected: Value =
            serde_json::from_str(&workbench.select_project(alpha_cwd.clone())).unwrap();
        assert_eq!(selected["ok"], true);
        assert_eq!(selected["branch"], "feature/alpha");
        let alpha_view = read_snapshot(&workbench);
        assert_eq!(alpha_view["allSessions"], false);
        assert_eq!(alpha_view["currentProject"]["cwd"], alpha_cwd);
        assert_eq!(alpha_view["projects"].as_array().unwrap().len(), 1);
        assert_eq!(alpha_view["sessions"][0]["id"], alpha_active.id);
        assert_eq!(alpha_view["sessions"][0]["branch"], "feature/alpha");

        assert!(workbench.set_archived_view(true));
        let alpha_archived_view = read_snapshot(&workbench);
        assert_eq!(alpha_archived_view["projects"].as_array().unwrap().len(), 1);
        assert_eq!(alpha_archived_view["sessions"][0]["id"], alpha_archived.id);
        assert_eq!(alpha_archived_view["sessions"][0]["archived"], true);

        assert!(
            std::process::Command::new("git")
                .arg("-C")
                .arg(beta.path())
                .args(["symbolic-ref", "HEAD", "refs/heads/release/renamed"])
                .status()
                .unwrap()
                .success()
        );
        assert!(workbench.set_all_sessions(true));
        let all_archived = read_snapshot(&workbench);
        let archived_projects = all_archived["projects"].as_array().unwrap();
        assert_eq!(archived_projects.len(), 2);
        assert!(
            archived_projects
                .iter()
                .all(|project| project["cwd"] != gamma_cwd)
        );
        let beta_project = archived_projects
            .iter()
            .find(|project| project["cwd"] == beta_cwd)
            .unwrap();
        assert_eq!(beta_project["sessions"][0]["id"], beta_archived.id);

        let selected: Value =
            serde_json::from_str(&workbench.select_project(beta_cwd.clone())).unwrap();
        assert_eq!(selected["ok"], true);
        assert_eq!(selected["branch"], "release/renamed");
        let beta_view = read_snapshot(&workbench);
        assert_eq!(beta_view["allSessions"], false);
        assert_eq!(beta_view["archivedView"], true);
        assert_eq!(beta_view["activeId"], beta_archived.id);
        assert_eq!(beta_view["projects"].as_array().unwrap().len(), 1);
        assert_eq!(beta_view["projects"][0]["cwd"], beta_cwd);
        assert_eq!(beta_view["projects"][0]["branch"], "release/renamed");

        let selected: Value =
            serde_json::from_str(&workbench.select_project(gamma_cwd.clone())).unwrap();
        assert_eq!(selected["ok"], true);
        assert_eq!(
            read_snapshot(&workbench)["currentProject"]["cwd"],
            gamma_cwd
        );
        let forgotten: Value =
            serde_json::from_str(&workbench.forget_project(gamma_cwd.clone())).unwrap();
        assert_eq!(forgotten["ok"], true);
        assert!(workbench.set_all_sessions(true));
        let after_gamma = read_snapshot(&workbench);
        assert_eq!(after_gamma["totalSessions"], 4);
        assert_ne!(after_gamma["currentProject"]["cwd"], gamma_cwd);
        assert!(
            after_gamma["recentDirs"]
                .as_array()
                .unwrap()
                .iter()
                .all(|dir| dir != &gamma_cwd)
        );
        assert!(
            after_gamma["projects"]
                .as_array()
                .unwrap()
                .iter()
                .all(|project| project["cwd"] != gamma_cwd)
        );

        let forgotten: Value =
            serde_json::from_str(&workbench.forget_project(alpha_cwd.clone())).unwrap();
        assert_eq!(forgotten["ok"], true);
        let after_alpha = read_snapshot(&workbench);
        assert_eq!(after_alpha["totalSessions"], 4);
        assert!(
            after_alpha["projects"]
                .as_array()
                .unwrap()
                .iter()
                .any(|project| project["cwd"] == alpha_cwd)
        );
        assert_eq!(
            workbench.host.as_ref().unwrap().sessions().unwrap().len(),
            4
        );
        let sessions = after_alpha["sessions"].as_array().unwrap();
        assert!(
            sessions
                .iter()
                .any(|session| session["id"] == alpha_archived.id)
        );
        assert!(
            sessions
                .iter()
                .any(|session| session["id"] == beta_archived.id)
        );
    }

    fn read_request(stream: &mut std::net::TcpStream) -> String {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let mut data = Vec::new();
        let mut buffer = [0_u8; 4096];
        let mut body_start = None;
        let mut content_length = 0;
        loop {
            let read = stream.read(&mut buffer).unwrap_or(0);
            if read == 0 {
                break;
            }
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

    fn start_models_server(body: Value, delay_ms: u64) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            read_request(&mut stream);
            if delay_ms > 0 {
                thread::sleep(Duration::from_millis(delay_ms));
            }
            let body = body.to_string();
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        });
        (format!("http://{address}/v1"), handle)
    }

    fn start_sleep_server(requests: usize) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            for _ in 0..requests {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                read_request(&mut stream);
                let item = json!({
                    "type": "function_call",
                    "call_id": "call_sleep",
                    "name": "bash",
                    "arguments": json!({
                        "command": "sleep 30",
                        "description": "Wait for the long command"
                    })
                    .to_string()
                });
                let done = json!({"type": "response.output_item.done", "item": item});
                let completed = json!({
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
                let body = format!(
                    "event: response.output_item.done\ndata: {done}\n\nevent: response.completed\ndata: {completed}\n\n"
                );
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        (format!("http://{address}/v1"), handle)
    }

    fn sse_text_body(text: &str) -> String {
        let delta = json!({"type": "response.output_text.delta", "delta": text});
        let completed = json!({
            "type": "response.completed",
            "response": {"output": [], "usage": {"input_tokens": 5, "output_tokens": 2}}
        });
        format!(
            "event: response.output_text.delta\ndata: {delta}\n\nevent: response.completed\ndata: {completed}\n\n"
        )
    }

    fn sse_empty_body() -> String {
        let completed = json!({
            "type": "response.completed",
            "response": {"output": [], "usage": {"input_tokens": 5, "output_tokens": 0}}
        });
        format!("event: response.completed\ndata: {completed}\n\n")
    }

    fn write_sse(stream: &mut std::net::TcpStream, body: &str) {
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(response.as_bytes());
        let _ = stream.flush();
    }

    fn start_text_server() -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let request = read_request(&mut stream);
                let body = if request.contains("You name conversations") {
                    sse_empty_body()
                } else {
                    sse_text_body("OK")
                };
                write_sse(&mut stream, &body);
            }
        });
        (format!("http://{address}/v1"), handle)
    }

    type GatedTitleServer = (
        String,
        Arc<Mutex<Vec<String>>>,
        mpsc::Receiver<()>,
        mpsc::Sender<()>,
        thread::JoinHandle<()>,
    );

    fn start_gated_title_server(title_reply: &'static str) -> GatedTitleServer {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let captured = Arc::clone(&recorded);
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            captured.lock().unwrap().push(read_request(&mut stream));
            write_sse(&mut stream, &sse_text_body("Main reply"));
            let (mut stream, _) = listener.accept().unwrap();
            captured.lock().unwrap().push(read_request(&mut stream));
            started_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            let body = if title_reply.is_empty() {
                sse_empty_body()
            } else {
                sse_text_body(title_reply)
            };
            write_sse(&mut stream, &body);
        });
        (
            format!("http://{address}/v1"),
            recorded,
            started_rx,
            release_tx,
            handle,
        )
    }

    fn start_reasoning_server() -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            read_request(&mut stream);
            let body = concat!(
                "event: response.reasoning_summary_text.delta\n",
                "data: {\"type\":\"response.reasoning_summary_text.delta\",\"delta\":\"First \"}\n\n",
                "event: response.reasoning_summary_text.delta\n",
                "data: {\"type\":\"response.reasoning_summary_text.delta\",\"delta\":\"second\"}\n\n",
                "event: response.output_text.delta\n",
                "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Answer\"}\n\n",
                "event: response.completed\n",
                "data: {\"type\":\"response.completed\",\"response\":{\"output\":[],\"usage\":{\"input_tokens\":5,\"output_tokens\":4}}}\n\n"
            );
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        });
        (format!("http://{address}/v1"), handle)
    }

    fn start_bash_then_text_server(
        command: &str,
        description: &str,
    ) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let command = command.to_string();
        let description = description.to_string();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            read_request(&mut stream);
            let item = json!({
                "type": "function_call",
                "call_id": "call_edit",
                "name": "bash",
                "arguments": json!({
                    "command": command,
                    "description": description
                })
                .to_string()
            });
            let done = json!({"type": "response.output_item.done", "item": item});
            let completed = json!({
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
            let body = format!(
                "event: response.output_item.done\ndata: {done}\n\nevent: response.completed\ndata: {completed}\n\n"
            );
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
            drop(stream);
            let (mut stream, _) = listener.accept().unwrap();
            read_request(&mut stream);
            let body = concat!(
                "event: response.output_text.delta\n",
                "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Done.\"}\n\n",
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
        (format!("http://{address}/v1"), handle)
    }

    fn start_pause_server(command: &str) -> (String, Arc<Mutex<String>>, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let recorded = Arc::new(Mutex::new(String::new()));
        let captured = Arc::clone(&recorded);
        let command = command.to_string();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            read_request(&mut stream);
            let item = json!({
                "type": "function_call",
                "call_id": "call_pause",
                "name": "bash",
                "arguments": json!({
                    "command": command,
                    "description": "Pause briefly"
                })
                .to_string()
            });
            let done = json!({"type": "response.output_item.done", "item": item});
            let completed = json!({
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
            let body = format!(
                "event: response.output_item.done\ndata: {done}\n\nevent: response.completed\ndata: {completed}\n\n"
            );
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
            drop(stream);
            let (mut stream, _) = listener.accept().unwrap();
            *captured.lock().unwrap() = read_request(&mut stream);
            let body = concat!(
                "event: response.output_text.delta\n",
                "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Steered.\"}\n\n",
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
        (format!("http://{address}/v1"), recorded, handle)
    }

    const PNG_BYTES: [u8; 68] = [
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 4,
        0, 0, 0, 181, 28, 12, 2, 0, 0, 0, 11, 73, 68, 65, 84, 120, 218, 99, 100, 96, 0, 0, 0, 6, 0,
        2, 48, 129, 208, 47, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];

    #[test]
    fn attached_images_are_inspected_and_sent_through_the_host() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let recorded = Arc::new(Mutex::new(String::new()));
        let captured = Arc::clone(&recorded);
        let handle = thread::spawn(move || {
            for index in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let request = read_request(&mut stream);
                let body = if index == 0 {
                    *captured.lock().unwrap() = request;
                    sse_text_body("Image described")
                } else {
                    sse_empty_body()
                };
                write_sse(&mut stream, &body);
            }
        });
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        fs::write(work.path().join("shot.png"), PNG_BYTES).unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "test-key".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some(format!("http://{address}/v1")),
            model: Some("test-model".to_string()),
            api_key_env: Some("DOT_CODE_UI_TEST_KEY".to_string()),
        })
        .unwrap();
        let mut workbench = Core::with_host(Ok(host));
        workbench.refresh();
        assert!(workbench.new_chat(work.path().display().to_string()));

        let inspected: Value =
            serde_json::from_str(&workbench.inspect_image("shot.png".to_string())).unwrap();
        assert_eq!(inspected["ok"], true);
        assert_eq!(inspected["image"]["name"], "shot.png");
        assert_eq!(inspected["image"]["mime"], "image/png");
        assert_eq!(inspected["image"]["bytes"], 68);
        assert_eq!(inspected["image"]["resized"], false);
        assert!(
            inspected["image"]["path"]
                .as_str()
                .unwrap()
                .ends_with("shot.png")
        );
        let missing: Value =
            serde_json::from_str(&workbench.inspect_image("missing.png".to_string())).unwrap();
        assert_eq!(missing["ok"], false);

        assert!(workbench.send("describe this".to_string(), vec!["shot.png".to_string()]));
        let done = wait_for(&workbench, |snapshot| {
            snapshot["status"] == "completed" && snapshot["running"] == false
        });
        let user = done["events"]
            .as_array()
            .unwrap()
            .iter()
            .find(|event| event["kind"] == "user")
            .unwrap();
        assert_eq!(user["images"].as_array().unwrap().len(), 1);
        assert_eq!(user["images"][0]["name"], "shot.png");
        assert_eq!(user["images"][0]["mime"], "image/png");
        let body = recorded.lock().unwrap().clone();
        assert!(body.contains("\"input_image\""));
        assert!(body.contains("data:image/png;base64,"));
        handle.join().unwrap();
    }

    #[test]
    fn steering_accepts_images_at_the_next_step() {
        let (api_base, recorded, server) = start_pause_server("sleep 1");
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        fs::write(work.path().join("shot.png"), PNG_BYTES).unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "offline-secret".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some(api_base),
            model: Some("test-model".to_string()),
            api_key_env: None,
        })
        .unwrap();
        let mut workbench = Core::with_host(Ok(host));
        assert!(workbench.refresh().starts_with('{'));
        assert!(workbench.new_chat(work.path().display().to_string()));
        assert!(workbench.send("first task".to_string(), Vec::new()));
        wait_for(&workbench, |snapshot| {
            snapshot["running"] == true
                && snapshot["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|event| event["kind"] == "tool" && event["running"] == true)
        });
        let image = work.path().join("shot.png").display().to_string();
        assert!(workbench.steer("steer image".to_string(), vec![image]));
        let done = wait_for(&workbench, |snapshot| snapshot["status"] == "completed");
        let user = done["events"]
            .as_array()
            .unwrap()
            .iter()
            .find(|event| event["kind"] == "user" && event["text"] == "steer image")
            .unwrap();
        assert_eq!(user["images"].as_array().unwrap().len(), 1);
        let body = recorded.lock().unwrap().clone();
        assert!(body.contains("steer image"));
        assert!(body.contains("\"input_image\""));
        assert!(body.contains("data:image/png;base64,"));
        server.join().unwrap();
    }

    #[test]
    fn retry_resends_with_images_and_rewinds_without_duplicate_history() {
        let (api_base, server) = start_sleep_server(2);
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        fs::write(work.path().join("shot.png"), PNG_BYTES).unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "offline-secret".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some(api_base),
            model: Some("test-model".to_string()),
            api_key_env: None,
        })
        .unwrap();
        let mut workbench = Core::with_host(Ok(host));
        assert!(workbench.refresh().starts_with('{'));
        assert!(workbench.new_chat(work.path().display().to_string()));
        let image = work.path().join("shot.png").display().to_string();
        assert!(workbench.send("describe the image".to_string(), vec![image]));
        wait_for(&workbench, |snapshot| {
            snapshot["running"] == true
                && snapshot["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|event| event["kind"] == "user")
        });
        assert!(workbench.cancel());
        let cancelled = wait_for(&workbench, |snapshot| snapshot["running"] == false);
        assert_eq!(cancelled["status"], "cancelled");
        let users_before = cancelled["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|event| event["kind"] == "user")
            .count();
        assert_eq!(users_before, 1);
        assert_eq!(
            cancelled["events"]
                .as_array()
                .unwrap()
                .iter()
                .find(|event| event["kind"] == "user")
                .unwrap()["images"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert!(workbench.retry());
        let resumed = wait_for(&workbench, |snapshot| {
            snapshot["running"] == true
                && snapshot["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|event| event["kind"] == "user")
                    .count()
                    == 1
        });
        let user = resumed["events"]
            .as_array()
            .unwrap()
            .iter()
            .find(|event| event["kind"] == "user")
            .unwrap();
        assert_eq!(user["text"], "describe the image");
        assert_eq!(user["images"].as_array().unwrap().len(), 1);
        assert!(workbench.shutdown());
        wait_for(&workbench, |snapshot| snapshot["running"] == false);
        server.join().unwrap();
    }

    #[test]
    fn cancellation_stops_the_host_run_and_reports_cancelled() {
        let (api_base, server) = start_sleep_server(1);
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "offline-test-secret".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some(api_base),
            model: Some("test-model".to_string()),
            api_key_env: Some("DOT_CODE_UI_TEST_KEY".to_string()),
        })
        .unwrap();
        let mut workbench = Core::with_host(Ok(host));
        assert!(workbench.refresh().starts_with('{'));
        assert!(workbench.new_chat(work.path().display().to_string()));
        assert!(workbench.send("run a long command".to_string(), Vec::new()));

        let started = wait_for(&workbench, |snapshot| {
            snapshot["events"].as_array().unwrap().iter().any(|event| {
                event["kind"] == "tool"
                    && event["command"] == "sleep 30"
                    && event["description"] == "Wait for the long command"
                    && event["running"] == true
            })
        });
        assert_eq!(started["status"].as_str(), Some("running"));
        assert!(workbench.cancel());

        let finished = wait_for(&workbench, |snapshot| snapshot["running"] == false);
        assert_eq!(finished["status"].as_str(), Some("cancelled"));
        assert_eq!(finished["cancelling"], false);
        assert!(finished["error"].is_null());
        assert!(
            finished["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|event| event["kind"] == "tool" && event["status"] == "cancelled")
        );
        let sessions = workbench.host.as_ref().unwrap().sessions().unwrap();
        assert_eq!(sessions[0].status, "cancelled");
        assert!(!workbench.cancel());
        server.join().unwrap();
    }

    #[test]
    fn background_runs_survive_new_chat_and_selection_and_cancel_by_session_id() {
        let (api_base, server) = start_sleep_server(1);
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "offline-secret".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some(api_base),
            model: Some("test-model".to_string()),
            api_key_env: None,
        })
        .unwrap();
        let mut workbench = Core::with_host(Ok(host));
        assert!(workbench.refresh().starts_with('{'));
        assert!(workbench.set_all_sessions(true));
        assert!(workbench.new_chat(work.path().display().to_string()));
        assert!(workbench.send("background task".to_string(), Vec::new()));
        let started = wait_for(&workbench, |snapshot| {
            snapshot["running"] == true
                && snapshot["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|event| event["kind"] == "tool" && event["running"] == true)
        });
        let session_id = started["activeId"].as_str().unwrap().to_string();

        assert!(workbench.new_chat(String::new()));
        let cleared = read_snapshot(&workbench);
        assert_eq!(cleared["activeId"], Value::Null);
        assert_eq!(cleared["running"], false);
        assert_eq!(cleared["busy"], true);
        assert!(
            cleared["sessions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|session| session["id"] == session_id && session["running"] == true)
        );

        assert!(workbench.select(session_id.clone()));
        let selected = read_snapshot(&workbench);
        assert_eq!(selected["running"], true);
        assert_eq!(selected["status"], "running");
        assert_eq!(selected["events"].as_array().unwrap().len(), 2);

        assert!(workbench.new_chat(work.path().display().to_string()));
        assert_eq!(read_snapshot(&workbench)["activeId"], Value::Null);
        assert!(!workbench.cancel_session("missing-session".to_string()));
        assert!(workbench.cancel_session(session_id.clone()));
        let finished = wait_for(&workbench, |snapshot| snapshot["busy"] == false);
        assert_eq!(finished["activeId"], Value::Null);
        assert!(
            finished["sessions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|session| session["id"] == session_id && session["status"] == "cancelled")
        );
        server.join().unwrap();
    }

    #[test]
    fn concurrent_sessions_run_in_parallel_and_cancel_independently() {
        let (api_base, server) = start_sleep_server(2);
        let home = tempfile::tempdir().unwrap();
        let work_a = tempfile::tempdir().unwrap();
        let work_b = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "offline-secret".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some(api_base),
            model: Some("test-model".to_string()),
            api_key_env: None,
        })
        .unwrap();
        let mut workbench = Core::with_host(Ok(host));
        assert!(workbench.refresh().starts_with('{'));
        assert!(workbench.set_all_sessions(true));

        assert!(workbench.new_chat(work_a.path().display().to_string()));
        assert!(workbench.send("first task".to_string(), Vec::new()));
        let first = wait_for(&workbench, |snapshot| {
            snapshot["running"] == true
                && snapshot["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|event| event["kind"] == "tool" && event["running"] == true)
        });
        let first_id = first["activeId"].as_str().unwrap().to_string();

        assert!(workbench.new_chat(work_b.path().display().to_string()));
        assert!(workbench.send("second task".to_string(), Vec::new()));
        let second = wait_for(&workbench, |snapshot| {
            snapshot["activeId"]
                .as_str()
                .is_some_and(|id| id != first_id)
                && snapshot["running"] == true
                && snapshot["busy"] == true
                && snapshot["sessions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|session| session["running"] == true)
                    .count()
                    == 2
        });
        let second_id = second["activeId"].as_str().unwrap().to_string();

        assert!(workbench.cancel_session(first_id.clone()));
        let after_first = wait_for(&workbench, |snapshot| {
            let sessions = snapshot["sessions"].as_array().unwrap();
            sessions
                .iter()
                .any(|session| session["id"] == first_id && session["status"] == "cancelled")
                && sessions
                    .iter()
                    .any(|session| session["id"] == second_id && session["running"] == true)
        });
        assert_eq!(after_first["activeId"], second_id.as_str());
        assert_eq!(after_first["running"], true);
        assert_eq!(after_first["busy"], true);
        assert_eq!(after_first["status"], "running");

        assert!(workbench.cancel_session(second_id.clone()));
        let done = wait_for(&workbench, |snapshot| snapshot["busy"] == false);
        assert_eq!(done["running"], false);
        assert!(
            done["sessions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|session| session["id"] == second_id && session["status"] == "cancelled")
        );
        server.join().unwrap();
    }

    #[test]
    fn running_session_stays_in_snapshot_when_scope_hides_its_project() {
        let (api_base, server) = start_sleep_server(1);
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "test-key".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some(api_base),
            model: Some("test-model".to_string()),
            api_key_env: None,
        })
        .unwrap();
        let mut workbench = Core::with_host(Ok(host));
        assert!(workbench.refresh().starts_with('{'));
        assert!(workbench.new_chat(work.path().display().to_string()));
        assert!(workbench.send("background task".to_string(), Vec::new()));
        let started = wait_for(&workbench, |snapshot| {
            snapshot["running"] == true
                && snapshot["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|event| event["kind"] == "tool" && event["running"] == true)
        });
        let session_id = started["activeId"].as_str().unwrap().to_string();

        assert!(workbench.new_chat(String::new()));
        let hidden = read_snapshot(&workbench);
        assert!(
            hidden["attentionSessions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|session| session["id"] == session_id && session["running"] == true)
        );
        assert!(
            hidden["sessions"]
                .as_array()
                .unwrap()
                .iter()
                .all(|session| session["id"] != session_id)
        );
        assert!(workbench.cancel_session(session_id));
        wait_for(&workbench, |snapshot| snapshot["busy"] == false);
        server.join().unwrap();
    }

    #[test]
    fn non_git_sessions_preview_and_rewind_files_and_conversation() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        fs::write(work.path().join("a.txt"), "original\n").unwrap();
        let (api_base, server) =
            start_bash_then_text_server("printf 'changed\\n' > a.txt", "Edit a.txt");
        let host = Host::at(home.path().to_path_buf()).unwrap();
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "offline-secret".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some(api_base),
            model: Some("test-model".to_string()),
            api_key_env: None,
        })
        .unwrap();
        let mut workbench = Core::with_host(Ok(host));
        assert!(workbench.refresh().starts_with('{'));
        assert!(workbench.new_chat(work.path().display().to_string()));
        assert!(workbench.send("edit the file".to_string(), Vec::new()));
        let done = wait_for(&workbench, |snapshot| {
            snapshot["running"] == false
                && snapshot["checkpoints"]
                    .as_array()
                    .is_some_and(|checkpoints| checkpoints.len() == 1)
        });
        assert_eq!(done["status"], "completed");
        assert_eq!(
            fs::read_to_string(work.path().join("a.txt")).unwrap(),
            "changed\n"
        );
        let session_id = done["activeId"].as_str().unwrap().to_string();
        let checkpoint_id = done["checkpoints"][0]["id"].as_str().unwrap().to_string();
        let preview: Value = serde_json::from_str(
            &workbench.preview_rewind_to_checkpoint(session_id.clone(), checkpoint_id.clone()),
        )
        .unwrap();
        assert_eq!(preview["ok"], true);
        assert_eq!(preview["preview"]["canRewind"], true);
        assert_eq!(preview["preview"]["files"][0]["path"], "a.txt");
        let rewound: Value = serde_json::from_str(&workbench.rewind_to_checkpoint(
            session_id.clone(),
            checkpoint_id.clone(),
            false,
        ))
        .unwrap();
        assert_eq!(rewound["ok"], true);
        assert_eq!(
            fs::read_to_string(work.path().join("a.txt")).unwrap(),
            "original\n"
        );
        let after = read_snapshot(&workbench);
        assert!(after["events"].as_array().unwrap().is_empty());
        server.join().unwrap();

        let (text_base, text_server) = start_text_server();
        let home2 = tempfile::tempdir().unwrap();
        let work2 = tempfile::tempdir().unwrap();
        fs::write(work2.path().join("a.txt"), "keep\n").unwrap();
        let host2 = Host::at(home2.path().to_path_buf()).unwrap();
        host2
            .login_api(ApiLogin {
                service: "local".to_string(),
                api_key: "offline-secret".to_string(),
                default: true,
                provider: Some(ProviderKind::Responses),
                api_base: Some(text_base),
                model: Some("test-model".to_string()),
                api_key_env: None,
            })
            .unwrap();
        let mut plain = Core::with_host(Ok(host2));
        assert!(plain.refresh().starts_with('{'));
        assert!(plain.new_chat(work2.path().display().to_string()));
        assert!(plain.send("plain question".to_string(), Vec::new()));
        let done = wait_for(&plain, |snapshot| {
            snapshot["running"] == false
                && snapshot["checkpoints"]
                    .as_array()
                    .is_some_and(|checkpoints| checkpoints.len() == 1)
        });
        let session_id = done["activeId"].as_str().unwrap().to_string();
        let checkpoint_id = done["checkpoints"][0]["id"].as_str().unwrap().to_string();
        let preview: Value = serde_json::from_str(
            &plain.preview_rewind_to_checkpoint(session_id.clone(), checkpoint_id.clone()),
        )
        .unwrap();
        assert_eq!(preview["ok"], true);
        assert_eq!(preview["preview"]["canRewind"], true);
        assert!(preview["preview"]["files"].as_array().unwrap().is_empty());
        let rewound: Value = serde_json::from_str(&plain.rewind_to_checkpoint_mode(
            session_id,
            checkpoint_id,
            false,
            false,
        ))
        .unwrap();
        assert_eq!(rewound["ok"], true);
        assert!(
            read_snapshot(&plain)["events"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        text_server.join().unwrap();
    }

    #[test]
    fn models_can_be_loaded_and_selected_on_the_active_session() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            read_request(&mut stream);
            let body =
                json!({"data": [{"id": "model-b", "display_name": "Model B"}, {"id": "model-a"}]})
                    .to_string();
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        });
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "offline-test-secret".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some(format!("http://{address}/v1")),
            model: Some("model-a".to_string()),
            api_key_env: Some("DOT_CODE_UI_TEST_KEY".to_string()),
        })
        .unwrap();
        let mut workbench = Core::with_host(Ok(host));
        assert!(workbench.refresh().starts_with('{'));
        assert!(
            workbench
                .add_project(work.path().display().to_string())
                .contains("\"ok\":true")
        );
        let created = workbench
            .host
            .as_ref()
            .unwrap()
            .create_session(work.path())
            .unwrap();
        workbench.refresh();
        assert!(workbench.select(created.id));
        assert!(workbench.load_models("local".to_string()));
        let loaded = wait_for(&workbench, |snapshot| {
            snapshot["models"]["loading"] == false
                && snapshot["models"]["models"]
                    .as_array()
                    .is_some_and(|models| models.len() == 2)
        });
        assert_eq!(loaded["models"]["error"], Value::Null);
        assert_eq!(loaded["models"]["models"][0]["id"], "model-b");
        assert_eq!(loaded["models"]["models"][0]["display_name"], "Model B");

        let selected: Value = serde_json::from_str(
            &workbench.select_model("local".to_string(), "model-b".to_string()),
        )
        .unwrap();
        assert_eq!(selected["ok"], true);
        let updated = read_snapshot(&workbench);
        assert_eq!(updated["model"], "model-b");
        assert_eq!(updated["sessions"][0]["model"], "model-b");
        assert_eq!(updated["connection"], "local");
        server.join().unwrap();
    }

    #[test]
    fn model_list_context_window_and_unknown_window_update_snapshot() {
        let (base, server) = start_models_server(
            json!({
                "data": [
                    {"id": "opencode-go/deepseek-v4.1-flash-eco-1214", "context_window": 1_048_000},
                    {"id": "opencode-go/other-model", "context_window": 200_000},
                    {"id": "vendor/unknown-model"}
                ]
            }),
            0,
        );
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "offline-key".to_string(),
            default: true,
            provider: Some(ProviderKind::Chat),
            api_base: Some(format!("{base}/v1")),
            model: Some("opencode-go/deepseek-v4.1-flash-eco-1214".to_string()),
            api_key_env: Some("DOT_CODE_WINDOW_TEST_KEY".to_string()),
        })
        .unwrap();
        let created = host.create_session(work.path()).unwrap();
        let mut workbench = Core::with_host(Ok(host));
        assert!(workbench.refresh().starts_with('{'));
        assert!(workbench.select(created.id.clone()));
        let initial = read_snapshot(&workbench);
        assert_eq!(initial["contextWindow"], 128_000);

        assert!(workbench.load_models("local".to_string()));
        let loaded = wait_for(&workbench, |snapshot| {
            snapshot["models"]["connection"] == "local"
                && snapshot["models"]["loading"] == false
                && snapshot["models"]["models"]
                    .as_array()
                    .is_some_and(|models| models.len() == 3)
        });
        assert_eq!(loaded["models"]["models"][0]["context_window"], 1_048_000);

        let selected: Value = serde_json::from_str(&workbench.select_model(
            "local".to_string(),
            "opencode-go/deepseek-v4.1-flash-eco-1214".to_string(),
        ))
        .unwrap();
        assert_eq!(selected["ok"], true);
        assert_eq!(read_snapshot(&workbench)["contextWindow"], 1_048_000);
        let switched: Value = serde_json::from_str(
            &workbench.select_model("local".to_string(), "opencode-go/other-model".to_string()),
        )
        .unwrap();
        assert_eq!(switched["ok"], true);
        assert_eq!(read_snapshot(&workbench)["contextWindow"], 200_000);
        let unknown: Value = serde_json::from_str(
            &workbench.select_model("local".to_string(), "vendor/unknown-model".to_string()),
        )
        .unwrap();
        assert_eq!(unknown["ok"], true);
        let after_unknown = read_snapshot(&workbench);
        assert_eq!(after_unknown["contextWindow"], Value::Null);

        let sessions = workbench.host.as_ref().unwrap().sessions().unwrap();
        let meta = sessions.iter().find(|meta| meta.id == created.id).unwrap();
        assert_eq!(meta.context_window, None);
        assert_eq!(meta.context_window_source, None);
        server.join().unwrap();
    }

    #[test]
    fn draft_model_probe_loads_models_without_saving_connection_or_secrets() {
        let (base, server) = start_models_server(
            json!({
                "data": [
                    {"id": "draft-model", "reasoning_efforts": ["high", "low"]},
                    {"id": "gpt-4o-mini"}
                ]
            }),
            0,
        );
        let home = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let mut workbench = Core::with_host(Ok(host));
        assert!(workbench.refresh().starts_with('{'));
        let draft = json!({
            "provider": "openai-chat",
            "apiBase": format!("{base}/v1"),
            "apiKey": "draft-secret-key",
            "apiKeyEnv": null,
            "headers": {"X-Draft": "header-secret"},
            "requestExtra": {"temperature": 0.2}
        })
        .to_string();
        let request: u64 = workbench
            .probe_models("draft:add:1".to_string(), draft)
            .parse()
            .unwrap();
        assert!(request > 0);
        let loaded = wait_for(&workbench, |snapshot| {
            snapshot["modelProbes"]["draft:add:1"]["loading"] == false
        });
        let entry = &loaded["modelProbes"]["draft:add:1"];
        assert_eq!(entry["request"].as_u64(), Some(request));
        assert_eq!(entry["error"], Value::Null);
        let models = entry["models"].as_array().unwrap();
        let draft_model = models
            .iter()
            .find(|model| model["id"] == "draft-model")
            .unwrap();
        assert_eq!(draft_model["reasoning_efforts"], json!(["low", "high"]));
        let context = models
            .iter()
            .find(|model| model["id"] == "gpt-4o-mini")
            .unwrap();
        assert_eq!(context["context_window"], 128_000);
        assert_eq!(loaded["models"]["connection"], "");
        assert_eq!(loaded["models"]["models"], json!([]));
        assert!(!loaded.to_string().contains("draft-secret-key"));
        assert!(!loaded.to_string().contains("header-secret"));
        for secret in ["draft-secret-key", "header-secret"] {
            for name in ["config.json", "auth.json"] {
                let path = home.path().join(name);
                if path.exists() {
                    assert!(!fs::read_to_string(path).unwrap().contains(secret));
                }
            }
        }
        assert!(
            workbench
                .host
                .as_ref()
                .unwrap()
                .status()
                .unwrap()
                .connections
                .is_empty()
        );
        assert!(
            loaded["profiles"]
                .as_array()
                .unwrap()
                .iter()
                .all(|profile| { profile["name"] != "draft:add:1" && profile["name"] != "draft" })
        );

        let invalid: u64 = workbench
            .probe_models("draft:invalid".to_string(), "{".to_string())
            .parse()
            .unwrap();
        assert!(invalid > 0);
        let invalid_snapshot = wait_for(&workbench, |snapshot| {
            snapshot["modelProbes"]["draft:invalid"]["loading"] == false
        });
        assert!(
            invalid_snapshot["modelProbes"]["draft:invalid"]["error"]
                .as_str()
                .unwrap()
                .contains("invalid connection draft JSON")
        );

        let bad_url: u64 = workbench
            .probe_models(
                "draft:url".to_string(),
                json!({
                    "provider": "openai-chat",
                    "apiBase": "not-a-url",
                    "apiKey": "draft-secret-key"
                })
                .to_string(),
            )
            .parse()
            .unwrap();
        assert!(bad_url > 0);
        let bad_url_snapshot = wait_for(&workbench, |snapshot| {
            snapshot["modelProbes"]["draft:url"]["loading"] == false
        });
        assert!(
            bad_url_snapshot["modelProbes"]["draft:url"]["error"]
                .as_str()
                .unwrap()
                .contains("base URL must be a valid http:// or https:// URL")
        );

        let closed = TcpListener::bind("127.0.0.1:0").unwrap();
        let closed_address = closed.local_addr().unwrap();
        drop(closed);
        let failed: u64 = workbench
            .probe_models(
                "draft:failed".to_string(),
                json!({
                    "provider": "openai-chat",
                    "apiBase": format!("http://{closed_address}/v1"),
                    "apiKey": "draft-failure-key"
                })
                .to_string(),
            )
            .parse()
            .unwrap();
        assert!(failed > 0);
        let failed_snapshot = wait_for(&workbench, |snapshot| {
            snapshot["modelProbes"]["draft:failed"]["loading"] == false
        });
        let failed_message = failed_snapshot["modelProbes"]["draft:failed"]["error"]
            .as_str()
            .unwrap();
        assert!(failed_message.contains("failed to list models"));
        assert!(!failed_message.contains("draft-failure-key"));
        server.join().unwrap();
    }

    #[test]
    fn draft_model_probe_ignores_stale_and_namespaced_results() {
        let (slow_base, slow_server) =
            start_models_server(json!({"data": [{"id": "stale-model"}]}), 250);
        let (fast_base, fast_server) =
            start_models_server(json!({"data": [{"id": "fresh-model"}]}), 0);
        let (other_base, other_server) =
            start_models_server(json!({"data": [{"id": "other-model"}]}), 0);
        let home = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let mut workbench = Core::with_host(Ok(host));
        assert!(workbench.refresh().starts_with('{'));
        let slow_draft = json!({
            "provider": "openai-chat",
            "apiBase": format!("{slow_base}/v1"),
            "apiKey": "key"
        })
        .to_string();
        let fast_draft = json!({
            "provider": "openai-chat",
            "apiBase": format!("{fast_base}/v1"),
            "apiKey": "key"
        })
        .to_string();
        let first: u64 = workbench
            .probe_models("profile:test".to_string(), slow_draft)
            .parse()
            .unwrap();
        let second: u64 = workbench
            .probe_models("profile:test".to_string(), fast_draft)
            .parse()
            .unwrap();
        assert!(second > first);
        let loaded = wait_for(&workbench, |snapshot| {
            let probe = &snapshot["modelProbes"]["profile:test"];
            probe["loading"] == false && probe["request"].as_u64() == Some(second)
        });
        assert_eq!(
            loaded["modelProbes"]["profile:test"]["models"][0]["id"],
            "fresh-model"
        );

        let other_draft = json!({
            "provider": "openai-chat",
            "apiBase": format!("{other_base}/v1"),
            "apiKey": "key"
        })
        .to_string();
        let other_request: u64 = workbench
            .probe_models("profile:other".to_string(), other_draft)
            .parse()
            .unwrap();
        assert!(other_request > second);
        let both = wait_for(&workbench, |snapshot| {
            let probe = &snapshot["modelProbes"]["profile:other"];
            probe["loading"] == false && probe["request"].as_u64() == Some(other_request)
        });
        assert_eq!(
            both["modelProbes"]["profile:other"]["models"][0]["id"],
            "other-model"
        );
        assert_eq!(
            both["modelProbes"]["profile:test"]["models"][0]["id"],
            "fresh-model"
        );

        thread::sleep(Duration::from_millis(350));
        let after = read_snapshot(&workbench);
        let probe = &after["modelProbes"]["profile:test"];
        assert_eq!(probe["request"].as_u64(), Some(second));
        assert_eq!(probe["models"].as_array().unwrap().len(), 1);
        assert_eq!(probe["models"][0]["id"], "fresh-model");
        assert_eq!(
            after["modelProbes"]["profile:other"]["models"][0]["id"],
            "other-model"
        );
        slow_server.join().unwrap();
        fast_server.join().unwrap();
        other_server.join().unwrap();
    }

    #[test]
    fn custom_connections_explicit_defaults_and_sign_out_refresh_profiles() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let mut workbench = Core::with_host(Ok(host));
        assert!(workbench.refresh().starts_with('{'));
        let added: Value = serde_json::from_str(&workbench.save_custom_connection(
            "alpha".to_string(),
            "http://127.0.0.1:9000/v1".to_string(),
            "ALPHA_API_KEY".to_string(),
        ))
        .unwrap();
        assert_eq!(added["ok"], true);
        let added: Value = serde_json::from_str(&workbench.save_custom_connection(
            "beta".to_string(),
            "http://127.0.0.1:9000/v2".to_string(),
            "BETA_API_KEY".to_string(),
        ))
        .unwrap();
        assert_eq!(added["ok"], true);
        let defaulted: Value =
            serde_json::from_str(&workbench.set_default_connection("alpha".to_string())).unwrap();
        assert_eq!(defaulted["ok"], true);
        assert!(
            workbench
                .add_project(work.path().display().to_string())
                .contains("\"ok\":true")
        );
        let created = workbench
            .host
            .as_ref()
            .unwrap()
            .create_session(work.path())
            .unwrap();
        workbench.refresh();
        assert!(workbench.select(created.id));
        assert_eq!(read_snapshot(&workbench)["connection"], "alpha");

        let selected: Value = serde_json::from_str(
            &workbench.select_model("beta".to_string(), "beta-model".to_string()),
        )
        .unwrap();
        assert_eq!(selected["ok"], true);
        let after_select = read_snapshot(&workbench);
        assert_eq!(after_select["connection"], "beta");
        assert_eq!(after_select["model"], "beta-model");
        assert_eq!(
            after_select["profiles"]
                .as_array()
                .unwrap()
                .iter()
                .find(|profile| profile["name"] == "alpha")
                .unwrap()["default"],
            true
        );
        assert_eq!(
            workbench
                .host
                .as_ref()
                .unwrap()
                .status()
                .unwrap()
                .default_connection
                .as_deref(),
            Some("alpha")
        );

        let default_model: Value = serde_json::from_str(
            &workbench.set_default_model("beta".to_string(), "beta-default".to_string()),
        )
        .unwrap();
        assert_eq!(default_model["ok"], true);
        let after_model = read_snapshot(&workbench);
        assert_eq!(after_model["model"], "beta-model");
        assert_eq!(
            after_model["profiles"]
                .as_array()
                .unwrap()
                .iter()
                .find(|profile| profile["name"] == "beta")
                .unwrap()["model"],
            "beta-default"
        );
        assert_eq!(
            workbench
                .host
                .as_ref()
                .unwrap()
                .status()
                .unwrap()
                .default_connection
                .as_deref(),
            Some("alpha")
        );

        let defaulted: Value =
            serde_json::from_str(&workbench.set_default_connection("beta".to_string())).unwrap();
        assert_eq!(defaulted["ok"], true);
        let after_default = read_snapshot(&workbench);
        assert_eq!(after_default["model"], "beta-model");
        assert_eq!(
            after_default["profiles"]
                .as_array()
                .unwrap()
                .iter()
                .find(|profile| profile["name"] == "beta")
                .unwrap()["default"],
            true
        );
        let key: Value = serde_json::from_str(
            &workbench.save_api_key("beta".to_string(), "offline-beta-secret".to_string()),
        )
        .unwrap();
        assert_eq!(key["ok"], true);
        let signed_out: Value =
            serde_json::from_str(&workbench.sign_out("beta".to_string())).unwrap();
        assert_eq!(signed_out["ok"], true);
        let after_sign_out = read_snapshot(&workbench);
        let beta = after_sign_out["profiles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|profile| profile["name"] == "beta")
            .unwrap();
        assert_eq!(beta["credentialReady"], false);
        assert_eq!(beta["credentialKind"], "missing");
        assert_eq!(beta["model"], "beta-default");
        assert!(
            !fs::read_to_string(home.path().join("auth.json"))
                .unwrap()
                .contains("offline-beta-secret")
        );
    }

    #[test]
    fn patches_and_context_are_loaded_from_the_session_store() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let meta = host.create_session(work.path()).unwrap();
        let session_dir = home.path().join("sessions").join(&meta.id);
        let changes_dir = session_dir.join("changes");
        fs::create_dir_all(&changes_dir).unwrap();
        let patch =
            "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-old\n+new\n";
        fs::write(changes_dir.join("0001.patch"), patch).unwrap();
        let context = "{\n  \"items\": [\n    {\n      \"role\": \"user\"\n    }\n  ]\n}\n";
        fs::write(session_dir.join("context.json"), context).unwrap();

        let mut workbench = Core::with_host(Ok(host));
        assert!(workbench.refresh().starts_with('{'));
        assert!(workbench.select(meta.id.clone()));

        let mut patch_text = String::new();
        let mut offset = 0;
        loop {
            let raw = workbench.load_patch(meta.id.clone(), 1, offset, 12);
            let chunk: Value = serde_json::from_str(&raw).unwrap();
            assert_eq!(chunk["ok"], true);
            patch_text.push_str(chunk["text"].as_str().unwrap());
            offset = chunk["nextOffset"].as_u64().unwrap();
            if chunk["eof"].as_bool().unwrap() {
                break;
            }
        }
        assert_eq!(patch_text, patch);
        let missing: Value =
            serde_json::from_str(&workbench.load_patch(meta.id.clone(), 2, 0, 64)).unwrap();
        assert_eq!(missing["ok"], false);
        assert!(!workbench.open_patch(meta.id.clone(), 2));

        let mut context_text = String::new();
        let mut offset = 0;
        let context_path = loop {
            let raw = workbench.load_context(meta.id.clone(), offset, 10);
            let chunk: Value = serde_json::from_str(&raw).unwrap();
            assert_eq!(chunk["ok"], true);
            context_text.push_str(chunk["text"].as_str().unwrap());
            offset = chunk["nextOffset"].as_u64().unwrap();
            if chunk["eof"].as_bool().unwrap() {
                break chunk["path"].as_str().unwrap().to_string();
            }
        };
        assert_eq!(context_text, context);
        assert!(Path::new(&context_path).ends_with("context.json"));
    }

    #[test]
    fn oauth_sign_out_disconnects_the_account_and_keeps_the_profile() {
        let home = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        fs::write(
            home.path().join("config.json"),
            serde_json::to_vec_pretty(&json!({
                "version": 1,
                "default_connection": "chatgpt",
                "connections": {
                    "chatgpt": {
                        "provider": "openai-responses",
                        "api_base": "https://api.openai.com/v1",
                        "model": "gpt-chat",
                        "oauth": "chatgpt"
                    }
                }
            }))
            .unwrap(),
        )
        .unwrap();
        fs::write(
            home.path().join("auth.json"),
            serde_json::to_vec_pretty(&json!({
                "version": 1,
                "oauth": {
                    "chatgpt": {
                        "access_token": "offline-access",
                        "refresh_token": "offline-refresh",
                        "expires_at": 4_000_000_000_i64,
                        "client_id": "offline-client",
                        "account_id": "offline-account",
                        "email": "dev@example.com"
                    }
                },
                "active_oauth": "chatgpt"
            }))
            .unwrap(),
        )
        .unwrap();
        let mut workbench = Core::with_host(Ok(host));
        assert!(workbench.refresh().starts_with('{'));
        let before = read_snapshot(&workbench);
        let chatgpt = before["profiles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|profile| profile["name"] == "chatgpt")
            .unwrap();
        assert_eq!(chatgpt["oauthAccount"], "dev@example.com");
        let result: Value =
            serde_json::from_str(&workbench.sign_out("chatgpt".to_string())).unwrap();
        assert_eq!(result["ok"], true);
        let after = read_snapshot(&workbench);
        let chatgpt = after["profiles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|profile| profile["name"] == "chatgpt")
            .unwrap();
        assert_eq!(chatgpt["oauth"], true);
        assert_eq!(chatgpt["credentialReady"], false);
        assert!(chatgpt["oauthAccount"].is_null());
        assert!(
            fs::read_to_string(home.path().join("config.json"))
                .unwrap()
                .contains("chatgpt")
        );
        assert!(
            !fs::read_to_string(home.path().join("auth.json"))
                .unwrap()
                .contains("dev@example.com")
        );
    }

    #[test]
    fn cancelled_turn_retry_resends_and_shutdown_cancels_the_host_run() {
        let (api_base, server) = start_sleep_server(2);
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "offline-test-secret".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some(api_base),
            model: Some("test-model".to_string()),
            api_key_env: Some("DOT_CODE_UI_TEST_KEY".to_string()),
        })
        .unwrap();
        let mut workbench = Core::with_host(Ok(host));
        assert!(workbench.refresh().starts_with('{'));
        assert!(workbench.new_chat(work.path().display().to_string()));
        assert!(workbench.send("first task".to_string(), Vec::new()));
        wait_for(&workbench, |snapshot| {
            snapshot["running"] == true
                && snapshot["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|event| event["kind"] == "tool" && event["running"] == true)
        });
        assert!(workbench.cancel());
        let cancelled = wait_for(&workbench, |snapshot| snapshot["running"] == false);
        assert_eq!(cancelled["status"], "cancelled");
        assert_eq!(cancelled["retryText"], "first task");
        assert!(
            cancelled["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|event| event["kind"] == "cancelled")
        );

        assert!(workbench.retry());
        let resumed = wait_for(&workbench, |snapshot| {
            snapshot["running"] == true
                && snapshot["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|event| event["kind"] == "tool")
        });
        assert_eq!(resumed["retryText"], Value::Null);
        assert_eq!(
            resumed["events"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|event| event["kind"] == "user")
                .count(),
            1
        );
        assert!(workbench.shutdown());
        let stopped = wait_for(&workbench, |snapshot| snapshot["running"] == false);
        assert_eq!(stopped["status"], "cancelled");
        assert_eq!(
            workbench.host.as_ref().unwrap().sessions().unwrap()[0].status,
            "cancelled"
        );
        server.join().unwrap();
    }

    #[test]
    fn oauth_login_runs_against_the_configured_auth_base() {
        let home = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let token_server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            read_request(&mut stream);
            let body = json!({
                "access_token": "offline-access",
                "refresh_token": "offline-refresh",
                "expires_in": 3600
            })
            .to_string();
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        });
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let mut workbench = Core::with_host(Ok(host));
        workbench.oauth_base = Some(format!("http://{address}"));
        assert!(workbench.refresh().starts_with('{'));
        assert!(workbench.start_oauth(true));
        let pending = wait_for(&workbench, |snapshot| {
            snapshot["oauth"]["pending"] == true && snapshot["oauth"]["url"].is_string()
        });
        let url = pending["oauth"]["url"].as_str().unwrap().to_string();
        let query = url.split_once('?').unwrap().1;
        let param = |name: &str| {
            query
                .split('&')
                .find_map(|part| {
                    let (key, value) = part.split_once('=')?;
                    (key == name).then(|| decode_query(value))
                })
                .unwrap()
        };
        let redirect_uri = param("redirect_uri");
        let state = param("state");
        let callback =
            format!("{redirect_uri}?code=offline-code&state={state}&client_id=offline-client");
        let target = callback.strip_prefix("http://").unwrap();
        let (authority, path) = target.split_once('/').unwrap();
        let mut stream = std::net::TcpStream::connect(authority).unwrap();
        write!(
            stream,
            "GET /{path} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        assert!(reply.contains("200 OK"));
        let finished = wait_for(&workbench, |snapshot| snapshot["oauth"]["pending"] == false);
        assert_eq!(finished["oauth"]["error"], Value::Null);
        assert!(
            finished["oauth"]["message"]
                .as_str()
                .unwrap()
                .contains("Signed in")
        );
        let chatgpt = finished["profiles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|profile| profile["name"] == "chatgpt")
            .unwrap();
        assert_eq!(chatgpt["oauth"], true);
        assert_eq!(chatgpt["credentialReady"], true);
        assert_eq!(chatgpt["default"], true);
        token_server.join().unwrap();
    }

    #[test]
    fn snapshot_exposes_capabilities_and_git_commands_refresh_state() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        for args in [
            &["init", "-b", "main"][..],
            &["config", "user.email", "test@example.com"][..],
            &["config", "user.name", "Test User"][..],
        ] {
            assert!(
                std::process::Command::new("git")
                    .arg("-C")
                    .arg(work.path())
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        fs::write(work.path().join("a.txt"), "hello\n").unwrap();
        assert!(
            std::process::Command::new("git")
                .arg("-C")
                .arg(work.path())
                .args(["add", "a.txt"])
                .status()
                .unwrap()
                .success()
        );
        assert!(
            std::process::Command::new("git")
                .arg("-C")
                .arg(work.path())
                .args(["commit", "-m", "initial"])
                .status()
                .unwrap()
                .success()
        );
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let mut workbench = Core::with_host(Ok(host));
        let added: Value =
            serde_json::from_str(&workbench.add_project(work.path().display().to_string()))
                .unwrap();
        assert_eq!(added["ok"], true);
        let snapshot = read_snapshot(&workbench);
        assert_eq!(snapshot["git"]["available"], true);
        assert_eq!(snapshot["git"]["isRepo"], true);
        assert_eq!(snapshot["git"]["branch"], "main");
        assert_eq!(snapshot["commit"]["available"], true);
        assert_eq!(snapshot["worktrees"]["available"], true);
        assert_eq!(
            snapshot["worktrees"]["worktrees"].as_array().unwrap().len(),
            1
        );
        assert_eq!(snapshot["review"]["status"]["available"], false);
        assert!(
            snapshot["toolPermissions"]["rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["tool"] == "bash")
        );
        assert_eq!(snapshot["recovery"]["available"], true);
        assert_eq!(snapshot["highlights"]["available"], false);
        assert_eq!(snapshot["inbox"]["available"], true);
        assert_eq!(snapshot["usage"]["available"], false);
        assert_eq!(snapshot["usageLimit"]["available"], false);
        assert_eq!(snapshot["turnStats"]["available"], false);
        assert_eq!(snapshot["recap"]["available"], false);

        fs::write(work.path().join("a.txt"), "changed\n").unwrap();
        assert!(
            std::process::Command::new("git")
                .arg("-C")
                .arg(work.path())
                .args(["add", "a.txt"])
                .status()
                .unwrap()
                .success()
        );
        workbench.refresh();
        assert_eq!(read_snapshot(&workbench)["commit"]["stagedCount"], 1);
        let committed: Value = serde_json::from_str(
            &workbench.commit(work.path().display().to_string(), "second".to_string()),
        )
        .unwrap();
        assert_eq!(committed["ok"], true);
        let after = read_snapshot(&workbench);
        assert_eq!(after["commit"]["lastCommit"]["subject"], "second");
        assert_eq!(after["git"]["dirty"], false);

        let denied: Value = serde_json::from_str(
            &workbench.set_tool_permission("bash".to_string(), "deny".to_string()),
        )
        .unwrap();
        assert_eq!(denied["ok"], true);
        let after_deny = read_snapshot(&workbench);
        assert_eq!(after_deny["toolPermissions"]["rows"][0]["effect"], "deny");
        assert_eq!(after_deny["toolPermissions"]["rows"][1]["locked"], true);
    }

    #[test]
    fn snapshot_exposes_discovered_skills_after_project_trust() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        fs::create_dir_all(work.path().join(".git")).unwrap();
        let user = home.path().join("skills").join("review");
        fs::create_dir_all(&user).unwrap();
        fs::write(
            user.join("SKILL.md"),
            "---\nname: review\ndescription: User review\n---\n",
        )
        .unwrap();
        let project = work.path().join(".dot-code").join("skills").join("deploy");
        fs::create_dir_all(&project).unwrap();
        fs::write(
            project.join("SKILL.md"),
            "---\nname: deploy\ndescription: Project deploy\n---\n",
        )
        .unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let mut workbench = Core::with_host(Ok(host));

        let added: Value =
            serde_json::from_str(&workbench.add_project(work.path().display().to_string()))
                .unwrap();
        assert_eq!(added["ok"], true);
        let before = read_snapshot(&workbench);
        let before_skills = before["skills"].as_array().unwrap();
        assert_eq!(before_skills.len(), 1);
        assert_eq!(before_skills[0]["name"], "review");
        assert_eq!(before_skills[0]["scope"], "user");
        assert_eq!(before_skills[0]["modelInvocation"], true);

        let trusted: Value =
            serde_json::from_str(&workbench.trust_project(work.path().display().to_string()))
                .unwrap();
        assert_eq!(trusted["ok"], true);
        let after = read_snapshot(&workbench);
        let after_skills = after["skills"].as_array().unwrap();
        assert_eq!(after_skills.len(), 2);
        let project_skill = after_skills
            .iter()
            .find(|skill| skill["name"] == "deploy")
            .unwrap();
        assert_eq!(project_skill["scope"], "project");
        assert_eq!(project_skill["description"], "Project deploy");
        assert_eq!(project_skill["modelInvocation"], true);
    }

    #[test]
    fn rewind_commands_return_envelopes_and_refresh_the_snapshot() {
        let (api_base, server) = start_text_server();
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        for args in [
            &["init", "-q"][..],
            &["config", "user.email", "test@example.com"][..],
            &["config", "user.name", "Test User"][..],
        ] {
            assert!(
                std::process::Command::new("git")
                    .arg("-C")
                    .arg(work.path())
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        fs::write(work.path().join("a.txt"), "hello\n").unwrap();
        assert!(
            std::process::Command::new("git")
                .arg("-C")
                .arg(work.path())
                .args(["add", "a.txt"])
                .status()
                .unwrap()
                .success()
        );
        assert!(
            std::process::Command::new("git")
                .arg("-C")
                .arg(work.path())
                .args(["commit", "-q", "-m", "initial"])
                .status()
                .unwrap()
                .success()
        );
        let host = Host::at(home.path().to_path_buf()).unwrap();
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "offline-secret".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some(api_base),
            model: Some("test-model".to_string()),
            api_key_env: None,
        })
        .unwrap();
        let mut workbench = Core::with_host(Ok(host));
        assert!(workbench.refresh().starts_with('{'));
        assert!(workbench.new_chat(work.path().display().to_string()));
        assert!(workbench.send("rewind me".to_string(), Vec::new()));
        let done = wait_for(&workbench, |snapshot| {
            snapshot["running"] == false
                && snapshot["checkpoints"]
                    .as_array()
                    .is_some_and(|checkpoints| checkpoints.len() == 1)
        });
        let session_id = done["activeId"].as_str().unwrap().to_string();
        let checkpoint_id = done["checkpoints"][0]["id"].as_str().unwrap().to_string();
        assert_eq!(done["checkpoints"][0]["title"], "rewind me");
        assert_eq!(done["checkpoints"][0]["contextAvailable"], true);
        assert_eq!(done["checkpoints"][0]["reverted"], false);
        assert_eq!(done["checkpoints"][0]["current"], true);
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let attempted = {
                let state = lock_state(&workbench.state);
                state
                    .sessions
                    .iter()
                    .find(|meta| meta.id == session_id)
                    .is_some_and(|meta| meta.title_auto_attempted)
            };
            if attempted {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "auto title attempt did not finish"
            );
            thread::sleep(Duration::from_millis(20));
        }
        let revision = read_snapshot(&workbench)["revision"].as_u64().unwrap();

        let preview: Value = serde_json::from_str(
            &workbench.preview_rewind_to_checkpoint(session_id.clone(), checkpoint_id.clone()),
        )
        .unwrap();
        assert_eq!(preview["ok"], true);
        assert_eq!(preview["preview"]["sessionId"], session_id);
        assert_eq!(preview["preview"]["checkpointId"], checkpoint_id);
        assert_eq!(preview["preview"]["canRewind"], true);
        assert_eq!(preview["preview"]["contextAvailable"], true);
        assert_eq!(preview["preview"]["overwriteCount"], 0);
        let untouched = read_snapshot(&workbench);
        assert_eq!(untouched["revision"], revision);
        assert_eq!(untouched["checkpoints"][0]["reverted"], false);

        let rewound: Value = serde_json::from_str(&workbench.rewind_to_checkpoint(
            session_id.clone(),
            checkpoint_id.clone(),
            false,
        ))
        .unwrap();
        assert_eq!(rewound["ok"], true);
        assert_eq!(rewound["result"]["turn"], 1);
        assert_eq!(rewound["result"]["revertedCheckpointIds"][0], checkpoint_id);
        assert_eq!(rewound["result"]["restoredContext"], true);
        let after = read_snapshot(&workbench);
        assert_ne!(after["revision"], revision);
        assert_eq!(after["checkpoints"][0]["reverted"], true);
        assert_eq!(after["checkpoints"][0]["current"], false);
        assert!(after["events"].as_array().unwrap().is_empty());
        let restored_tokens = workbench
            .host
            .as_ref()
            .unwrap()
            .events(&session_id)
            .unwrap()
            .into_iter()
            .find_map(|stored| match stored.event {
                dot_code_host::Event::RewindApplied {
                    restored_context_tokens,
                    ..
                } => Some(restored_context_tokens),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            after["contextTokens"].as_u64().unwrap(),
            restored_tokens as u64
        );

        let already: Value = serde_json::from_str(&workbench.rewind_to_checkpoint(
            session_id.clone(),
            checkpoint_id,
            false,
        ))
        .unwrap();
        assert_eq!(already["ok"], false);
        assert_eq!(already["code"], "already_reverted");
        let missing: Value =
            serde_json::from_str(&workbench.rewind_to_turn(session_id, 99, false)).unwrap();
        assert_eq!(missing["ok"], false);
        assert_eq!(missing["code"], "turn_not_found");
        server.join().unwrap();
    }

    fn decode_query(value: &str) -> String {
        let bytes = value.as_bytes();
        let mut decoded = Vec::new();
        let mut index = 0;
        while index < bytes.len() {
            if bytes[index] == b'%' && index + 2 < bytes.len() {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap();
                if let Ok(byte) = u8::from_str_radix(hex, 16) {
                    decoded.push(byte);
                    index += 3;
                    continue;
                }
            }
            decoded.push(if bytes[index] == b'+' {
                b' '
            } else {
                bytes[index]
            });
            index += 1;
        }
        String::from_utf8_lossy(&decoded).into_owned()
    }

    #[test]
    fn pinning_sessions_updates_snapshot_rows() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let mut workbench = Core::with_host(Ok(host));
        workbench.refresh();
        assert!(workbench.new_chat(work.path().display().to_string()));
        let created = workbench
            .host
            .as_ref()
            .unwrap()
            .create_session(work.path())
            .unwrap();
        workbench.refresh();
        assert!(workbench.select(created.id.clone()));
        let initial = read_snapshot(&workbench);
        assert_eq!(initial["sessions"][0]["pinned"], false);
        assert_eq!(initial["projects"][0]["sessions"][0]["pinned"], false);
        assert!(workbench.set_session_pinned(created.id.clone(), true));
        let pinned = read_snapshot(&workbench);
        assert_eq!(pinned["sessions"][0]["pinned"], true);
        assert_eq!(pinned["projects"][0]["sessions"][0]["pinned"], true);
        assert!(workbench.host.as_ref().unwrap().sessions().unwrap()[0].pinned);
        assert!(workbench.set_session_pinned(created.id.clone(), false));
        let unpinned = read_snapshot(&workbench);
        assert_eq!(unpinned["sessions"][0]["pinned"], false);
        assert!(!workbench.host.as_ref().unwrap().sessions().unwrap()[0].pinned);
    }

    #[test]
    fn search_sessions_returns_metadata_and_event_hits() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let project = work.path().join("needle-project");
        fs::create_dir_all(&project).unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let created = host.create_session(&project).unwrap();
        let event = json!({
            "seq": 1,
            "timestamp": "2026-12-21T00:00:00Z",
            "event": {
                "type": "user_message",
                "session_id": created.id,
                "text": "please find the secret phrase",
                "images": [],
                "turn": 1
            }
        });
        fs::write(
            home.path()
                .join("sessions")
                .join(&created.id)
                .join("events.jsonl"),
            format!("{}\n", event),
        )
        .unwrap();
        let mut workbench = Core::with_host(Ok(host));
        workbench.refresh();
        let result: Value =
            serde_json::from_str(&workbench.search_sessions("secret".to_string())).unwrap();
        assert_eq!(result["ok"], true);
        assert_eq!(result["query"], "secret");
        let hits = result["hits"].as_array().unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["id"], created.id);
        assert_eq!(hits[0]["title"], "New chat");
        assert_eq!(hits[0]["cwd"], created.cwd);
        assert_eq!(hits[0]["project"], "needle-project");
        assert_eq!(hits[0]["archived"], false);
        assert_eq!(hits[0]["updatedAt"], created.updated_at);
        assert!(hits[0]["line"].as_str().unwrap().contains("secret phrase"));
        assert!(result["projects"].as_array().unwrap().is_empty());

        let by_project: Value =
            serde_json::from_str(&workbench.search_sessions("needle-project".to_string())).unwrap();
        let projects = by_project["projects"].as_array().unwrap();
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0]["name"], "needle-project");
        assert_eq!(projects[0]["count"], 1);
        assert_eq!(projects[0]["exists"], true);
        assert_eq!(by_project["hits"].as_array().unwrap().len(), 1);

        let empty: Value =
            serde_json::from_str(&workbench.search_sessions("   ".to_string())).unwrap();
        assert_eq!(empty["ok"], true);
        assert!(empty["hits"].as_array().unwrap().is_empty());
        assert!(empty["projects"].as_array().unwrap().is_empty());
    }

    #[test]
    fn workspace_files_browse_read_inspect_and_action_errors() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        fs::create_dir_all(work.path().join("src")).unwrap();
        fs::write(work.path().join("notes.txt"), "alpha beta\n").unwrap();
        fs::write(work.path().join("doc.md"), "# Doc\n").unwrap();
        fs::write(work.path().join("shot.png"), PNG_BYTES).unwrap();
        fs::write(work.path().join("data.bin"), [0_u8, 1, 2, 255]).unwrap();
        fs::write(work.path().join("src").join("lib.rs"), "pub fn x() {}\n").unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let mut workbench = Core::with_host(Ok(host));
        workbench.refresh();
        assert!(workbench.new_chat(work.path().display().to_string()));
        let cwd = work.path().canonicalize().unwrap().display().to_string();
        let listing: Value =
            serde_json::from_str(&workbench.browse_files("work".to_string(), ".".to_string()))
                .unwrap();
        assert_eq!(listing["ok"], true);
        assert_eq!(listing["root"], "work");
        assert_eq!(listing["rootPath"], cwd);
        assert_eq!(listing["folder"], cwd);
        assert_eq!(listing["relative"], ".");
        let items = listing["items"].as_array().unwrap();
        let names: Vec<&str> = items
            .iter()
            .map(|item| item["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"notes.txt"));
        assert!(names.contains(&"src"));
        let src = items.iter().find(|item| item["name"] == "src").unwrap();
        assert_eq!(src["directory"], true);
        assert_eq!(src["path"], "src");
        assert_eq!(src["relative"], "src/");
        let nested: Value =
            serde_json::from_str(&workbench.browse_files("work".to_string(), "src".to_string()))
                .unwrap();
        assert_eq!(nested["items"][0]["path"], "src/lib.rs");
        let escape: Value =
            serde_json::from_str(&workbench.browse_files("work".to_string(), "../".to_string()))
                .unwrap();
        assert_eq!(escape["ok"], false);
        let session_missing: Value =
            serde_json::from_str(&workbench.browse_files("session".to_string(), ".".to_string()))
                .unwrap();
        assert_eq!(session_missing["ok"], false);

        let text: Value =
            serde_json::from_str(&workbench.read_file("work".to_string(), "notes.txt".to_string()))
                .unwrap();
        assert_eq!(text["ok"], true);
        assert_eq!(text["kind"], "text");
        assert_eq!(text["content"], "alpha beta\n");
        assert_eq!(text["root"], "work");
        assert_eq!(text["path"], "notes.txt");
        assert!(text["absPath"].as_str().unwrap().ends_with("notes.txt"));
        let markdown: Value =
            serde_json::from_str(&workbench.read_file("work".to_string(), "doc.md".to_string()))
                .unwrap();
        assert_eq!(markdown["kind"], "markdown");
        let image: Value =
            serde_json::from_str(&workbench.read_file("work".to_string(), "shot.png".to_string()))
                .unwrap();
        assert_eq!(image["kind"], "image");
        assert!(
            image["dataUrl"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,")
        );
        let binary: Value =
            serde_json::from_str(&workbench.read_file("work".to_string(), "data.bin".to_string()))
                .unwrap();
        assert_eq!(binary["kind"], "binary");
        assert!(binary.get("content").is_none());
        let read_escape: Value = serde_json::from_str(
            &workbench.read_file("work".to_string(), "../outside".to_string()),
        )
        .unwrap();
        assert_eq!(read_escape["ok"], false);

        let attached: Value =
            serde_json::from_str(&workbench.inspect_attachment("notes.txt".to_string())).unwrap();
        assert_eq!(attached["ok"], true);
        assert_eq!(attached["attachment"]["kind"], "text");
        assert_eq!(attached["attachment"]["text"], "alpha beta\n");
        assert_eq!(attached["attachment"]["chars"], 11);
        let attached_image: Value =
            serde_json::from_str(&workbench.inspect_attachment("shot.png".to_string())).unwrap();
        assert_eq!(attached_image["attachment"]["kind"], "image");
        assert!(attached_image["attachment"].get("text").is_none());
        let attached_file: Value =
            serde_json::from_str(&workbench.inspect_attachment("data.bin".to_string())).unwrap();
        assert_eq!(attached_file["attachment"]["kind"], "file");

        let bad_action: Value = serde_json::from_str(&workbench.file_action(
            "work".to_string(),
            "notes.txt".to_string(),
            "editor".to_string(),
            Some("bogus".to_string()),
            Some(12),
        ))
        .unwrap();
        assert_eq!(bad_action["ok"], false);
        let bad_editor_root: Value = serde_json::from_str(&workbench.file_action(
            "session".to_string(),
            "notes.txt".to_string(),
            "editor".to_string(),
            Some("code".to_string()),
            None,
        ))
        .unwrap();
        assert_eq!(bad_editor_root["ok"], false);
        let missing: Value = serde_json::from_str(&workbench.file_action(
            "work".to_string(),
            "missing.txt".to_string(),
            "open".to_string(),
            None,
            None,
        ))
        .unwrap();
        assert_eq!(missing["ok"], false);
        let browser_rejected: Value = serde_json::from_str(&workbench.file_action(
            "work".to_string(),
            "notes.txt".to_string(),
            "browser".to_string(),
            None,
            None,
        ))
        .unwrap();
        assert_eq!(browser_rejected["ok"], false);

        let copy_dir = tempfile::tempdir().unwrap();
        let destination = copy_dir.path().join("notes-copy.txt");
        let saved: Value = serde_json::from_str(&workbench.save_file_as(
            "work".to_string(),
            "notes.txt".to_string(),
            destination.display().to_string(),
        ))
        .unwrap();
        assert_eq!(saved["ok"], true);
        assert_eq!(fs::read_to_string(&destination).unwrap(), "alpha beta\n");
        let saved_again: Value = serde_json::from_str(&workbench.save_file_as(
            "work".to_string(),
            "notes.txt".to_string(),
            destination.display().to_string(),
        ))
        .unwrap();
        assert_eq!(saved_again["ok"], false);

        let created = workbench
            .host
            .as_ref()
            .unwrap()
            .create_session(work.path())
            .unwrap();
        workbench.refresh();
        assert!(workbench.select(created.id.clone()));
        let session_list: Value =
            serde_json::from_str(&workbench.browse_files("session".to_string(), ".".to_string()))
                .unwrap();
        assert_eq!(session_list["ok"], true);
        assert!(
            session_list["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["name"] == "session.json")
        );
    }

    #[test]
    fn export_session_markdown_and_html_to_text_or_file() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let created = host.create_session(work.path()).unwrap();
        let event = json!({
            "seq": 1,
            "timestamp": "2026-12-21T00:00:00Z",
            "event": {
                "type": "user_message",
                "session_id": created.id,
                "text": "hello <world> & friends",
                "images": [],
                "turn": 1
            }
        });
        fs::write(
            home.path()
                .join("sessions")
                .join(&created.id)
                .join("events.jsonl"),
            format!("{}\n", event),
        )
        .unwrap();
        let mut workbench = Core::with_host(Ok(host));
        workbench.refresh();
        let md: Value = serde_json::from_str(&workbench.export_session(
            created.id.clone(),
            "md".to_string(),
            None,
        ))
        .unwrap();
        assert_eq!(md["ok"], true);
        assert!(md["filename"].as_str().unwrap().ends_with(".md"));
        let text = md["text"].as_str().unwrap();
        assert!(text.contains("# New chat"));
        assert!(text.contains("hello <world> & friends"));
        assert!(md.get("path").is_none());
        let html: Value = serde_json::from_str(&workbench.export_session(
            created.id.clone(),
            "html".to_string(),
            None,
        ))
        .unwrap();
        assert_eq!(html["ok"], true);
        assert!(html["filename"].as_str().unwrap().ends_with(".html"));
        let html_text = html["text"].as_str().unwrap();
        assert!(html_text.contains("<!doctype html>"));
        assert!(html_text.contains("&lt;world&gt; &amp; friends"));
        assert!(html_text.contains("<pre>"));
        let destination = work.path().join("exported.md");
        let written: Value = serde_json::from_str(&workbench.export_session(
            created.id.clone(),
            "md".to_string(),
            Some(destination.display().to_string()),
        ))
        .unwrap();
        assert_eq!(written["ok"], true);
        assert_eq!(written["path"], destination.display().to_string());
        assert!(written.get("text").is_none());
        assert_eq!(fs::read_to_string(&destination).unwrap(), text);
        let missing_parent = work.path().join("missing").join("out.md");
        let failed: Value = serde_json::from_str(&workbench.export_session(
            created.id.clone(),
            "md".to_string(),
            Some(missing_parent.display().to_string()),
        ))
        .unwrap();
        assert_eq!(failed["ok"], false);
        let bad_format: Value = serde_json::from_str(&workbench.export_session(
            created.id.clone(),
            "pdf".to_string(),
            None,
        ))
        .unwrap();
        assert_eq!(bad_format["ok"], false);
    }

    #[test]
    fn trash_list_restore_and_purge_round_trip() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let created = host.create_session(work.path()).unwrap();
        let mut workbench = Core::with_host(Ok(host));
        workbench.refresh();
        assert_eq!(read_snapshot(&workbench)["sessions"][0]["id"], created.id);
        assert!(workbench.delete_session(created.id.clone()));
        let listed: Value = serde_json::from_str(&workbench.list_trash()).unwrap();
        assert_eq!(listed["ok"], true);
        let items = listed["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["id"], created.id);
        assert_eq!(items[0]["title"], "New chat");
        let restored: Value = serde_json::from_str(
            &workbench.restore_trash(items[0]["id"].as_str().unwrap().to_string()),
        )
        .unwrap();
        assert_eq!(restored["ok"], true);
        assert_eq!(restored["id"], created.id);
        let after = read_snapshot(&workbench);
        assert!(
            after["sessions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|session| session["id"] == created.id)
        );
        assert!(
            workbench
                .host
                .as_ref()
                .unwrap()
                .sessions()
                .unwrap()
                .iter()
                .any(|meta| meta.id == created.id)
        );
        let empty: Value = serde_json::from_str(&workbench.list_trash()).unwrap();
        assert!(empty["items"].as_array().unwrap().is_empty());
        assert!(workbench.delete_session(created.id.clone()));
        let again: Value = serde_json::from_str(&workbench.list_trash()).unwrap();
        let item_id = again["items"][0]["id"].as_str().unwrap().to_string();
        let purged: Value = serde_json::from_str(&workbench.purge_trash(item_id)).unwrap();
        assert_eq!(purged["ok"], true);
        let final_list: Value = serde_json::from_str(&workbench.list_trash()).unwrap();
        assert!(final_list["items"].as_array().unwrap().is_empty());
    }

    #[test]
    fn settings_and_reasoning_effort_persist_and_update_snapshot() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "offline-key".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some("http://127.0.0.1:1/v1".to_string()),
            model: Some("test-model".to_string()),
            api_key_env: Some("DOT_CODE_NATIVE_TEST_KEY".to_string()),
        })
        .unwrap();
        let mut workbench = Core::with_host(Ok(host));
        workbench.refresh();
        assert!(workbench.new_chat(work.path().display().to_string()));
        let settings: Value = serde_json::from_str(&workbench.get_settings()).unwrap();
        assert_eq!(settings["ok"], true);
        assert_eq!(settings["approvalPolicy"], "allow_all");
        assert_eq!(settings["progressUpdates"], true);
        assert!(settings["maxCostUsd"].is_null());
        assert_eq!(settings["dataDir"], home.path().display().to_string());
        assert_eq!(settings["home"], home.path().display().to_string());
        assert_eq!(
            settings["configPath"],
            home.path().join("config.json").display().to_string()
        );
        assert_eq!(
            settings["sessionsPath"],
            home.path().join("sessions").display().to_string()
        );
        assert_eq!(
            settings["trashPath"],
            home.path().join("trash").display().to_string()
        );
        assert_eq!(settings["defaultConnection"], "local");
        assert_eq!(settings["defaultModel"], "test-model");

        let progress: Value = serde_json::from_str(&workbench.set_progress_updates(false)).unwrap();
        assert_eq!(progress["ok"], true);
        let cost: Value = serde_json::from_str(&workbench.set_max_cost_usd(Some(4.5))).unwrap();
        assert_eq!(cost["ok"], true);
        let updated: Value = serde_json::from_str(&workbench.get_settings()).unwrap();
        assert_eq!(updated["progressUpdates"], false);
        assert_eq!(updated["maxCostUsd"], 4.5);
        let negative: Value =
            serde_json::from_str(&workbench.set_max_cost_usd(Some(-1.0))).unwrap();
        assert_eq!(negative["ok"], false);
        let cost_nan: Value =
            serde_json::from_str(&workbench.set_max_cost_usd(Some(f64::NAN))).unwrap();
        assert_eq!(cost_nan["ok"], false);
        let cleared: Value = serde_json::from_str(&workbench.set_max_cost_usd(None)).unwrap();
        assert_eq!(cleared["ok"], true);

        let default_effort: Value =
            serde_json::from_str(&workbench.set_reasoning_effort(Some("medium".to_string())))
                .unwrap();
        assert_eq!(default_effort["ok"], true);
        assert!(
            default_effort["message"]
                .as_str()
                .unwrap()
                .contains("medium")
        );
        let created = workbench
            .host
            .as_ref()
            .unwrap()
            .create_session(work.path())
            .unwrap();
        assert_eq!(created.reasoning_effort.as_deref(), Some("medium"));
        workbench.refresh();
        assert!(workbench.select(created.id.clone()));
        assert_eq!(read_snapshot(&workbench)["reasoningEffort"], "medium");
        let session_effort: Value =
            serde_json::from_str(&workbench.set_reasoning_effort(Some(" high ".to_string())))
                .unwrap();
        assert_eq!(session_effort["ok"], true);
        assert_eq!(read_snapshot(&workbench)["reasoningEffort"], "high");
        assert_eq!(
            workbench.host.as_ref().unwrap().sessions().unwrap()[0]
                .reasoning_effort
                .as_deref(),
            Some("high")
        );
        let cleared_effort: Value =
            serde_json::from_str(&workbench.set_reasoning_effort(None)).unwrap();
        assert_eq!(cleared_effort["ok"], true);
        assert!(read_snapshot(&workbench)["reasoningEffort"].is_null());
    }

    #[test]
    fn model_switch_preserves_clamps_and_isolates_reasoning_effort() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "offline-key".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some("http://127.0.0.1:1/v1".to_string()),
            model: Some("gpt-6.1-sol".to_string()),
            api_key_env: Some("DOT_CODE_NATIVE_EFFORT_TEST_KEY".to_string()),
        })
        .unwrap();
        let first = host.create_session(work.path()).unwrap();
        let second = host.create_session(work.path()).unwrap();
        let mut workbench = Core::with_host(Ok(host));
        workbench.refresh();

        assert!(workbench.select(first.id.clone()));
        let initial = read_snapshot(&workbench);
        assert_eq!(initial["model"], "gpt-6.1-sol");
        assert_eq!(
            initial["reasoningEfforts"],
            json!(["low", "medium", "high", "xhigh", "max"])
        );
        assert!(initial["reasoningEffort"].is_null());

        let selected: Value =
            serde_json::from_str(&workbench.set_reasoning_effort(Some("xhigh".to_string())))
                .unwrap();
        assert_eq!(selected["ok"], true);
        assert_eq!(read_snapshot(&workbench)["reasoningEffort"], "xhigh");
        let unsupported: Value =
            serde_json::from_str(&workbench.set_reasoning_effort(Some("ultra".to_string())))
                .unwrap();
        assert_eq!(unsupported["ok"], false);
        assert_eq!(read_snapshot(&workbench)["reasoningEffort"], "xhigh");

        assert!(workbench.select(second.id.clone()));
        assert!(read_snapshot(&workbench)["reasoningEffort"].is_null());
        let low: Value =
            serde_json::from_str(&workbench.set_reasoning_effort(Some("low".to_string()))).unwrap();
        assert_eq!(low["ok"], true);
        assert_eq!(read_snapshot(&workbench)["reasoningEffort"], "low");

        let switched: Value = serde_json::from_str(
            &workbench.select_model("local".to_string(), "claude-sonnet-4-6".to_string()),
        )
        .unwrap();
        assert_eq!(switched["ok"], true);
        let narrowed = read_snapshot(&workbench);
        assert_eq!(narrowed["reasoningEffort"], "low");
        assert_eq!(
            narrowed["reasoningEfforts"],
            json!(["low", "medium", "high"])
        );
        let too_high: Value =
            serde_json::from_str(&workbench.set_reasoning_effort(Some("xhigh".to_string())))
                .unwrap();
        assert_eq!(too_high["ok"], false);

        let non_reasoning: Value = serde_json::from_str(
            &workbench.select_model("local".to_string(), "gpt-4o-mini".to_string()),
        )
        .unwrap();
        assert_eq!(non_reasoning["ok"], true);
        let fixed = read_snapshot(&workbench);
        assert_eq!(fixed["reasoningEfforts"], json!([]));
        assert!(fixed["reasoningEffort"].is_null());

        assert!(workbench.select(first.id.clone()));
        assert_eq!(read_snapshot(&workbench)["reasoningEffort"], "xhigh");
        let clamped: Value = serde_json::from_str(
            &workbench.select_model("local".to_string(), "claude-sonnet-4-6".to_string()),
        )
        .unwrap();
        assert_eq!(clamped["ok"], true);
        assert_eq!(read_snapshot(&workbench)["reasoningEffort"], "high");

        let host = workbench.host.as_ref().unwrap();
        assert!(host.set_default_effort(Some("medium".to_string())).is_ok());
        assert!(host.set_default_effort(Some("ultra".to_string())).is_err());

        let reloaded = Host::at(home.path().to_path_buf()).unwrap();
        let sessions = reloaded.sessions().unwrap();
        let first_meta = sessions.iter().find(|meta| meta.id == first.id).unwrap();
        let second_meta = sessions.iter().find(|meta| meta.id == second.id).unwrap();
        assert_eq!(first_meta.reasoning_effort.as_deref(), Some("high"));
        assert_eq!(second_meta.reasoning_effort, None);
    }

    #[test]
    fn apply_model_effort_handles_active_clamped_and_pending_paths() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "offline-key".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some("http://127.0.0.1:1/v1".to_string()),
            model: Some("gpt-6.1-sol".to_string()),
            api_key_env: Some("DOT_CODE_ATOMIC_TEST_KEY".to_string()),
        })
        .unwrap();
        let first = host.create_session(work.path()).unwrap();
        let mut workbench = Core::with_host(Ok(host));
        workbench.refresh();
        assert!(workbench.select(first.id.clone()));
        let seeded: Value =
            serde_json::from_str(&workbench.set_reasoning_effort(Some("xhigh".to_string())))
                .unwrap();
        assert_eq!(seeded["ok"], true);

        let applied: Value = serde_json::from_str(&workbench.apply_model_effort(
            "local".to_string(),
            "claude-sonnet-4-6".to_string(),
            Some("medium".to_string()),
            false,
        ))
        .unwrap();
        assert_eq!(applied["ok"], true);
        assert_eq!(applied["reasoningEffort"], "medium");
        assert_eq!(applied["previousEffort"], "xhigh");
        let snapshot = read_snapshot(&workbench);
        assert_eq!(snapshot["model"], "claude-sonnet-4-6");
        assert_eq!(snapshot["reasoningEffort"], "medium");
        let stored = workbench.host.as_ref().unwrap().sessions().unwrap();
        let meta = stored.iter().find(|meta| meta.id == first.id).unwrap();
        assert_eq!(meta.model, "claude-sonnet-4-6");
        assert_eq!(meta.reasoning_effort.as_deref(), Some("medium"));

        let rejected: Value = serde_json::from_str(&workbench.apply_model_effort(
            "local".to_string(),
            "claude-sonnet-4-6".to_string(),
            Some("ultra".to_string()),
            false,
        ))
        .unwrap();
        assert_eq!(rejected["ok"], false);
        let unchanged = read_snapshot(&workbench);
        assert_eq!(unchanged["model"], "claude-sonnet-4-6");
        assert_eq!(unchanged["reasoningEffort"], "medium");

        let seed_wide: Value = serde_json::from_str(&workbench.apply_model_effort(
            "local".to_string(),
            "gpt-6.1-sol".to_string(),
            Some("xhigh".to_string()),
            false,
        ))
        .unwrap();
        assert_eq!(seed_wide["ok"], true);
        let clamped: Value = serde_json::from_str(&workbench.apply_model_effort(
            "local".to_string(),
            "claude-sonnet-4-6".to_string(),
            None,
            true,
        ))
        .unwrap();
        assert_eq!(clamped["ok"], true);
        assert_eq!(clamped["clamped"], true);
        assert_eq!(clamped["reasoningEffort"], "high");
        assert_eq!(read_snapshot(&workbench)["reasoningEffort"], "high");

        let fixed: Value = serde_json::from_str(&workbench.apply_model_effort(
            "local".to_string(),
            "gpt-4o-mini".to_string(),
            None,
            true,
        ))
        .unwrap();
        assert_eq!(fixed["ok"], true);
        let cleared = read_snapshot(&workbench);
        assert_eq!(cleared["reasoningEfforts"], json!([]));
        assert!(cleared["reasoningEffort"].is_null());

        {
            let mut state = lock_state(&workbench.state);
            state.running.insert(first.id.clone());
        }
        let pending: Value = serde_json::from_str(&workbench.apply_model_effort(
            "local".to_string(),
            "claude-sonnet-4-6".to_string(),
            Some("low".to_string()),
            false,
        ))
        .unwrap();
        assert_eq!(pending["ok"], true);
        assert_eq!(pending["pending"], true);
        assert_eq!(pending["reasoningEffort"], "low");
        let running = read_snapshot(&workbench);
        assert_eq!(running["running"], true);
        assert_eq!(running["model"], "claude-sonnet-4-6");
        assert_eq!(running["reasoningEffort"], "low");
        assert_eq!(running["pending"]["model"], "claude-sonnet-4-6");
        assert_eq!(running["pending"]["reasoningEffort"], "low");
        let pending_rejected: Value = serde_json::from_str(&workbench.apply_model_effort(
            "local".to_string(),
            "claude-sonnet-4-6".to_string(),
            Some("ultra".to_string()),
            false,
        ))
        .unwrap();
        assert_eq!(pending_rejected["ok"], false);
        assert_eq!(
            read_snapshot(&workbench)["pending"]["reasoningEffort"],
            "low"
        );
        {
            let mut state = lock_state(&workbench.state);
            state.running.clear();
        }
    }

    #[test]
    fn apply_model_effort_updates_default_connection_model_and_effort_atomically() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "offline-key".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some("http://127.0.0.1:1/v1".to_string()),
            model: Some("gpt-6.1-sol".to_string()),
            api_key_env: Some("DOT_CODE_DEFAULT_ATOMIC_TEST_KEY".to_string()),
        })
        .unwrap();
        let mut workbench = Core::with_host(Ok(host));
        workbench.refresh();

        let applied: Value = serde_json::from_str(&workbench.apply_model_effort(
            "local".to_string(),
            "claude-sonnet-4-6".to_string(),
            Some("medium".to_string()),
            false,
        ))
        .unwrap();
        assert_eq!(applied["ok"], true);
        let snapshot = read_snapshot(&workbench);
        assert!(snapshot["activeId"].is_null());
        assert_eq!(snapshot["connection"], "local");
        assert_eq!(snapshot["model"], "claude-sonnet-4-6");
        assert_eq!(snapshot["reasoningEffort"], "medium");
        assert_eq!(
            snapshot["reasoningEfforts"],
            json!(["low", "medium", "high"])
        );
        let settings = workbench.host.as_ref().unwrap().settings().unwrap();
        assert_eq!(settings.default_connection.as_deref(), Some("local"));
        assert_eq!(settings.default_model.as_deref(), Some("claude-sonnet-4-6"));
        let reloaded = Host::at(home.path().to_path_buf()).unwrap();
        let created = reloaded.create_session(work.path()).unwrap();
        assert_eq!(created.model, "claude-sonnet-4-6");
        assert_eq!(created.reasoning_effort.as_deref(), Some("medium"));

        let rejected: Value = serde_json::from_str(&workbench.apply_model_effort(
            "local".to_string(),
            "claude-sonnet-4-6".to_string(),
            Some("ultra".to_string()),
            false,
        ))
        .unwrap();
        assert_eq!(rejected["ok"], false);
        assert_eq!(read_snapshot(&workbench)["reasoningEffort"], "medium");

        let fixed: Value = serde_json::from_str(&workbench.apply_model_effort(
            "local".to_string(),
            "gpt-4o-mini".to_string(),
            None,
            true,
        ))
        .unwrap();
        assert_eq!(fixed["ok"], true);
        let cleared = read_snapshot(&workbench);
        assert_eq!(cleared["model"], "gpt-4o-mini");
        assert!(cleared["reasoningEffort"].is_null());
        assert_eq!(cleared["reasoningEfforts"], json!([]));
        let reloaded = Host::at(home.path().to_path_buf()).unwrap();
        let created = reloaded.create_session(work.path()).unwrap();
        assert_eq!(created.model, "gpt-4o-mini");
        assert_eq!(created.reasoning_effort, None);

        let unknown: Value = serde_json::from_str(&workbench.apply_model_effort(
            "missing".to_string(),
            "claude-sonnet-4-6".to_string(),
            Some("medium".to_string()),
            false,
        ))
        .unwrap();
        assert_eq!(unknown["ok"], false);
    }

    #[test]
    fn pending_model_and_effort_apply_to_next_message_without_interrupting_run() {
        let (slow_base, slow) = start_sleep_server(1);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let alt_address = listener.local_addr().unwrap();
        let recorded = Arc::new(Mutex::new(String::new()));
        let captured = Arc::clone(&recorded);
        let alt = thread::spawn(move || {
            for index in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let request = read_request(&mut stream);
                let body = if index == 0 {
                    *captured.lock().unwrap() = request;
                    sse_text_body("OK")
                } else {
                    sse_empty_body()
                };
                write_sse(&mut stream, &body);
            }
        });
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "offline-key".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some(slow_base),
            model: Some("gpt-6.1-sol".to_string()),
            api_key_env: Some("DOT_CODE_PENDING_TEST_KEY".to_string()),
        })
        .unwrap();
        let mut alt_connection = Connection::new(
            ProviderKind::Responses,
            format!("http://{alt_address}/v1"),
            "claude-sonnet-4-6",
        );
        alt_connection.api_key_env = Some("DOT_CODE_PENDING_TEST_KEY".to_string());
        host.save_connection("alt", alt_connection, None, false, false)
            .unwrap();
        let mut workbench = Core::with_host(Ok(host));
        workbench.refresh();
        assert!(workbench.new_chat(work.path().display().to_string()));
        let effort: Value =
            serde_json::from_str(&workbench.set_reasoning_effort(Some("xhigh".to_string())))
                .unwrap();
        assert_eq!(effort["ok"], true);
        assert!(workbench.send("run a long command".to_string(), Vec::new()));
        wait_for(&workbench, |snapshot| {
            snapshot["running"] == true
                && snapshot["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|event| event["kind"] == "tool" && event["running"] == true)
        });

        let switched: Value = serde_json::from_str(
            &workbench.select_model("alt".to_string(), "claude-sonnet-4-6".to_string()),
        )
        .unwrap();
        assert_eq!(switched["ok"], true);
        assert_eq!(switched["pending"], true);
        assert_eq!(switched["reasoningEffort"], "high");
        let pending = read_snapshot(&workbench);
        assert_eq!(pending["running"], true);
        assert_eq!(pending["model"], "claude-sonnet-4-6");
        assert_eq!(pending["connection"], "alt");
        assert_eq!(pending["reasoningEffort"], "high");
        assert_eq!(pending["pending"]["model"], "claude-sonnet-4-6");

        let effort: Value =
            serde_json::from_str(&workbench.set_reasoning_effort(Some("low".to_string()))).unwrap();
        assert_eq!(effort["ok"], true);
        assert_eq!(effort["pending"], true);
        assert_eq!(read_snapshot(&workbench)["reasoningEffort"], "low");
        assert!(recorded.lock().unwrap().is_empty());

        assert!(workbench.cancel());
        let stopped = wait_for(&workbench, |snapshot| snapshot["running"] == false);
        assert_eq!(stopped["model"], "claude-sonnet-4-6");
        assert!(workbench.send("next message".to_string(), Vec::new()));
        let done = wait_for(&workbench, |snapshot| {
            snapshot["running"] == false && snapshot["status"] == "completed"
        });
        assert_eq!(done["model"], "claude-sonnet-4-6");
        assert_eq!(done["reasoningEffort"], "low");
        assert!(done["pending"].is_null());
        let request = recorded.lock().unwrap().clone();
        assert!(request.contains("claude-sonnet-4-6"));
        assert!(request.contains("\"effort\":\"low\""));
        alt.join().unwrap();
        slow.join().unwrap();
        let sessions = workbench.host.as_ref().unwrap().sessions().unwrap();
        let meta = sessions
            .into_iter()
            .find(|meta| meta.id == done["activeId"].as_str().unwrap())
            .unwrap();
        assert_eq!(meta.model, "claude-sonnet-4-6");
        assert_eq!(meta.reasoning_effort.as_deref(), Some("low"));
    }

    #[test]
    fn model_catalog_passes_through_reported_reasoning_efforts() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            for _ in 0..2 {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                read_request(&mut stream);
                let body = json!({
                    "data": [
                        {"id": "model-a", "reasoning_efforts": ["high", "low"]},
                        {"id": "vendor/custom-model", "display_name": "Custom"},
                        {"id": "gpt-4o-mini"}
                    ]
                })
                .to_string();
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "offline-key".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some(format!("http://{address}/v1")),
            model: Some("model-a".to_string()),
            api_key_env: Some("DOT_CODE_NATIVE_CATALOG_TEST_KEY".to_string()),
        })
        .unwrap();
        let mut workbench = Core::with_host(Ok(host));
        workbench.refresh();
        assert!(workbench.load_models("local".to_string()));
        let loaded = wait_for(&workbench, |snapshot| {
            snapshot["models"]["connection"] == "local" && snapshot["models"]["loading"] == false
        });
        assert!(workbench.load_connection_models("local".to_string()));
        let catalog = wait_for(&workbench, |snapshot| {
            snapshot["modelCatalogs"]["local"]["loading"] == false
        });
        assert_eq!(
            catalog["modelCatalogs"]["local"]["models"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        let models = loaded["models"]["models"].as_array().unwrap();
        let model_a = models
            .iter()
            .find(|model| model["id"] == "model-a")
            .unwrap();
        assert_eq!(model_a["reasoning_efforts"], json!(["low", "high"]));
        let custom = models
            .iter()
            .find(|model| model["id"] == "vendor/custom-model")
            .unwrap();
        assert_eq!(
            custom["reasoning_efforts"],
            json!(["low", "medium", "high"])
        );
        let fixed = models
            .iter()
            .find(|model| model["id"] == "gpt-4o-mini")
            .unwrap();
        assert_eq!(fixed["reasoning_efforts"], json!([]));
        server.join().unwrap();

        let created = workbench
            .host
            .as_ref()
            .unwrap()
            .create_session(work.path())
            .unwrap();
        workbench.refresh();
        assert!(workbench.select(created.id.clone()));
        let snapshot = read_snapshot(&workbench);
        assert_eq!(snapshot["reasoningEfforts"], json!(["low", "high"]));
        let accepted: Value =
            serde_json::from_str(&workbench.set_reasoning_effort(Some("high".to_string())))
                .unwrap();
        assert_eq!(accepted["ok"], true);
        let rejected: Value =
            serde_json::from_str(&workbench.set_reasoning_effort(Some("medium".to_string())))
                .unwrap();
        assert_eq!(rejected["ok"], false);
        assert_eq!(read_snapshot(&workbench)["reasoningEffort"], "high");
    }

    #[test]
    fn git_panel_methods_return_json_and_refresh_snapshot() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        for args in [
            &["init", "-b", "main"][..],
            &["config", "user.email", "test@example.com"][..],
            &["config", "user.name", "Test User"][..],
        ] {
            assert!(
                std::process::Command::new("git")
                    .arg("-C")
                    .arg(work.path())
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        fs::write(work.path().join("a.txt"), "hello\n").unwrap();
        for args in [&["add", "a.txt"][..], &["commit", "-m", "initial"][..]] {
            assert!(
                std::process::Command::new("git")
                    .arg("-C")
                    .arg(work.path())
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let mut workbench = Core::with_host(Ok(host));
        let cwd = work.path().display().to_string();
        let added: Value = serde_json::from_str(&workbench.add_project(cwd.clone())).unwrap();
        assert_eq!(added["ok"], true);
        fs::write(work.path().join("a.txt"), "changed\n").unwrap();
        fs::write(work.path().join("b.txt"), "new\n").unwrap();
        assert!(
            std::process::Command::new("git")
                .arg("-C")
                .arg(work.path())
                .args(["add", "b.txt"])
                .status()
                .unwrap()
                .success()
        );
        fs::write(work.path().join("c.txt"), "one\ntwo\n").unwrap();
        let files: Value = serde_json::from_str(&workbench.git_files(cwd.clone())).unwrap();
        assert_eq!(files["ok"], true);
        let rows = files["files"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        let a = rows.iter().find(|row| row["path"] == "a.txt").unwrap();
        assert_eq!(a["index"], " ");
        assert_eq!(a["worktree"], "M");
        assert_eq!(a["staged"], false);
        assert_eq!(a["unstaged"], true);
        assert_eq!(a["untracked"], false);
        assert_eq!(a["added"], 1);
        assert_eq!(a["removed"], 1);
        let b = rows.iter().find(|row| row["path"] == "b.txt").unwrap();
        assert_eq!(b["index"], "A");
        assert_eq!(b["worktree"], " ");
        assert_eq!(b["staged"], true);
        assert_eq!(b["unstaged"], false);
        assert_eq!(b["added"], 1);
        let c = rows.iter().find(|row| row["path"] == "c.txt").unwrap();
        assert_eq!(c["index"], "?");
        assert_eq!(c["worktree"], "?");
        assert_eq!(c["untracked"], true);
        assert_eq!(c["staged"], false);
        assert_eq!(c["unstaged"], false);
        assert_eq!(c["added"], 2);
        let diff: Value =
            serde_json::from_str(&workbench.git_diff(cwd.clone(), "a.txt".to_string(), false))
                .unwrap();
        assert_eq!(diff["ok"], true);
        assert!(diff["patch"].as_str().unwrap().contains("+changed"));
        assert_eq!(diff["cut"], false);
        let untracked_diff: Value =
            serde_json::from_str(&workbench.git_diff(cwd.clone(), "c.txt".to_string(), false))
                .unwrap();
        assert_eq!(untracked_diff["ok"], true);
        assert!(
            untracked_diff["patch"]
                .as_str()
                .unwrap()
                .contains("new file mode")
        );
        let denied: Value = serde_json::from_str(&workbench.discard_paths(
            cwd.clone(),
            vec!["c.txt".to_string()],
            false,
        ))
        .unwrap();
        assert_eq!(denied["ok"], false);
        assert_eq!(denied["code"], "confirm_required");
        assert_eq!(denied["error"], "Discarding changes needs confirmation.");
        let staged: Value =
            serde_json::from_str(&workbench.stage_paths(cwd.clone(), vec!["b.txt".to_string()]))
                .unwrap();
        assert_eq!(staged["ok"], true);
        let discarded: Value = serde_json::from_str(&workbench.discard_paths(
            cwd.clone(),
            vec!["a.txt".to_string(), "c.txt".to_string()],
            true,
        ))
        .unwrap();
        assert_eq!(discarded["ok"], true);
        assert_eq!(
            fs::read_to_string(work.path().join("a.txt")).unwrap(),
            "hello\n"
        );
        assert!(!work.path().join("c.txt").exists());
        let snapshot = read_snapshot(&workbench);
        assert_eq!(snapshot["commit"]["stagedCount"], 1);
        assert_eq!(snapshot["git"]["unstagedCount"], 0);
        let log: Value = serde_json::from_str(&workbench.git_log(cwd.clone(), 10)).unwrap();
        assert_eq!(log["ok"], true);
        let entries = log["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0]["subject"], "initial");
        assert!(entries[0]["shortHash"].as_str().unwrap().len() > 3);
        let commit: Value = serde_json::from_str(&workbench.git_commit(
            cwd.clone(),
            entries[0]["hash"].as_str().unwrap().to_string(),
            0,
            65_536,
        ))
        .unwrap();
        assert_eq!(commit["ok"], true);
        assert_eq!(commit["subject"], "initial");
        assert!(
            commit["files"]
                .as_array()
                .unwrap()
                .iter()
                .any(|file| file["path"] == "a.txt")
        );
        assert!(commit["patch"].as_str().unwrap().contains("+hello"));
        let pr_error: Value =
            serde_json::from_str(&workbench.create_pr(cwd.clone(), String::new(), String::new()))
                .unwrap();
        assert_eq!(pr_error["ok"], false);
        let branches: Value = serde_json::from_str(&workbench.git_branches(cwd.clone())).unwrap();
        assert_eq!(branches["ok"], true);
        let rows = branches["branches"].as_array().unwrap();
        assert!(
            rows.iter()
                .any(|row| row["name"] == "main" && row["current"] == true)
        );
        let created_branch: Value = serde_json::from_str(&workbench.git_branch_action(
            cwd.clone(),
            "create".to_string(),
            "feature".to_string(),
        ))
        .unwrap();
        assert_eq!(created_branch["ok"], true);
        let branches: Value = serde_json::from_str(&workbench.git_branches(cwd.clone())).unwrap();
        assert!(
            branches["branches"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["name"] == "feature" && row["current"] == true)
        );
        let switched: Value = serde_json::from_str(&workbench.git_branch_action(
            cwd.clone(),
            "switch".to_string(),
            "main".to_string(),
        ))
        .unwrap();
        assert_eq!(switched["ok"], true);
        let remotes: Value = serde_json::from_str(&workbench.git_remotes(cwd.clone())).unwrap();
        assert_eq!(remotes["ok"], true);
        assert!(remotes["remotes"].as_array().unwrap().is_empty());
        let added_remote: Value = serde_json::from_str(&workbench.git_remote_action(
            cwd.clone(),
            "add".to_string(),
            "origin".to_string(),
            Some("https://example.com/org/repo.git".to_string()),
        ))
        .unwrap();
        assert_eq!(added_remote["ok"], true);
        let remotes: Value = serde_json::from_str(&workbench.git_remotes(cwd.clone())).unwrap();
        assert_eq!(
            remotes["remotes"][0]["url"],
            "https://example.com/org/repo.git"
        );
        let removed_remote: Value = serde_json::from_str(&workbench.git_remote_action(
            cwd.clone(),
            "remove".to_string(),
            "origin".to_string(),
            None,
        ))
        .unwrap();
        assert_eq!(removed_remote["ok"], true);
        fs::write(work.path().join("a.txt"), "changed2\n").unwrap();
        let stashed: Value =
            serde_json::from_str(&workbench.git_action(cwd.clone(), "stash".to_string())).unwrap();
        assert_eq!(stashed["ok"], true);
        let popped: Value =
            serde_json::from_str(&workbench.git_action(cwd.clone(), "stash-pop".to_string()))
                .unwrap();
        assert_eq!(popped["ok"], true);
        assert_eq!(
            fs::read_to_string(work.path().join("a.txt")).unwrap(),
            "changed2\n"
        );
        let stashed: Value =
            serde_json::from_str(&workbench.git_action(cwd.clone(), "stash".to_string())).unwrap();
        assert_eq!(stashed["ok"], true);
        let popped: Value =
            serde_json::from_str(&workbench.git_action(cwd.clone(), "stash_pop".to_string()))
                .unwrap();
        assert_eq!(popped["ok"], true);
        assert_eq!(
            fs::read_to_string(work.path().join("a.txt")).unwrap(),
            "changed2\n"
        );
        let no_repo = tempfile::tempdir().unwrap();
        let failed: Value =
            serde_json::from_str(&workbench.git_files(no_repo.path().display().to_string()))
                .unwrap();
        assert_eq!(failed["ok"], false);
        assert!(
            failed["error"]
                .as_str()
                .unwrap()
                .contains("not a Git repository")
        );
    }

    #[test]
    fn git_queries_and_staging_work_while_a_session_is_running() {
        let (api_base, server) = start_sleep_server(1);
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        for args in [
            &["init", "-b", "main"][..],
            &["config", "user.email", "test@example.com"][..],
            &["config", "user.name", "Test User"][..],
        ] {
            assert!(
                std::process::Command::new("git")
                    .arg("-C")
                    .arg(work.path())
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        fs::write(work.path().join("a.txt"), "hello\n").unwrap();
        for args in [&["add", "a.txt"][..], &["commit", "-m", "initial"][..]] {
            assert!(
                std::process::Command::new("git")
                    .arg("-C")
                    .arg(work.path())
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let host = Host::at(home.path().to_path_buf()).unwrap();
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "offline-test-secret".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some(api_base),
            model: Some("test-model".to_string()),
            api_key_env: Some("DOT_CODE_UI_TEST_KEY".to_string()),
        })
        .unwrap();
        let mut workbench = Core::with_host(Ok(host));
        workbench.refresh();
        let cwd = work.path().display().to_string();
        let added: Value = serde_json::from_str(&workbench.add_project(cwd.clone())).unwrap();
        assert_eq!(added["ok"], true);
        fs::write(work.path().join("a.txt"), "changed\n").unwrap();
        let log: Value = serde_json::from_str(&workbench.git_log(cwd.clone(), 5)).unwrap();
        let hash = log["entries"][0]["hash"].as_str().unwrap().to_string();

        assert!(workbench.send("wait for the long command".to_string(), Vec::new()));
        let running = wait_for(&workbench, |snapshot| {
            snapshot["running"] == true
                && snapshot["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|event| event["kind"] == "tool" && event["running"] == true)
        });
        assert_eq!(running["status"].as_str(), Some("running"));

        let files: Value = serde_json::from_str(&workbench.git_files(cwd.clone())).unwrap();
        assert_eq!(files["ok"], true);
        assert_eq!(files["files"][0]["path"], "a.txt");
        let diff: Value =
            serde_json::from_str(&workbench.git_diff(cwd.clone(), "a.txt".to_string(), false))
                .unwrap();
        assert_eq!(diff["ok"], true);
        assert!(diff["patch"].as_str().unwrap().contains("+changed"));
        let log: Value = serde_json::from_str(&workbench.git_log(cwd.clone(), 5)).unwrap();
        assert_eq!(log["ok"], true);
        let branches: Value = serde_json::from_str(&workbench.git_branches(cwd.clone())).unwrap();
        assert_eq!(branches["ok"], true);
        let remotes: Value = serde_json::from_str(&workbench.git_remotes(cwd.clone())).unwrap();
        assert_eq!(remotes["ok"], true);
        let commit: Value =
            serde_json::from_str(&workbench.git_commit(cwd.clone(), hash, 0, 4096)).unwrap();
        assert_eq!(commit["ok"], true);
        let staged: Value =
            serde_json::from_str(&workbench.stage_paths(cwd.clone(), vec!["a.txt".to_string()]))
                .unwrap();
        assert_eq!(staged["ok"], true);
        let files: Value = serde_json::from_str(&workbench.git_files(cwd.clone())).unwrap();
        assert_eq!(files["files"][0]["staged"], true);

        assert!(workbench.cancel());
        let stopped = wait_for(&workbench, |snapshot| snapshot["running"] == false);
        assert_eq!(stopped["status"].as_str(), Some("cancelled"));
        server.join().unwrap();
    }

    #[test]
    fn create_worktree_uses_managed_home_directory_and_remembers_project() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        for args in [
            &["init", "-b", "main"][..],
            &["config", "user.email", "test@example.com"][..],
            &["config", "user.name", "Test User"][..],
        ] {
            assert!(
                std::process::Command::new("git")
                    .arg("-C")
                    .arg(work.path())
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        fs::write(work.path().join("a.txt"), "hello\n").unwrap();
        for args in [&["add", "a.txt"][..], &["commit", "-m", "initial"][..]] {
            assert!(
                std::process::Command::new("git")
                    .arg("-C")
                    .arg(work.path())
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let mut workbench = Core::with_host(Ok(host));
        let cwd = work.path().display().to_string();
        let added: Value = serde_json::from_str(&workbench.add_project(cwd.clone())).unwrap();
        assert_eq!(added["ok"], true);
        let created: Value = serde_json::from_str(&workbench.create_worktree(
            cwd.clone(),
            "feature/managed".to_string(),
            None,
        ))
        .unwrap();
        assert_eq!(created["ok"], true);
        let path = created["worktree"]["path"].as_str().unwrap().to_string();
        assert!(Path::new(&path).starts_with(home.path().join("worktrees")));
        let snapshot = read_snapshot(&workbench);
        assert!(
            snapshot["projectCatalog"]
                .as_array()
                .unwrap()
                .iter()
                .any(|project| project["cwd"] == path)
        );
        let removed: Value = serde_json::from_str(&workbench.remove_worktree(cwd, path)).unwrap();
        assert_eq!(removed["ok"], true);
    }

    fn auto_title_workbench(api_base: String) -> (Core, tempfile::TempDir) {
        let home = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "test-key".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some(api_base),
            model: Some("test-model".to_string()),
            api_key_env: Some("DOT_CODE_UI_TEST_KEY".to_string()),
        })
        .unwrap();
        let mut workbench = Core::with_host(Ok(host));
        workbench.refresh();
        (workbench, home)
    }

    #[test]
    fn auto_title_after_first_completed_turn_updates_active_and_sidebar_titles() {
        let (api_base, recorded, started, release, server) =
            start_gated_title_server("Model title");
        let (mut workbench, _home) = auto_title_workbench(api_base);
        let work = tempfile::tempdir().unwrap();
        assert!(workbench.new_chat(work.path().display().to_string()));
        assert!(workbench.send("First question".to_string(), Vec::new()));
        let waiting = wait_for(&workbench, |snapshot| {
            snapshot["running"] == false
                && snapshot["status"] == "completed"
                && snapshot["title"] == "First question"
        });
        let revision = waiting["revision"].as_u64().unwrap();
        assert_eq!(waiting["sessions"][0]["title"], "First question");
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        release.send(()).unwrap();
        let done = wait_for(&workbench, |snapshot| {
            snapshot["title"] == "Model title"
                && snapshot["sessions"][0]["title"] == "Model title"
                && snapshot["revision"]
                    .as_u64()
                    .is_some_and(|value| value > revision)
        });
        assert_eq!(done["running"], false);
        assert_eq!(done["status"], "completed");
        server.join().unwrap();
        let bodies = recorded.lock().unwrap().clone();
        assert_eq!(bodies.len(), 2);
        assert!(bodies[0].contains("First question"));
        let title_body = &bodies[1];
        assert!(title_body.contains("You name conversations"));
        assert!(!title_body.contains("\"tools\""));
        assert!(title_body.contains("\"model\":\"test-model\""));
        assert!(title_body.contains("\"effort\":\"low\""));
        let sessions = workbench.host.as_ref().unwrap().sessions().unwrap();
        let meta = sessions
            .into_iter()
            .find(|meta| meta.id == done["activeId"].as_str().unwrap())
            .unwrap();
        assert_eq!(meta.title, "Model title");
        assert!(meta.title_auto_attempted);
        assert_eq!(meta.usage.input_tokens, 5);
        assert_eq!(meta.usage.output_tokens, 2);
        assert_eq!(meta.user_turns, 1);
    }

    #[test]
    fn auto_title_does_not_overwrite_a_manual_rename_while_in_flight() {
        let (api_base, _recorded, started, release, server) =
            start_gated_title_server("Model title");
        let (mut workbench, _home) = auto_title_workbench(api_base);
        let work = tempfile::tempdir().unwrap();
        assert!(workbench.new_chat(work.path().display().to_string()));
        assert!(workbench.send("Rename me".to_string(), Vec::new()));
        let waiting = wait_for(&workbench, |snapshot| {
            snapshot["running"] == false
                && snapshot["status"] == "completed"
                && snapshot["title"] == "Rename me"
        });
        let id = waiting["activeId"].as_str().unwrap().to_string();
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(workbench.rename_session(id.clone(), "Manual title".to_string()));
        let renamed = read_snapshot(&workbench);
        assert_eq!(renamed["title"], "Manual title");
        let revision = renamed["revision"].as_u64().unwrap();
        release.send(()).unwrap();
        let done = wait_for(&workbench, |snapshot| {
            snapshot["revision"]
                .as_u64()
                .is_some_and(|value| value > revision)
        });
        assert_eq!(done["title"], "Manual title");
        assert_eq!(done["sessions"][0]["title"], "Manual title");
        assert_eq!(done["running"], false);
        assert_eq!(done["status"], "completed");
        server.join().unwrap();
        let sessions = workbench.host.as_ref().unwrap().sessions().unwrap();
        let meta = sessions.into_iter().find(|meta| meta.id == id).unwrap();
        assert_eq!(meta.title, "Manual title");
        assert!(meta.title_user_set);
    }

    #[test]
    fn failed_auto_title_keeps_the_first_line_fallback() {
        let (api_base, _recorded, started, release, server) = start_gated_title_server("");
        let (mut workbench, _home) = auto_title_workbench(api_base);
        let work = tempfile::tempdir().unwrap();
        assert!(workbench.new_chat(work.path().display().to_string()));
        assert!(workbench.send("Keep first line".to_string(), Vec::new()));
        let waiting = wait_for(&workbench, |snapshot| {
            snapshot["running"] == false
                && snapshot["status"] == "completed"
                && snapshot["title"] == "Keep first line"
        });
        let revision = waiting["revision"].as_u64().unwrap();
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        release.send(()).unwrap();
        let done = wait_for(&workbench, |snapshot| {
            snapshot["revision"]
                .as_u64()
                .is_some_and(|value| value > revision)
        });
        assert_eq!(done["title"], "Keep first line");
        assert_eq!(done["sessions"][0]["title"], "Keep first line");
        server.join().unwrap();
        let sessions = workbench.host.as_ref().unwrap().sessions().unwrap();
        let meta = sessions
            .into_iter()
            .find(|meta| meta.id == done["activeId"].as_str().unwrap())
            .unwrap();
        assert_eq!(meta.title, "Keep first line");
        assert!(meta.title_auto_attempted);
        assert!(!meta.title_user_set);
    }

    #[test]
    fn cancelled_first_turn_does_not_trigger_auto_title() {
        let (api_base, server) = start_sleep_server(1);
        let (mut workbench, _home) = auto_title_workbench(api_base);
        let work = tempfile::tempdir().unwrap();
        assert!(workbench.new_chat(work.path().display().to_string()));
        assert!(workbench.send("run a long command".to_string(), Vec::new()));
        wait_for(&workbench, |snapshot| {
            snapshot["running"] == true
                && snapshot["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|event| event["kind"] == "tool" && event["running"] == true)
        });
        assert!(workbench.cancel());
        let stopped = wait_for(&workbench, |snapshot| snapshot["running"] == false);
        assert_eq!(stopped["status"], "cancelled");
        let sessions = workbench.host.as_ref().unwrap().sessions().unwrap();
        let meta = sessions
            .into_iter()
            .find(|meta| meta.id == stopped["activeId"].as_str().unwrap())
            .unwrap();
        assert_eq!(meta.title, "run a long command");
        assert!(!meta.title_auto_attempted);
        assert!(!meta.title_user_set);
        server.join().unwrap();
    }

    #[test]
    fn errored_first_turn_does_not_trigger_auto_title() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            read_request(&mut stream);
            let body = json!({"error": {"message": "bad request"}}).to_string();
            let response = format!(
                "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        });
        let (mut workbench, _home) = auto_title_workbench(format!("http://{address}/v1"));
        let work = tempfile::tempdir().unwrap();
        assert!(workbench.new_chat(work.path().display().to_string()));
        assert!(workbench.send("failing task".to_string(), Vec::new()));
        let done = wait_for(&workbench, |snapshot| {
            snapshot["running"] == false && snapshot["status"] == "error"
        });
        let sessions = workbench.host.as_ref().unwrap().sessions().unwrap();
        let meta = sessions
            .into_iter()
            .find(|meta| meta.id == done["activeId"].as_str().unwrap())
            .unwrap();
        assert_eq!(meta.title, "failing task");
        assert!(!meta.title_auto_attempted);
        assert!(!meta.title_user_set);
        server.join().unwrap();
    }
}

mod model;
mod run;
mod sync;
mod view;

use dot_code_host::{
    ApprovalOutcome, ApprovalPolicy, ApprovalResolution, CancelToken, GitAction, Host, HostError,
    PermissionEffect, QuestionAnswer, QuestionOutcome, QuestionResponse, ReviewStatus,
};
use model::{ModelCatalog, OAuthState, ReviewState, SessionData, State, snapshot_json};
use nsh_core::file_dialog::{FileFilter, OpenDialog};
use nsh_core::prelude::*;
use run::{ActiveRun, RunJob, run_blocking, spawn_run};
use serde::Deserialize;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use sync::{
    apply_project, host_metadata, lock_run, lock_state, open_session, project_for, read_session,
    refresh_capabilities, refresh_metadata, refresh_projects, resolve_image_path, spawn_models,
    spawn_oauth,
};

#[native_module("dot-code-native")]
fn native(registry: &mut Registry) {
    registry.class::<Workbench>();
}

#[class]
pub struct Workbench {
    host: Result<Host, String>,
    state: Arc<Mutex<State>>,
    active_run: Arc<Mutex<Option<ActiveRun>>>,
    next_run: u64,
    oauth_base: Option<String>,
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

#[class]
impl Workbench {
    pub fn new() -> Self {
        let host = Host::open().map_err(|error| error.to_string());
        if let Ok(host) = &host
            && host.sessions().is_ok_and(|sessions| sessions.is_empty())
            && host.recent_dirs().is_ok_and(|dirs| dirs.is_empty())
            && let Ok(cwd) = std::env::current_dir()
        {
            let _ = host.remember_dir(&cwd);
        }
        Self::with_host(host)
    }

    fn with_host(host: Result<Host, String>) -> Self {
        Self {
            host,
            state: Arc::new(Mutex::new(State::default())),
            active_run: Arc::new(Mutex::new(None)),
            next_run: 0,
            oauth_base: None,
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
        state.loading = false;
        state.revision = state.revision.wrapping_add(1);
        snapshot_json(&state)
    }

    pub fn poll(&self, since: u64) -> Option<String> {
        let state = lock_state(&self.state);
        (state.revision != since).then(|| snapshot_json(&state))
    }

    pub fn set_query(&mut self, query: String) -> bool {
        let mut state = lock_state(&self.state);
        state.query = query;
        state.revision = state.revision.wrapping_add(1);
        true
    }

    pub fn cancel(&mut self) -> bool {
        let running = lock_state(&self.state).running.clone();
        let Some(session_id) = running else {
            return false;
        };
        let cancelled = {
            let run = lock_run(&self.active_run);
            if let Some(active) = run.as_ref().filter(|run| run.session_id == session_id) {
                active.cancel.cancel();
                true
            } else {
                false
            }
        };
        if !cancelled {
            return false;
        }
        let mut state = lock_state(&self.state);
        if state.running.as_deref() == Some(session_id.as_str()) {
            state.cancelling = true;
            state.revision = state.revision.wrapping_add(1);
            true
        } else {
            false
        }
    }

    pub fn rename_session(&mut self, id: String, title: String) -> bool {
        let title = title.trim().to_string();
        if title.is_empty() || lock_state(&self.state).running.as_deref() == Some(id.as_str()) {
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
                state.revision = state.revision.wrapping_add(1);
                true
            }
            Err(error) => {
                state.error = Some(error);
                state.revision = state.revision.wrapping_add(1);
                false
            }
        }
    }

    pub fn delete_session(&mut self, id: String) -> bool {
        if lock_state(&self.state).running.as_deref() == Some(id.as_str()) {
            return false;
        }
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => {
                let mut state = lock_state(&self.state);
                state.error = Some(error.clone());
                state.revision = state.revision.wrapping_add(1);
                return false;
            }
        };
        if let Err(error) = host.remove_session(&id) {
            let mut state = lock_state(&self.state);
            state.error = Some(error.to_string());
            state.revision = state.revision.wrapping_add(1);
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
                state.active = Some(meta.id.clone());
                state.current_project = meta.cwd.clone();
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
        state.revision = state.revision.wrapping_add(1);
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
        state.revision = state.revision.wrapping_add(1);
        json!({
            "ok": true,
            "message": format!("Approval policy set to {}.", parsed.as_str())
        })
        .to_string()
    }

    pub fn git_action(&mut self, cwd: String, action: String) -> String {
        if lock_state(&self.state).running.is_some() {
            return error_json("Cannot run git actions while a session is running.");
        }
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

    pub fn commit(&mut self, cwd: String, message: String) -> String {
        if lock_state(&self.state).running.is_some() {
            return error_json("Cannot commit while a session is running.");
        }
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
        if lock_state(&self.state).running.is_some() {
            return error_json("Cannot unstage while a session is running.");
        }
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
        if lock_state(&self.state).running.is_some() {
            return error_json("Cannot undo a commit while a session is running.");
        }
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
        if lock_state(&self.state).running.is_some() {
            return error_json("Cannot create a worktree while a session is running.");
        }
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
                self.reload_capabilities();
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
        if lock_state(&self.state).running.is_some() {
            return error_json("Cannot merge a worktree while a session is running.");
        }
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
        if lock_state(&self.state).running.is_some() {
            return error_json("Cannot remove a worktree while a session is running.");
        }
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
                state.revision = state.revision.wrapping_add(1);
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
                state.revision = state.revision.wrapping_add(1);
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
            state.revision = state.revision.wrapping_add(1);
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
            state.revision = state.revision.wrapping_add(1);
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
            state.running.as_deref() == Some(id.as_str())
                && state.cache.contains_key(&id)
                && state.sessions.iter().any(|meta| meta.id == id)
        };
        if already_live {
            let cwd = {
                let state = lock_state(&self.state);
                state
                    .sessions
                    .iter()
                    .find(|meta| meta.id == id)
                    .map(|meta| meta.cwd.clone())
                    .unwrap_or_default()
            };
            let project = project_for(&self.host, &cwd);
            let mut state = lock_state(&self.state);
            state.active = Some(id.clone());
            state.current_project = cwd;
            state.loading = false;
            state.initialized = true;
            if let Some(project) = project {
                state
                    .project_meta
                    .insert(project.cwd.clone(), project.clone());
                apply_project(&mut state, project);
            }
            if let Ok(host) = &self.host {
                refresh_capabilities(host, &mut state);
            }
            state.revision = state.revision.wrapping_add(1);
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
                state.active = Some(meta.id.clone());
                state.current_project = meta.cwd.clone();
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
                if let Some(project) = project {
                    state
                        .project_meta
                        .insert(project.cwd.clone(), project.clone());
                    apply_project(&mut state, project);
                }
                if let Ok(host) = &self.host {
                    refresh_capabilities(host, &mut state);
                }
                state.error = None;
                state.loading = false;
                state.revision = state.revision.wrapping_add(1);
                true
            }
            Err(error) => {
                state.error = Some(error);
                state.revision = state.revision.wrapping_add(1);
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
        state.revision = state.revision.wrapping_add(1);
        true
    }

    pub fn set_archived_view(&mut self, enabled: bool) -> bool {
        let mut state = lock_state(&self.state);
        state.archived_view = enabled;
        state.revision = state.revision.wrapping_add(1);
        true
    }

    pub fn new_chat(&mut self, cwd: String) -> bool {
        if lock_state(&self.state).running.is_some() {
            return false;
        }
        let cwd = cwd.trim();
        if cwd.is_empty() {
            return false;
        }
        let host = match &self.host {
            Ok(host) => host,
            Err(_) => return false,
        };
        let project = match host.remember_dir(Path::new(cwd)) {
            Ok(project) if project.exists => project,
            _ => return false,
        };
        let (default_connection, default_model, profiles) = host_metadata(host);
        let mut state = lock_state(&self.state);
        state.current_project = project.cwd.clone();
        state.active = None;
        state.archived_view = false;
        state.initialized = true;
        state.loading = false;
        state.cancelling = false;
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
        state.revision = state.revision.wrapping_add(1);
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
        state.revision = state.revision.wrapping_add(1);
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
        state.revision = state.revision.wrapping_add(1);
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
        let mut state = lock_state(&self.state);
        let has_sessions = state.sessions.iter().any(|session| session.cwd == key);
        if state.current_project == key && !has_sessions {
            let active_cwd = state.active.as_deref().and_then(|id| {
                state
                    .sessions
                    .iter()
                    .find(|session| session.id == id)
                    .map(|session| session.cwd.clone())
            });
            let replacement = active_cwd
                .filter(|cwd| !cwd.is_empty() && cwd != &key)
                .or_else(|| recents.iter().find(|dir| !dir.is_empty()).cloned())
                .or_else(|| {
                    state
                        .sessions
                        .iter()
                        .find(|session| !session.archived && session.cwd != key)
                        .map(|session| session.cwd.clone())
                })
                .or_else(|| {
                    state
                        .sessions
                        .iter()
                        .find(|session| session.cwd != key)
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
            state.cwd.clear();
            state.project_root.clear();
            state.trusted = false;
            state.active = None;
        }
        refresh_capabilities(&host, &mut state);
        state.error = None;
        state.revision = state.revision.wrapping_add(1);
        json!({"ok": true, "cwd": state.current_project}).to_string()
    }

    pub async fn choose_folder(this: Instance<Self>, initial: String) -> String {
        let _ = &this;
        let mut dialog = OpenDialog::folders().button_label("Choose Folder");
        let initial = initial.trim();
        if !initial.is_empty() && Path::new(initial).is_dir() {
            dialog = dialog.directory(initial);
        }
        match pick_paths(dialog).await {
            Ok(Some(paths)) => match paths.first() {
                Some(path) => json!({"ok": true, "cwd": path.display().to_string()}).to_string(),
                None => json!({"ok": true, "cancelled": true}).to_string(),
            },
            Ok(None) => json!({"ok": true, "cancelled": true}).to_string(),
            Err(error) => error_json(error),
        }
    }

    pub async fn choose_images(this: Instance<Self>, initial: String) -> String {
        let _ = &this;
        let mut dialog = OpenDialog::files()
            .multiple(true)
            .button_label("Attach")
            .title("Attach images")
            .filter(FileFilter::new(
                "Images",
                ["png", "jpg", "jpeg", "gif", "webp"],
            ));
        let initial = initial.trim();
        if !initial.is_empty() && Path::new(initial).is_dir() {
            dialog = dialog.directory(initial);
        }
        match pick_paths(dialog).await {
            Ok(Some(paths)) => {
                let paths: Vec<String> = paths
                    .into_iter()
                    .map(|path| path.display().to_string())
                    .collect();
                json!({"ok": true, "paths": paths}).to_string()
            }
            Ok(None) => json!({"ok": true, "cancelled": true}).to_string(),
            Err(error) => error_json(error),
        }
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

    fn set_session_archived(&mut self, id: &str, archived: bool) -> bool {
        if lock_state(&self.state).running.as_deref() == Some(id) {
            return false;
        }
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => {
                let mut state = lock_state(&self.state);
                state.error = Some(error.clone());
                state.revision = state.revision.wrapping_add(1);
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
                state.revision = state.revision.wrapping_add(1);
                true
            }
            Err(error) => {
                state.error = Some(error.to_string());
                state.revision = state.revision.wrapping_add(1);
                false
            }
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
                        .map(|meta| meta.cwd.clone())
                        .filter(|cwd| !cwd.is_empty())
                        .unwrap_or_else(|| state.current_project.clone())
                };
                let root_text = root.display().to_string();
                let target = host.inspect_project(Path::new(path)).ok();
                let current = host.inspect_project(Path::new(&current_cwd)).ok();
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
                state.revision = state.revision.wrapping_add(1);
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
                state.models = ModelCatalog {
                    connection,
                    loading: false,
                    models: Vec::new(),
                    error: Some(error.clone()),
                };
                state.revision = state.revision.wrapping_add(1);
                return false;
            }
        };
        {
            let mut state = lock_state(&self.state);
            state.models = ModelCatalog {
                connection: connection.clone(),
                loading: true,
                models: Vec::new(),
                error: None,
            };
            state.revision = state.revision.wrapping_add(1);
        }
        spawn_models(host, Arc::clone(&self.state), connection);
        true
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
                state.revision = state.revision.wrapping_add(1);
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
                state.revision = state.revision.wrapping_add(1);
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
                state.revision = state.revision.wrapping_add(1);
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
                state.revision = state.revision.wrapping_add(1);
                json!({"ok": true, "message": message}).to_string()
            }
            Err(error) => error_json(error.to_string()),
        }
    }

    pub fn select_model(&mut self, connection: String, model: String) -> String {
        if lock_state(&self.state).running.is_some() {
            return error_json("cannot switch models while a run is active");
        }
        let active_id = lock_state(&self.state).active.clone();
        let Some(active_id) = active_id else {
            return error_json("select a session before choosing a model");
        };
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => return error_json(error.clone()),
        };
        match host.set_session_model(&active_id, &connection, &model) {
            Ok(updated_meta) => {
                let message = format!(
                    "Model set to {} for this session on {connection}.",
                    updated_meta.model
                );
                let mut state = lock_state(&self.state);
                if let Some(existing) = state
                    .sessions
                    .iter_mut()
                    .find(|existing| existing.id == updated_meta.id)
                {
                    *existing = updated_meta;
                }
                state.error = None;
                state.revision = state.revision.wrapping_add(1);
                json!({"ok": true, "message": message}).to_string()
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
                state.revision = state.revision.wrapping_add(1);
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
                state.revision = state.revision.wrapping_add(1);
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
            state.revision = state.revision.wrapping_add(1);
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
        let text = lock_state(&self.state).retry_text_for_active();
        let Some(text) = text else {
            return false;
        };
        self.send(text, Vec::new())
    }

    pub fn shutdown(&mut self) -> bool {
        let token = lock_run(&self.active_run)
            .as_ref()
            .map(|run| run.cancel.clone());
        let Some(token) = token else {
            return false;
        };
        token.cancel();
        let mut state = lock_state(&self.state);
        if state.running.is_some() {
            state.cancelling = true;
            state.revision = state.revision.wrapping_add(1);
        }
        true
    }

    pub fn send(&mut self, text: String, images: Vec<String>) -> bool {
        let text = text.trim().to_string();
        if (text.is_empty() && images.is_empty()) || lock_state(&self.state).running.is_some() {
            return false;
        }
        let host = match &self.host {
            Ok(host) => host.clone(),
            Err(error) => {
                let mut state = lock_state(&self.state);
                state.error = Some(error.clone());
                state.revision = state.revision.wrapping_add(1);
                return false;
            }
        };
        if lock_state(&self.state).active.is_none() {
            let project = lock_state(&self.state).current_project.clone();
            if project.is_empty() {
                let mut state = lock_state(&self.state);
                state.error = Some("add or select a project before starting a chat".to_string());
                state.revision = state.revision.wrapping_add(1);
                return false;
            }
            let title = if text.is_empty() {
                "Image attachment"
            } else {
                text.as_str()
            };
            if let Err(error) = open_session(&host, &self.state, Path::new(&project), Some(title)) {
                let mut state = lock_state(&self.state);
                state.error = Some(error);
                state.revision = state.revision.wrapping_add(1);
                return false;
            }
        }
        let (session_id, meta) = {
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
            state.running = Some(session_id.clone());
            state.cancelling = false;
            state.loading = true;
            state.error = None;
            state.revision = state.revision.wrapping_add(1);
        }
        self.next_run = self.next_run.wrapping_add(1);
        let run_id = self.next_run;
        {
            let mut run = lock_run(&self.active_run);
            *run = Some(ActiveRun {
                session_id: session_id.clone(),
                run_id,
                cancel: token.clone(),
            });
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
            run_id,
        });
        true
    }

    fn load(&self, host: &Host) -> Result<(), String> {
        let mut sessions = host.sessions().map_err(|error| error.to_string())?;
        let (default_connection, default_model, profiles) = host_metadata(host);
        for meta in &mut sessions {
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
        let mut current_project = if initialized {
            previous_project
        } else {
            String::new()
        };
        if current_project.is_empty() {
            current_project = active
                .as_deref()
                .and_then(|id| sessions.iter().find(|meta| meta.id == id))
                .map(|meta| meta.cwd.clone())
                .unwrap_or_default();
        }
        if current_project.is_empty() {
            current_project = host
                .recent_dirs()
                .unwrap_or_default()
                .into_iter()
                .next()
                .unwrap_or_default();
        }
        if current_project.is_empty() {
            current_project = sessions
                .first()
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
            state.cwd = state.current_project.clone();
            state.project_root.clear();
            state.trusted = false;
        }
        refresh_capabilities(host, &mut state);
        Ok(())
    }
}

impl Workbench {
    fn resolved_cwd(&self, raw: &str) -> Result<PathBuf, String> {
        let raw = raw.trim();
        let value = if raw.is_empty() {
            lock_state(&self.state).current_project.clone()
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

    fn reload_capabilities(&mut self) {
        if let Ok(host) = &self.host {
            let mut state = lock_state(&self.state);
            refresh_capabilities(host, &mut state);
            state.revision = state.revision.wrapping_add(1);
        }
    }
}

impl Default for Workbench {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Workbench {
    fn drop(&mut self) {
        if let Some(run) = lock_run(&self.active_run).as_ref() {
            run.cancel.cancel();
        }
    }
}

fn error_json(message: impl Into<String>) -> String {
    json!({"ok": false, "error": message.into()}).to_string()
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
    use std::thread;
    use std::time::{Duration, Instant};

    fn read_snapshot(workbench: &Workbench) -> Value {
        let raw = {
            let state = lock_state(&workbench.state);
            snapshot_json(&state)
        };
        serde_json::from_str(&raw).unwrap()
    }

    fn wait_for(workbench: &Workbench, condition: impl Fn(&Value) -> bool) -> Value {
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
        let mut workbench = Workbench::with_host(Ok(host));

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
        let mut workbench = Workbench::with_host(Ok(host));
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
        let mut workbench = Workbench::with_host(Ok(host));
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

    fn start_text_server() -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            read_request(&mut stream);
            let body = concat!(
                "event: response.output_text.delta\n",
                "data: {\"type\":\"response.output_text.delta\",\"delta\":\"OK\"}\n\n",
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
            let (mut stream, _) = listener.accept().unwrap();
            *captured.lock().unwrap() = read_request(&mut stream);
            let body = concat!(
                "event: response.output_text.delta\n",
                "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Image described\"}\n\n",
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
        let mut workbench = Workbench::with_host(Ok(host));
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
        let mut workbench = Workbench::with_host(Ok(host));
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
        let mut workbench = Workbench::with_host(Ok(host));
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
    fn custom_connections_explicit_defaults_and_sign_out_refresh_profiles() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let mut workbench = Workbench::with_host(Ok(host));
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

        let mut workbench = Workbench::with_host(Ok(host));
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
        let mut workbench = Workbench::with_host(Ok(host));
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
        let mut workbench = Workbench::with_host(Ok(host));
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
                    .filter(|event| event["kind"] == "tool")
                    .count()
                    >= 2
        });
        assert_eq!(resumed["retryText"], Value::Null);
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
        let mut workbench = Workbench::with_host(Ok(host));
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
        let mut workbench = Workbench::with_host(Ok(host));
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
        let mut workbench = Workbench::with_host(Ok(host));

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
        let mut workbench = Workbench::with_host(Ok(host));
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
        let revision = done["revision"].as_u64().unwrap();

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
}

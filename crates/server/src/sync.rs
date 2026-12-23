use crate::model::{ReviewState, SessionData, State};
use crate::run::{ActiveRun, run_blocking};
use dot_code_host::{
    CancelToken, CommitSummary, ConnectionDraft, GitStatus, Host, OAuthOptions, ProfileInfo,
    ProjectInfo, ReviewStatus, SessionMeta, WorktreeList, clean_title,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

pub(crate) fn project_for(host: &Result<Host, String>, cwd: &str) -> Option<ProjectInfo> {
    let host = host.as_ref().ok()?;
    if cwd.is_empty() || host.is_workspace_dir(Path::new(cwd)) {
        return None;
    }
    host.inspect_project(Path::new(cwd)).ok()
}

pub(crate) fn apply_project(state: &mut State, project: ProjectInfo) {
    state.cwd = project.cwd;
    state.project_root = project.root;
    state.trusted = project.trusted;
}

pub(crate) fn host_metadata(host: &Host) -> (Option<String>, String, Vec<ProfileInfo>) {
    let status = host.status().ok();
    let default_connection = status
        .as_ref()
        .and_then(|report| report.default_connection.clone());
    let default_model = status
        .as_ref()
        .and_then(|report| {
            let name = report.default_connection.as_deref()?;
            report
                .connections
                .iter()
                .find(|connection| connection.name == name)
                .map(|connection| connection.model.clone())
        })
        .unwrap_or_default();
    (
        default_connection,
        default_model,
        host.profiles().unwrap_or_default(),
    )
}

pub(crate) fn refresh_metadata(host: &Host, state: &mut State) {
    let (default_connection, default_model, profiles) = host_metadata(host);
    state.default_connection = default_connection;
    state.default_model = default_model;
    state.profiles = profiles;
    refresh_projects(host, state);
    refresh_capabilities(host, state);
}

pub(crate) fn apply_session_windows(state: &mut State, sessions: &[SessionMeta]) {
    for session in &mut state.sessions {
        if let Some(meta) = sessions.iter().find(|meta| meta.id == session.id) {
            session.context_window = meta.context_window;
            session.context_window_source = meta.context_window_source;
        }
    }
    if let Some(active_id) = state.active.clone()
        && let Some(meta) = sessions.iter().find(|meta| meta.id == active_id)
        && let Some(data) = state.cache.get_mut(&active_id)
    {
        data.set_context_window(meta.context_window);
    }
}

pub(crate) fn refresh_capabilities(host: &Host, state: &mut State) {
    let cwd_text = state.current_project.clone();
    if cwd_text.is_empty() {
        let reason = Some("No project is selected.".to_string());
        state.git = GitStatus {
            reason: reason.clone(),
            ..GitStatus::default()
        };
        state.commit = CommitSummary {
            reason: reason.clone(),
            ..CommitSummary::default()
        };
        state.worktrees = WorktreeList {
            reason: reason.clone(),
            ..WorktreeList::default()
        };
        state.skills.clear();
        if !state.review.cwd.is_empty() {
            state.review = ReviewState {
                status: ReviewStatus {
                    reason,
                    ..ReviewStatus::default()
                },
                ..ReviewState::default()
            };
        }
    } else {
        let cwd = Path::new(&cwd_text);
        state.git = host.git_status(cwd);
        state.commit = host.commit_summary(cwd);
        state.worktrees = host.worktrees(cwd);
        state.skills = host.skills(cwd);
        if state.review.cwd != cwd_text {
            state.review = ReviewState {
                cwd: cwd_text,
                ..ReviewState::default()
            };
        }
    }
    state.tool_permissions = host.tool_permissions();
    state.recovery = host.recovery_status();
    state.highlights = host.highlights_status();
    state.inbox = host.inbox(state.active.as_deref());
    state.usage = host.usage_summary(state.active.as_deref());
    state.usage_limit = host.usage_limit(state.active.as_deref());
    state.turn_stats = host.turn_stats(state.active.as_deref());
    state.recap = host.recap_status(state.active.as_deref());
    state.approval_policy = host.approval_policy().unwrap_or(state.approval_policy);
}

pub(crate) fn refresh_projects(host: &Host, state: &mut State) {
    let ignored = host.ignored_projects().unwrap_or_default();
    let ignored_dir = |cwd: &str| ignored.iter().any(|dir| dir == cwd);
    let mut projects = std::collections::BTreeMap::new();
    let mut recent_dirs = Vec::new();
    for dir in host.recent_dirs().unwrap_or_default() {
        if host.is_workspace_dir(Path::new(&dir)) {
            continue;
        }
        let info = host.inspect_project(Path::new(&dir)).ok();
        let key = info
            .as_ref()
            .filter(|project| project.exists)
            .map(|project| project.cwd.clone())
            .unwrap_or(dir);
        if ignored_dir(&key)
            || info
                .as_ref()
                .is_some_and(|project| ignored_dir(&project.cwd))
        {
            continue;
        }
        if !key.is_empty() && !host.is_workspace_dir(Path::new(&key)) && !recent_dirs.contains(&key)
        {
            recent_dirs.push(key);
        }
        if let Some(info) = info
            && !host.is_workspace_dir(Path::new(&info.cwd))
        {
            projects.insert(info.cwd.clone(), info);
        }
    }
    for session in &state.sessions {
        if session.no_project
            || host.is_workspace_dir(Path::new(&session.cwd))
            || ignored_dir(&session.cwd)
        {
            continue;
        }
        if let Ok(info) = host.inspect_project(Path::new(&session.cwd)) {
            if ignored_dir(&info.cwd) {
                continue;
            }
            projects.insert(info.cwd.clone(), info);
        }
    }
    if !state.current_project.is_empty() {
        if host.is_workspace_dir(Path::new(&state.current_project))
            || ignored_dir(&state.current_project)
        {
            state.current_project.clear();
        } else if let Ok(info) = host.inspect_project(Path::new(&state.current_project)) {
            let key = if info.exists {
                info.cwd.clone()
            } else {
                state.current_project.clone()
            };
            if ignored_dir(&key) || ignored_dir(&info.cwd) {
                state.current_project.clear();
            } else {
                state.current_project = key.clone();
                projects.insert(key, info);
            }
        }
    }
    state.recent_dirs = recent_dirs;
    state.ignored_projects = ignored;
    state.project_meta = projects;
}

pub(crate) fn open_workspace_session(
    host: &Host,
    state: &Mutex<State>,
    title: Option<&str>,
) -> Result<SessionMeta, String> {
    let mut meta = host
        .create_session_without_project()
        .map_err(|error| error.to_string())?;
    if let Some(title) = title {
        meta.title = clean_title(title);
    }
    let (default_connection, default_model, profiles) = host_metadata(host);
    let mut state = lock_state(state);
    let id = meta.id.clone();
    state
        .cache
        .insert(id.clone(), SessionData::from_meta(&meta));
    state.sessions.insert(0, meta.clone());
    state.active = Some(id);
    state.current_project.clear();
    state.archived_view = false;
    state.cwd = meta.cwd.clone();
    state.project_root.clear();
    state.trusted = false;
    state.default_connection = default_connection;
    state.default_model = default_model;
    state.profiles = profiles;
    refresh_projects(host, &mut state);
    refresh_capabilities(host, &mut state);
    state.error = None;
    state.loading_sessions.clear();
    state.initialized = true;
    state.bump();
    Ok(meta)
}

pub(crate) fn open_session(
    host: &Host,
    state: &Mutex<State>,
    cwd: &Path,
    title: Option<&str>,
) -> Result<SessionMeta, String> {
    let mut meta = host
        .create_session(cwd)
        .map_err(|error| error.to_string())?;
    if let Some(title) = title {
        meta.title = clean_title(title);
    }
    let (default_connection, default_model, profiles) = host_metadata(host);
    let mut state = lock_state(state);
    let id = meta.id.clone();
    state
        .cache
        .insert(id.clone(), SessionData::from_meta(&meta));
    state.sessions.insert(0, meta.clone());
    state.active = Some(id);
    state.current_project = meta.cwd.clone();
    state.archived_view = false;
    state.cwd = meta.cwd.clone();
    state.default_connection = default_connection;
    state.default_model = default_model;
    state.profiles = profiles;
    refresh_projects(host, &mut state);
    if let Some(project) = state.project_meta.get(&meta.cwd).cloned() {
        apply_project(&mut state, project);
    }
    refresh_capabilities(host, &mut state);
    state.error = None;
    state.loading_sessions.clear();
    state.initialized = true;
    state.bump();
    Ok(meta)
}

pub(crate) fn spawn_models(host: Host, state: Arc<Mutex<State>>, connection: String, request: u64) {
    run_blocking(move || {
        let result = host.models(Some(&connection));
        let sessions = result.is_ok().then(|| host.sessions().ok()).flatten();
        let mut state = lock_state(&state);
        if state.models.connection != connection || state.models.request != request {
            return;
        }
        state.models.loading = false;
        match result {
            Ok(models) => {
                state.models.models = models;
                state.models.error = None;
            }
            Err(error) => {
                state.models.models = Vec::new();
                state.models.error = Some(error.to_string());
            }
        }
        if let Some(sessions) = sessions {
            apply_session_windows(&mut state, &sessions);
        }
        state.bump();
    });
}

pub(crate) fn spawn_connection_models(
    host: Host,
    state: Arc<Mutex<State>>,
    connection: String,
    request: u64,
) {
    run_blocking(move || {
        let result = host.models(Some(&connection));
        let sessions = result.is_ok().then(|| host.sessions().ok()).flatten();
        let mut state = lock_state(&state);
        let Some(catalog) = state.model_catalogs.get_mut(&connection) else {
            return;
        };
        if catalog.request != request {
            return;
        }
        catalog.loading = false;
        match result {
            Ok(models) => {
                catalog.models = models;
                catalog.error = None;
            }
            Err(error) => {
                catalog.models = Vec::new();
                catalog.error = Some(error.to_string());
            }
        }
        if let Some(sessions) = sessions {
            apply_session_windows(&mut state, &sessions);
        }
        state.bump();
    });
}

pub(crate) fn spawn_models_probe(
    host: Host,
    state: Arc<Mutex<State>>,
    key: String,
    draft: ConnectionDraft,
    request: u64,
) {
    run_blocking(move || {
        let result = host.probe_models(&draft);
        let mut state = lock_state(&state);
        let Some(probe) = state
            .model_probes
            .get_mut(&key)
            .filter(|probe| probe.request == request)
        else {
            return;
        };
        probe.loading = false;
        match result {
            Ok(models) => {
                probe.models = models;
                probe.error = None;
            }
            Err(error) => {
                probe.models = Vec::new();
                probe.error = Some(error.to_string());
            }
        }
        state.bump();
    });
}

pub(crate) fn spawn_oauth(
    host: Host,
    state: Arc<Mutex<State>>,
    no_browser: bool,
    auth_base: Option<String>,
) {
    run_blocking(move || {
        let options = OAuthOptions {
            default: true,
            no_browser,
            auth_base,
        };
        let result = host.login_chatgpt(&options, &mut |line| {
            let mut state = lock_state(&state);
            if let Some(url) = line.lines().find(|line| line.starts_with("http")) {
                state.oauth.url = Some(url.to_string());
            }
            state.oauth.message = Some(line.to_string());
            state.bump();
        });
        let metadata = result.is_ok().then(|| host_metadata(&host));
        let mut state = lock_state(&state);
        state.oauth.pending = false;
        match result {
            Ok(outcome) => {
                state.oauth.url = None;
                state.oauth.error = None;
                state.oauth.message = Some(outcome.message);
                if let Some((default_connection, default_model, profiles)) = metadata {
                    state.default_connection = default_connection;
                    state.default_model = default_model;
                    state.profiles = profiles;
                }
            }
            Err(error) => {
                state.oauth.message = None;
                state.oauth.error = Some(error.to_string());
            }
        }
        state.bump();
    });
}

pub(crate) fn read_session(host: &Host, id: &str) -> Result<(SessionMeta, SessionData), String> {
    let meta = host
        .sessions()
        .map_err(|error| error.to_string())?
        .into_iter()
        .find(|meta| meta.id == id)
        .ok_or_else(|| format!("session not found: {id}"))?;
    let events = host.events(&meta.id).map_err(|error| error.to_string())?;
    let data = SessionData::from_events(&meta, &events);
    Ok((meta, data))
}

pub(crate) fn lock_state(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(crate) fn lock_run(
    run: &Mutex<BTreeMap<String, ActiveRun>>,
) -> MutexGuard<'_, BTreeMap<String, ActiveRun>> {
    run.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(crate) fn resolve_image_path(state: &State, raw: &str) -> PathBuf {
    let path = PathBuf::from(raw.trim());
    if path.is_absolute() {
        return path;
    }
    let base = state
        .active
        .as_deref()
        .and_then(|id| state.sessions.iter().find(|meta| meta.id == id))
        .map(|meta| meta.cwd.clone())
        .filter(|cwd| !cwd.is_empty())
        .or_else(|| (!state.current_project.is_empty()).then(|| state.current_project.clone()))
        .unwrap_or_else(|| {
            std::env::current_dir()
                .map(|dir| dir.display().to_string())
                .unwrap_or_default()
        });
    PathBuf::from(base).join(path)
}

pub(crate) fn spawn_shell(
    host: Host,
    state: Arc<Mutex<State>>,
    session_id: String,
    command: String,
    share: bool,
    cancel: CancelToken,
    run_id: u64,
) {
    run_blocking(move || {
        let result = host.run_shell(&session_id, &command, share, &cancel);
        let mut state = lock_state(&state);
        match result {
            Ok(outcome) => {
                state.apply_stored(&session_id, &outcome.started, true);
                state.apply_stored(&session_id, &outcome.finished, true);
                if state.active.as_deref() == Some(session_id.as_str()) {
                    state.error = None;
                }
            }
            Err(error) => {
                if state.active.as_deref() == Some(session_id.as_str()) {
                    state.error = Some(error.to_string());
                }
            }
        }
        if state
            .shell
            .as_ref()
            .is_some_and(|shell| shell.run_id == run_id)
        {
            state.shell = None;
        }
        state.bump();
    });
}

pub(crate) fn spawn_suggestion(
    host: Host,
    state: Arc<Mutex<State>>,
    session_id: String,
    turn: u32,
    cancel: CancelToken,
) {
    run_blocking(move || {
        let result = host.suggest_next_with_cancel(&session_id, turn, &cancel);
        let mut state = lock_state(&state);
        let key = (session_id.clone(), turn);
        state.suggestion_cancels.remove(&key);
        let updated = match state.suggestion_cache.get_mut(&key) {
            Some(entry) => {
                if entry.status == "cancelled" {
                    return;
                }
                match result {
                    Ok(text) => {
                        entry.status = "ready".to_string();
                        entry.text = text;
                        entry.error = None;
                    }
                    Err(_error) if cancel.is_cancelled() => {
                        entry.status = "cancelled".to_string();
                        entry.text.clear();
                        entry.error = None;
                    }
                    Err(error) => {
                        entry.status = "failed".to_string();
                        entry.text.clear();
                        entry.error = Some(error.to_string());
                    }
                }
                Some(entry.clone())
            }
            None => None,
        };
        if let Some(updated) = updated {
            let current = state.suggestion_last.as_ref().is_some_and(|suggestion| {
                suggestion.session_id == session_id && suggestion.turn == turn
            });
            if current || state.active.as_deref() == Some(session_id.as_str()) {
                state.suggestion_last = Some(updated);
            }
            state.bump();
        }
    });
}

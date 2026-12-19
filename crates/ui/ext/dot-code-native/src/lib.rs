mod model;

use dot_code_host::{
    CancelToken, Host, HostError, OAuthOptions, ProfileInfo, ProjectInfo, RunOptions, RunSelection,
    SessionMeta,
};
use model::{ModelCatalog, OAuthState, SessionData, State, snapshot_json};
use nsh_core::prelude::*;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

#[native_module("dot-code-native")]
fn native(registry: &mut Registry) {
    registry.class::<Workbench>();
}

#[class]
pub struct Workbench {
    host: Result<Host, String>,
    cwd: PathBuf,
    state: Arc<Mutex<State>>,
    active_run: Arc<Mutex<Option<ActiveRun>>>,
    next_run: u64,
    oauth_base: Option<String>,
}

struct ActiveRun {
    session_id: String,
    run_id: u64,
    cancel: CancelToken,
}

#[class]
impl Workbench {
    pub fn new() -> Self {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        Self::with_host(Host::open().map_err(|error| error.to_string()), cwd)
    }

    fn with_host(host: Result<Host, String>, cwd: PathBuf) -> Self {
        Self {
            host,
            cwd,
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
                state.sessions.first().map(|meta| meta.id.clone())
            } else {
                None
            }
        };
        let loaded = next.map(|next_id| read_session(&host, &next_id));
        let mut state = lock_state(&self.state);
        match loaded {
            Some(Ok((meta, data))) => {
                state.active = Some(meta.id.clone());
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
            state.active = Some(id);
            state.loading = false;
            if let Some(project) = project {
                apply_project(&mut state, project);
            }
            state.revision = state.revision.wrapping_add(1);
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
        match result {
            Ok((meta, data)) => {
                state.active = Some(meta.id.clone());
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
                    apply_project(&mut state, project);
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
        }
    }

    pub fn create_session(&mut self, cwd: String) -> String {
        if lock_state(&self.state).running.is_some() {
            return error_json("a run is active; wait for it to finish or cancel it");
        }
        let cwd = cwd.trim();
        if cwd.is_empty() {
            return error_json("working directory is required");
        }
        let host = match &self.host {
            Ok(host) => host,
            Err(error) => return error_json(error.clone()),
        };
        match open_session(host, &self.state, Path::new(cwd)) {
            Ok(meta) => json!({"ok": true, "cwd": meta.cwd}).to_string(),
            Err(error) => error_json(error),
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
                let active_cwd = {
                    let state = lock_state(&self.state);
                    state
                        .active
                        .as_deref()
                        .and_then(|id| state.sessions.iter().find(|meta| meta.id == id))
                        .map(|meta| meta.cwd.clone())
                        .unwrap_or_else(|| state.cwd.clone())
                };
                let project = host.inspect_project(Path::new(&active_cwd)).ok();
                let mut state = lock_state(&self.state);
                if let Some(project) = project {
                    apply_project(&mut state, project);
                }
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
        match host.logout(Some(&service)) {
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
        self.send(text)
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

    pub fn send(&mut self, text: String) -> bool {
        let text = text.trim().to_string();
        if text.is_empty() || lock_state(&self.state).running.is_some() {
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
        if lock_state(&self.state).active.is_none()
            && let Err(error) = open_session(&host, &self.state, &self.cwd)
        {
            let mut state = lock_state(&self.state);
            state.error = Some(error);
            state.revision = state.revision.wrapping_add(1);
            return false;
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
        let cwd = if meta.cwd.is_empty() {
            self.cwd.clone()
        } else {
            PathBuf::from(&meta.cwd)
        };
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
            cancel: token,
            run_id,
        });
        true
    }

    fn load(&self, host: &Host) -> Result<(), String> {
        let sessions = host.sessions().map_err(|error| error.to_string())?;
        let (default_connection, default_model, profiles, recent_dirs) = host_metadata(host);
        let active = {
            let state = lock_state(&self.state);
            state
                .active
                .clone()
                .filter(|id| sessions.iter().any(|meta| meta.id == *id))
                .or_else(|| sessions.first().map(|meta| meta.id.clone()))
        };
        let loaded = if let Some(id) = active.as_deref() {
            if let Some(meta) = sessions.iter().find(|meta| meta.id == id) {
                let events = host.events(id).map_err(|error| error.to_string())?;
                Some((id.to_string(), SessionData::from_events(meta, &events)))
            } else {
                None
            }
        } else {
            None
        };
        let active_cwd = active
            .as_deref()
            .and_then(|id| sessions.iter().find(|meta| meta.id == id))
            .map(|meta| meta.cwd.clone())
            .filter(|cwd| !cwd.is_empty())
            .unwrap_or_else(|| self.cwd.display().to_string());
        let project = host.inspect_project(Path::new(&active_cwd)).ok();
        let mut state = lock_state(&self.state);
        state.sessions = sessions;
        state.default_model = default_model;
        state.default_connection = default_connection;
        state.profiles = profiles;
        state.recent_dirs = recent_dirs;
        state.active = active;
        if let Some((id, data)) = loaded {
            state.cache.insert(id, data);
        }
        if let Some(project) = project {
            apply_project(&mut state, project);
        } else {
            state.cwd = active_cwd;
            state.project_root.clear();
            state.trusted = false;
        }
        Ok(())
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

fn project_for(host: &Result<Host, String>, cwd: &str) -> Option<ProjectInfo> {
    let host = host.as_ref().ok()?;
    host.inspect_project(Path::new(cwd)).ok()
}

fn apply_project(state: &mut State, project: ProjectInfo) {
    state.cwd = project.cwd;
    state.project_root = project.root;
    state.trusted = project.trusted;
}

fn host_metadata(host: &Host) -> (Option<String>, String, Vec<ProfileInfo>, Vec<String>) {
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
        host.recent_dirs().unwrap_or_default(),
    )
}

fn refresh_metadata(host: &Host, state: &mut State) {
    let (default_connection, default_model, profiles, recent_dirs) = host_metadata(host);
    state.default_connection = default_connection;
    state.default_model = default_model;
    state.profiles = profiles;
    state.recent_dirs = recent_dirs;
}

fn open_session(host: &Host, state: &Mutex<State>, cwd: &Path) -> Result<SessionMeta, String> {
    let meta = host
        .create_session(cwd)
        .map_err(|error| error.to_string())?;
    let project = host.inspect_project(Path::new(&meta.cwd)).ok();
    let (default_connection, default_model, profiles, recent_dirs) = host_metadata(host);
    let mut state = lock_state(state);
    let id = meta.id.clone();
    state
        .cache
        .insert(id.clone(), SessionData::from_meta(&meta));
    state.sessions.insert(0, meta.clone());
    state.active = Some(id);
    state.cwd = meta.cwd.clone();
    state.default_connection = default_connection;
    state.default_model = default_model;
    state.profiles = profiles;
    state.recent_dirs = recent_dirs;
    if let Some(project) = project {
        apply_project(&mut state, project);
    }
    state.error = None;
    state.loading = false;
    state.revision = state.revision.wrapping_add(1);
    Ok(meta)
}

fn spawn_models(host: Host, state: Arc<Mutex<State>>, connection: String) {
    run_blocking(move || {
        let result = host.models(Some(&connection));
        let mut state = lock_state(&state);
        if state.models.connection != connection {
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
        state.revision = state.revision.wrapping_add(1);
    });
}

fn spawn_oauth(host: Host, state: Arc<Mutex<State>>, no_browser: bool, auth_base: Option<String>) {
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
            state.revision = state.revision.wrapping_add(1);
        });
        let metadata = result.is_ok().then(|| host_metadata(&host));
        let mut state = lock_state(&state);
        state.oauth.pending = false;
        match result {
            Ok(outcome) => {
                state.oauth.url = None;
                state.oauth.error = None;
                state.oauth.message = Some(outcome.message);
                if let Some((default_connection, default_model, profiles, recent_dirs)) = metadata {
                    state.default_connection = default_connection;
                    state.default_model = default_model;
                    state.profiles = profiles;
                    state.recent_dirs = recent_dirs;
                }
            }
            Err(error) => {
                state.oauth.message = None;
                state.oauth.error = Some(error.to_string());
            }
        }
        state.revision = state.revision.wrapping_add(1);
    });
}

fn read_session(host: &Host, id: &str) -> Result<(SessionMeta, SessionData), String> {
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

fn lock_state(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn lock_run(run: &Mutex<Option<ActiveRun>>) -> MutexGuard<'_, Option<ActiveRun>> {
    run.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct RunJob {
    host: Host,
    state: Arc<Mutex<State>>,
    active_run: Arc<Mutex<Option<ActiveRun>>>,
    session_id: String,
    cwd: PathBuf,
    text: String,
    cancel: CancelToken,
    run_id: u64,
}

#[cfg(not(target_arch = "wasm32"))]
fn spawn_run(job: RunJob) {
    let RunJob {
        host,
        state,
        active_run,
        session_id,
        cwd,
        text,
        cancel,
        run_id,
    } = job;
    run_blocking(move || {
        let options = RunOptions {
            task: text,
            cwd,
            selection: RunSelection::Resume(Some(session_id.clone())),
            fork: false,
            model: None,
            provider: None,
            api_base: None,
            api_key_env: None,
            reasoning_effort: None,
            max_turns: None,
            cancel,
        };
        let result = host.run(options, &mut |stored| {
            let mut state = lock_state(&state);
            state.apply_stored(&session_id, &stored, true);
        });
        let sessions = host.sessions().ok();
        let (outcome_status, error) = match result {
            Ok(outcome) => (Some(outcome.status), None),
            Err(error) => (None, Some(error.to_string())),
        };
        let mut state = lock_state(&state);
        match (sessions, outcome_status) {
            (Some(sessions), _) => {
                let session_cost = sessions
                    .iter()
                    .find(|meta| meta.id == session_id)
                    .and_then(|meta| meta.cost_usd);
                if let Some(data) = state.cache.get_mut(&session_id) {
                    data.cost_usd = session_cost.or(data.cost_usd);
                }
                state.sessions = sessions;
            }
            (None, Some(status)) => {
                if let Some(meta) = state.sessions.iter_mut().find(|meta| meta.id == session_id) {
                    meta.status = status;
                }
            }
            (None, None) => {}
        }
        if let Some(data) = state.cache.get_mut(&session_id) {
            match error {
                Some(error) if data.error.is_none() => data.error = Some(error),
                Some(_) => {}
                None => data.finish_live(),
            }
        }
        if state.running.as_deref() == Some(session_id.as_str()) {
            state.running = None;
        }
        state.cancelling = false;
        state.loading = false;
        state.revision = state.revision.wrapping_add(1);
        drop(state);
        let mut run = lock_run(&active_run);
        if run.as_ref().is_some_and(|active| active.run_id == run_id) {
            *run = None;
        }
    });
}

#[cfg(test)]
fn run_blocking(f: impl FnOnce() + Send + 'static) {
    std::thread::spawn(f);
}

#[cfg(all(not(test), not(target_arch = "wasm32")))]
fn run_blocking(f: impl FnOnce() + Send + 'static) {
    let _ = std::thread::spawn(f);
}

#[cfg(all(not(test), target_arch = "wasm32"))]
fn run_blocking(_f: impl FnOnce() + Send + 'static) {}

#[cfg(target_arch = "wasm32")]
fn spawn_run(job: RunJob) {
    let RunJob {
        state,
        active_run,
        session_id,
        run_id,
        ..
    } = job;
    let mut state = lock_state(&state);
    if let Some(data) = state.cache.get_mut(&session_id) {
        data.error = Some("host runs are unavailable in the browser".to_string());
    }
    if state.running.as_deref() == Some(session_id.as_str()) {
        state.running = None;
    }
    state.cancelling = false;
    state.loading = false;
    state.revision = state.revision.wrapping_add(1);
    drop(state);
    let mut run = lock_run(&active_run);
    if run.as_ref().is_some_and(|active| active.run_id == run_id) {
        *run = None;
    }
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
        let mut workbench = Workbench::with_host(Ok(host), work.path().to_path_buf());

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
        assert_eq!(
            initial_meta["cwd"],
            work.path().canonicalize().unwrap().display().to_string()
        );

        let inspected: Value =
            serde_json::from_str(&workbench.inspect_dir(work.path().display().to_string()))
                .unwrap();
        assert_eq!(inspected["ok"], true);
        assert_eq!(inspected["exists"], true);
        assert_eq!(inspected["trusted"], false);
        let trusted: Value =
            serde_json::from_str(&workbench.trust_project(work.path().display().to_string()))
                .unwrap();
        assert_eq!(trusted["ok"], true);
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

        let created: Value =
            serde_json::from_str(&workbench.create_session(work.path().display().to_string()))
                .unwrap();
        assert_eq!(created["ok"], true);
        let initial = read_snapshot(&workbench);
        assert_eq!(initial["trusted"], true);
        assert_eq!(initial["model"], "gpt-6.1-sol");
        assert_eq!(initial["connection"], "openai");
        assert_eq!(initial["recentDirs"][0], created["cwd"]);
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

    fn read_request(stream: &mut std::net::TcpStream) {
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
                    "arguments": json!({"command": "sleep 30"}).to_string()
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
        let mut workbench = Workbench::with_host(Ok(host), work.path().to_path_buf());
        assert!(workbench.refresh().starts_with('{'));
        assert!(workbench.send("run a long command".to_string()));

        let started = wait_for(&workbench, |snapshot| {
            snapshot["events"].as_array().unwrap().iter().any(|event| {
                event["kind"] == "tool"
                    && event["command"] == "sleep 30"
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
        let mut workbench = Workbench::with_host(Ok(host), work.path().to_path_buf());
        assert!(workbench.refresh().starts_with('{'));
        let created: Value =
            serde_json::from_str(&workbench.create_session(work.path().display().to_string()))
                .unwrap();
        assert_eq!(created["ok"], true);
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
        let mut workbench = Workbench::with_host(Ok(host), work.path().to_path_buf());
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
        let created: Value =
            serde_json::from_str(&workbench.create_session(work.path().display().to_string()))
                .unwrap();
        assert_eq!(created["ok"], true);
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
        assert!(
            read_snapshot(&workbench)["profiles"]
                .as_array()
                .unwrap()
                .iter()
                .all(|profile| profile["name"] != "beta")
        );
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

        let mut workbench = Workbench::with_host(Ok(host), work.path().to_path_buf());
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
    fn oauth_sign_out_disconnects_the_account_and_removes_the_profile() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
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
        let mut workbench = Workbench::with_host(Ok(host), work.path().to_path_buf());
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
        assert!(
            read_snapshot(&workbench)["profiles"]
                .as_array()
                .unwrap()
                .iter()
                .all(|profile| profile["name"] != "chatgpt")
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
        let mut workbench = Workbench::with_host(Ok(host), work.path().to_path_buf());
        assert!(workbench.refresh().starts_with('{'));
        assert!(workbench.send("first task".to_string()));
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
        let work = tempfile::tempdir().unwrap();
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
        let mut workbench = Workbench::with_host(Ok(host), work.path().to_path_buf());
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

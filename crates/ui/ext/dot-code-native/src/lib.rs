mod model;

use dot_code_host::{CancelToken, Host, RunOptions, RunSelection, SessionMeta};
use model::{SessionData, State, snapshot_json};
use nsh_core::prelude::*;
use std::path::PathBuf;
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
}

#[class]
impl Workbench {
    pub fn new() -> Self {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        Self {
            host: Host::open().map_err(|error| error.to_string()),
            cwd,
            state: Arc::new(Mutex::new(State::default())),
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

    pub fn select(&mut self, id: String) -> bool {
        let already_live = {
            let state = lock_state(&self.state);
            state.running.as_deref() == Some(id.as_str())
                && state.cache.contains_key(&id)
                && state.sessions.iter().any(|meta| meta.id == id)
        };
        if already_live {
            let mut state = lock_state(&self.state);
            state.active = Some(id);
            state.loading = false;
            state.revision = state.revision.wrapping_add(1);
            return true;
        }
        let result = match &self.host {
            Ok(host) => read_session(host, &id),
            Err(error) => Err(error.clone()),
        };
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

    pub fn new_session(&mut self) -> bool {
        if lock_state(&self.state).running.is_some() {
            return false;
        }
        let result = match &self.host {
            Ok(host) => host.create_session(&self.cwd),
            Err(error) => Err(dot_code_host::HostError::message(error.clone())),
        };
        let mut state = lock_state(&self.state);
        match result {
            Ok(meta) => {
                let id = meta.id.clone();
                state
                    .cache
                    .insert(id.clone(), SessionData::from_meta(&meta));
                state.sessions.insert(0, meta);
                state.active = Some(id);
                state.error = None;
                state.loading = false;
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
        if lock_state(&self.state).active.is_none() && !self.new_session() {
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
        {
            let mut state = lock_state(&self.state);
            state
                .cache
                .entry(session_id.clone())
                .or_insert_with(|| SessionData::from_meta(&meta));
            if let Some(data) = state.cache.get_mut(&session_id) {
                data.error = None;
            }
            state.running = Some(session_id.clone());
            state.loading = true;
            state.error = None;
            state.revision = state.revision.wrapping_add(1);
        }
        spawn_run(host, Arc::clone(&self.state), session_id, cwd, text);
        true
    }

    fn load(&self, host: &Host) -> Result<(), String> {
        let sessions = host.sessions().map_err(|error| error.to_string())?;
        let default_model = host
            .status()
            .ok()
            .and_then(|report| {
                let name = report.default_connection?;
                report
                    .connections
                    .into_iter()
                    .find(|connection| connection.name == name)
                    .map(|connection| connection.model)
            })
            .unwrap_or_default();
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
        let mut state = lock_state(&self.state);
        state.sessions = sessions;
        state.default_model = default_model;
        state.active = active;
        if let Some((id, data)) = loaded {
            state.cache.insert(id, data);
        }
        Ok(())
    }
}

impl Default for Workbench {
    fn default() -> Self {
        Self::new()
    }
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

#[cfg(not(target_arch = "wasm32"))]
fn spawn_run(host: Host, state: Arc<Mutex<State>>, session_id: String, cwd: PathBuf, text: String) {
    std::mem::drop(blocking(move || {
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
            cancel: CancelToken::new(),
        };
        let result = host.run(options, &mut |stored| {
            let mut state = lock_state(&state);
            state.apply_stored(&session_id, &stored, true);
        });
        let sessions = host.sessions().ok();
        let error = result.err().map(|error| error.to_string());
        let mut state = lock_state(&state);
        if let Some(sessions) = sessions {
            let session_cost = sessions
                .iter()
                .find(|meta| meta.id == session_id)
                .and_then(|meta| meta.cost_usd);
            if let Some(data) = state.cache.get_mut(&session_id) {
                data.cost_usd = session_cost.or(data.cost_usd);
            }
            state.sessions = sessions;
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
        state.loading = false;
        state.revision = state.revision.wrapping_add(1);
    }));
}

#[cfg(target_arch = "wasm32")]
fn spawn_run(
    _host: Host,
    state: Arc<Mutex<State>>,
    session_id: String,
    _cwd: PathBuf,
    _text: String,
) {
    let mut state = lock_state(&state);
    if let Some(data) = state.cache.get_mut(&session_id) {
        data.error = Some("host runs are unavailable in the browser".to_string());
    }
    if state.running.as_deref() == Some(session_id.as_str()) {
        state.running = None;
    }
    state.loading = false;
    state.revision = state.revision.wrapping_add(1);
}

use crate::model::State;
use crate::sync::{lock_run, lock_state, refresh_capabilities};
use dot_code_host::{CancelToken, Host, RunOptions, RunSelection, SteerInput};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub(crate) struct ActiveRun {
    pub owner: Option<String>,
    pub run_id: u64,
    pub cancel: CancelToken,
    pub steer: Arc<Mutex<Vec<SteerInput>>>,
}

pub(crate) struct RunJob {
    pub host: Host,
    pub state: Arc<Mutex<State>>,
    pub active_run: Arc<Mutex<BTreeMap<String, ActiveRun>>>,
    pub session_id: String,
    pub cwd: PathBuf,
    pub text: String,
    pub images: Vec<PathBuf>,
    pub cancel: CancelToken,
    pub steer: Arc<Mutex<Vec<SteerInput>>>,
    pub run_id: u64,
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn spawn_run(job: RunJob) {
    let RunJob {
        host,
        state,
        active_run,
        session_id,
        cwd,
        text,
        images,
        cancel,
        steer,
        run_id,
    } = job;
    run_blocking(move || {
        let options = RunOptions {
            task: text,
            images,
            cwd,
            selection: RunSelection::Resume(Some(session_id.clone())),
            fork: false,
            model: None,
            provider: None,
            api_base: None,
            api_key_env: None,
            reasoning_effort: None,
            max_turns: None,
            interactive: true,
            cancel,
            steer: Some(Arc::clone(&steer)),
            environment: None,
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
        let state_arc = Arc::clone(&state);
        let mut state = lock_state(&state);
        match (sessions, outcome_status.as_deref()) {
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
                    meta.status = status.to_string();
                }
            }
            (None, None) => {}
        }
        let auto_title = if outcome_status.as_deref() == Some("completed") {
            state
                .sessions
                .iter_mut()
                .find(|meta| meta.id == session_id)
                .and_then(|meta| {
                    if meta.title_auto_enabled && !meta.title_auto_attempted && !meta.title_user_set
                    {
                        Some(meta.title.clone())
                    } else {
                        None
                    }
                })
        } else {
            None
        };
        if let Some(data) = state.cache.get_mut(&session_id) {
            match error {
                Some(error) if data.error.is_none() => data.error = Some(error),
                Some(_) => {}
                None => data.finish_live(),
            }
        }
        state.running.remove(&session_id);
        state.cancelling.remove(&session_id);
        state.loading_sessions.remove(&session_id);
        if state.active.as_deref() == Some(session_id.as_str()) {
            let _ = host.mark_session_read(&session_id);
        }
        refresh_capabilities(&host, &mut state);
        if let Some(previous_title) = auto_title {
            spawn_auto_title(
                host.clone(),
                Arc::clone(&state_arc),
                session_id.clone(),
                previous_title,
            );
        }
        state.bump();
        drop(state);
        if let Ok(mut queue) = steer.lock() {
            queue.clear();
        }
        let mut run = lock_run(&active_run);
        if run
            .get(&session_id)
            .is_some_and(|active| active.run_id == run_id)
        {
            run.remove(&session_id);
        }
    });
}

pub(crate) fn spawn_auto_title(
    host: Host,
    state: Arc<Mutex<State>>,
    session_id: String,
    previous_title: String,
) {
    run_blocking(move || {
        let title = host.auto_title_session(&session_id).ok().flatten();
        let mut state = lock_state(&state);
        if let Some(existing) = state.sessions.iter_mut().find(|meta| meta.id == session_id) {
            if let Some(title) = title
                && !existing.title_user_set
                && existing.title == previous_title
            {
                existing.title = title;
            }
            existing.title_auto_attempted = true;
        }
        state.bump();
    });
}

#[cfg(test)]
pub(crate) fn run_blocking(f: impl FnOnce() + Send + 'static) {
    std::thread::spawn(f);
}

#[cfg(all(not(test), not(target_arch = "wasm32")))]
pub(crate) fn run_blocking(f: impl FnOnce() + Send + 'static) {
    let _ = std::thread::spawn(f);
}

#[cfg(all(not(test), target_arch = "wasm32"))]
pub(crate) fn run_blocking(_f: impl FnOnce() + Send + 'static) {}

#[cfg(target_arch = "wasm32")]
pub(crate) fn spawn_run(job: RunJob) {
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
    state.running.remove(&session_id);
    state.cancelling.remove(&session_id);
    state.loading_sessions.remove(&session_id);
    state.bump();
    drop(state);
    let mut run = lock_run(&active_run);
    if run
        .get(&session_id)
        .is_some_and(|active| active.run_id == run_id)
    {
        run.remove(&session_id);
    }
}

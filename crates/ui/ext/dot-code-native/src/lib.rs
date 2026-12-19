mod model;

use dot_code_host::{CancelToken, Host, HostError, RunOptions, RunSelection, SessionMeta};
use model::{SessionData, State, snapshot_json};
use nsh_core::prelude::*;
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
            Err(error) => Err(HostError::message(error.clone())),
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
    std::mem::drop(blocking(f));
}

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
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let mut workbench = Workbench::with_host(Ok(host), work.path().to_path_buf());

        assert!(workbench.refresh().contains("\"sessions\":[]"));
        assert!(workbench.new_session());
        let initial = read_snapshot(&workbench);
        let id = initial["activeId"].as_str().unwrap().to_string();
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

    fn start_sleep_server() -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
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
        });
        (format!("http://{address}/v1"), handle)
    }

    #[test]
    fn cancellation_stops_the_host_run_and_reports_cancelled() {
        let (api_base, server) = start_sleep_server();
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
}

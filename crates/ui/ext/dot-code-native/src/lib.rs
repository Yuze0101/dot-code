mod dev_reload;
mod terminal;

use base64::Engine as _;
use dot_code_server::{Client, Subscription, data_root};
use nsh_core::file_dialog::{FileFilter, OpenDialog, SaveDialog};
use nsh_core::prelude::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use terminal::TerminalRegistry;

#[native_module("dot-code-native")]
fn native(registry: &mut Registry) {
    registry.class::<Workbench>();
}

static CLIENT_SEQ: AtomicU64 = AtomicU64::new(1);

fn unique_client() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let seq = CLIENT_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("ui-{}-{nanos}-{seq}", std::process::id())
}

#[class]
pub struct Workbench {
    root: PathBuf,
    client_id: String,
    client: Client,
    terminals: Arc<Mutex<TerminalRegistry>>,
    subscription: Option<Arc<LiveSubscription>>,
}

struct SubscriptionFeed {
    state: Mutex<SubscriptionFeedState>,
    ready: Condvar,
}

#[derive(Default)]
struct SubscriptionFeedState {
    latest: Option<String>,
    closed: bool,
}

impl SubscriptionFeed {
    fn new() -> Self {
        Self {
            state: Mutex::new(SubscriptionFeedState::default()),
            ready: Condvar::new(),
        }
    }

    fn publish(&self, line: String) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.closed {
            return;
        }
        state.latest = Some(line);
        self.ready.notify_one();
    }

    fn clear(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.latest = None;
    }

    fn close(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.closed = true;
        self.ready.notify_all();
    }

    fn wait(&self) -> Option<String> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        loop {
            if let Some(line) = state.latest.take() {
                return Some(line);
            }
            if state.closed {
                return None;
            }
            state = self
                .ready
                .wait(state)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }

    #[cfg(test)]
    fn pending_len(&self) -> usize {
        usize::from(
            self.state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .latest
                .is_some(),
        )
    }

    #[cfg(test)]
    fn wait_timeout(&self, timeout: Duration) -> Result<String, std::sync::mpsc::RecvTimeoutError> {
        let deadline = std::time::Instant::now() + timeout;
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        loop {
            if let Some(line) = state.latest.take() {
                return Ok(line);
            }
            if state.closed {
                return Err(std::sync::mpsc::RecvTimeoutError::Disconnected);
            }
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                return Err(std::sync::mpsc::RecvTimeoutError::Timeout);
            }
            let (next, _) = self
                .ready
                .wait_timeout(state, remaining)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state = next;
        }
    }
}

struct LiveSubscription {
    stopped: AtomicBool,
    connection_stop: Mutex<Option<Arc<AtomicBool>>>,
    feed: Arc<SubscriptionFeed>,
}

impl LiveSubscription {
    fn new(feed: Arc<SubscriptionFeed>) -> Self {
        Self {
            stopped: AtomicBool::new(false),
            connection_stop: Mutex::new(None),
            feed,
        }
    }

    fn attach(&self, connection_stop: Arc<AtomicBool>) {
        let mut slot = self
            .connection_stop
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if self.stopped.load(Ordering::Relaxed) {
            connection_stop.store(true, Ordering::Relaxed);
        } else {
            *slot = Some(connection_stop);
        }
    }

    fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        if let Some(connection_stop) = self
            .connection_stop
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
        {
            connection_stop.store(true, Ordering::Relaxed);
        }
        self.feed.close();
    }

    fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }
}

fn start_subscription_reader(
    root: PathBuf,
    client_id: String,
) -> (Arc<LiveSubscription>, Arc<SubscriptionFeed>) {
    let feed = Arc::new(SubscriptionFeed::new());
    let live = Arc::new(LiveSubscription::new(Arc::clone(&feed)));
    let thread_live = Arc::clone(&live);
    let thread_feed = Arc::clone(&feed);
    std::thread::spawn(move || {
        while !thread_live.is_stopped() {
            match Subscription::connect(root.clone(), client_id.clone()) {
                Ok(mut connection) => {
                    thread_live.attach(connection.stop_handle());
                    let mut generation = connection.generation();
                    while !thread_live.is_stopped() {
                        match connection.next_line() {
                            Some(line) => {
                                if thread_live.is_stopped() {
                                    break;
                                }
                                let next_generation = connection.generation();
                                if next_generation != generation {
                                    thread_feed.clear();
                                    generation = next_generation;
                                }
                                thread_feed.publish(line);
                            }
                            None => break,
                        }
                    }
                }
                Err(_) => {
                    thread_feed.clear();
                    let until = std::time::Instant::now() + Duration::from_millis(200);
                    while !thread_live.is_stopped() && std::time::Instant::now() < until {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                }
            }
        }
    });
    (live, feed)
}

async fn pump_subscription(
    feed: Arc<SubscriptionFeed>,
    listener: Callback<String>,
    live: Arc<LiveSubscription>,
) {
    while !live.is_stopped() {
        let feed = Arc::clone(&feed);
        let line = blocking(move || feed.wait()).await;
        let Ok(Some(line)) = line else {
            break;
        };
        if live.is_stopped() {
            break;
        }
        if let Err(error) = listener.call_async(line).await {
            eprintln!("subscription listener failed: {error}");
        }
    }
}

#[class]
impl Workbench {
    pub fn new() -> Self {
        let root = data_root();
        dev_reload::maybe_start(root.clone());
        let client_id = unique_client();
        Self::with_client(Client::new(root.clone(), client_id))
    }

    fn with_client(client: Client) -> Self {
        Self {
            root: client.root().to_path_buf(),
            client_id: client.client_id().to_string(),
            client,
            terminals: Arc::new(Mutex::new(TerminalRegistry::new())),
            subscription: None,
        }
    }

    fn call_string(&self, method: &str, params: Value) -> String {
        match self.client.call(method, params) {
            Ok(Value::String(text)) => text,
            Ok(value) => value.to_string(),
            Err(error) => error_json(error),
        }
    }

    fn call_bool(&self, method: &str, params: Value) -> bool {
        match self.client.call(method, params) {
            Ok(value) => value.as_bool().unwrap_or(false),
            Err(_) => false,
        }
    }

    pub fn refresh(&mut self) -> String {
        self.call_string("refresh", json!([]))
    }

    pub fn subscribe(&mut self, listener: Callback<String>, cx: CallCx<'_>) -> bool {
        self.stop_subscription();
        let (live, feed) = start_subscription_reader(self.root.clone(), self.client_id.clone());
        let pump_live = Arc::clone(&live);
        cx.start(pump_subscription(feed, listener, pump_live));
        let cleanup_live = Arc::clone(&live);
        let _cleanup = cx.on_cleanup(move || cleanup_live.stop());
        self.subscription = Some(live);
        true
    }

    fn stop_subscription(&mut self) {
        if let Some(subscription) = self.subscription.take() {
            subscription.stop();
        }
    }

    pub fn unsubscribe(&mut self) -> bool {
        self.stop_subscription();
        true
    }

    pub fn get_ui_preferences(&mut self) -> String {
        self.call_string("get_ui_preferences", json!([]))
    }

    pub fn set_ui_preference(&mut self, key: String, value: Option<String>) -> String {
        self.call_string("set_ui_preference", json!([key, value]))
    }

    pub fn get_drafts(&mut self) -> String {
        self.call_string("get_drafts", json!([]))
    }

    pub fn set_draft(
        &mut self,
        key: String,
        text: String,
        attachments_json: String,
        seq: u32,
    ) -> String {
        self.call_string("set_draft", json!([key, text, attachments_json, seq]))
    }

    pub fn delete_session(&mut self, id: String) -> bool {
        if lock_terminals(&self.terminals).has_running(&id) {
            return false;
        }
        lock_terminals(&self.terminals).close_session(&id);
        self.call_bool("delete_session", json!([id]))
    }

    pub fn shutdown(&mut self) -> bool {
        self.stop_subscription();
        false
    }
    pub fn set_query(&mut self, query: String) -> bool {
        self.call_bool("set_query", json!([query]))
    }

    pub fn cancel(&mut self) -> bool {
        self.call_bool("cancel", json!([]))
    }

    pub fn cancel_session(&mut self, session_id: String) -> bool {
        self.call_bool("cancel", json!([session_id]))
    }

    pub fn rename_session(&mut self, id: String, title: String) -> bool {
        self.call_bool("rename_session", json!([id, title]))
    }

    pub fn load_output(&mut self, path: String, offset: u64, limit: u32) -> String {
        self.call_string("load_output", json!([path, offset, limit]))
    }

    pub fn open_output(&mut self, path: String) -> bool {
        self.call_bool("open_output", json!([path]))
    }

    pub fn load_patch(&mut self, session_id: String, step: u32, offset: u64, limit: u32) -> String {
        self.call_string("load_patch", json!([session_id, step, offset, limit]))
    }

    pub fn open_patch(&mut self, session_id: String, step: u32) -> bool {
        self.call_bool("open_patch", json!([session_id, step]))
    }

    pub fn load_context(&mut self, session_id: String, offset: u64, limit: u32) -> String {
        self.call_string("load_context", json!([session_id, offset, limit]))
    }

    pub fn resolve_approval(
        &mut self,
        session_id: String,
        request_id: String,
        option_id: String,
        note: Option<String>,
    ) -> String {
        self.call_string(
            "resolve_approval",
            json!([session_id, request_id, option_id, note]),
        )
    }

    pub fn resolve_question(&mut self, session_id: String, response_json: String) -> String {
        self.call_string("resolve_question", json!([session_id, response_json]))
    }

    pub fn preview_revert(&mut self, session_id: String, step: u32) -> String {
        self.call_string("preview_revert", json!([session_id, step]))
    }

    pub fn revert_step(&mut self, session_id: String, step: u32) -> String {
        self.call_string("revert_step", json!([session_id, step]))
    }

    pub fn preview_rewind_to_checkpoint(
        &mut self,
        session_id: String,
        checkpoint_id: String,
    ) -> String {
        self.call_string(
            "preview_rewind_to_checkpoint",
            json!([session_id, checkpoint_id]),
        )
    }

    pub fn rewind_to_checkpoint(
        &mut self,
        session_id: String,
        checkpoint_id: String,
        overwrite_confirmed: bool,
    ) -> String {
        self.call_string(
            "rewind_to_checkpoint",
            json!([session_id, checkpoint_id, overwrite_confirmed]),
        )
    }

    pub fn rewind_to_turn(
        &mut self,
        session_id: String,
        turn: u32,
        overwrite_confirmed: bool,
    ) -> String {
        self.call_string(
            "rewind_to_turn",
            json!([session_id, turn, overwrite_confirmed]),
        )
    }

    pub fn set_approval_policy(&mut self, policy: String) -> String {
        self.call_string("set_approval_policy", json!([policy]))
    }

    pub fn git_action(&mut self, cwd: String, action: String) -> String {
        self.call_string("git_action", json!([cwd, action]))
    }

    pub fn git_files(&mut self, cwd: String) -> String {
        self.call_string("git_files", json!([cwd]))
    }

    pub fn git_diff(&mut self, cwd: String, path: String, staged: bool) -> String {
        self.call_string("git_diff", json!([cwd, path, staged]))
    }

    pub fn stage_paths(&mut self, cwd: String, paths: Vec<String>) -> String {
        self.call_string("stage_paths", json!([cwd, paths]))
    }

    pub fn discard_paths(&mut self, cwd: String, paths: Vec<String>, confirmed: bool) -> String {
        self.call_string("discard_paths", json!([cwd, paths, confirmed]))
    }

    pub fn git_log(&mut self, cwd: String, limit: u32) -> String {
        self.call_string("git_log", json!([cwd, limit]))
    }

    pub fn git_commit(&mut self, cwd: String, revision: String, offset: u64, limit: u32) -> String {
        self.call_string("git_commit", json!([cwd, revision, offset, limit]))
    }

    pub fn git_branches(&mut self, cwd: String) -> String {
        self.call_string("git_branches", json!([cwd]))
    }

    pub fn git_branch_action(&mut self, cwd: String, action: String, branch: String) -> String {
        self.call_string("git_branch_action", json!([cwd, action, branch]))
    }

    pub fn git_remotes(&mut self, cwd: String) -> String {
        self.call_string("git_remotes", json!([cwd]))
    }

    pub fn git_remote_action(
        &mut self,
        cwd: String,
        action: String,
        name: String,
        url: Option<String>,
    ) -> String {
        self.call_string("git_remote_action", json!([cwd, action, name, url]))
    }

    pub fn commit(&mut self, cwd: String, message: String) -> String {
        self.call_string("commit", json!([cwd, message]))
    }

    pub fn unstage(&mut self, cwd: String, paths: Vec<String>) -> String {
        self.call_string("unstage", json!([cwd, paths]))
    }

    pub fn undo_commit(&mut self, cwd: String) -> String {
        self.call_string("undo_commit", json!([cwd]))
    }

    pub fn create_worktree(&mut self, cwd: String, branch: String, path: Option<String>) -> String {
        self.call_string("create_worktree", json!([cwd, branch, path]))
    }

    pub fn merge_worktree(&mut self, cwd: String, worktree_path: String) -> String {
        self.call_string("merge_worktree", json!([cwd, worktree_path]))
    }

    pub fn remove_worktree(&mut self, cwd: String, worktree_path: String) -> String {
        self.call_string("remove_worktree", json!([cwd, worktree_path]))
    }

    pub fn create_pr(&mut self, cwd: String, title: String, body: String) -> String {
        self.call_string("create_pr", json!([cwd, title, body]))
    }

    pub fn load_review(&mut self, cwd: String) -> bool {
        self.call_bool("load_review", json!([cwd]))
    }

    pub fn set_tool_permission(&mut self, tool: String, effect: String) -> String {
        self.call_string("set_tool_permission", json!([tool, effect]))
    }

    pub fn mark_message_read(&mut self, session_id: String) -> String {
        self.call_string("mark_message_read", json!([session_id]))
    }

    pub fn recover_from_backup(&mut self) -> String {
        self.call_string("recover_from_backup", json!([]))
    }

    pub fn reset_config(&mut self) -> String {
        self.call_string("reset_config", json!([]))
    }

    pub fn export_diagnostics(&mut self) -> String {
        self.call_string("export_diagnostics", json!([]))
    }

    pub fn open_data_dir(&mut self) -> bool {
        self.call_bool("open_data_dir", json!([]))
    }

    pub fn set_highlights_hidden(&mut self, version: String, hidden: bool) -> String {
        self.call_string("set_highlights_hidden", json!([version, hidden]))
    }

    pub fn select(&mut self, id: String) -> bool {
        self.call_bool("select", json!([id]))
    }

    pub fn set_all_sessions(&mut self, enabled: bool) -> bool {
        self.call_bool("set_all_sessions", json!([enabled]))
    }

    pub fn set_archived_view(&mut self, enabled: bool) -> bool {
        self.call_bool("set_archived_view", json!([enabled]))
    }

    pub fn new_chat(&mut self, cwd: String) -> bool {
        self.call_bool("new_chat", json!([cwd]))
    }

    pub fn add_project(&mut self, path: String) -> String {
        self.call_string("add_project", json!([path]))
    }

    pub fn select_project(&mut self, path: String) -> String {
        self.call_string("select_project", json!([path]))
    }

    pub fn forget_project(&mut self, path: String) -> String {
        self.call_string("forget_project", json!([path]))
    }

    pub fn inspect_image(&mut self, path: String) -> String {
        self.call_string("inspect_image", json!([path]))
    }

    pub fn stage_attachment(&mut self, name: String, data: String) -> String {
        let bytes = match base64::engine::general_purpose::STANDARD.decode(data.as_bytes()) {
            Ok(bytes) => bytes,
            Err(error) => return error_json(format!("invalid attachment data: {error}")),
        };
        match stage_attachment_bytes(&self.root, &name, &bytes) {
            Ok(path) => ok_json(json!({ "path": path.display().to_string() })),
            Err(error) => error_json(error),
        }
    }

    pub fn discard_attachment(&mut self, path: String) -> String {
        match discard_staged_attachment(&self.root, Path::new(&path)) {
            Ok(()) => ok_json(json!({})),
            Err(error) => error_json(error),
        }
    }

    pub fn archive_session(&mut self, id: String) -> bool {
        self.call_bool("archive_session", json!([id]))
    }

    pub fn restore_session(&mut self, id: String) -> bool {
        self.call_bool("restore_session", json!([id]))
    }

    pub fn set_session_pinned(&mut self, id: String, pinned: bool) -> bool {
        self.call_bool("set_session_pinned", json!([id, pinned]))
    }

    pub fn search_sessions(&mut self, query: String) -> String {
        self.call_string("search_sessions", json!([query]))
    }

    pub fn browse_files(&mut self, root: String, path: String) -> String {
        self.call_string("browse_files", json!([root, path]))
    }

    pub fn read_file(&mut self, root: String, path: String) -> String {
        self.call_string("read_file", json!([root, path]))
    }

    pub fn inspect_attachment(&mut self, path: String) -> String {
        self.call_string("inspect_attachment", json!([path]))
    }

    pub fn file_action(
        &mut self,
        root: String,
        path: String,
        action: String,
        editor: Option<String>,
        line: Option<u32>,
    ) -> String {
        self.call_string("file_action", json!([root, path, action, editor, line]))
    }

    pub fn save_file_as(&mut self, root: String, path: String, destination: String) -> String {
        self.call_string("save_file_as", json!([root, path, destination]))
    }

    pub fn promote_workspace(
        &mut self,
        session_id: String,
        destination: String,
        move_files: bool,
    ) -> String {
        self.call_string(
            "promote_workspace",
            json!([session_id, destination, move_files]),
        )
    }

    pub fn export_session(
        &mut self,
        id: String,
        format: String,
        destination: Option<String>,
    ) -> String {
        self.call_string("export_session", json!([id, format, destination]))
    }

    pub fn list_trash(&mut self) -> String {
        self.call_string("list_trash", json!([]))
    }

    pub fn restore_trash(&mut self, id: String) -> String {
        self.call_string("restore_trash", json!([id]))
    }

    pub fn purge_trash(&mut self, id: String) -> String {
        self.call_string("purge_trash", json!([id]))
    }

    pub fn workspace_inventory(&mut self) -> String {
        self.call_string("workspace_inventory", json!([]))
    }

    pub fn remove_workspace(&mut self, id: String, confirm: String) -> String {
        self.call_string("remove_workspace", json!([id, confirm]))
    }

    pub fn transfer_workspace(
        &mut self,
        id: String,
        destination: String,
        mode: String,
        confirm_move: bool,
    ) -> String {
        self.call_string(
            "transfer_workspace",
            json!([id, destination, mode, confirm_move]),
        )
    }

    pub fn service_health(&mut self) -> String {
        let raw = self.call_string("service_health", json!([]));
        let mut value: Value = match serde_json::from_str(&raw) {
            Ok(value) => value,
            Err(_) => return error_json("invalid service health response"),
        };
        if value.get("ok").and_then(Value::as_bool) != Some(true) {
            return value.to_string();
        }
        let terminals = lock_terminals(&self.terminals).count();
        if let Some(object) = value.as_object_mut() {
            object.insert("terminals".to_string(), json!(terminals));
        }
        value.to_string()
    }

    pub fn get_settings(&mut self) -> String {
        self.call_string("get_settings", json!([]))
    }

    pub fn set_progress_updates(&mut self, enabled: bool) -> String {
        self.call_string("set_progress_updates", json!([enabled]))
    }

    pub fn set_max_cost_usd(&mut self, value: Option<f64>) -> String {
        self.call_string("set_max_cost_usd", json!([value]))
    }

    pub fn set_reasoning_effort(&mut self, effort: Option<String>) -> String {
        self.call_string("set_reasoning_effort", json!([effort]))
    }

    pub fn inspect_dir(&mut self, path: String) -> String {
        self.call_string("inspect_dir", json!([path]))
    }

    pub fn trust_project(&mut self, path: String) -> String {
        self.call_string("trust_project", json!([path]))
    }

    pub fn load_models(&mut self, connection: String) -> bool {
        self.call_bool("load_models", json!([connection]))
    }

    pub fn load_connection_models(&mut self, connection: String) -> bool {
        self.call_bool("load_connection_models", json!([connection]))
    }

    pub fn probe_models(&mut self, key: String, draft_json: String) -> String {
        self.call_string("probe_models", json!([key, draft_json]))
    }

    pub fn save_api_key(&mut self, service: String, api_key: String) -> String {
        self.call_string("save_api_key", json!([service, api_key]))
    }

    pub fn set_default_connection(&mut self, connection: String) -> String {
        self.call_string("set_default_connection", json!([connection]))
    }

    pub fn save_custom_connection(
        &mut self,
        name: String,
        api_base: String,
        api_key_env: String,
    ) -> String {
        self.call_string(
            "save_custom_connection",
            json!([name, api_base, api_key_env]),
        )
    }

    pub fn sign_out(&mut self, service: String) -> String {
        self.call_string("sign_out", json!([service]))
    }

    pub fn select_model(&mut self, connection: String, model: String) -> String {
        self.call_string("select_model", json!([connection, model]))
    }

    pub fn apply_model_effort(
        &mut self,
        connection: String,
        model: String,
        effort: Option<String>,
        clamp_previous: bool,
    ) -> String {
        self.call_string(
            "apply_model_effort",
            json!([connection, model, effort, clamp_previous]),
        )
    }

    pub fn set_default_model(&mut self, connection: String, model: String) -> String {
        self.call_string("set_default_model", json!([connection, model]))
    }

    pub fn start_oauth(&mut self, no_browser: bool) -> bool {
        self.call_bool("start_oauth", json!([no_browser]))
    }

    pub fn retry(&mut self) -> bool {
        self.call_bool("retry", json!([]))
    }

    pub fn send(&mut self, text: String, images: Vec<String>) -> bool {
        self.call_bool("send", json!([text, images]))
    }

    pub fn create_session(&mut self, cwd: String) -> String {
        self.call_string("create_session", json!([cwd]))
    }

    pub fn rewind_to_checkpoint_mode(
        &mut self,
        session_id: String,
        checkpoint_id: String,
        overwrite_confirmed: bool,
        revert_files: bool,
    ) -> String {
        self.call_string(
            "rewind_to_checkpoint_mode",
            json!([session_id, checkpoint_id, overwrite_confirmed, revert_files]),
        )
    }

    pub fn rewind_to_turn_mode(
        &mut self,
        session_id: String,
        turn: u32,
        overwrite_confirmed: bool,
        revert_files: bool,
    ) -> String {
        self.call_string(
            "rewind_to_turn_mode",
            json!([session_id, turn, overwrite_confirmed, revert_files]),
        )
    }

    pub fn put_back_rewind(&mut self, session_id: String) -> String {
        self.call_string("put_back_rewind", json!([session_id]))
    }

    pub fn revert_files(&mut self, session_id: String, paths: Vec<String>) -> String {
        self.call_string("revert_files", json!([session_id, paths]))
    }

    pub fn branch_session(
        &mut self,
        session_id: String,
        turn: u32,
        name: Option<String>,
    ) -> String {
        self.call_string("branch_session", json!([session_id, turn, name]))
    }

    pub fn search_files(&mut self, cwd: String, query: String) -> String {
        self.call_string("search_files", json!([cwd, query]))
    }

    pub fn run_shell(&mut self, session_id: String, command: String, share: bool) -> bool {
        self.call_bool("run_shell", json!([session_id, command, share]))
    }

    pub fn steer(&mut self, text: String, images: Vec<String>) -> bool {
        self.call_bool("steer", json!([text, images]))
    }

    pub fn request_suggestion(&mut self, session_id: String, turn: u32) -> bool {
        self.call_bool("request_suggestion", json!([session_id, turn]))
    }

    pub fn cancel_suggestion(&mut self, session_id: String, turn: u32) -> bool {
        self.call_bool("cancel_suggestion", json!([session_id, turn]))
    }

    pub fn save_skill(&mut self, name: String, text: String, replace: bool) -> String {
        self.call_string("save_skill", json!([name, text, replace]))
    }

    pub fn remove_skill(&mut self, path: String) -> String {
        self.call_string("remove_skill", json!([path]))
    }

    pub fn usage_history(&mut self) -> String {
        self.call_string("usage_history", json!([]))
    }

    pub fn save_connection(
        &mut self,
        name: String,
        config_json: String,
        api_key: Option<String>,
        remove_key: bool,
        make_default: bool,
    ) -> String {
        self.call_string(
            "save_connection",
            json!([name, config_json, api_key, remove_key, make_default]),
        )
    }

    pub fn delete_connection(&mut self, name: String, confirm: bool) -> String {
        self.call_string("delete_connection", json!([name, confirm]))
    }

    pub fn set_connection_models(&mut self, name: String, models: Vec<String>) -> String {
        self.call_string("set_connection_models", json!([name, models]))
    }

    pub fn set_advanced(&mut self, values_json: String) -> String {
        self.call_string("set_advanced", json!([values_json]))
    }

    pub fn set_session_progress_updates(
        &mut self,
        session_id: String,
        enabled: Option<bool>,
    ) -> String {
        self.call_string("set_session_progress_updates", json!([session_id, enabled]))
    }

    pub fn get_mcp_servers(&mut self) -> String {
        self.call_string("get_mcp_servers", json!([]))
    }

    pub fn add_mcp_server(
        &mut self,
        name: String,
        target: String,
        pairs: String,
        replace: bool,
    ) -> String {
        self.call_string("add_mcp_server", json!([name, target, pairs, replace]))
    }

    pub fn remove_mcp_server(&mut self, name: String) -> String {
        self.call_string("remove_mcp_server", json!([name]))
    }

    pub fn check_mcp_server(&mut self, name: String) -> String {
        self.call_string("check_mcp_server", json!([name]))
    }

    pub fn get_project_scripts(&mut self, cwd: String) -> String {
        self.call_string("get_project_scripts", json!([cwd]))
    }

    pub fn save_project_scripts(&mut self, cwd: String, items_json: String) -> String {
        self.call_string("save_project_scripts", json!([cwd, items_json]))
    }

    pub fn get_commands(&mut self, cwd: String) -> String {
        self.call_string("get_commands", json!([cwd]))
    }

    pub async fn choose_folder(this: Instance<Self>, initial: String) -> String {
        let _ = &this;
        let mut dialog =
            OpenDialog::folders().button_label(nsh_core::t!("host.adapter.choose_folder"));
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
            .button_label(nsh_core::t!("host.adapter.attach"))
            .title(nsh_core::t!("host.adapter.attach_images"))
            .filter(FileFilter::new(
                nsh_core::t!("host.adapter.images_filter"),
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

    pub async fn choose_save_path(
        this: Instance<Self>,
        file_name: String,
        title: String,
        button_label: String,
        initial: String,
    ) -> String {
        let _ = &this;
        let mut dialog = SaveDialog::new();
        let file_name = file_name.trim();
        if !file_name.is_empty() {
            dialog = dialog.file_name(file_name);
        }
        let title = title.trim();
        if !title.is_empty() {
            dialog = dialog.title(title);
        }
        let button_label = button_label.trim();
        if !button_label.is_empty() {
            dialog = dialog.button_label(button_label);
        }
        let initial = initial.trim();
        if !initial.is_empty() && Path::new(initial).is_dir() {
            dialog = dialog.directory(initial);
        }
        match pick_save_path(dialog).await {
            Ok(Some(path)) => json!({"ok": true, "path": path.display().to_string()}).to_string(),
            Ok(None) => json!({"ok": true, "cancelled": true}).to_string(),
            Err(error) => error_json(error),
        }
    }

    pub fn terminal_list(&self, session_id: String) -> String {
        let items = if terminal::supported() {
            lock_terminals(&self.terminals).list(&session_id)
        } else {
            Vec::new()
        };
        ok_json(json!({ "items": items }))
    }

    pub fn terminal_start(
        &mut self,
        session_id: String,
        cols: u32,
        rows: u32,
        command: Option<String>,
        name: Option<String>,
    ) -> String {
        if !terminal::supported() {
            return error_json(terminal::PLATFORM_ERROR);
        }
        let info: Value =
            serde_json::from_str(&self.call_string("session_cwd", json!([session_id])))
                .unwrap_or(Value::Null);
        if info.get("ok").and_then(Value::as_bool) != Some(true) {
            return error_json(
                info.get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("Session not found."),
            );
        }
        let cwd = info
            .get("cwd")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if cwd.is_empty() || !Path::new(&cwd).is_dir() {
            return error_json("Terminal working directory does not exist.");
        }
        match lock_terminals(&self.terminals).start(
            &session_id,
            PathBuf::from(cwd),
            cols,
            rows,
            command,
            name,
        ) {
            Ok(terminal) => ok_json(json!({ "terminal": terminal })),
            Err(error) => error_json(error),
        }
    }

    pub fn terminal_read(&self, session_id: String, id: String, after: u64) -> String {
        if !terminal::supported() {
            return error_json(terminal::PLATFORM_ERROR);
        }
        match lock_terminals(&self.terminals).read(&session_id, &id, after) {
            Ok(item) => ok_json(json!({ "item": item })),
            Err(error) => error_json(error),
        }
    }

    pub fn terminal_write(&self, session_id: String, id: String, data: String) -> String {
        if !terminal::supported() {
            return error_json(terminal::PLATFORM_ERROR);
        }
        match lock_terminals(&self.terminals).write(&session_id, &id, &data) {
            Ok(()) => ok_json(json!({})),
            Err(error) => error_json(error),
        }
    }

    pub fn terminal_resize(&self, session_id: String, id: String, cols: u32, rows: u32) -> bool {
        terminal::supported()
            && lock_terminals(&self.terminals).resize(&session_id, &id, cols, rows)
    }

    pub fn terminal_close(&mut self, session_id: String, id: String) -> bool {
        terminal::supported() && lock_terminals(&self.terminals).close(&session_id, &id)
    }

    pub fn terminal_close_session(&mut self, session_id: String) -> bool {
        terminal::supported() && lock_terminals(&self.terminals).close_session(&session_id)
    }
}

impl Default for Workbench {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Workbench {
    fn drop(&mut self) {
        self.stop_subscription();
        lock_terminals(&self.terminals).close_all();
    }
}

fn lock_terminals(
    terminals: &Mutex<TerminalRegistry>,
) -> std::sync::MutexGuard<'_, TerminalRegistry> {
    terminals
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

const MAX_STAGED_ATTACHMENT_BYTES: usize = 20_000_000;
const MAX_ATTACHMENT_STORE_BYTES: u64 = 80_000_000;
const ATTACHMENTS_DIR: &str = "attachments";

fn directory_bytes(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if metadata.is_dir() {
            total = total.saturating_add(directory_bytes(&entry.path()));
        } else {
            total = total.saturating_add(metadata.len());
        }
    }
    total
}

fn sanitize_attachment_name(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-' | ' ') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let mut name = cleaned;
    while name.starts_with('.') {
        name.remove(0);
    }
    let name = name.trim().to_string();
    if name.is_empty() {
        "file".to_string()
    } else {
        name.chars().take(100).collect()
    }
}

fn ensure_private_dir(path: &Path) -> std::io::Result<()> {
    fs::create_dir_all(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn stage_attachment_bytes(root: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    if bytes.len() > MAX_STAGED_ATTACHMENT_BYTES {
        return Err(format!("{name} is too large to attach."));
    }
    let safe_name = sanitize_attachment_name(name);
    let digest = Sha256::digest(bytes);
    let hash: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    let store = root.join(ATTACHMENTS_DIR);
    let directory = store.join(&hash[..32]);
    ensure_private_dir(&store).map_err(|error| error.to_string())?;
    ensure_private_dir(&directory).map_err(|error| error.to_string())?;
    let path = directory.join(&safe_name);
    if path.is_file() {
        return path.canonicalize().map_err(|error| error.to_string());
    }
    if directory_bytes(&store).saturating_add(bytes.len() as u64) > MAX_ATTACHMENT_STORE_BYTES {
        return Err(
            "Attachments exceed the 80 MB limit. Remove some before attaching more.".to_string(),
        );
    }
    let mut options = fs::OpenOptions::new();
    options.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&path).map_err(|error| error.to_string())?;
    file.write_all(bytes).map_err(|error| error.to_string())?;
    file.flush().map_err(|error| error.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
            .map_err(|error| error.to_string())?;
    }
    path.canonicalize().map_err(|error| error.to_string())
}

fn discard_staged_attachment(root: &Path, path: &Path) -> Result<(), String> {
    let store = root.join(ATTACHMENTS_DIR);
    let store = store.canonicalize().map_err(|error| error.to_string())?;
    let target = path.canonicalize().map_err(|error| error.to_string())?;
    if !target.starts_with(&store) {
        return Err("attachment path is outside the attachment store".to_string());
    }
    fs::remove_file(&target).map_err(|error| error.to_string())?;
    if let Some(parent) = target.parent()
        && parent != store
    {
        let _ = fs::remove_dir(parent);
    }
    Ok(())
}

fn error_json(message: impl Into<String>) -> String {
    json!({"ok": false, "error": message.into()}).to_string()
}

fn ok_json<T: serde::Serialize>(value: T) -> String {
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

#[cfg(test)]
mod tests {
    #[test]
    fn stages_attachments_privately_and_dedupes_by_content() {
        let root = tempfile::tempdir().unwrap();
        let first =
            super::stage_attachment_bytes(root.path(), "../shot.png", &[1, 2, 3, 4]).unwrap();
        assert_eq!(first.file_name().unwrap(), "shot.png");
        assert_eq!(super::sanitize_attachment_name("../shot.png"), "shot.png");
        assert_eq!(
            super::sanitize_attachment_name("bad/name?.txt"),
            "name_.txt"
        );
        let repeated =
            super::stage_attachment_bytes(root.path(), "shot.png", &[1, 2, 3, 4]).unwrap();
        assert_eq!(first, repeated);
        let other = super::stage_attachment_bytes(root.path(), "shot.png", &[9, 9, 9]).unwrap();
        assert_ne!(first, other);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&first).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        super::discard_staged_attachment(root.path(), &first).unwrap();
        assert!(!first.exists());
        assert!(super::discard_staged_attachment(root.path(), root.path()).is_err());
    }

    use super::*;
    use dot_code_server::RunningServer;
    use nsh_core::element::JsHost;
    use serde_json::Value;
    use std::fs;

    fn snapshot(workbench: &mut Workbench) -> Value {
        serde_json::from_str(&workbench.refresh()).unwrap()
    }

    fn client_for(root: &Path, id: &str) -> Workbench {
        Workbench::with_client(Client::new(root.to_path_buf(), id))
    }

    #[test]
    fn two_workbenches_share_one_server_state_and_settings() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let server = RunningServer::start(home.path().to_path_buf()).unwrap();
        let mut first = client_for(home.path(), "ui-first");
        let mut second = client_for(home.path(), "ui-second");
        let initial = snapshot(&mut first);
        assert!(initial["sessions"].is_array());
        snapshot(&mut second);
        let added: Value =
            serde_json::from_str(&second.add_project(work.path().display().to_string())).unwrap();
        assert_eq!(added["ok"], true);
        let created: Value =
            serde_json::from_str(&first.create_session(work.path().display().to_string())).unwrap();
        assert_eq!(created["ok"], true);
        let id = created["id"].as_str().unwrap().to_string();
        let seen = snapshot(&mut second);
        assert!(
            seen["sessions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|session| session["id"] == id.as_str())
        );

        let selected = second.select(id.clone());
        assert!(selected);
        let settings = first.set_progress_updates(false);
        let parsed_settings: Value = serde_json::from_str(&settings).unwrap();
        assert_eq!(parsed_settings["ok"], true);
        let second_settings: Value = serde_json::from_str(&second.get_settings()).unwrap();
        assert_eq!(second_settings["progressUpdates"], false);

        let first_again = snapshot(&mut first);
        assert!(first_again["activeId"].is_string() || first.refresh().contains("sessions"));
        assert!(second.delete_session(id.clone()));
        let after_delete = snapshot(&mut second);
        assert!(
            !after_delete["sessions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|session| session["id"] == id.as_str())
        );
        assert!(!first.shutdown());
        snapshot(&mut second);
        drop(server);
    }

    #[test]
    fn projectless_draft_stays_projectless_per_client_across_refreshes() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let server = RunningServer::start(home.path().to_path_buf()).unwrap();
        let mut first = client_for(home.path(), "ui-first");
        let mut second = client_for(home.path(), "ui-second");
        snapshot(&mut first);
        snapshot(&mut second);
        let project_cwd = project.path().canonicalize().unwrap().display().to_string();
        let added: Value = serde_json::from_str(&second.add_project(project_cwd.clone())).unwrap();
        assert_eq!(added["ok"], true);
        assert_eq!(snapshot(&mut second)["currentProject"]["cwd"], project_cwd);

        assert!(first.new_chat(String::new()));
        let draft = snapshot(&mut first);
        assert!(draft["activeId"].is_null());
        assert_eq!(draft["currentProject"]["cwd"], "");
        assert_eq!(draft["cwd"], "");
        assert!(
            draft["recentDirs"]
                .as_array()
                .unwrap()
                .iter()
                .any(|dir| dir == project_cwd.as_str())
        );
        let refreshed = snapshot(&mut first);
        assert!(refreshed["activeId"].is_null());
        assert_eq!(refreshed["currentProject"]["cwd"], "");
        assert_eq!(refreshed["cwd"], "");

        let second_view = snapshot(&mut second);
        assert_eq!(second_view["currentProject"]["cwd"], project_cwd);
        let first_again = snapshot(&mut first);
        assert_eq!(first_again["currentProject"]["cwd"], "");
        assert!(first_again["activeId"].is_null());
        drop(server);
    }

    struct TestCallback {
        posts: std::rc::Rc<std::cell::Cell<usize>>,
        lines: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
        strings: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
        held:
            std::rc::Rc<std::cell::RefCell<std::collections::VecDeque<nsh_core::element::JsCall>>>,
        hold: std::rc::Rc<std::cell::Cell<bool>>,
        fail: std::rc::Rc<std::cell::Cell<bool>>,
        host: std::rc::Rc<std::cell::RefCell<Option<std::rc::Weak<FakeHost>>>>,
    }

    impl Default for TestCallback {
        fn default() -> Self {
            Self {
                posts: std::rc::Rc::new(std::cell::Cell::new(0)),
                lines: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
                strings: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
                held: std::rc::Rc::new(std::cell::RefCell::new(std::collections::VecDeque::new())),
                hold: std::rc::Rc::new(std::cell::Cell::new(false)),
                fail: std::rc::Rc::new(std::cell::Cell::new(false)),
                host: std::rc::Rc::new(std::cell::RefCell::new(None)),
            }
        }
    }

    impl TestCallback {
        fn release_one(&self) -> bool {
            let call = self.held.borrow_mut().pop_front();
            let Some(call) = call else {
                return false;
            };
            let host = self
                .host
                .borrow()
                .as_ref()
                .and_then(std::rc::Weak::upgrade)
                .expect("fake host");
            let raw = host.undefined();
            call.reply(Ok(nsh_core::element::JsIn::new(&*host, raw)));
            true
        }
    }

    impl nsh_core::element::CallbackHandle for TestCallback {
        fn call_now(&self, _call: nsh_core::element::JsCall) {
            panic!("listener called synchronously");
        }

        fn post(&self, mut call: nsh_core::element::JsCall) {
            self.posts.set(self.posts.get() + 1);
            let host = self
                .host
                .borrow()
                .as_ref()
                .and_then(std::rc::Weak::upgrade)
                .expect("fake host");
            let _ = call.args(&*host);
            let line = self.strings.borrow_mut().pop().unwrap_or_default();
            self.lines.borrow_mut().push(line);
            if self.fail.get() {
                call.reply(Err("listener failed".to_string().into()));
            } else if self.hold.get() {
                self.held.borrow_mut().push_back(call);
            } else {
                let raw = host.undefined();
                call.reply(Ok(nsh_core::element::JsIn::new(&*host, raw)));
            }
        }
    }

    struct FakeHost {
        callback: std::rc::Rc<TestCallback>,
        strings: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
        tasks: std::cell::RefCell<Vec<nsh_core::element::TaskStart>>,
        cleanups: std::cell::RefCell<Vec<Box<dyn FnOnce()>>>,
    }

    impl FakeHost {
        fn new(callback: std::rc::Rc<TestCallback>) -> std::rc::Rc<Self> {
            let strings = std::rc::Rc::clone(&callback.strings);
            let host = std::rc::Rc::new(Self {
                callback,
                strings,
                tasks: std::cell::RefCell::new(Vec::new()),
                cleanups: std::cell::RefCell::new(Vec::new()),
            });
            *host.callback.host.borrow_mut() = Some(std::rc::Rc::downgrade(&host));
            host
        }
    }

    impl nsh_core::element::JsHost for FakeHost {
        fn kind(&self, _v: nsh_core::element::JsRaw) -> nsh_core::element::JsKind {
            nsh_core::element::JsKind::Function
        }

        fn bool(&self, _v: nsh_core::element::JsRaw) -> Option<bool> {
            None
        }

        fn number(&self, _v: nsh_core::element::JsRaw) -> Option<f64> {
            None
        }

        fn string(&self, _v: nsh_core::element::JsRaw) -> Option<String> {
            None
        }

        fn bytes(&self, _v: nsh_core::element::JsRaw) -> Option<Vec<u8>> {
            None
        }

        fn len(
            &self,
            _v: nsh_core::element::JsRaw,
        ) -> Result<Option<usize>, nsh_core::element::PropError> {
            Ok(None)
        }

        fn index(
            &self,
            _v: nsh_core::element::JsRaw,
            _i: usize,
        ) -> Result<nsh_core::element::JsRaw, nsh_core::element::PropError> {
            Err(nsh_core::element::PropError("unsupported".to_string()))
        }

        fn field(
            &self,
            _v: nsh_core::element::JsRaw,
            _key: &str,
        ) -> Result<nsh_core::element::JsRaw, nsh_core::element::PropError> {
            Err(nsh_core::element::PropError("unsupported".to_string()))
        }

        fn keys(
            &self,
            _v: nsh_core::element::JsRaw,
        ) -> Result<Vec<String>, nsh_core::element::PropError> {
            Ok(Vec::new())
        }

        fn date(&self, _v: nsh_core::element::JsRaw) -> Option<f64> {
            None
        }

        fn to_json(
            &self,
            _v: nsh_core::element::JsRaw,
        ) -> Result<nsh_core::JsonValue, nsh_core::element::PropError> {
            Err(nsh_core::element::PropError("unsupported".to_string()))
        }

        fn describe(&self, _v: nsh_core::element::JsRaw) -> String {
            String::new()
        }

        fn style(
            &self,
            _v: nsh_core::element::JsRaw,
        ) -> Result<nsh_core::StylePatch, nsh_core::element::PropError> {
            Err(nsh_core::element::PropError("unsupported".to_string()))
        }

        fn node(&self, _v: nsh_core::element::JsRaw) -> Option<nsh_core::NodeId> {
            None
        }

        fn node_value(&self, _id: nsh_core::NodeId) -> nsh_core::element::JsRaw {
            nsh_core::element::JsRaw([0, 0])
        }

        fn instance(
            &self,
            _v: nsh_core::element::JsRaw,
        ) -> Option<std::rc::Rc<dyn nsh_core::element::ClassInstance>> {
            None
        }

        fn callback(
            &self,
            _v: nsh_core::element::JsRaw,
        ) -> Option<std::rc::Rc<dyn nsh_core::element::CallbackHandle>> {
            Some(self.callback.clone())
        }

        fn free(&self, _v: nsh_core::element::JsRaw) {}

        fn undefined(&self) -> nsh_core::element::JsRaw {
            nsh_core::element::JsRaw([0, 0])
        }

        fn null(&self) -> nsh_core::element::JsRaw {
            nsh_core::element::JsRaw([0, 0])
        }

        fn new_bool(&self, _b: bool) -> nsh_core::element::JsRaw {
            nsh_core::element::JsRaw([0, 0])
        }

        fn new_number(&self, _n: f64) -> nsh_core::element::JsRaw {
            nsh_core::element::JsRaw([0, 0])
        }

        fn new_string(
            &self,
            s: &str,
        ) -> Result<nsh_core::element::JsRaw, nsh_core::element::PropError> {
            self.strings.borrow_mut().push(s.to_string());
            Ok(nsh_core::element::JsRaw([0, 0]))
        }

        fn new_bytes(
            &self,
            _bytes: &[u8],
        ) -> Result<nsh_core::element::JsRaw, nsh_core::element::PropError> {
            Ok(nsh_core::element::JsRaw([0, 0]))
        }

        fn new_date(
            &self,
            _millis: f64,
        ) -> Result<nsh_core::element::JsRaw, nsh_core::element::PropError> {
            Ok(nsh_core::element::JsRaw([0, 0]))
        }

        fn new_array(
            &self,
            _items: Vec<nsh_core::element::JsRaw>,
        ) -> Result<nsh_core::element::JsRaw, nsh_core::element::PropError> {
            Ok(nsh_core::element::JsRaw([0, 0]))
        }

        fn new_object(&self) -> Result<nsh_core::element::JsRaw, nsh_core::element::PropError> {
            Ok(nsh_core::element::JsRaw([0, 0]))
        }

        fn set_field(
            &self,
            _obj: nsh_core::element::JsRaw,
            _key: &str,
            _value: nsh_core::element::JsRaw,
        ) -> Result<(), nsh_core::element::PropError> {
            Ok(())
        }

        fn json(
            &self,
            _v: &nsh_core::JsonValue,
        ) -> Result<nsh_core::element::JsRaw, nsh_core::element::PropError> {
            Ok(nsh_core::element::JsRaw([0, 0]))
        }

        fn wrap(
            &self,
            _instance: std::rc::Rc<dyn nsh_core::element::ClassInstance>,
        ) -> Result<nsh_core::element::JsRaw, nsh_core::element::PropError> {
            Err(nsh_core::element::PropError("unsupported".to_string()))
        }

        fn arg(&self, _i: usize) -> nsh_core::element::JsRaw {
            nsh_core::element::JsRaw([0, 0])
        }

        fn this(&self) -> nsh_core::element::JsRaw {
            nsh_core::element::JsRaw([0, 0])
        }

        fn construct(
            &self,
            _instance: std::rc::Rc<dyn nsh_core::element::ClassInstance>,
        ) -> Result<nsh_core::element::JsRaw, nsh_core::element::PropError> {
            Err(nsh_core::element::PropError("unsupported".to_string()))
        }

        fn start_task(&self, task: nsh_core::element::TaskStart) {
            self.tasks.borrow_mut().push(task);
        }

        fn on_cleanup(&self, f: Box<dyn FnOnce()>) -> Box<dyn FnOnce()> {
            self.cleanups.borrow_mut().push(f);
            Box::new(|| {})
        }
    }

    #[test]
    fn subscribe_starts_the_pump_task_without_nested_spawn_and_stops_on_cleanup() {
        let home = tempfile::tempdir().unwrap();
        let server = RunningServer::start(home.path().to_path_buf()).unwrap();
        let mut workbench = client_for(home.path(), "ui-native-pump");
        snapshot(&mut workbench);
        let callback = std::rc::Rc::new(TestCallback::default());
        let posts = std::rc::Rc::clone(&callback.posts);
        let host = FakeHost::new(std::rc::Rc::clone(&callback));
        let listener = <Callback<String> as nsh_core::element::Arg>::from_js(
            nsh_core::element::JsIn::new(&*host, nsh_core::element::JsRaw([1, 0])),
        )
        .unwrap();
        assert!(workbench.subscribe(listener, CallCx::new(&*host)));
        let future = host
            .tasks
            .borrow_mut()
            .pop()
            .expect("subscription task was not started")();
        let cleanup = host
            .cleanups
            .borrow_mut()
            .pop()
            .expect("subscription cleanup was not registered");
        let root = home.path().to_path_buf();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let result = runtime.block_on(async move {
            let control = async move {
                let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
                while posts.get() < 1 {
                    assert!(tokio::time::Instant::now() < deadline, "no initial push");
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                let mut writer = client_for(&root, "ui-native-pump-writer");
                let changed: Value =
                    serde_json::from_str(&writer.set_progress_updates(false)).unwrap();
                assert_eq!(changed["ok"], true);
                while posts.get() < 2 {
                    assert!(tokio::time::Instant::now() < deadline, "no live push");
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                cleanup();
            };
            let (result, ()) = tokio::join!(future, control);
            result
        });
        assert!(result.is_ok());
        assert!(callback.posts.get() >= 2);
        assert!(workbench.unsubscribe());
        drop(server);
    }

    #[test]
    fn subscription_receives_live_pushes_and_stops_without_reactive_runtime() {
        let home = tempfile::tempdir().unwrap();
        let server = RunningServer::start(home.path().to_path_buf()).unwrap();
        let mut writer = client_for(home.path(), "ui-writer");
        snapshot(&mut writer);
        let (live, feed) =
            start_subscription_reader(home.path().to_path_buf(), "ui-reader".to_string());
        let initial: Value = serde_json::from_str(
            &feed
                .wait_timeout(Duration::from_secs(3))
                .expect("initial snapshot"),
        )
        .unwrap();
        assert_eq!(initial["type"], "snapshot");
        assert_eq!(initial["settings"]["ok"], true);
        let changed: Value = serde_json::from_str(&writer.set_progress_updates(false)).unwrap();
        assert_eq!(changed["ok"], true);
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            let line = feed.wait_timeout(remaining).expect("progress update push");
            let pushed: Value = serde_json::from_str(&line).unwrap();
            if pushed["settings"]["progressUpdates"] == false {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for settings push"
            );
        }

        live.stop();
        let stopped = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            match feed.wait_timeout(Duration::from_millis(50)) {
                Ok(_) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    assert!(std::time::Instant::now() < stopped, "reader did not stop");
                }
            }
        }
        let changed: Value = serde_json::from_str(&writer.set_progress_updates(true)).unwrap();
        assert_eq!(changed["ok"], true);
        assert!(
            feed.wait_timeout(Duration::from_millis(300)).is_err(),
            "pushed after stop"
        );
        drop(server);
    }

    #[test]
    fn subscription_feed_overwrites_unread_lines_and_closes_waiters() {
        let feed = SubscriptionFeed::new();
        for index in 0..128 {
            feed.publish(format!("line-{index}"));
        }
        assert_eq!(feed.pending_len(), 1);
        feed.publish("stale".to_string());
        feed.clear();
        feed.publish("fresh".to_string());
        assert_eq!(
            feed.wait_timeout(Duration::from_millis(50)).unwrap(),
            "fresh"
        );
        assert_eq!(feed.pending_len(), 0);
        feed.close();
        assert_eq!(feed.wait(), None);
    }

    #[test]
    fn subscription_pump_waits_for_listener_and_only_delivers_latest_pending_line() {
        let feed = Arc::new(SubscriptionFeed::new());
        let live = Arc::new(LiveSubscription::new(Arc::clone(&feed)));
        let callback = std::rc::Rc::new(TestCallback::default());
        callback.hold.set(true);
        let lines = std::rc::Rc::clone(&callback.lines);
        let host = FakeHost::new(std::rc::Rc::clone(&callback));
        let listener = <Callback<String> as nsh_core::element::Arg>::from_js(
            nsh_core::element::JsIn::new(&*host, nsh_core::element::JsRaw([1, 0])),
        )
        .unwrap();
        let pump = pump_subscription(Arc::clone(&feed), listener, Arc::clone(&live));
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        runtime.block_on(async move {
            let control = async move {
                feed.publish("first".to_string());
                while callback.posts.get() < 1 {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                for index in 0..64 {
                    feed.publish(format!("burst-{index}"));
                }
                tokio::time::sleep(Duration::from_millis(30)).await;
                assert_eq!(callback.posts.get(), 1);
                assert_eq!(feed.pending_len(), 1);
                assert!(callback.release_one());
                while callback.posts.get() < 2 {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                assert_eq!(callback.posts.get(), 2);
                feed.publish("final".to_string());
                assert!(callback.release_one());
                while callback.posts.get() < 3 {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                assert_eq!(callback.posts.get(), 3);
                assert!(callback.release_one());
                live.stop();
                tokio::time::sleep(Duration::from_millis(20)).await;
                feed.publish("after-stop".to_string());
                assert_eq!(callback.posts.get(), 3);
            };
            let (_, ()) = tokio::join!(pump, control);
        });
        assert_eq!(
            *lines.borrow(),
            vec![
                "first".to_string(),
                "burst-63".to_string(),
                "final".to_string()
            ]
        );
    }

    #[test]
    fn subscription_pump_continues_after_listener_error_and_stops_cleanly() {
        let feed = Arc::new(SubscriptionFeed::new());
        let live = Arc::new(LiveSubscription::new(Arc::clone(&feed)));
        let callback = std::rc::Rc::new(TestCallback::default());
        callback.fail.set(true);
        let host = FakeHost::new(std::rc::Rc::clone(&callback));
        let listener = <Callback<String> as nsh_core::element::Arg>::from_js(
            nsh_core::element::JsIn::new(&*host, nsh_core::element::JsRaw([1, 0])),
        )
        .unwrap();
        let pump = pump_subscription(Arc::clone(&feed), listener, Arc::clone(&live));
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        runtime.block_on(async move {
            let control = async move {
                feed.publish("one".to_string());
                while callback.posts.get() < 1 {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                feed.publish("two".to_string());
                while callback.posts.get() < 2 {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                live.stop();
                feed.publish("three".to_string());
                tokio::time::sleep(Duration::from_millis(30)).await;
                assert_eq!(callback.posts.get(), 2);
            };
            let (_, ()) = tokio::join!(pump, control);
        });
    }

    #[test]
    fn subscription_reader_reconnects_and_delivers_new_server_snapshot() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().to_path_buf();
        let first = RunningServer::start(root.clone()).unwrap();
        let (live, feed) = start_subscription_reader(root.clone(), "ui-reconnect".to_string());
        let initial: Value =
            serde_json::from_str(&feed.wait_timeout(Duration::from_secs(3)).unwrap()).unwrap();
        assert_eq!(initial["type"], "snapshot");
        first.stop();
        let second = RunningServer::start(root.clone()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            let line = feed.wait_timeout(remaining).expect("reconnect snapshot");
            let value: Value = serde_json::from_str(&line).unwrap();
            if value["type"] == "snapshot" && value["settings"]["ok"] == true {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "no reconnect snapshot"
            );
        }
        live.stop();
        drop(second);
    }

    #[test]
    fn workbenches_share_preferences_and_drafts_through_the_server() {
        let home = tempfile::tempdir().unwrap();
        let server = RunningServer::start(home.path().to_path_buf()).unwrap();
        let mut first = client_for(home.path(), "ui-draft-first");
        let mut second = client_for(home.path(), "ui-draft-second");
        snapshot(&mut first);
        snapshot(&mut second);
        let prefs: Value = serde_json::from_str(
            &first.set_ui_preference("notify".to_string(), Some("true".to_string())),
        )
        .unwrap();
        assert_eq!(prefs["notify"], "true");
        let saved: Value = serde_json::from_str(&first.set_draft(
            "s1".to_string(),
            "persisted draft".to_string(),
            "[{\"kind\":\"text\",\"name\":\"notes.txt\",\"path\":\"/tmp/notes.txt\",\"mime\":\"text/plain\",\"size\":4,\"text\":\"note\"}]".to_string(),
            2,
        ))
        .unwrap();
        assert_eq!(saved["ok"], true);
        let pushed: Value = serde_json::from_str(&second.refresh()).unwrap();
        assert_eq!(pushed["modelCatalogs"], json!({}));
        let drafts: Value = serde_json::from_str(&second.get_drafts()).unwrap();
        assert_eq!(drafts["s1"]["text"], "persisted draft");
        assert_eq!(drafts["s1"]["seq"], 2);
        assert_eq!(drafts["s1"]["attachments"][0]["name"], "notes.txt");
        let second_prefs: Value = serde_json::from_str(&second.get_ui_preferences()).unwrap();
        assert_eq!(second_prefs["notify"], "true");
        first.shutdown();
        drop(server);
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn terminals_resolve_session_cwd_through_the_server() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        fs::write(work.path().join("marker.txt"), "hello").unwrap();
        let server = RunningServer::start(home.path().to_path_buf()).unwrap();
        let mut workbench = client_for(home.path(), "ui-terminal");
        snapshot(&mut workbench);
        let created: Value =
            serde_json::from_str(&workbench.create_session(work.path().display().to_string()))
                .unwrap();
        let session_id = created["id"].as_str().unwrap().to_string();
        let started: Value = serde_json::from_str(&workbench.terminal_start(
            session_id.clone(),
            100,
            30,
            None,
            Some("work".to_string()),
        ))
        .unwrap();
        assert_eq!(started["ok"], true, "{started}");
        let terminal = &started["terminal"];
        assert_eq!(terminal["sessionId"], session_id);
        assert_eq!(terminal["cwd"], work.path().display().to_string());
        let id = terminal["id"].as_str().unwrap().to_string();
        let write: Value = serde_json::from_str(&workbench.terminal_write(
            session_id.clone(),
            id.clone(),
            "echo terminal-marker\r".to_string(),
        ))
        .unwrap();
        assert_eq!(write["ok"], true);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let mut cursor = 0u64;
        let mut gathered = String::new();
        loop {
            let read: Value = serde_json::from_str(&workbench.terminal_read(
                session_id.clone(),
                id.clone(),
                cursor,
            ))
            .unwrap();
            let item = &read["item"];
            if let Some(text) = item["output"].as_str() {
                gathered.push_str(text);
            }
            cursor = item["cursor"].as_u64().unwrap_or(cursor);
            if gathered.contains("terminal-marker") {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "terminal output: {gathered}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(workbench.terminal_close_session(session_id.clone()));
        assert!(workbench.delete_session(session_id));
        workbench.shutdown();
        drop(server);
    }

    #[test]
    fn ui_shutdown_leaves_running_shell_work_and_server_alive() {
        let home = tempfile::tempdir().unwrap();
        let server = dot_code_server::RunningServer::start(home.path().to_path_buf()).unwrap();
        let mut workbench = client_for(home.path(), "ui-shutdown");
        snapshot(&mut workbench);
        let created: Value =
            serde_json::from_str(&workbench.create_session(String::new())).unwrap();
        let session_id = created["id"].as_str().unwrap().to_string();
        assert!(workbench.run_shell(session_id.clone(), "sleep 5".to_string(), false));
        let health: Value = serde_json::from_str(&workbench.service_health()).unwrap();
        assert_eq!(health["ok"], true);
        assert_eq!(health["server"]["busy"], true);
        assert_eq!(health["server"]["shellRunning"], true);
        assert_eq!(health["terminals"], 0);
        assert!(!workbench.shutdown());
        let still: Value = serde_json::from_str(&workbench.service_health()).unwrap();
        assert_eq!(still["server"]["busy"], true);
        assert_eq!(still["server"]["shellRunning"], true);
        assert_eq!(still["server"]["status"], "busy");
        assert!(workbench.cancel());
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let after: Value = serde_json::from_str(&workbench.service_health()).unwrap();
            if after["server"]["shellRunning"] == false {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "shell did not stop after cancel"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(server);
    }
}

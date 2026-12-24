use crate::core::Core;
use crate::dispatch::dispatch_core;
use crate::model::{OAuthState, ReviewState, Snapshot, State, snapshot_json_from};
use crate::run::spawn_auto_title;
use crate::sync::{lock_state, refresh_capabilities, refresh_metadata};
use dot_code_host::{
    ApiLogin, ApprovalPolicy, CancelToken, CommitSummary, GitStatus, Host, OAuthOptions,
    RunOptions, RunSelection, TraceOptions, WorktreeList,
};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const SOCKET_NAME: &str = "server.sock";
const LOCK_NAME: &str = "server.lock";
pub const BUILD_NAME: &str = "server.build";
pub const RELOAD_LOCK_NAME: &str = "server.reload.lock";
pub const SERVER_BUILD_ID: &str = env!("DOT_CODE_SERVER_BUILD_ID");
const PREFS_NAME: &str = "ui.json";
const DEFAULT_IDLE_MS: u64 = 600_000;
const BROADCAST_MIN_INTERVAL: Duration = Duration::from_millis(33);
const DRAFTS_NAME: &str = "drafts.json";
const MAX_PREFERENCE_BYTES: usize = 1_000_000;
const MAX_DRAFT_VALUE_BYTES: usize = 48_000_000;
const MAX_DRAFTS_BYTES: usize = 96_000_000;

pub fn socket_path(root: &Path) -> PathBuf {
    root.join(SOCKET_NAME)
}

pub fn build_file(root: &Path) -> PathBuf {
    root.join(BUILD_NAME)
}

fn write_server_build(root: &Path) -> Result<(), String> {
    let record = json!({
        "buildId": SERVER_BUILD_ID,
        "pid": std::process::id(),
        "started": std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0),
        "version": env!("CARGO_PKG_VERSION"),
        "binary": std::env::current_exe().ok().map(|path| path.display().to_string()),
    });
    let bytes = serde_json::to_vec_pretty(&record).map_err(|error| error.to_string())?;
    write_private_atomic(root, "server-build", &build_file(root), &bytes)
}

fn remove_server_build(root: &Path) {
    let _ = fs::remove_file(build_file(root));
}

fn lock_core(core: &Mutex<Core>) -> MutexGuard<'_, Core> {
    core.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn lock_views(
    views: &Mutex<BTreeMap<String, ClientView>>,
) -> MutexGuard<'_, BTreeMap<String, ClientView>> {
    views
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn lock_subscribers(
    subscribers: &Mutex<BTreeMap<u64, Subscriber>>,
) -> MutexGuard<'_, BTreeMap<u64, Subscriber>> {
    subscribers
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[derive(Clone, Debug, Default)]
struct ClientView {
    active: Option<String>,
    current_project: String,
    query: String,
    all_sessions: bool,
    archived_view: bool,
    cwd: String,
    project_root: String,
    trusted: bool,
    initialized: bool,
    error: Option<String>,
    oauth: OAuthState,
    approval_policy: ApprovalPolicy,
    git: GitStatus,
    commit: CommitSummary,
    worktrees: WorktreeList,
    skills: Vec<dot_code_host::SkillInfo>,
    review: ReviewState,
    tool_permissions: dot_code_host::ToolPermissionMatrix,
    recovery: dot_code_host::RecoveryStatus,
    highlights: dot_code_host::HighlightsStatus,
    inbox: dot_code_host::InboxStatus,
    usage: dot_code_host::UsageSummary,
    usage_limit: dot_code_host::UsageLimitStatus,
    turn_stats: dot_code_host::TurnStats,
    recap: dot_code_host::RecapStatus,
}

impl ClientView {
    fn from_state(state: &State) -> Self {
        Self {
            active: state.active.clone(),
            current_project: state.current_project.clone(),
            query: state.query.clone(),
            all_sessions: state.all_sessions,
            archived_view: state.archived_view,
            cwd: state.cwd.clone(),
            project_root: state.project_root.clone(),
            trusted: state.trusted,
            initialized: state.initialized,
            error: state.error.clone(),
            oauth: state.oauth.clone(),
            approval_policy: state.approval_policy,
            git: state.git.clone(),
            commit: state.commit.clone(),
            worktrees: state.worktrees.clone(),
            skills: state.skills.clone(),
            review: state.review.clone(),
            tool_permissions: state.tool_permissions.clone(),
            recovery: state.recovery.clone(),
            highlights: state.highlights.clone(),
            inbox: state.inbox.clone(),
            usage: state.usage.clone(),
            usage_limit: state.usage_limit.clone(),
            turn_stats: state.turn_stats.clone(),
            recap: state.recap.clone(),
        }
    }

    fn apply(&self, state: &mut State) {
        state.active = self.active.clone();
        state.current_project = self.current_project.clone();
        state.query = self.query.clone();
        state.all_sessions = self.all_sessions;
        state.archived_view = self.archived_view;
        state.cwd = self.cwd.clone();
        state.project_root = self.project_root.clone();
        state.trusted = self.trusted;
        state.initialized = self.initialized;
        state.error = self.error.clone();
        state.oauth = self.oauth.clone();
        state.approval_policy = self.approval_policy;
        state.git = self.git.clone();
        state.commit = self.commit.clone();
        state.worktrees = self.worktrees.clone();
        state.skills = self.skills.clone();
        state.review = self.review.clone();
        state.tool_permissions = self.tool_permissions.clone();
        state.recovery = self.recovery.clone();
        state.highlights = self.highlights.clone();
        state.inbox = self.inbox.clone();
        state.usage = self.usage.clone();
        state.usage_limit = self.usage_limit.clone();
        state.turn_stats = self.turn_stats.clone();
        state.recap = self.recap.clone();
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct UiPrefs {
    #[serde(default, flatten)]
    values: BTreeMap<String, Value>,
}

const PREFERENCE_KEYS: &[&str] = &[
    "appearance",
    "shortcuts",
    "notify",
    "editor",
    "sidebarWidth",
    "drawerWidth",
    "sidebarHidden",
    "nextQuestion",
    "favorites",
    "modelFavorites",
    "language",
    "sessionPrefs",
    "layout",
    "folds",
    "theme",
    "codeWrap",
];

fn allowed_preference_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 200
        && !key.chars().any(char::is_control)
        && (PREFERENCE_KEYS.contains(&key) || key.starts_with("dotcode."))
}

impl UiPrefs {
    fn json(&self) -> String {
        serde_json::to_string(&self.values).unwrap_or_else(|_| "{}".to_string())
    }

    fn set(&mut self, key: &str, value: Option<String>) -> Result<(), String> {
        if !allowed_preference_key(key) {
            return Err(format!("unknown preference: {key}"));
        }
        if let Some(value) = value.as_deref()
            && value.len() > MAX_PREFERENCE_BYTES
        {
            return Err("preference is too large".to_string());
        }
        self.values.insert(
            key.to_string(),
            match value {
                Some(value) => Value::String(value),
                None => Value::Null,
            },
        );
        Ok(())
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct DraftEntry {
    #[serde(default)]
    seq: u64,
    #[serde(default)]
    text: String,
    #[serde(default)]
    attachments: Vec<Value>,
    #[serde(default)]
    updated: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct DraftsFile {
    #[serde(default)]
    drafts: BTreeMap<String, DraftEntry>,
    #[serde(default)]
    revisions: BTreeMap<String, u64>,
}

impl DraftsFile {
    fn json(&self) -> String {
        serde_json::to_string(&self.drafts).unwrap_or_else(|_| "{}".to_string())
    }

    fn set(
        &mut self,
        client: &str,
        key: String,
        text: String,
        attachments_json: String,
        seq: u64,
    ) -> Result<(String, bool), String> {
        let key = key.trim().to_string();
        if key.is_empty() || key.len() > 200 || key.chars().any(char::is_control) {
            return Err("invalid draft key".to_string());
        }
        let attachments: Value = serde_json::from_str(&attachments_json)
            .map_err(|error| format!("invalid draft attachments: {error}"))?;
        let Value::Array(attachments) = attachments else {
            return Err("draft attachments must be a JSON array".to_string());
        };
        let revision_key = format!("{key}\u{1f}{client}");
        if self
            .revisions
            .get(&revision_key)
            .is_some_and(|previous| *previous >= seq)
        {
            return Ok((
                json!({"ok": true, "stale": true, "seq": self.drafts.get(&key).map_or(0, |entry| entry.seq)})
                    .to_string(),
                false,
            ));
        }
        let entry = DraftEntry {
            seq,
            text,
            attachments,
            updated: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_millis() as u64)
                .unwrap_or(0),
        };
        let encoded_entry = serde_json::to_vec(&entry).map_err(|error| error.to_string())?;
        if encoded_entry.len() > MAX_DRAFT_VALUE_BYTES {
            return Err(
                "Draft is too large (48 MB per draft). Remove some attachments.".to_string(),
            );
        }
        let previous_entry = self.drafts.insert(key.clone(), entry);
        let previous_revision = self.revisions.insert(revision_key.clone(), seq);
        let encoded = serde_json::to_vec(&self.drafts).map_err(|error| error.to_string())?;
        if encoded.len() > MAX_DRAFTS_BYTES {
            match previous_entry {
                Some(entry) => {
                    self.drafts.insert(key, entry);
                }
                None => {
                    self.drafts.remove(&key);
                }
            }
            match previous_revision {
                Some(revision) => {
                    self.revisions.insert(revision_key, revision);
                }
                None => {
                    self.revisions.remove(&revision_key);
                }
            }
            return Err(
                "Saved drafts exceed 96 MB. Remove some attachments before saving more."
                    .to_string(),
            );
        }
        Ok((json!({"ok": true, "seq": seq}).to_string(), true))
    }
}

struct Subscriber {
    client: String,
    writer: Arc<Mutex<UnixStream>>,
}

struct CliRun {
    session_id: Mutex<Option<String>>,
    token: CancelToken,
}

pub struct Server {
    core: Mutex<Core>,
    views: Mutex<BTreeMap<String, ClientView>>,
    subscribers: Mutex<BTreeMap<u64, Subscriber>>,
    next_subscriber: AtomicU64,
    ui_prefs: Mutex<UiPrefs>,
    drafts: Mutex<DraftsFile>,
    cli_cancels: Mutex<Vec<Arc<CliRun>>>,
    root: PathBuf,
    connections: AtomicUsize,
    stopping: AtomicBool,
    shutdown_requested: AtomicBool,
    work_gate: Mutex<()>,
    started: u64,
}

impl Server {
    fn from_host(host: Host, root: PathBuf) -> Arc<Self> {
        let core = Core::with_host(Ok(host));
        let ui_prefs = load_prefs(&root);
        let drafts = load_drafts(&root);
        let started = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        Arc::new(Self {
            core: Mutex::new(core),
            views: Mutex::new(BTreeMap::new()),
            subscribers: Mutex::new(BTreeMap::new()),
            next_subscriber: AtomicU64::new(1),
            ui_prefs: Mutex::new(ui_prefs),
            drafts: Mutex::new(drafts),
            cli_cancels: Mutex::new(Vec::new()),
            root,
            connections: AtomicUsize::new(0),
            stopping: AtomicBool::new(false),
            shutdown_requested: AtomicBool::new(false),
            work_gate: Mutex::new(()),
            started,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn bump(&self, core: &mut Core) {
        let mut state = lock_state(&core.state);
        state.bump();
    }

    fn lock_work(&self) -> MutexGuard<'_, ()> {
        self.work_gate
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn busy_reason(&self) -> Option<String> {
        if self
            .cli_cancels
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .any(|run| !run.token.is_cancelled())
        {
            return Some("CLI task running".to_string());
        }
        let core = lock_core(&self.core);
        let state = lock_state(&core.state);
        if !state.running.is_empty() {
            return Some(if state.running.len() == 1 {
                format!(
                    "session {} is running",
                    state.running.iter().next().unwrap()
                )
            } else {
                format!("{} sessions are running", state.running.len())
            });
        }
        if state.shell.is_some() {
            return Some("shell command running".to_string());
        }
        None
    }

    fn server_info(&self) -> Result<Value, String> {
        let busy = self.busy_reason();
        Ok(json!({
            "buildId": SERVER_BUILD_ID,
            "pid": std::process::id(),
            "started": self.started,
            "version": env!("CARGO_PKG_VERSION"),
            "busy": busy.is_some(),
            "busyReason": busy,
            "stopping": self.stopping.load(Ordering::SeqCst),
            "shutdownRequested": self.shutdown_requested.load(Ordering::SeqCst),
            "connections": self.connections.load(Ordering::Relaxed),
        }))
    }

    fn shutdown_if_idle(&self) -> Result<Value, String> {
        let _gate = self.lock_work();
        if self.stopping.load(Ordering::SeqCst) || self.shutdown_requested.load(Ordering::SeqCst) {
            return Err("server is already shutting down".to_string());
        }
        if let Some(reason) = self.busy_reason() {
            return Err(format!("server is busy: {reason}"));
        }
        self.shutdown_requested.store(true, Ordering::SeqCst);
        Ok(json!({
            "requested": true,
            "buildId": SERVER_BUILD_ID,
            "pid": std::process::id(),
        }))
    }

    fn finalize_shutdown_if_idle(&self) -> bool {
        let _gate = self.lock_work();
        if self.stopping.load(Ordering::SeqCst) {
            return true;
        }
        if self.busy_reason().is_none() {
            self.stopping.store(true, Ordering::SeqCst);
            return true;
        }
        self.shutdown_requested.store(false, Ordering::SeqCst);
        false
    }

    fn dispatch(&self, client: &str, method: &str, params: Value) -> Result<Value, String> {
        match method {
            "server_info" => return self.server_info(),
            "shutdown_if_idle" => return self.shutdown_if_idle(),
            "send" | "retry" | "run_shell" | "steer" => {
                let _gate = self.lock_work();
                if self.stopping.load(Ordering::SeqCst) {
                    return Err("server is shutting down".to_string());
                }
                return self.dispatch_ungated(client, method, params);
            }
            _ => {}
        }
        self.dispatch_ungated(client, method, params)
    }

    fn dispatch_ungated(&self, client: &str, method: &str, params: Value) -> Result<Value, String> {
        match method {
            "cancel_cli" => {
                let mut cancels = self
                    .cli_cancels
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let mut any = false;
                for run in cancels.drain(..) {
                    run.token.cancel();
                    any = true;
                }
                Ok(json!(any))
            }
            "cancel" | "cancel_session" => {
                let target = if method == "cancel_session" {
                    Some(arg::<String>(&params, 0)?)
                } else {
                    arg::<Option<String>>(&params, 0)?
                };
                let target = target.filter(|id| !id.trim().is_empty());
                let cli = self.cancel_cli_session(target.as_deref());
                let result = self.dispatch_core(client, method, params)?;
                Ok(json!(result.as_bool().unwrap_or(false) || cli))
            }
            "get_ui_preferences" => {
                let prefs = self
                    .ui_prefs
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                Ok(json!(prefs.json()))
            }
            "set_ui_preference" => {
                let key: String = arg(&params, 0)?;
                let value: Option<String> = arg(&params, 1)?;
                let json = {
                    let mut prefs = self
                        .ui_prefs
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    prefs.set(&key, value)?;
                    prefs.json()
                };
                save_prefs(&self.root, &self.ui_prefs)?;
                let mut core = lock_core(&self.core);
                self.bump(&mut core);
                Ok(json!(json))
            }
            "get_drafts" => {
                let drafts = self
                    .drafts
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                Ok(json!(drafts.json()))
            }
            "set_draft" => {
                let key: String = arg(&params, 0)?;
                let text: String = arg(&params, 1)?;
                let attachments: String = arg(&params, 2)?;
                let seq: u64 = arg(&params, 3)?;
                let (result, changed) = {
                    let mut drafts = self
                        .drafts
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    drafts.set(client, key, text, attachments, seq)?
                };
                if changed {
                    save_drafts(&self.root, &self.drafts)?;
                    let mut core = lock_core(&self.core);
                    self.bump(&mut core);
                }
                Ok(json!(result))
            }
            "cli_login" => self.cli_login(&params),
            "cli_logout" => self.cli_logout(&params),
            "cli_status" => self.cli_status(),
            "cli_models" => self.cli_models(&params),
            "cli_sessions_list" => self.cli_sessions_list(),
            "cli_sessions_export" => self.cli_sessions_export(&params),
            "cli_sessions_remove" => self.cli_sessions_remove(&params),
            "cli_sessions_rename" => self.cli_sessions_rename(&params),
            "cli_trace" => self.cli_trace(&params),
            "cli_skills" => self.cli_skills(&params),
            "cli_set_trust" => self.cli_set_trust(&params),
            "service_health" => self.service_health(),
            _ => self.dispatch_core(client, method, params),
        }
    }

    fn cancel_cli_session(&self, target: Option<&str>) -> bool {
        let runs = self
            .cli_cancels
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let mut cancelled = false;
        let mut sessions = Vec::new();
        for run in runs {
            let session_id = run
                .session_id
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone();
            let matches = match target {
                Some(target) => session_id.as_deref() == Some(target),
                None => true,
            };
            if matches && !run.token.is_cancelled() {
                run.token.cancel();
                cancelled = true;
                if let Some(session_id) = session_id {
                    sessions.push(session_id);
                }
            }
        }
        if !sessions.is_empty() {
            let core = lock_core(&self.core);
            let mut state = lock_state(&core.state);
            let mut changed = false;
            for session_id in sessions {
                if state.running.contains(&session_id) {
                    changed |= state.cancelling.insert(session_id);
                }
            }
            if changed {
                state.bump();
            }
        }
        cancelled
    }

    fn has_running_work(&self) -> bool {
        if !lock_subscribers(&self.subscribers).is_empty() {
            return true;
        }
        if self
            .cli_cancels
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .any(|run| !run.token.is_cancelled())
        {
            return true;
        }
        let core = lock_core(&self.core);
        let state = lock_state(&core.state);
        !state.running.is_empty() || state.shell.is_some()
    }

    fn service_health(&self) -> Result<Value, String> {
        let (health, running, shell) = {
            let core = lock_core(&self.core);
            let host = core.host.clone()?;
            let state = lock_state(&core.state);
            let active_cwd = state
                .active
                .as_deref()
                .and_then(|id| state.sessions.iter().find(|meta| meta.id == id))
                .map(|meta| PathBuf::from(&meta.cwd))
                .or_else(|| {
                    (!state.current_project.is_empty())
                        .then_some(PathBuf::from(&state.current_project))
                });
            (
                host.service_health(active_cwd.as_deref()),
                state.running.iter().next().cloned(),
                state.shell.is_some(),
            )
        };
        let mut value = serde_json::to_value(health).map_err(|error| error.to_string())?;
        let subscribers = lock_subscribers(&self.subscribers);
        let clients = subscribers
            .values()
            .map(|subscriber| subscriber.client.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let subscriber_count = subscribers.len();
        drop(subscribers);
        let busy = running.is_some() || shell;
        if let Some(object) = value.as_object_mut() {
            object.insert("ok".to_string(), json!(true));
            object.insert(
                "server".to_string(),
                json!({
                    "version": env!("CARGO_PKG_VERSION"),
                    "buildId": SERVER_BUILD_ID,
                    "pid": std::process::id(),
                    "started": self.started,
                    "status": if busy { "busy" } else { "idle" },
                    "busy": busy,
                    "runningSession": running,
                    "shellRunning": shell,
                    "connections": self.connections.load(Ordering::Relaxed),
                    "subscribers": subscriber_count,
                    "clients": clients,
                }),
            );
        }
        Ok(value)
    }

    fn dispatch_core(&self, client: &str, method: &str, params: Value) -> Result<Value, String> {
        let mut core = lock_core(&self.core);
        if self.stopping.load(Ordering::SeqCst) {
            return Err("server is shutting down".to_string());
        }
        core.request_client = Some(client.to_string());
        let view = lock_views(&self.views)
            .get(client)
            .cloned()
            .unwrap_or_default();
        {
            let mut state = lock_state(&core.state);
            view.apply(&mut state);
        }
        let result = dispatch_core(&mut core, method, &params);
        {
            let state = lock_state(&core.state);
            let updated = ClientView::from_state(&state);
            let present = state
                .sessions
                .iter()
                .map(|meta| meta.id.clone())
                .collect::<Vec<_>>();
            drop(state);
            let mut views = lock_views(&self.views);
            views.insert(client.to_string(), updated);
            for view in views.values_mut() {
                if let Some(active) = view.active.as_deref()
                    && !present.iter().any(|id| id == active)
                {
                    view.active = None;
                }
            }
        }
        core.request_client = None;
        result
    }

    fn refresh_metadata(&self) {
        let core = lock_core(&self.core);
        if let Ok(host) = &core.host {
            let mut state = lock_state(&core.state);
            refresh_metadata(host, &mut state);
            state.bump();
        }
    }

    fn cli_host(&self) -> Result<Host, String> {
        let core = lock_core(&self.core);
        core.host.clone()
    }

    fn cli_login(&self, params: &Value) -> Result<Value, String> {
        let service: String = arg(params, 0)?;
        let api_key: String = arg(params, 1)?;
        let default: bool = arg(params, 2)?;
        let provider: Option<String> = arg(params, 3)?;
        let api_base: Option<String> = arg(params, 4)?;
        let model: Option<String> = arg(params, 5)?;
        let api_key_env: Option<String> = arg(params, 6)?;
        let host = self.cli_host()?;
        let provider = provider
            .map(|value| value.parse::<dot_code_host::ProviderKind>())
            .transpose()
            .map_err(|error| error.to_string())?;
        let outcome = host
            .login_api(ApiLogin {
                service,
                api_key,
                default,
                provider,
                api_base,
                model,
                api_key_env,
            })
            .map_err(|error| error.to_string())?;
        self.refresh_metadata();
        Ok(json!({"message": outcome.message}))
    }

    fn cli_logout(&self, params: &Value) -> Result<Value, String> {
        let service: Option<String> = arg(params, 0)?;
        let host = self.cli_host()?;
        let message = host
            .logout(service.as_deref())
            .map_err(|error| error.to_string())?;
        self.refresh_metadata();
        Ok(json!(message))
    }

    fn cli_status(&self) -> Result<Value, String> {
        let host = self.cli_host()?;
        let report = host.status().map_err(|error| error.to_string())?;
        serde_json::to_value(report).map_err(|error| error.to_string())
    }

    fn cli_models(&self, params: &Value) -> Result<Value, String> {
        let connection: Option<String> = arg(params, 0)?;
        let host = self.cli_host()?;
        let models = host
            .models(connection.as_deref())
            .map_err(|error| error.to_string())?;
        serde_json::to_value(models).map_err(|error| error.to_string())
    }

    fn cli_sessions_list(&self) -> Result<Value, String> {
        let host = self.cli_host()?;
        let sessions = host.sessions().map_err(|error| error.to_string())?;
        serde_json::to_value(sessions).map_err(|error| error.to_string())
    }

    fn cli_sessions_export(&self, params: &Value) -> Result<Value, String> {
        let id: String = arg(params, 0)?;
        let host = self.cli_host()?;
        let markdown = host
            .export_session(&id)
            .map_err(|error| error.to_string())?;
        Ok(json!(markdown))
    }

    fn cli_sessions_remove(&self, params: &Value) -> Result<Value, String> {
        let id: String = arg(params, 0)?;
        let host = self.cli_host()?;
        host.remove_session(&id)
            .map_err(|error| error.to_string())?;
        let core = lock_core(&self.core);
        {
            let mut state = lock_state(&core.state);
            state.sessions.retain(|meta| meta.id != id);
            state.cache.remove(&id);
            if state.active.as_deref() == Some(id.as_str()) {
                state.active = None;
            }
            state.bump();
        }
        let mut views = lock_views(&self.views);
        for view in views.values_mut() {
            if view.active.as_deref() == Some(id.as_str()) {
                view.active = None;
            }
        }
        Ok(json!(format!("Moved session {id} to trash")))
    }

    fn cli_sessions_rename(&self, params: &Value) -> Result<Value, String> {
        let id: String = arg(params, 0)?;
        let title: String = arg(params, 1)?;
        let host = self.cli_host()?;
        let meta = host
            .rename_session(&id, &title)
            .map_err(|error| error.to_string())?;
        let core = lock_core(&self.core);
        {
            let mut state = lock_state(&core.state);
            if let Some(existing) = state.sessions.iter_mut().find(|item| item.id == meta.id) {
                *existing = meta.clone();
            } else {
                state.sessions.insert(0, meta.clone());
            }
            state.bump();
        }
        Ok(json!(format!(
            "Renamed session {} to {}",
            meta.id, meta.title
        )))
    }

    fn cli_trace(&self, params: &Value) -> Result<Value, String> {
        let session: Option<String> = arg(params, 0)?;
        let request: bool = arg(params, 1)?;
        let verify: bool = arg(params, 2)?;
        let host = self.cli_host()?;
        let report = host
            .trace(&TraceOptions {
                session,
                request,
                verify,
            })
            .map_err(|error| error.to_string())?;
        Ok(json!({"text": report.text, "verified": report.verified}))
    }

    fn cli_skills(&self, params: &Value) -> Result<Value, String> {
        let cwd: String = arg(params, 0)?;
        let host = self.cli_host()?;
        let skills = host.skills(Path::new(&cwd));
        serde_json::to_value(skills).map_err(|error| error.to_string())
    }

    fn cli_set_trust(&self, params: &Value) -> Result<Value, String> {
        let path: String = arg(params, 0)?;
        let trusted: bool = arg(params, 1)?;
        let host = self.cli_host()?;
        let root = host
            .set_trust(Path::new(&path), trusted)
            .map_err(|error| error.to_string())?;
        self.refresh_metadata();
        Ok(json!(root.display().to_string()))
    }

    fn snapshot_for(&self, client: &str) -> String {
        let (state, host) = {
            let core = lock_core(&self.core);
            (Arc::clone(&core.state), core.host.clone())
        };
        let view = lock_views(&self.views)
            .get(client)
            .cloned()
            .unwrap_or_default();
        let (snapshot, revision): (Snapshot, u64) = {
            let mut state = lock_state(&state);
            let saved = ClientView::from_state(&state);
            view.apply(&mut state);
            let snapshot = state.snapshot();
            let revision = state.revision;
            saved.apply(&mut state);
            (snapshot, revision)
        };
        let snapshot = snapshot_json_from(&snapshot);
        let settings = settings_value(&host);
        let prefs = self
            .ui_prefs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .json();
        let drafts = self
            .drafts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .json();
        format!(
            "{{\"type\":\"snapshot\",\"revision\":{revision},\"snapshot\":{snapshot},\"settings\":{settings},\"preferences\":{prefs},\"drafts\":{drafts}}}"
        )
    }

    fn send_to_subscriber(&self, id: u64, writer: &Arc<Mutex<UnixStream>>, line: &str) {
        let mut stream = writer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _ = stream.set_write_timeout(Some(Duration::from_millis(100)));
        if writeln!(stream, "{line}").is_err() || stream.flush().is_err() {
            lock_subscribers(&self.subscribers).remove(&id);
            let _ = stream.shutdown(Shutdown::Both);
        }
    }

    fn shutdown_connections(&self) {
        let writers = {
            let mut subscribers = lock_subscribers(&self.subscribers);
            std::mem::take(&mut *subscribers)
                .into_values()
                .map(|subscriber| subscriber.writer)
                .collect::<Vec<_>>()
        };
        for writer in writers {
            let stream = writer
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let _ = stream.shutdown(Shutdown::Both);
        }
    }

    fn broadcast(&self) {
        let subscribers = {
            let map = lock_subscribers(&self.subscribers);
            map.iter()
                .map(|(id, sub)| (*id, sub.client.clone(), Arc::clone(&sub.writer)))
                .collect::<Vec<_>>()
        };
        for (id, client, writer) in subscribers {
            let message = self.snapshot_for(&client);
            self.send_to_subscriber(id, &writer, &message);
        }
    }

    fn spawn_notifier(
        self: &Arc<Self>,
        signal: Arc<crate::model::RevisionSignal>,
    ) -> JoinHandle<()> {
        let server = Arc::clone(self);
        thread::spawn(move || {
            let mut seen = 0u64;
            let mut last_broadcast: Option<Instant> = None;
            loop {
                if server.stopping.load(Ordering::Relaxed) {
                    break;
                }
                let _ = signal.wait(seen);
                if server.stopping.load(Ordering::Relaxed) {
                    break;
                }
                if let Some(last) = last_broadcast {
                    let elapsed = last.elapsed();
                    if elapsed < BROADCAST_MIN_INTERVAL {
                        thread::sleep(BROADCAST_MIN_INTERVAL - elapsed);
                    }
                }
                if server.stopping.load(Ordering::Relaxed) {
                    break;
                }
                let revision = signal.current();
                server.broadcast();
                last_broadcast = Some(Instant::now());
                seen = revision;
            }
        })
    }

    fn subscribe_client(self: &Arc<Self>, client: String, writer: Arc<Mutex<UnixStream>>) -> u64 {
        let id = self.next_subscriber.fetch_add(1, Ordering::Relaxed);
        let message = self.snapshot_for(&client);
        {
            let mut map = lock_subscribers(&self.subscribers);
            map.insert(
                id,
                Subscriber {
                    client: client.clone(),
                    writer: Arc::clone(&writer),
                },
            );
        }
        self.send_to_subscriber(id, &writer, &message);
        id
    }

    fn handle_streaming(
        self: &Arc<Self>,
        stream: &mut UnixStream,
        id: u64,
        client: String,
        method: &str,
        params: Value,
    ) -> Result<Value, String> {
        if method == "cli_login_chatgpt" {
            let default: bool = arg(&params, 0)?;
            let no_browser: bool = arg(&params, 1)?;
            let host = self.cli_host()?;
            let result = host.login_chatgpt(
                &OAuthOptions {
                    default,
                    no_browser,
                    auth_base: None,
                },
                &mut |line| {
                    let line_json =
                        serde_json::to_string(&json!({"type": "progress", "line": line}))
                            .unwrap_or_default();
                    let _ = writeln!(stream, "{line_json}");
                    let _ = stream.flush();
                },
            );
            let result = result.map_err(|error| error.to_string());
            self.refresh_metadata();
            match result {
                Ok(outcome) => Ok(json!({"message": outcome.message})),
                Err(error) => Err(error),
            }
        } else {
            self.handle_run_task(stream, id, client, &params)
        }
    }

    fn handle_run_task(
        self: &Arc<Self>,
        stream: &mut UnixStream,
        _id: u64,
        _client: String,
        params: &Value,
    ) -> Result<Value, String> {
        let task: String = arg(params, 0)?;
        let images: Vec<String> = arg(params, 1)?;
        let cwd: String = arg(params, 2)?;
        let cont: bool = arg(params, 3)?;
        let resume: Option<String> = arg(params, 4)?;
        let fork: bool = arg(params, 5)?;
        let model: Option<String> = arg(params, 6)?;
        let provider: Option<String> = arg(params, 7)?;
        let api_base: Option<String> = arg(params, 8)?;
        let api_key_env: Option<String> = arg(params, 9)?;
        let reasoning_effort: Option<String> = arg(params, 10)?;
        let max_turns: Option<u32> = arg(params, 11)?;
        let environment: Option<Vec<(String, String)>> = arg(params, 12)?;
        let provider = provider
            .map(|value| value.parse::<dot_code_host::ProviderKind>())
            .transpose()
            .map_err(|error| error.to_string())?;
        let selection = if cont {
            RunSelection::Continue
        } else if let Some(id) = resume {
            RunSelection::Resume(if id.is_empty() { None } else { Some(id) })
        } else {
            RunSelection::New
        };
        let host = self.cli_host()?;
        let state = {
            let core = lock_core(&self.core);
            Arc::clone(&core.state)
        };
        let cancel = CancelToken::new();
        let cli_run = Arc::new(CliRun {
            session_id: Mutex::new(None),
            token: cancel.clone(),
        });
        {
            let _gate = self.lock_work();
            if self.stopping.load(Ordering::SeqCst) {
                return Err("server is shutting down".to_string());
            }
            self.cli_cancels
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(Arc::clone(&cli_run));
        }
        let options = RunOptions {
            task,
            images: images.into_iter().map(PathBuf::from).collect(),
            cwd: PathBuf::from(cwd),
            selection,
            fork,
            model,
            provider,
            api_base,
            api_key_env,
            reasoning_effort,
            max_turns,
            interactive: false,
            cancel,
            steer: None,
            environment,
        };
        let mut loaded_session = false;
        let mut claimed_running = false;
        let mut run_session: Option<String> = None;
        let result = host.run(options, &mut |stored| {
            let session_id = stored.event.session_id().to_string();
            run_session = Some(session_id.clone());
            if let Ok(mut slot) = cli_run.session_id.lock()
                && slot.is_none()
            {
                *slot = Some(session_id.clone());
            }
            {
                let mut current = lock_state(&state);
                if !loaded_session {
                    loaded_session = true;
                    if let Ok(sessions) = host.sessions() {
                        current.sessions = sessions;
                    }
                    if current.running.insert(session_id.clone()) {
                        current.loading_sessions.insert(session_id.clone());
                        claimed_running = true;
                    }
                }
                if !current.sessions.iter().any(|meta| meta.id == session_id)
                    && let Ok(sessions) = host.sessions()
                {
                    current.sessions = sessions;
                }
                current.apply_stored(&session_id, &stored, true);
            }
            if let Ok(line) = serde_json::to_string(&json!({"type": "event", "stored": stored})) {
                let _ = writeln!(stream, "{line}");
                let _ = stream.flush();
            }
        });
        {
            let mut current = lock_state(&state);
            let mut auto_title = None;
            if let Some(session_id) = run_session.as_deref() {
                if let Ok(sessions) = host.sessions() {
                    let cost = sessions
                        .iter()
                        .find(|meta| meta.id == session_id)
                        .and_then(|meta| meta.cost_usd);
                    if let Some(data) = current.cache.get_mut(session_id) {
                        data.cost_usd = cost.or(data.cost_usd);
                    }
                    current.sessions = sessions;
                }
                if let Some(data) = current.cache.get_mut(session_id) {
                    match &result {
                        Ok(_) => data.finish_live(),
                        Err(error) if data.error.is_none() => data.error = Some(error.to_string()),
                        Err(_) => {}
                    }
                }
                if matches!(&result, Ok(outcome) if outcome.status == "completed")
                    && let Some(meta) = current.sessions.iter().find(|meta| meta.id == session_id)
                    && meta.title_auto_enabled
                    && !meta.title_auto_attempted
                    && !meta.title_user_set
                {
                    auto_title = Some((session_id.to_string(), meta.title.clone()));
                }
            }
            if claimed_running && let Some(session_id) = run_session.as_deref() {
                current.running.remove(session_id);
                current.cancelling.remove(session_id);
                current.loading_sessions.remove(session_id);
            }
            refresh_capabilities(&host, &mut current);
            if let Some((session_id, previous_title)) = auto_title {
                spawn_auto_title(host.clone(), Arc::clone(&state), session_id, previous_title);
            }
            current.bump();
        }
        self.cli_cancels
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .retain(|run| !run.token.is_cancelled());
        match result {
            Ok(outcome) => Ok(json!({
                "sessionId": outcome.session_id,
                "status": outcome.status,
                "reply": outcome.reply,
                "elapsedMs": outcome.elapsed_ms,
                "error": outcome.error,
            })),
            Err(error) => Err(error.to_string()),
        }
    }

    fn handle_connection(self: &Arc<Self>, mut stream: UnixStream) {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(3600)));
        let reader_stream = match stream.try_clone() {
            Ok(stream) => stream,
            Err(_) => return,
        };
        let mut reader = BufReader::new(reader_stream);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => break,
                Ok(_) => {}
                Err(_) => break,
            }
            let request: Value = match serde_json::from_str(line.trim()) {
                Ok(value) => value,
                Err(error) => {
                    let response = json!({"id": Value::Null, "ok": false, "error": format!("invalid request: {error}")});
                    let _ = writeln!(stream, "{response}");
                    let _ = stream.flush();
                    continue;
                }
            };
            let id = request.get("id").cloned().unwrap_or(json!(0));
            let method = request
                .get("method")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let client = request
                .get("client")
                .and_then(Value::as_str)
                .map(ToString::to_string)
                .unwrap_or_else(|| format!("anonymous-{}", std::process::id()));
            let params = request.get("params").cloned().unwrap_or(json!([]));
            if method == "subscribe" {
                let ack = json!({"id": id, "ok": true, "result": true});
                if writeln!(stream, "{ack}").is_err() || stream.flush().is_err() {
                    break;
                }
                let writer = match stream.try_clone() {
                    Ok(writer) => Arc::new(Mutex::new(writer)),
                    Err(_) => break,
                };
                let sub_id = self.subscribe_client(client, Arc::clone(&writer));
                let mut sink = String::new();
                loop {
                    sink.clear();
                    match reader.read_line(&mut sink) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {}
                    }
                }
                lock_subscribers(&self.subscribers).remove(&sub_id);
                break;
            }
            let result = if method == "run_task" || method == "cli_login_chatgpt" {
                let _ = id;
                self.handle_streaming(
                    &mut stream,
                    id.as_u64().unwrap_or(0),
                    client,
                    &method,
                    params,
                )
            } else {
                self.dispatch(&client, &method, params)
            };
            match result {
                Ok(value) => {
                    let response = json!({"id": id, "ok": true, "result": value});
                    let _ = writeln!(stream, "{response}");
                    let _ = stream.flush();
                }
                Err(error) => {
                    let response = json!({"id": id, "ok": false, "error": error});
                    let _ = writeln!(stream, "{response}");
                    let _ = stream.flush();
                }
            }
            if method != "run_task" && method != "cli_login_chatgpt" {
                break;
            }
            break;
        }
    }
}

fn arg<T: serde::de::DeserializeOwned>(params: &Value, index: usize) -> Result<T, String> {
    let array = params
        .as_array()
        .ok_or_else(|| "params must be a JSON array".to_string())?;
    let value = array.get(index).cloned().unwrap_or(Value::Null);
    serde_json::from_value(value).map_err(|error| format!("invalid argument {index}: {error}"))
}

fn settings_value(host: &Result<Host, String>) -> String {
    let host = match host {
        Ok(host) => host,
        Err(error) => return json!({"ok": false, "error": error}).to_string(),
    };
    match host.settings() {
        Ok(settings) => {
            let mut value = serde_json::to_value(settings).unwrap_or_else(|_| json!({}));
            if let Some(object) = value.as_object_mut() {
                object.insert("ok".to_string(), json!(true));
            }
            value.to_string()
        }
        Err(error) => json!({"ok": false, "error": error.to_string()}).to_string(),
    }
}

fn prefs_path(root: &Path) -> PathBuf {
    root.join(PREFS_NAME)
}

fn drafts_path(root: &Path) -> PathBuf {
    root.join(DRAFTS_NAME)
}

fn load_prefs(root: &Path) -> UiPrefs {
    fs::read_to_string(prefs_path(root))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn load_drafts(root: &Path) -> DraftsFile {
    fs::read_to_string(drafts_path(root))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn write_private_atomic(
    root: &Path,
    prefix: &str,
    path: &Path,
    bytes: &[u8],
) -> Result<(), String> {
    let temp = root.join(format!(
        ".{prefix}.{}.{}.tmp",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    fs::write(&temp, bytes).map_err(|error| error.to_string())?;
    let _ = fs::set_permissions(&temp, fs::Permissions::from_mode(0o600));
    fs::rename(&temp, path).map_err(|error| {
        let _ = fs::remove_file(&temp);
        error.to_string()
    })
}

fn save_prefs(root: &Path, prefs: &Mutex<UiPrefs>) -> Result<(), String> {
    let text = serde_json::to_vec_pretty(
        &*prefs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
    )
    .map_err(|error| error.to_string())?;
    write_private_atomic(root, "ui", &prefs_path(root), &text)
}

fn save_drafts(root: &Path, drafts: &Mutex<DraftsFile>) -> Result<(), String> {
    let text = serde_json::to_vec_pretty(
        &*drafts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
    )
    .map_err(|error| error.to_string())?;
    write_private_atomic(root, "drafts", &drafts_path(root), &text)
}

pub struct RunningServer {
    server: Arc<Server>,
    stop: Arc<AtomicBool>,
    socket: PathBuf,
    lock: Option<File>,
    accept: Option<JoinHandle<()>>,
    notifier: Option<JoinHandle<()>>,
}

impl RunningServer {
    pub fn start(root: PathBuf) -> Result<Self, String> {
        start_server(root, None)
    }

    pub fn server(&self) -> &Arc<Server> {
        &self.server
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }

    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.server.stopping.store(true, Ordering::Relaxed);
        self.server.shutdown_connections();
        if let Ok(stream) = UnixStream::connect(&self.socket) {
            drop(stream);
        }
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
        if let Some(notifier) = self.notifier.take() {
            let signal = {
                let core = lock_core(&self.server.core);
                let state = lock_state(&core.state);
                state.signal.clone()
            };
            if let Some(signal) = signal {
                signal.notify();
            }
            let _ = notifier.join();
        }
        remove_server_build(&self.server.root);
        let _ = fs::remove_file(&self.socket);
        if let Some(lock) = self.lock.take() {
            let _ = FileExt::unlock(&lock);
            drop(lock);
        }
    }
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        if !self.stop.load(Ordering::Relaxed) {
            self.shutdown();
        }
    }
}

fn start_server(root: PathBuf, idle: Option<Duration>) -> Result<RunningServer, String> {
    fs::create_dir_all(&root)
        .map_err(|error| format!("cannot create {}: {error}", root.display()))?;
    let _ = fs::set_permissions(&root, fs::Permissions::from_mode(0o700));
    let lock_path = root.join(LOCK_NAME);
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)
        .map_err(|error| format!("cannot open server lock: {error}"))?;
    let _ = fs::set_permissions(&lock_path, fs::Permissions::from_mode(0o600));
    if lock.try_lock_exclusive().is_err() {
        return Err("server already running".to_string());
    }
    let socket = socket_path(&root);
    if socket.exists() {
        let _ = fs::remove_file(&socket);
    }
    let listener = UnixListener::bind(&socket)
        .map_err(|error| format!("cannot bind {}: {error}", socket.display()))?;
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))
        .map_err(|error| format!("cannot secure {}: {error}", socket.display()))?;
    let host = Host::at(root.clone()).map_err(|error| error.to_string())?;
    let _ = host.ensure_detected_default();
    let server_root = host.home().root().to_path_buf();
    let server = Server::from_host(host, server_root);
    if let Err(error) = write_server_build(server.root()) {
        let _ = fs::remove_file(&socket);
        return Err(error);
    }
    let signal = {
        let core = lock_core(&server.core);
        let state = lock_state(&core.state);
        state.signal.clone().expect("revision signal")
    };
    let notifier = server.spawn_notifier(signal);
    listener
        .set_nonblocking(true)
        .map_err(|error| error.to_string())?;
    let stop = Arc::new(AtomicBool::new(false));
    let accept_server = Arc::clone(&server);
    let accept_stop = Arc::clone(&stop);
    let accept = thread::spawn(move || {
        let mut idle_since: Option<Instant> = None;
        let mut shutdown_since: Option<Instant> = None;
        loop {
            if accept_stop.load(Ordering::Relaxed) || accept_server.stopping.load(Ordering::Relaxed)
            {
                break;
            }
            if accept_server.shutdown_requested.load(Ordering::SeqCst) {
                let since = shutdown_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= Duration::from_millis(120) {
                    shutdown_since = None;
                    if accept_server.finalize_shutdown_if_idle() {
                        break;
                    }
                }
            } else {
                shutdown_since = None;
            }
            match listener.accept() {
                Ok((stream, _)) => {
                    idle_since = None;
                    let _ = stream.set_nonblocking(false);
                    accept_server.connections.fetch_add(1, Ordering::Relaxed);
                    let server = Arc::clone(&accept_server);
                    thread::spawn(move || {
                        server.handle_connection(stream);
                        server.connections.fetch_sub(1, Ordering::Relaxed);
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    if let Some(limit) = idle {
                        let active = accept_server.connections.load(Ordering::Relaxed) != 0
                            || accept_server.has_running_work();
                        if !active {
                            let since = idle_since.get_or_insert_with(Instant::now);
                            if since.elapsed() >= limit {
                                accept_server.stopping.store(true, Ordering::Relaxed);
                                break;
                            }
                        } else {
                            idle_since = None;
                        }
                    }
                    thread::sleep(Duration::from_millis(20));
                }
                Err(_) => break,
            }
        }
    });
    Ok(RunningServer {
        server,
        stop,
        socket,
        lock: Some(lock),
        accept: Some(accept),
        notifier: Some(notifier),
    })
}

pub fn serve(root: PathBuf, idle_ms: Option<u64>) -> Result<(), String> {
    serve_with_stop(root, idle_ms, Arc::new(AtomicBool::new(false)))
}

pub fn serve_with_stop(
    root: PathBuf,
    idle_ms: Option<u64>,
    stop: Arc<AtomicBool>,
) -> Result<(), String> {
    let idle = idle_ms.map(Duration::from_millis);
    let running = match start_server(root, idle) {
        Ok(running) => running,
        Err(error) if error == "server already running" => return Ok(()),
        Err(error) => return Err(error),
    };
    let server = Arc::clone(running.server());
    while !server.stopping.load(Ordering::Relaxed) && !stop.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_millis(25));
    }
    drop(running);
    Ok(())
}

fn find_server_binary() -> Option<PathBuf> {
    if let Some(value) = std::env::var_os("DOT_CODE_SERVER_BIN")
        && !value.is_empty()
    {
        let path = PathBuf::from(value);
        if path.is_file() {
            return Some(path);
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join("dot-code");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let current = std::env::current_exe().ok()?;
    if let Some(binary) = find_binary_in_ancestors(current.parent()) {
        return Some(binary);
    }
    let cwd = std::env::current_dir().ok()?;
    find_binary_in_ancestors(Some(&cwd))
}

fn find_binary_in_ancestors(mut dir: Option<&Path>) -> Option<PathBuf> {
    for _ in 0..12 {
        let Some(folder) = dir else {
            break;
        };
        for relative in [
            "dot-code",
            "target/debug/dot-code",
            "target/release/dot-code",
        ] {
            let candidate = folder.join(relative);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        dir = folder.parent();
    }
    None
}

pub struct ReloadLock {
    file: File,
}

impl ReloadLock {
    pub fn acquire(root: &Path) -> Result<Self, String> {
        fs::create_dir_all(root).map_err(|error| error.to_string())?;
        let path = root.join(RELOAD_LOCK_NAME);
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)
            .map_err(|error| format!("cannot open server reload lock: {error}"))?;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        file.lock_exclusive()
            .map_err(|error| format!("cannot lock server reload: {error}"))?;
        Ok(Self { file })
    }

    pub fn ensure_server(&self, root: &Path, binary: &Path) -> Result<(), String> {
        ensure_server_with_binary(root, binary)
    }
}

impl Drop for ReloadLock {
    fn drop(&mut self) {
        let _ = FileExt::unlock(&self.file);
    }
}

fn ensure_server_with_binary(root: &Path, binary: &Path) -> Result<(), String> {
    let socket = socket_path(root);
    if UnixStream::connect(&socket).is_ok() {
        return Ok(());
    }
    if socket.exists()
        && UnixStream::connect(&socket)
            .err()
            .is_some_and(|error| error.kind() == std::io::ErrorKind::ConnectionRefused)
    {
        let _ = fs::remove_file(&socket);
    }
    if !binary.is_file() {
        return Err(format!("server binary {} does not exist", binary.display()));
    }
    fs::create_dir_all(root).map_err(|error| error.to_string())?;
    let mut child = Command::new(binary)
        .arg("serve")
        .arg("--idle-ms")
        .arg(DEFAULT_IDLE_MS.to_string())
        .env("DOT_CODE_HOME", root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("cannot start dot-code server: {error}"))?;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if UnixStream::connect(socket_path(root)).is_ok() {
            thread::spawn(move || {
                let _ = child.wait();
            });
            return Ok(());
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                return Err(format!("dot-code server exited during startup ({status})"));
            }
            Ok(None) => {}
            Err(error) => {
                return Err(format!("cannot observe dot-code server startup: {error}"));
            }
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err("timed out waiting for the dot-code server".to_string());
        }
        thread::sleep(Duration::from_millis(20));
    }
}

pub fn ensure_server(root: &Path) -> Result<(), String> {
    if UnixStream::connect(socket_path(root)).is_ok() {
        return Ok(());
    }
    let _lock = ReloadLock::acquire(root)?;
    if UnixStream::connect(socket_path(root)).is_ok() {
        return Ok(());
    }
    let binary = find_server_binary()
        .ok_or_else(|| "dot-code server binary was not found; run `dot-code serve`".to_string())?;
    ensure_server_with_binary(root, &binary)
}

fn send_request_existing(
    root: &Path,
    client: &str,
    id: u64,
    method: &str,
    params: &Value,
) -> Result<BufReader<UnixStream>, String> {
    let mut stream = UnixStream::connect(socket_path(root)).map_err(|error| error.to_string())?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(600)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let request = json!({"id": id, "method": method, "client": client, "params": params});
    writeln!(stream, "{request}").map_err(|error| error.to_string())?;
    stream.flush().map_err(|error| error.to_string())?;
    Ok(BufReader::new(stream))
}

fn send_request(
    root: &Path,
    client: &str,
    id: u64,
    method: &str,
    params: &Value,
) -> Result<BufReader<UnixStream>, String> {
    ensure_server(root)?;
    send_request_existing(root, client, id, method, params)
}

fn read_response(
    reader: &mut BufReader<UnixStream>,
    id: u64,
) -> Result<Result<Value, String>, String> {
    loop {
        let mut line = String::new();
        let read = reader
            .read_line(&mut line)
            .map_err(|error| error.to_string())?;
        if read == 0 {
            return Err("server closed the connection".to_string());
        }
        let value: Value = serde_json::from_str(line.trim()).map_err(|error| error.to_string())?;
        if value.get("id").and_then(Value::as_u64) == Some(id) {
            if value.get("ok").and_then(Value::as_bool) == Some(true) {
                return Ok(Ok(value.get("result").cloned().unwrap_or(Value::Null)));
            }
            return Ok(Err(value
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("server request failed")
                .to_string()));
        }
    }
}

#[derive(Clone)]
pub struct Client {
    root: PathBuf,
    client_id: String,
    next_id: Arc<AtomicU64>,
}

impl Client {
    pub fn new(root: PathBuf, client_id: impl Into<String>) -> Self {
        Self {
            root,
            client_id: client_id.into(),
            next_id: Arc::new(AtomicU64::new(1)),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    pub fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        for attempt in 0..2 {
            let mut reader = match send_request(&self.root, &self.client_id, id, method, &params) {
                Ok(reader) => reader,
                Err(error) if attempt == 0 => {
                    let _ = ensure_server(&self.root);
                    if let Ok(reader) =
                        send_request(&self.root, &self.client_id, id, method, &params)
                    {
                        reader
                    } else {
                        return Err(error);
                    }
                }
                Err(error) => return Err(error),
            };
            match read_response(&mut reader, id) {
                Ok(Ok(value)) => return Ok(value),
                Ok(Err(error)) if attempt == 0 && error.contains("server is shutting down") => {
                    thread::sleep(Duration::from_millis(100));
                    continue;
                }
                Ok(Err(error)) => return Err(error),
                Err(_error) if attempt == 0 => continue,
                Err(error) => return Err(error),
            }
        }
        Err("server request failed".to_string())
    }

    pub fn call_existing(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let mut reader = send_request_existing(&self.root, &self.client_id, id, method, &params)?;
        read_response(&mut reader, id)?
    }

    pub fn call_with_events(
        &self,
        method: &str,
        params: Value,
        mut on_event: impl FnMut(&Value),
    ) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let mut reader = send_request(&self.root, &self.client_id, id, method, &params)?;
        loop {
            let mut line = String::new();
            let read = reader
                .read_line(&mut line)
                .map_err(|error| error.to_string())?;
            if read == 0 {
                return Err("server closed the connection".to_string());
            }
            let value: Value =
                serde_json::from_str(line.trim()).map_err(|error| error.to_string())?;
            if value.get("id").and_then(Value::as_u64) == Some(id) {
                if value.get("ok").and_then(Value::as_bool) == Some(true) {
                    return Ok(value.get("result").cloned().unwrap_or(Value::Null));
                }
                return Err(value
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("server request failed")
                    .to_string());
            }
            on_event(&value);
        }
    }

    pub fn subscribe(self) -> Result<Subscription, String> {
        Subscription::connect(self.root, self.client_id)
    }
}

pub struct Subscription {
    root: PathBuf,
    client_id: String,
    reader: BufReader<UnixStream>,
    stopped: Arc<AtomicBool>,
    generation: u64,
}

impl Subscription {
    pub fn connect(root: PathBuf, client_id: String) -> Result<Self, String> {
        let mut reader = subscribe_connection(&root, &client_id)?;
        // read ack
        let mut line = String::new();
        let read = reader
            .read_line(&mut line)
            .map_err(|error| error.to_string())?;
        if read == 0 {
            return Err("server closed the subscription".to_string());
        }
        Ok(Self {
            root,
            client_id,
            reader,
            stopped: Arc::new(AtomicBool::new(false)),
            generation: 0,
        })
    }

    pub fn stop_handle(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.stopped)
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    fn reconnect(&mut self) -> Option<BufReader<UnixStream>> {
        let started = Instant::now();
        loop {
            if self.stopped.load(Ordering::Relaxed) {
                return None;
            }
            if let Ok(mut stream) = UnixStream::connect(socket_path(&self.root)) {
                let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                let request =
                    json!({"id": 1, "method": "subscribe", "client": self.client_id, "params": []});
                if writeln!(stream, "{request}").is_ok() && stream.flush().is_ok() {
                    let mut reader = BufReader::new(stream);
                    let mut ack = String::new();
                    if reader.read_line(&mut ack).is_ok() && !ack.trim().is_empty() {
                        self.generation = self.generation.wrapping_add(1);
                        return Some(reader);
                    }
                }
            }
            if started.elapsed() >= Duration::from_secs(2) {
                let _ = ensure_server(&self.root);
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    pub fn next_line(&mut self) -> Option<String> {
        loop {
            if self.stopped.load(Ordering::Relaxed) {
                return None;
            }
            let mut line = String::new();
            match self.reader.read_line(&mut line) {
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    continue;
                }
                Ok(0) | Err(_) => {
                    self.reader = self.reconnect()?;
                }
                Ok(_) => {
                    if !line.ends_with('\n') {
                        self.reader = self.reconnect()?;
                        continue;
                    }
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        return Some(trimmed.to_string());
                    }
                }
            }
        }
    }
}

fn subscribe_connection(root: &Path, client_id: &str) -> Result<BufReader<UnixStream>, String> {
    ensure_server(root)?;
    let mut stream = UnixStream::connect(socket_path(root)).map_err(|error| error.to_string())?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let request = json!({"id": 1, "method": "subscribe", "client": client_id, "params": []});
    writeln!(stream, "{request}").map_err(|error| error.to_string())?;
    stream.flush().map_err(|error| error.to_string())?;
    Ok(BufReader::new(stream))
}

pub fn data_root() -> PathBuf {
    std::env::var_os("DOT_CODE_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".dot-code")
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build_id::source_fingerprint;

    #[test]
    fn drafts_reject_oversized_values_without_keeping_them() {
        let mut drafts = DraftsFile::default();
        let error = drafts
            .set(
                "client",
                "s1".to_string(),
                "a".repeat(MAX_DRAFT_VALUE_BYTES + 1),
                "[]".to_string(),
                1,
            )
            .unwrap_err();
        assert!(error.contains("48 MB"));
        assert!(drafts.drafts.is_empty());
        assert!(drafts.revisions.is_empty());
    }

    #[test]
    fn finds_server_binary_above_deep_nsh_host_tree() {
        let root = tempfile::tempdir().unwrap();
        let host_dir = root
            .path()
            .join("crates/ui/.nsh/rust-describe/tui/target/debug");
        std::fs::create_dir_all(&host_dir).unwrap();
        let binary = root.path().join("target/debug/dot-code");
        std::fs::create_dir_all(binary.parent().unwrap()).unwrap();
        std::fs::write(&binary, "").unwrap();
        assert_eq!(find_binary_in_ancestors(Some(&host_dir)), Some(binary));
    }

    #[test]
    fn auto_launched_server_keeps_a_ten_minute_idle_window() {
        assert_eq!(DEFAULT_IDLE_MS, 600_000);
    }

    #[test]
    fn ensure_server_reports_early_exit_without_hanging() {
        let home = tempfile::tempdir().unwrap();
        let binary = home.path().join("failing-server");
        fs::write(&binary, "#!/bin/sh\nexit 7\n").unwrap();
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).unwrap();
        let started = Instant::now();
        let error = ensure_server_with_binary(home.path(), &binary).unwrap_err();
        assert!(error.contains("exited during startup"), "{error}");
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn fresh_server_starts_without_recording_the_launch_directory() {
        let home = tempfile::tempdir().unwrap();
        let running = RunningServer::start(home.path().to_path_buf()).unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        assert!(host.recent_dirs().unwrap().is_empty());
        let client = Client::new(home.path().to_path_buf(), "fresh");
        let raw = client.call("refresh", json!([])).unwrap();
        let snapshot: Value = serde_json::from_str(raw.as_str().unwrap()).unwrap();
        assert_eq!(snapshot["currentProject"]["cwd"], "");
        assert!(snapshot["recentDirs"].as_array().unwrap().is_empty());
        drop(running);
    }

    #[test]
    fn idle_exit_waits_for_running_work_and_never_cancels_it() {
        let home = tempfile::tempdir().unwrap();
        let running =
            start_server(home.path().to_path_buf(), Some(Duration::from_millis(120))).unwrap();
        {
            let core = lock_core(&running.server().core);
            let mut state = lock_state(&core.state);
            state.running.insert("active-session".to_string());
        }
        thread::sleep(Duration::from_millis(350));
        assert!(!running.server().stopping.load(Ordering::Relaxed));
        let client = Client::new(home.path().to_path_buf(), "observer");
        let health = client.call("service_health", json!([])).unwrap();
        assert_eq!(health["ok"], true);
        assert_eq!(health["server"]["busy"], true);
        assert_eq!(health["server"]["runningSession"], "active-session");
        {
            let core = lock_core(&running.server().core);
            let mut state = lock_state(&core.state);
            state.running.clear();
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        while !running.server().stopping.load(Ordering::Relaxed) {
            assert!(
                Instant::now() < deadline,
                "server did not idle after work ended"
            );
            thread::sleep(Duration::from_millis(20));
        }
        running.stop();
    }

    #[test]
    fn client_reconnects_after_server_restart_and_stale_socket_is_replaced() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir_all(home.path()).unwrap();
        fs::write(socket_path(home.path()), b"stale").unwrap();
        let first = RunningServer::start(home.path().to_path_buf()).unwrap();
        let client = Client::new(home.path().to_path_buf(), "reconnecting");
        let raw = client.call("refresh", json!([])).unwrap();
        assert!(raw.as_str().unwrap().contains("sessions"));
        first.stop();
        let second = RunningServer::start(home.path().to_path_buf()).unwrap();
        let raw = client.call("refresh", json!([])).unwrap();
        assert!(raw.as_str().unwrap().contains("sessions"));
        drop(second);
    }

    #[test]
    fn subscription_reconnects_after_server_restart() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().to_path_buf();
        let first = RunningServer::start(root.clone()).unwrap();
        let mut subscription = Subscription::connect(root.clone(), "sub".to_string()).unwrap();
        let initial = subscription.next_line().unwrap();
        assert!(initial.contains("\"type\":\"snapshot\""));
        let (sender, receiver) = std::sync::mpsc::channel();
        let handle = thread::spawn(move || {
            if let Some(line) = subscription.next_line() {
                let _ = sender.send(line);
            }
        });
        first.stop();
        let second = RunningServer::start(root).unwrap();
        let line = receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("subscription did not reconnect");
        assert!(line.contains("\"type\":\"snapshot\""));
        drop(second);
        handle.join().unwrap();
    }

    #[test]
    fn source_fingerprint_is_stable_and_tracks_source_changes() {
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path();
        for dir in [
            "crates/core/src",
            "crates/host/src",
            "crates/server/src",
            "crates/cli/src",
        ] {
            fs::create_dir_all(root.join(dir)).unwrap();
            fs::write(root.join(dir).join("lib.rs"), "pub fn value() {}\n").unwrap();
        }
        for manifest in [
            "Cargo.toml",
            "crates/core/Cargo.toml",
            "crates/host/Cargo.toml",
            "crates/server/Cargo.toml",
            "crates/cli/Cargo.toml",
        ] {
            fs::write(root.join(manifest), "[package]\nname = \"x\"\n").unwrap();
        }
        let first = source_fingerprint(root).unwrap();
        assert_eq!(first, source_fingerprint(root).unwrap());
        fs::write(
            root.join("crates/core/src/lib.rs"),
            "pub fn value() { 1 }\n",
        )
        .unwrap();
        let changed = source_fingerprint(root).unwrap();
        assert_ne!(first, changed);
        fs::write(
            root.join("crates/server/src/extra.rs"),
            "pub fn extra() {}\n",
        )
        .unwrap();
        let added = source_fingerprint(root).unwrap();
        assert_ne!(changed, added);
        fs::write(
            root.join("crates/cli/Cargo.toml"),
            "[package]\nname = \"y\"\n",
        )
        .unwrap();
        assert_ne!(added, source_fingerprint(root).unwrap());
        fs::remove_dir_all(root.join("crates/cli/src")).unwrap();
        assert!(source_fingerprint(root).is_err());
    }

    #[test]
    fn compiled_server_build_id_matches_repository_sources() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let repo_root = manifest.parent().and_then(Path::parent).unwrap();
        assert_eq!(source_fingerprint(repo_root).unwrap(), SERVER_BUILD_ID);
    }

    #[test]
    fn server_info_reports_build_and_build_file_lifecycle() {
        let home = tempfile::tempdir().unwrap();
        let running = RunningServer::start(home.path().to_path_buf()).unwrap();
        let client = Client::new(home.path().to_path_buf(), "info");
        let info = client.call("server_info", json!([])).unwrap();
        assert_eq!(info["buildId"], SERVER_BUILD_ID);
        assert_eq!(info["pid"], std::process::id());
        assert_eq!(info["busy"], false);
        assert_eq!(info["stopping"], false);
        let record: Value =
            serde_json::from_str(&fs::read_to_string(build_file(home.path())).unwrap()).unwrap();
        assert_eq!(record["buildId"], SERVER_BUILD_ID);
        assert_eq!(record["pid"], std::process::id());
        running.stop();
        assert!(!build_file(home.path()).exists());
        assert!(!socket_path(home.path()).exists());
    }

    #[test]
    fn busy_large_pushes_keep_control_responsive_and_deliver_final_state() {
        use dot_code_host::{Event, StoredEvent};
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let root = home.path().to_path_buf();
        let running = RunningServer::start(root.clone()).unwrap();
        let control = Client::new(root.clone(), "busy-control");
        control.call("refresh", json!([])).unwrap();
        let created_raw = control
            .call("create_session", json!([work.path().display().to_string()]))
            .unwrap();
        let created: Value = match &created_raw {
            Value::String(text) => serde_json::from_str(text).unwrap(),
            value => value.clone(),
        };
        assert_eq!(created["ok"], true);
        let id = created["id"].as_str().unwrap().to_string();
        assert!(
            control
                .call("select", json!([id.clone()]))
                .unwrap()
                .as_bool()
                .unwrap()
        );
        let observer = Client::new(root.clone(), "busy-observer");
        observer.call("refresh", json!([])).unwrap();
        assert!(
            observer
                .call("select", json!([id.clone()]))
                .unwrap()
                .as_bool()
                .unwrap()
        );
        {
            let core = lock_core(&running.server().core);
            let mut state = lock_state(&core.state);
            state.running.insert(id.clone());
            state.loading_sessions.insert(id.clone());
        }
        let mut subscription =
            Subscription::connect(root.clone(), "busy-observer".to_string()).unwrap();
        let initial = subscription.next_line().unwrap();
        assert!(initial.contains("\"type\":\"snapshot\""));
        let server = Arc::clone(running.server());
        let flood_id = id.clone();
        let (finalize_tx, finalize_rx) = std::sync::mpsc::channel();
        let flood = thread::spawn(move || {
            for index in 0..60u64 {
                let stored = StoredEvent {
                    seq: index + 1,
                    timestamp: String::new(),
                    event: Event::ReasoningDelta {
                        session_id: flood_id.clone(),
                        delta: format!("thinking-{index} {}", "z".repeat(1800)),
                    },
                };
                {
                    let core = lock_core(&server.core);
                    let mut state = lock_state(&core.state);
                    state.apply_stored(&flood_id, &stored, true);
                }
                thread::sleep(Duration::from_millis(5));
            }
            finalize_rx.recv().unwrap();
            let final_event = StoredEvent {
                seq: 61,
                timestamp: String::new(),
                event: Event::AssistantMessage {
                    session_id: flood_id.clone(),
                    text: "FINAL_BUSY_STATE".to_string(),
                },
            };
            {
                let core = lock_core(&server.core);
                let mut state = lock_state(&core.state);
                state.apply_stored(&flood_id, &final_event, false);
                state.running.clear();
                state.loading_sessions.clear();
                if let Some(meta) = state.sessions.iter_mut().find(|meta| meta.id == flood_id) {
                    meta.status = "completed".to_string();
                }
                state.bump();
            }
        });
        let mut worst = Duration::ZERO;
        for index in 0..24 {
            let started = Instant::now();
            control.call("refresh", json!([])).unwrap();
            worst = worst.max(started.elapsed());
            if index % 3 == 0 {
                let started = Instant::now();
                control.call("new_chat", json!([""])).unwrap();
                worst = worst.max(started.elapsed());
            }
            let started = Instant::now();
            assert!(
                control
                    .call("select", json!([id.clone()]))
                    .unwrap()
                    .as_bool()
                    .unwrap()
            );
            worst = worst.max(started.elapsed());
            thread::sleep(Duration::from_millis(12));
        }
        finalize_tx.send(()).unwrap();
        flood.join().unwrap();
        assert!(
            worst < Duration::from_millis(100),
            "control RPC stalled for {worst:?} during busy pushes"
        );
        let stop = subscription.stop_handle();
        let (sender, lines) = std::sync::mpsc::channel();
        let reader = thread::spawn(move || {
            while let Some(line) = subscription.next_line() {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        let final_line = loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(!remaining.is_zero(), "final busy state was not delivered");
            let line = lines
                .recv_timeout(remaining)
                .expect("final busy state push");
            let value: Value = serde_json::from_str(&line).unwrap();
            if value["snapshot"]["busy"] == false && line.contains("FINAL_BUSY_STATE") {
                break line;
            }
        };
        let final_snapshot: Value = serde_json::from_str(&final_line).unwrap();
        assert_eq!(final_snapshot["snapshot"]["status"], "completed");
        stop.store(true, Ordering::Relaxed);
        let _ = reader.join();
        running.stop();
    }

    #[test]
    fn shutdown_if_idle_refuses_busy_server_and_keeps_it_alive() {
        let home = tempfile::tempdir().unwrap();
        let running = RunningServer::start(home.path().to_path_buf()).unwrap();
        let client = Client::new(home.path().to_path_buf(), "busy");
        {
            let core = lock_core(&running.server().core);
            let mut state = lock_state(&core.state);
            state.running.insert("active-session".to_string());
        }
        let error = client.call("shutdown_if_idle", json!([])).unwrap_err();
        assert!(error.contains("busy"));
        assert!(error.contains("active-session"));
        assert!(!running.server().stopping.load(Ordering::Relaxed));
        let info = client.call("server_info", json!([])).unwrap();
        assert_eq!(info["busy"], true);
        {
            let core = lock_core(&running.server().core);
            let mut state = lock_state(&core.state);
            state.running.clear();
        }
        let response = client.call("shutdown_if_idle", json!([])).unwrap();
        assert_eq!(response["requested"], true);
        let deadline = Instant::now() + Duration::from_secs(2);
        while !running.server().stopping.load(Ordering::Relaxed) {
            assert!(Instant::now() < deadline, "server did not stop when idle");
            thread::sleep(Duration::from_millis(20));
        }
        running.stop();
    }

    #[test]
    fn shutdown_if_idle_stops_served_process_and_releases_socket_and_build_file() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().to_path_buf();
        let stop = Arc::new(AtomicBool::new(false));
        let serve_root = root.clone();
        let serve_stop = Arc::clone(&stop);
        let handle = thread::spawn(move || serve_with_stop(serve_root, Some(600_000), serve_stop));
        let deadline = Instant::now() + Duration::from_secs(2);
        while UnixStream::connect(socket_path(&root)).is_err() {
            assert!(Instant::now() < deadline, "server did not start");
            thread::sleep(Duration::from_millis(20));
        }
        let client = Client::new(root.clone(), "shutdown");
        let info = client.call("server_info", json!([])).unwrap();
        assert_eq!(info["buildId"], SERVER_BUILD_ID);
        assert!(build_file(&root).exists());
        let response = client.call("shutdown_if_idle", json!([])).unwrap();
        assert_eq!(response["requested"], true);
        let deadline = Instant::now() + Duration::from_secs(3);
        while socket_path(&root).exists() || build_file(&root).exists() {
            assert!(
                Instant::now() < deadline,
                "server did not release socket and build file"
            );
            thread::sleep(Duration::from_millis(20));
        }
        assert!(handle.join().unwrap().is_ok());
    }
}

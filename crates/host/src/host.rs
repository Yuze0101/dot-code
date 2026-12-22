use crate::attachment;
use crate::auth::AuthStore;
use crate::catalog::{context_window as catalog_context_window, reasoning_efforts_for};
use crate::changes::{self, ChangeTracker};
use crate::config::{Config, Connection};
use crate::error::HostError;
use crate::home::Home;
use crate::interaction::InteractionBroker;
use crate::magpie::{self, Gateway};
use crate::oauth;
use crate::permissions::{bash_denied, effective_bash_permission, PermissionEffect};
use crate::project::{initial_message, project_root};
use crate::rewind;
use crate::session_store::DiskContextStore;
use crate::session_store::{
    canonical_string, clean_title, context_image_count, find_session, fork_session, latest_for_cwd,
    new_session_dir, now_string, outputs_dir, save_session, try_load_session, EventLog,
    SessionLock, SessionMeta, StoredEvent,
};
use crate::trace::FileTraceSink;
use dot_code_core::agent::{Agent, AgentOptions};
use dot_code_core::cancel::CancelToken;
use dot_code_core::context::{
    developer_message, image_count, repair_open_calls, user_message_with_images, ContextFile,
    ContextStore, INTERRUPTED_TOOL_OUTPUT,
};
use dot_code_core::event::{
    ApprovalAction, ApprovalOutcome, ApprovalRequest, ApprovalResolution, Checkpoint,
    CheckpointFile, CheckpointStep, Event, QuestionOutcome, QuestionRequest, QuestionResponse,
    Usage,
};
use dot_code_core::images;
use dot_code_core::interaction::{ApprovalPolicy, UserInput};
use dot_code_core::pricing::price_for;
use dot_code_core::prompt::interactive_system_prompt;
use dot_code_core::provider::{build_provider, Provider, ProviderConfig, ProviderKind};
use dot_code_core::provider::{
    clamp_reasoning_effort, normalize_reasoning_effort, normalize_reasoning_efforts,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use uuid::Uuid;

#[derive(Clone, Debug)]
pub enum RunSelection {
    New,
    Continue,
    Resume(Option<String>),
}

#[derive(Clone, Debug)]
pub struct RunOptions {
    pub task: String,
    pub images: Vec<PathBuf>,
    pub cwd: PathBuf,
    pub selection: RunSelection,
    pub fork: bool,
    pub model: Option<String>,
    pub provider: Option<ProviderKind>,
    pub api_base: Option<String>,
    pub api_key_env: Option<String>,
    pub reasoning_effort: Option<String>,
    pub max_turns: Option<u32>,
    pub interactive: bool,
    pub cancel: CancelToken,
    pub steer: Option<Arc<Mutex<Vec<String>>>>,
    pub environment: Option<Vec<(String, String)>>,
}

#[derive(Clone, Debug)]
pub struct RunOutcome {
    pub session_id: String,
    pub status: String,
    pub reply: String,
    pub usage: Usage,
    pub cost_usd: Option<f64>,
    pub elapsed_ms: u64,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ApiLogin {
    pub service: String,
    pub api_key: String,
    pub default: bool,
    pub provider: Option<ProviderKind>,
    pub api_base: Option<String>,
    pub model: Option<String>,
    pub api_key_env: Option<String>,
}

#[derive(Clone)]
pub struct ConnectionDraft {
    pub connection: Option<String>,
    pub provider: ProviderKind,
    pub api_base: String,
    pub api_key_env: Option<String>,
    pub api_key: Option<String>,
    pub oauth: Option<String>,
    pub max_output_tokens: Option<u32>,
    pub request_timeout_s: Option<u64>,
    pub stream_timeout_s: Option<u64>,
    pub stream_idle_timeout_ms: Option<u64>,
    pub headers: BTreeMap<String, String>,
    pub request_extra: Option<Value>,
}

#[derive(Clone, Debug)]
pub struct LoginOutcome {
    pub service: String,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct OAuthOptions {
    pub default: bool,
    pub no_browser: bool,
    pub auth_base: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StatusReport {
    pub root: String,
    pub default_connection: Option<String>,
    pub connections: Vec<ConnectionStatus>,
    pub api_keys: Vec<String>,
    pub oauth: Vec<OAuthStatus>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConnectionStatus {
    pub name: String,
    pub provider: ProviderKind,
    pub api_base: String,
    pub model: String,
    pub api_key_env: Option<String>,
    pub credential: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OAuthStatus {
    pub service: String,
    pub email: Option<String>,
    pub account_id: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileInfo {
    pub name: String,
    pub label: String,
    pub built_in: bool,
    pub saved: bool,
    pub default: bool,
    pub provider: ProviderKind,
    pub api_base: String,
    pub model: String,
    pub default_model: Option<String>,
    pub api_key_env: Option<String>,
    pub credential: String,
    pub credential_kind: String,
    pub credential_ready: bool,
    pub oauth: bool,
    pub oauth_account: Option<String>,
    pub oauth_expires_at: Option<i64>,
    pub guidance: Option<String>,
    pub reasoning_effort: Option<String>,
    pub context_window: Option<u64>,
    pub max_output_tokens: Option<u32>,
    pub request_timeout_s: Option<u64>,
    pub stream_timeout_s: Option<u64>,
    pub stream_idle_timeout_ms: Option<u64>,
    pub request_max_retries: Option<u32>,
    pub stream_max_retries: Option<u32>,
    pub headers: BTreeMap<String, String>,
    pub request_extra: Option<Value>,
    pub models: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfo {
    pub cwd: String,
    pub root: String,
    pub branch: Option<String>,
    pub trusted: bool,
    pub exists: bool,
}

#[derive(Clone, Debug)]
pub struct TraceOptions {
    pub session: Option<String>,
    pub request: bool,
    pub verify: bool,
}

#[derive(Clone, Debug)]
pub struct TraceReport {
    pub session_id: String,
    pub text: String,
    pub verified: bool,
}

#[derive(Clone, Debug)]
enum MagpieMode {
    Disabled,
    Discover,
    Fixed(String),
}

#[derive(Clone, Debug, Default)]
struct MagpieCache {
    checked: Option<Instant>,
    gateway: Option<Gateway>,
}

type ModelEffortCache = Arc<Mutex<BTreeMap<(String, String), Vec<String>>>>;

#[derive(Clone, Debug)]
pub struct Host {
    pub(crate) home: Home,
    pub(crate) interactions: InteractionBroker,
    magpie_mode: MagpieMode,
    magpie_cache: Arc<Mutex<MagpieCache>>,
    model_efforts: ModelEffortCache,
}

struct RuntimeResolved {
    connection_name: Option<String>,
    connection: Connection,
    provider: Box<dyn Provider>,
    api_key_env: Option<String>,
}

impl Host {
    pub fn open() -> Result<Self, HostError> {
        let host = Self {
            home: Home::from_env(),
            interactions: InteractionBroker::default(),
            magpie_mode: MagpieMode::Discover,
            magpie_cache: Arc::new(Mutex::new(MagpieCache::default())),
            model_efforts: Arc::new(Mutex::new(BTreeMap::new())),
        };
        host.home.ensure()?;
        Ok(host)
    }

    pub fn at(root: PathBuf) -> Result<Self, HostError> {
        let host = Self {
            home: Home::at(root),
            interactions: InteractionBroker::default(),
            magpie_mode: MagpieMode::Disabled,
            magpie_cache: Arc::new(Mutex::new(MagpieCache::default())),
            model_efforts: Arc::new(Mutex::new(BTreeMap::new())),
        };
        host.home.ensure()?;
        Ok(host)
    }

    pub fn at_with_magpie(root: PathBuf, api_base: impl Into<String>) -> Result<Self, HostError> {
        let host = Self {
            home: Home::at(root),
            interactions: InteractionBroker::default(),
            magpie_mode: MagpieMode::Fixed(api_base.into()),
            magpie_cache: Arc::new(Mutex::new(MagpieCache::default())),
            model_efforts: Arc::new(Mutex::new(BTreeMap::new())),
        };
        host.home.ensure()?;
        Ok(host)
    }

    pub fn home(&self) -> &Home {
        &self.home
    }

    pub fn model_reasoning_efforts(&self, connection: Option<&str>, model: &str) -> Vec<String> {
        let key = (
            connection.unwrap_or_default().to_string(),
            model.trim().to_string(),
        );
        if let Some(levels) = self
            .model_efforts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&key)
        {
            return levels.clone();
        }
        reasoning_efforts_for(model)
    }

    pub(crate) fn remember_model_efforts(
        &self,
        connection: Option<&str>,
        model: &str,
        levels: Vec<String>,
    ) {
        let key = (
            connection.unwrap_or_default().to_string(),
            model.trim().to_string(),
        );
        self.model_efforts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(key, normalize_reasoning_efforts(levels));
    }

    pub(crate) fn validate_reasoning_effort(
        &self,
        connection: Option<&str>,
        model: &str,
        effort: Option<&str>,
    ) -> Result<Option<String>, HostError> {
        let Some(effort) = effort.and_then(normalize_reasoning_effort) else {
            return Ok(None);
        };
        let supported = self.model_reasoning_efforts(connection, model);
        if supported.is_empty() || !supported.contains(&effort) {
            let available = if supported.is_empty() {
                "none".to_string()
            } else {
                supported.join(", ")
            };
            return Err(HostError::message(format!(
                "reasoning effort {effort} is not supported by model {model}; supported: {available}"
            )));
        }
        Ok(Some(effort))
    }

    pub(crate) fn clamp_reasoning_effort(
        &self,
        connection: Option<&str>,
        model: &str,
        effort: Option<&str>,
    ) -> Option<String> {
        let effort = effort.and_then(normalize_reasoning_effort)?;
        let supported = self.model_reasoning_efforts(connection, model);
        clamp_reasoning_effort(&effort, &supported)
    }

    pub(crate) fn magpie_gateway(&self) -> Option<Gateway> {
        if matches!(self.magpie_mode, MagpieMode::Disabled) {
            return None;
        }
        let mut cache = self
            .magpie_cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(checked) = cache.checked {
            if checked.elapsed() < Duration::from_secs(2) {
                return cache.gateway.clone();
            }
        }
        let gateway = match &self.magpie_mode {
            MagpieMode::Disabled => None,
            MagpieMode::Discover => magpie::discover(),
            MagpieMode::Fixed(api_base) => magpie::probe(api_base),
        };
        cache.checked = Some(Instant::now());
        cache.gateway = gateway.clone();
        gateway
    }

    pub fn ensure_detected_default(&self) -> Result<bool, HostError> {
        let mut config = Config::load(&self.home)?;
        if config.default_connection.is_some() || !config.connections.is_empty() {
            return Ok(false);
        }
        let Some(gateway) = self.magpie_gateway() else {
            return Ok(false);
        };
        let Some(model) = gateway.first_model() else {
            return Ok(false);
        };
        config
            .connections
            .insert("magpie".to_string(), gateway.connection(model));
        config.default_connection = Some("magpie".to_string());
        config.save(&self.home)?;
        Ok(true)
    }

    pub(crate) fn resolve_named_connection(
        &self,
        config: &Config,
        name: &str,
    ) -> Result<Connection, HostError> {
        let mut connection = if let Some(connection) = config.connections.get(name) {
            connection.clone()
        } else if name == "magpie" {
            let gateway = self.magpie_gateway().ok_or_else(|| {
                HostError::message("Magpie gateway is not running or not detected.")
            })?;
            gateway.connection(gateway.first_model().unwrap_or_default())
        } else {
            crate::config::resolve_connection(config, name)?
        };
        if name == "magpie" {
            if let Some(gateway) = self.magpie_gateway() {
                connection.provider = ProviderKind::Chat;
                connection.api_base = gateway.api_base.clone();
                connection.api_key_env = None;
                connection.oauth = None;
                if connection.model.trim().is_empty() {
                    if let Some(model) = gateway.first_model() {
                        connection.model = model;
                    }
                }
            }
        }
        Ok(connection)
    }

    pub fn approval_policy(&self) -> Result<ApprovalPolicy, HostError> {
        Ok(Config::load(&self.home)?.approval_policy)
    }

    pub fn set_approval_policy(&self, policy: ApprovalPolicy) -> Result<(), HostError> {
        let mut config = Config::load(&self.home)?;
        config.approval_policy = policy;
        config.tool_permissions.remove("bash");
        config.save(&self.home)
    }

    pub fn run(
        &self,
        options: RunOptions,
        emit: &mut dyn FnMut(StoredEvent),
    ) -> Result<RunOutcome, HostError> {
        let image_inputs = options.images.len();
        if options.task.trim().is_empty() && image_inputs == 0 {
            return Err(HostError::message("task is empty"));
        }
        let task = if options.task.trim().is_empty() {
            if image_inputs == 1 {
                "(see the image)".to_string()
            } else {
                "(see the images)".to_string()
            }
        } else {
            options.task.clone()
        };
        let title_source = if options.task.trim().is_empty() {
            if image_inputs == 1 {
                "Image attachment"
            } else {
                "Image attachments"
            }
        } else {
            options.task.as_str()
        };
        if image_inputs > images::MAX_IMAGES {
            return Err(HostError::message(format!(
                "at most {} images can be attached to a session",
                images::MAX_IMAGES
            )));
        }
        let config = Config::load(&self.home)?;
        let mut auth = AuthStore::load(&self.home)?;
        let cwd = options
            .cwd
            .canonicalize()
            .unwrap_or_else(|_| options.cwd.clone());
        let mut attachments = Vec::with_capacity(image_inputs);
        for raw in &options.images {
            let path = if raw.is_absolute() {
                raw.clone()
            } else {
                cwd.join(raw)
            };
            attachments.push(attachment::prepare(&path)?);
        }
        let (meta, session_dir, fresh_context, resumed) = match &options.selection {
            RunSelection::New => {
                if options.fork {
                    return Err(HostError::message("--fork requires -c or --resume"));
                }
                let (id, dir) = new_session_dir(&self.home)?;
                (
                    SessionMeta::new(id, canonical_string(&cwd)),
                    dir,
                    true,
                    false,
                )
            }
            RunSelection::Continue => {
                let (meta, dir) = latest_for_cwd(&self.home, &cwd)?;
                if options.fork {
                    let (forked, forked_dir) = fork_session(&self.home, &meta)?;
                    (forked, forked_dir, false, true)
                } else {
                    (meta, dir, false, true)
                }
            }
            RunSelection::Resume(id) => {
                let (meta, dir) = if let Some(id) = id.as_deref().filter(|value| !value.is_empty())
                {
                    find_session(&self.home, id)?
                } else {
                    latest_for_cwd(&self.home, &cwd)?
                };
                if options.fork {
                    let (forked, forked_dir) = fork_session(&self.home, &meta)?;
                    (forked, forked_dir, false, true)
                } else {
                    (meta, dir, false, true)
                }
            }
        };
        let _lock = SessionLock::acquire(&session_dir, &meta.id)?;
        let mut meta = try_load_session(&session_dir)?.unwrap_or(meta);
        if !fresh_context && !attachments.is_empty() {
            if let Some(existing_images) = context_image_count(&session_dir) {
                if existing_images + attachments.len() > images::MAX_IMAGES {
                    return Err(HostError::message(format!(
                        "a session can contain at most {} images (existing {}, attached {})",
                        images::MAX_IMAGES,
                        existing_images,
                        attachments.len()
                    )));
                }
            }
        }
        let existing = if fresh_context { None } else { Some(&meta) };
        let resolved = self.resolve_runtime(&config, &mut auth, existing, &options)?;
        meta.connection = resolved.connection_name.clone();
        meta.provider = resolved.connection.provider;
        meta.model = resolved.connection.model.clone();
        meta.api_base = resolved.connection.api_base.clone();
        meta.api_key_env = resolved.api_key_env.clone();
        meta.reasoning_effort = resolved.connection.reasoning_effort.clone();
        let context_window = resolved
            .connection
            .context_window
            .or_else(|| catalog_context_window(&resolved.connection.model));
        meta.context_window = context_window;
        if fresh_context || (meta.user_turns == 0 && meta.title == "New chat") {
            meta.title = clean_title(title_source);
        }
        meta.status = "running".to_string();
        meta.updated_at = now_string();
        save_session(&session_dir, &meta)?;
        let mut startup_notes = Vec::new();
        let image_urls: Vec<String> = attachments
            .iter()
            .map(|attachment| attachment.data_url.clone())
            .collect();
        let checkpoint_id = format!("checkpoint-{}", Uuid::new_v4().simple());
        let checkpoint_title = clean_title(title_source);
        let git_backed = changes::repository_root(&cwd).is_some();
        let mut context_snapshot = None;
        if fresh_context {
            let trusted = config.project_trusted(&project_root(&cwd));
            let snapshot = ContextFile::empty();
            if git_backed {
                context_snapshot = Some(rewind::save_context_snapshot(
                    &session_dir,
                    &checkpoint_id,
                    &snapshot,
                )?);
            }
            let mut context = snapshot;
            context.items.push(user_message_with_images(
                &initial_message(&self.home, &cwd, &task, trusted),
                &image_urls,
            ));
            DiskContextStore::initialize(&session_dir, &context)?;
        } else {
            let mut store = DiskContextStore::new(&session_dir);
            let (mut context, restored) = store
                .reload_or_restore()
                .map_err(|error| HostError::message(format!("failed to load context: {error}")))?;
            if let Some(error) = restored {
                startup_notes.push(error.clone());
                context.items.push(developer_message(&format!(
                    "[harness] {error}; the last valid context was restored."
                )));
            }
            let repaired = repair_open_calls(&mut context.items, INTERRUPTED_TOOL_OUTPUT);
            if repaired > 0 {
                startup_notes.push(format!("closed {repaired} unfinished tool call(s)"));
                context.items.push(developer_message(&format!(
                    "[harness] {repaired} tool call(s) had no result because the turn stopped before they returned; each got an interrupted result."
                )));
            }
            let existing_images = image_count(&context.items);
            if existing_images + attachments.len() > images::MAX_IMAGES {
                return Err(HostError::message(format!(
                    "a session can contain at most {} images (existing {}, attached {})",
                    images::MAX_IMAGES,
                    existing_images,
                    attachments.len()
                )));
            }
            if git_backed {
                context_snapshot = Some(rewind::save_context_snapshot(
                    &session_dir,
                    &checkpoint_id,
                    &context,
                )?);
            }
            context
                .items
                .push(user_message_with_images(&task, &image_urls));
            store
                .save(&context)
                .map_err(|error| HostError::message(format!("failed to save context: {error}")))?;
        }
        let turn_number = meta.user_turns + 1;
        let mut log = EventLog::open(&session_dir)?;
        let session_event = log.append(Event::Session {
            session_id: meta.id.clone(),
            title: meta.title.clone(),
            cwd: meta.cwd.clone(),
            resumed,
        });
        emit(session_event);
        for message in startup_notes {
            let note = log.append(Event::Note {
                session_id: meta.id.clone(),
                message,
                error: false,
            });
            emit(note);
        }
        let user_images = attachments
            .iter()
            .map(|attachment| {
                let mut summary = attachment.summary.clone();
                summary.data_url = Some(attachment.data_url.clone());
                summary
            })
            .collect();
        let user_event = log.append(Event::UserMessage {
            session_id: meta.id.clone(),
            text: task.clone(),
            images: user_images,
            turn: Some(turn_number),
        });
        emit(user_event);
        let trace_sink = Arc::new(FileTraceSink::new(self.home.trace_dir().join(&meta.id))?);
        let absolute_session_dir = session_dir
            .canonicalize()
            .unwrap_or_else(|_| session_dir.clone());
        let progress_updates = meta
            .progress_updates
            .or(config.progress_updates)
            .unwrap_or(options.interactive);
        let instructions =
            interactive_system_prompt(&absolute_session_dir.join("context.json"), progress_updates);
        let bash_denied = bash_denied(&config);
        let effective_permission = effective_bash_permission(&config);
        let approval_policy = if bash_denied || options.interactive {
            match effective_permission {
                PermissionEffect::Allow => ApprovalPolicy::AllowAll,
                PermissionEffect::Ask | PermissionEffect::Deny => ApprovalPolicy::Ask,
            }
        } else {
            ApprovalPolicy::AllowAll
        };
        let agent_options = AgentOptions {
            session_id: meta.id.clone(),
            turn_number,
            prior_usage: meta.usage,
            cwd: cwd.clone(),
            instructions,
            provider: resolved.provider,
            context: Box::new(DiskContextStore::new(&session_dir)),
            outputs_dir: outputs_dir(&session_dir),
            max_steps: options.max_turns.unwrap_or(1000).max(1),
            request_max_retries: resolved
                .connection
                .request_max_retries
                .or(config.request_max_retries)
                .unwrap_or(4)
                .min(100),
            stream_max_retries: resolved
                .connection
                .stream_max_retries
                .or(config.stream_max_retries)
                .unwrap_or(5)
                .min(100),
            context_window,
            preview_bytes: 40_000,
            bash_default_timeout_s: config.bash_timeout_s.unwrap_or(120).clamp(1, 86_400),
            bash_max_timeout_s: 86_400,
            interactive: options.interactive,
            progress_updates,
            approval_policy,
            questions_enabled: options.interactive,
            max_cost_usd: config.max_cost_usd,
            shell_environment_policy: config.shell_environment_policy.clone(),
            environment: options.environment.clone(),
            price: price_for(&resolved.connection.model),
            trace: Some(trace_sink),
            steer: options.steer.clone(),
            retry_budget_s: config.retry_budget_s,
            unbounded_connection_retries: config.unbounded_connection_retries.unwrap_or(false),
        };
        let mut agent = Agent::new(agent_options)?;
        let mut tracker = ChangeTracker::start(&cwd, &session_dir, self.home.root());
        let checkpoint_tracking = tracker.is_some();
        let mut checkpoint_steps = Vec::new();
        let mut checkpoint_files = Vec::new();
        let result = {
            let mut callback = |event: Event| {
                let observed = match &event {
                    Event::ToolFinished {
                        call_id,
                        exit_code: Some(_),
                        ..
                    } => Some(call_id.clone()),
                    _ => None,
                };
                let stored = log.append(event);
                emit(stored);
                if let (Some(call_id), Some(tracker)) = (observed, tracker.as_mut()) {
                    if let Some(changes) = tracker.observe(&meta.id, &call_id) {
                        if let Event::Changes {
                            step,
                            call_id,
                            patch_path,
                            files,
                            ..
                        } = &changes
                        {
                            checkpoint_steps.push(CheckpointStep {
                                step: *step,
                                call_id: call_id.clone(),
                                patch_path: patch_path.clone(),
                            });
                            checkpoint_files.extend(files.iter().map(|file| CheckpointFile {
                                step: *step,
                                path: file.path.clone(),
                                status: file.status,
                                added: file.added,
                                removed: file.removed,
                                binary: file.binary,
                            }));
                        }
                        let stored = log.append(changes);
                        emit(stored);
                    }
                }
            };
            let mut input = HostInput {
                interactions: self.interactions.clone(),
                session_id: meta.id.clone(),
                deny_bash: bash_denied,
            };
            agent.run_turn(&options.cancel, &mut callback, &mut input)
        };
        let mut checkpoint_written = false;
        if checkpoint_tracking && (result.is_ok() || !checkpoint_steps.is_empty()) {
            let file_count = checkpoint_files
                .iter()
                .map(|file| file.path.as_str())
                .collect::<BTreeSet<_>>()
                .len() as u32;
            let turn_status = match &result {
                Ok(outcome) => outcome.status.clone(),
                Err(_) => "error".to_string(),
            };
            let checkpoint = Checkpoint {
                id: checkpoint_id.clone(),
                turn: turn_number,
                title: checkpoint_title,
                created_at: now_string(),
                turn_status,
                steps: checkpoint_steps,
                files: checkpoint_files,
                file_count,
                context_path: context_snapshot.clone(),
            };
            let stored = log.append(Event::CheckpointCreated {
                session_id: meta.id.clone(),
                checkpoint,
            });
            emit(stored);
            checkpoint_written = true;
        }
        if !checkpoint_written && context_snapshot.is_some() {
            rewind::remove_context_snapshot(&session_dir, &checkpoint_id);
        }
        match result {
            Ok(outcome) => {
                meta.status = outcome.status.clone();
                meta.updated_at = now_string();
                meta.user_turns += 1;
                meta.usage.add_assign(outcome.usage);
                meta.last_elapsed_ms = outcome.elapsed_ms;
                if let Some(cost) = outcome.cost_usd {
                    meta.cost_usd = Some(meta.cost_usd.unwrap_or(0.0) + cost);
                }
                save_session(&session_dir, &meta)?;
                if let Some(error) = log.write_error() {
                    return Err(HostError::message(format!(
                        "failed to write the session event log: {error}"
                    )));
                }
                Ok(RunOutcome {
                    session_id: meta.id,
                    status: outcome.status,
                    reply: outcome.reply,
                    usage: outcome.usage,
                    cost_usd: outcome.cost_usd,
                    elapsed_ms: outcome.elapsed_ms,
                    error: outcome.error,
                })
            }
            Err(error) => {
                let message = error.to_string();
                let stored = log.append(Event::Error {
                    session_id: meta.id.clone(),
                    message: message.clone(),
                });
                emit(stored);
                meta.status = "error".to_string();
                meta.updated_at = now_string();
                meta.user_turns += 1;
                let _ = save_session(&session_dir, &meta);
                Err(HostError::Agent(error))
            }
        }
    }

    pub(crate) fn provider_config(
        &self,
        connection: &Connection,
        auth: &mut AuthStore,
    ) -> Result<ProviderConfig, HostError> {
        let api_key = if let Some(oauth_service) = connection.oauth.as_deref() {
            Some(oauth::access_token(&self.home, auth, oauth_service, false)?)
        } else if let Some(env_name) = connection
            .api_key_env
            .as_deref()
            .filter(|name| !name.is_empty())
        {
            let env_value = std::env::var(env_name)
                .ok()
                .filter(|value| !value.is_empty());
            let key = env_value
                .or_else(|| auth.api_key(env_name).map(ToString::to_string))
                .ok_or_else(|| {
                    HostError::message(format!(
                        "no credential for {env_name}; run `dot-code login` or export {env_name}"
                    ))
                })?;
            Some(key)
        } else {
            None
        };
        let config = Config::load(&self.home).ok();
        let stream_idle_timeout_ms = connection.stream_idle_timeout_ms.or_else(|| {
            config
                .as_ref()
                .and_then(|config| config.stream_idle_timeout_ms)
        });
        Ok(ProviderConfig {
            kind: connection.provider,
            model: connection.model.clone(),
            api_base: if connection.api_base.is_empty() {
                connection.provider.default_api_base().to_string()
            } else {
                connection.api_base.clone()
            },
            api_key,
            headers: connection.headers.clone(),
            max_output_tokens: connection.max_output_tokens,
            reasoning_effort: connection.reasoning_effort.clone(),
            request_timeout: Duration::from_secs(connection.request_timeout_s.unwrap_or(60)),
            stream_timeout: stream_idle_timeout_ms
                .map(Duration::from_millis)
                .unwrap_or_else(|| Duration::from_secs(connection.stream_timeout_s.unwrap_or(300))),
            extra: connection.request_extra.clone(),
        })
    }

    fn resolve_runtime(
        &self,
        config: &Config,
        auth: &mut AuthStore,
        existing: Option<&SessionMeta>,
        options: &RunOptions,
    ) -> Result<RuntimeResolved, HostError> {
        let (connection_name, mut connection) = if let Some(meta) = existing {
            let name = meta.connection.clone();
            let mut connection = name
                .as_ref()
                .and_then(|name| config.connections.get(name))
                .cloned()
                .unwrap_or_else(|| {
                    Connection::new(
                        meta.provider,
                        if meta.api_base.is_empty() {
                            meta.provider.default_api_base().to_string()
                        } else {
                            meta.api_base.clone()
                        },
                        meta.model.clone(),
                    )
                });
            if !meta.api_base.is_empty() {
                connection.api_base = meta.api_base.clone();
            }
            if !meta.model.is_empty() {
                connection.model = meta.model.clone();
            }
            connection.provider = meta.provider;
            connection.api_key_env = meta.api_key_env.clone();
            connection.reasoning_effort = meta.reasoning_effort.clone();
            (name, connection)
        } else if let Some((name, connection)) = config.select_default() {
            (Some(name), connection)
        } else if let (Some(provider), Some(api_base), Some(model)) = (
            options.provider,
            options.api_base.clone(),
            options.model.clone(),
        ) {
            (None, Connection::new(provider, api_base, model))
        } else if let Some(gateway) = self.magpie_gateway() {
            let model = gateway
                .first_model()
                .ok_or_else(|| HostError::message("Magpie gateway exposes no models"))?;
            (Some("magpie".to_string()), gateway.connection(model))
        } else {
            return Err(HostError::message(
                "no connection configured; run `dot-code login` or pass --provider, --api-base, and --model",
            ));
        };
        let base_provider = connection.provider;
        let base_api_base = connection.api_base.clone();
        if let Some(provider) = options.provider {
            connection.provider = provider;
        }
        if let Some(api_base) = &options.api_base {
            connection.api_base = api_base.clone();
        }
        if let Some(model) = &options.model {
            connection.model = model.clone();
        }
        if let Some(api_key_env) = &options.api_key_env {
            connection.api_key_env = Some(api_key_env.clone());
        }
        if (connection.provider != base_provider || connection.api_base != base_api_base)
            && (options.provider.is_some() || options.api_base.is_some())
        {
            connection.oauth = None;
        }
        if connection.api_base.trim().is_empty() {
            connection.api_base = connection.provider.default_api_base().to_string();
        }
        if connection.model.trim().is_empty() {
            return Err(HostError::message("no model selected; pass --model"));
        }
        connection.reasoning_effort = match options.reasoning_effort.as_deref() {
            Some(effort) => self.validate_reasoning_effort(
                connection_name.as_deref(),
                &connection.model,
                Some(effort),
            )?,
            None => self.clamp_reasoning_effort(
                connection_name.as_deref(),
                &connection.model,
                connection.reasoning_effort.as_deref(),
            ),
        };
        let api_key_env = connection.api_key_env.clone();
        let provider_config = self.provider_config(&connection, auth)?;
        let provider = build_provider(&provider_config).map_err(|error| {
            HostError::message(format!("failed to configure provider: {}", error.message))
        })?;
        Ok(RuntimeResolved {
            connection_name,
            connection,
            provider,
            api_key_env,
        })
    }
}

struct HostInput {
    interactions: InteractionBroker,
    session_id: String,
    deny_bash: bool,
}

impl UserInput for HostInput {
    fn approve(
        &mut self,
        request: ApprovalRequest,
        cancel: &CancelToken,
        emit: &mut dyn FnMut(Event),
    ) -> ApprovalResolution {
        if self.deny_bash && request.tool == "bash" {
            emit(Event::Note {
                session_id: self.session_id.clone(),
                message: "Bash is disabled by the tool permission policy.".to_string(),
                error: true,
            });
            return ApprovalResolution {
                request_id: request.id.clone(),
                outcome: ApprovalOutcome::Denied,
                option_id: request
                    .options
                    .iter()
                    .find(|option| option.action == ApprovalAction::Deny)
                    .map(|option| option.id.clone()),
                note: Some("Bash is disabled by the tool permission policy.".to_string()),
            };
        }
        if let Err(error) = self
            .interactions
            .register_approval(&self.session_id, request.clone())
        {
            emit(Event::Note {
                session_id: self.session_id.clone(),
                message: format!("approval could not be requested: {error}"),
                error: true,
            });
            return ApprovalResolution {
                request_id: request.id.clone(),
                outcome: ApprovalOutcome::Denied,
                option_id: request
                    .options
                    .iter()
                    .find(|option| option.action == ApprovalAction::Deny)
                    .map(|option| option.id.clone()),
                note: Some(error),
            };
        }
        emit(Event::ApprovalRequested {
            session_id: self.session_id.clone(),
            request: request.clone(),
        });
        let resolution = self.interactions.wait_approval(&request.id, cancel);
        emit(Event::ApprovalResolved {
            session_id: self.session_id.clone(),
            resolution: resolution.clone(),
        });
        self.interactions
            .finish_approval(&self.session_id, resolution.clone());
        resolution
    }

    fn ask(
        &mut self,
        request: QuestionRequest,
        cancel: &CancelToken,
        emit: &mut dyn FnMut(Event),
    ) -> QuestionResponse {
        if let Err(error) = self
            .interactions
            .register_question(&self.session_id, request.clone())
        {
            emit(Event::Note {
                session_id: self.session_id.clone(),
                message: format!("question could not be requested: {error}"),
                error: true,
            });
            return QuestionResponse {
                request_id: request.id.clone(),
                outcome: QuestionOutcome::Cancelled,
                answers: Vec::new(),
            };
        }
        emit(Event::QuestionRequested {
            session_id: self.session_id.clone(),
            request: request.clone(),
        });
        let response = self.interactions.wait_question(&request.id, cancel);
        emit(Event::QuestionResolved {
            session_id: self.session_id.clone(),
            response: response.clone(),
        });
        self.interactions
            .finish_question(&self.session_id, response.clone());
        response
    }
}

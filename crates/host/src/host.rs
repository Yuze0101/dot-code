use crate::attachment;
use crate::auth::AuthStore;
use crate::catalog::{preset, reasoning_efforts_for};
use crate::changes::ChangeTracker;
use crate::config::{
    preset_connection, resolve_context_window, Config, Connection, ContextWindowSource,
    ModelMetadata,
};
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
    canonical_string, clean_model_title, clean_title, find_session, fork_session, latest_for_cwd,
    new_session_dir, now_string, outputs_dir, read_events, save_session, try_load_session,
    EventLog, SessionLock, SessionMeta, StoredEvent,
};
use crate::trace::FileTraceSink;
use base64::Engine as _;
use dot_code_core::agent::{Agent, AgentOptions, SteerInput};
use dot_code_core::cancel::CancelToken;
use dot_code_core::context::{
    developer_message, function_calls, repair_open_calls, user_message, user_message_with_images,
    ContextFile, ContextStore, INTERRUPTED_TOOL_OUTPUT,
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
use dot_code_core::provider::{
    build_provider, Provider, ProviderConfig, ProviderKind, ProviderRequest,
};
use dot_code_core::provider::{
    clamp_reasoning_effort, normalize_reasoning_effort, normalize_reasoning_efforts,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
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
    pub steer: Option<Arc<Mutex<Vec<SteerInput>>>>,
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
type ModelMetadataCache = Arc<Mutex<BTreeMap<(String, String), ModelMetadata>>>;

#[derive(Clone, Debug)]
pub struct Host {
    pub(crate) home: Home,
    pub(crate) interactions: InteractionBroker,
    magpie_mode: MagpieMode,
    magpie_cache: Arc<Mutex<MagpieCache>>,
    model_efforts: ModelEffortCache,
    model_metadata: ModelMetadataCache,
}

const AUTO_TITLE_PROMPT: &str = "You name conversations. Given the start of one, reply with a title for it and nothing else: at most six words, in the language the person writes in, without quotes, Markdown or a full stop. Do not call a tool.";

fn auto_title_input(events: &[StoredEvent]) -> Option<String> {
    let mut asked = None;
    let mut said = None;
    let mut seen_user = false;
    for stored in events {
        match &stored.event {
            Event::UserMessage { text, images, .. } if !seen_user => {
                seen_user = true;
                let trimmed = text.trim();
                if !trimmed.is_empty() && !matches!(trimmed, "(see the image)" | "(see the images)")
                {
                    asked = Some(trimmed.to_string());
                } else if !images.is_empty() {
                    asked = Some(if images.len() == 1 {
                        "Image attachment".to_string()
                    } else {
                        "Image attachments".to_string()
                    });
                } else if !trimmed.is_empty() {
                    asked = Some(trimmed.to_string());
                }
            }
            Event::AssistantMessage { text, .. } if said.is_none() => {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    said = Some(trimmed.to_string());
                }
            }
            _ => {}
        }
    }
    let asked = asked?;
    let asked: String = asked.chars().take(2000).collect();
    let mut input = format!("The person wrote:\n{asked}");
    if let Some(said) = said {
        let said: String = said.chars().take(1000).collect();
        input.push_str("\n\nThe reply began:\n");
        input.push_str(&said);
    }
    Some(input)
}

pub(crate) fn session_connection(
    config: &Config,
    meta: &SessionMeta,
) -> Result<Connection, HostError> {
    let mut connection = if let Some(name) = meta.connection.as_deref() {
        if let Some(connection) = config.connections.get(name) {
            connection.clone()
        } else if let Some(profile) = preset(name) {
            preset_connection(
                profile,
                (!meta.model.is_empty()).then_some(meta.model.as_str()),
            )
        } else {
            Connection::new(
                meta.provider,
                if meta.api_base.is_empty() {
                    meta.provider.default_api_base().to_string()
                } else {
                    meta.api_base.clone()
                },
                meta.model.clone(),
            )
        }
    } else if let Some((_, connection)) = config.select_default() {
        connection
    } else {
        Connection::new(
            meta.provider,
            if meta.api_base.is_empty() {
                meta.provider.default_api_base().to_string()
            } else {
                meta.api_base.clone()
            },
            meta.model.clone(),
        )
    };
    if !meta.api_base.is_empty() {
        connection.api_base = meta.api_base.clone();
    }
    if !meta.model.is_empty() {
        connection.model = meta.model.clone();
    }
    connection.provider = meta.provider;
    connection.api_key_env = meta.api_key_env.clone();
    connection.reasoning_effort = meta.reasoning_effort.clone();
    if connection.api_base.trim().is_empty() {
        connection.api_base = connection.provider.default_api_base().to_string();
    }
    if connection.model.trim().is_empty() {
        return Err(HostError::message("no model selected for this session"));
    }
    Ok(connection)
}

struct RuntimeResolved {
    connection_name: Option<String>,
    connection: Connection,
    provider: Box<dyn Provider>,
    api_key_env: Option<String>,
    context_window: Option<u64>,
    context_window_source: Option<ContextWindowSource>,
}

impl Host {
    pub fn open() -> Result<Self, HostError> {
        let host = Self {
            home: Home::from_env(),
            interactions: InteractionBroker::default(),
            magpie_mode: MagpieMode::Discover,
            magpie_cache: Arc::new(Mutex::new(MagpieCache::default())),
            model_efforts: Arc::new(Mutex::new(BTreeMap::new())),
            model_metadata: Arc::new(Mutex::new(BTreeMap::new())),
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
            model_metadata: Arc::new(Mutex::new(BTreeMap::new())),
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
            model_metadata: Arc::new(Mutex::new(BTreeMap::new())),
        };
        host.home.ensure()?;
        Ok(host)
    }

    pub fn home(&self) -> &Home {
        &self.home
    }

    pub fn model_reasoning_efforts(&self, connection: Option<&str>, model: &str) -> Vec<String> {
        let model = model.trim();
        let config = Config::load(&self.home).ok();
        let name = self.effective_connection_name(config.as_ref(), connection);
        let metadata = self.model_metadata_for(name.as_deref(), None, model);
        if let Some(levels) = metadata.reasoning_efforts {
            return levels;
        }
        let mut names = vec![connection.unwrap_or_default().to_string()];
        if let Some(name) = name {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let cache = self
            .model_efforts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for key_name in names {
            if let Some(levels) = cache.get(&(key_name, model.to_string())) {
                return levels.clone();
            }
        }
        drop(cache);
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

    pub(crate) fn remember_model_metadata(
        &self,
        connection: Option<&str>,
        model: &str,
        metadata: ModelMetadata,
    ) {
        let key = (
            connection.unwrap_or_default().to_string(),
            model.trim().to_string(),
        );
        let mut cache = self
            .model_metadata
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if metadata.is_empty() {
            cache.remove(&key);
        } else {
            cache.insert(key, metadata);
        }
    }

    fn cached_model_metadata(
        &self,
        connection: Option<&str>,
        model: &str,
    ) -> Option<ModelMetadata> {
        self.model_metadata
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&(
                connection.unwrap_or_default().to_string(),
                model.trim().to_string(),
            ))
            .cloned()
    }

    fn effective_connection_name(
        &self,
        config: Option<&Config>,
        connection: Option<&str>,
    ) -> Option<String> {
        if let Some(name) = connection.map(str::trim).filter(|name| !name.is_empty()) {
            return Some(name.to_string());
        }
        if let Some(name) = config
            .and_then(Config::select_default)
            .map(|(name, _)| name)
        {
            return Some(name);
        }
        self.magpie_gateway()
            .filter(|gateway| !gateway.models.is_empty())
            .map(|_| "magpie".to_string())
    }

    fn model_metadata_for(
        &self,
        connection: Option<&str>,
        connection_config: Option<&Connection>,
        model: &str,
    ) -> ModelMetadata {
        let model = model.trim();
        let config = Config::load(&self.home).ok();
        let name = self.effective_connection_name(config.as_ref(), connection);
        if name.as_deref() == Some("magpie") {
            if let Some(gateway) = self.magpie_gateway() {
                if let Some(live) = gateway.metadata_for(model) {
                    return live;
                }
            }
        }
        let mut metadata = ModelMetadata::default();
        if let Some(cached) = self.cached_model_metadata(name.as_deref(), model) {
            metadata.merge_from(&cached);
        }
        if let Some(config) = config.as_ref() {
            if let Some(name) = name.as_deref() {
                if let Some(saved) = config
                    .model_metadata
                    .get(name)
                    .and_then(|models| models.get(model))
                {
                    metadata.merge_from(saved);
                }
            }
        }
        if let Some(connection_config) = connection_config {
            if let Some(embedded) = connection_config.model_metadata.get(model) {
                metadata.merge_from(embedded);
            }
        }
        metadata
    }

    pub(crate) fn resolve_connection_window(
        &self,
        connection_name: Option<&str>,
        connection: &Connection,
    ) -> (Option<u64>, Option<ContextWindowSource>) {
        let metadata =
            self.model_metadata_for(connection_name, Some(connection), &connection.model);
        resolve_context_window(
            connection.context_window,
            Some(&metadata),
            &connection.model,
        )
    }

    pub fn context_window_for_model(&self, connection: Option<&str>, model: &str) -> Option<u64> {
        let config = Config::load(&self.home).ok();
        let name = self.effective_connection_name(config.as_ref(), connection);
        let mut resolved = name
            .as_deref()
            .and_then(|name| {
                config
                    .as_ref()
                    .and_then(|config| self.resolve_named_connection(config, name).ok())
            })
            .unwrap_or_else(|| Connection::new(ProviderKind::Chat, String::new(), model.trim()));
        resolved.model = model.trim().to_string();
        self.resolve_connection_window(name.as_deref(), &resolved).0
    }

    pub(crate) fn session_window(
        &self,
        config: &Config,
        meta: &SessionMeta,
    ) -> (Option<u64>, Option<ContextWindowSource>) {
        let name = meta
            .connection
            .clone()
            .or_else(|| config.select_default().map(|(name, _)| name));
        let connection = match session_connection(config, meta) {
            Ok(connection) => connection,
            Err(_) => return (meta.context_window, meta.context_window_source),
        };
        self.resolve_connection_window(name.as_deref(), &connection)
    }

    pub(crate) fn refresh_session_window(&self, config: &Config, meta: &mut SessionMeta) -> bool {
        let (window, source) = self.session_window(config, meta);
        if meta.context_window == window && meta.context_window_source == source {
            return false;
        }
        meta.context_window = window;
        meta.context_window_source = source;
        true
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
                gateway.apply_metadata(&mut connection);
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

    pub fn stage_retry_image(&self, name: &str, data_url: &str) -> Result<PathBuf, HostError> {
        let encoded = data_url
            .split_once(',')
            .map(|(_, data)| data)
            .filter(|_| data_url.starts_with("data:"))
            .ok_or_else(|| HostError::message("retry image is missing its data URL"))?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded.as_bytes())
            .map_err(|error| HostError::message(format!("retry image is invalid: {error}")))?;
        let extension = if data_url.starts_with("data:image/jpeg") {
            "jpg"
        } else if data_url.starts_with("data:image/gif") {
            "gif"
        } else if data_url.starts_with("data:image/webp") {
            "webp"
        } else {
            "png"
        };
        let dir = self.home.root().join("tmp").join("retry");
        crate::home::ensure_dir(&dir, true)?;
        let digest = Sha256::digest(&bytes);
        let key: String = digest
            .iter()
            .take(8)
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let stem: String = name
            .chars()
            .map(|value| {
                if value.is_ascii_alphanumeric() || matches!(value, '.' | '_' | '-') {
                    value
                } else {
                    '_'
                }
            })
            .take(40)
            .collect();
        let path = dir.join(format!("{key}-{stem}.{extension}"));
        if !path.is_file() {
            crate::home::write_atomic(&path, &bytes, true)?;
        }
        Ok(path)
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
                "at most {} images can be attached to a message",
                images::MAX_IMAGES
            )));
        }
        let config = Config::load(&self.home)?;
        let mut auth = AuthStore::load(&self.home)?;
        let cwd = options
            .cwd
            .canonicalize()
            .unwrap_or_else(|_| options.cwd.clone());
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
        let existing = if fresh_context { None } else { Some(&meta) };
        let resolved = self.resolve_runtime(&config, &mut auth, existing, &options)?;
        let image_budget = resolved
            .connection
            .image_max_bytes
            .map(|limit| (limit as usize).clamp(images::MIN_OUTPUT_BYTES, images::MAX_OUTPUT_BYTES))
            .unwrap_or(images::MAX_OUTPUT_BYTES);
        let mut attachments = Vec::with_capacity(image_inputs);
        for raw in &options.images {
            let path = if raw.is_absolute() {
                raw.clone()
            } else {
                cwd.join(raw)
            };
            attachments.push(attachment::prepare(&path, image_budget)?);
        }
        meta.connection = resolved.connection_name.clone();
        meta.provider = resolved.connection.provider;
        meta.model = resolved.connection.model.clone();
        meta.api_base = resolved.connection.api_base.clone();
        meta.api_key_env = resolved.api_key_env.clone();
        meta.reasoning_effort = resolved.connection.reasoning_effort.clone();
        let context_window = resolved.context_window;
        meta.context_window = context_window;
        meta.context_window_source = resolved.context_window_source;
        if !meta.title_user_set
            && (fresh_context || (meta.user_turns == 0 && meta.title == "New chat"))
        {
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
        let context_snapshot;
        if fresh_context {
            let trusted = config.project_trusted(&project_root(&cwd));
            let snapshot = ContextFile::empty();
            context_snapshot = Some(rewind::save_context_snapshot(
                &session_dir,
                &checkpoint_id,
                &snapshot,
            )?);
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
            context_snapshot = Some(rewind::save_context_snapshot(
                &session_dir,
                &checkpoint_id,
                &context,
            )?);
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
        if result.is_ok() || !checkpoint_steps.is_empty() || context_snapshot.is_some() {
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

    pub fn auto_title_session(&self, session_id: &str) -> Result<Option<String>, HostError> {
        let (_, dir) = find_session(&self.home, session_id)?;
        let Ok(claim_lock) = SessionLock::acquire_existing(&dir, session_id) else {
            return Ok(None);
        };
        let mut meta = match try_load_session(&dir) {
            Ok(Some(meta)) => meta,
            _ => return Ok(None),
        };
        if !meta.title_auto_enabled || meta.title_auto_attempted || meta.title_user_set {
            return Ok(None);
        }
        let events = read_events(&dir)?;
        let input = auto_title_input(&events);
        meta.title_auto_attempted = true;
        save_session(&dir, &meta)?;
        drop(claim_lock);
        let Some(input) = input else {
            return Ok(None);
        };
        let config = Config::load(&self.home)?;
        let mut connection = match session_connection(&config, &meta) {
            Ok(connection) => connection,
            Err(_) => return Ok(None),
        };
        let supported = self.model_reasoning_efforts(meta.connection.as_deref(), &connection.model);
        connection.reasoning_effort = if supported.iter().any(|level| level == "low") {
            Some("low".to_string())
        } else {
            None
        };
        let mut auth = AuthStore::load(&self.home)?;
        let provider_config = match self.provider_config(&connection, &mut auth) {
            Ok(config) => config,
            Err(_) => return Ok(None),
        };
        let provider = match build_provider(&provider_config) {
            Ok(provider) => provider,
            Err(_) => return Ok(None),
        };
        let items = vec![user_message(&input)];
        let cancel = CancelToken::new();
        let request = ProviderRequest {
            instructions: AUTO_TITLE_PROMPT,
            items: &items,
            tool: None,
            trace: None,
            cancel: &cancel,
        };
        let output = match provider.complete(&request, &mut |_| {}) {
            Ok(output) => output,
            Err(_) => return Ok(None),
        };
        if output.refused.is_some()
            || output.truncated.is_some()
            || !function_calls(&output.items).is_empty()
        {
            return Ok(None);
        }
        let Some(title) = clean_model_title(&output.text) else {
            return Ok(None);
        };
        let Ok(lock) = SessionLock::acquire_existing(&dir, &meta.id) else {
            return Ok(None);
        };
        let mut meta = match try_load_session(&dir) {
            Ok(Some(meta)) => meta,
            _ => return Ok(None),
        };
        if meta.title_user_set || !meta.title_auto_enabled || !meta.title_auto_attempted {
            return Ok(None);
        }
        meta.title = title.clone();
        if save_session(&dir, &meta).is_err() {
            return Ok(None);
        }
        drop(lock);
        Ok(Some(title))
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
        let (context_window, context_window_source) =
            self.resolve_connection_window(connection_name.as_deref(), &connection);
        let provider_config = self.provider_config(&connection, auth)?;
        let provider = build_provider(&provider_config).map_err(|error| {
            HostError::message(format!("failed to configure provider: {}", error.message))
        })?;
        Ok(RuntimeResolved {
            connection_name,
            connection,
            provider,
            api_key_env,
            context_window,
            context_window_source,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session_store::clean_title;
    use dot_code_core::images::ImageSummary;
    use serde_json::json;
    use std::fs;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    enum FakeReply {
        Sse(String),
        Error,
    }

    struct FakeServer {
        api_base: String,
        requests: Arc<Mutex<Vec<String>>>,
        stop: Arc<AtomicBool>,
        handle: Option<JoinHandle<()>>,
    }

    impl FakeServer {
        fn start(responder: impl Fn(&str, usize) -> FakeReply + Send + Sync + 'static) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let address = listener.local_addr().unwrap();
            let requests = Arc::new(Mutex::new(Vec::new()));
            let accepted = Arc::new(AtomicUsize::new(0));
            let stop = Arc::new(AtomicBool::new(false));
            let thread_requests = Arc::clone(&requests);
            let thread_accepted = Arc::clone(&accepted);
            let thread_stop = Arc::clone(&stop);
            let handle = thread::spawn(move || {
                while !thread_stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            let _ = stream.set_nonblocking(false);
                            let body = read_request(&mut stream);
                            let index = thread_accepted.fetch_add(1, Ordering::Relaxed);
                            thread_requests.lock().unwrap().push(body.clone());
                            let reply = responder(&body, index);
                            let response = match reply {
                                FakeReply::Sse(body) => format!(
                                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                    body.len(),
                                    body
                                ),
                                FakeReply::Error => {
                                    let body =
                                        json!({"error": {"message": "server failed"}}).to_string();
                                    format!(
                                        "HTTP/1.1 500 Internal Server Error\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                        body.len(),
                                        body
                                    )
                                }
                            };
                            let _ = stream.write_all(response.as_bytes());
                            let _ = stream.flush();
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(2));
                        }
                        Err(_) => break,
                    }
                }
            });
            Self {
                api_base: format!("http://{address}/v1"),
                requests,
                stop,
                handle: Some(handle),
            }
        }

        fn request_bodies(&self) -> Vec<String> {
            self.requests.lock().unwrap().clone()
        }

        fn finish(mut self) -> Vec<String> {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(handle) = self.handle.take() {
                handle.join().unwrap();
            }
            self.request_bodies()
        }
    }

    impl Drop for FakeServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    fn read_request(stream: &mut TcpStream) -> String {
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

    fn sse_text(text: &str) -> FakeReply {
        let delta = json!({"type": "response.output_text.delta", "delta": text});
        let completed = json!({
            "type": "response.completed",
            "response": {
                "output": [],
                "usage": {"input_tokens": 5, "output_tokens": 2}
            }
        });
        FakeReply::Sse(format!(
            "event: response.output_text.delta\ndata: {delta}\n\nevent: response.completed\ndata: {completed}\n\n"
        ))
    }

    fn sse_empty() -> FakeReply {
        let completed = json!({
            "type": "response.completed",
            "response": {
                "output": [],
                "usage": {"input_tokens": 5, "output_tokens": 0}
            }
        });
        FakeReply::Sse(format!("event: response.completed\ndata: {completed}\n\n"))
    }

    fn sse_refusal() -> FakeReply {
        let refusal = json!({"type": "response.refusal.delta", "delta": "No"});
        let completed = json!({
            "type": "response.completed",
            "response": {
                "output": [],
                "refusal": "No",
                "usage": {"input_tokens": 5, "output_tokens": 2}
            }
        });
        FakeReply::Sse(format!(
            "event: response.refusal.delta\ndata: {refusal}\n\nevent: response.completed\ndata: {completed}\n\n"
        ))
    }

    fn sse_truncated() -> FakeReply {
        let incomplete = json!({
            "type": "response.incomplete",
            "response": {
                "output": [],
                "incomplete_details": {"reason": "max_output_tokens"},
                "usage": {"input_tokens": 5, "output_tokens": 2}
            }
        });
        FakeReply::Sse(format!(
            "event: response.incomplete\ndata: {incomplete}\n\n"
        ))
    }

    fn sse_tool_call() -> FakeReply {
        let delta = json!({"type": "response.output_text.delta", "delta": "Title"});
        let item = json!({
            "type": "function_call",
            "call_id": "call_title",
            "name": "bash",
            "arguments": "{\"command\":\"ls\"}"
        });
        let done = json!({"type": "response.output_item.done", "item": item});
        let completed = json!({
            "type": "response.completed",
            "response": {
                "output": [item],
                "usage": {"input_tokens": 5, "output_tokens": 2}
            }
        });
        FakeReply::Sse(format!(
            "event: response.output_text.delta\ndata: {delta}\n\nevent: response.output_item.done\ndata: {done}\n\nevent: response.completed\ndata: {completed}\n\n"
        ))
    }

    fn login_title_host(home: &Path, api_base: &str) -> Host {
        let host = Host::at(home.to_path_buf()).unwrap();
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "title-key".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some(api_base.to_string()),
            model: Some("default-model".to_string()),
            api_key_env: Some("DOT_CODE_TITLE_TEST_KEY".to_string()),
        })
        .unwrap();
        host
    }

    fn create_title_session(
        host: &Host,
        asked: &str,
        said: &str,
        images: Vec<ImageSummary>,
        configure: impl FnOnce(&mut SessionMeta),
    ) -> (SessionMeta, PathBuf) {
        let (id, dir) = new_session_dir(host.home()).unwrap();
        let mut meta = SessionMeta::new(id.clone(), "/work".to_string());
        meta.title = clean_title(asked);
        meta.connection = Some("local".to_string());
        meta.provider = ProviderKind::Responses;
        meta.model = "session-model".to_string();
        meta.api_key_env = Some("DOT_CODE_TITLE_TEST_KEY".to_string());
        meta.reasoning_effort = Some("high".to_string());
        configure(&mut meta);
        DiskContextStore::initialize(&dir, &ContextFile::empty()).unwrap();
        save_session(&dir, &meta).unwrap();
        let mut log = EventLog::open(&dir).unwrap();
        log.append(Event::UserMessage {
            session_id: id.clone(),
            text: asked.to_string(),
            images,
            turn: Some(1),
        });
        log.append(Event::AssistantMessage {
            session_id: id.clone(),
            text: said.to_string(),
        });
        let loaded = try_load_session(&dir).unwrap().unwrap();
        (loaded, dir)
    }

    #[test]
    fn auto_title_input_uses_first_exchange_and_clips_lengths() {
        let events = vec![
            StoredEvent {
                seq: 1,
                timestamp: now_string(),
                event: Event::UserMessage {
                    session_id: "s".to_string(),
                    text: "first question".to_string(),
                    images: Vec::new(),
                    turn: Some(1),
                },
            },
            StoredEvent {
                seq: 2,
                timestamp: now_string(),
                event: Event::UserMessage {
                    session_id: "s".to_string(),
                    text: "queued follow-up".to_string(),
                    images: Vec::new(),
                    turn: Some(1),
                },
            },
            StoredEvent {
                seq: 3,
                timestamp: now_string(),
                event: Event::AssistantMessage {
                    session_id: "s".to_string(),
                    text: "first reply".to_string(),
                },
            },
        ];
        let input = auto_title_input(&events).unwrap();
        assert_eq!(
            input,
            "The person wrote:\nfirst question\n\nThe reply began:\nfirst reply"
        );
        assert!(!input.contains("queued follow-up"));

        let long = vec![
            StoredEvent {
                seq: 1,
                timestamp: now_string(),
                event: Event::UserMessage {
                    session_id: "s".to_string(),
                    text: "a".repeat(2500),
                    images: Vec::new(),
                    turn: Some(1),
                },
            },
            StoredEvent {
                seq: 2,
                timestamp: now_string(),
                event: Event::AssistantMessage {
                    session_id: "s".to_string(),
                    text: "b".repeat(1500),
                },
            },
        ];
        let input = auto_title_input(&long).unwrap();
        assert_eq!(
            input,
            format!(
                "The person wrote:\n{}\n\nThe reply began:\n{}",
                "a".repeat(2000),
                "b".repeat(1000)
            )
        );
        assert!(auto_title_input(&[]).is_none());
    }

    #[test]
    fn auto_title_success_replaces_fallback_and_keeps_session_state_isolated() {
        let server = FakeServer::start(|_, _| sse_text("**Title: \"Weekly plan\"**."));
        let home = tempfile::tempdir().unwrap();
        let host = login_title_host(home.path(), &server.api_base);
        let (meta, dir) = create_title_session(
            &host,
            "Plan the migration",
            "Here is the plan",
            Vec::new(),
            |meta| {
                meta.title = "Plan the migration".to_string();
                meta.user_turns = 1;
                meta.usage = Usage {
                    input_tokens: 10,
                    output_tokens: 5,
                    cached_tokens: 1,
                };
                meta.cost_usd = Some(0.25);
                meta.updated_at = "2020-01-01T00:00:00Z".to_string();
            },
        );
        let before = try_load_session(&dir).unwrap().unwrap();
        let before_context = fs::read(dir.join("context.json")).unwrap();
        let before_events = fs::read(dir.join("events.jsonl")).unwrap();
        let title = host.auto_title_session(&meta.id).unwrap();
        assert_eq!(title.as_deref(), Some("Weekly plan"));
        let after = try_load_session(&dir).unwrap().unwrap();
        assert_eq!(after.title, "Weekly plan");
        assert!(after.title_auto_attempted);
        assert!(!after.title_user_set);
        assert_eq!(after.usage, before.usage);
        assert_eq!(after.cost_usd, before.cost_usd);
        assert_eq!(after.user_turns, before.user_turns);
        assert_eq!(after.updated_at, before.updated_at);
        assert_eq!(fs::read(dir.join("context.json")).unwrap(), before_context);
        assert_eq!(fs::read(dir.join("events.jsonl")).unwrap(), before_events);
        assert!(!host.home().trace_dir().join(&meta.id).exists());
        let bodies = server.finish();
        assert_eq!(bodies.len(), 1);
        let body = &bodies[0];
        assert!(body.contains(AUTO_TITLE_PROMPT));
        assert!(body.contains("The person wrote:\\nPlan the migration"));
        assert!(body.contains("The reply began:\\nHere is the plan"));
        assert!(!body.contains("\"tools\""));
        assert!(body.contains("\"model\":\"session-model\""));
        assert!(body.contains("\"effort\":\"low\""));
    }

    #[test]
    fn auto_title_uses_the_sessions_own_connection_and_model() {
        let default_server = FakeServer::start(|_, _| sse_text("Default title"));
        let other_server = FakeServer::start(|_, _| sse_text("Other title"));
        let home = tempfile::tempdir().unwrap();
        let host = login_title_host(home.path(), &default_server.api_base);
        let mut connection = Connection::new(
            ProviderKind::Responses,
            other_server.api_base.clone(),
            "connection-model".to_string(),
        );
        connection.api_key_env = Some("DOT_CODE_TITLE_TEST_KEY".to_string());
        host.save_connection("other", connection, None, false, false)
            .unwrap();
        let (meta, _) =
            create_title_session(&host, "Use the other model", "Done", Vec::new(), |meta| {
                meta.connection = Some("other".to_string());
                meta.model = "session-model".to_string();
            });
        let title = host.auto_title_session(&meta.id).unwrap();
        assert_eq!(title.as_deref(), Some("Other title"));
        assert!(default_server.finish().is_empty());
        let bodies = other_server.finish();
        assert_eq!(bodies.len(), 1);
        assert!(bodies[0].contains("\"model\":\"session-model\""));
    }

    #[test]
    fn auto_title_failures_keep_fallback_and_only_try_once() {
        for kind in ["empty", "refusal", "truncated", "tool", "error"] {
            let server = FakeServer::start(move |_, _| match kind {
                "empty" => sse_empty(),
                "refusal" => sse_refusal(),
                "truncated" => sse_truncated(),
                "tool" => sse_tool_call(),
                _ => FakeReply::Error,
            });
            let home = tempfile::tempdir().unwrap();
            let host = login_title_host(home.path(), &server.api_base);
            let (meta, dir) = create_title_session(
                &host,
                "Original question",
                "Original reply",
                Vec::new(),
                |meta| {
                    meta.title = "Original question".to_string();
                },
            );
            assert_eq!(host.auto_title_session(&meta.id).unwrap(), None, "{kind}");
            assert_eq!(host.auto_title_session(&meta.id).unwrap(), None, "{kind}");
            let after = try_load_session(&dir).unwrap().unwrap();
            assert_eq!(after.title, "Original question", "{kind}");
            assert!(after.title_auto_attempted, "{kind}");
            let bodies = server.finish();
            assert_eq!(bodies.len(), 1, "{kind}");
        }
    }

    #[test]
    fn auto_title_result_does_not_overwrite_a_manual_rename() {
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let release_rx = Arc::new(Mutex::new(release_rx));
        let server = FakeServer::start(move |_, _| {
            started_tx.send(()).unwrap();
            release_rx.lock().unwrap().recv().unwrap();
            sse_text("Model title")
        });
        let home = tempfile::tempdir().unwrap();
        let host = login_title_host(home.path(), &server.api_base);
        let (meta, dir) = create_title_session(&host, "Rename race", "Reply", Vec::new(), |meta| {
            meta.title = "Rename race".to_string();
        });
        let worker_host = host.clone();
        let worker_id = meta.id.clone();
        let worker = thread::spawn(move || worker_host.auto_title_session(&worker_id).unwrap());
        started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let renamed = host.rename_session(&meta.id, "Manual title").unwrap();
        assert!(renamed.title_user_set);
        release_tx.send(()).unwrap();
        assert_eq!(worker.join().unwrap(), None);
        let after = try_load_session(&dir).unwrap().unwrap();
        assert_eq!(after.title, "Manual title");
        assert!(after.title_user_set);
        server.finish();
    }

    #[test]
    fn auto_title_skips_old_locked_and_forked_sessions() {
        let server = FakeServer::start(|_, _| sse_text("Should not happen"));
        let home = tempfile::tempdir().unwrap();
        let host = login_title_host(home.path(), &server.api_base);

        let (old, _) = create_title_session(&host, "old", "reply", Vec::new(), |meta| {
            meta.title_auto_enabled = false;
        });
        assert_eq!(host.auto_title_session(&old.id).unwrap(), None);

        let (locked, _) = create_title_session(&host, "locked", "reply", Vec::new(), |_| {});
        host.rename_session(&locked.id, "Locked title").unwrap();
        assert_eq!(host.auto_title_session(&locked.id).unwrap(), None);

        let (source, _) = create_title_session(&host, "forked", "reply", Vec::new(), |_| {});
        let forked = host.fork_session(&source.id).unwrap();
        assert_eq!(host.auto_title_session(&forked.id).unwrap(), None);
        assert!(server.finish().is_empty());
    }

    #[test]
    fn auto_title_uses_placeholder_for_image_only_messages() {
        let server = FakeServer::start(|_, _| sse_text("Screenshot review"));
        let home = tempfile::tempdir().unwrap();
        let host = login_title_host(home.path(), &server.api_base);
        let image = ImageSummary {
            name: "shot.png".to_string(),
            mime: "image/png".to_string(),
            bytes: 68,
            original_bytes: 68,
            resized: false,
            data_url: None,
        };
        let (meta, _) = create_title_session(
            &host,
            "(see the images)",
            "It shows a chart",
            vec![image],
            |_| {},
        );
        let title = host.auto_title_session(&meta.id).unwrap();
        assert_eq!(title.as_deref(), Some("Screenshot review"));
        let bodies = server.finish();
        assert_eq!(bodies.len(), 1);
        assert!(
            bodies[0].contains("The person wrote:\\nImage attachment"),
            "{}",
            bodies[0]
        );
        assert!(!bodies[0].contains("(see the images)"));
    }
}

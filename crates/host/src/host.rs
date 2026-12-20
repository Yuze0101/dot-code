use crate::auth::AuthStore;
use crate::catalog::{context_window as catalog_context_window, preset, presets, Preset};
use crate::changes::{self, ChangeTracker};
use crate::config::{Config, Connection};
use crate::error::HostError;
use crate::home::Home;
use crate::interaction::InteractionBroker;
use crate::oauth;
use crate::session::DiskContextStore;
use crate::session::{
    canonical_string, clean_title, export_markdown, find_session, fork_session, latest_for_cwd,
    list_sessions, new_session_dir, now_string, outputs_dir, read_events, remove_session,
    rename_session, save_session, try_load_session, EventLog, SessionLock, SessionMeta,
    StoredEvent,
};
use crate::skills::{discover_skills, initial_message, project_root, SkillInfo};
use crate::trace::{self, FileTraceSink, TraceEntry};
use dot_code_core::agent::{Agent, AgentOptions};
use dot_code_core::cancel::CancelToken;
use dot_code_core::context::{
    developer_message, image_count, repair_open_calls, user_message_with_images, ContextFile,
    ContextStore, INTERRUPTED_TOOL_OUTPUT,
};
use dot_code_core::event::{
    ApprovalAction, ApprovalOutcome, ApprovalRequest, ApprovalResolution, Checkpoint,
    CheckpointFile, CheckpointStep, Event, Plan, QuestionOutcome, QuestionRequest,
    QuestionResponse, TaskList, Usage,
};
use dot_code_core::images::{self, ImageSummary};
use dot_code_core::interaction::{ApprovalPolicy, UserInput};
use dot_code_core::pricing::price_for;
use dot_code_core::prompt::interactive_system_prompt;
use dot_code_core::provider::{build_provider, ModelInfo, Provider, ProviderConfig, ProviderKind};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;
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

#[derive(Clone, Debug, Serialize)]
pub struct OutputChunk {
    pub text: String,
    pub next_offset: u64,
    pub eof: bool,
    pub size: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextChunk {
    pub path: String,
    pub text: String,
    pub next_offset: u64,
    pub eof: bool,
    pub size: u64,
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

#[derive(Clone, Debug, Serialize)]
pub struct StatusReport {
    pub root: String,
    pub default_connection: Option<String>,
    pub connections: Vec<ConnectionStatus>,
    pub api_keys: Vec<String>,
    pub oauth: Vec<OAuthStatus>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ConnectionStatus {
    pub name: String,
    pub provider: ProviderKind,
    pub api_base: String,
    pub model: String,
    pub api_key_env: Option<String>,
    pub credential: String,
}

#[derive(Clone, Debug, Serialize)]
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

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageInfo {
    pub name: String,
    pub path: String,
    pub mime: String,
    pub bytes: u64,
    pub original_bytes: u64,
    pub width: u32,
    pub height: u32,
    pub resized: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RevertFilePreview {
    pub path: String,
    pub status: String,
    pub added: u32,
    pub removed: u32,
    pub binary: bool,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RevertPreview {
    pub session_id: String,
    pub step: u32,
    pub files: Vec<RevertFilePreview>,
    pub can_revert: bool,
    pub overwrite_count: usize,
    pub reason: Option<String>,
}

struct PreparedAttachment {
    data_url: String,
    summary: ImageSummary,
    info: ImageInfo,
}

fn prepare_attachment(path: &Path) -> Result<PreparedAttachment, HostError> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("image")
        .to_string();
    let mut file = File::open(path).map_err(|error| {
        HostError::message(format!("could not read image {}: {error}", path.display()))
    })?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(HostError::message(format!(
            "{} is not a regular file",
            path.display()
        )));
    }
    if metadata.len() > images::MAX_INPUT_BYTES as u64 {
        return Err(HostError::message(format!(
            "{name} is too large; limit {} MB",
            images::MAX_INPUT_BYTES / 1_000_000
        )));
    }
    let mut data = Vec::with_capacity(metadata.len() as usize);
    file.read_to_end(&mut data)?;
    if data.len() > images::MAX_INPUT_BYTES {
        return Err(HostError::message(format!(
            "{name} is too large; limit {} MB",
            images::MAX_INPUT_BYTES / 1_000_000
        )));
    }
    let prepared = images::prepare(&data, images::MAX_OUTPUT_BYTES)
        .map_err(|reason| HostError::message(format!("{name}: {reason}")))?;
    let summary = prepared.summary(&name);
    let info = ImageInfo {
        name,
        path: path.display().to_string(),
        mime: prepared.mime.to_string(),
        bytes: prepared.bytes.len() as u64,
        original_bytes: prepared.original_bytes as u64,
        width: prepared.width,
        height: prepared.height,
        resized: prepared.resized,
    };
    Ok(PreparedAttachment {
        data_url: prepared.data_url(),
        summary,
        info,
    })
}

fn context_image_count(session_dir: &Path) -> Option<usize> {
    let bytes = std::fs::read(session_dir.join("context.json")).ok()?;
    let context = ContextFile::parse(&bytes).ok()?;
    Some(image_count(&context.items))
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
pub struct Host {
    home: Home,
    interactions: InteractionBroker,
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
        };
        host.home.ensure()?;
        Ok(host)
    }

    pub fn at(root: PathBuf) -> Result<Self, HostError> {
        let host = Self {
            home: Home::at(root),
            interactions: InteractionBroker::default(),
        };
        host.home.ensure()?;
        Ok(host)
    }

    pub fn home(&self) -> &Home {
        &self.home
    }

    pub fn approval_policy(&self) -> Result<ApprovalPolicy, HostError> {
        Ok(Config::load(&self.home)?.approval_policy)
    }

    pub fn set_approval_policy(&self, policy: ApprovalPolicy) -> Result<(), HostError> {
        let mut config = Config::load(&self.home)?;
        config.approval_policy = policy;
        config.save(&self.home)
    }

    pub fn login_api(&self, request: ApiLogin) -> Result<LoginOutcome, HostError> {
        if request.service.trim().is_empty() {
            return Err(HostError::message("service name is required"));
        }
        if !request.service.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '-' || character == '_'
        }) {
            return Err(HostError::message(
                "service name may contain only letters, digits, '-' and '_'",
            ));
        }
        if request.api_key.trim().is_empty() {
            return Err(HostError::message("API key is empty"));
        }
        let mut config = Config::load(&self.home)?;
        let mut auth = AuthStore::load(&self.home)?;
        let preset = preset(&request.service);
        let provider = request
            .provider
            .or_else(|| preset.map(|preset| preset.provider))
            .ok_or_else(|| {
                HostError::message("custom connections require --provider, --api-base, and --model")
            })?;
        let api_base = request
            .api_base
            .or_else(|| preset.map(|preset| preset.api_base.to_string()))
            .ok_or_else(|| {
                HostError::message("custom connections require --provider, --api-base, and --model")
            })?;
        let model = request
            .model
            .or_else(|| preset.map(|preset| preset.default_model.to_string()))
            .ok_or_else(|| {
                HostError::message("custom connections require --provider, --api-base, and --model")
            })?;
        let api_key_env = request
            .api_key_env
            .or_else(|| preset.map(|preset| preset.api_key_env.to_string()))
            .unwrap_or_else(|| {
                format!(
                    "DOT_CODE_{}_API_KEY",
                    request
                        .service
                        .chars()
                        .map(|character| {
                            if character.is_ascii_alphanumeric() {
                                character.to_ascii_uppercase()
                            } else {
                                '_'
                            }
                        })
                        .collect::<String>()
                )
            });
        auth.set_api_key(&api_key_env, request.api_key.trim());
        let mut connection = Connection::new(provider, api_base, model);
        connection.api_key_env = Some(api_key_env.clone());
        config
            .connections
            .insert(request.service.clone(), connection);
        let made_default = request.default || config.default_connection.is_none();
        if made_default {
            config.default_connection = Some(request.service.clone());
        }
        config.save(&self.home)?;
        auth.save(&self.home)?;
        let message = if made_default {
            format!(
                "Saved credentials for {}; new sessions use it.",
                request.service
            )
        } else {
            format!(
                "Saved connection {}; current default remains {}.",
                request.service,
                config.default_connection.as_deref().unwrap_or("none")
            )
        };
        Ok(LoginOutcome {
            service: request.service,
            message,
        })
    }

    pub fn login_chatgpt(
        &self,
        options: &OAuthOptions,
        notify: &mut dyn FnMut(&str),
    ) -> Result<LoginOutcome, HostError> {
        let mut auth = AuthStore::load(&self.home)?;
        let account = oauth::login(
            &self.home,
            &mut auth,
            options.no_browser,
            options.auth_base.as_deref(),
            notify,
        )?;
        let mut config = Config::load(&self.home)?;
        let mut connection = Connection::new(
            ProviderKind::Responses,
            "https://api.openai.com/v1",
            "gpt-6.1-sol",
        );
        connection.oauth = Some("chatgpt".to_string());
        config.connections.insert("chatgpt".to_string(), connection);
        let made_default = options.default || config.default_connection.is_none();
        if made_default {
            config.default_connection = Some("chatgpt".to_string());
        }
        config.save(&self.home)?;
        let who = account.email.unwrap_or(account.account_id);
        let message = if made_default {
            format!("Signed in as {who}; new sessions use ChatGPT.")
        } else {
            format!("Signed in as {who}; current default connection was unchanged.")
        };
        Ok(LoginOutcome {
            service: "chatgpt".to_string(),
            message,
        })
    }

    pub fn logout(&self, service: Option<&str>) -> Result<String, HostError> {
        let mut config = Config::load(&self.home)?;
        let mut auth = AuthStore::load(&self.home)?;
        let target = service
            .map(ToString::to_string)
            .or_else(|| config.default_connection.clone())
            .or_else(|| {
                if config.connections.len() == 1 {
                    config.connections.keys().next().cloned()
                } else {
                    None
                }
            })
            .or_else(|| auth.active_oauth.clone())
            .ok_or_else(|| HostError::message("specify a service to log out"))?;
        let mut changed = false;
        if let Some(connection) = config.connections.get(&target).cloned() {
            if let Some(env_name) = connection.api_key_env.as_deref() {
                auth.remove_api_key(env_name);
            }
            if let Some(oauth_service) = connection.oauth.as_deref() {
                auth.remove_oauth(oauth_service);
            }
            config.connections.remove(&target);
            if config.default_connection.as_deref() == Some(target.as_str()) {
                config.default_connection = None;
            }
            changed = true;
        } else if let Some(preset) = preset(&target) {
            changed |= auth.remove_api_key(preset.api_key_env);
        }
        if target == "chatgpt" {
            changed |= auth.remove_oauth("chatgpt");
        }
        if !changed {
            return Ok(format!("No saved credentials found for {target}."));
        }
        config.save(&self.home)?;
        auth.save(&self.home)?;
        Ok(format!("Removed saved credentials for {target}."))
    }

    pub fn sign_out(&self, service: &str) -> Result<String, HostError> {
        let config = Config::load(&self.home)?;
        let mut auth = AuthStore::load(&self.home)?;
        let mut changed = false;
        if let Some(connection) = config.connections.get(service) {
            if let Some(env_name) = connection.api_key_env.as_deref() {
                changed |= auth.remove_api_key(env_name);
            }
            if let Some(oauth_service) = connection.oauth.as_deref() {
                changed |= auth.remove_oauth(oauth_service);
            }
        } else if let Some(preset) = preset(service) {
            changed |= auth.remove_api_key(preset.api_key_env);
        }
        if service == "chatgpt" {
            changed |= auth.remove_oauth("chatgpt");
        }
        if !changed {
            return Ok(format!("No saved credentials found for {service}."));
        }
        auth.save(&self.home)?;
        Ok(format!("Removed saved credentials for {service}."))
    }

    pub fn status(&self) -> Result<StatusReport, HostError> {
        let config = Config::load(&self.home)?;
        let auth = AuthStore::load(&self.home)?;
        let mut connections = Vec::new();
        for (name, connection) in &config.connections {
            let credential = if let Some(service) = connection.oauth.as_deref() {
                match auth.oauth_account(service) {
                    Some(account) => format!(
                        "oauth ({})",
                        account.email.as_deref().unwrap_or(&account.account_id)
                    ),
                    None => format!("oauth ({service}, missing)"),
                }
            } else if let Some(env_name) = connection.api_key_env.as_deref() {
                if std::env::var(env_name)
                    .ok()
                    .is_some_and(|value| !value.is_empty())
                {
                    format!("environment {env_name}")
                } else if auth.api_key(env_name).is_some() {
                    format!("saved {env_name}")
                } else {
                    format!("missing {env_name}")
                }
            } else {
                "no key".to_string()
            };
            connections.push(ConnectionStatus {
                name: name.clone(),
                provider: connection.provider,
                api_base: connection.api_base.clone(),
                model: connection.model.clone(),
                api_key_env: connection.api_key_env.clone(),
                credential,
            });
        }
        let oauth = auth
            .oauth
            .iter()
            .map(|(service, account)| OAuthStatus {
                service: service.clone(),
                email: account.email.clone(),
                account_id: account.account_id.clone(),
                expires_at: account.expires_at,
            })
            .collect();
        Ok(StatusReport {
            root: self.home.root().display().to_string(),
            default_connection: config.default_connection.clone(),
            connections,
            api_keys: auth.api_keys.keys().cloned().collect(),
            oauth,
        })
    }

    pub fn models(&self, connection_name: Option<&str>) -> Result<Vec<ModelInfo>, HostError> {
        let config = Config::load(&self.home)?;
        let mut auth = AuthStore::load(&self.home)?;
        let (_, connection) = if let Some(name) = connection_name {
            (name.to_string(), resolve_connection(&config, name)?)
        } else {
            config
                .select_default()
                .ok_or_else(|| HostError::message("no default connection; run `dot-code login`"))?
        };
        let provider_config = self.provider_config(&connection, &mut auth)?;
        let provider = build_provider(&provider_config).map_err(|error| {
            HostError::message(format!("failed to configure provider: {}", error.message))
        })?;
        let mut models = provider.list_models().map_err(|error| {
            HostError::message(format!("failed to list models: {}", error.message))
        })?;
        for model in &mut models {
            if model.context_window.is_none() {
                model.context_window = catalog_context_window(&model.id);
            }
        }
        Ok(models)
    }

    pub fn skills(&self, cwd: &Path) -> Vec<SkillInfo> {
        let root = project_root(cwd);
        let trusted = Config::load(&self.home)
            .map(|config| config.project_trusted(&root))
            .unwrap_or(false);
        discover_skills(&self.home, cwd, trusted)
    }

    pub fn set_trust(&self, cwd: &Path, trusted: bool) -> Result<PathBuf, HostError> {
        let root = project_root(cwd);
        let mut config = Config::load(&self.home)?;
        config.set_project_trusted(&root, trusted);
        config.save(&self.home)?;
        Ok(root)
    }

    pub fn inspect_project(&self, cwd: &Path) -> Result<ProjectInfo, HostError> {
        let exists = cwd.is_dir();
        let resolved = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
        let root = project_root(&resolved);
        let config = Config::load(&self.home)?;
        let trusted = exists && config.project_trusted(&root);
        Ok(ProjectInfo {
            cwd: resolved.display().to_string(),
            root: root.display().to_string(),
            branch: exists.then(|| changes::current_branch(&resolved)).flatten(),
            trusted,
            exists,
        })
    }

    pub fn remember_dir(&self, cwd: &Path) -> Result<ProjectInfo, HostError> {
        let project = self.inspect_project(cwd)?;
        if !project.exists {
            return Err(HostError::message(format!(
                "working directory not found: {}",
                project.cwd
            )));
        }
        let mut config = Config::load(&self.home)?;
        config.remember_dir(&project.cwd);
        config.save(&self.home)?;
        Ok(project)
    }

    pub fn recent_dirs(&self) -> Result<Vec<String>, HostError> {
        Ok(Config::load(&self.home)?.recent_dirs)
    }

    pub fn forget_dir(&self, cwd: &Path) -> Result<(), HostError> {
        let raw = cwd.display().to_string();
        let resolved = cwd
            .canonicalize()
            .unwrap_or_else(|_| cwd.to_path_buf())
            .display()
            .to_string();
        let mut config = Config::load(&self.home)?;
        config.forget_dir(&raw);
        config.forget_dir(&resolved);
        config.save(&self.home)
    }

    pub fn profiles(&self) -> Result<Vec<ProfileInfo>, HostError> {
        let config = Config::load(&self.home)?;
        let auth = AuthStore::load(&self.home)?;
        let default_name = config.select_default().map(|(name, _)| name);
        let mut profiles = Vec::new();
        for preset in presets() {
            let saved_connection = config.connections.get(preset.name);
            let connection = saved_connection
                .cloned()
                .unwrap_or_else(|| preset_connection(preset, None));
            let model = if connection.model.is_empty() {
                preset.default_model.to_string()
            } else {
                connection.model.clone()
            };
            let status = credential_status(preset.name, &connection, &auth);
            profiles.push(ProfileInfo {
                name: preset.name.to_string(),
                label: preset.label.to_string(),
                built_in: true,
                saved: saved_connection.is_some(),
                default: default_name.as_deref() == Some(preset.name),
                provider: connection.provider,
                api_base: connection.api_base.clone(),
                model,
                default_model: Some(preset.default_model.to_string()),
                api_key_env: connection.api_key_env.clone(),
                credential: status.credential,
                credential_kind: status.kind,
                credential_ready: status.ready,
                oauth: connection.oauth.is_some(),
                oauth_account: status.oauth_account,
                oauth_expires_at: status.oauth_expires_at,
                guidance: status.guidance,
            });
        }
        for (name, connection) in &config.connections {
            if preset(name).is_some() {
                continue;
            }
            let status = credential_status(name, connection, &auth);
            profiles.push(ProfileInfo {
                name: name.clone(),
                label: name.clone(),
                built_in: false,
                saved: true,
                default: default_name.as_deref() == Some(name.as_str()),
                provider: connection.provider,
                api_base: connection.api_base.clone(),
                model: connection.model.clone(),
                default_model: None,
                api_key_env: connection.api_key_env.clone(),
                credential: status.credential,
                credential_kind: status.kind,
                credential_ready: status.ready,
                oauth: connection.oauth.is_some(),
                oauth_account: status.oauth_account,
                oauth_expires_at: status.oauth_expires_at,
                guidance: status.guidance,
            });
        }
        Ok(profiles)
    }

    pub fn save_api_key(&self, service: &str, api_key: &str) -> Result<String, HostError> {
        let api_key = api_key.trim();
        if api_key.is_empty() {
            return Err(HostError::message("API key is empty"));
        }
        let mut config = Config::load(&self.home)?;
        let mut auth = AuthStore::load(&self.home)?;
        let env_name = if let Some(connection) = config.connections.get_mut(service) {
            if connection.oauth.is_some() {
                return Err(HostError::message(format!(
                    "{service} uses OAuth; sign in instead of saving an API key"
                )));
            }
            if let Some(env_name) = connection
                .api_key_env
                .clone()
                .filter(|name| !name.is_empty())
            {
                env_name
            } else {
                let env_name = service_env_name(service);
                connection.api_key_env = Some(env_name.clone());
                config.save(&self.home)?;
                env_name
            }
        } else if let Some(preset) = preset(service) {
            preset.api_key_env.to_string()
        } else {
            return Err(HostError::message(format!(
                "unknown connection or profile: {service}"
            )));
        };
        auth.set_api_key(&env_name, api_key);
        auth.save(&self.home)?;
        Ok(format!("Saved API key for {service} ({env_name})."))
    }

    pub fn set_default_connection(&self, connection_name: &str) -> Result<String, HostError> {
        let connection_name = connection_name.trim();
        if connection_name.is_empty() {
            return Err(HostError::message("connection name is required"));
        }
        let mut config = Config::load(&self.home)?;
        let connection = resolve_connection(&config, connection_name)?;
        config
            .connections
            .insert(connection_name.to_string(), connection);
        config.default_connection = Some(connection_name.to_string());
        config.save(&self.home)?;
        Ok(format!("Default connection set to {connection_name}."))
    }

    pub fn save_custom_connection(
        &self,
        name: &str,
        api_base: &str,
        api_key_env: &str,
    ) -> Result<String, HostError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(HostError::message("connection name is required"));
        }
        if !name.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '-' || character == '_'
        }) {
            return Err(HostError::message(
                "connection name may contain only letters, digits, '-' and '_'",
            ));
        }
        if preset(name).is_some() {
            return Err(HostError::message(format!(
                "{name} is reserved for a built-in profile"
            )));
        }
        let api_base = api_base.trim();
        if api_base.is_empty() {
            return Err(HostError::message("base URL is required"));
        }
        let parsed = url::Url::parse(api_base)
            .map_err(|_| HostError::message("base URL must be a valid http:// or https:// URL"))?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
            return Err(HostError::message(
                "base URL must be a valid http:// or https:// URL",
            ));
        }
        let api_key_env = api_key_env.trim();
        if api_key_env.is_empty() {
            return Err(HostError::message(
                "API key environment variable is required",
            ));
        }
        if api_key_env
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_digit())
            || !api_key_env
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '_')
        {
            return Err(HostError::message(
                "API key environment variable may contain only ASCII letters, digits, and '_' and cannot start with a digit",
            ));
        }
        let mut config = Config::load(&self.home)?;
        if config.connections.contains_key(name) {
            return Err(HostError::message(format!(
                "connection {name} already exists"
            )));
        }
        let mut connection = Connection::new(ProviderKind::Chat, api_base, "");
        connection.api_key_env = Some(api_key_env.to_string());
        config.connections.insert(name.to_string(), connection);
        config.save(&self.home)?;
        Ok(format!(
            "Added custom connection {name} (openai-chat, {api_key_env})."
        ))
    }

    pub fn select_model(
        &self,
        connection_name: &str,
        model: &str,
        make_default: bool,
    ) -> Result<(), HostError> {
        let model = model.trim();
        if model.is_empty() {
            return Err(HostError::message("model is empty"));
        }
        let mut config = Config::load(&self.home)?;
        let mut connection = resolve_connection(&config, connection_name)?;
        connection.model = model.to_string();
        config
            .connections
            .insert(connection_name.to_string(), connection);
        if make_default {
            config.default_connection = Some(connection_name.to_string());
        }
        config.save(&self.home)?;
        Ok(())
    }

    pub fn set_default_model(
        &self,
        connection_name: &str,
        model: &str,
    ) -> Result<String, HostError> {
        let model = model.trim();
        if model.is_empty() {
            return Err(HostError::message("model is empty"));
        }
        let mut config = Config::load(&self.home)?;
        let mut connection = resolve_connection(&config, connection_name)?;
        connection.model = model.to_string();
        config
            .connections
            .insert(connection_name.to_string(), connection);
        config.save(&self.home)?;
        Ok(format!(
            "Default model set to {model} for new sessions on {connection_name}."
        ))
    }

    pub fn set_session_model(
        &self,
        id: &str,
        connection_name: &str,
        model: &str,
    ) -> Result<SessionMeta, HostError> {
        let model = model.trim();
        if model.is_empty() {
            return Err(HostError::message("model is empty"));
        }
        let (meta, dir) = find_session(&self.home, id)?;
        let _lock = SessionLock::acquire(&dir, &meta.id)?;
        let config = Config::load(&self.home)?;
        let connection = resolve_connection(&config, connection_name)?;
        let mut meta = try_load_session(&dir)?.unwrap_or(meta);
        meta.connection = Some(connection_name.to_string());
        meta.provider = connection.provider;
        meta.api_base = connection.api_base;
        meta.api_key_env = connection.api_key_env;
        meta.reasoning_effort = connection.reasoning_effort;
        meta.model = model.to_string();
        meta.updated_at = now_string();
        save_session(&dir, &meta)?;
        Ok(meta)
    }

    pub fn sessions(&self) -> Result<Vec<SessionMeta>, HostError> {
        list_sessions(&self.home)
    }

    pub fn archive_session(&self, id: &str) -> Result<SessionMeta, HostError> {
        self.set_session_archived(id, true)
    }

    pub fn restore_session(&self, id: &str) -> Result<SessionMeta, HostError> {
        self.set_session_archived(id, false)
    }

    fn set_session_archived(&self, id: &str, archived: bool) -> Result<SessionMeta, HostError> {
        let (meta, dir) = find_session(&self.home, id)?;
        let _lock = SessionLock::acquire(&dir, &meta.id)?;
        let mut meta = try_load_session(&dir)?.unwrap_or(meta);
        meta.archived = archived;
        save_session(&dir, &meta)?;
        Ok(meta)
    }

    pub fn create_session(&self, cwd: &Path) -> Result<SessionMeta, HostError> {
        if !cwd.is_dir() {
            return Err(HostError::message(format!(
                "working directory not found: {}",
                cwd.display()
            )));
        }
        let cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
        let mut config = Config::load(&self.home)?;
        let (id, dir) = new_session_dir(&self.home)?;
        let mut meta = SessionMeta::new(id, canonical_string(&cwd));
        if let Some((name, connection)) = config.select_default() {
            meta.connection = Some(name);
            meta.provider = connection.provider;
            meta.model = connection.model;
            meta.api_base = connection.api_base;
            meta.api_key_env = connection.api_key_env;
            meta.reasoning_effort = connection.reasoning_effort;
        }
        DiskContextStore::initialize(&dir, &ContextFile::empty())?;
        save_session(&dir, &meta)?;
        config.remember_dir(&meta.cwd);
        config.save(&self.home)?;
        Ok(meta)
    }

    pub fn export_session(&self, id: &str) -> Result<String, HostError> {
        let (meta, dir) = find_session(&self.home, id)?;
        let _lock = SessionLock::acquire(&dir, &meta.id)?;
        let meta = try_load_session(&dir)?.unwrap_or(meta);
        let events = read_events(&dir)?;
        Ok(export_markdown(&meta, &events))
    }

    pub fn remove_session(&self, id: &str) -> Result<(), HostError> {
        let (meta, _) = find_session(&self.home, id)?;
        remove_session(&self.home, &meta.id)
    }

    pub fn fork_session(&self, id: &str) -> Result<SessionMeta, HostError> {
        let (meta, _) = find_session(&self.home, id)?;
        let (forked, _) = fork_session(&self.home, &meta)?;
        Ok(forked)
    }

    pub fn rename_session(&self, id: &str, title: &str) -> Result<SessionMeta, HostError> {
        let (meta, _) = find_session(&self.home, id)?;
        rename_session(&self.home, &meta.id, title)
    }

    pub fn events(&self, id: &str) -> Result<Vec<StoredEvent>, HostError> {
        let (_, dir) = find_session(&self.home, id)?;
        read_events(&dir)
    }

    pub fn request_approval(
        &self,
        id: &str,
        request: ApprovalRequest,
    ) -> Result<StoredEvent, HostError> {
        request.validate().map_err(HostError::message)?;
        self.append_session_event(id, |meta, events| {
            if events.iter().any(|stored| {
                matches!(
                    &stored.event,
                    Event::ApprovalRequested { request: existing, .. }
                        if existing.id == request.id
                )
            }) {
                return Err(HostError::message(format!(
                    "duplicate approval request: {}",
                    request.id
                )));
            }
            Ok(Event::ApprovalRequested {
                session_id: meta.id.clone(),
                request,
            })
        })
    }

    pub fn resolve_approval(
        &self,
        id: &str,
        resolution: ApprovalResolution,
    ) -> Result<StoredEvent, HostError> {
        if let Some(stored) = self.interactions.resolve_approval(id, &resolution)? {
            return Ok(stored);
        }
        self.append_session_event(id, |meta, events| {
            let request = events
                .iter()
                .find_map(|stored| match &stored.event {
                    Event::ApprovalRequested { request, .. }
                        if request.id == resolution.request_id =>
                    {
                        Some(request)
                    }
                    _ => None,
                })
                .ok_or_else(|| {
                    HostError::message(format!(
                        "unknown approval request: {}",
                        resolution.request_id
                    ))
                })?;
            if events.iter().any(|stored| {
                matches!(
                    &stored.event,
                    Event::ApprovalResolved { resolution: existing, .. }
                        if existing.request_id == resolution.request_id
                )
            }) {
                return Err(HostError::message(format!(
                    "approval request {} is already resolved",
                    resolution.request_id
                )));
            }
            request
                .validate_resolution(&resolution)
                .map_err(HostError::message)?;
            Ok(Event::ApprovalResolved {
                session_id: meta.id.clone(),
                resolution,
            })
        })
    }

    pub fn request_question(
        &self,
        id: &str,
        request: QuestionRequest,
    ) -> Result<StoredEvent, HostError> {
        request.validate().map_err(HostError::message)?;
        self.append_session_event(id, |meta, events| {
            if events.iter().any(|stored| {
                matches!(
                    &stored.event,
                    Event::QuestionRequested { request: existing, .. }
                        if existing.id == request.id
                )
            }) {
                return Err(HostError::message(format!(
                    "duplicate question request: {}",
                    request.id
                )));
            }
            Ok(Event::QuestionRequested {
                session_id: meta.id.clone(),
                request,
            })
        })
    }

    pub fn resolve_question(
        &self,
        id: &str,
        response: QuestionResponse,
    ) -> Result<StoredEvent, HostError> {
        if let Some(stored) = self.interactions.resolve_question(id, &response)? {
            return Ok(stored);
        }
        self.append_session_event(id, |meta, events| {
            let request = events
                .iter()
                .find_map(|stored| match &stored.event {
                    Event::QuestionRequested { request, .. }
                        if request.id == response.request_id =>
                    {
                        Some(request)
                    }
                    _ => None,
                })
                .ok_or_else(|| {
                    HostError::message(format!("unknown question request: {}", response.request_id))
                })?;
            if events.iter().any(|stored| {
                matches!(
                    &stored.event,
                    Event::QuestionResolved { response: existing, .. }
                        if existing.request_id == response.request_id
                )
            }) {
                return Err(HostError::message(format!(
                    "question request {} is already resolved",
                    response.request_id
                )));
            }
            request
                .validate_response(&response)
                .map_err(HostError::message)?;
            Ok(Event::QuestionResolved {
                session_id: meta.id.clone(),
                response,
            })
        })
    }

    pub fn update_tasks(&self, id: &str, tasks: TaskList) -> Result<StoredEvent, HostError> {
        tasks.validate().map_err(HostError::message)?;
        self.append_session_event(id, |meta, _| {
            Ok(Event::TasksUpdated {
                session_id: meta.id.clone(),
                tasks,
            })
        })
    }

    pub fn update_plan(&self, id: &str, plan: Plan) -> Result<StoredEvent, HostError> {
        plan.validate().map_err(HostError::message)?;
        self.append_session_event(id, |meta, events| {
            let previous = events.iter().rev().find_map(|stored| match &stored.event {
                Event::PlanUpdated { plan: existing, .. } if existing.id == plan.id => {
                    Some(existing)
                }
                _ => None,
            });
            if let Some(previous) = previous {
                if plan.revision.number <= previous.revision.number {
                    return Err(HostError::message(format!(
                        "plan {} revision {} must be greater than revision {}",
                        plan.id, plan.revision.number, previous.revision.number
                    )));
                }
            }
            Ok(Event::PlanUpdated {
                session_id: meta.id.clone(),
                plan,
            })
        })
    }

    fn append_session_event(
        &self,
        id: &str,
        build: impl FnOnce(&SessionMeta, &[StoredEvent]) -> Result<Event, HostError>,
    ) -> Result<StoredEvent, HostError> {
        let (mut meta, dir) = find_session(&self.home, id)?;
        let _lock = SessionLock::acquire(&dir, &meta.id)?;
        let events = read_events(&dir)?;
        let event = build(&meta, &events)?;
        let mut log = EventLog::open(&dir)?;
        let stored = log.append(event);
        if let Some(error) = log.write_error() {
            return Err(HostError::message(format!(
                "failed to write the session event log: {error}"
            )));
        }
        meta.updated_at = now_string();
        save_session(&dir, &meta)?;
        Ok(stored)
    }

    pub fn read_output(
        &self,
        path: &Path,
        offset: u64,
        limit: usize,
    ) -> Result<OutputChunk, HostError> {
        let path = self.session_output_path(path)?;
        read_chunk(&path, offset, limit, false)
    }

    pub fn open_output(&self, path: &Path) -> Result<(), HostError> {
        let path = self.session_output_path(path)?;
        let mut command = open_command(&path);
        let status = command
            .status()
            .map_err(|error| HostError::message(format!("failed to open output file: {error}")))?;
        if status.success() {
            Ok(())
        } else {
            Err(HostError::message("failed to open output file"))
        }
    }

    pub fn read_patch(
        &self,
        id: &str,
        step: u32,
        offset: u64,
        limit: usize,
    ) -> Result<OutputChunk, HostError> {
        let (_, dir) = find_session(&self.home, id)?;
        let path = session_patch_path(&dir, step)?;
        read_chunk(&path, offset, limit, true)
    }

    pub fn open_patch(&self, id: &str, step: u32) -> Result<(), HostError> {
        let (_, dir) = find_session(&self.home, id)?;
        let path = session_patch_path(&dir, step)?;
        let mut command = open_command(&path);
        let status = command
            .status()
            .map_err(|error| HostError::message(format!("failed to open patch file: {error}")))?;
        if status.success() {
            Ok(())
        } else {
            Err(HostError::message("failed to open patch file"))
        }
    }

    pub fn read_context(
        &self,
        id: &str,
        offset: u64,
        limit: usize,
    ) -> Result<ContextChunk, HostError> {
        let (_, dir) = find_session(&self.home, id)?;
        let root = dir.canonicalize().map_err(|error| {
            HostError::message(format!("session directory is unavailable: {error}"))
        })?;
        let real = root
            .join("context.json")
            .canonicalize()
            .map_err(|error| HostError::message(format!("context file is unavailable: {error}")))?;
        if real.parent() != Some(root.as_path()) || !real.is_file() {
            return Err(HostError::message("invalid context file path"));
        }
        let chunk = read_chunk(&real, offset, limit, false)?;
        Ok(ContextChunk {
            path: real.display().to_string(),
            text: chunk.text,
            next_offset: chunk.next_offset,
            eof: chunk.eof,
            size: chunk.size,
        })
    }

    pub fn inspect_image(&self, path: &Path) -> Result<ImageInfo, HostError> {
        Ok(prepare_attachment(path)?.info)
    }

    fn session_output_path(&self, path: &Path) -> Result<PathBuf, HostError> {
        let root = self.home.sessions_dir().canonicalize()?;
        let real = path
            .canonicalize()
            .map_err(|error| HostError::message(format!("output file is unavailable: {error}")))?;
        let relative = real
            .strip_prefix(&root)
            .map_err(|_| HostError::message("output path is outside the session store"))?;
        let mut parts = relative.components();
        let Some(std::path::Component::Normal(_)) = parts.next() else {
            return Err(HostError::message("invalid session output path"));
        };
        let Some(std::path::Component::Normal(outputs)) = parts.next() else {
            return Err(HostError::message("invalid session output path"));
        };
        if outputs != "outputs" || parts.next().is_none() {
            return Err(HostError::message("invalid session output path"));
        }
        if !real.is_file() {
            return Err(HostError::message("session output is not a file"));
        }
        Ok(real)
    }

    pub fn revert_step(&self, id: &str, step: u32) -> Result<(), HostError> {
        let (meta, dir) = find_session(&self.home, id)?;
        let _lock = SessionLock::acquire(&dir, &meta.id)?;
        let patch = changes::patch_file(&dir.join("changes"), step);
        if !patch.is_file() {
            return Err(HostError::message(format!(
                "step {step} has no recorded changes"
            )));
        }
        let root = changes::repository_root(Path::new(&meta.cwd))
            .ok_or_else(|| HostError::message("the session directory is not a git repository"))?;
        changes::apply_reverse(&root, &patch).map_err(HostError::message)?;
        let mut log = EventLog::open(&dir)?;
        log.append(Event::Note {
            session_id: meta.id.clone(),
            message: format!("reverted step {step}"),
            error: false,
        });
        Ok(())
    }

    pub fn preview_revert(&self, id: &str, step: u32) -> Result<RevertPreview, HostError> {
        let (meta, dir) = find_session(&self.home, id)?;
        let patch = changes::patch_file(&dir.join("changes"), step);
        if !patch.is_file() {
            return Err(HostError::message(format!(
                "step {step} has no recorded changes"
            )));
        }
        let root = changes::repository_root(Path::new(&meta.cwd))
            .ok_or_else(|| HostError::message("the session directory is not a git repository"))?;
        let bytes = std::fs::read(&patch)?;
        let sections = patch_sections(&bytes);
        if sections.is_empty() {
            return Err(HostError::message("the step patch is empty or invalid"));
        }
        let temp =
            std::env::temp_dir().join(format!("dot-code-preview-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&temp)?;
        let preview = (|| -> Result<Vec<RevertFilePreview>, HostError> {
            let mut files = Vec::with_capacity(sections.len());
            for (index, section) in sections.iter().enumerate() {
                let path = section_path(section)
                    .ok_or_else(|| HostError::message("a patch section has no file path"))?;
                let added = count_patch_lines(section, b'+');
                let removed = count_patch_lines(section, b'-');
                let binary = section
                    .split(|byte| *byte == b'\n')
                    .any(|line| line.starts_with(b"Binary files "));
                let header = String::from_utf8_lossy(section);
                let is_added = header.lines().any(|line| line.trim() == "--- /dev/null");
                let is_deleted = header.lines().any(|line| line.trim() == "+++ /dev/null");
                let section_file = temp.join(format!("{index:04}.patch"));
                std::fs::write(&section_file, section)?;
                let reverse_ok = git_apply_check(&root, &section_file, true);
                let (status, detail) = if binary {
                    (
                        "overwrite",
                        "Binary patches cannot be applied automatically; review the file first."
                            .to_string(),
                    )
                } else if reverse_ok {
                    if is_added {
                        (
                            "delete",
                            "The file was created by this step and will be deleted.".to_string(),
                        )
                    } else if is_deleted {
                        (
                            "restore",
                            "The deleted file will be restored from the step patch.".to_string(),
                        )
                    } else {
                        (
                            "restore",
                            "The step's edits will be removed from this file.".to_string(),
                        )
                    }
                } else if git_apply_check(&root, &section_file, false) {
                    (
                        "preserve",
                        "This file already matches the state before the step; it stays untouched."
                            .to_string(),
                    )
                } else {
                    (
                        "overwrite",
                        "Changes made after this step overlap the reverted range; confirm before applying."
                            .to_string(),
                    )
                };
                files.push(RevertFilePreview {
                    path,
                    status: status.to_string(),
                    added,
                    removed,
                    binary,
                    detail,
                });
            }
            Ok(files)
        })();
        let _ = std::fs::remove_dir_all(&temp);
        let files = preview?;
        let overwrite_count = files
            .iter()
            .filter(|file| file.status == "overwrite")
            .count();
        let reversible = files
            .iter()
            .any(|file| matches!(file.status.as_str(), "restore" | "delete"));
        let reason = if !reversible && overwrite_count == 0 {
            Some("Every file already matches the pre-step state.".to_string())
        } else if overwrite_count > 0 {
            Some("Conflicting files need explicit overwrite confirmation.".to_string())
        } else {
            None
        };
        Ok(RevertPreview {
            session_id: meta.id,
            step,
            files,
            can_revert: reversible,
            overwrite_count,
            reason,
        })
    }

    pub fn trace(&self, options: &TraceOptions) -> Result<TraceReport, HostError> {
        let (meta, _) =
            if let Some(session) = options.session.as_deref().filter(|value| !value.is_empty()) {
                find_session(&self.home, session)?
            } else {
                let mut sessions = list_sessions(&self.home)?;
                if sessions.is_empty() {
                    return Err(HostError::message("no sessions found"));
                }
                let meta = sessions.remove(0);
                let dir = self.home.session_dir(&meta.id);
                (meta, dir)
            };
        let session_dir = self.home.session_dir(&meta.id);
        let _lock = SessionLock::acquire(&session_dir, &meta.id)?;
        let dir = self.home.trace_dir().join(&meta.id);
        let entries = trace::read_index(&dir)?;
        if entries.is_empty() {
            return Ok(TraceReport {
                session_id: meta.id,
                text: "No model calls were traced for this session.\n".to_string(),
                verified: true,
            });
        }
        let mut verified = true;
        let mut text = String::new();
        if options.verify {
            let problems = trace::verify(&dir)?;
            if problems.is_empty() {
                text.push_str("Trace verification passed.\n");
            } else {
                verified = false;
                text.push_str("Trace verification failed:\n");
                for problem in problems {
                    text.push_str(&format!("- {problem}\n"));
                }
            }
        }
        if options.request {
            for entry in &entries {
                let request = trace::read_request(&dir, entry)?;
                text.push_str(&format!(
                    "## call {}\n```json\n{}\n```\n",
                    entry.seq,
                    serde_json::to_string_pretty(&request)?
                ));
            }
        } else {
            for entry in &entries {
                text.push_str(&format_trace_entry(entry));
            }
        }
        Ok(TraceReport {
            session_id: meta.id,
            text,
            verified,
        })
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
            attachments.push(prepare_attachment(&path)?);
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
        if fresh_context {
            let trusted = config.project_trusted(&project_root(&cwd));
            let mut context = ContextFile::empty();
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
            context
                .items
                .push(user_message_with_images(&task, &image_urls));
            store
                .save(&context)
                .map_err(|error| HostError::message(format!("failed to save context: {error}")))?;
        }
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
        let user_event = log.append(Event::UserMessage {
            session_id: meta.id.clone(),
            text: task.clone(),
            images: attachments
                .iter()
                .map(|attachment| attachment.summary.clone())
                .collect(),
        });
        emit(user_event);
        let trace_sink = Arc::new(FileTraceSink::new(self.home.trace_dir().join(&meta.id))?);
        let absolute_session_dir = session_dir
            .canonicalize()
            .unwrap_or_else(|_| session_dir.clone());
        let progress_updates = config.progress_updates.unwrap_or(options.interactive);
        let instructions =
            interactive_system_prompt(&absolute_session_dir.join("context.json"), progress_updates);
        let turn_number = meta.user_turns + 1;
        let approval_policy = if options.interactive {
            config.approval_policy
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
                .unwrap_or(4)
                .min(100),
            stream_max_retries: resolved.connection.stream_max_retries.unwrap_or(5).min(100),
            context_window,
            preview_bytes: 40_000,
            bash_default_timeout_s: 120,
            bash_max_timeout_s: 86_400,
            interactive: options.interactive,
            progress_updates,
            approval_policy,
            questions_enabled: options.interactive,
            max_cost_usd: config.max_cost_usd,
            shell_environment_policy: config.shell_environment_policy.clone(),
            price: price_for(&resolved.connection.model),
            trace: Some(trace_sink),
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
            };
            agent.run_turn(&options.cancel, &mut callback, &mut input)
        };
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
                id: format!("checkpoint-{}", Uuid::new_v4().simple()),
                turn: turn_number,
                created_at: now_string(),
                turn_status,
                steps: checkpoint_steps,
                files: checkpoint_files,
                file_count,
            };
            let stored = log.append(Event::CheckpointCreated {
                session_id: meta.id.clone(),
                checkpoint,
            });
            emit(stored);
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
                let _ = save_session(&session_dir, &meta);
                Err(HostError::Agent(error))
            }
        }
    }

    fn provider_config(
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
            stream_timeout: connection
                .stream_idle_timeout_ms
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
        if let Some(reasoning_effort) = &options.reasoning_effort {
            connection.reasoning_effort = Some(reasoning_effort.clone());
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
}

impl UserInput for HostInput {
    fn approve(
        &mut self,
        request: ApprovalRequest,
        cancel: &CancelToken,
        emit: &mut dyn FnMut(Event),
    ) -> ApprovalResolution {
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

struct CredentialStatus {
    credential: String,
    kind: String,
    ready: bool,
    guidance: Option<String>,
    oauth_account: Option<String>,
    oauth_expires_at: Option<i64>,
}

fn credential_status(service: &str, connection: &Connection, auth: &AuthStore) -> CredentialStatus {
    if let Some(oauth_service) = connection.oauth.as_deref() {
        if let Some(account) = auth.oauth_account(oauth_service) {
            let who = account
                .email
                .clone()
                .unwrap_or_else(|| account.account_id.clone());
            let expired =
                account.expires_at > 0 && account.expires_at <= chrono::Utc::now().timestamp();
            return CredentialStatus {
                credential: format!("oauth ({who})"),
                kind: "oauth".to_string(),
                ready: true,
                guidance: expired.then(|| {
                    format!(
                        "OAuth session for {oauth_service} expired; sign in again or the next request will refresh it."
                    )
                }),
                oauth_account: Some(who),
                oauth_expires_at: Some(account.expires_at),
            };
        }
        return CredentialStatus {
            credential: format!("oauth ({oauth_service}, missing)"),
            kind: "missing".to_string(),
            ready: false,
            guidance: Some(format!("Sign in with ChatGPT to connect {service}.")),
            oauth_account: None,
            oauth_expires_at: None,
        };
    }
    if let Some(env_name) = connection
        .api_key_env
        .as_deref()
        .filter(|name| !name.is_empty())
    {
        if std::env::var(env_name)
            .ok()
            .is_some_and(|value| !value.is_empty())
        {
            return CredentialStatus {
                credential: format!("environment {env_name}"),
                kind: "environment".to_string(),
                ready: true,
                guidance: None,
                oauth_account: None,
                oauth_expires_at: None,
            };
        }
        if auth.api_key(env_name).is_some() {
            return CredentialStatus {
                credential: format!("saved {env_name}"),
                kind: "saved".to_string(),
                ready: true,
                guidance: None,
                oauth_account: None,
                oauth_expires_at: None,
            };
        }
        return CredentialStatus {
            credential: format!("missing {env_name}"),
            kind: "missing".to_string(),
            ready: false,
            guidance: Some(format!(
                "Missing {env_name}. Export {env_name} in your shell or save an API key for {service}."
            )),
            oauth_account: None,
            oauth_expires_at: None,
        };
    }
    CredentialStatus {
        credential: "no key".to_string(),
        kind: "none".to_string(),
        ready: false,
        guidance: Some(format!(
            "No API key is configured for {service}. Run `dot-code login {service} --api-key ...` or add a key here."
        )),
        oauth_account: None,
        oauth_expires_at: None,
    }
}

fn preset_connection(preset: &Preset, model: Option<&str>) -> Connection {
    let mut connection = Connection::new(
        preset.provider,
        preset.api_base,
        model.unwrap_or(preset.default_model),
    );
    connection.api_key_env = Some(preset.api_key_env.to_string());
    connection
}

fn resolve_connection(config: &Config, name: &str) -> Result<Connection, HostError> {
    if let Some(connection) = config.connections.get(name) {
        return Ok(connection.clone());
    }
    if let Some(preset) = preset(name) {
        return Ok(preset_connection(preset, None));
    }
    Err(HostError::message(format!("unknown connection {name}")))
}

fn service_env_name(service: &str) -> String {
    format!(
        "DOT_CODE_{}_API_KEY",
        service
            .chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() {
                    character.to_ascii_uppercase()
                } else {
                    '_'
                }
            })
            .collect::<String>()
    )
}

fn patch_sections(bytes: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut offset = 0;
    for line in bytes.split_inclusive(|byte| *byte == b'\n') {
        if line.starts_with(b"diff --git ") {
            starts.push(offset);
        }
        offset += line.len();
    }
    starts
        .iter()
        .enumerate()
        .map(|(index, start)| {
            let end = starts.get(index + 1).copied().unwrap_or(bytes.len());
            &bytes[*start..end]
        })
        .collect()
}

fn section_path(section: &[u8]) -> Option<String> {
    let first = section.split(|byte| *byte == b'\n').next()?;
    let first = std::str::from_utf8(first)
        .ok()?
        .strip_prefix("diff --git ")?;
    let tokens = patch_tokens(first);
    let target = tokens.last()?;
    Some(
        target
            .strip_prefix("b/")
            .unwrap_or(target.as_str())
            .to_string(),
    )
}

fn patch_tokens(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut escaped = false;
    for character in line.chars() {
        if escaped {
            current.push(character);
            escaped = false;
            continue;
        }
        if quoted && character == '\\' {
            escaped = true;
            continue;
        }
        if character == '"' {
            quoted = !quoted;
            continue;
        }
        if !quoted && character.is_whitespace() {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
        } else {
            current.push(character);
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn count_patch_lines(section: &[u8], sign: u8) -> u32 {
    let mut in_hunk = false;
    let mut count = 0;
    for line in section.split(|byte| *byte == b'\n') {
        if line.starts_with(b"@@") {
            in_hunk = true;
        } else if in_hunk && line.first() == Some(&sign) {
            count += 1;
        }
    }
    count
}

fn git_apply_check(root: &Path, patch: &Path, reverse: bool) -> bool {
    let mut command = Command::new("git");
    command
        .arg("--no-optional-locks")
        .args(["-c", "core.fileMode=false"])
        .arg("-C")
        .arg(root)
        .arg("apply");
    if reverse {
        command.arg("--reverse");
    }
    command
        .arg("--check")
        .arg(patch)
        .output()
        .is_ok_and(|output| output.status.success())
}

fn session_patch_path(dir: &Path, step: u32) -> Result<PathBuf, HostError> {
    if step == 0 {
        return Err(HostError::message("step 0 has no recorded changes"));
    }
    let changes_dir = dir.join("changes");
    let patch = changes::patch_file(&changes_dir, step);
    if !patch.is_file() {
        return Err(HostError::message(format!(
            "step {step} has no recorded changes"
        )));
    }
    let real = patch.canonicalize()?;
    let root = changes_dir.canonicalize()?;
    if real.parent() != Some(root.as_path()) {
        return Err(HostError::message("invalid patch path"));
    }
    Ok(real)
}

fn read_chunk(
    path: &Path,
    offset: u64,
    limit: usize,
    stop_at_newline: bool,
) -> Result<OutputChunk, HostError> {
    let size = std::fs::metadata(path)?.len();
    let start = offset.min(size);
    let limit = limit.clamp(1, 256 * 1024);
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = vec![0_u8; limit + 4];
    let read = file.read(&mut bytes)?;
    bytes.truncate(read);
    let max = bytes.len().min(limit);
    let mut end = text_boundary(&bytes, max);
    if stop_at_newline
        && end > 0
        && start + (end as u64) < size
        && bytes[..end].last() != Some(&b'\n')
    {
        if let Some(position) = bytes[..end].iter().rposition(|byte| *byte == b'\n') {
            end = position + 1;
        }
    }
    let text = String::from_utf8_lossy(&bytes[..end]).into_owned();
    let next_offset = start + end as u64;
    Ok(OutputChunk {
        text,
        next_offset,
        eof: next_offset >= size,
        size,
    })
}

fn text_boundary(bytes: &[u8], limit: usize) -> usize {
    let mut end = limit.min(bytes.len());
    if let Ok(text) = std::str::from_utf8(bytes) {
        while end > 0 && !text.is_char_boundary(end) {
            end -= 1;
        }
        return end;
    }
    while end > 0 {
        match std::str::from_utf8(&bytes[..end]) {
            Ok(_) => return end,
            Err(error) if error.error_len().is_none() => end = error.valid_up_to(),
            Err(_) => break,
        }
    }
    if end == 0 {
        limit.min(bytes.len())
    } else {
        end
    }
}

#[cfg(target_os = "macos")]
fn open_command(path: &Path) -> Command {
    let mut command = Command::new("open");
    command.arg(path);
    command
}

#[cfg(target_os = "windows")]
fn open_command(path: &Path) -> Command {
    let mut command = Command::new("cmd");
    command.args(["/C", "start"]).arg("").arg(path);
    command
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_command(path: &Path) -> Command {
    let mut command = Command::new("xdg-open");
    command.arg(path);
    command
}

fn format_trace_entry(entry: &TraceEntry) -> String {
    let usage = entry
        .usage
        .as_ref()
        .map(|usage| {
            let input = usage
                .get("input_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let output = usage
                .get("output_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            format!("input={input} output={output}")
        })
        .unwrap_or_else(|| "usage=none".to_string());
    format!(
        "{:06}\t{}\t{}\t{}\t{}\n",
        entry.seq,
        entry.status.as_deref().unwrap_or("unknown"),
        entry.provider.as_deref().unwrap_or("unknown"),
        entry.model.as_deref().unwrap_or("unknown"),
        usage
    )
}

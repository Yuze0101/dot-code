use crate::catalog::{context_window as catalog_context_window, preset, Preset};
use crate::error::HostError;
use crate::home::{write_atomic, Home};
use crate::permissions::PermissionEffect;
use dot_code_core::interaction::ApprovalPolicy;
use dot_code_core::provider::ProviderKind;
use dot_code_core::shellenv::ShellEnvironmentPolicy;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub const CONFIG_VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub default_connection: Option<String>,
    #[serde(default)]
    pub connections: BTreeMap<String, Connection>,
    #[serde(default)]
    pub projects: BTreeMap<String, bool>,
    #[serde(default)]
    pub recent_dirs: Vec<String>,
    #[serde(default)]
    pub ignored_projects: Vec<String>,
    #[serde(default)]
    pub max_cost_usd: Option<f64>,
    #[serde(default)]
    pub progress_updates: Option<bool>,
    #[serde(default)]
    pub approval_policy: ApprovalPolicy,
    #[serde(default)]
    pub shell_environment_policy: Option<ShellEnvironmentPolicy>,
    #[serde(default)]
    pub tool_permissions: BTreeMap<String, PermissionEffect>,
    #[serde(default)]
    pub session_reads: BTreeMap<String, u64>,
    #[serde(default)]
    pub hidden_release_versions: Vec<String>,
    #[serde(default)]
    pub bash_timeout_s: Option<u64>,
    #[serde(default)]
    pub request_max_retries: Option<u32>,
    #[serde(default)]
    pub stream_max_retries: Option<u32>,
    #[serde(default)]
    pub stream_idle_timeout_ms: Option<u64>,
    #[serde(default)]
    pub retry_budget_s: Option<u64>,
    #[serde(default)]
    pub unbounded_connection_retries: Option<bool>,
    #[serde(default)]
    pub mcp_servers: BTreeMap<String, McpServerConfig>,
    #[serde(default)]
    pub project_scripts: BTreeMap<String, Vec<ProjectScript>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub model_metadata: BTreeMap<String, BTreeMap<String, ModelMetadata>>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            default_connection: None,
            connections: BTreeMap::new(),
            projects: BTreeMap::new(),
            recent_dirs: Vec::new(),
            ignored_projects: Vec::new(),
            max_cost_usd: None,
            progress_updates: None,
            approval_policy: ApprovalPolicy::AllowAll,
            shell_environment_policy: None,
            tool_permissions: BTreeMap::new(),
            session_reads: BTreeMap::new(),
            hidden_release_versions: Vec::new(),
            bash_timeout_s: None,
            request_max_retries: None,
            stream_max_retries: None,
            stream_idle_timeout_ms: None,
            retry_budget_s: None,
            unbounded_connection_retries: None,
            mcp_servers: BTreeMap::new(),
            project_scripts: BTreeMap::new(),
            model_metadata: BTreeMap::new(),
        }
    }
}

fn default_version() -> u32 {
    CONFIG_VERSION
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelMetadata {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_efforts: Option<Vec<String>>,
}

impl ModelMetadata {
    pub fn is_empty(&self) -> bool {
        self.context_window.is_none() && self.reasoning_efforts.is_none()
    }

    pub fn merge_from(&mut self, other: &ModelMetadata) {
        if self.context_window.is_none() {
            self.context_window = other.context_window;
        }
        if self.reasoning_efforts.is_none() {
            self.reasoning_efforts = other.reasoning_efforts.clone();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextWindowSource {
    Manual,
    Model,
    Catalog,
}

pub fn resolve_context_window(
    manual: Option<u64>,
    metadata: Option<&ModelMetadata>,
    model: &str,
) -> (Option<u64>, Option<ContextWindowSource>) {
    if let Some(window) = manual.filter(|value| *value > 0) {
        return (Some(window), Some(ContextWindowSource::Manual));
    }
    if let Some(window) = metadata
        .and_then(|metadata| metadata.context_window)
        .filter(|value| *value > 0)
    {
        return (Some(window), Some(ContextWindowSource::Model));
    }
    match catalog_context_window(model) {
        Some(window) => (Some(window), Some(ContextWindowSource::Catalog)),
        None => (None, None),
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Connection {
    pub provider: ProviderKind,
    pub api_base: String,
    pub model: String,
    #[serde(default)]
    pub api_key_env: Option<String>,
    #[serde(default)]
    pub oauth: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub max_output_tokens: Option<u32>,
    #[serde(default)]
    pub request_timeout_s: Option<u64>,
    #[serde(default)]
    pub stream_timeout_s: Option<u64>,
    #[serde(default)]
    pub stream_idle_timeout_ms: Option<u64>,
    #[serde(default)]
    pub context_window: Option<u64>,
    #[serde(default)]
    pub request_max_retries: Option<u32>,
    #[serde(default)]
    pub stream_max_retries: Option<u32>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub request_extra: Option<Value>,
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub model_metadata: BTreeMap<String, ModelMetadata>,
    #[serde(default)]
    pub image_max_bytes: Option<u32>,
}

impl Connection {
    pub fn new(
        provider: ProviderKind,
        api_base: impl Into<String>,
        model: impl Into<String>,
    ) -> Self {
        Self {
            provider,
            api_base: api_base.into(),
            model: model.into(),
            api_key_env: None,
            oauth: None,
            reasoning_effort: None,
            max_output_tokens: None,
            request_timeout_s: None,
            stream_timeout_s: None,
            stream_idle_timeout_ms: None,
            context_window: None,
            request_max_retries: None,
            stream_max_retries: None,
            headers: BTreeMap::new(),
            request_extra: None,
            models: Vec::new(),
            model_metadata: BTreeMap::new(),
            image_max_bytes: None,
        }
    }
}

pub fn preset_connection(preset: &Preset, model: Option<&str>) -> Connection {
    let mut connection = Connection::new(
        preset.provider,
        preset.api_base,
        model.unwrap_or(preset.default_model),
    );
    connection.api_key_env = Some(preset.api_key_env.to_string());
    connection
}

pub fn resolve_connection(config: &Config, name: &str) -> Result<Connection, HostError> {
    if let Some(connection) = config.connections.get(name) {
        return Ok(connection.clone());
    }
    if let Some(preset) = preset(name) {
        return Ok(preset_connection(preset, None));
    }
    Err(HostError::message(format!("unknown connection {name}")))
}

impl Config {
    pub fn load(home: &Home) -> Result<Self, HostError> {
        let path = home.config_path();
        match fs::read_to_string(&path) {
            Ok(text) => Ok(serde_json::from_str(&text)?),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.into()),
        }
    }

    pub fn save(&self, home: &Home) -> Result<(), HostError> {
        let path = home.config_path();
        if let Ok(text) = fs::read_to_string(&path) {
            if serde_json::from_str::<Config>(&text).is_ok() {
                write_atomic(&home.config_backup_path(), text.as_bytes(), true)?;
            }
        }
        let mut bytes = serde_json::to_vec_pretty(self)?;
        bytes.push(b'\n');
        write_atomic(&path, &bytes, true)?;
        Ok(())
    }

    pub fn select_default(&self) -> Option<(String, Connection)> {
        if let Some(name) = &self.default_connection {
            if let Some(connection) = self.connections.get(name) {
                return Some((name.clone(), connection.clone()));
            }
        }
        if self.connections.len() == 1 {
            return self
                .connections
                .iter()
                .next()
                .map(|(name, connection)| (name.clone(), connection.clone()));
        }
        None
    }

    pub fn project_trusted(&self, root: &Path) -> bool {
        self.projects
            .get(&root.to_string_lossy().into_owned())
            .copied()
            .unwrap_or(false)
    }

    pub fn set_project_trusted(&mut self, root: &Path, trusted: bool) {
        self.projects
            .insert(root.to_string_lossy().into_owned(), trusted);
    }

    pub fn remember_dir(&mut self, dir: &str) {
        let dir = dir.trim();
        if dir.is_empty() {
            return;
        }
        self.recent_dirs.retain(|existing| existing != dir);
        self.recent_dirs.insert(0, dir.to_string());
        self.recent_dirs.truncate(8);
    }

    pub fn forget_dir(&mut self, dir: &str) {
        self.recent_dirs.retain(|existing| existing != dir);
        self.projects.remove(dir);
    }

    pub fn ignore_dir(&mut self, dir: &str) {
        let dir = dir.trim();
        if dir.is_empty() {
            return;
        }
        if !self.ignored_projects.iter().any(|existing| existing == dir) {
            self.ignored_projects.push(dir.to_string());
        }
    }

    pub fn unignore_dir(&mut self, dir: &str) {
        self.ignored_projects.retain(|existing| existing != dir);
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct McpServerConfig {
    pub name: String,
    pub target: String,
    #[serde(default)]
    pub env_pairs: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectScript {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub setup: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectScripts {
    pub items: Vec<ProjectScript>,
}

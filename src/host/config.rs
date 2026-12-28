use crate::host::Home;
use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Config {
    /// Model chosen when a session has no explicit model.
    #[serde(default)]
    pub default_model: Option<String>,
    /// Default selection: "auto" or a single code mode ID.
    #[serde(default)]
    pub tool: Option<String>,
    /// Providers allowed in Auto mode; empty/None means all discovered modes.
    #[serde(default)]
    pub auto_providers: Option<Vec<String>>,
    /// Default reasoning effort, clamped to the model's supported levels.
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    /// Optional magpie gateway URL override.
    #[serde(default)]
    pub gateway: Option<String>,
    /// Open-web page fetch configuration.
    #[serde(default)]
    pub web: crate::core::web::WebConfig,
    /// Check GitHub releases for a newer version on frontend startup (default true).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_updates: Option<bool>,
    /// Spawn budget for isomorphic workers (`dot-code field spawn`).
    #[serde(default)]
    pub workers: WorkersConfig,
}

fn default_true() -> bool {
    true
}

fn default_max_depth() -> u32 {
    2
}

fn default_max_children() -> u32 {
    4
}

fn default_max_concurrent() -> u32 {
    8
}

fn default_timeout_secs() -> u64 {
    900
}

fn default_auto_wake_max_turns() -> u32 {
    4
}

/// Budget/convention settings enforced by `dot-code field spawn`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkersConfig {
    /// Allow workers to spawn new isomorphic workers (default true).
    #[serde(default = "default_true")]
    pub spawn_enabled: bool,
    /// Maximum spawn nesting depth; a root worker is depth 0 (default 2).
    #[serde(default = "default_max_depth")]
    pub max_depth: u32,
    /// Maximum direct children one parent session may spawn (default 4).
    #[serde(default = "default_max_children")]
    pub max_children: u32,
    /// Maximum simultaneously live spawned workers per workspace (default 8).
    #[serde(default = "default_max_concurrent")]
    pub max_concurrent: u32,
    /// Wall-clock budget for one spawned worker in seconds; 0 means unlimited (default 900).
    #[serde(default = "default_timeout_secs")]
    pub timeout_secs: u64,
    /// Maximum consecutive auto-woken peer turns between user inputs; 0 disables (default 4).
    #[serde(default = "default_auto_wake_max_turns")]
    pub auto_wake_max_turns: u32,
}

impl Default for WorkersConfig {
    fn default() -> Self {
        Self {
            spawn_enabled: default_true(),
            max_depth: default_max_depth(),
            max_children: default_max_children(),
            max_concurrent: default_max_concurrent(),
            timeout_secs: default_timeout_secs(),
            auto_wake_max_turns: default_auto_wake_max_turns(),
        }
    }
}

impl Config {
    pub fn update_check_enabled(&self) -> bool {
        self.check_updates.unwrap_or(true)
    }

    pub fn load(home: &Home) -> Result<Self> {
        match std::fs::read_to_string(home.config_path()) {
            Ok(text) => Ok(serde_json::from_str(&text)?),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.into()),
        }
    }

    pub fn save(&self, home: &Home) -> Result<()> {
        home.ensure()?;
        let mut bytes = serde_json::to_vec_pretty(self)?;
        bytes.push(b'\n');
        crate::core::session::write_atomic(&home.config_path(), &bytes)
            .map_err(anyhow::Error::msg)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workers_budget_defaults_and_partial_deserialization() {
        let config: Config = serde_json::from_str("{}").unwrap();
        assert!(config.workers.spawn_enabled);
        assert_eq!(config.workers.max_depth, 2);
        assert_eq!(config.workers.max_children, 4);
        assert_eq!(config.workers.max_concurrent, 8);
        assert_eq!(config.workers.timeout_secs, 900);
        assert_eq!(config.workers.auto_wake_max_turns, 4);

        let partial: Config =
            serde_json::from_str(r#"{"workers":{"spawn_enabled":false,"max_depth":0}}"#).unwrap();
        assert!(!partial.workers.spawn_enabled);
        assert_eq!(partial.workers.max_depth, 0);
        assert_eq!(partial.workers.max_children, 4);
        assert_eq!(partial.workers.timeout_secs, 900);
        assert_eq!(partial.workers.auto_wake_max_turns, 4);
    }
}

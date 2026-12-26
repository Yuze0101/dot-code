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
    /// Check GitHub releases for a newer version on TUI startup (default true).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_updates: Option<bool>,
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

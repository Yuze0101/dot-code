use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Home {
    root: PathBuf,
}

impl Home {
    pub fn discover() -> Result<Self> {
        if let Some(value) = std::env::var_os("DOT_CODE_HOME").filter(|value| !value.is_empty()) {
            return Ok(Self::at(value));
        }
        let base = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .context("Cannot determine home directory; set DOT_CODE_HOME")?;
        Ok(Self::at(PathBuf::from(base).join(".dot-code")))
    }

    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn sessions_dir(&self) -> PathBuf {
        self.root.join("sessions")
    }

    pub fn session_dir(&self, id: &str) -> PathBuf {
        self.sessions_dir().join(id)
    }

    pub fn config_path(&self) -> PathBuf {
        self.root.join("config.json")
    }

    pub fn ensure(&self) -> Result<()> {
        std::fs::create_dir_all(self.sessions_dir())
            .with_context(|| format!("Cannot create {}", self.sessions_dir().display()))?;
        Ok(())
    }
}

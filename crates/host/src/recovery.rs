use crate::config::Config;
use crate::error::HostError;
use crate::files;
use crate::home::{ensure_dir, write_atomic};
use crate::host::Host;
use crate::session_store::{list_sessions, now_string};
use dot_code_core::context::ContextFile;
use serde::Serialize;
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoverySummaryItem {
    pub label: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryIssue {
    pub kind: String,
    pub session_id: Option<String>,
    pub path: String,
    pub summary: String,
    pub backup_available: bool,
    pub backup_reason: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryStatus {
    pub available: bool,
    pub reason: Option<String>,
    pub needs_recovery: bool,
    pub state: String,
    pub tone: Option<String>,
    pub title: String,
    pub detail: String,
    pub summary: Vec<RecoverySummaryItem>,
    pub backup_available: bool,
    pub backup_reason: Option<String>,
    pub backup_path: Option<String>,
    pub config_backup_available: bool,
    pub config_backup_path: Option<String>,
    pub data_dir_available: bool,
    pub diagnostics_available: bool,
    pub recovered_label: Option<String>,
    pub error: Option<String>,
    pub issues: Vec<RecoveryIssue>,
}

impl Host {
    pub fn recovery_status(&self) -> RecoveryStatus {
        if fs::read_dir(self.home.root()).is_err() {
            let reason = format!(
                "Host data directory is not readable: {}",
                self.home.root().display()
            );
            return RecoveryStatus {
                available: false,
                reason: Some(reason.clone()),
                needs_recovery: true,
                state: "failed".to_string(),
                tone: Some("danger".to_string()),
                title: "Host data directory is unavailable".to_string(),
                detail: reason.clone(),
                backup_reason: Some(reason.clone()),
                data_dir_available: false,
                diagnostics_available: false,
                error: Some(reason),
                ..RecoveryStatus::default()
            };
        }
        let mut issues = Vec::new();
        let mut summary = Vec::new();
        let config_damaged = match Config::load(&self.home) {
            Ok(_) => None,
            Err(error) => Some(error.to_string()),
        };
        let config_backup = read_config(&self.home.config_backup_path());
        let config_backup_valid = config_backup.is_some();
        let mut backup_available = config_damaged.is_some() && config_backup_valid;
        if let Some(detail) = &config_damaged {
            summary.push(RecoverySummaryItem {
                label: "config.json".to_string(),
                value: truncate(detail, 96),
            });
            if config_backup_valid {
                summary.push(RecoverySummaryItem {
                    label: "Backup".to_string(),
                    value: self.home.config_backup_path().display().to_string(),
                });
            }
            issues.push(RecoveryIssue {
                kind: "config_damaged".to_string(),
                session_id: None,
                path: self.home.config_path().display().to_string(),
                summary: detail.clone(),
                backup_available: config_backup_valid,
                backup_reason: (!config_backup_valid)
                    .then(|| "No valid config.json backup is available.".to_string()),
            });
        }
        let mut interrupted = 0_u32;
        let mut context_damaged = 0_u32;
        let mut context_fallbacks = 0_u32;
        let sessions = match list_sessions(&self.home) {
            Ok(sessions) => sessions,
            Err(error) => {
                issues.push(RecoveryIssue {
                    kind: "sessions_unreadable".to_string(),
                    session_id: None,
                    path: self.home.sessions_dir().display().to_string(),
                    summary: error.to_string(),
                    backup_available: false,
                    backup_reason: Some("Session metadata could not be scanned.".to_string()),
                });
                Vec::new()
            }
        };
        for meta in &sessions {
            if meta.status == "interrupted" {
                interrupted += 1;
                issues.push(RecoveryIssue {
                    kind: "interrupted_session".to_string(),
                    session_id: Some(meta.id.clone()),
                    path: self.home.session_dir(&meta.id).display().to_string(),
                    summary: format!("{} stopped before the turn finished", meta.title),
                    backup_available: false,
                    backup_reason: Some(
                        "Interrupted session history is preserved on disk; no earlier snapshot is stored."
                            .to_string(),
                    ),
                });
            }
            let dir = self.home.session_dir(&meta.id);
            let current = context_valid(&dir.join("context.json"));
            if let Err(error) = current {
                context_damaged += 1;
                let last_good_path = dir.join("context.last-good.json");
                let fallback = context_valid(&last_good_path).is_ok();
                if fallback {
                    context_fallbacks += 1;
                    backup_available = true;
                }
                issues.push(RecoveryIssue {
                    kind: "context_damaged".to_string(),
                    session_id: Some(meta.id.clone()),
                    path: dir.join("context.json").display().to_string(),
                    summary: error,
                    backup_available: fallback,
                    backup_reason: (!fallback)
                        .then(|| "The damaged context has no valid last-good copy.".to_string()),
                });
            }
        }
        if interrupted > 0 {
            summary.push(RecoverySummaryItem {
                label: "Interrupted sessions".to_string(),
                value: interrupted.to_string(),
            });
        }
        if context_damaged > 0 {
            summary.push(RecoverySummaryItem {
                label: "Context fallbacks".to_string(),
                value: format!("{context_fallbacks}/{context_damaged}"),
            });
        }
        let needs_recovery = config_damaged.is_some()
            || interrupted > 0
            || context_damaged > 0
            || issues
                .iter()
                .any(|issue| issue.kind == "sessions_unreadable");
        backup_available = backup_available || context_fallbacks > 0;
        let backup_reason = if backup_available {
            None
        } else if config_damaged.is_some() {
            Some("No valid config.json backup is available.".to_string())
        } else if context_damaged > 0 {
            Some("The damaged session context has no valid last-good copy.".to_string())
        } else if interrupted > 0 {
            Some(
                "Interrupted session history is preserved on disk; no earlier snapshot is stored."
                    .to_string(),
            )
        } else if config_backup_valid {
            Some("No recovery is needed; a config backup is available.".to_string())
        } else {
            Some("No backup has been recorded yet.".to_string())
        };
        let (tone, title, detail) = if config_damaged.is_some() {
            (
                Some("danger".to_string()),
                "Configuration file is damaged".to_string(),
                if config_backup_valid {
                    "config.json could not be parsed; a valid backup is available to restore."
                        .to_string()
                } else {
                    "config.json could not be parsed and no valid backup is available.".to_string()
                },
            )
        } else if context_damaged > 0 {
            (
                Some("danger".to_string()),
                "Session context needs recovery".to_string(),
                if context_fallbacks > 0 {
                    format!(
                        "{context_damaged} session context file(s) are damaged; {context_fallbacks} last-good copy/copies are available."
                    )
                } else {
                    format!(
                        "{context_damaged} session context file(s) are damaged and no last-good copy is available."
                    )
                },
            )
        } else if interrupted > 0 {
            (
                Some("warning".to_string()),
                "Interrupted sessions detected".to_string(),
                format!(
                    "{interrupted} session(s) stopped before their turn finished. Their files and event history are preserved."
                ),
            )
        } else {
            (None, String::new(), String::new())
        };
        RecoveryStatus {
            available: true,
            reason: None,
            needs_recovery,
            state: "idle".to_string(),
            tone,
            title,
            detail,
            summary,
            backup_available,
            backup_reason,
            backup_path: (config_damaged.is_some() && config_backup_valid)
                .then(|| self.home.config_backup_path().display().to_string()),
            config_backup_available: config_backup_valid,
            config_backup_path: config_backup_valid
                .then(|| self.home.config_backup_path().display().to_string()),
            data_dir_available: true,
            diagnostics_available: true,
            recovered_label: None,
            error: None,
            issues,
        }
    }

    pub fn recover_from_backup(&self) -> Result<String, HostError> {
        let mut restored = Vec::new();
        if Config::load(&self.home).is_err() {
            let backup_path = self.home.config_backup_path();
            if read_config(&backup_path).is_some() {
                let bytes = fs::read(&backup_path)?;
                write_atomic(&self.home.config_path(), &bytes, true)?;
                restored.push("config.json".to_string());
            }
        }
        for meta in list_sessions(&self.home).unwrap_or_default() {
            let dir = self.home.session_dir(&meta.id);
            let context_path = dir.join("context.json");
            let last_good_path = dir.join("context.last-good.json");
            if context_valid(&context_path).is_err() && context_valid(&last_good_path).is_ok() {
                let bytes = fs::read(&last_good_path)?;
                write_atomic(&context_path, &bytes, true)?;
                restored.push(format!("{}/context.json", meta.id));
            }
        }
        if restored.is_empty() {
            return Err(HostError::message(
                "No valid backup is available to restore.",
            ));
        }
        Ok(format!(
            "Restored {} file(s) from backup: {}",
            restored.len(),
            restored.join(", ")
        ))
    }

    pub fn reset_config(&self) -> Result<String, HostError> {
        Config::default().save(&self.home)?;
        Ok("Reset config.json to defaults.".to_string())
    }

    pub fn export_diagnostics(&self) -> Result<String, HostError> {
        let dir = self.home.root().join("diagnostics");
        ensure_dir(&dir, true)?;
        let path = dir.join(format!(
            "diagnostics-{}-{}.json",
            chrono::Utc::now().format("%Y%m%d-%H%M%S"),
            &uuid::Uuid::new_v4().simple().to_string()[..8]
        ));
        let report = serde_json::json!({
            "generatedAt": now_string(),
            "hostVersion": env!("CARGO_PKG_VERSION"),
            "dataDir": self.home.root().display().to_string(),
            "configPath": self.home.config_path().display().to_string(),
            "recovery": self.recovery_status(),
            "sessionCount": self.sessions().map(|sessions| sessions.len()).unwrap_or(0),
        });
        let mut bytes = serde_json::to_vec_pretty(&report)?;
        bytes.push(b'\n');
        write_atomic(&path, &bytes, true)?;
        Ok(path.display().to_string())
    }

    pub fn open_data_dir(&self) -> Result<(), HostError> {
        self.home.ensure()?;
        let mut command = files::open_command(self.home.root());
        let status = command.status().map_err(|error| {
            HostError::message(format!("failed to open data directory: {error}"))
        })?;
        if status.success() {
            Ok(())
        } else {
            Err(HostError::message("failed to open data directory"))
        }
    }
}

fn read_config(path: &Path) -> Option<Config> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn context_valid(path: &Path) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|error| format!("could not read file: {error}"))?;
    ContextFile::parse(&bytes).map(|_| ())
}

fn truncate(value: &str, limit: usize) -> String {
    if value.chars().count() <= limit {
        return value.to_string();
    }
    value.chars().take(limit).collect::<String>() + "…"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corrupt_config_restores_from_the_last_valid_backup() {
        let home = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let mut first = Config::load(&host.home).unwrap();
        first.progress_updates = Some(true);
        first.save(&host.home).unwrap();
        let mut second = Config::load(&host.home).unwrap();
        second.progress_updates = Some(false);
        second.save(&host.home).unwrap();
        fs::write(host.home.config_path(), b"{not json").unwrap();
        let status = host.recovery_status();
        assert!(status.needs_recovery);
        assert!(status.backup_available);
        assert!(status
            .issues
            .iter()
            .any(|issue| issue.kind == "config_damaged"));
        host.recover_from_backup().unwrap();
        assert_eq!(
            Config::load(&host.home).unwrap().progress_updates,
            Some(true)
        );
        assert!(!host.recovery_status().needs_recovery);
    }
}

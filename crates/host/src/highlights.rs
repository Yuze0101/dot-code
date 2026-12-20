use crate::config::Config;
use crate::error::HostError;
use crate::host::Host;
use serde::{Deserialize, Serialize};
use std::fs;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HighlightRelease {
    #[serde(default)]
    pub id: Option<String>,
    pub version: String,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub image_src: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HighlightsStatus {
    pub available: bool,
    pub reason: Option<String>,
    pub current_version: String,
    pub source: Option<String>,
    pub releases: Vec<HighlightRelease>,
    pub hidden_versions: Vec<String>,
    pub hide_current: bool,
}

impl Default for HighlightsStatus {
    fn default() -> Self {
        Self {
            available: false,
            reason: None,
            current_version: env!("CARGO_PKG_VERSION").to_string(),
            source: None,
            releases: Vec::new(),
            hidden_versions: Vec::new(),
            hide_current: false,
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum HighlightFile {
    List(Vec<HighlightRelease>),
    Document { releases: Vec<HighlightRelease> },
}

impl Host {
    pub fn highlights_status(&self) -> HighlightsStatus {
        let current_version = env!("CARGO_PKG_VERSION").to_string();
        let config = Config::load(&self.home).unwrap_or_default();
        let hidden_versions = config.hidden_release_versions.clone();
        let hide_current = hidden_versions
            .iter()
            .any(|version| version == &current_version);
        let path = self.home.root().join("highlights.json");
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return HighlightsStatus {
                    available: false,
                    reason: Some("No release highlights are installed for this host.".to_string()),
                    current_version,
                    hidden_versions,
                    hide_current,
                    ..HighlightsStatus::default()
                };
            }
            Err(error) => {
                return HighlightsStatus {
                    available: false,
                    reason: Some(format!("Release highlights could not be read: {error}")),
                    current_version,
                    hidden_versions,
                    hide_current,
                    ..HighlightsStatus::default()
                };
            }
        };
        let parsed: HighlightFile = match serde_json::from_str(&text) {
            Ok(parsed) => parsed,
            Err(error) => {
                return HighlightsStatus {
                    available: false,
                    reason: Some(format!("Release highlights are invalid JSON: {error}")),
                    current_version,
                    hidden_versions,
                    hide_current,
                    ..HighlightsStatus::default()
                };
            }
        };
        let all = match parsed {
            HighlightFile::List(releases) | HighlightFile::Document { releases } => releases,
        };
        let releases: Vec<HighlightRelease> = all
            .into_iter()
            .filter(|release| release.version == current_version)
            .collect();
        let reason = releases
            .is_empty()
            .then(|| format!("No release highlights are published for v{current_version}."));
        HighlightsStatus {
            available: true,
            reason,
            current_version,
            source: Some(path.display().to_string()),
            releases,
            hidden_versions,
            hide_current,
        }
    }

    pub fn set_highlights_hidden(&self, version: &str, hidden: bool) -> Result<(), HostError> {
        let version = version.trim();
        if version.is_empty() {
            return Err(HostError::message("Release version is required."));
        }
        let mut config = Config::load(&self.home)?;
        if hidden {
            if !config
                .hidden_release_versions
                .iter()
                .any(|existing| existing == version)
            {
                config.hidden_release_versions.push(version.to_string());
            }
        } else {
            config
                .hidden_release_versions
                .retain(|existing| existing != version);
        }
        config.save(&self.home)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn installed_highlights_filter_to_the_current_version_and_can_hide() {
        let home = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let missing = host.highlights_status();
        assert!(!missing.available);
        assert!(missing.reason.unwrap().contains("No release highlights"));
        let current = env!("CARGO_PKG_VERSION");
        fs::write(
            home.path().join("highlights.json"),
            format!(
                r#"[{{"version":"{current}","title":"Workbench","body":"Details"}},{{"version":"0.0.0","title":"Old","body":"Old"}}]"#
            ),
        )
        .unwrap();
        let status = host.highlights_status();
        assert!(status.available);
        assert_eq!(status.releases.len(), 1);
        assert_eq!(status.releases[0].title, "Workbench");
        assert!(!status.hide_current);
        host.set_highlights_hidden(current, true).unwrap();
        assert!(host.highlights_status().hide_current);
    }
}

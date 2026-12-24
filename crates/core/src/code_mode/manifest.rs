//! Code mode manifests (`plugin.toml`) and discovery.
use anyhow::{Context, Result, ensure};
use dot_code_protocol::{Capabilities, Editor, VERSION};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// A validated code mode ID (lowercase ASCII, digits, `-`, `_`).
pub fn validate_mode_id(id: &str) -> Result<()> {
    ensure!(
        !id.is_empty()
            && id.len() <= 64
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_')),
        "Expected a lowercase code mode ID (a-z, 0-9, - or _)"
    );
    ensure!(
        id != "auto",
        "auto is a reserved selection, not a code mode"
    );
    Ok(())
}
pub fn is_valid_mode_id(id: &str) -> bool {
    validate_mode_id(id).is_ok()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub name: String,
    pub protocol: u32,
    pub command: PathBuf,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub startup_timeout_s: Option<u64>,
    #[serde(default)]
    pub prewarm_inspect: bool,
    #[serde(default)]
    pub table_cache: bool,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub auto_description: Option<String>,
    #[serde(default)]
    pub command_description: Option<String>,
    #[serde(default)]
    pub turn_scoped: bool,
    #[serde(default)]
    pub priority: u8,
    #[serde(default)]
    pub terminator: String,
    #[serde(default)]
    pub capabilities: Capabilities,
    #[serde(default)]
    pub editor: Editor,
}

impl Manifest {
    pub fn label(&self) -> &str {
        self.label.as_deref().unwrap_or(&self.name)
    }

    pub fn description(&self, auto: bool) -> String {
        if auto {
            if let Some(description) = self.auto_description.as_deref() {
                return description.to_string();
            }
        }
        if let Some(description) = self.description.as_deref() {
            return description.to_string();
        }
        let mut description = format!(
            "Evaluate {} code {}.",
            self.label(),
            if self.capabilities.persistent {
                "in the persistent notebook"
            } else {
                "in a fresh worker"
            }
        );
        description.push_str(" Use action=help for the full instructions.");
        if self.capabilities.inspect {
            description.push_str(" Use inspect for independent read-only work in a fresh worker.");
        }
        if self.capabilities.stack {
            description.push_str(" Use stack to list cells.");
        }
        if self.capabilities.pop {
            description.push_str(" Use pop to restore previous bindings.");
        }
        description
    }

    pub fn startup_timeout(&self) -> std::time::Duration {
        let seconds = self.startup_timeout_s.unwrap_or(10).clamp(1, 60);
        std::time::Duration::from_secs(seconds)
    }

    pub fn load(path: &Path, id: &str) -> Result<Self> {
        validate_mode_id(id)?;
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("Cannot read code mode manifest {}", path.display()))?;
        let mut manifest: Manifest = toml::from_str(&text)
            .with_context(|| format!("Invalid code mode manifest {}", path.display()))?;
        ensure!(
            manifest.protocol == VERSION,
            "Code mode {} speaks protocol {}, expected {VERSION}",
            manifest.name,
            manifest.protocol
        );
        ensure!(
            manifest.name == id,
            "Manifest name {} does not match registration {id}",
            manifest.name
        );
        ensure!(
            manifest
                .label
                .as_ref()
                .is_none_or(|label| label.len() <= 64 && !label.contains(char::is_control)),
            "Invalid code mode label"
        );
        ensure!(
            manifest.editor.extension.len() <= 32
                && manifest.editor.keywords.len() <= 16384
                && manifest.editor.example.len() <= 1024,
            "Oversized editor metadata for {}",
            manifest.name
        );
        ensure!(
            manifest
                .auto_description
                .as_ref()
                .is_none_or(|text| !text.trim().is_empty() && text.len() <= 1024),
            "Invalid auto description for {}",
            manifest.name
        );
        let caps = manifest.capabilities;
        ensure!(
            !(manifest.turn_scoped && caps.persistent),
            "turn_scoped workers cannot be persistent"
        );
        ensure!(
            caps.persistent || !(caps.bindings || caps.pop || caps.stack || caps.managed_jobs),
            "bindings, stack, pop and managed jobs require a persistent worker"
        );
        let dir = path.parent().context("Missing code mode directory")?;
        let relative = dir.join(&manifest.command);
        manifest.command = std::path::absolute(&relative)
            .with_context(|| format!("Invalid worker path {}", relative.display()))?;
        #[cfg(windows)]
        if manifest.command.extension().is_none() {
            manifest.command.set_extension("exe");
        }
        ensure!(
            manifest.command.is_file(),
            "Missing code mode executable {}",
            manifest.command.display()
        );
        let dir_text = dir.to_str().context("Non-UTF8 code mode directory")?;
        for arg in &mut manifest.args {
            *arg = arg.replace("{plugin}", dir_text);
        }
        Ok(manifest)
    }
}

/// Manifest directories searched in priority order. Explicit `extra` comes
/// first, then `DOT_CODE_CODE_MODES_DIR`, then the bundle beside this binary.
pub fn default_manifest_dirs(extra: &[PathBuf]) -> Vec<PathBuf> {
    let mut dirs = extra.to_vec();
    if let Some(value) = std::env::var_os("DOT_CODE_CODE_MODES_DIR") {
        dirs.extend(std::env::split_paths(&value).filter(|path| !path.as_os_str().is_empty()));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            dirs.push(dir.join("code_modes"));
            if let Some(root) = dir.parent() {
                dirs.push(root.join("lib/dot-code/code_modes"));
            }
        }
    }
    let mut unique = Vec::new();
    for dir in dirs {
        if !unique.contains(&dir) {
            unique.push(dir);
        }
    }
    unique
}

/// Discover manifests. Malformed entries are returned as warnings rather than
/// hiding the healthy modes. Earlier directories win on duplicate names.
pub fn discover(dirs: &[PathBuf]) -> (Vec<Manifest>, Vec<String>) {
    let mut manifests: Vec<Manifest> = Vec::new();
    let mut warnings = Vec::new();
    for dir in dirs {
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                warnings.push(format!("{}: {error}", dir.display()));
                continue;
            }
        };
        let mut paths: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
        paths.sort();
        for path in paths {
            let (id, file) = if path.is_dir() {
                let Some(id) = path.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                let file = path.join("plugin.toml");
                if !file.is_file() {
                    continue;
                }
                (id.to_string(), file)
            } else if path.extension().is_some_and(|ext| ext == "toml") {
                let Some(id) = path.file_stem().and_then(|name| name.to_str()) else {
                    continue;
                };
                (id.to_string(), path.clone())
            } else {
                continue;
            };
            if manifests.iter().any(|manifest| manifest.name == id) {
                continue;
            }
            match Manifest::load(&file, &id) {
                Ok(manifest) => manifests.push(manifest),
                Err(error) => warnings.push(format!("{}: {error:#}", file.display())),
            }
        }
    }
    manifests.sort_by_key(|manifest| (std::cmp::Reverse(manifest.priority), manifest.name.clone()));
    (manifests, warnings)
}

/// Discover and return a map keyed by mode name.
pub fn discover_map(
    dirs: &[PathBuf],
) -> (std::collections::BTreeMap<String, Manifest>, Vec<String>) {
    let (manifests, warnings) = discover(dirs);
    let map = manifests
        .into_iter()
        .map(|manifest| (manifest.name.clone(), manifest))
        .collect();
    (map, warnings)
}

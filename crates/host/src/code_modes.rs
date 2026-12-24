use dot_code_core::code_mode::{Manifest, discover, is_valid_mode_id};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub struct AvailableModes {
    pub manifests: BTreeMap<String, Manifest>,
    pub ordered: Vec<String>,
    pub warnings: Vec<String>,
}

pub fn available_modes(extra_dirs: &[PathBuf]) -> AvailableModes {
    let dirs = dot_code_core::code_mode::manifest::default_manifest_dirs(extra_dirs);
    let (manifests, warnings) = discover(&dirs);
    let ordered = manifests
        .iter()
        .map(|manifest| manifest.name.clone())
        .collect::<Vec<_>>();
    let manifests = manifests
        .into_iter()
        .map(|manifest| (manifest.name.clone(), manifest))
        .collect();
    AvailableModes {
        manifests,
        ordered,
        warnings,
    }
}

/// Resolve the session tool selection.
///
/// `requested` may be "auto" or a single code mode ID. `auto_providers` limits
/// and orders Auto mode providers.
pub fn select_modes(
    manifests: &BTreeMap<String, Manifest>,
    ordered: &[String],
    requested: Option<&str>,
    auto_providers: Option<&[String]>,
) -> Result<(Vec<String>, bool), String> {
    let requested = requested.unwrap_or("auto");
    if requested != "auto" {
        if !is_valid_mode_id(requested) {
            return Err(format!("Invalid code mode ID {requested:?}"));
        }
        if !manifests.contains_key(requested) {
            let names = ordered.join(", ");
            return Err(format!("Unknown code mode {requested}. Available: {names}"));
        }
        return Ok((vec![requested.to_string()], false));
    }
    let selected: Vec<String> = match auto_providers.filter(|list| !list.is_empty()) {
        Some(list) => {
            let mut selected = Vec::new();
            for name in list {
                if !manifests.contains_key(name) {
                    return Err(format!("Unknown auto provider {name}"));
                }
                if !selected.contains(name) {
                    selected.push(name.clone());
                }
            }
            selected
        }
        None => ordered.to_vec(),
    };
    if selected.is_empty() {
        return Err("No code modes found beside this binary; run `dot-code code-mode list` after staging workers".to_string());
    }
    Ok((selected, true))
}

/// Select from an already constructed runtime (its manifests may be a subset).
pub fn select_modes_from_runtime(
    runtime: &dot_code_core::code_mode::CodeModeRuntime,
    requested: Option<&str>,
    auto_providers: Option<&[String]>,
) -> Result<(Vec<String>, bool), String> {
    let mut ordered: Vec<String> = runtime
        .manifests()
        .values()
        .map(|manifest| (std::cmp::Reverse(manifest.priority), manifest.name.clone()))
        .collect::<Vec<_>>()
        .into_iter()
        .map(|(_, name)| name)
        .collect();
    ordered.sort_by(|a, b| {
        let pa = runtime.manifests()[a].priority;
        let pb = runtime.manifests()[b].priority;
        pb.cmp(&pa).then_with(|| a.cmp(b))
    });
    select_modes(runtime.manifests(), &ordered, requested, auto_providers)
}

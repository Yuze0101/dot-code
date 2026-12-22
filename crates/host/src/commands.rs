use crate::config::Config;
use crate::host::Host;
use crate::project::project_root;
use crate::skills::{body_description, discover_skills, front_matter};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, Serialize)]
pub struct UserCommand {
    pub name: String,
    pub description: String,
    pub body: String,
    pub kind: String,
}

impl Host {
    pub fn user_commands(&self, cwd: &Path) -> Vec<UserCommand> {
        let trusted = Config::load(&self.home)
            .map(|config| config.project_trusted(&project_root(cwd)))
            .unwrap_or(false);
        let mut commands: BTreeMap<String, UserCommand> = BTreeMap::new();
        collect_commands(&self.home.root().join("commands"), &mut commands);
        if trusted {
            collect_commands(
                &project_root(cwd).join(".dot-code").join("commands"),
                &mut commands,
            );
        }
        for skill in discover_skills(&self.home, cwd, trusted) {
            commands.insert(
                skill.name.clone(),
                UserCommand {
                    name: skill.name,
                    description: skill.description,
                    body: skill.content,
                    kind: "skill".to_string(),
                },
            );
        }
        commands.into_values().collect()
    }
}

fn collect_commands(dir: &Path, commands: &mut BTreeMap<String, UserCommand>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry
            .file_type()
            .map(|kind| kind.is_file())
            .unwrap_or(false)
        {
            continue;
        }
        let path = entry.path();
        if path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_none_or(|extension| !extension.eq_ignore_ascii_case("md"))
        {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        let name: String = stem
            .trim()
            .chars()
            .map(|character| {
                if character.is_whitespace() {
                    '-'
                } else {
                    character.to_ascii_lowercase()
                }
            })
            .collect();
        if name.is_empty() {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let meta = front_matter(&text);
        let description = meta
            .get("description")
            .filter(|value| !value.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| body_description(&text));
        commands.insert(
            name.clone(),
            UserCommand {
                name,
                description: description.chars().take(200).collect(),
                body: text,
                kind: "command".to_string(),
            },
        );
    }
}

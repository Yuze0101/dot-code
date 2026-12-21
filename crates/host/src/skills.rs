use crate::error::HostError;
use crate::home::{write_atomic, Home};
use crate::host::Host;
use crate::project::project_root;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SkillInfo {
    pub name: String,
    pub description: String,
    pub path: PathBuf,
    pub scope: String,
    pub model_invocation: bool,
    pub content: String,
}

pub fn discover_skills(home: &Home, cwd: &Path, trusted_project: bool) -> Vec<SkillInfo> {
    let mut found = BTreeMap::new();
    collect_skills(&home.skills_dir(), "user", &mut found);
    if trusted_project {
        let root = project_root(cwd);
        let cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
        let mut seen = HashSet::new();
        for directory in [root, cwd] {
            if seen.insert(directory.clone()) {
                collect_skills(
                    &directory.join(".dot-code").join("skills"),
                    "project",
                    &mut found,
                );
            }
        }
    }
    let mut skills: Vec<SkillInfo> = found.into_values().collect();
    skills.sort_by(|left, right| {
        left.scope
            .cmp(&right.scope)
            .then_with(|| left.name.cmp(&right.name))
    });
    skills
}

fn collect_skills(dir: &Path, scope: &str, output: &mut BTreeMap<String, SkillInfo>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
            continue;
        }
        let file = path.join("SKILL.md");
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        let meta = front_matter(&text);
        let name = meta
            .get("name")
            .filter(|value| !value.trim().is_empty())
            .cloned()
            .or_else(|| {
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
            .unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        let description = meta
            .get("description")
            .filter(|value| !value.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| body_description(&text));
        let disabled = meta
            .get("disable-model-invocation")
            .map(|value| {
                matches!(
                    value.trim().to_ascii_lowercase().as_str(),
                    "true" | "yes" | "1"
                )
            })
            .unwrap_or(false);
        output.insert(
            name.clone(),
            SkillInfo {
                name,
                description: description.chars().take(500).collect(),
                path: file,
                scope: scope.to_string(),
                model_invocation: !disabled,
                content: text.clone(),
            },
        );
    }
}

pub(crate) fn front_matter(text: &str) -> BTreeMap<String, String> {
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return BTreeMap::new();
    }
    let mut values = BTreeMap::new();
    let mut current: Option<String> = None;
    for line in lines {
        if line.trim() == "---" {
            break;
        }
        if let Some(key) = &current {
            if line.starts_with(' ') || line.starts_with('\t') {
                let value = line.trim();
                if !value.is_empty() {
                    let entry = values.entry(key.clone()).or_insert_with(String::new);
                    if !entry.is_empty() {
                        entry.push(' ');
                    }
                    entry.push_str(value);
                }
                continue;
            }
            current = None;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() || key.starts_with('#') {
            continue;
        }
        let value = value.trim();
        let value = if matches!(value, ">" | "|" | ">-" | "|-") {
            String::new()
        } else {
            value.trim_matches(['"', '\'']).to_string()
        };
        values.insert(key.to_string(), value);
        current = Some(key.to_string());
    }
    values
}

pub(crate) fn body_description(text: &str) -> String {
    let mut lines = text.lines();
    if lines.clone().next().map(str::trim) == Some("---") {
        for line in lines.by_ref() {
            if line.trim() == "---" {
                break;
            }
        }
    }
    let paragraph = lines
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#') && *line != "---")
        .unwrap_or("");
    paragraph
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(500)
        .collect()
}

impl Host {
    pub fn save_skill(&self, name: &str, text: &str, replace: bool) -> Result<String, HostError> {
        let name = name.trim();
        if name.is_empty()
            || !name
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '-')
        {
            return Err(HostError::message(
                "skill name may contain only letters, digits, and '-'",
            ));
        }
        if text.len() > 1_048_576 {
            return Err(HostError::message("skill content is too large; limit 1 MB"));
        }
        let path = self.home.skills_dir().join(name).join("SKILL.md");
        if path.exists() && !replace {
            return Err(HostError::message("already exists"));
        }
        let content = compose_skill(name, text);
        write_atomic(&path, content.as_bytes(), true)?;
        Ok(format!("Saved skill {name}."))
    }

    pub fn remove_skill(&self, path: &str) -> Result<String, HostError> {
        let raw = path.trim();
        if raw.is_empty() {
            return Err(HostError::message("skill path is required"));
        }
        let base = self.home.skills_dir().canonicalize().map_err(|error| {
            HostError::message(format!("skills directory is unavailable: {error}"))
        })?;
        let target = fs::canonicalize(raw)
            .map_err(|error| HostError::message(format!("skill not found: {error}")))?;
        if !target.starts_with(&base) || target == base {
            return Err(HostError::message(
                "skill path is outside the user skills directory",
            ));
        }
        let directory = if target.is_dir() {
            target.clone()
        } else if target.file_name().and_then(|name| name.to_str()) == Some("SKILL.md") {
            target
                .parent()
                .map(Path::to_path_buf)
                .ok_or_else(|| HostError::message("invalid skill path"))?
        } else {
            return Err(HostError::message("path is not a skill file"));
        };
        if directory == base || directory.parent() != Some(base.as_path()) {
            return Err(HostError::message(
                "skill path is outside the user skills directory",
            ));
        }
        let slug = directory
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("skill")
            .to_string();
        fs::remove_dir_all(&directory)?;
        Ok(format!("Removed skill {slug}."))
    }
}

fn compose_skill(name: &str, text: &str) -> String {
    let mut lines = text.lines();
    let has_front_matter = lines.next().map(str::trim) == Some("---")
        && text.lines().skip(1).any(|line| line.trim() == "---");
    if has_front_matter {
        return text.to_string();
    }
    let description = body_description(text);
    let description = if description.is_empty() {
        name.to_string()
    } else {
        description.replace('"', "\\\"")
    };
    format!("---\nname: {name}\ndescription: {description}\n---\n\n{text}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill_file(skills_dir: &Path, name: &str, text: &str) {
        let dir = skills_dir.join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("SKILL.md"), text).unwrap();
    }

    #[test]
    fn project_skills_override_user_skills_with_the_same_name() {
        let home = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        fs::create_dir_all(repo.path().join(".git")).unwrap();
        skill_file(
            &home.path().join("skills"),
            "review",
            "---\nname: review\ndescription: User review\n---\n",
        );
        skill_file(
            &repo.path().join(".dot-code").join("skills"),
            "different-dir",
            "---\nname: review\ndescription: Project review\n---\n",
        );
        let host = Home::at(home.path().to_path_buf());
        let skills = discover_skills(&host, repo.path(), true);
        assert_eq!(skills.len(), 1);
        assert_eq!(skills[0].scope, "project");
        assert_eq!(skills[0].description, "Project review");
    }

    #[test]
    fn disabled_skills_are_listed_but_not_sent_to_the_model() {
        let home = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        fs::create_dir_all(repo.path().join(".git")).unwrap();
        skill_file(
            &repo.path().join(".dot-code").join("skills"),
            "manual",
            "---\nname: manual\ndescription: Human only\ndisable-model-invocation: true\n---\n",
        );
        let host = Home::at(home.path().to_path_buf());
        let listed = discover_skills(&host, repo.path(), true);
        assert_eq!(listed.len(), 1);
        assert!(!listed[0].model_invocation);
        let context = crate::project::project_context(&host, repo.path(), true);
        assert!(!context.contains("manual: Human only"));
    }
}

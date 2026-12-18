use crate::home::Home;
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
}

pub fn project_root(cwd: &Path) -> PathBuf {
    let cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    cwd.ancestors()
        .find(|directory| directory.join(".git").exists())
        .map(Path::to_path_buf)
        .unwrap_or(cwd)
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
            },
        );
    }
}

fn front_matter(text: &str) -> BTreeMap<String, String> {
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

fn body_description(text: &str) -> String {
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

pub fn project_context(home: &Home, cwd: &Path, trusted_project: bool) -> String {
    let root = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    let repository = project_root(&root);
    let mut environment = format!("working_directory: {}", root.display());
    if repository != root {
        environment.push_str(&format!("\nproject_root: {}", repository.display()));
    }
    let mut blocks = vec![format!("<environment>\n{environment}\n</environment>")];
    push_instructions(
        &mut blocks,
        &home.root().join("AGENTS.md"),
        "user_instructions",
    );
    if trusted_project {
        let mut directories: Vec<PathBuf> = root
            .ancestors()
            .take_while(|directory| directory.starts_with(&repository))
            .map(Path::to_path_buf)
            .collect();
        directories.reverse();
        for directory in directories {
            push_instructions(
                &mut blocks,
                &directory.join("AGENTS.md"),
                "project_instructions",
            );
        }
    }
    let skills: Vec<SkillInfo> = discover_skills(home, &root, trusted_project)
        .into_iter()
        .filter(|skill| skill.model_invocation)
        .collect();
    if !skills.is_empty() {
        let rows: Vec<String> = skills
            .iter()
            .map(|skill| {
                format!(
                    "- {}: {} ({})",
                    skill.name,
                    skill.description,
                    skill.path.display()
                )
            })
            .collect();
        blocks.push(format!(
            "<skills>\nInstructions the person keeps for particular tasks, one file each. Read a file when the task matches its description.\n{}\n</skills>",
            rows.join("\n")
        ));
    }
    blocks.join("\n\n")
}

fn push_instructions(blocks: &mut Vec<String>, path: &Path, tag: &str) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    let mut clipped: String = text.chars().take(32_000).collect();
    if clipped.len() < text.len() {
        clipped.push_str(&format!("\n...[truncated; full file: {}]", path.display()));
    }
    blocks.push(format!(
        "<{tag} path=\"{}\">\n{clipped}\n</{tag}>",
        path.display()
    ));
}

pub fn initial_message(home: &Home, cwd: &Path, task: &str, trusted_project: bool) -> String {
    format!("{}\n\n{task}", project_context(home, cwd, trusted_project))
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
    fn project_context_loads_nested_instructions_only_when_trusted() {
        let home = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        fs::create_dir_all(repo.path().join(".git")).unwrap();
        let nested = repo.path().join("crates").join("app");
        fs::create_dir_all(&nested).unwrap();
        fs::write(repo.path().join("AGENTS.md"), "ROOT_RULE").unwrap();
        fs::write(nested.join("AGENTS.md"), "NESTED_RULE").unwrap();
        skill_file(
            &repo.path().join(".dot-code").join("skills"),
            "review",
            "---\nname: review\ndescription: Review changes\n---\nBody",
        );
        skill_file(
            &home.path().join("skills"),
            "personal",
            "---\nname: personal\ndescription: Personal workflow\n---\nBody",
        );
        let host = Home::at(home.path().to_path_buf());
        let trusted = project_context(&host, &nested, true);
        assert!(trusted.contains("ROOT_RULE"));
        assert!(trusted.contains("NESTED_RULE"));
        assert!(trusted.find("ROOT_RULE").unwrap() < trusted.find("NESTED_RULE").unwrap());
        assert!(trusted.contains("review: Review changes"));
        assert!(trusted.contains("personal: Personal workflow"));
        let untrusted = project_context(&host, &nested, false);
        assert!(!untrusted.contains("ROOT_RULE"));
        assert!(!untrusted.contains("NESTED_RULE"));
        assert!(!untrusted.contains("review: Review changes"));
        assert!(untrusted.contains("personal: Personal workflow"));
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
        let context = project_context(&host, repo.path(), true);
        assert!(!context.contains("manual: Human only"));
    }
}

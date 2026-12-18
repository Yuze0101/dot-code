use crate::home::Home;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SkillInfo {
    pub name: String,
    pub description: String,
    pub path: PathBuf,
    pub scope: String,
}

pub fn discover_skills(home: &Home, cwd: &Path) -> Vec<SkillInfo> {
    let mut skills = Vec::new();
    let project_dir = cwd.join(".dot-code").join("skills");
    let user_dir = home.skills_dir();
    collect_skills(&project_dir, "project", &mut skills);
    collect_skills(&user_dir, "user", &mut skills);
    skills.sort_by(|left, right| {
        left.scope
            .cmp(&right.scope)
            .then_with(|| left.name.cmp(&right.name))
    });
    skills
}

fn collect_skills(dir: &Path, scope: &str, output: &mut Vec<SkillInfo>) {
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
        let mut name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut description = String::new();
        for line in text.lines().map(str::trim) {
            if let Some(heading) = line.strip_prefix("# ") {
                if name.is_empty() || name.starts_with('.') {
                    name = heading.trim().to_string();
                }
                continue;
            }
            if description.is_empty()
                && !line.is_empty()
                && line != "---"
                && !line.starts_with('#')
                && !line.contains(": ")
            {
                description = line.chars().take(180).collect();
            }
        }
        output.push(SkillInfo {
            name,
            description,
            path: file,
            scope: scope.to_string(),
        });
    }
}

pub fn project_context(home: &Home, cwd: &Path) -> String {
    let root = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    let mut blocks = vec![format!(
        "<environment>\nworking_directory: {}\n</environment>",
        root.display()
    )];
    if let Ok(instructions) = fs::read_to_string(root.join("AGENTS.md")) {
        let instructions = instructions.trim();
        if !instructions.is_empty() {
            let clipped: String = instructions.chars().take(32_000).collect();
            blocks.push(format!(
                "<project_instructions>\n{clipped}\n</project_instructions>"
            ));
        }
    }
    let skills = discover_skills(home, &root);
    if !skills.is_empty() {
        let lines: Vec<String> = skills
            .iter()
            .map(|skill| {
                if skill.description.is_empty() {
                    format!("- {} ({})", skill.name, skill.scope)
                } else {
                    format!("- {} ({}) - {}", skill.name, skill.scope, skill.description)
                }
            })
            .collect();
        blocks.push(format!("<skills>\n{}\n</skills>", lines.join("\n")));
    }
    blocks.join("\n\n")
}

pub fn initial_message(home: &Home, cwd: &Path, task: &str) -> String {
    format!("{}\n\n{task}", project_context(home, cwd))
}

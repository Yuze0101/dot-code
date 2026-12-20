use crate::changes;
use crate::config::Config;
use crate::error::HostError;
use crate::home::Home;
use crate::host::{Host, ProjectInfo};
use crate::skills::{discover_skills, SkillInfo};
use std::fs;
use std::path::{Path, PathBuf};

pub fn project_root(cwd: &Path) -> PathBuf {
    let cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    cwd.ancestors()
        .find(|directory| directory.join(".git").exists())
        .map(Path::to_path_buf)
        .unwrap_or(cwd)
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

impl Host {
    pub fn skills(&self, cwd: &Path) -> Vec<SkillInfo> {
        let root = project_root(cwd);
        let trusted = Config::load(&self.home)
            .map(|config| config.project_trusted(&root))
            .unwrap_or(false);
        discover_skills(&self.home, cwd, trusted)
    }

    pub fn set_trust(&self, cwd: &Path, trusted: bool) -> Result<PathBuf, HostError> {
        let root = project_root(cwd);
        let mut config = Config::load(&self.home)?;
        config.set_project_trusted(&root, trusted);
        config.save(&self.home)?;
        Ok(root)
    }

    pub fn inspect_project(&self, cwd: &Path) -> Result<ProjectInfo, HostError> {
        let exists = cwd.is_dir();
        let resolved = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
        let root = project_root(&resolved);
        let config = Config::load(&self.home)?;
        let trusted = exists && config.project_trusted(&root);
        Ok(ProjectInfo {
            cwd: resolved.display().to_string(),
            root: root.display().to_string(),
            branch: exists.then(|| changes::current_branch(&resolved)).flatten(),
            trusted,
            exists,
        })
    }

    pub fn remember_dir(&self, cwd: &Path) -> Result<ProjectInfo, HostError> {
        let project = self.inspect_project(cwd)?;
        if !project.exists {
            return Err(HostError::message(format!(
                "working directory not found: {}",
                project.cwd
            )));
        }
        let mut config = Config::load(&self.home)?;
        config.remember_dir(&project.cwd);
        config.save(&self.home)?;
        Ok(project)
    }

    pub fn recent_dirs(&self) -> Result<Vec<String>, HostError> {
        Ok(Config::load(&self.home)?.recent_dirs)
    }

    pub fn forget_dir(&self, cwd: &Path) -> Result<(), HostError> {
        let raw = cwd.display().to_string();
        let resolved = cwd
            .canonicalize()
            .unwrap_or_else(|_| cwd.to_path_buf())
            .display()
            .to_string();
        let mut config = Config::load(&self.home)?;
        config.forget_dir(&raw);
        config.forget_dir(&resolved);
        config.save(&self.home)
    }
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
}

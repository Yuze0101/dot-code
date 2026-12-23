use crate::changes;
use crate::error::HostError;
use crate::git::{git_error, git_output, git_stdout, lexical_normalize, repository_counts};
use crate::host::Host;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeInfo {
    pub path: String,
    pub short_path: Option<String>,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub bare: bool,
    pub detached: bool,
    pub locked: bool,
    pub lock_reason: Option<String>,
    pub prunable: bool,
    pub prunable_reason: Option<String>,
    pub is_main: bool,
    pub is_current: bool,
    pub dirty: Option<bool>,
    pub dirty_reason: Option<String>,
    pub running_sessions: u32,
    pub can_merge: bool,
    pub merge_reason: Option<String>,
    pub can_remove: bool,
    pub remove_reason: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeList {
    pub available: bool,
    pub reason: Option<String>,
    pub repository_root: Option<String>,
    pub main_path: Option<String>,
    pub current_path: Option<String>,
    pub worktrees: Vec<WorktreeInfo>,
}

impl Host {
    pub fn worktrees(&self, cwd: &Path) -> WorktreeList {
        let Some(root) = changes::repository_root(cwd) else {
            return WorktreeList {
                reason: Some("Current directory is not a Git repository.".to_string()),
                ..WorktreeList::default()
            };
        };
        let Some(output) = git_output(&root, &["worktree", "list", "--porcelain"]) else {
            return WorktreeList {
                reason: Some("Could not run git worktree list.".to_string()),
                ..WorktreeList::default()
            };
        };
        if !output.status.success() {
            return WorktreeList {
                reason: Some(git_error(&output)),
                ..WorktreeList::default()
            };
        }
        let mut parsed = parse_worktrees(&String::from_utf8_lossy(&output.stdout));
        let main_path = parsed.first().map(|entry| entry.path.clone());
        let sessions = self.sessions().unwrap_or_default();
        let canonical_root = fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
        for entry in &mut parsed {
            entry.is_main = main_path.as_deref() == Some(entry.path.as_str());
            let canonical =
                fs::canonicalize(&entry.path).unwrap_or_else(|_| PathBuf::from(&entry.path));
            entry.is_current = canonical == canonical_root;
            entry.short_path = Path::new(&entry.path)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned());
            if !entry.bare && !entry.prunable && Path::new(&entry.path).is_dir() {
                match repository_counts(Path::new(&entry.path)) {
                    Some(counts) => {
                        entry.dirty = Some(
                            counts.staged + counts.unstaged + counts.untracked + counts.conflicts
                                > 0,
                        );
                    }
                    None => {
                        entry.dirty_reason = Some("Could not read worktree status.".to_string());
                    }
                }
            }
            entry.running_sessions = sessions
                .iter()
                .filter(|session| session.status == "running")
                .filter(|session| {
                    let session_cwd = fs::canonicalize(&session.cwd)
                        .unwrap_or_else(|_| PathBuf::from(&session.cwd));
                    session_cwd.starts_with(&canonical)
                })
                .count() as u32;
        }
        let main_dirty = parsed.first().and_then(|entry| entry.dirty);
        let main_branch = parsed.first().and_then(|entry| entry.branch.clone());
        for entry in &mut parsed {
            let merge_block = if entry.is_main {
                Some("The main worktree cannot be merged into itself.".to_string())
            } else if entry.bare {
                Some("Bare worktrees cannot be merged.".to_string())
            } else if entry.branch.is_none() {
                Some("Detached HEAD worktrees have no branch to merge.".to_string())
            } else if entry.dirty == Some(true) {
                Some("Worktree has uncommitted changes; commit or stash them first.".to_string())
            } else if entry.dirty.is_none() {
                Some(
                    entry
                        .dirty_reason
                        .clone()
                        .unwrap_or_else(|| "Worktree status is unavailable.".to_string()),
                )
            } else if entry.running_sessions > 0 {
                Some("Worktree has running sessions; stop them before merging.".to_string())
            } else if main_dirty == Some(true) {
                Some("The main worktree has uncommitted changes.".to_string())
            } else if entry.branch == main_branch {
                Some("The worktree branch is already checked out in the main worktree.".to_string())
            } else {
                None
            };
            entry.merge_reason = merge_block;
            entry.can_merge = entry.merge_reason.is_none();
            let remove_block = if entry.is_main {
                Some("The main worktree cannot be removed.".to_string())
            } else if entry.is_current {
                Some("The current worktree cannot be removed.".to_string())
            } else if entry.locked {
                Some(
                    entry
                        .lock_reason
                        .clone()
                        .unwrap_or_else(|| "The worktree is locked.".to_string()),
                )
            } else if entry.running_sessions > 0 {
                Some("Worktree has running sessions; stop them before removing.".to_string())
            } else if entry.dirty == Some(true) {
                Some("Worktree has uncommitted changes.".to_string())
            } else if entry.dirty.is_none() && !entry.prunable {
                Some(
                    entry
                        .dirty_reason
                        .clone()
                        .unwrap_or_else(|| "Worktree status is unavailable.".to_string()),
                )
            } else {
                None
            };
            entry.remove_reason = remove_block;
            entry.can_remove = entry.remove_reason.is_none();
        }
        WorktreeList {
            available: true,
            reason: None,
            repository_root: Some(root.display().to_string()),
            main_path,
            current_path: Some(root.display().to_string()),
            worktrees: parsed,
        }
    }

    pub fn create_worktree(
        &self,
        cwd: &Path,
        branch: &str,
        path: Option<&Path>,
    ) -> Result<WorktreeInfo, HostError> {
        let root = changes::repository_root(cwd)
            .ok_or_else(|| HostError::message("Current directory is not a Git repository."))?;
        let branch = branch.trim();
        if branch.is_empty() || branch.starts_with('-') {
            return Err(HostError::message("A valid branch name is required."));
        }
        if !git_output(&root, &["check-ref-format", "--branch", branch])
            .is_some_and(|output| output.status.success())
        {
            return Err(HostError::message(format!("Invalid branch name: {branch}")));
        }
        let target = match path {
            Some(path) if !path.as_os_str().is_empty() => {
                if path.is_absolute() {
                    path.to_path_buf()
                } else {
                    cwd.canonicalize()
                        .unwrap_or_else(|_| cwd.to_path_buf())
                        .join(path)
                }
            }
            _ => default_worktree_path(self.home.root(), &root, branch)?,
        };
        let target = lexical_normalize(&target);
        if target.starts_with(&root) {
            return Err(HostError::message(
                "Worktree path must be outside the current repository.",
            ));
        }
        if target.exists() {
            return Err(HostError::message(format!(
                "Worktree path already exists: {}",
                target.display()
            )));
        }
        if let Some(parent) = target.parent() {
            if !parent.exists() {
                fs::create_dir_all(parent)?;
            }
        }
        let target_text = target.to_string_lossy().into_owned();
        let branch_exists = git_output(
            &root,
            &[
                "show-ref",
                "--verify",
                "--quiet",
                &format!("refs/heads/{branch}"),
            ],
        )
        .is_some_and(|output| output.status.success());
        if branch_exists {
            git_stdout(&root, &["worktree", "add", &target_text, branch])?;
        } else {
            git_stdout(&root, &["worktree", "add", "-b", branch, &target_text])?;
        }
        let list = self.worktrees(&root);
        list.worktrees
            .into_iter()
            .find(|entry| same_path(&entry.path, &target_text))
            .ok_or_else(|| HostError::message("Worktree was created but was not listed."))
    }

    pub fn merge_worktree(&self, cwd: &Path, worktree_path: &Path) -> Result<String, HostError> {
        let list = self.worktrees(cwd);
        if !list.available {
            return Err(HostError::message(
                list.reason
                    .unwrap_or_else(|| "Worktrees are unavailable.".to_string()),
            ));
        }
        let resolved = if worktree_path.is_absolute() {
            worktree_path.to_path_buf()
        } else {
            cwd.canonicalize()
                .unwrap_or_else(|_| cwd.to_path_buf())
                .join(worktree_path)
        };
        let target_text = lexical_normalize(&resolved).to_string_lossy().into_owned();
        let target = list
            .worktrees
            .iter()
            .find(|entry| same_path(&entry.path, &target_text))
            .ok_or_else(|| HostError::message("Worktree not found."))?;
        if !target.can_merge {
            return Err(HostError::message(
                target
                    .merge_reason
                    .clone()
                    .unwrap_or_else(|| "Worktree cannot be merged.".to_string()),
            ));
        }
        let main = list
            .worktrees
            .iter()
            .find(|entry| entry.is_main)
            .ok_or_else(|| HostError::message("Main worktree not found."))?;
        let branch = target
            .branch
            .as_deref()
            .ok_or_else(|| HostError::message("Worktree branch is unavailable."))?;
        let output = Command::new("git")
            .args(["-c", "core.fileMode=false"])
            .arg("-C")
            .arg(&main.path)
            .args(["merge", "--no-ff", "--no-edit", branch])
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null())
            .output()
            .map_err(|error| HostError::message(format!("failed to run git merge: {error}")))?;
        if !output.status.success() {
            let _ = git_stdout(Path::new(&main.path), &["merge", "--abort"]);
            return Err(HostError::message(format!(
                "The merge into {} conflicts, so it was undone; nothing changed in {}: {}",
                main.branch.as_deref().unwrap_or("the main worktree"),
                main.path,
                git_error(&output)
            )));
        }
        Ok(format!(
            "Merged {branch} into {}.",
            main.branch.as_deref().unwrap_or("the main worktree")
        ))
    }

    pub fn remove_worktree(&self, cwd: &Path, worktree_path: &Path) -> Result<String, HostError> {
        let list = self.worktrees(cwd);
        if !list.available {
            return Err(HostError::message(
                list.reason
                    .unwrap_or_else(|| "Worktrees are unavailable.".to_string()),
            ));
        }
        let resolved = if worktree_path.is_absolute() {
            worktree_path.to_path_buf()
        } else {
            cwd.canonicalize()
                .unwrap_or_else(|_| cwd.to_path_buf())
                .join(worktree_path)
        };
        let target_text = lexical_normalize(&resolved).to_string_lossy().into_owned();
        let target = list
            .worktrees
            .iter()
            .find(|entry| same_path(&entry.path, &target_text))
            .ok_or_else(|| HostError::message("Worktree not found."))?;
        if !target.can_remove {
            return Err(HostError::message(
                target
                    .remove_reason
                    .clone()
                    .unwrap_or_else(|| "Worktree cannot be removed.".to_string()),
            ));
        }
        let root = list
            .repository_root
            .as_deref()
            .ok_or_else(|| HostError::message("Repository root is unavailable."))?;
        if target.prunable {
            git_stdout(Path::new(root), &["worktree", "prune"])?;
            return Ok(format!("Removed stale worktree record {}.", target.path));
        }
        git_stdout(
            Path::new(root),
            &["worktree", "remove", target.path.as_str()],
        )?;
        Ok(format!("Removed worktree {}.", target.path))
    }
}

fn parse_worktrees(text: &str) -> Vec<WorktreeInfo> {
    let mut entries = Vec::new();
    let mut current: Option<WorktreeInfo> = None;
    for line in text.lines().chain(std::iter::once("")) {
        let line = line.trim_end();
        if line.is_empty() {
            if let Some(entry) = current.take() {
                entries.push(entry);
            }
            continue;
        }
        if let Some(path) = line.strip_prefix("worktree ") {
            if let Some(entry) = current.take() {
                entries.push(entry);
            }
            current = Some(WorktreeInfo {
                path: path.to_string(),
                ..WorktreeInfo::default()
            });
            continue;
        }
        let Some(entry) = current.as_mut() else {
            continue;
        };
        if let Some(head) = line.strip_prefix("HEAD ") {
            entry.head = Some(head.to_string());
        } else if let Some(branch) = line.strip_prefix("branch ") {
            entry.branch = Some(
                branch
                    .strip_prefix("refs/heads/")
                    .unwrap_or(branch)
                    .to_string(),
            );
        } else if line == "bare" {
            entry.bare = true;
        } else if line == "detached" {
            entry.detached = true;
        } else if line == "locked" || line.starts_with("locked ") {
            entry.locked = true;
            entry.lock_reason = line
                .strip_prefix("locked ")
                .filter(|reason| !reason.is_empty())
                .map(str::to_string);
        } else if line == "prunable" || line.starts_with("prunable ") {
            entry.prunable = true;
            entry.prunable_reason = line
                .strip_prefix("prunable ")
                .filter(|reason| !reason.is_empty())
                .map(str::to_string);
        }
    }
    entries
}

fn safe_worktree_segment(value: &str, fallback: &str) -> String {
    let cleaned: String = value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-') {
                character
            } else {
                '-'
            }
        })
        .take(60)
        .collect();
    let cleaned = cleaned.trim_matches('-');
    if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned.to_string()
    }
}

fn default_worktree_path(home: &Path, root: &Path, branch: &str) -> Result<PathBuf, HostError> {
    let repository = root
        .file_name()
        .map(|name| safe_worktree_segment(&name.to_string_lossy(), "repository"))
        .unwrap_or_else(|| "repository".to_string());
    let parent = home.join("worktrees").join(repository);
    let branch = safe_worktree_segment(branch, "worktree");
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let mut attempt = 0u32;
    loop {
        let suffix = nanos.wrapping_add(u128::from(attempt)) & 0xff_ffff;
        let candidate = parent.join(format!("{branch}-{suffix:06x}"));
        if !candidate.exists() {
            return Ok(candidate);
        }
        attempt = attempt.wrapping_add(1);
        if attempt > 1024 {
            return Err(HostError::message(
                "Could not choose a unique worktree path.",
            ));
        }
    }
}

fn same_path(left: &str, right: &str) -> bool {
    let left = fs::canonicalize(left).unwrap_or_else(|_| PathBuf::from(left));
    let right = fs::canonicalize(right).unwrap_or_else(|_| lexical_normalize(Path::new(right)));
    left == right
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::Host;
    use std::fs;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        let output = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn worktree_list_create_merge_and_remove_use_real_git_state() {
        let home = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        git(repo.path(), &["init", "-b", "main"]);
        git(repo.path(), &["config", "user.email", "test@example.com"]);
        git(repo.path(), &["config", "user.name", "Test User"]);
        fs::write(repo.path().join("a.txt"), "hello\n").unwrap();
        git(repo.path(), &["add", "a.txt"]);
        git(repo.path(), &["commit", "-m", "initial"]);
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let target = repo.path().join("..").join("worktree-flow");
        let created = host
            .create_worktree(repo.path(), "feature/worktree", Some(&target))
            .unwrap();
        assert_eq!(created.branch.as_deref(), Some("feature/worktree"));
        let list = host.worktrees(repo.path());
        assert_eq!(list.worktrees.len(), 2);
        fs::write(target.join("b.txt"), "worktree\n").unwrap();
        git(&target, &["add", "b.txt"]);
        git(&target, &["commit", "-m", "worktree change"]);
        host.merge_worktree(repo.path(), &target).unwrap();
        assert!(repo.path().join("b.txt").is_file());
        host.remove_worktree(repo.path(), &target).unwrap();
        assert!(!target.exists());
        assert_eq!(host.worktrees(repo.path()).worktrees.len(), 1);
    }

    #[test]
    fn default_worktree_paths_live_under_home_worktrees() {
        let home = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        git(repo.path(), &["init", "-b", "main"]);
        git(repo.path(), &["config", "user.email", "test@example.com"]);
        git(repo.path(), &["config", "user.name", "Test User"]);
        fs::write(repo.path().join("a.txt"), "hello\n").unwrap();
        git(repo.path(), &["add", "a.txt"]);
        git(repo.path(), &["commit", "-m", "initial"]);
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let created = host
            .create_worktree(repo.path(), "feature/managed", None)
            .unwrap();
        let expected = home.path().join("worktrees");
        assert!(Path::new(&created.path).starts_with(expected));
        assert!(created.branch.as_deref() == Some("feature/managed"));
        host.remove_worktree(repo.path(), Path::new(&created.path))
            .unwrap();
    }

    #[test]
    fn merge_conflicts_are_aborted_without_touching_the_main_worktree() {
        let home = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        git(repo.path(), &["init", "-b", "main"]);
        git(repo.path(), &["config", "user.email", "test@example.com"]);
        git(repo.path(), &["config", "user.name", "Test User"]);
        fs::write(repo.path().join("a.txt"), "hello\n").unwrap();
        git(repo.path(), &["add", "a.txt"]);
        git(repo.path(), &["commit", "-m", "initial"]);
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let target = repo.path().join("..").join("worktree-conflict");
        host.create_worktree(repo.path(), "feature/conflict", Some(&target))
            .unwrap();
        fs::write(target.join("a.txt"), "worktree\n").unwrap();
        git(&target, &["add", "a.txt"]);
        git(&target, &["commit", "-m", "worktree change"]);
        fs::write(repo.path().join("a.txt"), "main change\n").unwrap();
        git(repo.path(), &["add", "a.txt"]);
        git(repo.path(), &["commit", "-m", "main change"]);
        let error = host.merge_worktree(repo.path(), &target).unwrap_err();
        assert!(error.to_string().contains("conflicts"));
        assert_eq!(
            fs::read_to_string(repo.path().join("a.txt")).unwrap(),
            "main change\n"
        );
        assert!(!repo.path().join(".git").join("MERGE_HEAD").exists());
        host.remove_worktree(repo.path(), &target).unwrap();
    }
}

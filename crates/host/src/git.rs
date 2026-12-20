use crate::changes;
use crate::error::HostError;
use crate::host::Host;
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::str::FromStr;

const UNDO_WINDOW_SECONDS: i64 = 600;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStatus {
    pub available: bool,
    pub reason: Option<String>,
    pub is_repo: bool,
    pub root: Option<String>,
    pub branch: Option<String>,
    pub detached: bool,
    pub head: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub dirty: bool,
    pub staged_count: u32,
    pub unstaged_count: u32,
    pub untracked_count: u32,
    pub conflict_count: u32,
    pub has_remote: bool,
    pub remote: Option<String>,
    pub remote_url: Option<String>,
    pub upstream: Option<String>,
    pub can_fast_forward_pull: Option<bool>,
    pub pull_reason: Option<String>,
    pub stash_count: u32,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitInfo {
    pub hash: String,
    pub short_hash: String,
    pub subject: String,
    pub author: String,
    pub timestamp: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitSummary {
    pub available: bool,
    pub reason: Option<String>,
    pub is_repo: bool,
    pub staged_count: u32,
    pub unstaged_count: u32,
    pub untracked_count: u32,
    pub additions: u32,
    pub deletions: u32,
    pub binary_count: u32,
    pub conflict: bool,
    pub can_commit: bool,
    pub commit_reason: Option<String>,
    pub can_undo: bool,
    pub undo_expired: bool,
    pub undo_reason: Option<String>,
    pub last_commit: Option<CommitInfo>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitAction {
    Fetch,
    Pull,
    Push,
    Stash,
}

impl FromStr for GitAction {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim() {
            "fetch" => Ok(GitAction::Fetch),
            "pull" => Ok(GitAction::Pull),
            "push" => Ok(GitAction::Push),
            "stash" => Ok(GitAction::Stash),
            other => Err(format!(
                "unknown git action {other:?}; expected fetch, pull, push, or stash"
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct StatusCounts {
    pub staged: u32,
    pub unstaged: u32,
    pub untracked: u32,
    pub conflicts: u32,
}

pub(crate) fn git_output(dir: &Path, args: &[&str]) -> Option<Output> {
    Command::new("git")
        .arg("--no-optional-locks")
        .args(["-c", "core.fileMode=false", "-c", "core.quotePath=false"])
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output()
        .ok()
}

pub(crate) fn git_stdout(dir: &Path, args: &[&str]) -> Result<String, HostError> {
    let output = Command::new("git")
        .args(["-c", "core.fileMode=false", "-c", "core.quotePath=false"])
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output()
        .map_err(|error| HostError::message(format!("failed to run git: {error}")))?;
    if !output.status.success() {
        return Err(HostError::message(git_error(&output)));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

pub(crate) fn git_error(output: &Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    stderr
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("git command failed")
        .to_string()
}

pub(crate) fn repository_counts(root: &Path) -> Option<StatusCounts> {
    let output = git_output(
        root,
        &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
    )?;
    if !output.status.success() {
        return None;
    }
    let fields: Vec<&[u8]> = output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|field| !field.is_empty())
        .collect();
    let mut counts = StatusCounts::default();
    let mut index = 0;
    while index < fields.len() {
        let record = fields[index];
        index += 1;
        if record.len() < 2 {
            continue;
        }
        let x = record[0] as char;
        let y = record[1] as char;
        if matches!(x, 'R' | 'C') || matches!(y, 'R' | 'C') {
            index += 1;
        }
        let conflict = x == 'U' || y == 'U' || (x == 'A' && y == 'A') || (x == 'D' && y == 'D');
        if conflict {
            counts.conflicts += 1;
            continue;
        }
        if x == '?' && y == '?' {
            counts.untracked += 1;
            continue;
        }
        if x != ' ' {
            counts.staged += 1;
        }
        if y != ' ' {
            counts.unstaged += 1;
        }
    }
    Some(counts)
}

impl Host {
    pub fn git_status(&self, cwd: &Path) -> GitStatus {
        let Some(root) = changes::repository_root(cwd) else {
            return GitStatus {
                reason: Some("Current directory is not a Git repository.".to_string()),
                ..GitStatus::default()
            };
        };
        let counts = repository_counts(&root).unwrap_or_default();
        let branch = changes::current_branch(&root);
        let head = git_output(&root, &["rev-parse", "--short", "HEAD"])
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
            .filter(|value| !value.is_empty());
        let detached = branch.is_none() && head.is_some();
        let upstream = git_output(
            &root,
            &[
                "rev-parse",
                "--abbrev-ref",
                "--symbolic-full-name",
                "@{upstream}",
            ],
        )
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .filter(|value| !value.is_empty());
        let (ahead, behind) = match upstream.as_deref() {
            Some(upstream) => git_output(
                &root,
                &[
                    "rev-list",
                    "--left-right",
                    "--count",
                    &format!("HEAD...{upstream}"),
                ],
            )
            .filter(|output| output.status.success())
            .and_then(|output| parse_ahead_behind(&String::from_utf8_lossy(&output.stdout)))
            .unwrap_or((0, 0)),
            None => (0, 0),
        };
        let (can_fast_forward_pull, pull_reason) = if detached {
            (
                Some(false),
                Some("Detached HEAD cannot be pulled.".to_string()),
            )
        } else if upstream.is_none() {
            (
                Some(false),
                Some("Current branch has no upstream tracking branch.".to_string()),
            )
        } else if ahead > 0 && behind > 0 {
            (
                Some(false),
                Some(
                    "Current branch has diverged from upstream; fast-forward pull is unavailable."
                        .to_string(),
                ),
            )
        } else {
            (Some(true), None)
        };
        let remotes = git_output(&root, &["remote"])
            .filter(|output| output.status.success())
            .map(|output| {
                String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let remote = remotes
            .iter()
            .find(|name| name.as_str() == "origin")
            .cloned()
            .or_else(|| remotes.first().cloned());
        let remote_url = remote.as_deref().and_then(|remote| {
            git_output(&root, &["remote", "get-url", remote])
                .filter(|output| output.status.success())
                .map(|output| sanitize_remote_url(String::from_utf8_lossy(&output.stdout).trim()))
                .filter(|value| !value.is_empty())
        });
        let stash_count = git_output(&root, &["stash", "list"])
            .filter(|output| output.status.success())
            .map(|output| {
                String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .filter(|line| !line.trim().is_empty())
                    .count() as u32
            })
            .unwrap_or(0);
        GitStatus {
            available: true,
            reason: None,
            is_repo: true,
            root: Some(root.display().to_string()),
            branch,
            detached,
            head,
            ahead,
            behind,
            dirty: counts.staged + counts.unstaged + counts.untracked + counts.conflicts > 0,
            staged_count: counts.staged,
            unstaged_count: counts.unstaged,
            untracked_count: counts.untracked,
            conflict_count: counts.conflicts,
            has_remote: remote.is_some(),
            remote,
            remote_url,
            upstream,
            can_fast_forward_pull,
            pull_reason,
            stash_count,
        }
    }

    pub fn commit_summary(&self, cwd: &Path) -> CommitSummary {
        let Some(root) = changes::repository_root(cwd) else {
            return CommitSummary {
                reason: Some("Current directory is not a Git repository.".to_string()),
                ..CommitSummary::default()
            };
        };
        let counts = repository_counts(&root).unwrap_or_default();
        let (additions, deletions, binary_count) = staged_numstat(&root);
        let last_commit = head_commit(&root);
        let can_commit = counts.staged > 0 && counts.conflicts == 0;
        let commit_reason = if counts.conflicts > 0 {
            Some("Resolve conflicts before committing.".to_string())
        } else if counts.staged == 0 {
            Some("No staged changes to commit.".to_string())
        } else {
            None
        };
        let (can_undo, undo_expired, undo_reason) = undo_availability(&root, last_commit.as_ref());
        CommitSummary {
            available: true,
            reason: None,
            is_repo: true,
            staged_count: counts.staged,
            unstaged_count: counts.unstaged,
            untracked_count: counts.untracked,
            additions,
            deletions,
            binary_count,
            conflict: counts.conflicts > 0,
            can_commit,
            commit_reason,
            can_undo,
            undo_expired,
            undo_reason,
            last_commit,
        }
    }

    pub fn git_action(&self, cwd: &Path, action: GitAction) -> Result<String, HostError> {
        let root = repository_root_required(cwd)?;
        let status = self.git_status(&root);
        let remote = status.remote.clone();
        match action {
            GitAction::Fetch => {
                let remote =
                    remote.ok_or_else(|| HostError::message("No git remote is configured."))?;
                git_stdout(&root, &["fetch", "--prune", &remote])?;
                Ok(format!("Fetched from {remote}."))
            }
            GitAction::Pull => {
                let branch = status
                    .branch
                    .clone()
                    .ok_or_else(|| HostError::message("Detached HEAD cannot be pulled."))?;
                if status.upstream.is_none() {
                    return Err(HostError::message(format!(
                        "Branch {branch} has no upstream tracking branch."
                    )));
                }
                let output = git_stdout(&root, &["pull", "--ff-only"])?;
                if output.is_empty() {
                    Ok(format!("Pulled {branch} with fast-forward only."))
                } else {
                    Ok(output)
                }
            }
            GitAction::Push => {
                let remote =
                    remote.ok_or_else(|| HostError::message("No git remote is configured."))?;
                let branch = status
                    .branch
                    .clone()
                    .ok_or_else(|| HostError::message("Detached HEAD cannot be pushed."))?;
                if status.upstream.is_some() {
                    git_stdout(&root, &["push"])?;
                } else {
                    git_stdout(&root, &["push", "--set-upstream", &remote, &branch])?;
                }
                Ok(format!("Pushed {branch} to {remote}."))
            }
            GitAction::Stash => {
                if !status.dirty {
                    return Err(HostError::message("There are no changes to stash."));
                }
                git_stdout(
                    &root,
                    &[
                        "stash",
                        "push",
                        "--include-untracked",
                        "--message",
                        "dot-code workbench",
                    ],
                )?;
                Ok("Stashed current changes.".to_string())
            }
        }
    }

    pub fn commit(&self, cwd: &Path, message: &str) -> Result<CommitInfo, HostError> {
        let message = message.trim();
        if message.is_empty() {
            return Err(HostError::message("Commit message cannot be empty."));
        }
        let root = repository_root_required(cwd)?;
        let summary = self.commit_summary(&root);
        if !summary.can_commit {
            return Err(HostError::message(summary.commit_reason.unwrap_or_else(
                || "There are no staged changes to commit.".to_string(),
            )));
        }
        git_stdout(&root, &["commit", "-m", message])?;
        head_commit(&root)
            .ok_or_else(|| HostError::message("Commit completed but HEAD is missing."))
    }

    pub fn unstage(&self, cwd: &Path, paths: &[String]) -> Result<String, HostError> {
        let root = repository_root_required(cwd)?;
        let summary = self.commit_summary(&root);
        if summary.staged_count == 0 {
            return Err(HostError::message(
                "There are no staged changes to unstage.",
            ));
        }
        let resolved_cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
        let has_head = git_output(&root, &["rev-parse", "--verify", "HEAD"])
            .is_some_and(|output| output.status.success());
        let requested: Vec<String> = paths
            .iter()
            .map(|path| path.trim().to_string())
            .filter(|path| !path.is_empty())
            .collect();
        let mut repo_paths = Vec::with_capacity(requested.len());
        for path in &requested {
            if Path::new(path).is_absolute() || path.contains('\0') {
                return Err(HostError::message(format!(
                    "Unstage path must be relative to the working directory: {path}"
                )));
            }
            let joined = lexical_normalize(&resolved_cwd.join(path));
            let relative = joined.strip_prefix(&root).map_err(|_| {
                HostError::message(format!("Unstage path is outside the repository: {path}"))
            })?;
            let relative = relative.to_string_lossy().into_owned();
            repo_paths.push(if relative.is_empty() {
                ".".to_string()
            } else {
                relative
            });
        }
        let all = repo_paths.is_empty();
        let mut command = Command::new("git");
        command.arg("-C").arg(&root);
        if has_head {
            command.args(["reset", "-q", "HEAD", "--"]);
        } else {
            command.args(["rm", "--cached", "-r", "--quiet", "--"]);
        }
        if all {
            command.arg(".");
        } else {
            for path in &repo_paths {
                command.arg(path);
            }
        }
        let output = command
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null())
            .output()
            .map_err(|error| HostError::message(format!("failed to run git: {error}")))?;
        if !output.status.success() {
            return Err(HostError::message(git_error(&output)));
        }
        let count = if all {
            summary.staged_count
        } else {
            repo_paths.len() as u32
        };
        Ok(format!("Unstaged {count} path(s)."))
    }

    pub fn undo_last_commit(&self, cwd: &Path) -> Result<String, HostError> {
        let root = repository_root_required(cwd)?;
        let summary = self.commit_summary(&root);
        if !summary.can_undo {
            return Err(HostError::message(summary.undo_reason.unwrap_or_else(
                || "The last commit cannot be undone.".to_string(),
            )));
        }
        let short = summary
            .last_commit
            .as_ref()
            .map(|commit| commit.short_hash.clone())
            .unwrap_or_else(|| "HEAD".to_string());
        git_stdout(&root, &["reset", "--soft", "HEAD~1"])?;
        Ok(format!("Undid commit {short}; its changes remain staged."))
    }
}

fn repository_root_required(cwd: &Path) -> Result<std::path::PathBuf, HostError> {
    changes::repository_root(cwd)
        .ok_or_else(|| HostError::message("Current directory is not a Git repository."))
}

fn parse_ahead_behind(text: &str) -> Option<(u32, u32)> {
    let mut parts = text.split_whitespace();
    let ahead = parts.next()?.parse().ok()?;
    let behind = parts.next()?.parse().ok()?;
    Some((ahead, behind))
}

pub(crate) fn lexical_normalize(path: &Path) -> std::path::PathBuf {
    let mut cleaned = std::path::PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                cleaned.pop();
            }
            other => cleaned.push(other.as_os_str()),
        }
    }
    cleaned
}

fn sanitize_remote_url(url: &str) -> String {
    let Some(scheme_end) = url.find("://") else {
        return url.to_string();
    };
    let authority = &url[scheme_end + 3..];
    let Some(at) = authority.find('@') else {
        return url.to_string();
    };
    if authority[..at].contains('/') {
        return url.to_string();
    }
    format!("{}://{}", &url[..scheme_end], &authority[at + 1..])
}

fn staged_numstat(root: &Path) -> (u32, u32, u32) {
    let Some(output) = git_output(root, &["diff", "--cached", "--numstat"]) else {
        return (0, 0, 0);
    };
    if !output.status.success() {
        return (0, 0, 0);
    }
    let mut additions = 0;
    let mut deletions = 0;
    let mut binary = 0;
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let mut fields = line.split('\t');
        let Some(added) = fields.next() else {
            continue;
        };
        let Some(removed) = fields.next() else {
            continue;
        };
        match (added.parse::<u32>(), removed.parse::<u32>()) {
            (Ok(added), Ok(removed)) => {
                additions += added;
                deletions += removed;
            }
            _ => binary += 1,
        }
    }
    (additions, deletions, binary)
}

fn head_commit(root: &Path) -> Option<CommitInfo> {
    let output = git_output(
        root,
        &["log", "-1", "--format=%H%x00%h%x00%s%x00%an%x00%ct"],
    )?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let fields: Vec<&str> = text.trim_end().split('\0').collect();
    if fields.len() < 5 {
        return None;
    }
    let timestamp = fields[4]
        .parse::<i64>()
        .ok()
        .and_then(|seconds| DateTime::<Utc>::from_timestamp(seconds, 0))
        .map(|value| value.to_rfc3339());
    Some(CommitInfo {
        hash: fields[0].to_string(),
        short_hash: fields[1].to_string(),
        subject: fields[2].to_string(),
        author: fields[3].to_string(),
        timestamp,
    })
}

fn undo_availability(root: &Path, commit: Option<&CommitInfo>) -> (bool, bool, Option<String>) {
    let Some(commit) = commit else {
        return (
            false,
            false,
            Some("There is no commit to undo.".to_string()),
        );
    };
    let parent = git_output(root, &["rev-parse", "--verify", "HEAD~1"])
        .is_some_and(|output| output.status.success());
    if !parent {
        return (
            false,
            false,
            Some("The initial commit cannot be undone with a soft reset.".to_string()),
        );
    }
    let parents = git_output(root, &["rev-list", "--parents", "-n", "1", "HEAD"])
        .filter(|output| output.status.success())
        .map(|output| {
            String::from_utf8_lossy(&output.stdout)
                .split_whitespace()
                .count()
        })
        .unwrap_or(0);
    if parents > 2 {
        return (
            false,
            false,
            Some("Merge commits cannot be undone with a soft reset.".to_string()),
        );
    }
    let timestamp = commit.timestamp.as_deref().and_then(|value| {
        DateTime::parse_from_rfc3339(value)
            .ok()
            .map(|value| value.timestamp())
    });
    if timestamp.is_some_and(|value| Utc::now().timestamp() - value > UNDO_WINDOW_SECONDS) {
        return (
            false,
            true,
            Some("Undo is only available for 10 minutes after committing.".to_string()),
        );
    }
    let upstream = git_output(
        root,
        &[
            "rev-parse",
            "--abbrev-ref",
            "--symbolic-full-name",
            "@{upstream}",
        ],
    )
    .filter(|output| output.status.success());
    if let Some(upstream) = upstream {
        let upstream = String::from_utf8_lossy(&upstream.stdout).trim().to_string();
        let counts = git_output(
            root,
            &[
                "rev-list",
                "--left-right",
                "--count",
                &format!("HEAD...{upstream}"),
            ],
        )
        .filter(|output| output.status.success())
        .and_then(|output| parse_ahead_behind(&String::from_utf8_lossy(&output.stdout)));
        if counts.is_some_and(|(ahead, _)| ahead == 0) {
            return (
                false,
                false,
                Some(
                    "The last commit is already on the upstream branch; undoing it would rewrite published history."
                        .to_string(),
                ),
            );
        }
    }
    (true, false, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::Host;
    use std::fs;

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

    fn repo() -> tempfile::TempDir {
        let repo = tempfile::tempdir().unwrap();
        git(repo.path(), &["init", "-b", "main"]);
        git(repo.path(), &["config", "user.email", "test@example.com"]);
        git(repo.path(), &["config", "user.name", "Test User"]);
        fs::write(repo.path().join("a.txt"), "hello\n").unwrap();
        git(repo.path(), &["add", "a.txt"]);
        git(repo.path(), &["commit", "-m", "initial"]);
        repo
    }

    #[test]
    fn non_repository_reports_unavailable_status() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let status = host.git_status(work.path());
        assert!(!status.available);
        assert!(!status.is_repo);
        assert!(status.reason.unwrap().contains("not a Git repository"));
    }

    #[test]
    fn remote_urls_do_not_expose_embedded_credentials() {
        assert_eq!(
            sanitize_remote_url("https://token@github.com/org/repo.git"),
            "https://github.com/org/repo.git"
        );
        assert_eq!(
            sanitize_remote_url("https://github.com/org/repo.git"),
            "https://github.com/org/repo.git"
        );
    }

    #[test]
    fn commit_unstage_and_undo_cover_a_real_repository() {
        let home = tempfile::tempdir().unwrap();
        let repo = repo();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        fs::write(repo.path().join("a.txt"), "changed\n").unwrap();
        fs::write(repo.path().join("b.txt"), "new\n").unwrap();
        let before = host.commit_summary(repo.path());
        assert!(before.is_repo);
        assert_eq!(before.staged_count, 0);
        assert_eq!(before.unstaged_count, 1);
        assert_eq!(before.untracked_count, 1);
        git(repo.path(), &["add", "a.txt"]);
        let staged = host.commit_summary(repo.path());
        assert_eq!(staged.staged_count, 1);
        assert_eq!(staged.additions, 1);
        assert_eq!(staged.deletions, 1);
        host.commit(repo.path(), "second").unwrap();
        let after = host.commit_summary(repo.path());
        assert!(after.can_undo);
        assert_eq!(after.last_commit.unwrap().subject, "second");
        host.undo_last_commit(repo.path()).unwrap();
        let undone = host.commit_summary(repo.path());
        assert_eq!(undone.staged_count, 1);
        assert_eq!(undone.last_commit.unwrap().subject, "initial");
        host.unstage(repo.path(), &[]).unwrap();
        assert_eq!(host.commit_summary(repo.path()).staged_count, 0);
        let status = host.git_status(repo.path());
        assert!(status.dirty);
        assert_eq!(status.branch.as_deref(), Some("main"));
    }
}

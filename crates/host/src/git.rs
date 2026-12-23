use crate::changes;
use crate::error::HostError;
use crate::host::Host;
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::str::FromStr;

const UNDO_WINDOW_SECONDS: i64 = 600;
const MAX_PATCH_BYTES: usize = 262_144;
const MAX_UNTRACKED_BYTES: u64 = 1024 * 1024;
const MAX_COMMIT_CHUNK: usize = 262_144;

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

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitFile {
    pub path: String,
    pub index: String,
    pub worktree: String,
    pub staged: bool,
    pub unstaged: bool,
    pub untracked: bool,
    pub added: u32,
    pub removed: u32,
    pub binary: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct GitDiff {
    pub patch: String,
    pub cut: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitLogEntry {
    pub hash: String,
    pub short_hash: String,
    pub subject: String,
    pub author: String,
    pub date: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct GitBranch {
    pub name: String,
    pub current: bool,
    pub merged: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct GitRemote {
    pub name: String,
    pub url: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitFile {
    pub path: String,
    pub added: u32,
    pub removed: u32,
    pub binary: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitDetail {
    pub hash: String,
    pub short_hash: String,
    pub subject: String,
    pub author: String,
    pub date: String,
    pub files: Vec<GitCommitFile>,
    pub patch: String,
    pub next_offset: u64,
    pub eof: bool,
    pub size: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequestResult {
    pub url: Option<String>,
    pub created: bool,
    pub output: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitAction {
    Fetch,
    Pull,
    Push,
    Stash,
    StashPop,
}

impl FromStr for GitAction {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim() {
            "fetch" => Ok(GitAction::Fetch),
            "pull" => Ok(GitAction::Pull),
            "push" => Ok(GitAction::Push),
            "stash" => Ok(GitAction::Stash),
            "stash-pop" | "stash_pop" => Ok(GitAction::StashPop),
            other => Err(format!(
                "unknown git action {other:?}; expected fetch, pull, push, stash, or stash-pop"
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

fn clear_git_env(command: &mut Command) {
    let keys: Vec<OsString> = std::env::vars_os()
        .map(|(key, _)| key)
        .filter(|key| key.to_string_lossy().starts_with("GIT_"))
        .collect();
    for key in keys {
        command.env_remove(key);
    }
}

fn prepare_git_command(command: &mut Command) {
    clear_git_env(command);
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LITERAL_PATHSPECS", "1")
        .stdin(Stdio::null());
}

pub(crate) fn git_output(dir: &Path, args: &[&str]) -> Option<Output> {
    let mut command = Command::new("git");
    command
        .arg("--no-optional-locks")
        .args(["-c", "core.fileMode=false", "-c", "core.quotePath=false"])
        .arg("-C")
        .arg(dir)
        .args(args);
    prepare_git_command(&mut command);
    command.output().ok()
}

pub(crate) fn git_stdout(dir: &Path, args: &[&str]) -> Result<String, HostError> {
    let mut command = Command::new("git");
    command
        .args(["-c", "core.fileMode=false", "-c", "core.quotePath=false"])
        .arg("-C")
        .arg(dir)
        .args(args);
    prepare_git_command(&mut command);
    let output = command
        .output()
        .map_err(|error| HostError::message(format!("failed to run git: {error}")))?;
    if !output.status.success() {
        return Err(HostError::message(git_error(&output)));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn dev_null() -> &'static str {
    if cfg!(windows) {
        "NUL"
    } else {
        "/dev/null"
    }
}

fn configured_filter_names(dir: &Path) -> Vec<String> {
    let Some(output) = git_output(
        dir,
        &["config", "-z", "--includes", "--get-regexp", r"^filter\."],
    ) else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let mut names = HashSet::new();
    for entry in output.stdout.split(|byte| *byte == 0) {
        let text = String::from_utf8_lossy(entry);
        let Some(key) = text.split('\n').next() else {
            continue;
        };
        let Some(rest) = key.strip_prefix("filter.") else {
            continue;
        };
        let Some(dot) = rest.rfind('.') else {
            continue;
        };
        let name = &rest[..dot];
        if !name.is_empty() {
            names.insert(name.to_string());
        }
    }
    let mut names: Vec<String> = names.into_iter().collect();
    names.sort();
    names
}

fn filter_disable_args(dir: &Path) -> Vec<String> {
    let mut args = Vec::new();
    for name in configured_filter_names(dir) {
        for (field, value) in [
            ("clean", ""),
            ("smudge", ""),
            ("process", ""),
            ("required", "false"),
        ] {
            args.push("-c".to_string());
            args.push(format!("filter.{name}.{field}={value}"));
        }
    }
    args
}

fn git_read_output(dir: &Path, args: &[&str], disable_filters: bool) -> Option<Output> {
    let mut command = Command::new("git");
    command
        .arg("--no-optional-locks")
        .arg("-c")
        .arg(format!("core.hooksPath={}", dev_null()))
        .arg("-c")
        .arg("log.showSignature=false")
        .arg("-c")
        .arg("core.fileMode=false")
        .arg("-c")
        .arg("core.quotePath=false");
    if disable_filters {
        for arg in filter_disable_args(dir) {
            command.arg(arg);
        }
    }
    command.arg("-C").arg(dir).args(args);
    prepare_git_command(&mut command);
    command.output().ok()
}

fn git_read_stdout(dir: &Path, args: &[&str], disable_filters: bool) -> Result<String, HostError> {
    let output = git_read_output(dir, args, disable_filters)
        .ok_or_else(|| HostError::message("failed to run git."))?;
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
    let output = git_read_output(
        root,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--ignore-submodules=dirty",
        ],
        true,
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
        let head = git_read_output(&root, &["rev-parse", "--short", "HEAD"], false)
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
            .filter(|value| !value.is_empty());
        let detached = branch.is_none() && head.is_some();
        let upstream = git_read_output(
            &root,
            &[
                "rev-parse",
                "--abbrev-ref",
                "--symbolic-full-name",
                "@{upstream}",
            ],
            false,
        )
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .filter(|value| !value.is_empty());
        let (ahead, behind) = match upstream.as_deref() {
            Some(upstream) => git_read_output(
                &root,
                &[
                    "rev-list",
                    "--left-right",
                    "--count",
                    &format!("HEAD...{upstream}"),
                ],
                false,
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
        let remotes = git_read_output(&root, &["remote"], false)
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
            git_read_output(&root, &["remote", "get-url", remote], false)
                .filter(|output| output.status.success())
                .map(|output| sanitize_remote_url(String::from_utf8_lossy(&output.stdout).trim()))
                .filter(|value| !value.is_empty())
        });
        let stash_count = git_read_output(&root, &["stash", "list"], false)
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
            GitAction::StashPop => {
                if status.stash_count == 0 {
                    return Err(HostError::message("There is no stash to pop."));
                }
                git_stdout(&root, &["stash", "pop"])?;
                Ok("Popped the most recent stash.".to_string())
            }
        }
    }

    pub fn git_files(&self, cwd: &Path) -> Result<Vec<GitFile>, HostError> {
        let root = repository_root_required(cwd)?;
        let entries = status_entries(&root)?;
        let staged = numstat_map(&root, true);
        let unstaged = numstat_map(&root, false);
        let mut files = Vec::with_capacity(entries.len());
        for entry in entries {
            let untracked = entry.untracked();
            let mut added = 0;
            let mut removed = 0;
            let mut binary = false;
            if untracked {
                if let Some((count, is_binary)) = untracked_stats(&root.join(&entry.path)) {
                    added = count;
                    binary = is_binary;
                }
            } else {
                if let Some(stats) = staged.get(&entry.path) {
                    added += stats.added;
                    removed += stats.removed;
                    binary |= stats.binary;
                }
                if let Some(stats) = unstaged.get(&entry.path) {
                    added += stats.added;
                    removed += stats.removed;
                    binary |= stats.binary;
                }
            }
            let staged_flag = !untracked && entry.index != ' ' && entry.index != '?';
            let unstaged_flag = !untracked && entry.worktree != ' ';
            files.push(GitFile {
                path: entry.path,
                index: entry.index.to_string(),
                worktree: entry.worktree.to_string(),
                staged: staged_flag,
                unstaged: unstaged_flag,
                untracked,
                added,
                removed,
                binary,
            });
        }
        files.sort_by(|left, right| left.path.cmp(&right.path));
        Ok(files)
    }

    pub fn git_diff(&self, cwd: &Path, path: &str, staged: bool) -> Result<GitDiff, HostError> {
        let root = repository_root_required(cwd)?;
        let relative = resolve_repo_path(cwd, &root, path, "Diff")?;
        let entries = status_entries(&root)?;
        let untracked = lookup_status(&entries, &relative).is_some_and(StatusEntry::untracked);
        if untracked {
            return Ok(synthetic_new_file_patch(&root, &relative));
        }
        let mut args = vec![
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--ignore-submodules=dirty",
        ];
        if staged {
            args.push("--cached");
        }
        args.push("--");
        args.push(&relative);
        let output = git_read_output(&root, &args, true)
            .ok_or_else(|| HostError::message("failed to run git diff."))?;
        if !output.status.success() {
            return Err(HostError::message(git_error(&output)));
        }
        let mut cut = output.stdout.len() > MAX_PATCH_BYTES;
        let bytes = &output.stdout[..output.stdout.len().min(MAX_PATCH_BYTES)];
        let mut patch = String::from_utf8_lossy(bytes).into_owned();
        if patch.len() > MAX_PATCH_BYTES {
            let mut boundary = MAX_PATCH_BYTES;
            while !patch.is_char_boundary(boundary) {
                boundary -= 1;
            }
            patch.truncate(boundary);
            cut = true;
        }
        Ok(GitDiff { patch, cut })
    }

    pub fn stage_paths(&self, cwd: &Path, paths: &[String]) -> Result<String, HostError> {
        let root = repository_root_required(cwd)?;
        let repo_paths = resolve_repo_paths(cwd, &root, paths, "Stage")?;
        let mut args = vec!["add", "--"];
        args.extend(repo_paths.iter().map(String::as_str));
        git_stdout(&root, &args)?;
        Ok(format!("Staged {} path(s).", repo_paths.len()))
    }

    pub fn discard_paths(
        &self,
        cwd: &Path,
        paths: &[String],
        confirmed: bool,
    ) -> Result<String, HostError> {
        if !confirmed {
            return Err(HostError::message("Discarding changes needs confirmation."));
        }
        let root = repository_root_required(cwd)?;
        let repo_paths = resolve_repo_paths(cwd, &root, paths, "Discard")?;
        let entries = status_entries(&root)?;
        let mut actions = Vec::with_capacity(repo_paths.len());
        for relative in repo_paths {
            let untracked = lookup_status(&entries, &relative).is_some_and(StatusEntry::untracked);
            if untracked {
                let target = root.join(&relative);
                let metadata = fs::symlink_metadata(&target).map_err(|error| {
                    HostError::message(format!("Cannot discard {relative}: {error}"))
                })?;
                if metadata.is_dir() {
                    return Err(HostError::message(format!(
                        "Cannot discard directory {relative}."
                    )));
                }
            }
            actions.push((untracked, relative));
        }
        for (untracked, relative) in &actions {
            if *untracked {
                let target = root.join(relative);
                fs::remove_file(&target).map_err(|error| {
                    HostError::message(format!("Cannot discard {relative}: {error}"))
                })?;
            } else {
                git_stdout(&root, &["restore", "--worktree", "--", relative])?;
            }
        }
        Ok(format!("Discarded {} path(s).", actions.len()))
    }

    pub fn git_log(&self, cwd: &Path, limit: u32) -> Result<Vec<GitLogEntry>, HostError> {
        let root = repository_root_required(cwd)?;
        let limit = limit.clamp(1, 200).to_string();
        let output = git_read_output(
            &root,
            &[
                "log",
                "-n",
                &limit,
                "--pretty=format:%H%x1f%h%x1f%s%x1f%an%x1f%aI",
            ],
            false,
        )
        .ok_or_else(|| HostError::message("failed to run git log."))?;
        if !output.status.success() {
            let error = git_error(&output);
            if error.contains("does not have any commits") {
                return Ok(Vec::new());
            }
            return Err(HostError::message(error));
        }
        let mut entries = Vec::new();
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            let fields: Vec<&str> = line.splitn(5, '\x1f').collect();
            if fields.len() < 5 {
                continue;
            }
            entries.push(GitLogEntry {
                hash: fields[0].to_string(),
                short_hash: fields[1].to_string(),
                subject: fields[2].to_string(),
                author: fields[3].to_string(),
                date: fields[4].to_string(),
            });
        }
        Ok(entries)
    }

    pub fn git_show(
        &self,
        cwd: &Path,
        revision: &str,
        offset: u64,
        limit: usize,
    ) -> Result<GitCommitDetail, HostError> {
        let revision = revision.trim();
        if revision.len() < 4
            || revision.len() > 64
            || !revision
                .chars()
                .all(|character| character.is_ascii_hexdigit())
        {
            return Err(HostError::message("Invalid commit ID."));
        }
        let root = repository_root_required(cwd)?;
        let meta = git_read_stdout(
            &root,
            &[
                "show",
                "-s",
                "--no-color",
                "--format=%H%x1f%h%x1f%s%x1f%an%x1f%aI",
                revision,
            ],
            false,
        )?;
        let fields: Vec<&str> = meta.splitn(5, '\x1f').collect();
        if fields.len() < 5 {
            return Err(HostError::message("Could not read this commit."));
        }
        let output = git_read_output(
            &root,
            &[
                "show",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                "--ignore-submodules=dirty",
                "--format=",
                revision,
            ],
            true,
        )
        .ok_or_else(|| HostError::message("failed to run git show."))?;
        if !output.status.success() {
            return Err(HostError::message(git_error(&output)));
        }
        let patch = String::from_utf8_lossy(&output.stdout).into_owned();
        let stat = git_read_output(
            &root,
            &[
                "show",
                "--numstat",
                "-z",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                "--ignore-submodules=dirty",
                "--format=",
                revision,
            ],
            true,
        )
        .filter(|output| output.status.success())
        .map(|output| parse_numstat_list(&output.stdout))
        .unwrap_or_default();
        let size = patch.len() as u64;
        let (text, next_offset, eof) =
            slice_text_chunk(&patch, offset, limit.min(MAX_COMMIT_CHUNK));
        Ok(GitCommitDetail {
            hash: fields[0].to_string(),
            short_hash: fields[1].to_string(),
            subject: fields[2].to_string(),
            author: fields[3].to_string(),
            date: fields[4].to_string(),
            files: stat,
            patch: text,
            next_offset,
            eof,
            size,
        })
    }

    pub fn create_pr(
        &self,
        cwd: &Path,
        title: &str,
        body: &str,
    ) -> Result<PullRequestResult, HostError> {
        let root = repository_root_required(cwd)?;
        let status = self.git_status(&root);
        let branch = status.branch.clone().ok_or_else(|| {
            HostError::message("Switch to a branch before opening a pull request.")
        })?;
        let remote = status
            .remote
            .clone()
            .ok_or_else(|| HostError::message("Add a remote before opening a pull request."))?;
        let default = default_branch(&root, &remote);
        if !default.is_empty() && branch == default {
            return Err(HostError::message(format!(
                "Create a branch for this work first: pull requests go into {default}."
            )));
        }
        let remote_url = status
            .remote_url
            .clone()
            .or_else(|| remote_raw_url(&root, &remote))
            .unwrap_or_default();
        if status.upstream.is_none() || status.ahead > 0 {
            let (push_remote, into, track) = if let Some(upstream) = status.upstream.as_deref() {
                let (upstream_remote, upstream_branch) = upstream
                    .split_once('/')
                    .map(|(remote, branch)| (remote.to_string(), branch.to_string()))
                    .unwrap_or((remote.clone(), branch.clone()));
                (upstream_remote, upstream_branch, false)
            } else {
                (remote.clone(), branch.clone(), true)
            };
            push_ref(&root, &push_remote, &branch, &into, track)?;
        }
        if command_in_path("gh") {
            let output = gh_pr_create(&root, &branch, &default, title, body)?;
            let url = output
                .split_whitespace()
                .rev()
                .find(|word| word.starts_with("https://"))
                .map(str::to_string);
            return Ok(PullRequestResult {
                url,
                created: true,
                output,
            });
        }
        let url = compare_url(&remote_url, &default, &branch)?;
        Ok(PullRequestResult {
            url: Some(url),
            created: false,
            output: String::new(),
        })
    }

    pub fn git_branches(&self, cwd: &Path) -> Result<Vec<GitBranch>, HostError> {
        let root = repository_root_required(cwd)?;
        let output = git_read_output(
            &root,
            &["branch", "--format=%(HEAD)%09%(refname:short)"],
            false,
        )
        .ok_or_else(|| HostError::message("failed to run git branch."))?;
        if !output.status.success() {
            return Err(HostError::message(git_error(&output)));
        }
        let merged: HashSet<String> = git_read_output(
            &root,
            &["branch", "--format=%(refname:short)", "--merged"],
            false,
        )
        .filter(|output| output.status.success())
        .map(|output| {
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .map(|line| line.trim().to_string())
                .filter(|name| !name.is_empty())
                .collect()
        })
        .unwrap_or_default();
        let mut branches = Vec::new();
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            let Some((marker, name)) = line.split_once('\t') else {
                continue;
            };
            let name = name.trim();
            if name.is_empty() || name.starts_with('(') {
                continue;
            }
            branches.push(GitBranch {
                name: name.to_string(),
                current: marker.trim() == "*",
                merged: merged.contains(name),
            });
        }
        Ok(branches)
    }

    pub fn git_branch_action(
        &self,
        cwd: &Path,
        action: &str,
        branch: &str,
    ) -> Result<String, HostError> {
        let root = repository_root_required(cwd)?;
        let branch = validate_ref_name("branch", branch)?;
        match action.trim() {
            "switch" => {
                git_switch(&root, &branch)?;
                Ok(format!("Switched to branch {branch}."))
            }
            "create" => {
                git_switch_create(&root, &branch)?;
                Ok(format!("Created and switched to branch {branch}."))
            }
            "delete" => {
                git_stdout(&root, &["branch", "-d", &branch])?;
                Ok(format!("Deleted branch {branch}."))
            }
            "merge" => {
                git_stdout(&root, &["merge", &branch])?;
                Ok(format!("Merged {branch} into the current branch."))
            }
            other => Err(HostError::message(format!(
                "unknown branch action {other:?}; expected switch, create, delete, or merge"
            ))),
        }
    }

    pub fn git_remotes(&self, cwd: &Path) -> Result<Vec<GitRemote>, HostError> {
        let root = repository_root_required(cwd)?;
        let output = git_read_output(&root, &["remote", "-v"], false)
            .ok_or_else(|| HostError::message("failed to run git remote."))?;
        if !output.status.success() {
            return Err(HostError::message(git_error(&output)));
        }
        let mut seen = HashSet::new();
        let mut remotes = Vec::new();
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            let line = line.trim_end();
            let Some((name, rest)) = line.split_once('\t').or_else(|| line.split_once(' ')) else {
                continue;
            };
            let Some(url) = rest.strip_suffix(" (fetch)") else {
                continue;
            };
            let name = name.trim();
            let url = url.trim();
            if name.is_empty() || url.is_empty() {
                continue;
            }
            if seen.insert((name.to_string(), url.to_string())) {
                remotes.push(GitRemote {
                    name: name.to_string(),
                    url: url.to_string(),
                });
            }
        }
        Ok(remotes)
    }

    pub fn git_remote_action(
        &self,
        cwd: &Path,
        action: &str,
        name: &str,
        url: Option<&str>,
    ) -> Result<String, HostError> {
        let root = repository_root_required(cwd)?;
        let name = validate_ref_name("remote", name)?;
        match action.trim() {
            "add" => {
                let url = url
                    .map(str::trim)
                    .filter(|url| !url.is_empty())
                    .ok_or_else(|| HostError::message("Remote URL is required."))?;
                let url = validate_remote_url(url)?;
                git_stdout(&root, &["remote", "add", &name, &url])?;
                Ok(format!("Added remote {name}."))
            }
            "remove" => {
                git_stdout(&root, &["remote", "remove", &name])?;
                Ok(format!("Removed remote {name}."))
            }
            other => Err(HostError::message(format!(
                "unknown remote action {other:?}; expected add or remove"
            ))),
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
        let has_head = git_read_output(&root, &["rev-parse", "--verify", "HEAD"], false)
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

struct StatusEntry {
    path: String,
    index: char,
    worktree: char,
}

impl StatusEntry {
    fn untracked(&self) -> bool {
        self.index == '?' && self.worktree == '?'
    }
}

struct Numstat {
    added: u32,
    removed: u32,
    binary: bool,
}

fn status_entries(root: &Path) -> Result<Vec<StatusEntry>, HostError> {
    let output = git_read_output(
        root,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--ignore-submodules=dirty",
        ],
        true,
    )
    .ok_or_else(|| HostError::message("failed to run git status."))?;
    if !output.status.success() {
        return Err(HostError::message(git_error(&output)));
    }
    let fields: Vec<&[u8]> = output.stdout.split(|byte| *byte == 0).collect();
    let mut entries = Vec::new();
    let mut index = 0;
    while index < fields.len() {
        let record = fields[index];
        index += 1;
        if record.len() < 4 || record[2] != b' ' {
            continue;
        }
        let x = record[0] as char;
        let y = record[1] as char;
        if matches!(x, 'R' | 'C') || matches!(y, 'R' | 'C') {
            index += 1;
        }
        let path = String::from_utf8_lossy(&record[3..]).into_owned();
        if path.is_empty() {
            continue;
        }
        entries.push(StatusEntry {
            path,
            index: x,
            worktree: y,
        });
    }
    Ok(entries)
}

fn lookup_status<'a>(entries: &'a [StatusEntry], path: &str) -> Option<&'a StatusEntry> {
    entries
        .iter()
        .find(|entry| entry.path == path || entry.path.trim_end_matches('/') == path)
}

fn numstat_map(root: &Path, staged: bool) -> HashMap<String, Numstat> {
    let mut args = vec![
        "diff",
        "--numstat",
        "-z",
        "--no-ext-diff",
        "--no-textconv",
        "--ignore-submodules=dirty",
    ];
    if staged {
        args.push("--cached");
    }
    let Some(output) = git_read_output(root, &args, true) else {
        return HashMap::new();
    };
    if !output.status.success() {
        return HashMap::new();
    }
    parse_numstat(&output.stdout)
}

fn parse_numstat(stdout: &[u8]) -> HashMap<String, Numstat> {
    let fields: Vec<&[u8]> = stdout.split(|byte| *byte == 0).collect();
    let mut map = HashMap::new();
    let mut index = 0;
    while index < fields.len() {
        let field = fields[index];
        if field.is_empty() {
            index += 1;
            continue;
        }
        let mut parts = field.splitn(3, |byte| *byte == b'\t');
        let (Some(added_raw), Some(removed_raw)) = (parts.next(), parts.next()) else {
            index += 1;
            continue;
        };
        let path_part = parts.next().unwrap_or(&[]);
        let mut consumed = 1;
        let path = if path_part.is_empty() {
            if index + 2 < fields.len() {
                consumed = 3;
                String::from_utf8_lossy(fields[index + 2]).into_owned()
            } else {
                index += 1;
                continue;
            }
        } else {
            String::from_utf8_lossy(path_part).into_owned()
        };
        index += consumed;
        let added = String::from_utf8_lossy(added_raw).parse::<u32>();
        let removed = String::from_utf8_lossy(removed_raw).parse::<u32>();
        let stats = match (added, removed) {
            (Ok(added), Ok(removed)) => Numstat {
                added,
                removed,
                binary: false,
            },
            _ => Numstat {
                added: 0,
                removed: 0,
                binary: true,
            },
        };
        if !path.is_empty() {
            map.insert(path, stats);
        }
    }
    map
}

fn parse_numstat_list(stdout: &[u8]) -> Vec<GitCommitFile> {
    let fields: Vec<&[u8]> = stdout.split(|byte| *byte == 0).collect();
    let mut files = Vec::new();
    let mut index = 0;
    while index < fields.len() {
        let field = fields[index];
        if field.is_empty() {
            index += 1;
            continue;
        }
        let mut parts = field.splitn(3, |byte| *byte == b'\t');
        let (Some(added_raw), Some(removed_raw)) = (parts.next(), parts.next()) else {
            index += 1;
            continue;
        };
        let path_part = parts.next().unwrap_or(&[]);
        let mut consumed = 1;
        let path = if path_part.is_empty() {
            if index + 2 < fields.len() {
                consumed = 3;
                String::from_utf8_lossy(fields[index + 2]).into_owned()
            } else {
                index += 1;
                continue;
            }
        } else {
            String::from_utf8_lossy(path_part).into_owned()
        };
        index += consumed;
        let added = String::from_utf8_lossy(added_raw).parse::<u32>();
        let removed = String::from_utf8_lossy(removed_raw).parse::<u32>();
        let (added, removed, binary) = match (added, removed) {
            (Ok(added), Ok(removed)) => (added, removed, false),
            _ => (0, 0, true),
        };
        if !path.is_empty() {
            files.push(GitCommitFile {
                path,
                added,
                removed,
                binary,
            });
        }
    }
    files.sort_by(|left, right| left.path.cmp(&right.path));
    files
}

fn slice_text_chunk(text: &str, offset: u64, limit: usize) -> (String, u64, bool) {
    let len = text.len();
    let mut start = offset.min(len as u64) as usize;
    while start < len && !text.is_char_boundary(start) {
        start += 1;
    }
    let limit = limit.max(1);
    let mut end = (start + limit).min(len);
    while end > start && !text.is_char_boundary(end) {
        end -= 1;
    }
    let next = end as u64;
    (text[start..end].to_string(), next, next >= len as u64)
}

fn remote_raw_url(root: &Path, remote: &str) -> Option<String> {
    git_read_output(root, &["remote", "get-url", remote], false)
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .filter(|value| !value.is_empty())
}

fn default_branch(root: &Path, remote: &str) -> String {
    if !remote.is_empty() {
        let reference = format!("refs/remotes/{remote}/HEAD");
        if let Ok(head) = git_read_stdout(
            root,
            &["symbolic-ref", "--quiet", "--short", &reference],
            false,
        ) {
            let head = head.trim();
            if !head.is_empty() {
                return head
                    .strip_prefix(&format!("{remote}/"))
                    .unwrap_or(head)
                    .to_string();
            }
        }
    }
    let branches = git_read_output(
        root,
        &["for-each-ref", "--format=%(refname:short)", "refs/heads"],
        false,
    )
    .filter(|output| output.status.success())
    .map(|output| {
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .map(str::to_string)
            .collect::<Vec<_>>()
    })
    .unwrap_or_default();
    ["main", "master", "trunk"]
        .into_iter()
        .find(|name| branches.iter().any(|branch| branch == name))
        .unwrap_or("")
        .to_string()
}

fn remote_web_url(remote: &str) -> Option<String> {
    let remote = remote.trim();
    if remote.is_empty() {
        return None;
    }
    let allowed_host = |host: &str| {
        !host.is_empty()
            && host.chars().all(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_')
            })
    };
    let allowed_path = |path: &str| {
        !path.is_empty()
            && path.chars().all(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_' | '/')
            })
    };
    let clean = |path: &str| {
        let path = path.trim_matches('/');
        path.strip_suffix(".git").unwrap_or(path).to_string()
    };
    if let Some((_, rest)) = remote.split_once('@') {
        if let Some((host, path)) = rest.split_once(':') {
            let path = clean(path);
            if allowed_host(host) && allowed_path(&path) {
                return Some(format!("https://{host}/{path}"));
            }
        }
    }
    for scheme in ["https://", "ssh://"] {
        if let Some(rest) = remote.strip_prefix(scheme) {
            if let Some((authority, path)) = rest.split_once('/') {
                let host = authority.rsplit('@').next().unwrap_or(authority);
                let host = host.split(':').next().unwrap_or(host);
                let path = clean(path);
                if allowed_host(host) && allowed_path(&path) {
                    return Some(format!("https://{host}/{path}"));
                }
            }
        }
    }
    None
}

fn percent_encode(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(*byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(*byte as char);
        } else {
            encoded.push_str(&format!("%{:02X}", byte));
        }
    }
    encoded
}

fn compare_url(remote: &str, default_branch: &str, branch: &str) -> Result<String, HostError> {
    let web = remote_web_url(remote).ok_or_else(|| {
        HostError::message(
            "Install the GitHub CLI (gh), or add a GitHub remote, to open a pull request from here.",
        )
    })?;
    let base = if default_branch.is_empty() {
        "main"
    } else {
        default_branch
    };
    Ok(format!(
        "{web}/compare/{}...{}?expand=1",
        percent_encode(base),
        percent_encode(branch)
    ))
}

fn command_in_path(name: &str) -> bool {
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&paths).any(|directory| {
        let candidate = directory.join(name);
        if cfg!(windows) {
            candidate.is_file()
                || candidate.with_extension("cmd").is_file()
                || candidate.with_extension("exe").is_file()
        } else {
            candidate.is_file()
        }
    })
}

fn gh_pr_create(
    root: &Path,
    branch: &str,
    default_branch: &str,
    title: &str,
    body: &str,
) -> Result<String, HostError> {
    let mut command = Command::new("gh");
    command.arg("pr").arg("create").arg("--head").arg(branch);
    if !default_branch.is_empty() {
        command.arg("--base").arg(default_branch);
    }
    let title = title.trim();
    if title.is_empty() {
        command.arg("--fill");
    } else {
        let title: String = title.chars().take(300).collect();
        let body: String = body.trim().chars().take(20_000).collect();
        command.arg("--title").arg(title).arg("--body").arg(body);
    }
    command
        .current_dir(root)
        .env("GH_PROMPT_DISABLED", "1")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null());
    let output = command
        .output()
        .map_err(|error| HostError::message(format!("Could not run GitHub CLI (gh): {error}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let message = [stderr.as_str(), stdout.as_str()]
            .into_iter()
            .flat_map(str::lines)
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or("gh pr create failed");
        return Err(HostError::message(message.to_string()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn push_ref(
    root: &Path,
    remote: &str,
    branch: &str,
    into: &str,
    set_upstream: bool,
) -> Result<String, HostError> {
    let mut command = Command::new("git");
    command
        .args([
            "-c",
            "protocol.ext.allow=never",
            "-c",
            "core.fileMode=false",
            "-C",
        ])
        .arg(root)
        .args(["push", "--receive-pack=git-receive-pack"]);
    if set_upstream {
        command.arg("--set-upstream");
    }
    command
        .arg("--")
        .arg(remote)
        .arg(format!("refs/heads/{branch}:refs/heads/{into}"));
    prepare_git_command(&mut command);
    let output = command
        .output()
        .map_err(|error| HostError::message(format!("failed to run git push: {error}")))?;
    if !output.status.success() {
        return Err(HostError::message(git_error(&output)));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn untracked_stats(path: &Path) -> Option<(u32, bool)> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_UNTRACKED_BYTES {
        return Some((0, false));
    }
    let bytes = fs::read(path).ok()?;
    if bytes.contains(&0) {
        return Some((0, true));
    }
    let mut lines = bytes.iter().filter(|byte| **byte == b'\n').count();
    if !bytes.is_empty() && !bytes.ends_with(b"\n") {
        lines += 1;
    }
    Some((lines as u32, false))
}

fn resolve_repo_path(cwd: &Path, root: &Path, raw: &str, label: &str) -> Result<String, HostError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(HostError::message(format!("{label} path cannot be empty.")));
    }
    if raw.contains('\0') || Path::new(raw).is_absolute() {
        return Err(HostError::message(format!(
            "{label} path must be relative to the working directory: {raw}"
        )));
    }
    let resolved_cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    let joined = lexical_normalize(&resolved_cwd.join(raw));
    let relative = joined.strip_prefix(root).map_err(|_| {
        HostError::message(format!("{label} path is outside the repository: {raw}"))
    })?;
    let relative = relative.to_string_lossy().into_owned();
    Ok(if relative.is_empty() {
        ".".to_string()
    } else {
        relative
    })
}

fn resolve_repo_paths(
    cwd: &Path,
    root: &Path,
    paths: &[String],
    label: &str,
) -> Result<Vec<String>, HostError> {
    if paths.is_empty() {
        return Err(HostError::message("No paths were provided."));
    }
    let mut resolved = Vec::with_capacity(paths.len());
    for raw in paths {
        let raw = raw.trim();
        if raw.is_empty() {
            continue;
        }
        resolved.push(resolve_repo_path(cwd, root, raw, label)?);
    }
    if resolved.is_empty() {
        return Err(HostError::message("No paths were provided."));
    }
    Ok(resolved)
}

fn validate_ref_name(kind: &str, value: &str) -> Result<String, HostError> {
    if value.is_empty() {
        return Err(HostError::message(format!("{kind} name cannot be empty.")));
    }
    if value.contains('\0')
        || value.chars().any(char::is_whitespace)
        || value.starts_with('-')
        || value.contains("..")
    {
        return Err(HostError::message(format!("Invalid {kind} name: {value}")));
    }
    Ok(value.to_string())
}

fn switch_unsupported(message: &str) -> bool {
    let message = message.to_ascii_lowercase();
    message.contains("is not a git command")
        || message.contains("unknown subcommand")
        || message.contains("unknown command")
}

fn git_switch(root: &Path, branch: &str) -> Result<(), HostError> {
    match git_stdout(root, &["switch", branch]) {
        Ok(_) => Ok(()),
        Err(error) if switch_unsupported(&error.to_string()) => {
            git_stdout(root, &["checkout", branch])?;
            Ok(())
        }
        Err(error) => Err(error),
    }
}

fn git_switch_create(root: &Path, branch: &str) -> Result<(), HostError> {
    match git_stdout(root, &["switch", "-c", branch]) {
        Ok(_) => Ok(()),
        Err(error) if switch_unsupported(&error.to_string()) => {
            git_stdout(root, &["checkout", "-b", branch])?;
            Ok(())
        }
        Err(error) => Err(error),
    }
}

fn synthetic_new_file_patch(root: &Path, relative: &str) -> GitDiff {
    let path = root.join(relative);
    let Ok(metadata) = fs::symlink_metadata(&path) else {
        return GitDiff::default();
    };
    if metadata.file_type().is_symlink() {
        let Ok(target) = fs::read_link(&path) else {
            return GitDiff::default();
        };
        let target = target.to_string_lossy();
        let patch = format!(
            "diff --git a/{relative} b/{relative}\nnew file mode 120000\n--- /dev/null\n+++ b/{relative}\n@@ -0,0 +1 @@\n+{target}\n\\ No newline at end of file\n"
        );
        return GitDiff { patch, cut: false };
    }
    if !metadata.is_file() || metadata.len() > MAX_UNTRACKED_BYTES {
        return GitDiff::default();
    }
    let mut bytes = Vec::new();
    let Some(file) = fs::File::open(&path).ok() else {
        return GitDiff::default();
    };
    if file
        .take(MAX_PATCH_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .is_err()
    {
        return GitDiff::default();
    }
    let read_cut = bytes.len() > MAX_PATCH_BYTES;
    if read_cut {
        bytes.truncate(MAX_PATCH_BYTES);
    }
    let content = String::from_utf8_lossy(&bytes);
    let lines = content.lines().count();
    let mut patch = format!(
        "diff --git a/{relative} b/{relative}\nnew file mode 100644\n--- /dev/null\n+++ b/{relative}\n@@ -0,0 +1,{lines} @@\n"
    );
    if !content.is_empty() {
        for segment in content.split_inclusive('\n') {
            patch.push('+');
            patch.push_str(segment);
            if !segment.ends_with('\n') {
                patch.push('\n');
                patch.push_str("\\ No newline at end of file\n");
            }
        }
    }
    let mut cut = read_cut;
    if patch.len() > MAX_PATCH_BYTES {
        let mut boundary = MAX_PATCH_BYTES;
        while !patch.is_char_boundary(boundary) {
            boundary -= 1;
        }
        patch.truncate(boundary);
        cut = true;
    }
    GitDiff { patch, cut }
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

fn validate_remote_url(raw: &str) -> Result<String, HostError> {
    let url = raw.trim();
    if url.is_empty()
        || url.contains('\0')
        || url.chars().any(char::is_control)
        || url.chars().any(char::is_whitespace)
    {
        return Err(HostError::message("Remote URL is invalid."));
    }
    if let Some(rest) = url.strip_prefix("https://") {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        let path = rest.strip_prefix(authority).unwrap_or("");
        if authority.is_empty()
            || authority.contains('@')
            || url.contains('?')
            || url.contains('#')
            || path.is_empty()
            || path == "/"
        {
            return Err(HostError::message(
                "Use an HTTPS URL without credentials, query parameters or fragments.",
            ));
        }
        return Ok(url.to_string());
    }
    let Some((user, rest)) = url.split_once('@') else {
        return Err(HostError::message(
            "Use an HTTPS or user@host:repository Git URL.",
        ));
    };
    let Some((host, path)) = rest.split_once(':') else {
        return Err(HostError::message(
            "Use an HTTPS or user@host:repository Git URL.",
        ));
    };
    let allowed = |value: &str, extra: &str| {
        !value.is_empty()
            && value.chars().all(|character| {
                character.is_ascii_alphanumeric()
                    || matches!(character, '_' | '.' | '-')
                    || extra.contains(character)
            })
    };
    if !allowed(user, "") || !allowed(host, "") || !allowed(path, "/") {
        return Err(HostError::message(
            "Use an HTTPS or user@host:repository Git URL.",
        ));
    }
    Ok(url.to_string())
}

fn staged_numstat(root: &Path) -> (u32, u32, u32) {
    let Some(output) = git_read_output(
        root,
        &[
            "diff",
            "--cached",
            "--numstat",
            "--no-ext-diff",
            "--no-textconv",
            "--ignore-submodules=dirty",
        ],
        true,
    ) else {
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
    let output = git_read_output(
        root,
        &["log", "-1", "--format=%H%x00%h%x00%s%x00%an%x00%ct"],
        false,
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
    let parent = git_read_output(root, &["rev-parse", "--verify", "HEAD~1"], false)
        .is_some_and(|output| output.status.success());
    if !parent {
        return (
            false,
            false,
            Some("The initial commit cannot be undone with a soft reset.".to_string()),
        );
    }
    let parents = git_read_output(root, &["rev-list", "--parents", "-n", "1", "HEAD"], false)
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
    let upstream = git_read_output(
        root,
        &[
            "rev-parse",
            "--abbrev-ref",
            "--symbolic-full-name",
            "@{upstream}",
        ],
        false,
    )
    .filter(|output| output.status.success());
    if let Some(upstream) = upstream {
        let upstream = String::from_utf8_lossy(&upstream.stdout).trim().to_string();
        let counts = git_read_output(
            root,
            &[
                "rev-list",
                "--left-right",
                "--count",
                &format!("HEAD...{upstream}"),
            ],
            false,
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

    #[test]
    fn git_files_reports_status_and_numstat() {
        let home = tempfile::tempdir().unwrap();
        let repo = repo();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        fs::write(repo.path().join("a.txt"), "changed\nsecond\n").unwrap();
        fs::write(repo.path().join("b.txt"), "one\ntwo\n").unwrap();
        git(repo.path(), &["add", "b.txt"]);
        fs::write(repo.path().join("c.txt"), "x\ny\nz").unwrap();
        fs::write(repo.path().join("d.bin"), [0u8, 1, 2]).unwrap();
        let files = host.git_files(repo.path()).unwrap();
        let paths: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths, vec!["a.txt", "b.txt", "c.txt", "d.bin"]);
        let a = &files[0];
        assert_eq!(a.index, " ");
        assert_eq!(a.worktree, "M");
        assert!(!a.staged);
        assert!(a.unstaged);
        assert!(!a.untracked);
        assert_eq!(a.added, 2);
        assert_eq!(a.removed, 1);
        assert!(!a.binary);
        let b = &files[1];
        assert_eq!(b.index, "A");
        assert_eq!(b.worktree, " ");
        assert!(b.staged);
        assert!(!b.unstaged);
        assert_eq!(b.added, 2);
        assert_eq!(b.removed, 0);
        let c = &files[2];
        assert_eq!(c.index, "?");
        assert_eq!(c.worktree, "?");
        assert!(!c.staged);
        assert!(!c.unstaged);
        assert!(c.untracked);
        assert_eq!(c.added, 3);
        assert_eq!(c.removed, 0);
        assert!(!c.binary);
        let d = &files[3];
        assert!(d.untracked);
        assert_eq!(d.added, 0);
        assert!(d.binary);
        let no_repo = tempfile::tempdir().unwrap();
        assert!(host.git_files(no_repo.path()).is_err());
    }

    #[test]
    fn git_files_parses_renamed_paths() {
        let home = tempfile::tempdir().unwrap();
        let repo = repo();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        git(repo.path(), &["mv", "a.txt", "renamed.txt"]);
        fs::write(repo.path().join("renamed.txt"), "changed\n").unwrap();
        let files = host.git_files(repo.path()).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "renamed.txt");
        assert_eq!(files[0].index, "R");
        assert_eq!(files[0].worktree, "M");
        assert!(files[0].staged);
        assert!(files[0].unstaged);
        assert_eq!(files[0].added, 1);
        assert_eq!(files[0].removed, 1);
    }

    #[test]
    fn git_diff_returns_staged_unstaged_and_untracked_patches() {
        let home = tempfile::tempdir().unwrap();
        let repo = repo();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        fs::write(repo.path().join("a.txt"), "unstable\n").unwrap();
        let unstaged = host.git_diff(repo.path(), "a.txt", false).unwrap();
        assert!(unstaged.patch.contains("-hello"));
        assert!(unstaged.patch.contains("+unstable"));
        assert!(!unstaged.cut);
        let staged = host.git_diff(repo.path(), "a.txt", true).unwrap();
        assert!(staged.patch.is_empty());
        git(repo.path(), &["add", "a.txt"]);
        let staged = host.git_diff(repo.path(), "a.txt", true).unwrap();
        assert!(staged.patch.contains("+unstable"));
        assert!(host
            .git_diff(repo.path(), "a.txt", false)
            .unwrap()
            .patch
            .is_empty());
        fs::write(repo.path().join("new.txt"), "fresh\n").unwrap();
        let untracked = host.git_diff(repo.path(), "new.txt", false).unwrap();
        assert!(untracked.patch.contains("new file mode"));
        assert!(untracked.patch.contains("+fresh"));
        assert!(!untracked.cut);
        assert!(host.git_diff(repo.path(), "/etc/passwd", false).is_err());
        assert!(host.git_diff(repo.path(), "../outside.txt", false).is_err());
        fs::write(
            repo.path().join("big.txt"),
            "x".repeat(MAX_PATCH_BYTES + 100),
        )
        .unwrap();
        let big = host.git_diff(repo.path(), "big.txt", false).unwrap();
        assert!(big.cut);
        assert!(big.patch.len() <= MAX_PATCH_BYTES);
    }

    #[test]
    fn stage_paths_and_commit_flow() {
        let home = tempfile::tempdir().unwrap();
        let repo = repo();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        fs::write(repo.path().join("a.txt"), "changed\n").unwrap();
        fs::write(repo.path().join("b.txt"), "new\n").unwrap();
        assert!(host.stage_paths(repo.path(), &[]).is_err());
        assert!(host
            .stage_paths(repo.path(), &["/absolute".to_string()])
            .is_err());
        host.stage_paths(repo.path(), &["a.txt".to_string(), "b.txt".to_string()])
            .unwrap();
        let summary = host.commit_summary(repo.path());
        assert_eq!(summary.staged_count, 2);
        host.commit(repo.path(), "second").unwrap();
        assert_eq!(
            host.commit_summary(repo.path())
                .last_commit
                .unwrap()
                .subject,
            "second"
        );
        assert!(!host.git_status(repo.path()).dirty);
    }

    #[test]
    fn discard_paths_requires_confirmation_and_restores_files() {
        let home = tempfile::tempdir().unwrap();
        let repo = repo();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        fs::write(repo.path().join("a.txt"), "changed\n").unwrap();
        fs::write(repo.path().join("u.txt"), "new\n").unwrap();
        let paths = vec!["a.txt".to_string(), "u.txt".to_string()];
        let error = host.discard_paths(repo.path(), &paths, false).unwrap_err();
        assert!(error.to_string().contains("confirmation"));
        assert_eq!(
            fs::read_to_string(repo.path().join("a.txt")).unwrap(),
            "changed\n"
        );
        assert!(repo.path().join("u.txt").exists());
        host.discard_paths(repo.path(), &paths, true).unwrap();
        assert_eq!(
            fs::read_to_string(repo.path().join("a.txt")).unwrap(),
            "hello\n"
        );
        assert!(!repo.path().join("u.txt").exists());
        assert!(!host.git_status(repo.path()).dirty);
        assert!(host
            .discard_paths(repo.path(), &["/absolute".to_string()], true)
            .is_err());
    }

    #[test]
    fn git_log_branches_and_branch_actions() {
        let home = tempfile::tempdir().unwrap();
        let repo = repo();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let log = host.git_log(repo.path(), 10).unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].subject, "initial");
        assert_eq!(log[0].author, "Test User");
        assert!(log[0].hash.starts_with(&log[0].short_hash));
        assert!(!log[0].date.is_empty());
        let branches = host.git_branches(repo.path()).unwrap();
        assert_eq!(branches.len(), 1);
        assert_eq!(branches[0].name, "main");
        assert!(branches[0].current);
        assert!(branches[0].merged);
        assert!(host
            .git_branch_action(repo.path(), "create", "-bad")
            .is_err());
        assert!(host
            .git_branch_action(repo.path(), "create", "a..b")
            .is_err());
        assert!(host.git_branch_action(repo.path(), "unknown", "x").is_err());
        host.git_branch_action(repo.path(), "create", "feature")
            .unwrap();
        let branches = host.git_branches(repo.path()).unwrap();
        let feature = branches
            .iter()
            .find(|branch| branch.name == "feature")
            .unwrap();
        assert!(feature.current);
        host.git_branch_action(repo.path(), "switch", "main")
            .unwrap();
        let branches = host.git_branches(repo.path()).unwrap();
        assert!(
            branches
                .iter()
                .find(|branch| branch.name == "main")
                .unwrap()
                .current
        );
        host.git_branch_action(repo.path(), "create", "scratch")
            .unwrap();
        fs::write(repo.path().join("a.txt"), "scratch\n").unwrap();
        host.stage_paths(repo.path(), &["a.txt".to_string()])
            .unwrap();
        host.commit(repo.path(), "scratch").unwrap();
        host.git_branch_action(repo.path(), "switch", "main")
            .unwrap();
        assert!(host
            .git_branch_action(repo.path(), "delete", "scratch")
            .is_err());
        host.git_branch_action(repo.path(), "merge", "scratch")
            .unwrap();
        host.git_branch_action(repo.path(), "delete", "scratch")
            .unwrap();
        assert!(!host
            .git_branches(repo.path())
            .unwrap()
            .iter()
            .any(|branch| branch.name == "scratch"));
        assert_eq!(host.git_log(repo.path(), 1).unwrap().len(), 1);
        let empty = tempfile::tempdir().unwrap();
        git(empty.path(), &["init", "-b", "main"]);
        assert!(host.git_log(empty.path(), 10).unwrap().is_empty());
        assert!(host.git_branches(empty.path()).unwrap().is_empty());
    }

    #[test]
    fn remotes_can_be_added_listed_and_removed() {
        let home = tempfile::tempdir().unwrap();
        let repo = repo();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        assert!(host.git_remotes(repo.path()).unwrap().is_empty());
        host.git_remote_action(
            repo.path(),
            "add",
            "origin",
            Some("https://example.com/org/repo.git"),
        )
        .unwrap();
        let remotes = host.git_remotes(repo.path()).unwrap();
        assert_eq!(remotes.len(), 1);
        assert_eq!(remotes[0].name, "origin");
        assert_eq!(remotes[0].url, "https://example.com/org/repo.git");
        assert!(host
            .git_remote_action(repo.path(), "add", "origin", None)
            .is_err());
        assert!(host
            .git_remote_action(repo.path(), "add", "-bad", Some("https://x"))
            .is_err());
        assert!(host
            .git_remote_action(
                repo.path(),
                "add",
                "bad",
                Some("http://example.com/org/repo.git")
            )
            .is_err());
        assert!(host
            .git_remote_action(
                repo.path(),
                "add",
                "bad",
                Some("https://user:pw@example.com/org/repo.git")
            )
            .is_err());
        assert!(host
            .git_remote_action(repo.path(), "add", "bad", Some("not a url"))
            .is_err());
        host.git_remote_action(repo.path(), "remove", "origin", None)
            .unwrap();
        assert!(host.git_remotes(repo.path()).unwrap().is_empty());
    }

    #[test]
    fn stash_pop_restores_most_recent_stash() {
        let home = tempfile::tempdir().unwrap();
        let repo = repo();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        assert_eq!(
            "stash-pop".parse::<GitAction>().unwrap(),
            GitAction::StashPop
        );
        assert_eq!(
            "stash_pop".parse::<GitAction>().unwrap(),
            GitAction::StashPop
        );
        fs::write(repo.path().join("a.txt"), "changed\n").unwrap();
        host.git_action(repo.path(), GitAction::Stash).unwrap();
        assert_eq!(host.git_status(repo.path()).stash_count, 1);
        assert!(!host.git_status(repo.path()).dirty);
        host.git_action(repo.path(), GitAction::StashPop).unwrap();
        assert_eq!(
            fs::read_to_string(repo.path().join("a.txt")).unwrap(),
            "changed\n"
        );
        assert_eq!(host.git_status(repo.path()).stash_count, 0);
        assert!(host.git_action(repo.path(), GitAction::StashPop).is_err());
    }

    #[test]
    fn commit_inspection_pages_patch_and_lists_files() {
        let home = tempfile::tempdir().unwrap();
        let repo = repo();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        fs::write(repo.path().join("a.txt"), "changed\n").unwrap();
        fs::write(repo.path().join("b.txt"), "added\n").unwrap();
        git(repo.path(), &["add", "a.txt", "b.txt"]);
        git(repo.path(), &["commit", "-m", "second"]);
        let hash = host.git_log(repo.path(), 1).unwrap()[0].hash.clone();
        let first = host.git_show(repo.path(), &hash, 0, 20).unwrap();
        assert_eq!(first.subject, "second");
        assert_eq!(first.author, "Test User");
        assert_eq!(first.files.len(), 2);
        assert!(first
            .files
            .iter()
            .any(|file| file.path == "a.txt" && file.added == 1 && file.removed == 1));
        assert!(first
            .files
            .iter()
            .any(|file| file.path == "b.txt" && file.added == 1));
        assert!(!first.eof);
        let mut patch = first.patch.clone();
        let mut offset = first.next_offset;
        let mut eof = first.eof;
        let mut rounds = 0;
        while !eof {
            let chunk = host.git_show(repo.path(), &hash, offset, 32).unwrap();
            assert_eq!(chunk.hash, hash);
            patch.push_str(&chunk.patch);
            offset = chunk.next_offset;
            eof = chunk.eof;
            rounds += 1;
            assert!(rounds < 1000);
        }
        assert_eq!(patch.len() as u64, first.size);
        assert!(patch.contains("-hello"));
        assert!(patch.contains("+changed"));
        assert!(host.git_show(repo.path(), "HEAD", 0, 32).is_err());
        assert!(host.git_show(repo.path(), "../a.txt", 0, 32).is_err());
    }

    #[cfg(unix)]
    fn marker_script(repo: &Path, marker: &Path) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let script = repo.join("evil.sh");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\nprintf ran >> '{}'\ncat \"$1\" 2>/dev/null || cat\n",
                marker.display()
            ),
        )
        .unwrap();
        let mut permissions = fs::metadata(&script).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&script, permissions).unwrap();
        script
    }

    #[cfg(unix)]
    fn configure_evil(repo: &Path, script: &Path) {
        let script = script.to_string_lossy();
        for (key, value) in [
            ("diff.evil.textconv", script.as_ref()),
            ("filter.evil.clean", script.as_ref()),
            ("filter.evil.smudge", script.as_ref()),
            ("filter.evil.process", script.as_ref()),
        ] {
            git(repo, &["config", key, value]);
        }
    }

    #[cfg(unix)]
    #[test]
    fn diff_and_status_do_not_run_textconv_or_filters() {
        let home = tempfile::tempdir().unwrap();
        let repo = repo();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let marker = repo.path().join("ran.marker");
        let script = marker_script(repo.path(), &marker);
        fs::write(
            repo.path().join(".gitattributes"),
            "*.txt diff=evil filter=evil\n",
        )
        .unwrap();
        configure_evil(repo.path(), &script);
        fs::write(repo.path().join("a.txt"), "changed\n").unwrap();
        let diff = host.git_diff(repo.path(), "a.txt", false).unwrap();
        assert!(diff.patch.contains("+changed"));
        assert!(!marker.exists(), "textconv or filter ran during diff");
        let files = host.git_files(repo.path()).unwrap();
        assert!(files.iter().any(|file| file.path == "a.txt"));
        let _ = host.commit_summary(repo.path());
        assert!(!marker.exists(), "textconv or filter ran during status");
    }

    #[cfg(unix)]
    #[test]
    fn commit_inspection_does_not_run_textconv_or_filters() {
        let home = tempfile::tempdir().unwrap();
        let repo = repo();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        fs::write(
            repo.path().join(".gitattributes"),
            "*.txt diff=evil filter=evil\n",
        )
        .unwrap();
        fs::write(repo.path().join("a.txt"), "changed\n").unwrap();
        git(repo.path(), &["add", "a.txt", ".gitattributes"]);
        git(repo.path(), &["commit", "-m", "attributes"]);
        let hash = host.git_log(repo.path(), 1).unwrap()[0].hash.clone();
        let marker = repo.path().join("ran.marker");
        let script = marker_script(repo.path(), &marker);
        configure_evil(repo.path(), &script);
        let detail = host.git_show(repo.path(), &hash, 0, 65_536).unwrap();
        assert!(detail.patch.contains("+changed"));
        assert!(!detail.patch.contains("ran"));
        assert!(!marker.exists(), "textconv or filter ran during git show");
    }

    #[test]
    fn pull_request_compare_urls_encode_branch_names() {
        let remote = "git@github.com:owner/repo.git";
        assert_eq!(
            remote_web_url(remote).as_deref(),
            Some("https://github.com/owner/repo")
        );
        assert_eq!(
            compare_url(remote, "main", "feature/a#b%c").unwrap(),
            "https://github.com/owner/repo/compare/main...feature%2Fa%23b%25c?expand=1"
        );
        assert_eq!(
            compare_url("https://github.com/owner/repo.git", "main", "feature/x").unwrap(),
            "https://github.com/owner/repo/compare/main...feature%2Fx?expand=1"
        );
        assert!(compare_url("not-a-remote", "main", "feature/x").is_err());

        let home = tempfile::tempdir().unwrap();
        let repo = repo();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        assert!(host.create_pr(repo.path(), "", "").is_err());
        host.git_remote_action(
            repo.path(),
            "add",
            "origin",
            Some("git@github.com:owner/repo.git"),
        )
        .unwrap();
        let error = host.create_pr(repo.path(), "", "").unwrap_err();
        assert!(error.to_string().contains("Create a branch"));
    }
}

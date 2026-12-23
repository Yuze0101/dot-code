use dot_code_core::event::{ChangeStatus, Event, FileChange};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::SystemTime;

const MAX_DIFF_BYTES: u64 = 8 * 1024 * 1024;
const MAX_PRIVATE_FILE_BYTES: u64 = 1024 * 1024;
const MAX_PRIVATE_FILES: usize = 4000;
const PRIVATE_SKIP_DIRS: [&str; 9] = [
    ".git",
    "node_modules",
    ".venv",
    "venv",
    "__pycache__",
    ".next",
    ".turbo",
    "target",
    "dist",
];

#[derive(Clone, Debug)]
enum Source {
    Blob(String),
    Stored,
}

#[derive(Clone, Debug)]
struct Entry {
    len: u64,
    modified: SystemTime,
    source: Source,
}

pub struct ChangeTracker {
    root: PathBuf,
    cwd: PathBuf,
    dir: PathBuf,
    store: PathBuf,
    scratch: PathBuf,
    excluded: Option<String>,
    entries: HashMap<String, Entry>,
    step: u32,
    private: bool,
}

impl ChangeTracker {
    pub fn start(cwd: &Path, session_dir: &Path, home: &Path) -> Option<Self> {
        let cwd = fs::canonicalize(cwd).ok()?;
        let repository = repository_root(&cwd);
        let private = repository.is_none();
        if private && fs::canonicalize(home).ok().as_deref() == Some(cwd.as_path()) {
            return None;
        }
        let root = repository.unwrap_or_else(|| cwd.clone());
        let dir = session_dir.join("changes");
        let store = dir.join("base");
        let scratch = dir.join("tmp");
        fs::remove_dir_all(&store).ok();
        fs::remove_dir_all(&scratch).ok();
        fs::create_dir_all(&store).ok()?;
        let excluded = fs::canonicalize(home)
            .ok()
            .and_then(|home| home.strip_prefix(&root).ok().map(Path::to_path_buf))
            .map(|relative| relative.to_string_lossy().into_owned())
            .filter(|relative| !relative.is_empty());
        let mut tracker = ChangeTracker {
            root,
            cwd,
            step: next_step(&dir),
            dir,
            store,
            scratch,
            excluded,
            entries: HashMap::new(),
            private,
        };
        let paths = tracker.current_paths()?;
        let blobs = if tracker.private {
            HashMap::new()
        } else {
            index_blobs(&tracker.root)
        };
        let dirty = if tracker.private {
            HashSet::new()
        } else {
            dirty_paths(&tracker.root)
        };
        for path in paths {
            let current = tracker.root.join(&path);
            let Some((len, modified)) = stat(&current) else {
                continue;
            };
            let source = match blobs.get(&path) {
                Some(oid) if !dirty.contains(&path) => Source::Blob(oid.clone()),
                _ => {
                    if size(&current) > MAX_DIFF_BYTES
                        || copy(&current, &tracker.store.join(&path)).is_err()
                    {
                        continue;
                    }
                    Source::Stored
                }
            };
            tracker.entries.insert(
                path,
                Entry {
                    len,
                    modified,
                    source,
                },
            );
        }
        Some(tracker)
    }

    fn current_paths(&self) -> Option<Vec<String>> {
        if self.private {
            private_paths(&self.root, self.excluded.as_deref())
        } else {
            list_paths(&self.root, self.excluded.as_deref())
        }
    }

    pub fn observe(&mut self, session_id: &str, call_id: &str) -> Option<Event> {
        let paths = self.current_paths()?;
        let mut entries = HashMap::with_capacity(paths.len());
        let mut files = Vec::new();
        let mut patch = Vec::new();
        for path in paths {
            let current = self.root.join(&path);
            let Some((len, modified)) = stat(&current) else {
                if let Some(entry) = self.entries.remove(&path) {
                    self.record(&path, Some(&entry.source), None, &mut files, &mut patch);
                    fs::remove_file(self.store.join(&path)).ok();
                }
                continue;
            };
            match self.entries.remove(&path) {
                Some(entry) if entry.len == len && entry.modified == modified => {
                    entries.insert(path, entry);
                }
                old => {
                    self.record(
                        &path,
                        old.as_ref().map(|entry| &entry.source),
                        Some(&current),
                        &mut files,
                        &mut patch,
                    );
                    if size(&current) <= MAX_DIFF_BYTES {
                        copy(&current, &self.store.join(&path)).ok();
                    }
                    entries.insert(
                        path,
                        Entry {
                            len,
                            modified,
                            source: Source::Stored,
                        },
                    );
                }
            }
        }
        for (path, entry) in std::mem::take(&mut self.entries) {
            if stat(&self.root.join(&path)).is_none() {
                self.record(&path, Some(&entry.source), None, &mut files, &mut patch);
            }
            fs::remove_file(self.store.join(&path)).ok();
        }
        self.entries = entries;
        fs::remove_dir_all(&self.scratch).ok();
        if files.is_empty() {
            return None;
        }
        self.step += 1;
        let patch_path = patch_file(&self.dir, self.step);
        fs::write(&patch_path, patch).ok()?;
        Some(Event::Changes {
            session_id: session_id.to_string(),
            step: self.step,
            call_id: call_id.to_string(),
            patch_path: patch_path.display().to_string(),
            files,
        })
    }

    fn record(
        &self,
        path: &str,
        source: Option<&Source>,
        current: Option<&Path>,
        files: &mut Vec<FileChange>,
        patch: &mut Vec<u8>,
    ) {
        let Some((status, text)) = self.diff(path, source, current) else {
            return;
        };
        files.push(FileChange {
            path: self.display_path(path),
            status,
            added: count_patch_lines(&text, b'+'),
            removed: count_patch_lines(&text, b'-'),
            binary: text
                .split(|byte| *byte == b'\n')
                .any(|line| line.starts_with(b"Binary files ")),
        });
        patch.extend_from_slice(&text);
    }

    fn diff(
        &self,
        path: &str,
        source: Option<&Source>,
        current: Option<&Path>,
    ) -> Option<(ChangeStatus, Vec<u8>)> {
        let status = match (source, current) {
            (None, Some(_)) => ChangeStatus::Added,
            (Some(_), Some(_)) => ChangeStatus::Modified,
            (Some(_), None) => ChangeStatus::Deleted,
            (None, None) => return None,
        };
        fs::remove_dir_all(&self.scratch).ok();
        let old = self.scratch.join("a").join(path);
        let new = self.scratch.join("b").join(path);
        let mut oversized = false;
        match source {
            Some(Source::Stored) => {
                let stored = self.store.join(path);
                oversized = size(&stored) > MAX_DIFF_BYTES;
                if !oversized {
                    copy(&stored, &old).ok()?;
                }
            }
            Some(Source::Blob(oid)) => {
                let bytes = git(&self.root, &["cat-file", "blob", oid])?;
                oversized = bytes.len() as u64 > MAX_DIFF_BYTES;
                if !oversized {
                    write(&old, &bytes).ok()?;
                }
            }
            None => {}
        }
        if let Some(current) = current {
            oversized |= size(current) > MAX_DIFF_BYTES;
            if !oversized {
                copy(current, &new).ok()?;
            }
        }
        let mut text = format!(
            "diff --git {} {}\n",
            quoted_path(path, "a/"),
            quoted_path(path, "b/")
        )
        .into_bytes();
        if oversized {
            text.extend_from_slice(
                format!("Binary files a/{path} and b/{path} differ\n").as_bytes(),
            );
            return Some((status, text));
        }
        let old = if old.exists() {
            format!("a/{path}")
        } else {
            "/dev/null".to_string()
        };
        let new = if new.exists() {
            format!("b/{path}")
        } else {
            "/dev/null".to_string()
        };
        let output = git_output(
            &self.scratch,
            &["diff", "--no-index", "--no-prefix", "--", &old, &new],
        )?;
        match output.status.code() {
            Some(0) => return None,
            Some(1) if output.stdout.starts_with(b"diff --git ") => {}
            _ => return None,
        }
        let body = &output.stdout[output.stdout.iter().position(|byte| *byte == b'\n')? + 1..];
        text.extend_from_slice(body);
        Some((status, text))
    }

    fn display_path(&self, path: &str) -> String {
        let full = self.root.join(path);
        full.strip_prefix(&self.cwd)
            .map(Path::to_path_buf)
            .unwrap_or_else(|_| relative_from(&self.cwd, &full))
            .to_string_lossy()
            .into_owned()
    }
}

pub fn patch_file(dir: &Path, step: u32) -> PathBuf {
    dir.join(format!("{step:04}.patch"))
}

pub fn apply_root(cwd: &Path) -> Option<PathBuf> {
    if let Some(root) = repository_root(cwd) {
        return Some(root);
    }
    let canonical = fs::canonicalize(cwd).ok()?;
    canonical.is_dir().then_some(canonical)
}

pub fn repository_root(cwd: &Path) -> Option<PathBuf> {
    let output = git(cwd, &["rev-parse", "--show-toplevel"])?;
    let root = PathBuf::from(String::from_utf8(output).ok()?.trim());
    fs::canonicalize(root).ok()
}

pub fn current_branch(cwd: &Path) -> Option<String> {
    let output = git(cwd, &["symbolic-ref", "--quiet", "--short", "HEAD"])?;
    let branch = String::from_utf8(output).ok()?.trim().to_string();
    (!branch.is_empty()).then_some(branch)
}

pub fn apply_check(root: &Path, patch: &Path, reverse: bool) -> bool {
    let mut command = Command::new("git");
    command
        .arg("--no-optional-locks")
        .args(["-c", "core.fileMode=false"])
        .arg("-C")
        .arg(root)
        .arg("apply");
    if reverse {
        command.arg("--reverse");
    }
    command
        .arg("--check")
        .arg(patch)
        .output()
        .is_ok_and(|output| output.status.success())
}

pub fn apply_reverse(root: &Path, patch: &Path) -> Result<(), String> {
    let patch = patch.to_str().ok_or("patch path is not valid UTF-8")?;
    for args in [
        &["apply", "--reverse", "--check", patch][..],
        &["apply", "--reverse", patch][..],
    ] {
        let output = git_output(root, args).ok_or("failed to run git")?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(stderr
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("git apply failed")
                .to_string());
        }
    }
    Ok(())
}

fn git(dir: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let output = git_output(dir, args)?;
    output.status.success().then_some(output.stdout)
}

fn git_output(dir: &Path, args: &[&str]) -> Option<Output> {
    Command::new("git")
        .arg("--no-optional-locks")
        .args(["-c", "core.fileMode=false", "-c", "core.quotePath=false"])
        .arg("-C")
        .arg(dir)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .ok()
}

fn private_paths(root: &Path, excluded: Option<&str>) -> Option<Vec<String>> {
    fn visit(root: &Path, dir: &Path, excluded: Option<&str>, out: &mut Vec<String>) -> bool {
        let Ok(entries) = fs::read_dir(dir) else {
            return true;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if excluded.is_some_and(|prefix| name == prefix) {
                continue;
            }
            let path = entry.path();
            let Ok(relative) = path.strip_prefix(root) else {
                continue;
            };
            let text = relative.to_string_lossy().replace('\\', "/");
            if excluded
                .is_some_and(|prefix| text == prefix || text.starts_with(&format!("{prefix}/")))
            {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                if PRIVATE_SKIP_DIRS.contains(&name.as_str()) {
                    continue;
                }
                if !visit(root, &path, excluded, out) {
                    return false;
                }
                continue;
            }
            if !meta.is_file() || meta.len() > MAX_PRIVATE_FILE_BYTES || !trackable(&text) {
                continue;
            }
            if out.len() >= MAX_PRIVATE_FILES {
                return false;
            }
            out.push(text);
        }
        true
    }
    let mut out = Vec::new();
    if !visit(root, root, excluded, &mut out) {
        return None;
    }
    Some(out)
}

fn list_paths(root: &Path, excluded: Option<&str>) -> Option<Vec<String>> {
    let output = git(
        root,
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
    )?;
    Some(
        output
            .split(|byte| *byte == 0)
            .filter_map(|field| std::str::from_utf8(field).ok())
            .filter(|path| trackable(path))
            .filter(|path| excluded.is_none_or(|prefix| !path.starts_with(&format!("{prefix}/"))))
            .map(str::to_string)
            .collect(),
    )
}

fn index_blobs(root: &Path) -> HashMap<String, String> {
    let mut blobs = HashMap::new();
    let Some(output) = git(root, &["ls-files", "-s", "-z"]) else {
        return blobs;
    };
    for record in output
        .split(|byte| *byte == 0)
        .filter_map(|field| std::str::from_utf8(field).ok())
    {
        let Some((meta, path)) = record.split_once('\t') else {
            continue;
        };
        let mut fields = meta.split(' ');
        let (Some(mode), Some(oid), Some(stage)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if mode != "160000" && stage == "0" {
            blobs.insert(path.to_string(), oid.to_string());
        }
    }
    blobs
}

fn dirty_paths(root: &Path) -> HashSet<String> {
    let mut dirty = HashSet::new();
    let Some(output) = git(
        root,
        &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
    ) else {
        return dirty;
    };
    for field in output
        .split(|byte| *byte == 0)
        .filter_map(|field| std::str::from_utf8(field).ok())
        .filter(|field| !field.is_empty())
    {
        if field.len() > 3 && field.as_bytes()[2] == b' ' {
            dirty.insert(field[3..].to_string());
        } else {
            dirty.insert(field.to_string());
        }
    }
    dirty
}

fn next_step(dir: &Path) -> u32 {
    fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            entry
                .file_name()
                .to_str()?
                .strip_suffix(".patch")?
                .parse::<u32>()
                .ok()
        })
        .max()
        .unwrap_or(0)
}

fn trackable(path: &str) -> bool {
    !path.bytes().any(|byte| byte < 0x20 || byte == 0x7f)
}

fn quoted_path(path: &str, prefix: &str) -> String {
    if path.bytes().any(|byte| matches!(byte, b' ' | b'"' | b'\\')) {
        format!(
            "\"{prefix}{}\"",
            path.replace('\\', "\\\\").replace('"', "\\\"")
        )
    } else {
        format!("{prefix}{path}")
    }
}

pub fn count_patch_lines(text: &[u8], sign: u8) -> u32 {
    let mut in_hunk = false;
    let mut count = 0;
    for line in text.split(|byte| *byte == b'\n') {
        if line.starts_with(b"@@") {
            in_hunk = true;
        } else if in_hunk && line.first() == Some(&sign) {
            count += 1;
        }
    }
    count
}

fn relative_from(base: &Path, target: &Path) -> PathBuf {
    let base: Vec<Component> = base.components().collect();
    let target: Vec<Component> = target.components().collect();
    let common = base
        .iter()
        .zip(&target)
        .take_while(|(left, right)| left == right)
        .count();
    let mut relative = PathBuf::new();
    for _ in common..base.len() {
        relative.push("..");
    }
    for component in &target[common..] {
        relative.push(component.as_os_str());
    }
    relative
}

fn stat(path: &Path) -> Option<(u64, SystemTime)> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() {
        return None;
    }
    Some((metadata.len(), metadata.modified().ok()?))
}

fn size(path: &Path) -> u64 {
    fs::symlink_metadata(path)
        .map(|metadata| metadata.len())
        .unwrap_or(0)
}

fn copy(source: &Path, target: &Path) -> std::io::Result<()> {
    write(target, &fs::read(source)?)
}

fn write(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(target, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hunk_lines_are_counted_without_file_headers() {
        let text = b"diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n-old\n+new\n same\n";
        assert_eq!(count_patch_lines(text, b'+'), 1);
        assert_eq!(count_patch_lines(text, b'-'), 1);
    }

    #[test]
    fn paths_outside_the_working_directory_keep_their_parents() {
        assert_eq!(
            relative_from(Path::new("/repo/app"), Path::new("/repo/lib/x.rs")),
            PathBuf::from("../lib/x.rs")
        );
        assert_eq!(
            relative_from(Path::new("/repo"), Path::new("/repo/src/x.rs")),
            PathBuf::from("src/x.rs")
        );
    }

    #[test]
    fn paths_needing_quotes_are_quoted() {
        assert_eq!(quoted_path("src/main.rs", "a/"), "a/src/main.rs");
        assert_eq!(quoted_path("new file.txt", "b/"), "\"b/new file.txt\"");
    }
}

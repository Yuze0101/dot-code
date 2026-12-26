//! Small shared utilities: hashing, paths, workspace metadata snapshots and
//! bounded text helpers.
use crate::peering::model::{FileStamp, PathChange};
use anyhow::Result;
use sha2::{Digest as _, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const MAX_SNAPSHOT_FILES: usize = 2000;
const MAX_HASH_BYTES: u64 = 256 * 1024;
const IGNORED_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    "target",
    "node_modules",
    ".venv",
    "venv",
    "dist",
    "build",
    ".next",
    ".turbo",
    ".idea",
    ".vscode",
];

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

pub fn workspace_hash(workspace: &Path) -> String {
    let canonical = fs::canonicalize(workspace).unwrap_or_else(|_| workspace.to_path_buf());
    let mut hasher = Sha256::new();
    hasher.update(canonical.to_string_lossy().as_bytes());
    let digest = hasher.finalize();
    digest
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn peers_root(home: &Path, workspace: &Path) -> PathBuf {
    home.join("peers").join(workspace_hash(workspace))
}

pub(crate) fn normalize_path(path: &str) -> Option<String> {
    let path = path.trim().replace('\\', "/");
    if path.is_empty() || path.starts_with('/') || path.contains('\0') {
        return None;
    }
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return Some(".".to_string());
    }
    let mut parts = Vec::new();
    for component in Path::new(trimmed).components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if parts.is_empty() {
        Some(".".to_string())
    } else {
        Some(parts.join("/"))
    }
}

pub(crate) fn paths_overlap(a: &str, b: &str) -> bool {
    a == "."
        || b == "."
        || a == b
        || a.starts_with(&format!("{b}/"))
        || b.starts_with(&format!("{a}/"))
}

pub(crate) fn short_id(session_id: &str) -> String {
    session_id.chars().take(8).collect()
}

pub(crate) fn file_stamp(path: &Path) -> Option<FileStamp> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() {
        return None;
    }
    let modified = metadata.modified().ok()?;
    let mtime_ns = modified
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    Some(FileStamp {
        mtime_ns,
        len: metadata.len(),
    })
}

fn walk_files(
    root: &Path,
    prefix: &str,
    out: &mut BTreeMap<String, FileStamp>,
    budget: &mut usize,
) -> bool {
    let Ok(entries) = fs::read_dir(root) else {
        return true;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = entry.file_name().to_str().map(ToString::to_string) else {
            continue;
        };
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        if metadata.file_type().is_symlink() {
            continue;
        }
        if metadata.is_dir() {
            if IGNORED_DIRS.contains(&name.as_str()) {
                continue;
            }
            let next = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            if !walk_files(&path, &next, out, budget) {
                return false;
            }
        } else if metadata.is_file() {
            if *budget == 0 {
                return false;
            }
            *budget -= 1;
            let relative = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            let mtime_ns = metadata
                .modified()
                .ok()
                .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
                .map(|duration| duration.as_nanos())
                .unwrap_or(0);
            out.insert(
                relative,
                FileStamp {
                    mtime_ns,
                    len: metadata.len(),
                },
            );
        }
    }
    true
}

/// Capture bounded metadata for workspace files. Returns `None` when the
/// workspace exceeds the small-repo budget; callers then fall back to declared
/// paths only (external-change detection is best effort in large workspaces).
pub fn snapshot_workspace(workspace: &Path) -> Option<BTreeMap<String, FileStamp>> {
    let mut out = BTreeMap::new();
    let mut budget = MAX_SNAPSHOT_FILES;
    if walk_files(workspace, "", &mut out, &mut budget) {
        Some(out)
    } else {
        None
    }
}

/// Compare two snapshots and return changed relative paths with status.
pub fn diff_snapshots(
    before: &BTreeMap<String, FileStamp>,
    after: &BTreeMap<String, FileStamp>,
) -> Vec<PathChange> {
    let mut changes = Vec::new();
    let mut keys: BTreeSet<&String> = before.keys().collect();
    keys.extend(after.keys());
    for key in keys {
        match (before.get(key), after.get(key)) {
            (None, Some(_)) => changes.push(PathChange {
                path: key.clone(),
                status: "added".to_string(),
                hash: None,
            }),
            (Some(_), None) => changes.push(PathChange {
                path: key.clone(),
                status: "deleted".to_string(),
                hash: None,
            }),
            (Some(a), Some(b)) if a != b => changes.push(PathChange {
                path: key.clone(),
                status: "modified".to_string(),
                hash: None,
            }),
            _ => {}
        }
    }
    changes
}

pub fn hash_file(path: &Path) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 8192];
    let mut total = 0u64;
    loop {
        let count = file.read(&mut buffer).ok()?;
        if count == 0 {
            break;
        }
        total += count as u64;
        if total > MAX_HASH_BYTES {
            return None;
        }
        hasher.update(&buffer[..count]);
    }
    let digest = hasher.finalize();
    Some(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let mut out: String = text.chars().take(max_chars).collect();
        out.push_str("\n[truncated]");
        out
    }
}

pub fn truncate_bytes(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n[truncated]", &text[..end])
}

pub(crate) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn truncate_line(text: &str, max_chars: usize) -> String {
    let line = one_line(text);
    if line.chars().count() <= max_chars {
        line
    } else {
        let mut out: String = line.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("tmp-{}", Uuid::new_v4().simple()));
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all().ok();
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

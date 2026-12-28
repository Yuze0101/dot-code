//! Edited-file summaries for the agent and frontends: declared-edit diffs, fallback
//! parsing of unified diff output, and per-session sidecar persistence.
use crate::core::session::write_atomic;
use crate::peering::DeclaredEdit;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// One edited file with status, line counts and a bounded unified diff.
pub type FileEdit = DeclaredEdit;

const MAX_STORED_DIFF_BYTES: usize = 1024 * 1024;

struct Builder {
    path: String,
    old_null: bool,
    new_null: bool,
    added: usize,
    removed: usize,
    diff: String,
    touched: bool,
    in_hunk: bool,
    git_header: bool,
    saw_hunk: bool,
    binary: bool,
}

impl Builder {
    fn new(path: String) -> Self {
        Self {
            path,
            old_null: false,
            new_null: false,
            added: 0,
            removed: 0,
            diff: String::new(),
            touched: false,
            in_hunk: false,
            git_header: false,
            saw_hunk: false,
            binary: false,
        }
    }

    fn push_line(&mut self, line: &str) {
        if !self.diff.is_empty() {
            self.diff.push('\n');
        }
        self.diff.push_str(line);
    }

    fn finish(self) -> Option<FileEdit> {
        if self.path.trim().is_empty() {
            return None;
        }
        let status = if self.old_null && !self.new_null {
            "added"
        } else if !self.old_null && self.new_null {
            "deleted"
        } else {
            "modified"
        };
        // Only accept genuine diff blocks: a hunk header proves the lines came
        // from a unified diff instead of prose that happens to contain
        // `---`-prefixed separators or `-` bullets. Git binary diffs have no
        // hunk but carry a `diff --git` header and a `Binary files` marker.
        let real = (self.saw_hunk && (self.added > 0 || self.removed > 0 || self.binary))
            || (self.git_header && self.binary);
        if !real {
            return None;
        }
        if self.added == 0 && self.removed == 0 && !self.touched && self.diff.trim().is_empty() {
            return None;
        }
        Some(FileEdit {
            path: self.path,
            status: status.to_string(),
            added: self.added,
            removed: self.removed,
            diff: truncate_diff(&self.diff),
        })
    }
}

fn truncate_diff(diff: &str) -> String {
    if diff.len() <= MAX_STORED_DIFF_BYTES {
        return diff.to_string();
    }
    let mut end = MAX_STORED_DIFF_BYTES;
    while end > 0 && !diff.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n[truncated]", &diff[..end])
}

fn parse_path(rest: &str, strip_prefix: &str) -> Option<String> {
    let value = rest.split('\t').next().unwrap_or(rest).trim();
    let value = value.trim_matches('"');
    if value == "/dev/null" {
        return None;
    }
    let path = value.strip_prefix(strip_prefix).unwrap_or(value);
    (!path.is_empty()).then(|| path.to_string())
}

fn git_diff_path(line: &str) -> Option<String> {
    let rest = line.strip_prefix("diff --git ")?;
    let mut tokens = rest.split_whitespace();
    let _old = tokens.next()?;
    let new = tokens.next_back()?;
    let path = new.strip_prefix("b/").unwrap_or(new);
    (!path.is_empty()).then(|| path.to_string())
}

/// Fallback parser for unified/git diff output of cells that edited files
/// without declaring `editing` paths (for example a shell `git diff`).
pub fn parse_diff_edits(output: &str) -> Vec<FileEdit> {
    let mut builders: Vec<Builder> = Vec::new();
    let mut current: Option<usize> = None;
    let start = |builders: &mut Vec<Builder>, path: String| -> usize {
        if let Some(index) = builders
            .iter()
            .position(|builder| builder.path == path && !builder.touched)
        {
            return index;
        }
        builders.push(Builder::new(path));
        builders.len() - 1
    };
    for raw in output.lines() {
        let line = raw.trim_end_matches('\r');
        if line.starts_with("diff --git ") {
            if let Some(path) = git_diff_path(line) {
                let index = start(&mut builders, path);
                builders[index].git_header = true;
                current = Some(index);
            }
            continue;
        }
        let in_hunk = current.is_some_and(|index| builders[index].in_hunk);
        if !in_hunk && let Some(rest) = line.strip_prefix("--- ") {
            if rest.trim() == "/dev/null" {
                if current.is_none() {
                    current = Some(start(&mut builders, String::new()));
                }
                if let Some(index) = current {
                    builders[index].old_null = true;
                }
            } else if let Some(path) = parse_path(rest, "a/") {
                if current.is_none() {
                    current = Some(start(&mut builders, path));
                }
            }
            continue;
        }
        if !in_hunk && let Some(rest) = line.strip_prefix("+++ ") {
            if rest.trim() == "/dev/null" {
                if current.is_none() {
                    current = Some(start(&mut builders, String::new()));
                }
                if let Some(index) = current {
                    builders[index].new_null = true;
                }
            } else if let Some(path) = parse_path(rest, "b/") {
                match current {
                    Some(index) => {
                        let builder = &mut builders[index];
                        if builder.path.is_empty() || builder.old_null {
                            builder.path = path;
                        }
                    }
                    None => current = Some(start(&mut builders, path)),
                }
            }
            continue;
        }
        let Some(index) = current else {
            continue;
        };
        let builder = &mut builders[index];
        if line.starts_with("index ")
            || line.starts_with("old mode ")
            || line.starts_with("new mode ")
            || line.starts_with("similarity index ")
            || line.starts_with("dissimilarity index ")
            || line.starts_with("rename from ")
            || line.starts_with("rename to ")
            || line.starts_with("new file mode ")
            || line.starts_with("deleted file mode ")
        {
            continue;
        }
        if line.starts_with("Binary files ") {
            builder.binary = true;
            builder.touched = true;
            builder.push_line(line);
            continue;
        }
        if line.starts_with("@@") {
            builder.in_hunk = true;
            builder.saw_hunk = true;
            builder.touched = true;
            builder.push_line(line);
            continue;
        }
        if !builder.in_hunk {
            continue;
        }
        if line.starts_with('+') {
            builder.added += 1;
            builder.touched = true;
        } else if line.starts_with('-') {
            builder.removed += 1;
            builder.touched = true;
        } else if line.starts_with(' ') {
            builder.touched = true;
        } else if line.starts_with('\\') {
            // "\ No newline at end of file": keep in diff, no stats change.
        } else {
            continue;
        }
        builder.push_line(line);
    }
    let parsed: Vec<FileEdit> = builders.into_iter().filter_map(Builder::finish).collect();
    merge_file_edits(parsed.iter())
}

/// Merge edits by path, summing line counts and keeping the latest non-empty
/// diff. Preserves first-seen file order.
pub fn merge_file_edits<'a>(edits: impl IntoIterator<Item = &'a FileEdit>) -> Vec<FileEdit> {
    let mut merged: Vec<FileEdit> = Vec::new();
    let mut index: BTreeMap<String, usize> = BTreeMap::new();
    for edit in edits {
        if edit.added == 0 && edit.removed == 0 && edit.diff.trim().is_empty() {
            continue;
        }
        if let Some(&existing_index) = index.get(&edit.path) {
            let existing = &mut merged[existing_index];
            existing.added += edit.added;
            existing.removed += edit.removed;
            existing.status = edit.status.clone();
            if !edit.diff.is_empty() {
                existing.diff = edit.diff.clone();
            }
        } else {
            index.insert(edit.path.clone(), merged.len());
            merged.push(edit.clone());
        }
    }
    merged
}

/// Sum added/removed counts across edits.
pub fn edit_totals(edits: &[FileEdit]) -> (usize, usize) {
    edits
        .iter()
        .fold((0usize, 0usize), |(added, removed), edit| {
            (added + edit.added, removed + edit.removed)
        })
}

pub fn session_edits_path(session_dir: &Path) -> PathBuf {
    session_dir.join("edits.json")
}

/// Read the per-session call_id -> edits sidecar. Missing/invalid files are
/// treated as empty (old sessions simply have no persisted file edits).
pub fn read_session_edits(session_dir: &Path) -> BTreeMap<String, Vec<FileEdit>> {
    let Ok(text) = std::fs::read_to_string(session_edits_path(session_dir)) else {
        return BTreeMap::new();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

/// Persist edits for one tool call so session history restore can show them.
pub fn record_session_edits(
    session_dir: &Path,
    call_id: &str,
    edits: &[FileEdit],
) -> Result<(), String> {
    if call_id.is_empty() || edits.is_empty() {
        return Ok(());
    }
    let mut map = read_session_edits(session_dir);
    map.insert(call_id.to_string(), edits.to_vec());
    let bytes = serde_json::to_vec(&map).map_err(|error| error.to_string())?;
    write_atomic(&session_edits_path(session_dir), &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_git_diff_files_status_and_counts() {
        let diff = "diff --git a/src/a.rs b/src/a.rs\n\
index 111..222 100644\n\
--- a/src/a.rs\n\
+++ b/src/a.rs\n\
@@ -1,2 +1,3 @@\n\
 old\n\
-removed\n\
+added1\n\
+added2\n\
 context\n\
diff --git a/new.txt b/new.txt\n\
new file mode 100644\n\
--- /dev/null\n\
+++ b/new.txt\n\
@@ -0,0 +1,2 @@\n\
+one\n\
+two\n";
        let edits = parse_diff_edits(diff);
        assert_eq!(edits.len(), 2);
        assert_eq!(edits[0].path, "src/a.rs");
        assert_eq!(edits[0].status, "modified");
        assert_eq!((edits[0].added, edits[0].removed), (2, 1));
        assert!(edits[0].diff.contains("+added1"));
        assert!(!edits[0].diff.contains("diff --git"));
        assert_eq!(edits[1].path, "new.txt");
        assert_eq!(edits[1].status, "added");
        assert_eq!((edits[1].added, edits[1].removed), (2, 0));
        assert!(parse_diff_edits("plain output\nno diff here").is_empty());
    }

    #[test]
    fn ignores_read_output_with_separator_headers_and_bullets() {
        let output = "--- history.rs 180-240 ---\n\
    let x = 1;\n\
- bullet one\n\
- bullet two\n\
--- snapshot fields ---\n\
    pub session_id: String,\n\
- another bullet\n";
        assert!(parse_diff_edits(output).is_empty());
        // A file header pair without a hunk is not a diff either.
        let no_hunk = "--- a/foo.rs\n+++ b/foo.rs\n-old\n+new\n";
        assert!(parse_diff_edits(no_hunk).is_empty());
    }

    #[test]
    fn parses_diff_embedded_after_other_output() {
        let output = "--- section ---\n- note\n\n\
diff --git a/a.rs b/a.rs\n\
--- a/a.rs\n\
+++ b/a.rs\n\
@@ -1 +1 @@\n\
-old\n\
+new\n";
        let edits = parse_diff_edits(output);
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].path, "a.rs");
        assert_eq!((edits[0].added, edits[0].removed), (1, 1));
    }

    #[test]
    fn parses_deleted_file() {
        let diff = "diff --git a/gone.txt b/gone.txt\n\
deleted file mode 100644\n\
--- a/gone.txt\n\
+++ /dev/null\n\
@@ -1,2 +0,0 @@\n\
-x\n\
-y\n\
diff --git a/gone.txt b/gone.txt\n\
--- a/gone.txt\n\
+++ b/gone.txt\n\
@@ -1 +1 @@\n\
-a\n\
+b\n";
        let edits = parse_diff_edits(diff);
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].status, "modified");
        assert_eq!((edits[0].added, edits[0].removed), (1, 3));
    }

    #[test]
    fn merges_file_edits_and_totals() {
        let a = FileEdit {
            path: "a.rs".into(),
            status: "modified".into(),
            added: 2,
            removed: 1,
            diff: "one".into(),
        };
        let b = FileEdit {
            path: "b.rs".into(),
            status: "added".into(),
            added: 3,
            removed: 0,
            diff: "two".into(),
        };
        let c = FileEdit {
            path: "a.rs".into(),
            status: "modified".into(),
            added: 4,
            removed: 2,
            diff: "three".into(),
        };
        let merged = merge_file_edits([&a, &b, &c]);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].path, "a.rs");
        assert_eq!((merged[0].added, merged[0].removed), (6, 3));
        assert_eq!(merged[0].diff, "three");
        assert_eq!(edit_totals(&merged), (9, 3));
    }

    #[test]
    fn zero_line_edits_are_dropped_when_merging() {
        let empty = FileEdit {
            path: "big.bin".into(),
            status: "modified".into(),
            added: 0,
            removed: 0,
            diff: String::new(),
        };
        assert!(merge_file_edits([&empty]).is_empty());
    }

    #[test]
    fn session_edits_sidecar_round_trips() {
        let temp = tempfile::tempdir().unwrap();
        let edit = FileEdit {
            path: "a.rs".into(),
            status: "modified".into(),
            added: 1,
            removed: 0,
            diff: "@@ -0 +1 @@\n+hi".into(),
        };
        record_session_edits(temp.path(), "call-1", std::slice::from_ref(&edit)).unwrap();
        let loaded = read_session_edits(temp.path());
        assert_eq!(loaded.get("call-1"), Some(&vec![edit]));
        assert!(read_session_edits(&temp.path().join("missing")).is_empty());
    }

    #[test]
    fn declared_baseline_collects_modified_and_added_edits() {
        let temp = tempfile::tempdir().unwrap();
        let workspace = temp.path();
        std::fs::write(workspace.join("mod.txt"), "old\n").unwrap();
        let editing = vec!["mod.txt".to_string(), "added.txt".to_string()];
        let baseline = crate::peering::capture_declared_baseline(workspace, &editing);
        std::fs::write(workspace.join("mod.txt"), "new\nmore\n").unwrap();
        std::fs::write(workspace.join("added.txt"), "hello\n").unwrap();
        let edits = crate::peering::collect_declared_edits(workspace, &editing, &baseline);
        assert_eq!(edits.len(), 2);
        assert_eq!(edits[0].path, "mod.txt");
        assert_eq!(edits[0].status, "modified");
        assert_eq!((edits[0].added, edits[0].removed), (2, 1));
        assert!(edits[0].diff.contains("+new"));
        assert_eq!(edits[1].path, "added.txt");
        assert_eq!(edits[1].status, "added");
        assert_eq!((edits[1].added, edits[1].removed), (1, 0));
    }
}

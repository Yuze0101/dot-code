//! Edited-file summaries for the agent/TUI: declared-edit diffs, fallback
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
///
/// Only real diff structure counts: `diff --git` sections or paired
/// `---`/`+++` headers, and `+`/`-`/context lines inside `@@` hunks. Plain
/// command output such as `--- model ---` followed by `--` separators or
/// `ls -l` lines must not be mistaken for file edits.
pub fn parse_diff_edits(output: &str) -> Vec<FileEdit> {
    let lines: Vec<&str> = output
        .lines()
        .map(|line| line.trim_end_matches('\r'))
        .collect();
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
    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i];
        if let Some(index) = current
            && builders[index].in_hunk
        {
            let builder = &mut builders[index];
            if line.starts_with("@@") {
                builder.touched = true;
                builder.push_line(line);
                i += 1;
                continue;
            }
            if line.starts_with('+') {
                builder.added += 1;
                builder.touched = true;
                builder.push_line(line);
                i += 1;
                continue;
            }
            if line.starts_with('-') {
                builder.removed += 1;
                builder.touched = true;
                builder.push_line(line);
                i += 1;
                continue;
            }
            if line.starts_with(' ') {
                builder.touched = true;
                builder.push_line(line);
                i += 1;
                continue;
            }
            if line.starts_with('\\') {
                builder.push_line(line);
                i += 1;
                continue;
            }
            if line.starts_with("Binary files ") {
                builder.touched = true;
                builder.push_line(line);
                i += 1;
                continue;
            }
            // Anything else ends the hunk; reprocess the line as a header.
            builder.in_hunk = false;
        }
        if line.starts_with("diff --git ") {
            if let Some(path) = git_diff_path(line) {
                current = Some(start(&mut builders, path));
            }
            i += 1;
            continue;
        }
        // Unified diff headers only count as a pair; a lone `--- ...` line is
        // ordinary command output (for example an echoed section title).
        if line.starts_with("--- ")
            && lines
                .get(i + 1)
                .is_some_and(|next| next.starts_with("+++ "))
        {
            let old = line.strip_prefix("--- ").unwrap_or("").trim();
            let new = lines[i + 1].strip_prefix("+++ ").unwrap_or("").trim();
            let index = match current {
                Some(index) if !builders[index].touched => index,
                _ => start(&mut builders, String::new()),
            };
            let builder = &mut builders[index];
            if old == "/dev/null" {
                builder.old_null = true;
            } else if builder.path.is_empty() {
                builder.path = parse_path(old, "a/").unwrap_or_default();
            }
            if new == "/dev/null" {
                builder.new_null = true;
            } else if builder.path.is_empty() {
                builder.path = parse_path(new, "b/").unwrap_or_default();
            }
            current = Some(index);
            i += 2;
            continue;
        }
        if line.starts_with("@@") {
            if let Some(index) = current {
                let builder = &mut builders[index];
                builder.in_hunk = true;
                builder.touched = true;
                builder.push_line(line);
            }
            i += 1;
            continue;
        }
        i += 1;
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

/// Persist edits for one tool call so TUI history restore can show them.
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
    fn ignores_non_diff_output_that_contains_dashes() {
        let inspect = "--- model ---\nsrc/model/mod.rs:16:pub struct CellView {\n--\n--\n--\n--- tests list ---\n";
        assert!(parse_diff_edits(inspect).is_empty());
        let listing = "--- docs ---\n-rw-r--r-- 1 user user 10 Jan 1 README.md\n-rw-r--r-- 1 user user 20 Jan 1 ARCH.md\n";
        assert!(parse_diff_edits(listing).is_empty());
        let markdown = "---\ntitle\n---\n- bullet one\n- bullet two\n";
        assert!(parse_diff_edits(markdown).is_empty());
    }

    #[test]
    fn parses_plain_unified_diff_without_git_header() {
        let diff =
            "--- a/src/a.rs\t2026-01-01\n+++ b/src/a.rs\t2026-01-02\n@@ -1 +1 @@\n-old\n+new\n";
        let edits = parse_diff_edits(diff);
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].path, "src/a.rs");
        assert_eq!((edits[0].added, edits[0].removed), (1, 1));
    }

    #[test]
    fn parses_git_diff_files_status_and_counts() {
        let diff = concat!(
            "diff --git a/src/a.rs b/src/a.rs\n",
            "index 111..222 100644\n",
            "--- a/src/a.rs\n",
            "+++ b/src/a.rs\n",
            "@@ -1,2 +1,3 @@\n",
            " old\n",
            "-removed\n",
            "+added1\n",
            "+added2\n",
            " context\n",
            "diff --git a/new.txt b/new.txt\n",
            "new file mode 100644\n",
            "--- /dev/null\n",
            "+++ b/new.txt\n",
            "@@ -0,0 +1,2 @@\n",
            "+one\n",
            "+two\n"
        );
        let edits = parse_diff_edits(diff);
        assert_eq!(edits.len(), 2);
        assert_eq!(edits[0].path, "src/a.rs");
        assert_eq!(edits[0].status, "modified");
        assert_eq!((edits[0].added, edits[0].removed), (2, 1));
        assert!(edits[0].diff.contains("+added1"));
        assert!(edits[0].diff.contains(" old"));
        assert!(!edits[0].diff.contains("diff --git"));
        assert_eq!(edits[1].path, "new.txt");
        assert_eq!(edits[1].status, "added");
        assert_eq!((edits[1].added, edits[1].removed), (2, 0));
        assert!(parse_diff_edits("plain output\nno diff here").is_empty());
    }

    #[test]
    fn diff_hunk_ends_before_trailing_plain_output() {
        let diff = concat!(
            "diff --git a/a.rs b/a.rs\n",
            "--- a/a.rs\n",
            "+++ b/a.rs\n",
            "@@ -1 +1 @@\n",
            "-old\n",
            "+new\n",
            "plain trailing line\n",
            "--- model ---\n",
            "--\n",
            "--\n"
        );
        let edits = parse_diff_edits(diff);
        assert_eq!(edits.len(), 1);
        assert_eq!((edits[0].added, edits[0].removed), (1, 1));
        assert!(!edits[0].diff.contains("plain trailing"));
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

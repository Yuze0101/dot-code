use crate::changes;
use crate::error::HostError;
use serde::Serialize;
use std::path::Path;
use uuid::Uuid;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RevertFilePreview {
    pub path: String,
    pub status: String,
    pub added: u32,
    pub removed: u32,
    pub binary: bool,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RevertPreview {
    pub session_id: String,
    pub step: u32,
    pub files: Vec<RevertFilePreview>,
    pub can_revert: bool,
    pub overwrite_count: usize,
    pub reason: Option<String>,
}

pub fn preview(
    session_id: &str,
    step: u32,
    root: &Path,
    patch: &Path,
) -> Result<RevertPreview, HostError> {
    let bytes = std::fs::read(patch)?;
    let sections = patch_sections(&bytes);
    if sections.is_empty() {
        return Err(HostError::message("the step patch is empty or invalid"));
    }
    let temp = std::env::temp_dir().join(format!("dot-code-preview-{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&temp)?;
    let preview = (|| -> Result<Vec<RevertFilePreview>, HostError> {
        let mut files = Vec::with_capacity(sections.len());
        for (index, section) in sections.iter().enumerate() {
            let path = section_path(section)
                .ok_or_else(|| HostError::message("a patch section has no file path"))?;
            let added = changes::count_patch_lines(section, b'+');
            let removed = changes::count_patch_lines(section, b'-');
            let binary = section
                .split(|byte| *byte == b'\n')
                .any(|line| line.starts_with(b"Binary files "));
            let header = String::from_utf8_lossy(section);
            let is_added = header.lines().any(|line| line.trim() == "--- /dev/null");
            let is_deleted = header.lines().any(|line| line.trim() == "+++ /dev/null");
            let section_file = temp.join(format!("{index:04}.patch"));
            std::fs::write(&section_file, section)?;
            let reverse_ok = changes::apply_check(root, &section_file, true);
            let (status, detail) = if binary {
                (
                    "overwrite",
                    "Binary patches cannot be applied automatically; review the file first."
                        .to_string(),
                )
            } else if reverse_ok {
                if is_added {
                    (
                        "delete",
                        "The file was created by this step and will be deleted.".to_string(),
                    )
                } else if is_deleted {
                    (
                        "restore",
                        "The deleted file will be restored from the step patch.".to_string(),
                    )
                } else {
                    (
                        "restore",
                        "The step's edits will be removed from this file.".to_string(),
                    )
                }
            } else if changes::apply_check(root, &section_file, false) {
                (
                    "preserve",
                    "This file already matches the state before the step; it stays untouched."
                        .to_string(),
                )
            } else {
                (
                    "overwrite",
                    "Changes made after this step overlap the reverted range; confirm before applying."
                        .to_string(),
                )
            };
            files.push(RevertFilePreview {
                path,
                status: status.to_string(),
                added,
                removed,
                binary,
                detail,
            });
        }
        Ok(files)
    })();
    let _ = std::fs::remove_dir_all(&temp);
    let files = preview?;
    let overwrite_count = files
        .iter()
        .filter(|file| file.status == "overwrite")
        .count();
    let reversible = files
        .iter()
        .any(|file| matches!(file.status.as_str(), "restore" | "delete"));
    let reason = if !reversible && overwrite_count == 0 {
        Some("Every file already matches the pre-step state.".to_string())
    } else if overwrite_count > 0 {
        Some("Conflicting files need explicit overwrite confirmation.".to_string())
    } else {
        None
    };
    Ok(RevertPreview {
        session_id: session_id.to_string(),
        step,
        files,
        can_revert: reversible,
        overwrite_count,
        reason,
    })
}

pub(crate) fn patch_sections(bytes: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut offset = 0;
    for line in bytes.split_inclusive(|byte| *byte == b'\n') {
        if line.starts_with(b"diff --git ") {
            starts.push(offset);
        }
        offset += line.len();
    }
    starts
        .iter()
        .enumerate()
        .map(|(index, start)| {
            let end = starts.get(index + 1).copied().unwrap_or(bytes.len());
            &bytes[*start..end]
        })
        .collect()
}

pub(crate) fn section_path(section: &[u8]) -> Option<String> {
    let first = section.split(|byte| *byte == b'\n').next()?;
    let first = std::str::from_utf8(first)
        .ok()?
        .strip_prefix("diff --git ")?;
    let tokens = patch_tokens(first);
    let target = tokens.last()?;
    Some(
        target
            .strip_prefix("b/")
            .unwrap_or(target.as_str())
            .to_string(),
    )
}

fn patch_tokens(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut escaped = false;
    for character in line.chars() {
        if escaped {
            current.push(character);
            escaped = false;
            continue;
        }
        if quoted && character == '\\' {
            escaped = true;
            continue;
        }
        if character == '"' {
            quoted = !quoted;
            continue;
        }
        if !quoted && character.is_whitespace() {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
        } else {
            current.push(character);
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

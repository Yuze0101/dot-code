use crate::changes;
use crate::error::HostError;
use serde::Serialize;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug, Serialize)]
pub struct OutputChunk {
    pub text: String,
    pub next_offset: u64,
    pub eof: bool,
    pub size: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextChunk {
    pub path: String,
    pub text: String,
    pub next_offset: u64,
    pub eof: bool,
    pub size: u64,
}

pub fn read_chunk(
    path: &Path,
    offset: u64,
    limit: usize,
    stop_at_newline: bool,
) -> Result<OutputChunk, HostError> {
    let size = std::fs::metadata(path)?.len();
    let start = offset.min(size);
    let limit = limit.clamp(1, 256 * 1024);
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = vec![0_u8; limit + 4];
    let read = file.read(&mut bytes)?;
    bytes.truncate(read);
    let max = bytes.len().min(limit);
    let mut end = text_boundary(&bytes, max);
    if stop_at_newline
        && end > 0
        && start + (end as u64) < size
        && bytes[..end].last() != Some(&b'\n')
    {
        if let Some(position) = bytes[..end].iter().rposition(|byte| *byte == b'\n') {
            end = position + 1;
        }
    }
    let text = String::from_utf8_lossy(&bytes[..end]).into_owned();
    let next_offset = start + end as u64;
    Ok(OutputChunk {
        text,
        next_offset,
        eof: next_offset >= size,
        size,
    })
}

pub fn open_command(path: &Path) -> Command {
    open_path_command(path)
}

pub fn checked_patch_path(dir: &Path, step: u32) -> Result<PathBuf, HostError> {
    if step == 0 {
        return Err(HostError::message("step 0 has no recorded changes"));
    }
    let changes_dir = dir.join("changes");
    let patch = changes::patch_file(&changes_dir, step);
    if !patch.is_file() {
        return Err(HostError::message(format!(
            "step {step} has no recorded changes"
        )));
    }
    let real = patch.canonicalize()?;
    let root = changes_dir.canonicalize()?;
    if real.parent() != Some(root.as_path()) {
        return Err(HostError::message("invalid patch path"));
    }
    Ok(real)
}

fn text_boundary(bytes: &[u8], limit: usize) -> usize {
    let mut end = limit.min(bytes.len());
    if let Ok(text) = std::str::from_utf8(bytes) {
        while end > 0 && !text.is_char_boundary(end) {
            end -= 1;
        }
        return end;
    }
    while end > 0 {
        match std::str::from_utf8(&bytes[..end]) {
            Ok(_) => return end,
            Err(error) if error.error_len().is_none() => end = error.valid_up_to(),
            Err(_) => break,
        }
    }
    if end == 0 {
        limit.min(bytes.len())
    } else {
        end
    }
}

#[cfg(target_os = "macos")]
fn open_path_command(path: &Path) -> Command {
    let mut command = Command::new("open");
    command.arg(path);
    command
}

#[cfg(target_os = "windows")]
fn open_path_command(path: &Path) -> Command {
    let mut command = Command::new("cmd");
    command.args(["/C", "start"]).arg("").arg(path);
    command
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_path_command(path: &Path) -> Command {
    let mut command = Command::new("xdg-open");
    command.arg(path);
    command
}

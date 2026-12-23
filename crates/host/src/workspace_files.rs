use crate::error::HostError;
use base64::Engine as _;
use chrono::{DateTime, SecondsFormat, Utc};
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;

const MAX_TEXT_BYTES: u64 = 2 * 1024 * 1024;
const MAX_IMAGE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_PDF_BYTES: u64 = 30_000_000;
const MAX_TABLE_ROWS: usize = 1000;
const MAX_TABLE_COLUMNS: usize = 100;
const MAX_BROWSE_ENTRIES: usize = 2000;
const MAX_BROWSE_SCAN: usize = 10_000;
const MAX_ATTACHMENT_CHARS: usize = 200_000;
const MAX_ATTACHMENT_BYTES: u64 = 200_000;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowseItem {
    pub name: String,
    pub path: String,
    pub relative: String,
    pub directory: bool,
    pub size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowseResult {
    pub root: String,
    pub root_path: String,
    pub folder: String,
    pub relative: String,
    pub items: Vec<BrowseItem>,
    pub cut: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadFileResult {
    pub root: String,
    pub path: String,
    pub abs_path: String,
    pub name: String,
    pub kind: String,
    pub size: u64,
    pub mime: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<Vec<Vec<String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cut: Option<bool>,
    pub truncated: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentInfo {
    pub name: String,
    pub path: String,
    pub mime: String,
    pub kind: String,
    pub size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chars: Option<usize>,
}

fn extension(name: &str) -> String {
    Path::new(name)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn is_raster_image(extension: &str) -> bool {
    matches!(extension, "png" | "jpg" | "jpeg" | "gif" | "webp")
}

fn is_markdown(extension: &str) -> bool {
    matches!(extension, "md" | "markdown" | "mdx")
}

fn is_known_text_extension(extension: &str) -> bool {
    matches!(
        extension,
        "txt"
            | "text"
            | "md"
            | "markdown"
            | "mdx"
            | "json"
            | "jsonc"
            | "toml"
            | "yaml"
            | "yml"
            | "rs"
            | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "py"
            | "go"
            | "java"
            | "c"
            | "h"
            | "cc"
            | "cpp"
            | "hpp"
            | "css"
            | "scss"
            | "html"
            | "htm"
            | "xml"
            | "svg"
            | "sh"
            | "bash"
            | "zsh"
            | "fish"
            | "sql"
            | "csv"
            | "tsv"
            | "lock"
            | "ini"
            | "cfg"
            | "conf"
            | "env"
            | "log"
            | "rb"
            | "php"
            | "swift"
            | "kt"
            | "kts"
            | "vue"
            | "svelte"
            | "lua"
            | "r"
            | "dart"
            | "scala"
            | "bat"
            | "ps1"
            | "dockerfile"
            | "gitignore"
            | "editorconfig"
    )
}

fn is_known_text_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "makefile"
            | "dockerfile"
            | "gitignore"
            | ".gitignore"
            | "license"
            | "readme"
            | "procfile"
            | "justfile"
            | "gemfile"
            | "rakefile"
            | "cmakelists.txt"
    )
}

fn guess_mime(name: &str) -> &'static str {
    let extension = extension(name);
    match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "json" => "application/json",
        "xml" => "application/xml",
        "js" | "mjs" | "cjs" => "application/javascript",
        "toml" => "application/toml",
        "yaml" | "yml" => "application/yaml",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "csv" => "text/csv",
        "tsv" => "text/tab-separated-values",
        "md" | "markdown" | "mdx" => "text/markdown",
        "ts" | "tsx" | "jsx" => "text/plain",
        other if is_known_text_extension(other) => "text/plain",
        _ if is_known_text_name(name) => "text/plain",
        _ => "application/octet-stream",
    }
}

fn is_text_mime(mime: &str) -> bool {
    mime.starts_with("text/")
        || matches!(
            mime,
            "application/json"
                | "application/xml"
                | "application/javascript"
                | "application/x-javascript"
                | "application/toml"
                | "application/yaml"
                | "application/x-yaml"
                | "text/tab-separated-values"
        )
}

fn is_table_extension(extension: &str) -> bool {
    matches!(extension, "csv" | "tsv")
}

fn is_browser_page(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    path.is_file() && matches!(extension(name).as_str(), "html" | "htm")
}

fn is_repo_internal(name: &str) -> bool {
    matches!(name, ".git" | ".hg" | ".svn" | ".jj")
}

fn path_has_repo_internal(path: &str) -> bool {
    path.split(['/', '\\']).any(is_repo_internal)
}

fn table_end_field(
    row: &mut Vec<String>,
    field: &mut String,
    field_started: &mut bool,
    cut: &mut bool,
) {
    if row.len() < MAX_TABLE_COLUMNS {
        row.push(std::mem::take(field));
    } else {
        field.clear();
        *cut = true;
    }
    *field_started = false;
}

fn parse_table(text: &str, delimiter: char) -> (Vec<Vec<String>>, bool) {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut field_started = false;
    let mut in_quotes = false;
    let mut cut = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
            continue;
        }
        if ch == '"' && !field_started && field.is_empty() {
            in_quotes = true;
            field_started = true;
        } else if ch == '"' {
            field.push(ch);
        } else if ch == delimiter {
            table_end_field(&mut row, &mut field, &mut field_started, &mut cut);
        } else if ch == '\r' || ch == '\n' {
            if ch == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            table_end_field(&mut row, &mut field, &mut field_started, &mut cut);
            if rows.len() < MAX_TABLE_ROWS {
                rows.push(std::mem::take(&mut row));
            } else {
                cut = true;
                break;
            }
        } else {
            field.push(ch);
            field_started = true;
        }
    }
    if (field_started || !field.is_empty() || !row.is_empty()) && rows.len() < MAX_TABLE_ROWS {
        table_end_field(&mut row, &mut field, &mut field_started, &mut cut);
        rows.push(row);
    } else if rows.len() >= MAX_TABLE_ROWS
        && (field_started || !field.is_empty() || !row.is_empty())
    {
        cut = true;
    }
    let _ = in_quotes;
    (rows, cut)
}

fn is_known_text(name: &str, extension: &str, mime: &str) -> bool {
    is_known_text_name(name) || is_known_text_extension(extension) || is_text_mime(mime)
}

fn binary_or_encoding_error() -> HostError {
    HostError::message("This is a binary file or not UTF-8 text.")
}

fn table_too_large_error() -> HostError {
    HostError::message(
        "This file is too large to preview (limit 2 MB). Save a copy or open it with an app instead.",
    )
}

fn resolve_root(root: &Path) -> Result<PathBuf, HostError> {
    let canonical = root.canonicalize().map_err(|error| {
        HostError::message(format!(
            "folder is unavailable: {}: {error}",
            root.display()
        ))
    })?;
    if !canonical.is_dir() {
        return Err(HostError::message(format!(
            "{} is not a directory",
            canonical.display()
        )));
    }
    Ok(canonical)
}

fn resolve_under(root: &Path, path: &str) -> Result<PathBuf, HostError> {
    let raw = path.trim();
    if Path::new(raw).is_absolute() {
        return Err(HostError::message("path must be relative to the root"));
    }
    let joined = if raw.is_empty() || raw == "." {
        root.to_path_buf()
    } else {
        root.join(raw)
    };
    let canonical = joined
        .canonicalize()
        .map_err(|error| HostError::message(format!("path not found: {error}")))?;
    if !canonical.starts_with(root) {
        return Err(HostError::message("path escapes the root"));
    }
    Ok(canonical)
}

fn relative_path(root: &Path, path: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(relative) if relative.as_os_str().is_empty() => ".".to_string(),
        Ok(relative) => relative.to_string_lossy().replace('\\', "/"),
        Err(_) => ".".to_string(),
    }
}

fn modified_string(time: SystemTime) -> Option<String> {
    let datetime: DateTime<Utc> = time.into();
    Some(datetime.to_rfc3339_opts(SecondsFormat::Secs, true))
}

pub fn browse(root_label: &str, root: &Path, path: &str) -> Result<BrowseResult, HostError> {
    let root = resolve_root(root)?;
    if path_has_repo_internal(path) {
        return Err(HostError::message("folder is not browsable"));
    }
    let folder = resolve_under(&root, path)?;
    if !fs::metadata(&folder).is_ok_and(|metadata| metadata.is_dir()) {
        return Err(HostError::message("folder path is not a directory"));
    }
    let relative = relative_path(&root, &folder);
    let entries = fs::read_dir(&folder).map_err(|error| {
        HostError::message(format!(
            "could not read folder {}: {error}",
            folder.display()
        ))
    })?;
    let mut items = Vec::new();
    let mut cut = false;
    let mut scanned = 0usize;
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "." || name == ".." || is_repo_internal(&name) {
            continue;
        }
        scanned += 1;
        if scanned > MAX_BROWSE_SCAN {
            cut = true;
            break;
        }
        let entry_path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            let Ok(real) = fs::canonicalize(&entry_path) else {
                continue;
            };
            if !real.starts_with(&root) {
                continue;
            }
        }
        let Ok(metadata) = fs::symlink_metadata(&entry_path) else {
            continue;
        };
        let directory = file_type.is_dir();
        let item_path = if relative == "." {
            name.clone()
        } else {
            format!("{relative}/{name}")
        };
        items.push(BrowseItem {
            name: name.clone(),
            path: item_path,
            relative: if directory { format!("{name}/") } else { name },
            directory,
            size: if directory { 0 } else { metadata.len() },
            modified: metadata.modified().ok().and_then(modified_string),
        });
    }
    items.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then_with(|| left.name.cmp(&right.name))
    });
    if items.len() > MAX_BROWSE_ENTRIES {
        items.truncate(MAX_BROWSE_ENTRIES);
        cut = true;
    }
    Ok(BrowseResult {
        root: root_label.to_string(),
        root_path: root.display().to_string(),
        folder: folder.display().to_string(),
        relative,
        items,
        cut,
    })
}

pub fn read_file(root_label: &str, root: &Path, path: &str) -> Result<ReadFileResult, HostError> {
    let root = resolve_root(root)?;
    let target = resolve_under(&root, path)?;
    let metadata = fs::metadata(&target)?;
    if !metadata.is_file() {
        return Err(HostError::message("path is not a file"));
    }
    let name = target
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("file")
        .to_string();
    let extension = extension(&name);
    let size = metadata.len();
    let mut result = ReadFileResult {
        root: root_label.to_string(),
        path: relative_path(&root, &target),
        abs_path: target.display().to_string(),
        name: name.clone(),
        kind: "binary".to_string(),
        size,
        mime: guess_mime(&name).to_string(),
        content: None,
        data_url: None,
        rows: None,
        cut: None,
        truncated: false,
    };
    if is_raster_image(&extension) {
        result.kind = "image".to_string();
        if size <= MAX_IMAGE_BYTES {
            let bytes = fs::read(&target)?;
            let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
            result.data_url = Some(format!("data:{};base64,{encoded}", result.mime));
        } else {
            result.truncated = true;
        }
        return Ok(result);
    }
    if extension == "pdf" {
        result.kind = "pdf".to_string();
        if size <= MAX_PDF_BYTES {
            let bytes = fs::read(&target)?;
            let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
            result.data_url = Some(format!("data:application/pdf;base64,{encoded}"));
        } else {
            result.truncated = true;
        }
        return Ok(result);
    }
    if is_table_extension(&extension) {
        if size > MAX_TEXT_BYTES {
            return Err(table_too_large_error());
        }
        let bytes = fs::read(&target)?;
        if bytes.contains(&0) {
            return Err(binary_or_encoding_error());
        }
        let text = std::str::from_utf8(&bytes).map_err(|_| binary_or_encoding_error())?;
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let delimiter = if extension == "tsv" { '\t' } else { ',' };
        let (rows, cut) = parse_table(text, delimiter);
        result.kind = "csv".to_string();
        result.mime = if extension == "tsv" {
            "text/tab-separated-values".to_string()
        } else {
            "text/csv".to_string()
        };
        result.rows = Some(rows);
        result.cut = Some(cut);
        return Ok(result);
    }
    let mut bytes = Vec::new();
    File::open(&target)?
        .take(MAX_TEXT_BYTES)
        .read_to_end(&mut bytes)?;
    let truncated = size > MAX_TEXT_BYTES;
    result.truncated = truncated;
    let known_text = is_known_text(&name, &extension, &result.mime);
    if bytes.contains(&0) {
        if known_text {
            return Err(binary_or_encoding_error());
        }
        return Ok(result);
    }
    let text = match std::str::from_utf8(&bytes) {
        Ok(text) => Some(text),
        Err(error) if truncated && error.error_len().is_none() => {
            std::str::from_utf8(&bytes[..error.valid_up_to()]).ok()
        }
        Err(_) => None,
    };
    if let Some(text) = text {
        if is_markdown(&extension) {
            result.kind = "markdown".to_string();
            result.mime = "text/markdown".to_string();
        } else if matches!(extension.as_str(), "html" | "htm") {
            result.kind = "html".to_string();
            result.mime = "text/html".to_string();
        } else {
            result.kind = "text".to_string();
            if result.mime == "application/octet-stream" {
                result.mime = "text/plain".to_string();
            }
        }
        result.content = Some(text.to_string());
    } else if known_text {
        return Err(binary_or_encoding_error());
    }
    Ok(result)
}

pub fn inspect_attachment(raw: &Path) -> Result<AttachmentInfo, HostError> {
    let canonical = raw
        .canonicalize()
        .map_err(|error| HostError::message(format!("attachment is unavailable: {error}")))?;
    let metadata = fs::metadata(&canonical)?;
    if !metadata.is_file() {
        return Err(HostError::message(format!(
            "{} is not a file",
            canonical.display()
        )));
    }
    let name = canonical
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("attachment")
        .to_string();
    let mime = guess_mime(&name);
    let size = metadata.len();
    let extension = extension(&name);
    let mut info = AttachmentInfo {
        name: name.clone(),
        path: canonical.display().to_string(),
        mime: mime.to_string(),
        kind: "file".to_string(),
        size,
        text: None,
        truncated: None,
        chars: None,
    };
    if is_raster_image(&extension) {
        info.kind = "image".to_string();
        return Ok(info);
    }
    if !(is_known_text_name(&name) || is_known_text_extension(&extension) || is_text_mime(mime)) {
        return Ok(info);
    }
    if size > MAX_ATTACHMENT_BYTES {
        return Err(HostError::message(format!(
            "{name} is too large; limit {} KB",
            MAX_ATTACHMENT_BYTES / 1_000
        )));
    }
    let mut bytes = Vec::new();
    File::open(&canonical)?
        .take(MAX_ATTACHMENT_BYTES)
        .read_to_end(&mut bytes)?;
    if bytes.contains(&0) {
        return Ok(info);
    }
    let truncated_bytes = size > bytes.len() as u64;
    let text_full = match std::str::from_utf8(&bytes) {
        Ok(text) => Some(text),
        Err(error) if error.error_len().is_none() => {
            std::str::from_utf8(&bytes[..error.valid_up_to()]).ok()
        }
        Err(_) => None,
    };
    let Some(text_full) = text_full else {
        return Ok(info);
    };
    let total_chars = text_full.chars().count();
    let text: String = text_full.chars().take(MAX_ATTACHMENT_CHARS).collect();
    let chars = text.chars().count();
    let truncated = truncated_bytes || total_chars > MAX_ATTACHMENT_CHARS;
    info.kind = "text".to_string();
    info.text = Some(text);
    info.truncated = Some(truncated);
    info.chars = Some(chars);
    Ok(info)
}

pub fn file_action(
    root: &Path,
    path: &str,
    action: &str,
    editor: Option<&str>,
    line: Option<u32>,
) -> Result<String, HostError> {
    let root = resolve_root(root)?;
    let raw = path.trim();
    let target = if Path::new(raw).is_absolute() {
        Path::new(raw)
            .canonicalize()
            .map_err(|error| HostError::message(format!("path not found: {error}")))?
    } else {
        resolve_under(&root, raw)?
    };
    match action.trim().to_lowercase().as_str() {
        "open" => {
            let mut command = open_target(&target);
            run_command(&mut command, "open", &target)?;
            Ok(format!("Opened {}", target.display()))
        }
        "browser" => {
            if !is_browser_page(&target) {
                return Err(HostError::message(
                    "Open in browser is available for HTML pages.",
                ));
            }
            let mut command = browser_target(&target);
            run_command(&mut command, "open in browser", &target)?;
            Ok(format!("Opened {} in browser", target.display()))
        }
        "reveal" => {
            let mut command = reveal_target(&target);
            run_command(&mut command, "reveal", &target)?;
            Ok(format!("Revealed {}", target.display()))
        }
        "editor" => {
            let name = editor
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| HostError::message("choose an editor first"))?
                .to_lowercase();
            let binary = match name.as_str() {
                "code" | "cursor" | "windsurf" | "zed" => name.as_str(),
                other => {
                    return Err(HostError::message(format!("unsupported editor: {other}")));
                }
            };
            let mut command = editor_command(binary, &target, line);
            command
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            command.spawn().map_err(|error| {
                HostError::message(format!("could not launch {binary}: {error}"))
            })?;
            Ok(format!("Opened {} in {binary}", target.display()))
        }
        other => Err(HostError::message(format!(
            "unsupported file action: {other}"
        ))),
    }
}

pub fn save_file(root: &Path, path: &str, destination: &str) -> Result<String, HostError> {
    let root = resolve_root(root)?;
    let source = resolve_under(&root, path)?;
    let metadata = fs::metadata(&source)?;
    if !metadata.is_file() {
        return Err(HostError::message("path is not a file"));
    }
    let raw = destination.trim();
    if raw.is_empty() || raw.chars().any(char::is_control) {
        return Err(HostError::message("Choose an absolute destination path."));
    }
    let destination = PathBuf::from(raw);
    if !destination.is_absolute() {
        return Err(HostError::message("Choose an absolute destination path."));
    }
    let parent = destination
        .parent()
        .ok_or_else(|| HostError::message("The destination's parent folder does not exist."))?;
    if !parent.is_dir() {
        return Err(HostError::message(
            "The destination's parent folder does not exist.",
        ));
    }
    if fs::symlink_metadata(&destination).is_ok() {
        return Err(HostError::message(
            "The destination already exists. Choose a new name; nothing was overwritten.",
        ));
    }
    let canonical_parent = parent
        .canonicalize()
        .map_err(|_| HostError::message("The destination's parent folder does not exist."))?;
    let file_name = destination
        .file_name()
        .ok_or_else(|| HostError::message("Choose an absolute destination path."))?;
    let destination = canonical_parent.join(file_name);
    if destination == source {
        return Err(HostError::message(
            "Choose a destination other than the file itself.",
        ));
    }
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&destination)
        .map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists {
                HostError::message(
                    "The destination already exists. Choose a new name; nothing was overwritten.",
                )
            } else {
                HostError::message(format!(
                    "failed to save a copy to {}: {error}",
                    destination.display()
                ))
            }
        })?;
    let result = (|| -> Result<(), HostError> {
        let mut input = File::open(&source)?;
        io::copy(&mut input, &mut output).map_err(|error| {
            HostError::message(format!(
                "failed to save a copy to {}: {error}",
                destination.display()
            ))
        })?;
        let _ = fs::set_permissions(&destination, metadata.permissions());
        Ok(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&destination);
        return Err(error);
    }
    Ok(format!("Saved a copy to {}", destination.display()))
}

fn run_command(command: &mut Command, verb: &str, target: &Path) -> Result<(), HostError> {
    let status = command.status().map_err(|error| {
        HostError::message(format!("failed to {verb} {}: {error}", target.display()))
    })?;
    if status.success() {
        Ok(())
    } else {
        Err(HostError::message(format!(
            "failed to {verb} {}",
            target.display()
        )))
    }
}

#[cfg(target_os = "macos")]
fn open_target(target: &Path) -> Command {
    let mut command = Command::new("open");
    command.arg(target);
    command
}

#[cfg(target_os = "macos")]
fn reveal_target(target: &Path) -> Command {
    let mut command = Command::new("open");
    command.arg("-R").arg(target);
    command
}

#[cfg(target_os = "windows")]
fn open_target(target: &Path) -> Command {
    let mut command = Command::new("cmd");
    command.args(["/C", "start", ""]).arg(target);
    command
}

#[cfg(target_os = "windows")]
fn reveal_target(target: &Path) -> Command {
    let mut command = Command::new("explorer");
    command.arg(format!("/select,{}", target.display()));
    command
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_target(target: &Path) -> Command {
    let mut command = Command::new("xdg-open");
    command.arg(target);
    command
}

#[cfg(all(unix, not(target_os = "macos")))]
fn reveal_target(target: &Path) -> Command {
    let mut command = Command::new("xdg-open");
    command.arg(target.parent().unwrap_or(target));
    command
}

#[cfg(target_os = "macos")]
fn browser_target(target: &Path) -> Command {
    let mut command = Command::new("open");
    command.arg(target);
    command
}

#[cfg(target_os = "windows")]
fn browser_target(target: &Path) -> Command {
    let mut command = Command::new("cmd");
    command.args(["/C", "start", ""]).arg(target);
    command
}

#[cfg(all(unix, not(target_os = "macos")))]
fn browser_target(target: &Path) -> Command {
    let mut command = Command::new("xdg-open");
    command.arg(target);
    command
}

#[cfg(target_os = "windows")]
fn editor_command(binary: &str, target: &Path, line: Option<u32>) -> Command {
    let mut command = Command::new("cmd");
    command.args(["/C", "start", ""]).arg(binary);
    if target.is_file() {
        if let Some(line) = line {
            let target_line = format!("{}:{}", target.display(), line.max(1));
            if binary != "zed" {
                command.arg("--goto");
            }
            command.arg(target_line);
            return command;
        }
    }
    command.arg(target);
    command
}

#[cfg(not(target_os = "windows"))]
fn editor_arguments(binary: &str, target: &Path, line: Option<u32>) -> Vec<std::ffi::OsString> {
    if target.is_file() {
        if let Some(line) = line {
            let target_line = format!("{}:{}", target.display(), line.max(1));
            if binary == "zed" {
                return vec![target_line.into()];
            }
            return vec!["--goto".into(), target_line.into()];
        }
    }
    vec![target.as_os_str().to_os_string()]
}

#[cfg(not(target_os = "windows"))]
fn editor_command(binary: &str, target: &Path, line: Option<u32>) -> Command {
    let mut command = Command::new(binary);
    command.args(editor_arguments(binary, target, line));
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG_BYTES: [u8; 68] = [
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 4,
        0, 0, 0, 181, 28, 12, 2, 0, 0, 0, 11, 73, 68, 65, 84, 120, 218, 99, 100, 96, 0, 0, 0, 6, 0,
        2, 48, 129, 208, 47, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];

    fn fixture() -> tempfile::TempDir {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join("src").join("nested")).unwrap();
        fs::write(root.join("notes.txt"), "hello world\nsecond line\n").unwrap();
        fs::write(root.join("doc.md"), "# Title\n\nbody\n").unwrap();
        fs::write(root.join("photo.png"), PNG_BYTES).unwrap();
        fs::write(root.join("binary.dat"), [0_u8, 159, 146, 150, 1, 2]).unwrap();
        fs::write(root.join("src").join("main.rs"), "fn main() {}\n").unwrap();
        temp
    }

    #[test]
    fn browse_confines_paths_and_lists_entries() {
        let temp = fixture();
        let root = temp.path();
        let listing = browse("work", root, ".").unwrap();
        assert_eq!(listing.root, "work");
        assert_eq!(
            listing.root_path,
            root.canonicalize().unwrap().display().to_string()
        );
        assert_eq!(listing.folder, listing.root_path);
        assert_eq!(listing.relative, ".");
        let names: Vec<&str> = listing
            .items
            .iter()
            .map(|item| item.name.as_str())
            .collect();
        assert!(names.contains(&"notes.txt"));
        assert!(names.contains(&"src"));
        let src = listing
            .items
            .iter()
            .find(|item| item.name == "src")
            .unwrap();
        assert!(src.directory);
        assert_eq!(src.path, "src");
        assert_eq!(src.relative, "src/");
        let notes = listing
            .items
            .iter()
            .find(|item| item.name == "notes.txt")
            .unwrap();
        assert!(!notes.directory);
        assert_eq!(notes.size, 24);
        assert!(notes.modified.is_some());

        let nested = browse("work", root, "src").unwrap();
        assert_eq!(nested.relative, "src");
        assert_eq!(nested.items.len(), 2);
        let main = nested
            .items
            .iter()
            .find(|item| item.name == "main.rs")
            .unwrap();
        assert_eq!(main.path, "src/main.rs");
        assert_eq!(main.relative, "main.rs");

        assert!(browse("work", root, "..").is_err());
        assert!(browse("work", root, "missing").is_err());
        let outside = tempfile::tempdir().unwrap();
        let escape = browse("work", root, &outside.path().display().to_string());
        assert!(escape.is_err());
    }

    #[test]
    fn read_file_classifies_text_markdown_images_and_binary() {
        let temp = fixture();
        let root = temp.path();
        let text = read_file("work", root, "notes.txt").unwrap();
        assert_eq!(text.kind, "text");
        assert_eq!(text.path, "notes.txt");
        assert_eq!(text.content.as_deref(), Some("hello world\nsecond line\n"));
        assert!(!text.truncated);
        assert_eq!(text.mime, "text/plain");
        assert!(text.abs_path.ends_with("notes.txt"));

        let markdown = read_file("work", root, "doc.md").unwrap();
        assert_eq!(markdown.kind, "markdown");
        assert_eq!(markdown.mime, "text/markdown");
        assert_eq!(markdown.content.as_deref(), Some("# Title\n\nbody\n"));

        let image = read_file("work", root, "photo.png").unwrap();
        assert_eq!(image.kind, "image");
        assert_eq!(image.mime, "image/png");
        assert!(image
            .data_url
            .as_deref()
            .unwrap()
            .starts_with("data:image/png;base64,"));
        assert!(image.content.is_none());

        let binary = read_file("work", root, "binary.dat").unwrap();
        assert_eq!(binary.kind, "binary");
        assert!(binary.content.is_none());
        assert!(binary.data_url.is_none());

        assert!(read_file("work", root, "../escape.txt").is_err());
        assert!(read_file("work", root, "src").is_err());

        let mut big = vec![b'a'; (MAX_TEXT_BYTES as usize) + 8];
        let tail = big.len() - 4;
        for byte in &mut big[tail..] {
            *byte = 0xf0;
        }
        fs::write(root.join("big.txt"), big).unwrap();
        let truncated = read_file("work", root, "big.txt").unwrap();
        assert_eq!(truncated.kind, "text");
        assert!(truncated.truncated);
        assert_eq!(
            truncated.content.as_ref().unwrap().len(),
            MAX_TEXT_BYTES as usize
        );
    }

    #[test]
    fn attachment_inspection_reports_text_images_and_files() {
        let temp = fixture();
        let root = temp.path();
        let text = inspect_attachment(&root.join("notes.txt")).unwrap();
        assert_eq!(text.kind, "text");
        assert_eq!(text.text.as_deref(), Some("hello world\nsecond line\n"));
        assert_eq!(text.chars, Some(24));
        assert_eq!(text.truncated, Some(false));
        assert_eq!(text.name, "notes.txt");

        let image = inspect_attachment(&root.join("photo.png")).unwrap();
        assert_eq!(image.kind, "image");
        assert_eq!(image.mime, "image/png");
        assert!(image.text.is_none());
        assert_eq!(image.size, 68);

        let file = inspect_attachment(&root.join("binary.dat")).unwrap();
        assert_eq!(file.kind, "file");
        assert!(file.text.is_none());

        assert!(inspect_attachment(&root.join("missing.txt")).is_err());
        assert!(inspect_attachment(&root.join("src")).is_err());

        let many = "a".repeat(MAX_ATTACHMENT_CHARS + 5);
        fs::write(root.join("large.txt"), many).unwrap();
        let error = inspect_attachment(&root.join("large.txt"))
            .unwrap_err()
            .to_string();
        assert!(error.contains("too large"));
        let fits = "a".repeat(MAX_ATTACHMENT_CHARS);
        fs::write(root.join("fits.txt"), fits).unwrap();
        let limit = inspect_attachment(&root.join("fits.txt")).unwrap();
        assert_eq!(limit.kind, "text");
        assert_eq!(limit.chars, Some(MAX_ATTACHMENT_CHARS));
        assert_eq!(limit.truncated, Some(false));
    }

    #[cfg(unix)]
    #[test]
    fn symlink_escape_is_rejected() {
        let temp = fixture();
        let root = temp.path();
        let outside = tempfile::tempdir().unwrap();
        let secret = outside.path().join("secret.txt");
        fs::write(&secret, "secret").unwrap();
        std::os::unix::fs::symlink(&secret, root.join("link.txt")).unwrap();
        assert!(read_file("work", root, "link.txt").is_err());
        assert!(browse("work", root, "link.txt").is_err());
        let listing = browse("work", root, ".").unwrap();
        assert!(!listing.items.iter().any(|item| item.name == "link.txt"));
    }

    #[test]
    fn browse_skips_repo_internals_and_caps_large_folders() {
        let temp = fixture();
        let root = temp.path();
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::write(root.join(".git").join("config"), "[core]\n").unwrap();
        fs::write(root.join(".gitignore"), "target\n").unwrap();
        fs::create_dir_all(root.join(".hg")).unwrap();
        let listing = browse("work", root, ".").unwrap();
        assert!(!listing.cut);
        let names: Vec<&str> = listing
            .items
            .iter()
            .map(|item| item.name.as_str())
            .collect();
        assert!(names.contains(&".gitignore"));
        assert!(!names.contains(&".git"));
        assert!(!names.contains(&".hg"));
        assert!(browse("work", root, ".git").is_err());

        let large = tempfile::tempdir().unwrap();
        for index in 0..MAX_BROWSE_ENTRIES + 5 {
            fs::write(large.path().join(format!("file-{index:04}.txt")), "x").unwrap();
        }
        let capped = browse("work", large.path(), ".").unwrap();
        assert_eq!(capped.items.len(), MAX_BROWSE_ENTRIES);
        assert!(capped.cut);
        assert_eq!(capped.items[0].name, "file-0000.txt");
    }

    #[test]
    fn read_file_parses_tsv_and_csv_tables_without_midrow_truncation() {
        let temp = fixture();
        let root = temp.path();
        fs::write(root.join("data.tsv"), "name\tvalue\nalpha\t1\nbeta\t2\n").unwrap();
        let tsv = read_file("work", root, "data.tsv").unwrap();
        assert_eq!(tsv.kind, "csv");
        assert_eq!(tsv.mime, "text/tab-separated-values");
        assert_eq!(
            tsv.rows.as_ref().unwrap(),
            &vec![
                vec!["name".to_string(), "value".to_string()],
                vec!["alpha".to_string(), "1".to_string()],
                vec!["beta".to_string(), "2".to_string()],
            ]
        );
        assert_eq!(tsv.cut, Some(false));
        assert!(tsv.content.is_none());

        let quoted = "label,note\r\n\"a,b\",\"line \"\"one\"\"\"\r\n";
        fs::write(root.join("data.csv"), quoted).unwrap();
        let csv = read_file("work", root, "data.csv").unwrap();
        assert_eq!(csv.kind, "csv");
        assert_eq!(
            csv.rows.as_ref().unwrap()[1],
            vec!["a,b".to_string(), "line \"one\"".to_string()]
        );

        let mut wide = String::from("h");
        for index in 0..MAX_TABLE_COLUMNS + 5 {
            wide.push(',');
            wide.push_str(&format!("c{index}"));
        }
        wide.push('\n');
        fs::write(root.join("wide.csv"), wide).unwrap();
        let wide = read_file("work", root, "wide.csv").unwrap();
        assert_eq!(wide.rows.as_ref().unwrap()[0].len(), MAX_TABLE_COLUMNS);
        assert_eq!(wide.cut, Some(true));

        let mut many = String::from("id\n");
        for index in 0..MAX_TABLE_ROWS + 2 {
            many.push_str(&format!("{index}\n"));
        }
        fs::write(root.join("many.csv"), many).unwrap();
        let many = read_file("work", root, "many.csv").unwrap();
        assert_eq!(many.rows.as_ref().unwrap().len(), MAX_TABLE_ROWS);
        assert_eq!(many.cut, Some(true));

        fs::write(root.join("bad.tsv"), [0xffu8, 0xfe, b'a', b'\t', b'b']).unwrap();
        assert!(read_file("work", root, "bad.tsv").is_err());
        fs::write(
            root.join("huge.csv"),
            vec![b'a'; MAX_TEXT_BYTES as usize + 1],
        )
        .unwrap();
        assert!(read_file("work", root, "huge.csv").is_err());
    }

    #[test]
    fn read_file_honors_the_pdf_preview_limit() {
        let temp = fixture();
        let root = temp.path();
        let over = File::create(root.join("over.pdf")).unwrap();
        over.set_len(MAX_PDF_BYTES + 1).unwrap();
        let over = read_file("work", root, "over.pdf").unwrap();
        assert_eq!(over.kind, "pdf");
        assert!(over.truncated);
        assert!(over.data_url.is_none());
        assert_eq!(MAX_PDF_BYTES, 30_000_000);

        let twenty_mb = File::create(root.join("twenty.pdf")).unwrap();
        twenty_mb.set_len(20_000_001).unwrap();
        let twenty_mb = read_file("work", root, "twenty.pdf").unwrap();
        assert_eq!(twenty_mb.kind, "pdf");
        assert!(!twenty_mb.truncated);
        assert!(twenty_mb.data_url.is_some());
    }

    #[test]
    fn save_file_copies_without_overwriting_or_escaping() {
        let temp = fixture();
        let root = temp.path();
        let outside = tempfile::tempdir().unwrap();
        let destination = outside.path().join("notes-copy.txt");
        let message = save_file(root, "notes.txt", &destination.display().to_string()).unwrap();
        assert!(message.starts_with("Saved a copy to "));
        assert_eq!(
            fs::read_to_string(&destination).unwrap(),
            "hello world\nsecond line\n"
        );
        let overwrite =
            save_file(root, "notes.txt", &destination.display().to_string()).unwrap_err();
        assert!(overwrite.to_string().contains("already exists"));
        assert_eq!(
            fs::read_to_string(&destination).unwrap(),
            "hello world\nsecond line\n"
        );
        assert!(save_file(
            root,
            "missing.txt",
            &outside.path().join("x").display().to_string()
        )
        .is_err());
        assert!(save_file(root, "notes.txt", "relative.txt").is_err());
        assert!(save_file(
            root,
            "notes.txt",
            &outside.path().join("no").join("x").display().to_string()
        )
        .is_err());
        assert!(save_file(
            root,
            "notes.txt",
            &root.join("notes.txt").display().to_string()
        )
        .is_err());
        assert!(save_file(root, "../escape.txt", &destination.display().to_string()).is_err());
    }

    #[test]
    fn browser_action_is_limited_to_html_pages() {
        let temp = fixture();
        let root = temp.path();
        fs::write(root.join("index.html"), "<p>hi</p>").unwrap();
        let rejected = file_action(root, "notes.txt", "browser", None, None).unwrap_err();
        assert!(rejected.to_string().contains("HTML pages"));
        assert!(file_action(root, "src", "browser", None, None).is_err());
        assert!(is_browser_page(&root.join("index.html")));
    }

    #[test]
    fn file_actions_reject_escapes_missing_targets_and_bad_editors() {
        let temp = fixture();
        let root = temp.path();
        assert!(file_action(root, "../outside.txt", "open", None, None).is_err());
        assert!(file_action(root, "missing.txt", "open", None, None).is_err());
        assert!(file_action(root, "notes.txt", "bogus", None, None).is_err());
        assert!(file_action(root, "notes.txt", "editor", None, None).is_err());
        assert!(file_action(root, "notes.txt", "editor", Some("unknown"), None).is_err());
        let outside = tempfile::tempdir().unwrap();
        let absolute_missing = outside.path().join("nope.txt");
        assert!(file_action(
            root,
            &absolute_missing.display().to_string(),
            "open",
            None,
            None
        )
        .is_err());
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn editor_arguments_open_files_at_a_given_line() {
        let temp = fixture();
        let root = temp.path();
        let file = root.join("notes.txt");
        for editor in ["code", "cursor", "windsurf"] {
            let args = editor_arguments(editor, &file, Some(12));
            assert_eq!(
                args,
                vec![
                    std::ffi::OsString::from("--goto"),
                    std::ffi::OsString::from(format!("{}:12", file.display()))
                ]
            );
        }
        let zed = editor_arguments("zed", &file, Some(12));
        assert_eq!(
            zed,
            vec![std::ffi::OsString::from(format!("{}:12", file.display()))]
        );
        let folder = editor_arguments("code", root, Some(12));
        assert_eq!(folder, vec![root.as_os_str().to_os_string()]);
        let plain = editor_arguments("code", &file, None);
        assert_eq!(plain, vec![file.as_os_str().to_os_string()]);
    }
}

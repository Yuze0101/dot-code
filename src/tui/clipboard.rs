//! Mouse-selection text extraction, clipboard delivery and image paste.
//!
//! The TUI copies dragged selections automatically. It prefers the native
//! clipboard helper for the platform (wl-copy/xclip/xsel, pbcopy, clip.exe) and
//! falls back to an OSC 52 escape sequence so SSH / terminal-multiplexer users
//! still get the text in their local clipboard. For image input it reads image
//! bytes from the native clipboard (wl-paste/xclip/pngpaste/PowerShell) and
//! also recognises pasted/dropped image file paths.
use crate::core::images;
use base64::Engine as _;
use std::fs;
use std::io::Write as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use unicode_width::UnicodeWidthStr;

const IMAGE_MIME_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];

fn successful_output(program: &str, args: &[&str]) -> Option<Vec<u8>> {
    let output = Command::new(program).args(args).output().ok()?;
    (output.status.success() && !output.stdout.is_empty()).then_some(output.stdout)
}

fn image_name(mime: &str) -> String {
    let extension = match mime {
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        _ => "png",
    };
    format!("clipboard.{extension}")
}

fn wayland_image() -> Option<(String, Vec<u8>)> {
    let listed = Command::new("wl-paste").arg("--list-types").output().ok()?;
    if !listed.status.success() {
        return None;
    }
    let types = String::from_utf8_lossy(&listed.stdout);
    for mime in IMAGE_MIME_TYPES {
        if types.lines().any(|line| line.trim() == mime) {
            if let Some(bytes) = successful_output("wl-paste", &["--type", mime]) {
                return Some((image_name(mime), bytes));
            }
        }
    }
    None
}

fn x11_image() -> Option<(String, Vec<u8>)> {
    let targets = successful_output("xclip", &["-selection", "clipboard", "-t", "TARGETS", "-o"])?;
    let targets = String::from_utf8_lossy(&targets);
    for mime in IMAGE_MIME_TYPES {
        if targets.lines().any(|line| line.trim() == mime) {
            if let Some(bytes) =
                successful_output("xclip", &["-selection", "clipboard", "-t", mime, "-o"])
            {
                return Some((image_name(mime), bytes));
            }
        }
    }
    None
}

/// Read an image from the OS clipboard, if one is available.
pub fn read_clipboard_image() -> Result<Option<(String, Vec<u8>)>, String> {
    #[cfg(target_os = "macos")]
    {
        if let Some(bytes) = successful_output("pngpaste", &["-"]) {
            return Ok(Some(("clipboard.png".to_string(), bytes)));
        }
        return Ok(None);
    }
    #[cfg(target_os = "windows")]
    {
        let path = std::env::temp_dir().join(format!(
            "dotcode-clipboard-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_millis())
                .unwrap_or(0)
        ));
        let target = path.display().to_string().replace('\'', "''");
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms; Add-Type -AssemblyName System.Drawing; $img=[System.Windows.Forms.Clipboard]::GetImage(); if ($img -ne $null) {{ $img.Save('{target}', [System.Drawing.Imaging.ImageFormat]::Png) }}"
        );
        let _ = Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .status();
        let bytes = fs::read(&path).ok();
        let _ = fs::remove_file(&path);
        return Ok(bytes.map(|bytes| ("clipboard.png".to_string(), bytes)));
    }
    #[cfg(unix)]
    {
        let wayland = std::env::var_os("WAYLAND_DISPLAY")
            .filter(|value| !value.is_empty())
            .is_some();
        let x11 = std::env::var_os("DISPLAY")
            .filter(|value| !value.is_empty())
            .is_some();
        if wayland {
            if let Some(image) = wayland_image() {
                return Ok(Some(image));
            }
        }
        if x11 {
            if let Some(image) = x11_image() {
                return Ok(Some(image));
            }
        }
        if !wayland && !x11 {
            if let Some(image) = wayland_image() {
                return Ok(Some(image));
            }
            if let Some(image) = x11_image() {
                return Ok(Some(image));
            }
        }
        Ok(None)
    }
    #[cfg(not(any(unix, target_os = "windows")))]
    {
        Ok(None)
    }
}

/// Read plain text from the OS clipboard, if available.
pub fn read_clipboard_text() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let bytes = successful_output("pbpaste", &[])?;
        return String::from_utf8(bytes).ok();
    }
    #[cfg(target_os = "windows")]
    {
        let bytes = successful_output(
            "powershell",
            &["-NoProfile", "-Command", "Get-Clipboard -Raw"],
        )?;
        return Some(String::from_utf8_lossy(&bytes).into_owned());
    }
    #[cfg(unix)]
    {
        let wayland = std::env::var_os("WAYLAND_DISPLAY")
            .filter(|value| !value.is_empty())
            .is_some();
        let x11 = std::env::var_os("DISPLAY")
            .filter(|value| !value.is_empty())
            .is_some();
        if wayland {
            if let Some(bytes) = successful_output("wl-paste", &["--no-newline"]) {
                return String::from_utf8(bytes).ok();
            }
        }
        if x11 {
            if let Some(bytes) = successful_output("xclip", &["-selection", "clipboard", "-o"]) {
                return String::from_utf8(bytes).ok();
            }
            if let Some(bytes) = successful_output("xsel", &["--clipboard", "--output"]) {
                return String::from_utf8(bytes).ok();
            }
        }
        if !wayland && !x11 {
            if let Some(bytes) = successful_output("wl-paste", &["--no-newline"]) {
                return String::from_utf8(bytes).ok();
            }
            if let Some(bytes) = successful_output("xclip", &["-selection", "clipboard", "-o"]) {
                return String::from_utf8(bytes).ok();
            }
            if let Some(bytes) = successful_output("xsel", &["--clipboard", "--output"]) {
                return String::from_utf8(bytes).ok();
            }
        }
        None
    }
    #[cfg(not(any(unix, target_os = "windows")))]
    {
        None
    }
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = &text[index + 1..index + 3];
            if let Ok(value) = u8::from_str_radix(hex, 16) {
                out.push(value);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

fn pasted_path(line: &str) -> Option<PathBuf> {
    let trimmed = line.trim();
    let unquoted = if trimmed.len() >= 2 {
        let bytes = trimmed.as_bytes();
        let first = bytes[0];
        let last = bytes[bytes.len() - 1];
        if (first == b'"' && last == b'"') || (first == b'\'' && last == b'\'') {
            &trimmed[1..trimmed.len() - 1]
        } else {
            trimmed
        }
    } else {
        trimmed
    };
    if let Some(rest) = unquoted.strip_prefix("file://") {
        return Some(PathBuf::from(percent_decode(rest)));
    }
    if unquoted.is_empty() {
        return None;
    }
    Some(PathBuf::from(unquoted))
}

/// A pasted path classified as either an image attachment or a file-path token.
#[derive(Clone, Debug)]
pub enum PastedFile {
    Image { name: String, bytes: Vec<u8> },
    File { path: PathBuf, name: String },
}

fn pasted_file_paths(text: &str) -> Option<Vec<PathBuf>> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut paths = Vec::new();
    for raw in trimmed.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let path = pasted_path(line)?;
        let metadata = fs::metadata(&path).ok()?;
        if !metadata.is_file() {
            return None;
        }
        paths.push(path);
    }
    (!paths.is_empty()).then_some(paths)
}

/// If bracketed paste / drag-and-drop text consists only of existing file paths,
/// classify each as an image payload or a file-path token.
pub fn pasted_files(text: &str) -> Option<Vec<PastedFile>> {
    let paths = pasted_file_paths(text)?;
    let mut files = Vec::with_capacity(paths.len());
    for path in paths {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or("file")
            .to_string();
        let metadata = fs::metadata(&path).ok()?;
        if metadata.len() as usize <= images::MAX_INPUT_BYTES
            && let Ok(bytes) = fs::read(&path)
            && images::mime_from_bytes(&bytes).is_some()
        {
            files.push(PastedFile::Image { name, bytes });
            continue;
        }
        files.push(PastedFile::File { path, name });
    }
    Some(files)
}

/// Backwards-compatible helper returning only the image payloads.
pub fn images_from_pasted_text(text: &str) -> Vec<(String, Vec<u8>)> {
    pasted_files(text)
        .map(|files| {
            files
                .into_iter()
                .filter_map(|file| match file {
                    PastedFile::Image { name, bytes } => Some((name, bytes)),
                    PastedFile::File { .. } => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn selection_text(cells: &[Vec<String>], anchor: (u16, u16), cursor: (u16, u16)) -> String {
    let (ar, ac) = (anchor.1, anchor.0);
    let (cr, cc) = (cursor.1, cursor.0);
    let ((sr, sc), (er, ec)) = if (ar, ac) <= (cr, cc) {
        ((ar, ac), (cr, cc))
    } else {
        ((cr, cc), (ar, ac))
    };
    if cells.is_empty() {
        return String::new();
    }
    let max_row = cells.len().saturating_sub(1) as u16;
    let sr = sr.min(max_row) as usize;
    let er = er.min(max_row) as usize;
    let mut out = String::new();
    for row in sr..=er {
        let line = &cells[row];
        if line.is_empty() {
            continue;
        }
        let max_col = line.len().saturating_sub(1) as u16;
        let start = if row == sr { sc.min(max_col) } else { 0 } as usize;
        let end = if row == er { ec.min(max_col) } else { max_col } as usize;
        if start <= end {
            // Cells are terminal columns, not characters: a wide glyph (CJK,
            // emoji) occupies its leading cell and leaves empty continuation
            // cells after it. Include a glyph whenever the selected columns
            // overlap any of its cells, so boundaries never split or pad it.
            let mut text = String::new();
            for (column, symbol) in line.iter().enumerate() {
                if symbol.is_empty() {
                    continue;
                }
                let width = UnicodeWidthStr::width(symbol.as_str()).max(1);
                let span_end = column + width - 1;
                if column <= end && span_end >= start {
                    text.push_str(symbol);
                }
            }
            out.push_str(text.trim_end());
        }
        if row < er {
            out.push('\n');
        }
    }
    out.trim_end().to_string()
}

fn try_command(program: &str, args: &[&str], text: &str) -> bool {
    let Ok(mut child) = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let Some(mut stdin) = child.stdin.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return false;
    };
    if stdin.write_all(text.as_bytes()).is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return false;
    }
    drop(stdin);
    child.wait().is_ok_and(|status| status.success())
}

fn copy_osc52(text: &str) -> Result<(), String> {
    let encoded = base64::engine::general_purpose::STANDARD.encode(text.as_bytes());
    let sequence = format!("\x1b]52;c;{encoded}\x07");
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(sequence.as_bytes())
        .and_then(|_| stdout.flush())
        .map_err(|error| error.to_string())
}

pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
    if text.is_empty() {
        return Ok(());
    }
    #[cfg(target_os = "windows")]
    if try_command("clip.exe", &[], text) {
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    if try_command("pbcopy", &[], text) {
        return Ok(());
    }
    #[cfg(unix)]
    {
        let wayland = std::env::var_os("WAYLAND_DISPLAY")
            .filter(|value| !value.is_empty())
            .is_some();
        let x11 = std::env::var_os("DISPLAY")
            .filter(|value| !value.is_empty())
            .is_some();
        if wayland && try_command("wl-copy", &[], text) {
            return Ok(());
        }
        if x11 {
            if try_command("xclip", &["-selection", "clipboard"], text) {
                return Ok(());
            }
            if try_command("xsel", &["--clipboard", "--input"], text) {
                return Ok(());
            }
        }
        // In terminals without helper binaries, OSC 52 still reaches the
        // user's local clipboard through the terminal/multiplexer.
        if try_command("wl-copy", &[], text)
            || try_command("xclip", &["-selection", "clipboard"], text)
            || try_command("xsel", &["--clipboard", "--input"], text)
        {
            return Ok(());
        }
    }
    copy_osc52(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> Vec<Vec<String>> {
        vec![
            "hello world   ".chars().map(|ch| ch.to_string()).collect(),
            "second line   ".chars().map(|ch| ch.to_string()).collect(),
            "third         ".chars().map(|ch| ch.to_string()).collect(),
        ]
    }

    #[test]
    fn selection_text_reads_forward_and_backward_ranges() {
        let cells = grid();
        assert_eq!(selection_text(&cells, (6, 0), (5, 1)), "world\nsecond");
        // same range dragged backwards
        assert_eq!(selection_text(&cells, (5, 1), (6, 0)), "world\nsecond");
        assert_eq!(selection_text(&cells, (0, 1), (5, 1)), "second");
        assert_eq!(selection_text(&cells, (0, 0), (0, 0)), "h");
        assert_eq!(selection_text(&[], (0, 0), (1, 1)), "");
    }

    #[test]
    fn selection_text_tolerates_out_of_range_coordinates() {
        let cells = grid();
        let text = selection_text(&cells, (0, 99), (99, 99));
        assert_eq!(text, "third");
    }

    #[test]
    fn selection_text_skips_wide_glyph_continuation_cells() {
        // "精确 a": 精 at cols 0-1, 确 at cols 2-3, space at 4, a at 5.
        let row = vec![
            "精".to_string(),
            String::new(),
            "确".to_string(),
            String::new(),
            " ".to_string(),
            "a".to_string(),
            " ".to_string(),
            " ".to_string(),
        ];
        let cells = vec![row];
        assert_eq!(selection_text(&cells, (0, 0), (5, 0)), "精确 a");
        // Starting on the second half of a wide glyph still includes it.
        assert_eq!(selection_text(&cells, (1, 0), (3, 0)), "精确");
        // Ending on the first half includes the whole glyph.
        assert_eq!(selection_text(&cells, (0, 0), (2, 0)), "精确");
        assert_eq!(selection_text(&cells, (5, 0), (5, 0)), "a");
        // Trailing padding is trimmed.
        assert_eq!(selection_text(&cells, (0, 0), (7, 0)), "精确 a");
    }

    #[test]
    fn pasted_text_image_paths_are_detected() {
        let temp = tempfile::tempdir().unwrap();
        let png = base64::engine::general_purpose::STANDARD
            .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=")
            .unwrap();
        let path = temp.path().join("shot one.png");
        fs::write(&path, &png).unwrap();

        let plain = path.display().to_string();
        let files = images_from_pasted_text(&plain);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].0, "shot one.png");
        assert_eq!(files[0].1, png);

        let quoted = format!("\"{plain}\"");
        assert_eq!(images_from_pasted_text(&quoted).len(), 1);
        let file_uri = format!("file://{}", plain.replace(' ', "%20"));
        assert_eq!(images_from_pasted_text(&file_uri).len(), 1);

        let text_file = temp.path().join("notes.txt");
        fs::write(&text_file, "hello").unwrap();
        assert!(images_from_pasted_text(&text_file.display().to_string()).is_empty());
        assert!(images_from_pasted_text("just some text").is_empty());
        assert!(images_from_pasted_text("").is_empty());
    }

    #[test]
    fn pasted_non_image_file_paths_are_classified_as_files() {
        let temp = tempfile::tempdir().unwrap();
        let csv = temp.path().join("data.csv");
        fs::write(&csv, "a,b\n1,2\n").unwrap();
        let files = pasted_files(&csv.display().to_string()).unwrap();
        assert_eq!(files.len(), 1);
        match &files[0] {
            PastedFile::File { path, name } => {
                assert_eq!(path, &csv);
                assert_eq!(name, "data.csv");
            }
            PastedFile::Image { .. } => panic!("csv must be a file token"),
        }

        let png = base64::engine::general_purpose::STANDARD
            .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=")
            .unwrap();
        let image = temp.path().join("shot.png");
        fs::write(&image, &png).unwrap();
        let mixed = format!("{}\n{}", image.display(), csv.display());
        let files = pasted_files(&mixed).unwrap();
        assert_eq!(files.len(), 2);
        assert!(matches!(files[0], PastedFile::Image { .. }));
        assert!(matches!(files[1], PastedFile::File { .. }));
        assert!(pasted_files("just some text").is_none());
        assert!(pasted_files("").is_none());
    }
}

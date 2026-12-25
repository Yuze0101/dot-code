//! Mouse-selection text extraction and clipboard delivery.
//!
//! The TUI copies dragged selections automatically. It prefers the native
//! clipboard helper for the platform (wl-copy/xclip/xsel, pbcopy, clip.exe) and
//! falls back to an OSC 52 escape sequence so SSH / terminal-multiplexer users
//! still get the text in their local clipboard.
use base64::Engine as _;
use std::io::Write as _;
use std::process::{Command, Stdio};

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
            let text: String = line[start..=end].concat();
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
}

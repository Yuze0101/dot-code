//! Braille dot-matrix welcome lockup.
use crate::state::App;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use std::sync::LazyLock;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// One braille cell is 2 dots wide and 4 dots tall. Bit masks indexed by (row, col).
const DOT_BITS: [[u8; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];

/// Source glyphs: 5 wide x 7 tall, scaled so every stroke is a 2x2 dot block.
const GLYPH_HEIGHT: usize = 7;
const SCALE: usize = 2;
const DOT_HEIGHT: usize = GLYPH_HEIGHT * SCALE;
const LETTER_GAP: usize = 2;
const WORD_GAP: usize = 6;

/// Ticks (50 ms each) the shimmer band takes to cross the wordmark, plus its rest.
const SWEEP_TICKS: u64 = 64;
const REST_TICKS: u64 = 12;

fn glyph(ch: char) -> [&'static str; GLYPH_HEIGHT] {
    match ch {
        'd' => [
            "....#", "....#", ".####", "#...#", "#...#", "#...#", ".####",
        ],
        'o' => [
            ".....", ".....", ".###.", "#...#", "#...#", "#...#", ".###.",
        ],
        't' => [
            "..#..", "..#..", "#####", "..#..", "..#..", "..#..", "..###",
        ],
        'c' => [
            ".....", ".....", ".####", "#....", "#....", "#....", ".####",
        ],
        'e' => [
            ".....", ".....", ".###.", "#...#", "#####", "#....", ".###.",
        ],
        _ => [
            ".....", ".....", ".....", ".....", ".....", ".....", ".....",
        ],
    }
}

struct Wordmark {
    /// Braille characters per cell row; blank cells are plain spaces.
    rows: Vec<Vec<char>>,
    cols: usize,
}

/// Rasterize `text` into a dot grid, then pack every 2x4 dots into a braille cell.
fn build_wordmark(text: &str) -> Wordmark {
    let mut columns: Vec<Vec<bool>> = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    for (index, ch) in chars.iter().copied().enumerate() {
        if ch == ' ' {
            for _ in 0..WORD_GAP {
                columns.push(vec![false; DOT_HEIGHT]);
            }
            continue;
        }
        let glyph = glyph(ch);
        for fx in 0..5 {
            for _ in 0..SCALE {
                let mut column = vec![false; DOT_HEIGHT];
                for fy in 0..GLYPH_HEIGHT {
                    let on = glyph[fy].as_bytes().get(fx) == Some(&b'#');
                    for sy in 0..SCALE {
                        column[fy * SCALE + sy] = on;
                    }
                }
                columns.push(column);
            }
        }
        let next = chars.get(index + 1).copied();
        if next.is_some_and(|next| next != ' ') {
            for _ in 0..LETTER_GAP {
                columns.push(vec![false; DOT_HEIGHT]);
            }
        }
    }

    let cols = columns.len().div_ceil(2);
    let dot_rows = DOT_HEIGHT.div_ceil(4);
    let mut rows = vec![vec![' '; cols]; dot_rows];
    for (row, cells) in rows.iter_mut().enumerate() {
        for (col, cell) in cells.iter_mut().enumerate() {
            let mut bits = 0u8;
            for (dy, pair) in DOT_BITS.iter().enumerate() {
                for (dx, bit) in pair.iter().enumerate() {
                    let x = col * 2 + dx;
                    let y = row * 4 + dy;
                    if columns
                        .get(x)
                        .and_then(|column| column.get(y))
                        .copied()
                        .unwrap_or(false)
                    {
                        bits |= *bit;
                    }
                }
            }
            if bits != 0 {
                *cell = char::from_u32(0x2800 + u32::from(bits)).unwrap_or(' ');
            }
        }
    }

    Wordmark { rows, cols }
}

static WORDMARK: LazyLock<Wordmark> = LazyLock::new(|| build_wordmark("dot code"));

/// 0 = base, 1 = halo, 2 = core of the diagonal shimmer band.
fn band_level(col: usize, row: usize, tick: u64) -> u8 {
    let cycle = SWEEP_TICKS + REST_TICKS;
    let phase = tick % cycle;
    if phase >= SWEEP_TICKS {
        return 0;
    }
    let progress = phase as f64 / SWEEP_TICKS as f64;
    let center = -8.0 + progress * (WORDMARK.cols as f64 + 16.0);
    let distance = (col as f64 + row as f64 * 1.15 - center).abs();
    if distance < 1.8 {
        2
    } else if distance < 4.6 {
        1
    } else {
        0
    }
}

fn dot_style(level: u8) -> Style {
    match level {
        2 => Style::default()
            .fg(Color::LightCyan)
            .add_modifier(Modifier::BOLD),
        1 => Style::default().fg(Color::LightCyan),
        _ => Style::default().fg(Color::Cyan),
    }
}

fn wordmark_lines(tick: u64) -> Vec<Line<'static>> {
    let mark = &*WORDMARK;
    mark.rows
        .iter()
        .enumerate()
        .map(|(row, cells)| {
            let mut spans: Vec<Span<'static>> = vec![Span::raw("  ")];
            let mut run = String::new();
            let mut run_level = 0u8;
            for (col, ch) in cells.iter().enumerate() {
                let level = if *ch == ' ' {
                    run_level
                } else {
                    band_level(col, row, tick)
                };
                if level != run_level {
                    if !run.is_empty() {
                        spans.push(Span::styled(std::mem::take(&mut run), dot_style(run_level)));
                    }
                    run_level = level;
                }
                run.push(*ch);
            }
            if !run.is_empty() {
                spans.push(Span::styled(run, dot_style(run_level)));
            }
            Line::from(spans)
        })
        .collect()
}

fn text_width(line: &Line<'_>) -> usize {
    line.spans
        .iter()
        .map(|span| UnicodeWidthStr::width(span.content.as_ref()))
        .sum()
}

fn truncate_width(text: &str, max_width: usize) -> String {
    if UnicodeWidthStr::width(text) <= max_width {
        return text.to_string();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let width = ch.width().unwrap_or(0);
        if used + width + 1 > max_width {
            break;
        }
        out.push(ch);
        used += width;
    }
    if max_width > 0 {
        out.push('…');
    }
    out
}

pub fn render_welcome(app: &App, width: usize, height: usize) -> Vec<Line<'static>> {
    let dim = Style::default().add_modifier(Modifier::DIM);
    let bold = Style::default().add_modifier(Modifier::BOLD);
    let mut lines = vec![Line::from("")];
    lines.extend(wordmark_lines(app.tick));
    lines.push(Line::from(Span::styled("  Small dot. Big diff.", dim)));
    if lines.len() >= height {
        return lines;
    }

    lines.push(Line::from(""));
    let model = app
        .current_model()
        .unwrap_or_else(|| "no model".to_string());
    let effort = app.current_effort().unwrap_or_else(|| "auto".to_string());
    let tool = app
        .info
        .as_ref()
        .map(|info| info.tool.as_str())
        .unwrap_or("auto");
    lines.push(Line::from(vec![
        Span::raw("  "),
        Span::styled(truncate_width(&model, width.saturating_sub(16)), bold),
        Span::styled(format!(" · {effort} · {tool}"), dim),
    ]));

    if lines.len() + 4 <= height {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            truncate_width(
                "  Enter send · / commands · Ctrl+V image · Ctrl+Q quit",
                width,
            ),
            dim,
        )));
    }

    if lines.len() + 5 <= height {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("  Recent sessions", bold)));
        let recent: Vec<String> = app
            .sessions
            .iter()
            .filter(|meta| !meta.archived)
            .take(4)
            .map(|meta| {
                format!(
                    "  · {}",
                    truncate_width(&meta.title, width.saturating_sub(6))
                )
            })
            .collect();
        if recent.is_empty() {
            lines.push(Line::from(Span::styled("  no saved sessions yet", dim)));
        } else {
            for item in recent {
                if lines.len() >= height {
                    break;
                }
                lines.push(Line::from(item));
            }
        }
    }

    lines
        .into_iter()
        .map(|line| {
            let used = text_width(&line);
            if used <= width {
                line
            } else {
                Line::from(truncate_width(
                    &line
                        .spans
                        .iter()
                        .map(|s| s.content.as_ref())
                        .collect::<String>(),
                    width,
                ))
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(lines: &[Line<'_>]) -> Vec<String> {
        lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect()
    }

    #[test]
    fn braille_wordmark_is_lit_dots_only_and_fits() {
        let mark = &*WORDMARK;
        assert_eq!(mark.rows.len(), 4, "14 dot rows pack into 4 braille rows");
        assert!(mark.cols <= 46, "wordmark stays narrow: {}", mark.cols);
        let joined: String = mark.rows.iter().flatten().collect();
        assert!(
            joined.chars().any(|ch| {
                let code = ch as u32;
                (0x2800..=0x28FF).contains(&code) && code != 0x2800
            }),
            "wordmark uses braille dot cells"
        );
        assert!(
            !joined.contains('●'),
            "no full-cell dots in the braille lockup"
        );
        for (row, cells) in mark.rows.iter().enumerate() {
            assert_eq!(cells.len(), mark.cols, "row {row} is padded to full width");
        }
    }

    #[test]
    fn shimmer_band_moves_across_the_wordmark() {
        let mark = &*WORDMARK;
        let lazy = &*WORDMARK;
        let frame0: Vec<u8> = (0..lazy.rows.len())
            .flat_map(|row| (0..lazy.cols).map(move |col| (row, col)))
            .map(|(row, col)| band_level(col, row, 0))
            .collect();
        let frame20: Vec<u8> = (0..lazy.rows.len())
            .flat_map(|row| (0..lazy.cols).map(move |col| (row, col)))
            .map(|(row, col)| band_level(col, row, 20))
            .collect();
        let frame40: Vec<u8> = (0..mark.rows.len())
            .flat_map(|row| (0..lazy.cols).map(move |col| (row, col)))
            .map(|(row, col)| band_level(col, row, 40))
            .collect();
        assert_ne!(frame0, frame20, "band travels over time");
        assert_ne!(frame20, frame40, "band keeps travelling");
        assert!(
            frame20.iter().any(|level| *level == 2),
            "a core band is lit mid-sweep"
        );
        let rest = frame0.iter().filter(|level| **level == 0).count();
        assert!(rest > 0, "most cells stay base");
    }

    #[test]
    fn wordmark_lines_merge_same_brightness_runs() {
        let lines = wordmark_lines(20);
        assert_eq!(lines.len(), 4);
        for line in &lines {
            assert!(
                line.spans.len() <= 8,
                "adjacent cells of one brightness collapse: {}",
                line.spans.len()
            );
            assert_eq!(line.spans[0].content.as_ref(), "  ", "two-column indent");
        }
    }

    #[test]
    fn render_welcome_draws_wordmark_tagline_and_model() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let app = App::new(
            dot_code_host::Home::at("/tmp/unused-dot-code-home"),
            dot_code_host::Config::default(),
            Vec::new(),
            tx,
            std::path::PathBuf::from("/tmp"),
        );
        let lines = render_welcome(&app, 100, 32);
        let text = plain(&lines);
        assert!(
            text.iter()
                .any(|line| line.contains("Small dot. Big diff."))
        );
        assert!(
            text.iter().any(|line| line
                .chars()
                .any(|ch| (0x2801..=0x28FF).contains(&(ch as u32)))),
            "braille wordmark is rendered"
        );
        let widest = text
            .iter()
            .map(|line| UnicodeWidthStr::width(line.as_str()))
            .max()
            .unwrap_or(0);
        assert!(widest <= 100, "output respects the width: {widest}");
    }
}

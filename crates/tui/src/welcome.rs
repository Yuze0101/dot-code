//! Static dot-matrix welcome lockup.
use crate::state::App;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

fn glyph(ch: char) -> &'static [&'static str] {
    match ch {
        'd' => &[
            "....#", "....#", ".####", "#...#", "#...#", "#...#", ".####",
        ],
        'o' => &[
            ".....", ".....", ".###.", "#...#", "#...#", "#...#", ".###.",
        ],
        't' => &[
            "..#..", "..#..", "#####", "..#..", "..#..", "..#..", "..###",
        ],
        _ => &[".", ".", ".", ".", ".", ".", "."],
    }
}

fn dot_logo_lines() -> Vec<Line<'static>> {
    let dot_style = Style::default()
        .fg(Color::Cyan)
        .add_modifier(Modifier::BOLD);
    let mut lines = Vec::with_capacity(7);
    for row in 0..7 {
        let mut spans = vec![Span::raw("  ")];
        for (index, ch) in "dot".chars().enumerate() {
            if index > 0 {
                spans.push(Span::raw("  "));
            }
            for pixel in glyph(ch)[row].chars() {
                if pixel == '#' {
                    spans.push(Span::styled("●", dot_style));
                } else {
                    spans.push(Span::raw(" "));
                }
                spans.push(Span::raw(" "));
            }
        }
        if row == 6 {
            spans.push(Span::styled(
                " -code",
                Style::default().add_modifier(Modifier::BOLD),
            ));
        }
        lines.push(Line::from(spans));
    }
    lines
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
    lines.extend(dot_logo_lines());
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

    #[test]
    fn dot_matrix_lockup_uses_lit_dots_without_unlit_grid_noise() {
        let logo = dot_logo_lines();
        assert_eq!(logo.len(), 7);
        let joined: String = logo
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect();
        assert!(joined.contains('●'));
        assert!(!joined.contains('·'), "unlit LED placeholders stay omitted");
        assert!(joined.contains("-code"));
        assert!(logo.iter().all(|line| text_width(line) <= 48));
    }
}

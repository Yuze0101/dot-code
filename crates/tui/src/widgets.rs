//! Small terminal visual components shared by the TUI views.
use dot_code_protocol::TablePreview;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use std::sync::LazyLock;
use syntect::easy::HighlightLines;
use syntect::highlighting::{FontStyle, Theme, ThemeSet};
use syntect::parsing::{SyntaxReference, SyntaxSet};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

fn dim() -> Style {
    Style::default().add_modifier(Modifier::DIM)
}

fn keyword_style() -> Style {
    Style::default()
        .fg(Color::Cyan)
        .add_modifier(Modifier::BOLD)
}

static SYNTAX_SET: LazyLock<SyntaxSet> = LazyLock::new(SyntaxSet::load_defaults_newlines);
static THEME_SET: LazyLock<ThemeSet> = LazyLock::new(ThemeSet::load_defaults);

fn code_theme() -> &'static Theme {
    THEME_SET
        .themes
        .get("base16-ocean.dark")
        .expect("bundled syntect theme")
}

fn find_syntax(tool: &str) -> Option<&'static SyntaxReference> {
    let token = tool.trim();
    if token.is_empty() {
        return None;
    }
    SYNTAX_SET.find_syntax_by_token(token)
}

fn syntax_style(style: syntect::highlighting::Style) -> Style {
    let theme = code_theme();
    let mut out = Style::default();
    if theme.settings.foreground != Some(style.foreground) {
        out = out.fg(Color::Rgb(
            style.foreground.r,
            style.foreground.g,
            style.foreground.b,
        ));
    }
    let font = style.font_style;
    let mut modifiers = Modifier::empty();
    if font.contains(FontStyle::BOLD) {
        modifiers |= Modifier::BOLD;
    }
    if font.contains(FontStyle::ITALIC) {
        modifiers |= Modifier::ITALIC;
    }
    if font.contains(FontStyle::UNDERLINE) {
        modifiers |= Modifier::UNDERLINED;
    }
    if !modifiers.is_empty() {
        out = out.add_modifier(modifiers);
    }
    out
}

/// Syntax highlighter backed by syntect's Sublime Text grammars and the
/// Base16 Ocean Dark theme shared with Markdown fenced code blocks.
pub struct CodeHighlighter {
    inner: Option<HighlightLines<'static>>,
}

impl CodeHighlighter {
    pub fn new(tool: &str) -> Self {
        Self {
            inner: find_syntax(tool).map(|syntax| HighlightLines::new(syntax, code_theme())),
        }
    }

    pub fn highlight_line(&mut self, line: &str) -> Vec<Span<'static>> {
        let Some(inner) = self.inner.as_mut() else {
            return vec![Span::raw(line.to_string())];
        };
        let owned;
        let input = if line.ends_with('\n') {
            line
        } else {
            owned = format!("{line}\n");
            &owned
        };
        match inner.highlight_line(input, &SYNTAX_SET) {
            Ok(ranges) => ranges
                .into_iter()
                .filter_map(|(style, text)| {
                    let text = text.strip_suffix('\n').unwrap_or(text);
                    let text = text.strip_suffix('\r').unwrap_or(text);
                    if text.is_empty() {
                        None
                    } else {
                        Some(Span::styled(text.to_string(), syntax_style(style)))
                    }
                })
                .collect(),
            Err(_) => vec![Span::raw(line.trim_end_matches('\n').to_string())],
        }
    }
}

/// Convenience wrapper for highlighting a single line with a fresh parser state.
pub fn highlight_code_line(line: &str, tool: &str) -> Vec<Span<'static>> {
    CodeHighlighter::new(tool).highlight_line(line)
}

pub fn pretty_json_output(output: &str) -> Option<String> {
    let trimmed = output.trim();
    if !(trimmed.starts_with('{') || trimmed.starts_with('[')) {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(trimmed).ok()?;
    let pretty = serde_json::to_string_pretty(&value).ok()?;
    if pretty.len() > 32 * 1024 {
        None
    } else {
        Some(pretty)
    }
}

pub fn is_diff_output(output: &str) -> bool {
    output
        .lines()
        .any(|line| line.starts_with("@@") || line.starts_with("diff --git "))
}

pub fn diff_stats(output: &str) -> (usize, usize) {
    let mut added = 0usize;
    let mut removed = 0usize;
    for line in output.lines() {
        if line.starts_with("+++") || line.starts_with("---") {
            continue;
        }
        if line.starts_with('+') {
            added += 1;
        } else if line.starts_with('-') {
            removed += 1;
        }
    }
    (added, removed)
}

pub fn diff_line_style(line: &str) -> Style {
    if line.starts_with("+++") || line.starts_with("---") || line.starts_with("diff --git") {
        dim()
    } else if line.starts_with("@@") {
        keyword_style()
    } else if line.starts_with('+') {
        Style::default().fg(Color::Green)
    } else if line.starts_with('-') {
        Style::default().fg(Color::Red)
    } else {
        Style::default()
    }
}

fn truncate_width(text: &str, max: usize) -> String {
    if UnicodeWidthStr::width(text) <= max {
        return text.to_string();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let width = ch.width().unwrap_or(0);
        if used + width + 1 > max {
            break;
        }
        out.push(ch);
        used += width;
    }
    out.push('…');
    out
}

/// Box-drawn table renderer for SQL/table previews.
pub fn table_lines(table: &TablePreview) -> Vec<Line<'static>> {
    if table.columns.is_empty() {
        return Vec::new();
    }
    let columns = table.columns.len();
    let mut widths: Vec<usize> = table
        .columns
        .iter()
        .map(|column| UnicodeWidthStr::width(column.as_str()).max(1).min(20))
        .collect();
    for row in table.rows.iter().take(12) {
        for (index, value) in row.iter().enumerate().take(columns) {
            let width = value
                .as_deref()
                .map(|text| UnicodeWidthStr::width(text).min(20))
                .unwrap_or(0);
            widths[index] = widths[index].max(width);
        }
    }
    let border = |left: &str, mid: &str, right: &str| -> String {
        let mut out = String::from(left);
        for (index, width) in widths.iter().enumerate() {
            if index > 0 {
                out.push_str(mid);
            }
            out.push_str(&"─".repeat(width + 2));
        }
        out.push_str(right);
        out
    };
    let mut lines = Vec::new();
    lines.push(Line::from(Span::styled(border("┌", "┬", "┐"), dim())));
    let header = table
        .columns
        .iter()
        .enumerate()
        .map(|(index, column)| {
            let text = truncate_width(column, widths[index]);
            let pad = widths[index].saturating_sub(UnicodeWidthStr::width(text.as_str()));
            format!(" {text}{} ", " ".repeat(pad))
        })
        .collect::<Vec<_>>()
        .join("│");
    lines.push(Line::from(vec![
        Span::styled("│", dim()),
        Span::styled(header, keyword_style()),
        Span::styled("│", dim()),
    ]));
    lines.push(Line::from(Span::styled(border("├", "┼", "┤"), dim())));
    for row in table.rows.iter().take(12) {
        let mut spans = vec![Span::styled("│", dim())];
        for index in 0..columns {
            let raw = row
                .get(index)
                .and_then(|value| value.as_deref())
                .unwrap_or("");
            let text = truncate_width(raw, widths[index]);
            let pad = widths[index].saturating_sub(UnicodeWidthStr::width(text.as_str()));
            let numeric = table.numeric.get(index).copied().unwrap_or(false);
            let cell = if numeric {
                format!(" {}{text} ", " ".repeat(pad))
            } else {
                format!(" {text}{} ", " ".repeat(pad))
            };
            if index > 0 {
                spans.push(Span::styled("│", dim()));
            }
            spans.push(Span::styled(cell, Style::default()));
        }
        spans.push(Span::styled("│", dim()));
        lines.push(Line::from(spans));
    }
    lines.push(Line::from(Span::styled(border("└", "┴", "┘"), dim())));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(spans: &[Span<'_>]) -> String {
        spans.iter().map(|span| span.content.as_ref()).collect()
    }

    #[test]
    fn syntax_highlight_preserves_text_and_colors_tokens() {
        let line = "const x = \"hi\" // note";
        let spans = highlight_code_line(line, "javascript");
        assert_eq!(text(&spans), line);
        assert!(spans.len() > 1);
        assert!(
            spans.iter().filter(|span| span.style.fg.is_some()).count() >= 2,
            "syntect colors keyword/string/comment tokens: {spans:?}"
        );
        let sql = highlight_code_line("SELECT * FROM t WHERE x = 1 -- c", "sql");
        assert_eq!(text(&sql), "SELECT * FROM t WHERE x = 1 -- c");
        let bash = highlight_code_line("if true; then echo \"ok\"; fi # done", "bash");
        assert_eq!(text(&bash), "if true; then echo \"ok\"; fi # done");
    }

    #[test]
    fn json_pretty_diff_and_table_helpers() {
        assert!(
            pretty_json_output("{\"a\":1}")
                .unwrap()
                .contains("\"a\": 1")
        );
        assert!(pretty_json_output("plain").is_none());
        let diff = "--- a/x\n+++ b/x\n@@ -1 +1 @@\n-old\n+new\n";
        assert!(is_diff_output(diff));
        assert_eq!(diff_stats(diff), (1, 1));
        assert!(!is_diff_output("- markdown bullet\n- another bullet\n"));
        assert!(!is_diff_output("---\ntitle\n---\n"));

        let table = TablePreview {
            columns: vec!["id".into(), "name".into()],
            numeric: vec![true, false],
            widths: vec![],
            rows: vec![
                vec![Some("1".into()), Some("alice".into())],
                vec![Some("2".into()), None],
            ],
            cached_rows: 2,
            total_rows: 2,
            total_columns: 2,
        };
        let lines = table_lines(&table);
        assert!(lines.len() >= 6);
        let joined: Vec<String> = lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect()
            })
            .collect();
        assert!(joined[0].starts_with('┌'));
        assert!(joined.iter().any(|line| line.contains("alice")));
        assert!(joined.last().unwrap().ends_with('┘'));
    }
}

//! Markdown rendering for assistant replies and process narration.
//!
//! Parsing and block layout (nested lists, code blocks inside list items,
//! tables, blockquotes, footnotes, GFM) are delegated to `tui-markdown`.
//! This module adapts its Ratatui `Text` output to the transcript's outer
//! prefixes, width wrapping and terminal-theme styles.
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use tui_markdown::{BuiltinCodeTheme, Options, StyleSheet};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

#[derive(Clone, Copy, Debug, Default)]
struct DotCodeStyleSheet;

impl StyleSheet for DotCodeStyleSheet {
    fn heading(&self, level: u8) -> Style {
        match level {
            1 => Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
            2 => Style::default()
                .fg(Color::Blue)
                .add_modifier(Modifier::BOLD),
            3 => Style::default()
                .fg(Color::Magenta)
                .add_modifier(Modifier::BOLD),
            _ => Style::default().add_modifier(Modifier::BOLD),
        }
    }

    fn heading_marker(&self, _level: u8) -> &str {
        ""
    }

    fn code(&self) -> Style {
        Style::default().fg(Color::LightCyan)
    }

    fn code_block_fence(&self) -> &str {
        ""
    }

    fn link(&self) -> Style {
        Style::default()
            .fg(Color::LightBlue)
            .add_modifier(Modifier::UNDERLINED)
    }

    fn blockquote(&self) -> Style {
        Style::default().add_modifier(Modifier::DIM)
    }

    fn list_marker(&self) -> Style {
        Style::default().add_modifier(Modifier::DIM)
    }

    fn table_border(&self) -> Style {
        Style::default().add_modifier(Modifier::DIM)
    }
}

/// Turn tui-markdown's raw bullet marker (`"  - "`) into the transcript's
/// compact `•` glyph while leaving ordered markers untouched.
fn style_bullet_markers(text: &mut ratatui::text::Text<'static>) {
    for line in &mut text.lines {
        for span in &mut line.spans {
            let content = span.content.to_mut();
            if let Some(index) = content.find('-') {
                let prefix = &content[..index];
                let suffix = &content[index + 1..];
                if prefix.chars().all(|ch| ch == ' ') && suffix.chars().all(|ch| ch == ' ') {
                    content.replace_range(index..index + 1, "•");
                    break;
                }
            }
            if !content.trim().is_empty() {
                break;
            }
        }
    }
}

fn is_list_marker(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed == "-" || trimmed == "*" || trimmed == "+" || trimmed == ">" || trimmed == "•" {
        return true;
    }
    if let Some(digits) = trimmed.strip_suffix('.') {
        return !digits.is_empty() && digits.chars().all(|ch| ch.is_ascii_digit());
    }
    trimmed == "[ ]" || trimmed.eq_ignore_ascii_case("[x]")
}

/// Split tui-markdown's leading list/quote indentation spans from line content.
fn split_prefix(line: Line<'static>) -> (Vec<Span<'static>>, Vec<Span<'static>>) {
    let mut prefix = Vec::new();
    let mut content = Vec::new();
    let mut in_prefix = true;
    for span in line.spans {
        if in_prefix {
            let text = span.content.as_ref();
            if text.chars().all(|ch| ch == ' ' || ch == '\t') || is_list_marker(text) {
                prefix.push(span);
                continue;
            }
            in_prefix = false;
        }
        content.push(span);
    }
    (prefix, content)
}

fn push_buf(line: &mut Vec<Span<'static>>, buf: &mut String, style: Style) {
    if !buf.is_empty() {
        line.push(Span::styled(std::mem::take(buf), style));
    }
}

fn wrap_spans(spans: Vec<Span<'static>>, width: usize) -> Vec<Vec<Span<'static>>> {
    let width = width.max(1);
    let mut lines: Vec<Vec<Span<'static>>> = Vec::new();
    let mut current: Vec<Span<'static>> = Vec::new();
    let mut column = 0usize;
    for span in spans {
        let style = span.style;
        let mut buffer = String::new();
        for ch in span.content.chars() {
            if ch == '\r' {
                continue;
            }
            if ch == '\n' {
                push_buf(&mut current, &mut buffer, style);
                lines.push(std::mem::take(&mut current));
                column = 0;
                continue;
            }
            if ch == '\t' {
                for _ in 0..4 {
                    if column >= width && column > 0 {
                        push_buf(&mut current, &mut buffer, style);
                        lines.push(std::mem::take(&mut current));
                        column = 0;
                    }
                    buffer.push(' ');
                    column += 1;
                }
                continue;
            }
            let char_width = ch.width().unwrap_or(0);
            if column + char_width > width && column > 0 {
                push_buf(&mut current, &mut buffer, style);
                lines.push(std::mem::take(&mut current));
                column = 0;
            }
            buffer.push(ch);
            column += char_width;
        }
        push_buf(&mut current, &mut buffer, style);
    }
    if !current.is_empty() || lines.is_empty() {
        lines.push(current);
    }
    lines
}

/// Render Markdown into styled Ratatui lines for the transcript.
pub fn render_markdown(
    text: &str,
    width: usize,
    first_prefix: &str,
    rest_prefix: &str,
    prefix_style: Style,
    base_style: Style,
) -> Vec<Line<'static>> {
    let outer_width = UnicodeWidthStr::width(first_prefix).max(UnicodeWidthStr::width(rest_prefix));
    let table_width = width
        .saturating_sub(outer_width)
        .max(8)
        .min(u16::MAX as usize) as u16;
    let options = Options::new(DotCodeStyleSheet)
        .table_width(table_width)
        .code_theme(BuiltinCodeTheme::Base16OceanDark);
    let rendered = tui_markdown::from_str_with_options(text, &options);
    let mut rendered: ratatui::text::Text<'static> = rendered
        .into_iter()
        .map(|line| {
            let line_style = line.style;
            Line::from(
                line.spans
                    .into_iter()
                    .map(|span| {
                        Span::styled(span.content.into_owned(), line_style.patch(span.style))
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .collect::<Vec<_>>()
        .into();
    style_bullet_markers(&mut rendered);

    let mut out: Vec<Line<'static>> = Vec::new();
    for line in rendered.lines {
        if line.spans.is_empty() {
            out.push(Line::from(""));
            continue;
        }
        let (prefix, content) = split_prefix(Line::from(
            line.spans
                .into_iter()
                .map(|span| Span::styled(span.content.into_owned(), base_style.patch(span.style)))
                .collect::<Vec<_>>(),
        ));
        let prefix_plain: String = prefix.iter().map(|span| span.content.as_ref()).collect();
        let prefix_width = UnicodeWidthStr::width(prefix_plain.as_str());
        let continuation_text: String = prefix_plain
            .chars()
            .map(|ch| if ch == '>' { '>' } else { ' ' })
            .collect();
        let continuation = if continuation_text.trim().is_empty() {
            Vec::new()
        } else {
            vec![Span::styled(
                continuation_text,
                Style::default().add_modifier(Modifier::DIM),
            )]
        };
        let content_width = width.saturating_sub(prefix_width).max(1);
        let wrapped = wrap_spans(content, content_width);
        for (chunk_index, chunk) in wrapped.into_iter().enumerate() {
            let outer = if out.is_empty() {
                first_prefix
            } else {
                rest_prefix
            };
            let mut spans = Vec::new();
            if !outer.is_empty() {
                spans.push(Span::styled(outer.to_string(), prefix_style));
            }
            if chunk_index == 0 {
                spans.extend(prefix.clone());
            } else {
                spans.extend(continuation.clone());
            }
            spans.extend(chunk);
            out.push(Line::from(spans));
        }
    }
    while out
        .last()
        .is_some_and(|line| line.spans.iter().all(|span| span.content.trim().is_empty()))
    {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn styles(text: &str, width: usize) -> Vec<Line<'static>> {
        render_markdown(text, width, "● ", "  ", Style::default(), Style::default())
    }

    fn joined_lines(lines: &[Line<'static>]) -> Vec<String> {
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
    fn headings_bold_and_inline_code_are_styled() {
        let lines = styles("## Title\n\nUse **bold** and `code`.", 80);
        let joined: String = lines
            .iter()
            .flat_map(|line| line.spans.iter().map(|span| span.content.clone()))
            .collect();
        assert!(joined.contains("Title"));
        assert!(joined.contains("bold"));
        assert!(joined.contains("code"));
        assert!(!joined.contains('`'), "inline code markers are parsed away");
        let title = lines
            .iter()
            .find(|line| line.spans.iter().any(|span| span.content.contains("Title")))
            .unwrap();
        assert!(
            title
                .spans
                .iter()
                .any(|span| span.style.add_modifier.contains(Modifier::BOLD))
        );
        assert!(
            lines
                .iter()
                .flat_map(|line| line.spans.iter())
                .any(|span| span.content == "code" && span.style.fg == Some(Color::LightCyan))
        );
        assert!(
            lines
                .iter()
                .flat_map(|line| line.spans.iter())
                .any(|span| span.content == "bold"
                    && span.style.add_modifier.contains(Modifier::BOLD))
        );
    }

    #[test]
    fn code_blocks_lists_and_quotes_render() {
        let lines = styles("- one\n- two\n\n> quoted\n\n```rust\nfn main() {}\n```", 80);
        let joined = joined_lines(&lines);
        let joined_text = joined.join("\n");
        assert!(joined_text.contains("• one"), "{joined_text}");
        assert!(joined_text.contains("• two"));
        assert!(joined_text.contains("quoted"));
        assert!(
            joined_text.contains("fn main() {}"),
            "fenced code renders without literal fence lines: {joined_text}"
        );
        let code_line = lines
            .iter()
            .find(|line| line.spans.iter().any(|span| span.content.contains("main")))
            .expect("rust code line");
        assert!(
            code_line
                .spans
                .iter()
                .any(|span| span.content == "fn" && span.style.fg.is_some()),
            "fenced language drives syntax highlighting: {code_line:?}"
        );
        assert!(styles("a\n\n---\n\nb", 80).iter().any(|line| {
            line.spans
                .iter()
                .any(|span| span.content.starts_with('─') || span.content.contains("---"))
        }));
    }

    #[test]
    fn list_item_multiblock_content_keeps_indentation_and_numbering() {
        let markdown = "1. **first**: text\n   - nested one\n   - nested two\n\n2. **second**: text\n   ```text\n   decode_ms = 1\n   ```\n   continuation paragraph\n\n3. **third**: text\n";
        let lines = styles(markdown, 100);
        let joined = joined_lines(&lines);
        let text = joined.join("\n");
        assert_eq!(
            text.matches("2. ").count(),
            1,
            "continuation paragraph must not repeat item number: {text}"
        );
        assert!(
            text.contains("3. **third**") || text.contains("3. third"),
            "{text}"
        );
        let code = joined
            .iter()
            .find(|line| line.contains("decode_ms = 1"))
            .expect("code line");
        assert!(
            code.starts_with("  "),
            "code block stays indented under list item: {code:?}\n{text}"
        );
        let continuation = joined
            .iter()
            .find(|line| line.contains("continuation paragraph"))
            .expect("continuation");
        assert!(
            continuation.starts_with("  "),
            "continuation paragraph stays indented: {continuation:?}"
        );
    }

    #[test]
    fn ordered_list_markers_are_not_repeated_on_wrapped_lines() {
        let text = format!("1. {}\n2. second item", "word ".repeat(30));
        let joined = joined_lines(&styles(&text, 32));
        assert_eq!(
            joined.iter().filter(|line| line.contains("1. ")).count(),
            1,
            "{joined:#?}"
        );
        assert!(joined.iter().any(|line| line.contains("2. second")));
        let continuation = joined
            .iter()
            .find(|line| line.contains("word") && !line.contains("1. "))
            .expect("wrapped continuation line");
        assert!(
            !continuation.trim_start().starts_with("1."),
            "{continuation:?}"
        );
    }

    #[test]
    fn long_lines_wrap_with_prefix() {
        let lines = styles(&"word ".repeat(40), 40);
        assert!(lines.len() > 1);
        assert!(lines[0].spans[0].content.contains('●'));
        assert!(lines[1].spans[0].content.contains("  "));
    }
}

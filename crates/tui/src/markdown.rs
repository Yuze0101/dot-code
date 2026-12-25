//! Small Markdown renderer for assistant transcript items.
//!
//! It supports headings, paragraphs, emphasis/strong/strikethrough, inline
//! code, fenced code blocks, links, bullet/ordered lists, block quotes,
//! horizontal rules and task markers. Tables are intentionally left as plain
//! text (pulldown-cmark table events stay disabled).
use crate::widgets;
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

#[derive(Clone, Debug)]
struct MdSpan {
    text: String,
    style: Style,
}

#[derive(Clone, Debug)]
enum MdKind {
    Text {
        prefix: String,
        continuation: String,
    },
    Code {
        language: Option<String>,
    },
    Rule,
    Blank,
}

#[derive(Clone, Debug)]
struct MdLine {
    kind: MdKind,
    spans: Vec<MdSpan>,
}

struct Builder {
    lines: Vec<MdLine>,
    current: Vec<MdSpan>,
    style_stack: Vec<Style>,
    list_stack: Vec<Option<u64>>,
    current_prefix: String,
    active_item: bool,
    quote_depth: usize,
    in_code: bool,
    code_buffer: String,
    code_language: Option<String>,
}

impl Builder {
    fn new(base_style: Style) -> Self {
        Self {
            lines: Vec::new(),
            current: Vec::new(),
            style_stack: vec![base_style],
            list_stack: Vec::new(),
            current_prefix: String::new(),
            active_item: false,
            quote_depth: 0,
            in_code: false,
            code_buffer: String::new(),
            code_language: None,
        }
    }

    fn style(&self) -> Style {
        *self.style_stack.last().unwrap_or(&Style::default())
    }

    fn push_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.current.push(MdSpan {
            text: text.to_string(),
            style: self.style(),
        });
    }

    fn text_prefixes(&self) -> (String, String) {
        let mut quote = String::new();
        for _ in 0..self.quote_depth {
            quote.push_str("│ ");
        }
        let prefix = format!("{quote}{}", self.current_prefix);
        let continuation = if self.current_prefix.is_empty() {
            quote
        } else {
            format!(
                "{quote}{}",
                " ".repeat(UnicodeWidthStr::width(self.current_prefix.as_str()))
            )
        };
        (prefix, continuation)
    }

    fn flush(&mut self, blank_after: bool) {
        if self.current.is_empty() {
            return;
        }
        let spans = std::mem::take(&mut self.current);
        let (prefix, continuation) = self.text_prefixes();
        self.lines.push(MdLine {
            kind: MdKind::Text {
                prefix,
                continuation,
            },
            spans,
        });
        if blank_after && !self.active_item {
            self.blank();
        }
    }

    fn flush_hard_break(&mut self) {
        if self.current.is_empty() {
            return;
        }
        let spans = std::mem::take(&mut self.current);
        let (prefix, continuation) = self.text_prefixes();
        self.lines.push(MdLine {
            kind: MdKind::Text {
                prefix,
                continuation,
            },
            spans,
        });
    }

    fn blank(&mut self) {
        if !self.lines.is_empty()
            && !matches!(
                self.lines.last().map(|line| &line.kind),
                Some(MdKind::Blank)
            )
        {
            self.lines.push(MdLine {
                kind: MdKind::Blank,
                spans: Vec::new(),
            });
        }
    }

    fn start_item(&mut self) {
        self.flush(false);
        let depth = self.list_stack.len();
        let marker = match self.list_stack.last_mut() {
            Some(Some(next)) => {
                let value = *next;
                *next += 1;
                format!("{value}. ")
            }
            _ => "• ".to_string(),
        };
        self.current_prefix = format!("{}{}", "  ".repeat(depth.saturating_sub(1)), marker);
        self.active_item = true;
    }

    fn end_item(&mut self) {
        self.flush(false);
        self.current_prefix.clear();
        self.active_item = false;
    }

    fn start_code(&mut self, language: Option<String>) {
        self.flush(false);
        self.in_code = true;
        self.code_buffer.clear();
        self.code_language = language;
    }

    fn end_code(&mut self) {
        self.in_code = false;
        let code = std::mem::take(&mut self.code_buffer);
        let language = self.code_language.take();
        let mut push_code = |text: &str| {
            if text.is_empty() {
                return;
            }
            self.lines.push(MdLine {
                kind: MdKind::Code {
                    language: language.clone(),
                },
                spans: vec![MdSpan {
                    text: text.to_string(),
                    style: self.style(),
                }],
            });
        };
        let trimmed = code.trim_end_matches('\n');
        if trimmed.is_empty() {
            // Keep an empty fenced block visible.
            push_code(" ");
            self.blank();
            return;
        }
        for line in trimmed.lines() {
            push_code(line);
        }
        self.blank();
    }
}

fn heading_style(level: HeadingLevel) -> Style {
    match level {
        HeadingLevel::H1 => Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
        HeadingLevel::H2 => Style::default()
            .fg(Color::Blue)
            .add_modifier(Modifier::BOLD),
        HeadingLevel::H3 => Style::default()
            .fg(Color::Magenta)
            .add_modifier(Modifier::BOLD),
        _ => Style::default().add_modifier(Modifier::BOLD),
    }
}

fn parse(text: &str, base_style: Style) -> Vec<MdLine> {
    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let parser = Parser::new_ext(text, options);
    let mut builder = Builder::new(base_style);

    for event in parser {
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => {
                    builder.flush(false);
                }
                Tag::Heading { level, .. } => {
                    builder.flush(false);
                    let next = builder.style().patch(heading_style(level));
                    builder.style_stack.push(next);
                }
                Tag::BlockQuote(_) => {
                    builder.flush(false);
                    builder.quote_depth += 1;
                }
                Tag::CodeBlock(kind) => {
                    let language = match kind {
                        CodeBlockKind::Fenced(info) => info
                            .split_whitespace()
                            .next()
                            .map(|word| word.to_ascii_lowercase())
                            .filter(|word| !word.is_empty()),
                        CodeBlockKind::Indented => None,
                    };
                    builder.start_code(language);
                }
                Tag::List(start) => {
                    builder.flush(false);
                    builder.list_stack.push(start);
                }
                Tag::Item => builder.start_item(),
                Tag::Strong => {
                    let next = builder.style().add_modifier(Modifier::BOLD);
                    builder.style_stack.push(next);
                }
                Tag::Emphasis => {
                    let next = builder.style().add_modifier(Modifier::ITALIC);
                    builder.style_stack.push(next);
                }
                Tag::Strikethrough => {
                    let next = builder.style().add_modifier(Modifier::CROSSED_OUT);
                    builder.style_stack.push(next);
                }
                Tag::Link { .. } => {
                    let next = builder
                        .style()
                        .fg(Color::LightBlue)
                        .add_modifier(Modifier::UNDERLINED);
                    builder.style_stack.push(next);
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => {
                    if builder.active_item {
                        // The item flush includes its marker.
                    } else {
                        builder.flush(true);
                    }
                }
                TagEnd::Heading(_) => {
                    builder.style_stack.pop();
                    builder.flush(true);
                }
                TagEnd::BlockQuote(_) => {
                    builder.flush(false);
                    builder.quote_depth = builder.quote_depth.saturating_sub(1);
                }
                TagEnd::CodeBlock => builder.end_code(),
                TagEnd::List(_) => {
                    builder.list_stack.pop();
                    if builder.list_stack.is_empty() {
                        builder.blank();
                    }
                }
                TagEnd::Item => builder.end_item(),
                TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough | TagEnd::Link => {
                    builder.style_stack.pop();
                }
                _ => {}
            },
            Event::Text(text) => {
                if builder.in_code {
                    builder.code_buffer.push_str(&text);
                } else {
                    let style = builder.style();
                    for (index, chunk) in text.split('\n').enumerate() {
                        if index > 0 {
                            builder.flush_hard_break();
                        }
                        if !chunk.is_empty() {
                            builder.current.push(MdSpan {
                                text: chunk.to_string(),
                                style,
                            });
                        }
                    }
                }
            }
            Event::Code(code) => {
                let style = builder
                    .style()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD);
                builder.current.push(MdSpan {
                    text: code.to_string(),
                    style,
                });
            }
            Event::SoftBreak | Event::HardBreak => {
                if builder.in_code {
                    builder.code_buffer.push('\n');
                } else {
                    builder.push_text(" ");
                }
            }
            Event::Rule => {
                builder.flush(false);
                builder.lines.push(MdLine {
                    kind: MdKind::Rule,
                    spans: Vec::new(),
                });
                builder.blank();
            }
            Event::TaskListMarker(checked) => {
                builder.push_text(if checked { "[x] " } else { "[ ] " });
            }
            Event::Html(html) | Event::InlineHtml(html) => {
                let style = builder.style().fg(Color::DarkGray);
                builder.current.push(MdSpan {
                    text: html.to_string(),
                    style,
                });
            }
            _ => {}
        }
    }
    builder.flush(false);
    while matches!(
        builder.lines.last().map(|line| &line.kind),
        Some(MdKind::Blank)
    ) {
        builder.lines.pop();
    }
    builder.lines
}

fn push_buf(line: &mut Vec<Span<'static>>, buf: &mut String, style: Style) {
    if !buf.is_empty() {
        line.push(Span::styled(std::mem::take(buf), style));
    }
}

fn wrap_spans(spans: Vec<MdSpan>, width: usize) -> Vec<Vec<Span<'static>>> {
    let width = width.max(1);
    let mut lines: Vec<Vec<Span<'static>>> = Vec::new();
    let mut current: Vec<Span<'static>> = Vec::new();
    let mut column = 0usize;
    for span in spans {
        let style = span.style;
        let mut buffer = String::new();
        for ch in span.text.chars() {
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
    let blocks = parse(text, base_style);
    let mut out: Vec<Line<'static>> = Vec::new();
    let rest_width = width
        .saturating_sub(UnicodeWidthStr::width(rest_prefix))
        .max(8);
    let dim = Style::default().fg(Color::DarkGray);

    for block in blocks {
        match block.kind {
            MdKind::Blank => {
                if !out.is_empty() && !out.last().is_some_and(|line| line.spans.is_empty()) {
                    out.push(Line::from(""));
                }
            }
            MdKind::Rule => {
                let prefix = if out.is_empty() {
                    first_prefix
                } else {
                    rest_prefix
                };
                let count = width.saturating_sub(UnicodeWidthStr::width(prefix)).max(3);
                out.push(Line::from(vec![
                    Span::styled(prefix.to_string(), prefix_style),
                    Span::styled("─".repeat(count), dim),
                ]));
            }
            MdKind::Code { language } => {
                let code_style = Style::default().fg(Color::LightCyan);
                let spans: Vec<MdSpan> = if let Some(language) = language.as_deref() {
                    block
                        .spans
                        .into_iter()
                        .flat_map(|span| {
                            widgets::highlight_code_line(&span.text, language)
                                .into_iter()
                                .map(|token| MdSpan {
                                    text: token.content.into_owned(),
                                    style: token.style,
                                })
                        })
                        .collect()
                } else {
                    block
                        .spans
                        .into_iter()
                        .map(|span| MdSpan {
                            text: span.text,
                            style: code_style,
                        })
                        .collect()
                };
                let code_width = rest_width.saturating_sub(2).max(4);
                for wrapped in wrap_spans(spans, code_width) {
                    let prefix = if out.is_empty() {
                        first_prefix
                    } else {
                        rest_prefix
                    };
                    let mut spans = vec![
                        Span::styled(prefix.to_string(), prefix_style),
                        Span::styled("│ ", dim),
                    ];
                    spans.extend(wrapped);
                    out.push(Line::from(spans));
                }
            }
            MdKind::Text {
                prefix,
                continuation,
            } => {
                let available = rest_width
                    .saturating_sub(UnicodeWidthStr::width(prefix.as_str()))
                    .max(8);
                for (index, wrapped) in wrap_spans(block.spans, available).into_iter().enumerate() {
                    let base_prefix = if out.is_empty() {
                        first_prefix
                    } else {
                        rest_prefix
                    };
                    let mut spans = vec![Span::styled(base_prefix.to_string(), prefix_style)];
                    let marker = if index == 0 { &prefix } else { &continuation };
                    if !marker.is_empty() {
                        spans.push(Span::styled(marker.clone(), dim));
                    }
                    spans.extend(wrapped);
                    out.push(Line::from(spans));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn styles(text: &str, width: usize) -> Vec<Line<'static>> {
        render_markdown(text, width, "● ", "  ", Style::default(), Style::default())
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
                .any(|span| span.content == "code" && span.style.fg == Some(Color::Yellow))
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
        let joined = lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined.contains("• one"));
        assert!(joined.contains("• two"));
        assert!(joined.contains("│ quoted"));
        assert!(joined.contains("│ fn main() {}"));
        let rust_line = lines
            .iter()
            .find(|line| line.spans.iter().any(|span| span.content.contains("main")))
            .expect("rust code line");
        assert!(
            rust_line.spans.iter().any(|span| span.content == "fn"
                && span.style.fg == Some(Color::Cyan)
                && span.style.add_modifier.contains(Modifier::BOLD)),
            "fenced language drives syntax highlighting: {rust_line:?}"
        );
        assert!(
            styles("a\n\n---\n\nb", 80)
                .iter()
                .any(|line| line.spans.iter().any(|span| span.content.starts_with('─')))
        );
    }

    #[test]
    fn ordered_list_markers_are_not_repeated_on_wrapped_lines() {
        let text = format!("1. {}\n2. second item", "word ".repeat(30));
        let lines = styles(&text, 32);
        let joined: Vec<String> = lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect();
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
        assert!(lines[0].spans[0].content.contains("●"));
        assert!(lines[1].spans[0].content.contains("  "));
    }
}

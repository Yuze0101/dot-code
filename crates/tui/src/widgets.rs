//! Small terminal visual components shared by the TUI views.
use dot_code_protocol::TablePreview;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

fn dim() -> Style {
    Style::default().add_modifier(Modifier::DIM)
}

fn keyword_style() -> Style {
    Style::default()
        .fg(Color::Cyan)
        .add_modifier(Modifier::BOLD)
}

fn string_style() -> Style {
    Style::default().fg(Color::Yellow)
}

fn number_style() -> Style {
    Style::default().fg(Color::Magenta)
}

fn comment_style() -> Style {
    Style::default().add_modifier(Modifier::DIM | Modifier::ITALIC)
}

fn normalize_language(tool: &str) -> &'static str {
    match tool.to_ascii_lowercase().as_str() {
        "js" | "jsx" | "mjs" | "javascript" => "javascript",
        "ts" | "tsx" | "typescript" => "typescript",
        "rs" | "rust" => "rust",
        "py" | "python" => "python",
        "sh" | "shell" | "zsh" | "bash" => "bash",
        "json" | "jsonc" => "json",
        "sql" => "sql",
        "c" | "h" | "cpp" | "c++" | "cc" | "cxx" | "hpp" => "c",
        "go" | "golang" => "go",
        "toml" | "yaml" | "yml" => "hash-comment",
        _ => "",
    }
}

fn keywords(tool: &str) -> &'static [&'static str] {
    match normalize_language(tool) {
        "javascript" => &[
            "const",
            "let",
            "var",
            "function",
            "return",
            "if",
            "else",
            "for",
            "of",
            "in",
            "while",
            "await",
            "async",
            "new",
            "class",
            "try",
            "catch",
            "throw",
            "true",
            "false",
            "null",
            "undefined",
            "typeof",
            "instanceof",
            "import",
            "export",
        ],
        "typescript" => &[
            "const",
            "let",
            "var",
            "function",
            "return",
            "if",
            "else",
            "for",
            "of",
            "in",
            "while",
            "await",
            "async",
            "new",
            "class",
            "try",
            "catch",
            "throw",
            "true",
            "false",
            "null",
            "undefined",
            "typeof",
            "instanceof",
            "import",
            "export",
            "interface",
            "type",
            "extends",
            "implements",
            "enum",
            "public",
            "private",
            "protected",
            "readonly",
            "namespace",
            "declare",
            "abstract",
            "as",
            "from",
        ],
        "rust" => &[
            "fn", "let", "mut", "pub", "use", "mod", "impl", "trait", "struct", "enum", "match",
            "if", "else", "for", "while", "loop", "in", "return", "async", "await", "move", "ref",
            "const", "static", "self", "Self", "super", "as", "where", "type", "dyn", "crate",
            "unsafe", "extern", "true", "false", "break", "continue",
        ],
        "python" => &[
            "def", "return", "if", "elif", "else", "for", "while", "in", "import", "from", "as",
            "class", "with", "try", "except", "finally", "raise", "pass", "break", "continue",
            "lambda", "yield", "async", "await", "True", "False", "None", "and", "or", "not", "is",
        ],
        "c" => &[
            "int",
            "char",
            "void",
            "return",
            "if",
            "else",
            "for",
            "while",
            "switch",
            "case",
            "break",
            "continue",
            "struct",
            "union",
            "enum",
            "typedef",
            "static",
            "const",
            "unsigned",
            "signed",
            "long",
            "short",
            "float",
            "double",
            "sizeof",
            "goto",
            "extern",
            "class",
            "public",
            "private",
            "protected",
            "namespace",
            "template",
            "typename",
            "using",
            "new",
            "delete",
            "nullptr",
            "true",
            "false",
            "auto",
        ],
        "go" => &[
            "package",
            "import",
            "func",
            "var",
            "const",
            "type",
            "struct",
            "interface",
            "if",
            "else",
            "for",
            "range",
            "return",
            "go",
            "defer",
            "chan",
            "map",
            "switch",
            "case",
            "break",
            "continue",
            "select",
            "nil",
            "true",
            "false",
        ],
        "json" => &["true", "false", "null"],
        "hash-comment" => &["true", "false"],
        "sql" => &[
            "SELECT",
            "FROM",
            "WHERE",
            "GROUP",
            "BY",
            "ORDER",
            "LIMIT",
            "WITH",
            "CREATE",
            "TEMP",
            "TEMPORARY",
            "TABLE",
            "VIEW",
            "AS",
            "JOIN",
            "ON",
            "COUNT",
            "SUM",
            "AVG",
            "MIN",
            "MAX",
            "INSERT",
            "UPDATE",
            "DELETE",
            "DESCRIBE",
            "SHOW",
            "TABLES",
            "COPY",
            "TO",
            "AND",
            "OR",
            "NOT",
            "NULL",
            "DISTINCT",
            "HAVING",
            "LEFT",
            "RIGHT",
            "INNER",
            "OUTER",
            "UNION",
            "ASC",
            "DESC",
            "CASE",
            "WHEN",
            "THEN",
            "END",
            "CAST",
        ],
        "bash" => &[
            "if", "then", "else", "elif", "fi", "for", "do", "done", "while", "case", "esac",
            "function", "export", "local", "return", "set", "printf", "echo", "read",
        ],
        _ => &[],
    }
}

fn is_keyword(word: &str, tool: &str) -> bool {
    let words = keywords(tool);
    if normalize_language(tool) == "sql" {
        words
            .iter()
            .any(|keyword| keyword.eq_ignore_ascii_case(word))
    } else {
        words.contains(&word)
    }
}

/// Lightweight single-line syntax highlighter for JS/SQL/Bash/JSON.
pub fn highlight_code_line(line: &str, tool: &str) -> Vec<Span<'static>> {
    let chars: Vec<char> = line.chars().collect();
    let mut spans = Vec::new();
    let mut i = 0usize;
    let mut plain = String::new();
    let flush_plain = |spans: &mut Vec<Span<'static>>, plain: &mut String| {
        if !plain.is_empty() {
            spans.push(Span::styled(std::mem::take(plain), Style::default()));
        }
    };
    while i < chars.len() {
        let ch = chars[i];
        let rest: String = chars[i..].iter().collect();
        let language = normalize_language(tool);
        let comment = match language {
            "bash" | "python" | "hash-comment" => {
                ch == '#' && (language != "bash" || i == 0 || chars[i - 1].is_whitespace())
            }
            "sql" => rest.starts_with("--") || rest.starts_with("/*"),
            "javascript" | "typescript" | "rust" | "c" | "go" => {
                rest.starts_with("//") || rest.starts_with("/*")
            }
            _ => false,
        };
        if comment {
            flush_plain(&mut spans, &mut plain);
            spans.push(Span::styled(rest, comment_style()));
            break;
        }
        if matches!(ch, '"' | '\'' | '`') {
            flush_plain(&mut spans, &mut plain);
            let quote = ch;
            let mut token = String::new();
            token.push(ch);
            i += 1;
            while i < chars.len() {
                let current = chars[i];
                token.push(current);
                i += 1;
                if current == '\\' && i < chars.len() {
                    token.push(chars[i]);
                    i += 1;
                    continue;
                }
                if current == quote {
                    break;
                }
            }
            spans.push(Span::styled(token, string_style()));
            continue;
        }
        if ch.is_ascii_digit() {
            flush_plain(&mut spans, &mut plain);
            let mut token = String::new();
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric()
                    || chars[i] == '.'
                    || chars[i] == '_'
                    || chars[i] == 'x')
            {
                token.push(chars[i]);
                i += 1;
            }
            spans.push(Span::styled(token, number_style()));
            continue;
        }
        if ch.is_alphabetic() || ch == '_' || ch == '$' {
            flush_plain(&mut spans, &mut plain);
            let mut token = String::new();
            while i < chars.len()
                && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '$')
            {
                token.push(chars[i]);
                i += 1;
            }
            if is_keyword(&token, tool) {
                spans.push(Span::styled(token, keyword_style()));
            } else {
                spans.push(Span::styled(token, Style::default()));
            }
            continue;
        }
        plain.push(ch);
        i += 1;
    }
    flush_plain(&mut spans, &mut plain);
    spans
}

/// Pretty-print JSON output when the whole output is valid JSON.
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
    output.lines().any(|line| {
        line.starts_with("@@")
            || line.starts_with("diff --git")
            || line.starts_with("+++ ")
            || line.starts_with("--- ")
    })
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
            spans
                .iter()
                .any(|span| span.style.add_modifier == Modifier::BOLD)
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

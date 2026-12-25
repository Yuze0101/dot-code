use crate::markdown::render_markdown;
use crate::state::{
    ActiveInfo, App, CachedRender, CellView, ClickAction, ClickRegion, Item, ListOverlay,
    OverlayKind, SlashCommand,
};
use crate::widgets;
use dot_code_core::edits::{FileEdit, edit_totals, merge_file_edits};
use dot_code_core::images::ImageSummary;
use dot_code_core::metrics::{format_duration, progress_bar, sparkline};
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Clear, Paragraph};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Dot-matrix brand spinner (breathing fill, Braille dots).
const SPINNER: [&str; 16] = [
    "⡀", "⡄", "⡆", "⡇", "⣇", "⣧", "⣷", "⣿", "⣿", "⣷", "⣧", "⣇", "⡇", "⡆", "⡄", "⡀",
];
/// Shade-density spinner for running cells (not brand dot-matrix).
const BLOCK_SPINNER: [&str; 8] = ["░", "▒", "▓", "█", "▓", "▒", "░", "▒"];

fn dim_style() -> Style {
    Style::default().add_modifier(Modifier::DIM)
}

fn heading_style() -> Style {
    Style::default().add_modifier(Modifier::BOLD)
}

fn accent_style() -> Style {
    Style::default()
        .fg(Color::Cyan)
        .add_modifier(Modifier::BOLD)
}

fn success_style() -> Style {
    Style::default().fg(Color::Green)
}

fn error_style() -> Style {
    Style::default().fg(Color::Red)
}

fn warn_style() -> Style {
    Style::default().fg(Color::Yellow)
}

fn selected_style() -> Style {
    Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD)
}

/// Slow moving brightness shimmer for active status text (Codex-like).
fn shimmer_line(text: &str, tick: u64) -> Vec<Span<'static>> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return Vec::new();
    }
    let span = chars.len() + 6;
    let center = (tick / 2) as isize % span as isize - 3;
    let mut spans = Vec::new();
    for (index, ch) in chars.into_iter().enumerate() {
        let distance = (index as isize - center).unsigned_abs();
        let style = if distance <= 2 {
            heading_style()
        } else {
            dim_style()
        };
        spans.push(Span::styled(ch.to_string(), style));
    }
    spans
}

fn dotted_title_line(title: &str, width: usize) -> Line<'static> {
    let label = format!(" {title} ");
    let label_width = UnicodeWidthStr::width(label.as_str());
    let remaining = width.saturating_sub(label_width + 2);
    let parts = vec![
        ("┄┄".to_string(), dim_style()),
        (label, accent_style()),
        ("┄".repeat(remaining), dim_style()),
    ];
    Line::from(fit_spans(parts, width))
}

fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    for raw in text.split('\n') {
        if raw.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        let mut used = 0usize;
        for ch in raw.chars() {
            if ch == '\r' {
                continue;
            }
            let ch_width = ch.width().unwrap_or(0);
            if used + ch_width > width && !current.is_empty() {
                lines.push(std::mem::take(&mut current));
                used = 0;
            }
            if ch == '\t' {
                current.push_str("    ");
                used += 4;
            } else {
                current.push(ch);
                used += ch_width;
            }
        }
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn truncate_display(text: &str, max: usize) -> String {
    if UnicodeWidthStr::width(text) <= max {
        return text.to_string();
    }
    let mut out = String::new();
    let mut width = 0usize;
    for ch in text.chars() {
        let w = ch.width().unwrap_or(0);
        if width + w + 1 > max {
            break;
        }
        out.push(ch);
        width += w;
    }
    out.push('…');
    out
}

fn fit_spans(parts: Vec<(String, Style)>, max_width: usize) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut used = 0usize;
    for (text, style) in parts {
        if used >= max_width {
            break;
        }
        let remaining = max_width - used;
        let width = UnicodeWidthStr::width(text.as_str());
        if width <= remaining {
            used += width;
            spans.push(Span::styled(text, style));
        } else {
            let clipped = truncate_display(&text, remaining);
            if !clipped.is_empty() {
                spans.push(Span::styled(clipped, style));
            }
            break;
        }
    }
    spans
}

fn format_tokens(tokens: u64) -> String {
    if tokens < 1000 {
        return tokens.to_string();
    }
    if tokens < 1_000_000 {
        let value = tokens as f64 / 1000.0;
        if (value.fract() * 10.0).round() == 0.0 {
            format!("{value:.0}k")
        } else {
            format!("{value:.1}k")
        }
    } else {
        let value = tokens as f64 / 1_000_000.0;
        if (value.fract() * 10.0).round() == 0.0 {
            format!("{value:.0}M")
        } else {
            format!("{value:.1}M")
        }
    }
}

fn line_text(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect::<String>()
}

fn highlight_line(line: Line<'static>, query: &str) -> Line<'static> {
    let needle = query.to_ascii_lowercase();
    if needle.is_empty() {
        return line;
    }
    let highlight = Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD);
    let mut spans = Vec::new();
    for span in line.spans {
        let text = span.content.as_ref().to_string();
        let lower = text.to_ascii_lowercase();
        let mut cursor = 0usize;
        while cursor < text.len() {
            let Some(relative) = lower[cursor..].find(&needle) else {
                break;
            };
            let start = cursor + relative;
            let end = start + needle.len();
            if start > cursor {
                spans.push(Span::styled(text[cursor..start].to_string(), span.style));
            }
            spans.push(Span::styled(text[start..end].to_string(), highlight));
            cursor = end;
        }
        if cursor < text.len() {
            spans.push(Span::styled(text[cursor..].to_string(), span.style));
        }
    }
    Line::from(spans)
}

fn hash_file_edits(edits: &[FileEdit], hasher: &mut DefaultHasher) {
    edits.len().hash(hasher);
    for edit in edits {
        edit.path.hash(hasher);
        edit.status.hash(hasher);
        edit.added.hash(hasher);
        edit.removed.hash(hasher);
        edit.diff.hash(hasher);
    }
}

fn hash_cell(cell: &CellView, spinner: &str, hasher: &mut DefaultHasher) {
    cell.call_id.hash(hasher);
    cell.tool.hash(hasher);
    cell.action.hash(hasher);
    cell.description.hash(hasher);
    cell.code.hash(hasher);
    cell.editing.hash(hasher);
    hash_file_edits(&cell.edits, hasher);
    cell.running.hash(hasher);
    cell.status.hash(hasher);
    cell.output.hash(hasher);
    cell.output_path.hash(hasher);
    cell.duration_ms.hash(hasher);
    cell.conflict.hash(hasher);
    cell.expanded.hash(hasher);
    if cell.running {
        spinner.hash(hasher);
    }
    cell.bindings.hash(hasher);
    if let Some(table) = &cell.table {
        table.columns.hash(hasher);
        table.rows.hash(hasher);
        table.total_rows.hash(hasher);
        table.total_columns.hash(hasher);
        table.cached_rows.hash(hasher);
    }
}

fn item_key(item: &Item, spinner: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    match item {
        Item::User { text, images } => {
            1u8.hash(&mut hasher);
            text.hash(&mut hasher);
            for image in images {
                image.name.hash(&mut hasher);
                image.mime.hash(&mut hasher);
                image.bytes.hash(&mut hasher);
                image.width.hash(&mut hasher);
                image.height.hash(&mut hasher);
            }
        }
        Item::Assistant(text) => {
            2u8.hash(&mut hasher);
            text.hash(&mut hasher);
        }
        Item::Reasoning { text, expanded } => {
            3u8.hash(&mut hasher);
            text.hash(&mut hasher);
            expanded.hash(&mut hasher);
        }
        Item::Notice(text) => {
            4u8.hash(&mut hasher);
            text.hash(&mut hasher);
        }
        Item::Error(text) => {
            5u8.hash(&mut hasher);
            text.hash(&mut hasher);
        }
        Item::PeerConflict(text) => {
            6u8.hash(&mut hasher);
            text.hash(&mut hasher);
        }
        Item::ContextEdited { accepted, text } => {
            7u8.hash(&mut hasher);
            accepted.hash(&mut hasher);
            text.hash(&mut hasher);
        }
        Item::Cell(cell) => {
            8u8.hash(&mut hasher);
            hash_cell(cell, spinner, &mut hasher);
        }
        Item::CellGroup { cells, collapsed } => {
            9u8.hash(&mut hasher);
            collapsed.hash(&mut hasher);
            cells.len().hash(&mut hasher);
            for cell in cells {
                hash_cell(cell, spinner, &mut hasher);
            }
        }
        Item::EditSummary { files, expanded } => {
            10u8.hash(&mut hasher);
            expanded.hash(&mut hasher);
            hash_file_edits(files, &mut hasher);
        }
        Item::TurnSummary {
            duration_ms,
            calls,
            probes,
            failures,
            files_edited,
            lines_added,
            lines_removed,
        } => {
            11u8.hash(&mut hasher);
            duration_ms.hash(&mut hasher);
            calls.hash(&mut hasher);
            probes.hash(&mut hasher);
            failures.hash(&mut hasher);
            files_edited.hash(&mut hasher);
            lines_added.hash(&mut hasher);
            lines_removed.hash(&mut hasher);
        }
    }
    hasher.finish()
}

/// Subtle card background for user turns: a fixed dark neutral reads much
/// softer than ANSI DarkGray (which follows the theme's bright-black slot) on
/// dark terminals.
const USER_MESSAGE_BG: Color = Color::Indexed(236);

fn image_chip(summary: &ImageSummary) -> String {
    let mut label = summary.name.clone();
    if summary.width > 0 && summary.height > 0 {
        label.push_str(&format!(" {}×{}", summary.width, summary.height));
    }
    if summary.bytes > 0 {
        label.push_str(&format!(" {}", format_size(summary.bytes as usize)));
    }
    if summary.resized {
        label.push_str(" · resized");
    }
    format!("◆ {label}")
}

fn push_user_card_line(
    lines: &mut Vec<Line<'static>>,
    margin: usize,
    card_width: usize,
    hpad: usize,
    bg: Style,
    content: Vec<Span<'static>>,
) {
    let used: usize = content
        .iter()
        .map(|span| UnicodeWidthStr::width(span.content.as_ref()))
        .sum();
    let pad = card_width.saturating_sub(hpad * 2 + used);
    let mut spans = vec![
        Span::styled(" ".repeat(margin), Style::default()),
        Span::styled(" ".repeat(hpad), bg),
    ];
    spans.extend(content);
    spans.push(Span::styled(" ".repeat(hpad), bg));
    spans.push(Span::styled(" ".repeat(pad), bg));
    spans.push(Span::styled(" ".repeat(margin), Style::default()));
    lines.push(Line::from(spans));
}

fn render_user_message(
    lines: &mut Vec<Line<'static>>,
    text: &str,
    images: &[ImageSummary],
    width: usize,
) {
    let bg = Style::default().bg(USER_MESSAGE_BG);
    let text_style = Style::default().bg(USER_MESSAGE_BG);
    let prefix_style = accent_style().bg(USER_MESSAGE_BG);
    let image_style = dim_style().bg(USER_MESSAGE_BG);
    let margin = usize::from(width >= 4);
    let card_width = width.saturating_sub(margin * 2).max(1);
    let hpad = 2usize.min(card_width.saturating_sub(3));
    let prefix_width = 2usize;
    let wrap_width = card_width.saturating_sub(hpad * 2 + prefix_width).max(1);
    let blank = || {
        Line::from(vec![
            Span::styled(" ".repeat(margin), Style::default()),
            Span::styled(" ".repeat(card_width), bg),
            Span::styled(" ".repeat(margin), Style::default()),
        ])
    };
    lines.push(blank());
    if !text.is_empty() {
        for (index, line) in wrap_text(text, wrap_width).into_iter().enumerate() {
            let prefix = if index == 0 { "❯ " } else { "  " };
            push_user_card_line(
                lines,
                margin,
                card_width,
                hpad,
                bg,
                vec![
                    Span::styled(
                        prefix.to_string(),
                        if index == 0 { prefix_style } else { bg },
                    ),
                    Span::styled(line, text_style),
                ],
            );
        }
    }
    for (index, image) in images.iter().enumerate() {
        let prefix = if text.is_empty() && index == 0 {
            "❯ "
        } else {
            "  "
        };
        let prefix_style = if text.is_empty() && index == 0 {
            prefix_style
        } else {
            image_style
        };
        let label = truncate_display(&image_chip(image), wrap_width);
        push_user_card_line(
            lines,
            margin,
            card_width,
            hpad,
            bg,
            vec![
                Span::styled(prefix.to_string(), prefix_style),
                Span::styled(label, image_style),
            ],
        );
    }
    lines.push(blank());
}
/// Render thinking text. Collapsed shows at most two wrapped display lines
/// followed by a clickable "+N lines" row; expanded adds a collapse row.
/// Returns the local line index of the clickable toggle row, if any.
fn render_reasoning(
    lines: &mut Vec<Line<'static>>,
    text: &str,
    expanded: bool,
    width: usize,
) -> Option<usize> {
    let style = Style::default().add_modifier(Modifier::DIM | Modifier::ITALIC);
    let mut wrapped = wrap_text(text.trim_end_matches('\n'), width.saturating_sub(2).max(8));
    while wrapped.len() > 1 && wrapped.last().is_some_and(|line| line.trim().is_empty()) {
        wrapped.pop();
    }
    let total = wrapped.len();
    if expanded {
        for (index, line) in wrapped.iter().enumerate() {
            let prefix = if index == 0 { "✻ " } else { "  " };
            lines.push(Line::from(vec![
                Span::styled(prefix.to_string(), style),
                Span::styled(line.clone(), style),
            ]));
        }
        if total > 2 {
            let local = lines.len();
            lines.push(Line::from(Span::styled("  − collapse ▴", dim_style())));
            return Some(local);
        }
        return None;
    }
    if total <= 2 {
        for (index, line) in wrapped.iter().enumerate() {
            let prefix = if index == 0 { "✻ " } else { "  " };
            lines.push(Line::from(vec![
                Span::styled(prefix.to_string(), style),
                Span::styled(line.clone(), style),
            ]));
        }
        return None;
    }
    let start = total - 2;
    for offset in 0..2 {
        let prefix = if offset == 0 { "✻ " } else { "  " };
        lines.push(Line::from(vec![
            Span::styled(prefix.to_string(), style),
            Span::styled(wrapped[start + offset].clone(), style),
        ]));
    }
    let hidden = total - 2;
    let local = lines.len();
    lines.push(Line::from(Span::styled(
        format!("  +{hidden} line{} ▸", if hidden == 1 { "" } else { "s" }),
        dim_style(),
    )));
    Some(local)
}

#[cfg(test)]
fn render_item(
    item: &Item,
    width: usize,
    spinner: &str,
    lines: &mut Vec<Line<'static>>,
    cell_headers: &mut Vec<(ClickAction, usize)>,
) {
    render_item_at(item, None, width, spinner, lines, cell_headers);
}

fn render_item_at(
    item: &Item,
    item_index: Option<usize>,
    width: usize,
    spinner: &str,
    lines: &mut Vec<Line<'static>>,
    cell_headers: &mut Vec<(ClickAction, usize)>,
) {
    let dim = dim_style();
    let normal = Style::default();
    match item {
        Item::User { text, images } => render_user_message(lines, text, images, width),
        Item::Assistant(text) => {
            lines.extend(render_markdown(
                text,
                width,
                "● ",
                "  ",
                accent_style(),
                normal,
            ));
        }
        Item::Reasoning { text, expanded } => {
            let toggle = render_reasoning(lines, text, *expanded, width);
            if let (Some(index), Some(local)) = (item_index, toggle) {
                cell_headers.push((ClickAction::ToggleReasoning(index), local));
            }
        }
        Item::EditSummary { files, expanded } => {
            let start = lines.len();
            render_edit_summary(lines, files, *expanded, width);
            if let Some(index) = item_index {
                cell_headers.push((ClickAction::ToggleEditSummary(index), start));
            }
        }
        Item::TurnSummary {
            duration_ms,
            calls,
            probes,
            failures,
            files_edited,
            lines_added,
            lines_removed,
        } => render_turn_summary(
            lines,
            *duration_ms,
            *calls,
            *probes,
            *failures,
            *files_edited,
            *lines_added,
            *lines_removed,
            width,
        ),
        Item::Cell(cell) => draw_cell(lines, cell, width, spinner, cell_headers),
        Item::CellGroup { cells, collapsed } => {
            render_cell_group(lines, cells, *collapsed, width, spinner, cell_headers);
        }
        Item::Notice(text) => {
            push_text_lines(lines, text, width, "· ", "  ", dim, dim);
        }
        Item::Error(text) => {
            push_text_lines(lines, text, width, "✗ ", "  ", error_style(), error_style());
        }
        Item::PeerConflict(text) => {
            push_text_lines(lines, text, width, "! ", "  ", warn_style(), warn_style());
        }
        Item::ContextEdited { accepted, text } => {
            let style = if *accepted {
                accent_style()
            } else {
                error_style()
            };
            push_text_lines(lines, text, width, "│ ", "  ", style, style);
        }
    }
}

fn render_edit_entry(
    lines: &mut Vec<Line<'static>>,
    edit: &FileEdit,
    width: usize,
    indent: &str,
    max_diff_lines: usize,
) {
    let path_budget = width.saturating_sub(indent.len() + 24).max(12);
    let mut parts = vec![
        (
            format!("{indent}✎ {} ", truncate_display(&edit.path, path_budget)),
            Style::default().add_modifier(Modifier::BOLD),
        ),
        (format!("+{}", edit.added), success_style()),
        (" ".to_string(), Style::default()),
        (format!("-{}", edit.removed), error_style()),
    ];
    if edit.status == "added" || edit.status == "deleted" {
        parts.push((format!(" {}", edit.status), dim_style()));
    }
    lines.push(Line::from(fit_spans(parts, width)));
    if max_diff_lines == 0 || edit.diff.trim().is_empty() {
        return;
    }
    let diff_lines: Vec<&str> = edit
        .diff
        .lines()
        .filter(|line| {
            !(line.starts_with("diff --git ")
                || line.starts_with("index ")
                || line.starts_with("--- ")
                || line.starts_with("+++ ")
                || line.starts_with("new file mode ")
                || line.starts_with("deleted file mode "))
        })
        .collect();
    let mut shown = 0usize;
    for raw in &diff_lines {
        if shown >= max_diff_lines {
            break;
        }
        let piece = truncate_display(raw, width.saturating_sub(indent.len() + 2).max(8));
        let style = widgets::diff_line_style(raw).add_modifier(Modifier::DIM);
        lines.push(Line::from(vec![
            Span::styled(format!("{indent}  "), dim_style()),
            Span::styled(piece, style),
        ]));
        shown += 1;
    }
    if diff_lines.len() > shown {
        let remaining = diff_lines.len() - shown;
        lines.push(Line::from(Span::styled(
            format!(
                "{indent}  … {remaining} more diff line{}",
                if remaining == 1 { "" } else { "s" }
            ),
            dim_style(),
        )));
    }
}

fn render_edit_summary(
    lines: &mut Vec<Line<'static>>,
    files: &[FileEdit],
    expanded: bool,
    width: usize,
) {
    let count = files.len();
    let (added, removed) = edit_totals(files);
    let parts = vec![
        (" ✎ ".to_string(), accent_style()),
        (
            format!("Edited {count} file{} ", if count == 1 { "" } else { "s" }),
            heading_style(),
        ),
        (format!("+{added}"), success_style()),
        (" ".to_string(), Style::default()),
        (format!("-{removed}"), error_style()),
        (
            format!(" {}", if expanded { "▾" } else { "▸" }),
            dim_style(),
        ),
    ];
    lines.push(Line::from(fit_spans(parts, width)));
    if expanded {
        for edit in files {
            render_edit_entry(lines, edit, width, "  ", 6);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_turn_summary(
    lines: &mut Vec<Line<'static>>,
    duration_ms: u64,
    calls: usize,
    probes: usize,
    failures: usize,
    files_edited: usize,
    lines_added: usize,
    lines_removed: usize,
    width: usize,
) {
    let dim = dim_style();
    let mut parts: Vec<(String, Style)> = vec![
        (" · ".to_string(), dim),
        (format!("Took {}", format_duration(duration_ms)), dim),
    ];
    if files_edited > 0 {
        parts.push((
            format!(
                " · edited {files_edited} file{} ",
                if files_edited == 1 { "" } else { "s" }
            ),
            dim,
        ));
        parts.push((format!("+{lines_added}"), success_style()));
        parts.push((" ".to_string(), Style::default()));
        parts.push((format!("-{lines_removed}"), error_style()));
    }
    if calls > 0 {
        parts.push((
            format!(" · {calls} call{}", if calls == 1 { "" } else { "s" }),
            dim,
        ));
    }
    if probes > 0 {
        parts.push((
            format!(" · {probes} probe{}", if probes == 1 { "" } else { "s" }),
            dim,
        ));
    }
    if failures > 0 {
        parts.push((
            format!(" · {failures} failed"),
            error_style().add_modifier(Modifier::BOLD),
        ));
    }
    lines.push(Line::from(fit_spans(parts, width)));
}

fn dot_glyph(ch: char) -> Option<[&'static str; 7]> {
    match ch {
        'D' => Some([
            "11110", "10001", "10001", "10001", "10001", "10001", "11110",
        ]),
        'O' => Some([
            "01110", "10001", "10001", "10001", "10001", "10001", "01110",
        ]),
        'T' => Some([
            "11111", "00100", "00100", "00100", "00100", "00100", "00100",
        ]),
        'C' => Some([
            "01110", "10001", "10000", "10000", "10000", "10001", "01110",
        ]),
        'E' => Some([
            "11111", "10000", "10000", "11110", "10000", "10000", "11111",
        ]),
        _ => None,
    }
}

const DOT_WORDMARK_WIDTH: usize = 50;

fn dot_wordmark_lines(width: usize) -> Option<Vec<Line<'static>>> {
    if width < DOT_WORDMARK_WIDTH {
        return None;
    }
    let word = "DOT CODE";
    let mut lines = Vec::with_capacity(7);
    for row in 0..7 {
        let mut spans = vec![Span::styled("  ", Style::default())];
        let mut first = true;
        for ch in word.chars() {
            if ch == ' ' {
                spans.push(Span::styled("   ", Style::default()));
                first = true;
                continue;
            }
            if !first {
                spans.push(Span::styled("  ", Style::default()));
            }
            first = false;
            let glyph = dot_glyph(ch)?;
            for pixel in glyph[row].chars() {
                if pixel == '1' {
                    spans.push(Span::styled("●", accent_style()));
                } else {
                    spans.push(Span::styled(" ", Style::default()));
                }
            }
        }
        lines.push(Line::from(spans));
    }
    Some(lines)
}

fn render_welcome(app: &App, width: usize) -> Vec<Line<'static>> {
    let dim = dim_style();
    let mut lines = Vec::new();
    lines.push(Line::from(""));
    if let Some(logo) = dot_wordmark_lines(width) {
        lines.extend(logo);
    } else {
        lines.push(Line::from(Span::styled("  Dot Code", accent_style())));
    }
    lines.push(Line::from(""));
    // Brand-only dot wave tagline (animated while the transcript is empty).
    let phase = (app.tick as usize / 2) % 7;
    let mut tagline = vec![Span::styled("  ", Style::default())];
    for index in 0..7 {
        if index > 0 {
            tagline.push(Span::styled(" ", Style::default()));
        }
        if index == phase {
            tagline.push(Span::styled("●", accent_style()));
        } else {
            tagline.push(Span::styled("·", dim_style()));
        }
    }
    tagline.push(Span::styled("   Freehand-style coding agent", dim_style()));
    lines.push(Line::from(tagline));
    lines.push(Line::from(""));
    lines.push(Line::from(""));
    if let Some(info) = &app.info {
        let name = info
            .name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(|name| format!(" @{name}"))
            .unwrap_or_default();
        let role = info
            .role
            .as_deref()
            .map(str::trim)
            .filter(|role| !role.is_empty())
            .map(|role| format!(" · {role}"))
            .unwrap_or_default();
        lines.push(Line::from(vec![
            Span::styled("  session    ", dim),
            Span::styled(format!("{}{}{}", info.title, name, role), heading_style()),
        ]));
        lines.push(Line::from(vec![
            Span::styled("  workspace  ", dim),
            Span::styled(
                truncate_display(&info.cwd.display().to_string(), width.saturating_sub(16)),
                Style::default(),
            ),
        ]));
        let model = app
            .current_model()
            .unwrap_or_else(|| "no model".to_string());
        let effort = app.current_effort().unwrap_or_else(|| "auto".to_string());
        lines.push(Line::from(vec![
            Span::styled("  model      ", dim),
            Span::styled(truncate_display(&model, 42), Style::default()),
            Span::styled(" · mode ", dim),
            Span::styled(info.tool.clone(), accent_style()),
            Span::styled(" · effort ", dim),
            Span::styled(effort, Style::default()),
        ]));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled("  Start", heading_style())));
    lines.push(Line::from(""));
    lines.push(Line::from(
        "  Type a request and press Enter · type / for commands",
    ));
    lines.push(Line::from(
        "  F2 model · F3 effort · F4 code mode · Ctrl+F find · Ctrl+O cells · Ctrl+R reasoning",
    ));
    lines.push(Line::from(
        "  Mouse: click a cell/reasoning header to toggle · wheel scrolls",
    ));
    lines.push(Line::from(""));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "  Recent sessions",
        heading_style(),
    )));
    let recent: Vec<&dot_code_host::SessionMeta> = app
        .sessions
        .iter()
        .filter(|meta| !meta.archived)
        .take(5)
        .collect();
    if recent.is_empty() {
        lines.push(Line::from(Span::styled("  no saved sessions yet", dim)));
    } else {
        for meta in recent {
            let short: String = meta.id.chars().take(8).collect();
            let mut meta_line = format!("  · {}  ({short}) · {}", meta.title, meta.tool);
            if let Some(name) = meta
                .name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty())
            {
                meta_line.push_str(&format!(" · @{name}"));
            }
            lines.push(Line::from(vec![Span::styled(
                truncate_display(&meta_line, width.saturating_sub(2)),
                Style::default(),
            )]));
        }
    }
    lines.push(Line::from(""));
    lines
}

fn push_text_lines(
    lines: &mut Vec<Line<'static>>,
    text: &str,
    width: usize,
    first_prefix: &str,
    rest_prefix: &str,
    style: Style,
    prefix_style: Style,
) {
    let prefix_width =
        UnicodeWidthStr::width(first_prefix).max(UnicodeWidthStr::width(rest_prefix));
    let wrapped = wrap_text(text, width.saturating_sub(prefix_width).max(8));
    for (index, line) in wrapped.into_iter().enumerate() {
        let prefix = if index == 0 {
            first_prefix
        } else {
            rest_prefix
        };
        lines.push(Line::from(vec![
            Span::styled(prefix.to_string(), prefix_style),
            Span::styled(line, style),
        ]));
    }
}

fn composer_attachment_lines(app: &App, width: usize) -> Vec<Line<'static>> {
    if app.attachments.is_empty() {
        return Vec::new();
    }
    let dim = dim_style();
    let mut combined = String::new();
    for (index, image) in app.attachments.iter().enumerate() {
        if index > 0 {
            combined.push_str("  ");
        }
        combined.push_str(&image_chip(&image.summary()));
    }
    wrap_text(&combined, width.saturating_sub(2).max(8))
        .into_iter()
        .map(|line| {
            Line::from(vec![
                Span::styled(" ", Style::default()),
                Span::styled(line, dim),
            ])
        })
        .collect()
}

pub fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    app.click_regions.clear();
    let attachment_lines = composer_attachment_lines(app, area.width as usize);
    let composer_height = 4 + attachment_lines.len() as u16;
    let status_height = if app.running.is_some() { 1 } else { 0 };
    let chunks = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(3),
        Constraint::Length(status_height),
        Constraint::Length(1),
        Constraint::Length(composer_height),
        Constraint::Length(1),
    ])
    .split(area);
    draw_header(frame, chunks[0], app);
    draw_transcript(frame, chunks[1], app);
    if status_height > 0 {
        draw_status_line(frame, chunks[2], app);
    }
    draw_near_input_info(frame, chunks[3], app);
    draw_composer(frame, chunks[4], app, &attachment_lines);
    draw_footer(frame, chunks[5], app);
    if app.picker.is_some() {
        draw_picker(frame, area, app);
    } else if app.active_overlay().is_some() {
        draw_list_overlay(frame, area, app);
    } else if let Some(matches) = app.slash_palette() {
        if !matches.is_empty() {
            draw_slash_palette(frame, chunks[4], area, app, &matches);
        }
    }
    capture_screen(frame, app);
}

fn screen_row(buffer: &Buffer, area: Rect, y: u16) -> Vec<String> {
    let mut row = Vec::with_capacity(area.width as usize);
    let mut x = area.left();
    while x < area.right() {
        let symbol = buffer[(x, y)].symbol().to_string();
        let width = UnicodeWidthStr::width(symbol.as_str()).max(1) as u16;
        row.push(symbol);
        let mut skipped = 1u16;
        while skipped < width && x + skipped < area.right() {
            // Hidden continuation cell of a wide glyph.
            row.push(String::new());
            skipped += 1;
        }
        x += skipped;
    }
    row
}

fn capture_screen(frame: &mut Frame, app: &mut App) {
    let buffer = frame.buffer_mut();
    let area = buffer.area;
    let mut rows = Vec::with_capacity(area.height as usize);
    for y in area.top()..area.bottom() {
        rows.push(screen_row(buffer, area, y));
    }
    app.screen_cells = rows;
    let Some(selection) = app.selection else {
        return;
    };
    let (ar, ac) = (selection.anchor.1, selection.anchor.0);
    let (cr, cc) = (selection.cursor.1, selection.cursor.0);
    let ((sr, sc), (er, ec)) = if (ar, ac) <= (cr, cc) {
        ((ar, ac), (cr, cc))
    } else {
        ((cr, cc), (ar, ac))
    };
    let max_row = area.height.saturating_sub(1) as usize;
    let sr = (sr as usize).min(max_row);
    let er = (er as usize).min(max_row);
    for row in sr..=er {
        let y = area.top() + row as u16;
        if y >= area.bottom() {
            break;
        }
        let max_col = area.width.saturating_sub(1);
        let start = if row == sr { sc } else { 0 }.min(max_col) as usize;
        let end = if row == er { ec } else { max_col }.min(max_col) as usize;
        for col in start..=end {
            let x = area.left() + col as u16;
            if x < area.right() {
                buffer[(x, y)].set_style(Style::default().add_modifier(Modifier::REVERSED));
            }
        }
    }
}

fn running_verb(app: &App, secs: u64) -> String {
    if app.status == "thinking" {
        let words = ["Thinking…", "Dotting…", "Pondering…", "Weaving…"];
        words[(secs / 5) as usize % words.len()].to_string()
    } else if let Some(mode) = app.status.strip_suffix(" eval") {
        format!("Running {mode}…")
    } else if let Some(mode) = app.status.strip_suffix(" inspect") {
        format!("Inspecting {mode}…")
    } else if app.status == "idle" {
        "Working…".to_string()
    } else {
        format!("{}…", app.status)
    }
}

const BRAND_NAME: &str = "dot-code";

fn header_parts(info: Option<&ActiveInfo>, left_width: usize) -> Vec<(String, Style)> {
    let title = info.map(|info| info.title.as_str()).unwrap_or("no session");
    let title_budget = left_width.saturating_sub(28).clamp(8, 56);
    let title = truncate_display(title.trim(), title_budget);
    let mut parts = vec![(" ⠿ dot-code ".to_string(), accent_style())];
    // The default title is the workspace basename, so skip segments that repeat
    // the brand badge or each other to keep the header calm.
    let title_is_redundant = title.is_empty() || title == BRAND_NAME;
    if !title_is_redundant {
        parts.push((format!(" {title} "), heading_style()));
    }
    if let Some(name) = info
        .and_then(|info| info.name.as_deref())
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        parts.push((format!("@{name} "), accent_style()));
    }
    if let Some(info) = info {
        let cwd = info
            .cwd
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("workspace");
        let mut meta: Vec<String> = Vec::new();
        if !cwd.is_empty() && cwd != BRAND_NAME && cwd != title {
            meta.push(cwd.to_string());
        }
        let short_id: String = info.session_id.chars().take(8).collect();
        if !short_id.is_empty() {
            meta.push(short_id);
        }
        if !meta.is_empty() {
            parts.push((format!("· {} ", meta.join(" · ")), dim_style()));
        }
    }
    parts
}

fn draw_header(frame: &mut Frame, area: Rect, app: &App) {
    let (status_text, status_spans) = if app.running.is_some() {
        (String::new(), Vec::new())
    } else {
        let status_style = match app.status.as_str() {
            "error" => error_style(),
            "cancelled" => warn_style(),
            "idle" | "completed" => success_style(),
            _ => accent_style(),
        };
        let plain = format!("{} ", app.status);
        (
            plain.clone(),
            vec![Span::styled(
                plain,
                status_style.add_modifier(Modifier::BOLD),
            )],
        )
    };
    let right_width = UnicodeWidthStr::width(status_text.as_str()).min(area.width as usize) as u16;
    let cols =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(right_width)]).split(area);
    let left_width = cols[0].width as usize;
    let parts = header_parts(app.info.as_ref(), left_width);
    frame.render_widget(
        Paragraph::new(Line::from(fit_spans(parts, left_width))),
        cols[0],
    );
    if right_width > 0 {
        frame.render_widget(
            Paragraph::new(Line::from(status_spans)).alignment(Alignment::Right),
            cols[1],
        );
    }
}

fn draw_status_line(frame: &mut Frame, area: Rect, app: &App) {
    let Some(running) = &app.running else {
        return;
    };
    let secs = running.started.elapsed().as_secs();
    let elapsed = running.started.elapsed().as_secs_f64().max(0.001);
    let token_rate = app.output_tokens as f64 / elapsed;
    let verb = running_verb(app, secs);
    let spinner = SPINNER[(app.tick as usize) % SPINNER.len()];
    let mut spans = vec![Span::styled(format!(" {spinner} "), accent_style())];
    spans.extend(shimmer_line(&verb, app.tick));
    spans.push(Span::styled(
        format!(
            " · {secs}s · ↓ {} tokens · {:.1} tok/s",
            format_tokens(app.output_tokens),
            token_rate
        ),
        dim_style(),
    ));
    let width = area.width as usize;
    let plain = format!(
        " {spinner} {verb} · {secs}s · ↓ {} tokens · {:.1} tok/s",
        format_tokens(app.output_tokens),
        token_rate
    );
    let spans = if UnicodeWidthStr::width(plain.as_str()) > width {
        // Drop token count on narrow panes but keep the shimmering verb.
        let mut parts = vec![Span::styled(format!(" {spinner} "), accent_style())];
        parts.extend(shimmer_line(&verb, app.tick));
        parts.push(Span::styled(
            format!(" · {secs}s · {:.1} tok/s", token_rate),
            dim_style(),
        ));
        parts
    } else {
        spans
    };
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn draw_transcript(frame: &mut Frame, area: Rect, app: &mut App) {
    let width = area.width.saturating_sub(2) as usize;
    let spinner = SPINNER[(app.tick as usize) % SPINNER.len()];

    let mut old_entries = std::mem::take(&mut app.render_cache.entries);
    if app.render_cache.width != width {
        old_entries.clear();
        app.render_cache.width = width;
    }
    let mut old_slots: Vec<Option<CachedRender>> = old_entries.into_iter().map(Some).collect();
    let mut entries: Vec<CachedRender> = Vec::with_capacity(app.items.len());
    for (index, item) in app.items.iter().enumerate() {
        let key = item_key(item, spinner);
        let reused = old_slots
            .get_mut(index)
            .and_then(|slot| slot.take())
            .filter(|entry| entry.key == key);
        let entry = match reused {
            Some(entry) => entry,
            None => {
                let mut lines = Vec::new();
                let mut cell_headers = Vec::new();
                render_item_at(
                    item,
                    Some(index),
                    width,
                    spinner,
                    &mut lines,
                    &mut cell_headers,
                );
                if index > 0 && matches!(item, Item::User { .. }) {
                    lines.insert(0, Line::from(""));
                }
                lines.push(Line::from(""));
                CachedRender {
                    key,
                    lines,
                    cell_headers,
                }
            }
        };
        entries.push(entry);
    }

    let intro = if app.items.is_empty() {
        render_welcome(app, width)
    } else {
        Vec::new()
    };
    let content_lines: usize = if app.items.is_empty() {
        intro.len()
    } else {
        entries.iter().map(|entry| entry.lines.len()).sum()
    };

    let height = area.height as usize;
    let max_scroll = content_lines.saturating_sub(height);
    app.max_scroll = max_scroll;
    if app.auto_scroll {
        app.scroll = max_scroll;
        app.unseen_lines = 0;
    } else {
        app.scroll = app.scroll.min(max_scroll);
        if content_lines > app.last_total_lines {
            app.unseen_lines += content_lines - app.last_total_lines;
        }
    }
    app.last_total_lines = content_lines;

    let mut jump_to = None;
    if let Some(search) = app.search.as_mut() {
        if search.query.trim().is_empty() {
            search.matches.clear();
            search.selected = 0;
        } else {
            let needle = search.query.to_ascii_lowercase();
            search.matches.clear();
            let mut line_index = 0usize;
            if app.items.is_empty() {
                for line in &intro {
                    if line_text(line).to_ascii_lowercase().contains(&needle) {
                        search.matches.push(line_index);
                    }
                    line_index += 1;
                }
            }
            for entry in &entries {
                for line in &entry.lines {
                    if line_text(line).to_ascii_lowercase().contains(&needle) {
                        search.matches.push(line_index);
                    }
                    line_index += 1;
                }
            }
            if search.matches.is_empty() {
                search.selected = 0;
            } else {
                search.selected = search.selected.min(search.matches.len() - 1);
            }
            if search.pending_scroll {
                if let Some(&target) = search.matches.get(search.selected) {
                    jump_to = Some(target);
                }
                search.pending_scroll = false;
            }
        }
    }
    if let Some(target) = jump_to {
        app.auto_scroll = false;
        app.scroll = target.saturating_sub(height / 2).min(max_scroll);
    }

    let visible_start = app.scroll;
    let visible_end = (app.scroll + height).min(content_lines);
    let mut visible: Vec<Line<'static>> = Vec::new();
    if app.items.is_empty() {
        for (index, line) in intro.iter().enumerate() {
            if index >= visible_start && index < visible_end {
                visible.push(line.clone());
            }
        }
    } else {
        let mut offset = 0usize;
        for entry in entries.iter() {
            let entry_end = offset + entry.lines.len();
            if entry_end > visible_start && offset < visible_end {
                for (local_index, line) in entry.lines.iter().enumerate() {
                    let global = offset + local_index;
                    if global >= visible_start && global < visible_end {
                        visible.push(line.clone());
                    }
                }
            }
            for (action, local_index) in &entry.cell_headers {
                let global = offset + *local_index;
                if global >= visible_start && global < visible_end {
                    let y = area.y + (global - visible_start) as u16;
                    app.click_regions.push(ClickRegion {
                        rect: Rect::new(area.x, y, area.width.saturating_sub(1), 1),
                        action: action.clone(),
                    });
                }
            }
            offset = entry_end;
            if offset >= visible_end {
                break;
            }
        }
    }

    if app.running.is_some()
        && matches!(app.items.last(), Some(Item::Assistant(_)))
        && visible_end >= content_lines.saturating_sub(1)
    {
        if let Some(line) = visible
            .iter_mut()
            .rev()
            .find(|line| !line_text(line).trim().is_empty())
        {
            let (glyph, style) = match app.tick % 3 {
                0 => ("·", dim_style()),
                1 => ("•", accent_style()),
                _ => ("●", accent_style()),
            };
            line.spans.push(Span::styled(format!(" {glyph}"), style));
        }
    }

    let search_query = app
        .search
        .as_ref()
        .map(|search| search.query.clone())
        .unwrap_or_default();
    if !search_query.trim().is_empty() {
        for line in &mut visible {
            *line = highlight_line(line.clone(), &search_query);
        }
    }
    frame.render_widget(Paragraph::new(Text::from(visible)), area);
    draw_scrollbar(frame, area, app.scroll, app.max_scroll, content_lines);
    if !app.auto_scroll && app.unseen_lines > 0 {
        draw_new_output_marker(frame, area, app.unseen_lines, &mut app.click_regions);
    }
    app.render_cache.entries = entries;
}

fn draw_scrollbar(
    frame: &mut Frame,
    area: Rect,
    scroll: usize,
    max_scroll: usize,
    total_lines: usize,
) {
    if max_scroll == 0 || area.height < 2 || area.width == 0 {
        return;
    }
    let height = area.height as usize;
    let thumb_height = (height * height / total_lines.max(1)).clamp(1, height);
    let thumb_top = if max_scroll == 0 {
        0
    } else {
        scroll * (height - thumb_height) / max_scroll
    };
    let x = area.x + area.width.saturating_sub(1);
    for row in 0..height {
        let in_thumb = row >= thumb_top && row < thumb_top + thumb_height;
        let (glyph, style) = if in_thumb {
            ("█", accent_style())
        } else {
            ("│", dim_style())
        };
        let rect = Rect::new(x, area.y + row as u16, 1, 1);
        frame.render_widget(Paragraph::new(Line::from(Span::styled(glyph, style))), rect);
    }
}

fn draw_new_output_marker(
    frame: &mut Frame,
    area: Rect,
    unseen: usize,
    click_regions: &mut Vec<ClickRegion>,
) {
    if area.width < 22 || area.height == 0 {
        return;
    }
    let label = format!(
        " ↓ {unseen} new line{} ",
        if unseen == 1 { "" } else { "s" }
    );
    let width = UnicodeWidthStr::width(label.as_str()).min(area.width as usize) as u16;
    let rect = Rect::new(
        area.x + area.width.saturating_sub(width + 1),
        area.y + area.height.saturating_sub(1),
        width,
        1,
    );
    frame.render_widget(Clear, rect);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            label,
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::REVERSED | Modifier::BOLD),
        ))),
        rect,
    );
    click_regions.push(ClickRegion {
        rect,
        action: ClickAction::FollowBottom,
    });
}

fn dim_span(mut span: Span<'static>) -> Span<'static> {
    span.style = span.style.add_modifier(Modifier::DIM);
    span
}

fn dim_line(line: Line<'static>) -> Line<'static> {
    Line::from(line.spans.into_iter().map(dim_span).collect::<Vec<_>>())
}

fn format_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes}B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1}KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1}MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn render_cell_group(
    lines: &mut Vec<Line<'static>>,
    cells: &[CellView],
    collapsed: bool,
    width: usize,
    spinner: &str,
    cell_headers: &mut Vec<(ClickAction, usize)>,
) {
    let Some(first) = cells.first() else {
        return;
    };
    let running = cells.iter().any(|cell| cell.running);
    let conflicts = cells.iter().filter(|cell| cell.conflict).count();
    let failures = cells
        .iter()
        .filter(|cell| !cell.running && !cell.conflict && cell.status != 0)
        .count();
    let (marker, base_style) = if running {
        let frame = SPINNER
            .iter()
            .position(|glyph| *glyph == spinner)
            .unwrap_or(0);
        (
            BLOCK_SPINNER[frame % BLOCK_SPINNER.len()].to_string(),
            accent_style(),
        )
    } else if conflicts > 0 {
        ("!".to_string(), warn_style())
    } else if failures > 0 {
        ("✗".to_string(), error_style())
    } else {
        ("✓".to_string(), success_style())
    };
    let header_style = base_style.add_modifier(Modifier::BOLD);
    let same_tool = cells.iter().all(|cell| cell.tool == first.tool);
    let tool_label = if same_tool {
        format!("{} ×{}", first.tool, cells.len())
    } else {
        format!("{} calls", cells.len())
    };
    let mut header_parts: Vec<(String, Style)> = vec![
        (format!(" {marker} "), header_style),
        (tool_label, header_style),
    ];
    let summary = cells
        .iter()
        .map(|cell| cell.description.trim())
        .find(|description| !description.is_empty());
    if let Some(summary) = summary {
        header_parts.push((format!(" · {summary}"), dim_style()));
    }
    if running {
        let frame = SPINNER
            .iter()
            .position(|glyph| *glyph == spinner)
            .unwrap_or(0);
        let dots = "·".repeat(1 + frame % 3);
        header_parts.push((format!(" · working{dots}"), dim_style()));
    } else {
        let total_ms: u64 = cells.iter().map(|cell| cell.duration_ms).sum();
        header_parts.push((format!(" · {total_ms}ms"), dim_style()));
        let merged_edits = merge_file_edits(cells.iter().flat_map(|cell| cell.edits.iter()));
        if !merged_edits.is_empty() {
            let (added, removed) = edit_totals(&merged_edits);
            header_parts.push((
                format!(
                    " · ✎ {} file{} (+{added} -{removed})",
                    merged_edits.len(),
                    if merged_edits.len() == 1 { "" } else { "s" }
                ),
                dim_style(),
            ));
        }
        if failures > 0 {
            header_parts.push((
                format!(" · {failures} failed"),
                error_style().add_modifier(Modifier::BOLD),
            ));
        }
        if conflicts > 0 {
            header_parts.push((
                format!(" · {conflicts} conflict"),
                warn_style().add_modifier(Modifier::BOLD),
            ));
        }
    }
    header_parts.push((
        format!(" · {}", if collapsed { "▸" } else { "▾" }),
        dim_style(),
    ));
    cell_headers.push((
        ClickAction::ToggleCellGroup(first.call_id.clone()),
        lines.len(),
    ));
    lines.push(Line::from(fit_spans(header_parts, width)));
    if !collapsed {
        for cell in cells {
            let before = lines.len();
            draw_cell(lines, cell, width.saturating_sub(2), spinner, cell_headers);
            for line in &mut lines[before..] {
                line.spans.insert(0, Span::styled("  ", dim_style()));
            }
        }
    }
}

fn draw_cell(
    lines: &mut Vec<Line<'static>>,
    cell: &CellView,
    width: usize,
    spinner: &str,
    cell_headers: &mut Vec<(ClickAction, usize)>,
) {
    let subtle_action = matches!(cell.action.as_str(), "inspect" | "stack" | "pop" | "help");
    let (marker, base_style) = if cell.running {
        let frame = SPINNER
            .iter()
            .position(|glyph| *glyph == spinner)
            .unwrap_or(0);
        (
            BLOCK_SPINNER[frame % BLOCK_SPINNER.len()].to_string(),
            accent_style(),
        )
    } else if cell.conflict {
        ("!".to_string(), warn_style())
    } else if cell.status != 0 {
        ("✗".to_string(), error_style())
    } else if subtle_action {
        let glyph = match cell.action.as_str() {
            "inspect" => "◇",
            "stack" => "≡",
            "pop" => "↩",
            "help" => "?",
            _ => "·",
        };
        (glyph.to_string(), dim_style())
    } else {
        ("✓".to_string(), success_style())
    };
    let header_style = base_style.add_modifier(Modifier::BOLD);
    let mut header_parts: Vec<(String, Style)> = vec![
        (format!(" {marker} "), header_style),
        (format!("{} · {}", cell.tool, cell.action), header_style),
    ];
    if !cell.description.trim().is_empty() {
        header_parts.push((format!(" · {}", cell.description.trim()), dim_style()));
    }
    if cell.running {
        let frame = SPINNER
            .iter()
            .position(|glyph| *glyph == spinner)
            .unwrap_or(0);
        let dots = "·".repeat(1 + frame % 3);
        header_parts.push((format!(" · working{dots}"), dim_style()));
        if !cell.editing.is_empty() {
            let label = if cell.editing.len() == 1 {
                truncate_display(&cell.editing[0], 32)
            } else {
                format!("{} files", cell.editing.len())
            };
            header_parts.push((format!(" · ✎ {label}"), dim_style()));
        }
    } else {
        header_parts.push((format!(" · {}ms", cell.duration_ms), dim_style()));
        if cell.status != 0 {
            header_parts.push((
                format!(" · status {}", cell.status),
                error_style().add_modifier(Modifier::BOLD),
            ));
        }
        if !cell.edits.is_empty() {
            let (added, removed) = edit_totals(&cell.edits);
            let label = if cell.edits.len() == 1 {
                format!(
                    "✎ {} (+{added} -{removed})",
                    truncate_display(&cell.edits[0].path, 36)
                )
            } else {
                format!("✎ {} files (+{added} -{removed})", cell.edits.len())
            };
            header_parts.push((format!(" · {label}"), dim_style()));
        } else {
            let (added, removed) = widgets::diff_stats(&cell.output);
            if added > 0 || removed > 0 {
                header_parts.push((format!(" · +{added}/-{removed}"), dim_style()));
            }
        }
        if cell.output.len() >= 1024 {
            header_parts.push((
                format!(" · {}", format_size(cell.output.len())),
                dim_style(),
            ));
        }
    }
    header_parts.push((
        format!(" · {}", if cell.expanded { "▾" } else { "▸" }),
        dim_style(),
    ));
    cell_headers.push((ClickAction::ToggleCell(cell.call_id.clone()), lines.len()));
    lines.push(Line::from(fit_spans(header_parts, width)));
    let output_style = if cell.status == 0 {
        dim_style()
    } else {
        error_style()
    };
    if cell.expanded {
        if !cell.code.trim().is_empty() {
            let code_lines = wrap_text(&cell.code, width.saturating_sub(6).max(8));
            for line in code_lines.into_iter().take(80) {
                let mut spans = vec![Span::styled("   ", dim_style())];
                spans.extend(
                    widgets::highlight_code_line(&line, &cell.tool)
                        .into_iter()
                        .map(dim_span),
                );
                lines.push(Line::from(spans));
            }
        }
        for edit in &cell.edits {
            render_edit_entry(lines, edit, width, "   ", 8);
        }
        let output = if cell.output.is_empty() && cell.running {
            "…".to_string()
        } else {
            cell.output.clone()
        };
        let pretty = widgets::pretty_json_output(&output);
        let is_json = pretty.is_some();
        let rendered = pretty.unwrap_or(output);
        let is_diff = widgets::is_diff_output(&rendered);
        let wrap_width = width.saturating_sub(6).max(8);
        let mut shown = 0usize;
        for raw in rendered.lines() {
            let pieces = wrap_text(raw, wrap_width);
            for piece in pieces {
                if shown >= 160 {
                    break;
                }
                let mut spans = vec![Span::styled("   ", dim_style())];
                if is_diff {
                    let style = if cell.status == 0 {
                        widgets::diff_line_style(raw).add_modifier(Modifier::DIM)
                    } else {
                        widgets::diff_line_style(raw)
                    };
                    spans.push(Span::styled(piece, style));
                } else if is_json {
                    spans.extend(
                        widgets::highlight_code_line(&piece, "json")
                            .into_iter()
                            .map(dim_span),
                    );
                } else {
                    spans.push(Span::styled(piece, output_style));
                }
                lines.push(Line::from(spans));
                shown += 1;
            }
            if shown >= 160 {
                break;
            }
        }
        if rendered.lines().count() > 160 {
            lines.push(Line::from(Span::styled(
                format!("   │ … {} more lines", rendered.lines().count() - 160),
                dim_style(),
            )));
        }
        if let Some(table) = &cell.table {
            lines.extend(widgets::table_lines(table).into_iter().map(dim_line));
            lines.push(Line::from(Span::styled(
                format!(
                    "   {} row{} total",
                    table.total_rows,
                    if table.total_rows == 1 { "" } else { "s" }
                ),
                dim_style(),
            )));
        }
        if !cell.output_path.is_empty() {
            lines.push(Line::from(Span::styled(
                format!("   ⤷ {}", cell.output_path),
                dim_style(),
            )));
        }
    }
}

fn draw_composer(frame: &mut Frame, area: Rect, app: &mut App, attachments: &[Line<'static>]) {
    let attachment_count = attachments.len() as u16;
    let area = if attachment_count > 0 {
        frame.render_widget(
            Paragraph::new(Text::from(attachments.to_vec())),
            Rect::new(area.x, area.y, area.width, attachment_count),
        );
        Rect::new(
            area.x,
            area.y + attachment_count,
            area.width,
            area.height.saturating_sub(attachment_count),
        )
    } else {
        area
    };
    let text = app.composer_text();
    let inner_height = area.height.saturating_sub(1) as usize;
    let wrap_width = area.width.saturating_sub(3).max(4) as usize;
    let wrapped = wrap_text(&text, wrap_width);
    let start = wrapped.len().saturating_sub(inner_height);
    let rule_rect = Rect::new(area.x, area.y, area.width, 1);
    if !text.is_empty() && wrapped.len() > inner_height {
        let info = format!(
            " lines {}-{}/{} ",
            start + 1,
            (start + inner_height).min(wrapped.len()),
            wrapped.len()
        );
        let info_width = UnicodeWidthStr::width(info.as_str());
        let rule_width = (area.width as usize).saturating_sub(info_width);
        let parts = vec![("┄".repeat(rule_width), dim_style()), (info, dim_style())];
        frame.render_widget(
            Paragraph::new(Line::from(fit_spans(parts, area.width as usize))),
            rule_rect,
        );
    } else {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "┄".repeat(area.width as usize),
                dim_style(),
            ))),
            rule_rect,
        );
    }
    let input = Rect::new(
        area.x,
        area.y + 1,
        area.width,
        area.height.saturating_sub(1),
    );
    if input.height == 0 || input.width == 0 {
        return;
    }
    let height = input.height as usize;
    let mut lines: Vec<Line> = Vec::new();
    if app.composer.is_empty() {
        let placeholder = if app.running.is_some() {
            "queued follow-up… Esc/Ctrl+C to interrupt"
        } else {
            "Ask the agent, or type / for commands"
        };
        lines.push(Line::from(vec![
            Span::styled(" ❯ ", accent_style()),
            Span::styled(placeholder.to_string(), dim_style()),
        ]));
    } else {
        for (offset, line) in wrapped.iter().skip(start).take(height).enumerate() {
            let is_first = start + offset == 0;
            let prefix = if is_first { " ❯ " } else { "   " };
            lines.push(Line::from(vec![
                Span::styled(
                    prefix.to_string(),
                    if is_first {
                        accent_style()
                    } else {
                        dim_style()
                    },
                ),
                Span::styled(line.clone(), Style::default()),
            ]));
        }
    }
    frame.render_widget(Paragraph::new(Text::from(lines)), input);
    let prefix: String = app.composer.iter().take(app.composer_cursor).collect();
    let cursor_lines = wrap_text(&prefix, wrap_width.max(4));
    let cursor_row = start + cursor_lines.len().saturating_sub(1);
    if cursor_row < height {
        let last = cursor_lines.last().cloned().unwrap_or_default();
        let col = (3 + UnicodeWidthStr::width(last.as_str()))
            .min(input.width.saturating_sub(1) as usize) as u16;
        frame.set_cursor_position((input.x + col, input.y + cursor_row as u16));
    }
}

fn draw_footer(frame: &mut Frame, area: Rect, app: &App) {
    let width = area.width as usize;
    let dim = dim_style();
    if let Some(search) = &app.search {
        let total = search.matches.len();
        let current = if total == 0 { 0 } else { search.selected + 1 };
        let query = truncate_display(&search.query, width.saturating_sub(58).max(10));
        let parts = vec![
            (" Find: ".to_string(), accent_style()),
            (format!("{query}▏"), accent_style()),
            (format!(" · {current}/{total} matches · "), Style::default()),
            ("↑↓".to_string(), accent_style()),
            (" prev/next · ".to_string(), dim),
            ("Enter".to_string(), accent_style()),
            (" next · ".to_string(), dim),
            ("Esc".to_string(), accent_style()),
            (" close".to_string(), dim),
        ];
        frame.render_widget(Paragraph::new(Line::from(fit_spans(parts, width))), area);
        return;
    }
    let mut parts: Vec<(String, Style)> = Vec::new();
    if !app.auto_scroll {
        parts.push((
            format!(
                " ↑ scrolled {}/{} · Ctrl+End follow",
                app.scroll, app.max_scroll
            ),
            warn_style(),
        ));
    }
    if !app.followups.is_empty() {
        parts.push((
            format!(" · queued:{} (/queue)", app.followups.len()),
            warn_style(),
        ));
    }
    if let Some(notice) = app.active_notice() {
        parts.push((
            format!(" · {}", notice.replace('\n', " ⏎ ")),
            accent_style(),
        ));
    }
    let hints = if app.running.is_some() {
        "Enter queue · Esc/Ctrl+C cancel · / commands · F2/F3/F4 after turn"
    } else if width >= 110 {
        "Enter send · / commands · Ctrl+J newline · F2/F3/F4 pickers · Ctrl+O cells · Ctrl+F find · Ctrl+Q quit"
    } else {
        "Enter send · / commands · Ctrl+J newline · F2/F3/F4 · Ctrl+F find · Ctrl+Q quit"
    };
    if parts.is_empty() {
        parts.push((format!(" {hints}"), dim));
    } else {
        parts.push((format!(" · {hints}"), dim));
    }
    let spans = fit_spans(parts, width);
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn draw_slash_palette(
    frame: &mut Frame,
    composer_area: Rect,
    area: Rect,
    app: &App,
    matches: &[&'static SlashCommand],
) {
    let available_height = composer_area.y.saturating_sub(area.y.saturating_add(2)) as usize;
    let height = (matches.len() + 2).min(20).min(available_height);
    if height < 3 {
        return;
    }
    let selected = app.slash_selected.min(matches.len() - 1);
    let width = area.width.saturating_sub(4).clamp(44, 104).min(area.width);
    let x = area.x + 2.min(area.width.saturating_sub(width));
    let y = composer_area.y.saturating_sub(height as u16);
    let popup = Rect::new(x, y, width, height as u16);
    frame.render_widget(Clear, popup);
    let title = format!(
        "Commands {}/{} · ↑↓ select · Tab complete · Enter run · Esc clear",
        selected + 1,
        matches.len()
    );
    frame.render_widget(Clear, popup);
    frame.render_widget(
        Paragraph::new(dotted_title_line(&title, popup.width as usize)),
        Rect::new(popup.x, popup.y, popup.width, 1),
    );
    let inner = Rect::new(
        popup.x + 1,
        popup.y + 1,
        popup.width.saturating_sub(2),
        popup.height.saturating_sub(2),
    );
    if inner.height == 0 || inner.width == 0 {
        return;
    }
    let list_height = inner.height as usize;
    let start = selected
        .saturating_sub(list_height / 2)
        .min(matches.len().saturating_sub(list_height));
    let width_inner = inner.width.saturating_sub(1) as usize;
    let usage_width = 24usize.min(width_inner / 2);
    let mut lines: Vec<Line> = Vec::new();
    for (rank, command) in matches.iter().enumerate().skip(start).take(list_height) {
        let is_selected = rank == selected;
        let usage = format!(
            " {:<usage_width$}",
            truncate_display(command.usage, usage_width)
        );
        let desc_width = width_inner.saturating_sub(usage_width + 2);
        let description = truncate_display(command.description, desc_width);
        let (usage_style, desc_style) = if is_selected {
            (selected_style(), selected_style())
        } else {
            (accent_style(), Style::default())
        };
        lines.push(Line::from(vec![
            Span::styled(usage, usage_style),
            Span::styled(format!("  {description}"), desc_style),
        ]));
    }
    frame.render_widget(Paragraph::new(Text::from(lines)), inner);
}

fn draw_picker(frame: &mut Frame, area: Rect, app: &mut App) {
    let Some(picker) = app.picker.as_ref() else {
        return;
    };
    let click_regions = &mut app.click_regions;
    let width = area.width.saturating_sub(8).clamp(44, 104).min(area.width);
    let height = area.height.saturating_sub(4).clamp(10, 28).min(area.height);
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + area.height.saturating_sub(height) / 2;
    let popup = Rect::new(x, y, width, height as u16);
    frame.render_widget(Clear, popup);
    let title = format!("{} · Enter apply · Esc cancel", picker.kind.title());
    frame.render_widget(
        Paragraph::new(dotted_title_line(&title, popup.width as usize)),
        Rect::new(popup.x, popup.y, popup.width, 1),
    );
    let inner = Rect::new(
        popup.x + 1,
        popup.y + 1,
        popup.width.saturating_sub(2),
        popup.height.saturating_sub(2),
    );
    if inner.height < 3 || inner.width == 0 {
        return;
    }
    let rows = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(1),
    ])
    .split(inner);
    let dim = dim_style();
    let filter = Line::from(vec![
        Span::styled(" Filter: ", dim),
        Span::styled(picker.query.clone(), heading_style()),
        Span::styled("▏", accent_style()),
    ]);
    frame.render_widget(Paragraph::new(filter), rows[0]);

    let list_height = rows[1].height as usize;
    let width_inner = inner.width.saturating_sub(1) as usize;
    let mut lines: Vec<Line> = Vec::new();
    if picker.filtered.is_empty() {
        lines.push(Line::from(Span::styled(
            "  no matches — Backspace to edit the filter",
            dim,
        )));
    } else {
        let start = picker
            .selected
            .saturating_sub(list_height / 2)
            .min(picker.filtered.len().saturating_sub(list_height));
        for rank in start..(start + list_height).min(picker.filtered.len()) {
            let item = &picker.items[picker.filtered[rank]];
            let is_selected = rank == picker.selected;
            let is_current = picker.current.as_deref() == Some(item.value.as_str());
            let marker = if is_current { "*" } else { " " };
            let text = if item.detail.is_empty() {
                format!(" {marker} {}", item.label)
            } else {
                format!(" {marker} {}  — {}", item.label, item.detail)
            };
            let style = if is_selected {
                selected_style()
            } else if is_current {
                accent_style()
            } else {
                Style::default()
            };
            lines.push(Line::from(Span::styled(
                truncate_display(&text, width_inner),
                style,
            )));
            let row = rows[1].y + (rank - start) as u16;
            click_regions.push(ClickRegion {
                rect: Rect::new(rows[1].x, row, rows[1].width, 1),
                action: ClickAction::PickerRow(rank),
            });
        }
    }
    frame.render_widget(Paragraph::new(Text::from(lines)), rows[1]);
    let hint = picker.kind.hint();
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            truncate_display(hint, width_inner),
            dim,
        ))),
        rows[2],
    );
}

fn draw_list_overlay(frame: &mut Frame, area: Rect, app: &mut App) {
    let Some(overlay) = app.peers_overlay.as_ref().or(app.stats_overlay.as_ref()) else {
        return;
    };
    let click_regions = &mut app.click_regions;
    draw_list_overlay_inner(frame, area, overlay, click_regions);
}

fn draw_list_overlay_inner(
    frame: &mut Frame,
    area: Rect,
    overlay: &ListOverlay,
    click_regions: &mut Vec<ClickRegion>,
) {
    let width = area.width.saturating_sub(6).clamp(60, 124).min(area.width);
    let height = area.height.saturating_sub(4).clamp(12, 42).min(area.height);
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + area.height.saturating_sub(height) / 2;
    let popup = Rect::new(x, y, width, height);
    frame.render_widget(Clear, popup);
    let title = match overlay.kind {
        OverlayKind::Peers => "Peers · events · messages · alerts",
        OverlayKind::Stats => "Harness stats",
    };
    frame.render_widget(Clear, popup);
    frame.render_widget(
        Paragraph::new(dotted_title_line(title, popup.width as usize)),
        Rect::new(popup.x, popup.y, popup.width, 1),
    );
    let inner = Rect::new(
        popup.x + 1,
        popup.y + 1,
        popup.width.saturating_sub(2),
        popup.height.saturating_sub(2),
    );
    if inner.height < 4 || inner.width == 0 {
        return;
    }
    let dim = dim_style();
    let mut cursor_y = inner.y;
    let filter_rect = Rect::new(inner.x, cursor_y, inner.width, 1);
    let filter = Line::from(vec![
        Span::styled(" Filter: ", dim),
        Span::styled(overlay.query.clone(), heading_style()),
        Span::styled("▏", accent_style()),
    ]);
    frame.render_widget(Paragraph::new(filter), filter_rect);
    cursor_y += 1;

    let hint_rect = Rect::new(inner.x, inner.y + inner.height - 1, inner.width, 1);
    let hint = match overlay.kind {
        OverlayKind::Peers => {
            " type to filter · ↑↓ select · Ctrl+↑↓ scroll detail · click to select · Esc close"
        }
        OverlayKind::Stats => {
            " type to filter · ↑↓ select · Ctrl+↑↓ scroll detail · click to select · Esc close"
        }
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            truncate_display(hint, inner.width as usize),
            dim,
        ))),
        hint_rect,
    );
    let body_height = hint_rect.y.saturating_sub(cursor_y);
    if body_height == 0 {
        return;
    }
    let mut body = Rect::new(inner.x, cursor_y, inner.width, body_height);

    if overlay.kind == OverlayKind::Stats {
        if let Some(summary) = &overlay.stats {
            if body.height >= 17 {
                let cards = Rect::new(body.x, body.y, body.width, 4);
                draw_kpi_cards(frame, cards, summary);
                let charts = Rect::new(body.x, body.y + 4, body.width, 6);
                draw_stats_charts(frame, charts, overlay, summary);
                let list_top = body.y + 10;
                let remaining = hint_rect.y.saturating_sub(list_top);
                if remaining >= 4 {
                    let list_body = Rect::new(body.x, list_top, body.width, remaining);
                    let (list_area, separator, detail_area) = split_list_detail(list_body, 42);
                    draw_overlay_separator(frame, separator);
                    draw_overlay_list(frame, list_area, overlay, click_regions, false);
                    draw_overlay_detail(frame, detail_area, overlay);
                    return;
                }
            } else if body.height >= 6 {
                let kpi = format!(
                    " turns {} · time {} · tokens {} · requests {} · calls {} · conflicts {}",
                    summary.turns,
                    format_duration(summary.duration_ms),
                    format_tokens(summary.input_tokens + summary.output_tokens),
                    summary.model_requests,
                    summary.tool_calls,
                    summary.stale_conflicts + summary.posthoc_conflicts
                );
                frame.render_widget(
                    Paragraph::new(Line::from(Span::styled(
                        truncate_display(&kpi, body.width as usize),
                        heading_style(),
                    ))),
                    Rect::new(body.x, body.y, body.width, 1),
                );
                body = Rect::new(
                    body.x,
                    body.y + 2,
                    body.width,
                    body.height.saturating_sub(2),
                );
            }
        }
    }

    let (list_area, separator, detail_area) = split_list_detail(body, 50);
    draw_overlay_separator(frame, separator);
    let show_sections = overlay.kind == OverlayKind::Peers;
    draw_overlay_list(frame, list_area, overlay, click_regions, show_sections);
    draw_overlay_detail(frame, detail_area, overlay);
}

fn split_list_detail(body: Rect, left_percent: u16) -> (Rect, Option<Rect>, Rect) {
    let right_percent = 100u16.saturating_sub(left_percent);
    if body.width >= 76 && body.height >= 4 {
        let split = Layout::horizontal([
            Constraint::Percentage(left_percent),
            Constraint::Length(1),
            Constraint::Percentage(right_percent),
        ])
        .split(body);
        (split[0], Some(split[1]), split[2])
    } else if body.height >= 9 {
        let split = Layout::vertical([
            Constraint::Percentage(left_percent),
            Constraint::Length(1),
            Constraint::Percentage(right_percent),
        ])
        .split(body);
        (split[0], Some(split[1]), split[2])
    } else {
        (body, None, Rect::new(body.x, body.y, 0, 0))
    }
}

fn draw_overlay_separator(frame: &mut Frame, separator: Option<Rect>) {
    let Some(separator) = separator else {
        return;
    };
    if separator.width > 1 {
        let line = Line::from(Span::styled(
            "┄".repeat(separator.width as usize),
            dim_style(),
        ));
        frame.render_widget(Paragraph::new(line), separator);
    } else if separator.width == 1 && separator.height > 0 {
        let lines: Vec<Line> = (0..separator.height)
            .map(|_| Line::from(Span::styled("┊", dim_style())))
            .collect();
        frame.render_widget(Paragraph::new(Text::from(lines)), separator);
    }
}

fn draw_kpi_cards(frame: &mut Frame, area: Rect, summary: &dot_code_core::metrics::StatsSummary) {
    let gap = 1u16;
    let card_w = area.width.saturating_sub(gap * 3) / 4;
    if card_w < 12 {
        return;
    }
    let cards = [
        (
            "turns",
            summary.turns.to_string(),
            format!(
                "ok {} · cancel {} · err {}",
                summary.completed, summary.cancelled, summary.errors
            ),
        ),
        (
            "time",
            format_duration(summary.duration_ms),
            format!(
                "avg {} · {:.1} tok/s",
                format_duration(summary.avg_turn_ms.round() as u64),
                summary.output_tokens_per_sec
            ),
        ),
        (
            "tokens in / out",
            format!(
                "{} / {}",
                format_tokens(summary.input_tokens),
                format_tokens(summary.output_tokens)
            ),
            format!(
                "cached {} ({:.0}%)",
                format_tokens(summary.cached_tokens),
                summary.cache_hit_rate * 100.0
            ),
        ),
        (
            "requests",
            summary.model_requests.to_string(),
            format!(
                "calls {} · conflicts {}",
                summary.tool_calls,
                summary.stale_conflicts + summary.posthoc_conflicts
            ),
        ),
    ];
    for (index, (label, value, sub)) in cards.iter().enumerate() {
        let x = area.x + index as u16 * (card_w + gap);
        if x >= area.x + area.width {
            break;
        }
        let rect = Rect::new(x, area.y, card_w, area.height.min(4));
        let text = vec![
            Line::from(Span::styled(
                truncate_display(&format!(" {label}"), card_w as usize),
                dim_style(),
            )),
            Line::from(Span::styled(
                truncate_display(&format!(" {value}"), card_w as usize),
                accent_style(),
            )),
            Line::from(Span::styled(
                truncate_display(&format!(" {sub}"), card_w as usize),
                dim_style(),
            )),
        ];
        frame.render_widget(Paragraph::new(Text::from(text)), rect);
    }
}

fn category_style(category: &str) -> Style {
    match category {
        "work" => accent_style(),
        "error" => error_style(),
        _ => dim_style(),
    }
}

fn draw_stats_charts(
    frame: &mut Frame,
    area: Rect,
    overlay: &ListOverlay,
    summary: &dot_code_core::metrics::StatsSummary,
) {
    if area.height < 3 || area.width < 30 {
        return;
    }
    let cols = Layout::horizontal([
        Constraint::Percentage(46),
        Constraint::Length(1),
        Constraint::Percentage(54),
    ])
    .split(area);
    let sep: Vec<Line> = (0..area.height)
        .map(|_| Line::from(Span::styled("┊", dim_style())))
        .collect();
    frame.render_widget(Paragraph::new(Text::from(sep)), cols[1]);

    let mut left_lines = vec![Line::from(vec![
        Span::styled(" actions ", dim_style()),
        Span::styled("(calls)", dim_style()),
    ])];
    let max_action = summary
        .by_action_category
        .values()
        .map(|stats| stats.calls)
        .max()
        .unwrap_or(0);
    for category in ["work", "probe", "notebook", "help", "error"] {
        let calls = summary
            .by_action_category
            .get(category)
            .map(|stats| stats.calls)
            .unwrap_or(0);
        let panel_width = cols[0].width as usize;
        let bar_width = panel_width.saturating_sub(16).max(4);
        let ratio = if max_action == 0 {
            0.0
        } else {
            calls as f64 / max_action as f64
        };
        let parts = vec![
            (format!(" {category:<8} "), category_style(category)),
            (progress_bar(ratio, bar_width), category_style(category)),
            (format!(" {calls:>4}"), Style::default()),
        ];
        left_lines.push(Line::from(fit_spans(parts, panel_width)));
        if left_lines.len() >= area.height as usize {
            break;
        }
    }
    frame.render_widget(Paragraph::new(Text::from(left_lines)), cols[0]);

    let mut right_lines = vec![Line::from(vec![
        Span::styled(" tools ", dim_style()),
        Span::styled("(calls)", dim_style()),
    ])];
    let max_tool = summary
        .by_tool
        .values()
        .map(|stats| stats.calls)
        .max()
        .unwrap_or(0);
    let right_panel_width = cols[2].width as usize;
    let bar_width = right_panel_width.saturating_sub(18).max(4);
    for (tool, stats) in summary
        .by_tool
        .iter()
        .take(area.height.saturating_sub(3) as usize)
    {
        let ratio = if max_tool == 0 {
            0.0
        } else {
            stats.calls as f64 / max_tool as f64
        };
        let parts = vec![
            (format!(" {tool:<10} "), heading_style()),
            (progress_bar(ratio, bar_width), accent_style()),
            (format!(" {:>4}", stats.calls), Style::default()),
        ];
        right_lines.push(Line::from(fit_spans(parts, right_panel_width)));
    }
    if !overlay.sparkline.is_empty() && right_lines.len() < area.height as usize {
        let width = cols[2].width.saturating_sub(17) as usize;
        right_lines.push(Line::from(vec![
            Span::styled(" turn time ", dim_style()),
            Span::styled(sparkline(&overlay.sparkline, width), accent_style()),
        ]));
    }
    frame.render_widget(Paragraph::new(Text::from(right_lines)), cols[2]);
}

fn overlay_badge_style(item: &crate::state::OverlayItem, selected: bool) -> Style {
    if selected {
        return selected_style();
    }
    if let Some(online) = item.peer_online {
        return if online { success_style() } else { dim_style() };
    }
    if item.badge.contains("unread") {
        accent_style()
    } else if item.badge.contains("conflict") {
        warn_style()
    } else {
        dim_style()
    }
}

fn relative_age(timestamp_ms: u64, now: u64) -> String {
    let diff = now.saturating_sub(timestamp_ms);
    if diff < 60_000 {
        "now".to_string()
    } else if diff < 3_600_000 {
        format!("{}m", diff / 60_000)
    } else if diff < 86_400_000 {
        format!("{}h", diff / 3_600_000)
    } else {
        format!("{}d", diff / 86_400_000)
    }
}

fn draw_overlay_list(
    frame: &mut Frame,
    list_area: Rect,
    overlay: &ListOverlay,
    click_regions: &mut Vec<ClickRegion>,
    show_sections: bool,
) {
    if list_area.width == 0 || list_area.height == 0 {
        return;
    }
    enum Row {
        Header(&'static str),
        Item {
            item_index: usize,
            filtered_pos: usize,
        },
    }
    let mut rows: Vec<Row> = Vec::new();
    let mut selected_row = 0usize;
    let mut last_section: Option<&'static str> = None;
    for (pos, &item_index) in overlay.filtered.iter().enumerate() {
        let item = &overlay.items[item_index];
        if show_sections && last_section != Some(item.section) {
            last_section = Some(item.section);
            rows.push(Row::Header(item.section));
        }
        if pos == overlay.selected {
            selected_row = rows.len();
        }
        rows.push(Row::Item {
            item_index,
            filtered_pos: pos,
        });
    }
    let height = list_area.height as usize;
    let start_row = selected_row
        .saturating_sub(height / 2)
        .min(rows.len().saturating_sub(height));
    let width = list_area.width as usize;
    let now = dot_code_peering::now_ms();
    let dim = dim_style();
    let mut y = list_area.y;
    let mut lines: Vec<Line<'static>> = Vec::new();
    if overlay.filtered.is_empty() {
        lines.push(Line::from(Span::styled(
            "  no matches — Backspace to edit the filter",
            dim,
        )));
    } else {
        for row in rows.iter().skip(start_row) {
            if y >= list_area.y + list_area.height {
                break;
            }
            match row {
                Row::Header(section) => {
                    lines.push(Line::from(Span::styled(
                        format!(" ─ {section} ─"),
                        accent_style(),
                    )));
                    y += 1;
                }
                Row::Item {
                    item_index,
                    filtered_pos,
                } => {
                    let item = &overlay.items[*item_index];
                    let selected = *filtered_pos == overlay.selected;
                    let row_height = if item.summary.is_empty() { 1 } else { 2 };
                    if y + row_height > list_area.y + list_area.height {
                        break;
                    }
                    let base_style = if selected {
                        selected_style()
                    } else {
                        Style::default()
                    };
                    let prefix = if item.section == "Events" {
                        "│ "
                    } else {
                        "  "
                    };
                    let mut parts: Vec<(String, Style)> = vec![(
                        prefix.to_string(),
                        if selected { selected_style() } else { dim },
                    )];
                    if let Some(timestamp) = item.timestamp_ms
                        && matches!(item.section, "Events" | "Messages")
                    {
                        parts.push((
                            format!("{:>3} ", relative_age(timestamp, now)),
                            if selected { selected_style() } else { dim },
                        ));
                    }
                    if !item.badge.is_empty() {
                        parts.push((
                            format!("{} ", item.badge),
                            overlay_badge_style(item, selected),
                        ));
                    }
                    parts.push((item.label.clone(), base_style));
                    lines.push(Line::from(fit_spans(parts, width)));
                    click_regions.push(ClickRegion {
                        rect: Rect::new(list_area.x, y, list_area.width, row_height as u16),
                        action: ClickAction::OverlayRow(*item_index),
                    });
                    y += 1;
                    if row_height == 2 {
                        let indent = if item.section == "Events" {
                            "│   "
                        } else {
                            "    "
                        };
                        let line = format!(
                            "{indent}{}",
                            truncate_display(&item.summary, width.saturating_sub(4))
                        );
                        lines.push(Line::from(Span::styled(
                            line,
                            if selected { selected_style() } else { dim },
                        )));
                        y += 1;
                    }
                }
            }
        }
    }
    frame.render_widget(Paragraph::new(Text::from(lines)), list_area);
}

fn wrap_words_preserve(text: &str, width: usize) -> Vec<String> {
    let width = width.max(8);
    let mut out = Vec::new();
    for raw in text.split('\n') {
        if raw.is_empty() {
            out.push(String::new());
            continue;
        }
        let indent_len = raw.len() - raw.trim_start().len();
        let indent = &raw[..indent_len];
        let content = raw[indent_len..].trim_end();
        if content.is_empty() {
            out.push(String::new());
            continue;
        }
        let indent_width = UnicodeWidthStr::width(indent);
        let mut current = String::from(indent);
        let mut used = indent_width;
        for word in content.split_whitespace() {
            let word_width = UnicodeWidthStr::width(word);
            if used > indent_width && used + 1 + word_width > width {
                out.push(std::mem::take(&mut current));
                current.push_str(indent);
                used = indent_width;
            }
            if used == indent_width {
                let mut chunk = String::new();
                for ch in word.chars() {
                    let ch_width = ch.width().unwrap_or(0);
                    if used + ch_width > width && !chunk.is_empty() {
                        current.push_str(&chunk);
                        out.push(std::mem::take(&mut current));
                        current.push_str(indent);
                        used = indent_width;
                        chunk.clear();
                    }
                    chunk.push(ch);
                    used += ch_width;
                }
                current.push_str(&chunk);
            } else {
                current.push(' ');
                current.push_str(word);
                used += 1 + word_width;
            }
        }
        out.push(current);
    }
    out
}

fn draw_overlay_detail(frame: &mut Frame, detail_area: Rect, overlay: &ListOverlay) {
    if detail_area.width <= 2 || detail_area.height <= 1 {
        return;
    }
    let detail_lines: Vec<Line<'static>> = if let Some(item) = overlay.selected_item() {
        wrap_words_preserve(&item.detail, detail_area.width.saturating_sub(2) as usize)
            .into_iter()
            .skip(overlay.detail_scroll)
            .take(detail_area.height as usize)
            .map(|line| {
                let trimmed = line.trim_start();
                let indent = line.len() - trimmed.len();
                let style = if indent == 0 && !trimmed.is_empty() {
                    accent_style()
                } else if indent >= 4 {
                    dim_style()
                } else {
                    Style::default()
                };
                Line::from(Span::styled(line, style))
            })
            .collect()
    } else {
        Vec::new()
    };
    frame.render_widget(Paragraph::new(Text::from(detail_lines)), detail_area);
}

fn draw_near_input_info(frame: &mut Frame, area: Rect, app: &App) {
    let width = area.width.saturating_sub(2) as usize;
    let dim = dim_style();
    let model = app
        .current_model()
        .unwrap_or_else(|| "no model".to_string());
    let tool = app
        .info
        .as_ref()
        .map(|info| info.tool.as_str())
        .unwrap_or("auto");
    let self_id = app.info.as_ref().map(|info| info.session_id.as_str());
    let now = dot_code_peering::now_ms();
    let others: Vec<&dot_code_peering::MemberInfo> = app
        .peers
        .iter()
        .filter(|member| Some(member.session_id.as_str()) != self_id)
        .collect();
    let online_count = others
        .iter()
        .filter(|member| dot_code_peering::PeerSession::online(member, now))
        .count();
    let peer_text = if others.is_empty() {
        "none".to_string()
    } else {
        format!("{online_count}/{}", others.len())
    };
    let mut parts: Vec<(String, Style)> = Vec::new();
    if !app.peer_alerts.is_empty() {
        parts.push((
            " ! conflict ".to_string(),
            warn_style().add_modifier(Modifier::REVERSED | Modifier::BOLD),
        ));
        parts.push(("·".to_string(), dim));
    }
    parts.push((" model ".to_string(), dim));
    parts.push((truncate_display(&model, 26), heading_style()));
    parts.push((" · ".to_string(), dim));
    parts.push((tool.to_string(), accent_style()));
    if let (Some(tokens), Some(window)) = (app.context_tokens.checked_sub(0), app.context_window)
        && window > 0
        && tokens > 0
    {
        let ratio = tokens as f64 / window as f64;
        let percent = (ratio * 100.0).round().clamp(0.0, 100.0) as u64;
        let bar_style = if ratio >= 0.9 {
            error_style()
        } else if ratio >= 0.7 {
            warn_style()
        } else {
            success_style()
        };
        let bar_width = 10usize.min((width / 12).max(5));
        parts.push((" · ctx ".to_string(), dim));
        parts.push((progress_bar(ratio, bar_width), bar_style));
        parts.push((format!(" {percent}%"), Style::default()));
        if width >= 90 {
            parts.push((
                format!(" {}/{}", format_tokens(tokens), format_tokens(window)),
                dim,
            ));
        }
        if app.input_tokens > 0 && app.cached_tokens > 0 {
            let cache = app.cached_tokens as f64 / app.input_tokens as f64 * 100.0;
            parts.push((" · cache ".to_string(), dim));
            parts.push((format!("{cache:.0}%"), Style::default()));
        }
    } else {
        parts.push((" · ctx ".to_string(), dim));
        parts.push(("-".to_string(), dim));
    }
    parts.push((" · peers ".to_string(), dim));
    parts.push((
        peer_text,
        if online_count > 0 {
            success_style()
        } else {
            dim
        },
    ));
    let spans = fit_spans(parts, width);
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_spans_never_exceeds_width() {
        let spans = fit_spans(
            vec![
                ("hello".to_string(), Style::default()),
                (" world, this is long".to_string(), Style::default()),
            ],
            10,
        );
        let text: String = spans.iter().map(|span| span.content.as_ref()).collect();
        assert!(UnicodeWidthStr::width(text.as_str()) <= 10);
        assert!(text.ends_with('…'));
    }

    #[test]
    fn collapsed_reasoning_shows_summary_and_expands() {
        let text = "one\ntwo\nthree\nfour\nfive";
        let mut lines = Vec::new();
        render_item(
            &Item::Reasoning {
                text: text.into(),
                expanded: false,
            },
            60,
            "⠋",
            &mut lines,
            &mut Vec::new(),
        );
        let collapsed: Vec<String> = lines.iter().map(line_text).collect();
        assert!(collapsed.iter().any(|line| line.contains("+3 lines")));
        assert!(collapsed.iter().any(|line| line.contains("five")));
        assert!(!collapsed.iter().any(|line| line.contains("one")));
        let mut expanded = Vec::new();
        render_item(
            &Item::Reasoning {
                text: text.into(),
                expanded: true,
            },
            60,
            "⠋",
            &mut expanded,
            &mut Vec::new(),
        );
        assert!(expanded.len() > lines.len());
        assert!(
            expanded
                .iter()
                .map(line_text)
                .any(|line| line.contains("one"))
        );
    }

    #[test]
    fn reasoning_caps_at_two_wrapped_lines_with_clickable_more_row() {
        let long = format!("{} tail\nsecond line\nthird line", "word ".repeat(24));
        let mut lines = Vec::new();
        let mut headers = Vec::new();
        render_item_at(
            &Item::Reasoning {
                text: long.clone(),
                expanded: false,
            },
            Some(4),
            40,
            "⠋",
            &mut lines,
            &mut headers,
        );
        assert_eq!(lines.len(), 3, "two content lines + one more row");
        for line in &lines {
            let width: usize = line
                .spans
                .iter()
                .map(|span| UnicodeWidthStr::width(span.content.as_ref()))
                .sum();
            assert!(width <= 40, "wrapped reasoning must fit the width: {width}");
        }
        let texts: Vec<String> = lines.iter().map(line_text).collect();
        assert!(texts[0].starts_with("✻ "));
        assert!(texts[1].starts_with("  "));
        assert!(texts[2].contains("+"));
        assert!(texts[2].contains("line"));
        assert!(texts[2].contains('▸'));
        assert_eq!(headers.len(), 1);
        assert_eq!(headers[0].1, 2, "only the +N row is clickable");
        assert!(matches!(headers[0].0, ClickAction::ToggleReasoning(4)));

        let mut expanded = Vec::new();
        let mut expanded_headers = Vec::new();
        render_item_at(
            &Item::Reasoning {
                text: long,
                expanded: true,
            },
            Some(4),
            40,
            "⠋",
            &mut expanded,
            &mut expanded_headers,
        );
        assert!(expanded.len() > 3);
        let last = line_text(expanded.last().unwrap());
        assert!(last.contains("collapse"));
        assert_eq!(
            expanded_headers,
            vec![(ClickAction::ToggleReasoning(4), expanded.len() - 1)]
        );
    }

    #[test]
    fn edit_summary_and_turn_summary_render_with_click_toggle() {
        let files = vec![FileEdit {
            path: "src/a.rs".into(),
            status: "modified".into(),
            added: 3,
            removed: 1,
            diff: "@@ -1 +1 @@\n-old\n+new\n+extra".into(),
        }];
        let mut lines = Vec::new();
        let mut headers = Vec::new();
        render_item_at(
            &Item::EditSummary {
                files: files.clone(),
                expanded: false,
            },
            Some(2),
            60,
            "⠋",
            &mut lines,
            &mut headers,
        );
        assert_eq!(lines.len(), 1);
        let header = line_text(&lines[0]);
        assert!(header.contains("Edited 1 file"));
        assert!(header.contains("+3"));
        assert!(header.contains("-1"));
        assert!(header.contains('▸'));
        assert_eq!(headers, vec![(ClickAction::ToggleEditSummary(2), 0)]);

        let mut expanded = Vec::new();
        render_item(
            &Item::EditSummary {
                files,
                expanded: true,
            },
            60,
            "⠋",
            &mut expanded,
            &mut Vec::new(),
        );
        let expanded_text: String = expanded.iter().map(line_text).collect();
        assert!(expanded_text.contains("src/a.rs"));
        assert!(expanded_text.contains("+3"));
        assert!(expanded_text.contains("+new"));
        assert!(expanded_text.contains('▾'));

        let mut summary = Vec::new();
        render_item(
            &Item::TurnSummary {
                duration_ms: 1250,
                calls: 3,
                probes: 1,
                failures: 1,
                files_edited: 1,
                lines_added: 3,
                lines_removed: 1,
            },
            70,
            "⠋",
            &mut summary,
            &mut Vec::new(),
        );
        let text = line_text(&summary[0]);
        assert!(text.contains("Took 1.2s"), "{text}");
        assert!(text.contains("edited 1 file"));
        assert!(text.contains("+3"));
        assert!(text.contains("-1"));
        assert!(text.contains("3 calls"));
        assert!(text.contains("1 probe"));
        assert!(text.contains("1 failed"));
    }

    #[test]
    fn cell_header_and_body_show_file_edits() {
        let cell = CellView {
            call_id: "c-edit".into(),
            tool: "bash".into(),
            action: "eval".into(),
            description: "change file".into(),
            code: "echo".into(),
            editing: vec!["src/a.rs".into()],
            edits: vec![FileEdit {
                path: "src/a.rs".into(),
                status: "modified".into(),
                added: 3,
                removed: 1,
                diff: "@@ -1 +1 @@\n-old\n+new".into(),
            }],
            running: false,
            status: 0,
            output: "done".into(),
            output_path: String::new(),
            duration_ms: 5,
            bindings: Vec::new(),
            table: None,
            conflict: false,
            expanded: true,
        };
        let mut lines = Vec::new();
        let mut headers = Vec::new();
        render_item(&Item::Cell(cell), 80, "⠋", &mut lines, &mut headers);
        let header = line_text(&lines[0]);
        assert!(header.contains("✎ src/a.rs (+3 -1)"), "{header}");
        let body: String = lines.iter().map(line_text).collect();
        assert!(body.contains("+new"));
    }

    #[test]
    fn user_message_is_a_padded_soft_card() {
        let mut lines = Vec::new();
        render_user_message(&mut lines, "hello world", &[], 40);
        assert_eq!(lines.len(), 3, "top padding, content, bottom padding");
        for line in &lines {
            let total: usize = line
                .spans
                .iter()
                .map(|span| UnicodeWidthStr::width(span.content.as_ref()))
                .sum();
            assert_eq!(total, 40, "card spans the transcript width");
        }
        let text = line_text(&lines[1]);
        assert!(
            text.contains("  ❯ hello world"),
            "horizontal padding + prompt"
        );
        let bg_count = lines[1]
            .spans
            .iter()
            .filter(|span| span.style.bg == Some(USER_MESSAGE_BG))
            .count();
        assert!(bg_count >= 3, "padded areas share the soft card background");
        assert!(
            lines[1]
                .spans
                .iter()
                .all(|span| span.style.bg != Some(Color::DarkGray)),
            "ANSI DarkGray was too bright"
        );
        assert!(line_text(&lines[0]).trim().is_empty());
        assert!(line_text(&lines[2]).trim().is_empty());
    }

    #[test]
    fn user_message_renders_image_chips_inside_the_card() {
        let image = ImageSummary {
            name: "shot.png".into(),
            mime: "image/png".into(),
            bytes: 2048,
            original_bytes: 2048,
            resized: false,
            width: 800,
            height: 600,
            data_url: None,
        };
        let mut lines = Vec::new();
        render_user_message(&mut lines, "look", &[image.clone()], 60);
        assert_eq!(lines.len(), 4, "top pad, text, image chip, bottom pad");
        assert!(line_text(&lines[1]).contains("❯ look"));
        let chip = line_text(&lines[2]);
        assert!(chip.contains("◆ shot.png 800×600 2.0KB"));
        for line in &lines {
            let total: usize = line
                .spans
                .iter()
                .map(|span| UnicodeWidthStr::width(span.content.as_ref()))
                .sum();
            assert_eq!(total, 60);
        }

        let mut image_only = Vec::new();
        render_user_message(&mut image_only, "", &[image], 60);
        assert_eq!(image_only.len(), 3);
        assert!(line_text(&image_only[1]).contains("❯ ◆ shot.png"));
    }

    #[test]
    fn screen_row_marks_wide_glyph_continuations_and_copies_cleanly() {
        let area = Rect::new(0, 0, 10, 1);
        let mut buffer = Buffer::empty(area);
        buffer.set_string(0, 0, "精确 a", Style::default());
        let row = screen_row(&buffer, area, 0);
        assert_eq!(row[0], "精");
        assert_eq!(row[1], "");
        assert_eq!(row[2], "确");
        assert_eq!(row[3], "");
        assert_eq!(row[4], " ");
        assert_eq!(row[5], "a");
        let copied = crate::clipboard::selection_text(&[row.clone()], (0, 0), (9, 0));
        assert_eq!(copied, "精确 a");
        let mid = crate::clipboard::selection_text(&[row], (1, 0), (2, 0));
        assert_eq!(mid, "精确");
    }

    #[test]
    fn collapsed_cell_group_renders_one_summary_line() {
        let cell = |id: &str, description: &str| CellView {
            call_id: id.into(),
            tool: "bash".into(),
            action: "eval".into(),
            description: description.into(),
            code: "echo hi".into(),
            editing: Vec::new(),
            edits: Vec::new(),
            running: false,
            status: 0,
            output: String::new(),
            output_path: String::new(),
            duration_ms: 12,
            bindings: Vec::new(),
            table: None,
            conflict: false,
            expanded: false,
        };
        let cells = vec![
            cell("c1", "run the test suite"),
            cell("c2", ""),
            cell("c3", ""),
        ];
        let mut lines = Vec::new();
        let mut headers = Vec::new();
        render_item(
            &Item::CellGroup {
                cells: cells.clone(),
                collapsed: true,
            },
            80,
            "⠋",
            &mut lines,
            &mut headers,
        );
        assert_eq!(lines.len(), 1);
        let text = line_text(&lines[0]);
        assert!(text.contains("bash ×3"));
        assert!(text.contains("run the test suite"));
        assert_eq!(headers.len(), 1);
        assert!(matches!(
            headers[0].0,
            ClickAction::ToggleCellGroup(ref id) if id == "c1"
        ));

        let mut expanded = Vec::new();
        let mut expanded_headers = Vec::new();
        render_item(
            &Item::CellGroup {
                cells,
                collapsed: false,
            },
            80,
            "⠋",
            &mut expanded,
            &mut expanded_headers,
        );
        assert_eq!(expanded.len(), 4, "group header + three collapsed cells");
        assert_eq!(expanded_headers.len(), 4);
        assert!(line_text(&expanded[1]).contains("bash · eval"));
    }

    #[test]
    fn item_cache_key_tracks_cell_visual_state() {
        let base = CellView {
            call_id: "c".into(),
            tool: "bash".into(),
            action: "eval".into(),
            description: "d".into(),
            code: "echo hi".into(),
            editing: Vec::new(),
            edits: Vec::new(),
            running: true,
            status: 0,
            output: String::new(),
            output_path: String::new(),
            duration_ms: 0,
            bindings: Vec::new(),
            table: None,
            conflict: false,
            expanded: false,
        };
        let item = Item::Cell(base.clone());
        let key1 = item_key(&item, "⠋");
        let key2 = item_key(&item, "⠙");
        assert_ne!(key1, key2, "running spinner must invalidate its own cell");
        let mut expanded = base.clone();
        expanded.expanded = true;
        let key3 = item_key(&Item::Cell(expanded), "⠋");
        assert_ne!(key1, key3);
        let mut finished = base;
        finished.running = false;
        finished.output = "hi".into();
        let key4 = item_key(&Item::Cell(finished), "⠋");
        assert_ne!(key1, key4);
    }

    #[test]
    fn shimmer_and_dot_wordmark_are_deterministic() {
        let a: String = shimmer_line("Thinking…", 0)
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        let b: String = shimmer_line("Thinking…", 8)
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        assert_eq!(a, "Thinking…");
        assert_eq!(b, "Thinking…");
        let tick0: Vec<String> = shimmer_line("Thinking…", 0)
            .iter()
            .map(|span| format!("{:?}", span.style))
            .collect();
        let tick8: Vec<String> = shimmer_line("Thinking…", 8)
            .iter()
            .map(|span| format!("{:?}", span.style))
            .collect();
        assert_ne!(tick0, tick8);
        let logo = dot_wordmark_lines(80).unwrap();
        assert_eq!(logo.len(), 7);
        let rows: Vec<String> = logo.iter().map(line_text).collect();
        let first = &rows[0];
        assert!(first.contains('●'));
        assert!(
            !first.contains('·'),
            "unlit pixels stay blank so the letters read cleanly"
        );
        assert!(first.contains("    "), "letters and words have blank gaps");
        let width = rows
            .iter()
            .map(|row| UnicodeWidthStr::width(row.as_str()))
            .max()
            .unwrap();
        assert_eq!(width, DOT_WORDMARK_WIDTH);
        assert!(dot_wordmark_lines(DOT_WORDMARK_WIDTH).is_some());
        assert!(dot_wordmark_lines(DOT_WORDMARK_WIDTH - 1).is_none());
        assert!(dot_wordmark_lines(20).is_none());
    }

    #[test]
    fn header_omits_duplicate_brand_title_and_workspace() {
        let mut info = crate::state::ActiveInfo {
            session_id: "834f2188-aaaa-bbbb".into(),
            title: "dot-code".into(),
            name: None,
            role: None,
            cwd: std::path::PathBuf::from("/home/dev/dot-code"),
            tool: "auto".into(),
            model: None,
            effort: None,
            dir: std::path::PathBuf::from("/tmp"),
        };
        let text = |info: &crate::state::ActiveInfo| -> String {
            header_parts(Some(info), 100)
                .into_iter()
                .map(|(text, _)| text)
                .collect()
        };
        let default_header = text(&info);
        assert_eq!(default_header, " ⠿ dot-code · 834f2188 ");
        assert_eq!(default_header.matches("dot-code").count(), 1);

        info.title = "workspace".into();
        info.cwd = std::path::PathBuf::from("/src/workspace");
        info.name = Some("parser".into());
        let same_title_cwd = text(&info);
        assert_eq!(same_title_cwd.matches("workspace").count(), 1);
        assert!(same_title_cwd.contains("@parser"));
        assert!(same_title_cwd.contains("834f2188"));

        info.title = "fix parser".into();
        info.cwd = std::path::PathBuf::from("/src/myproj");
        let custom = text(&info);
        assert!(custom.contains("fix parser"));
        assert!(custom.contains("myproj"));
        assert!(custom.matches("dot-code").count() == 1);
    }

    #[test]
    fn token_formatting_is_compact() {
        assert_eq!(format_tokens(42), "42");
        assert_eq!(format_tokens(1500), "1.5k");
        assert_eq!(format_tokens(1_000_000), "1M");
        assert_eq!(format_tokens(1_250_000), "1.2M");
    }
}

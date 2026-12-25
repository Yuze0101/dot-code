use crate::markdown::render_markdown;
use crate::state::{
    ActivityKind, ActivityView, App, CachedRender, CellView, ClickAction, ClickRegion,
    ComposerHitLine, ComposerPiece, Item, ListOverlay, OverlayKind, SlashCommand, TurnView,
    WorkItem, image_summary_key,
};
use crate::widgets;
use chrono::{Local, TimeZone};
use dot_code_core::edits::{FileEdit, edit_totals, merge_file_edits};
use dot_code_core::images::ImageSummary;
use dot_code_core::metrics::{format_duration, progress_bar, sparkline};
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect, Size};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Clear, Paragraph, StatefulWidget};
use ratatui_image::{FilterType, Resize, StatefulImage};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Rotating Braille dot-matrix spinner for running work.
const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
/// Claude-style running status glyph rotation.
const RUN_SYMBOLS: [&str; 6] = ["·", "✢", "✳", "✶", "✻", "✽"];

fn running_symbol(tick: u64) -> &'static str {
    RUN_SYMBOLS[(tick as usize) % RUN_SYMBOLS.len()]
}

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

fn thinking_style() -> Style {
    Style::default()
        .fg(Color::DarkGray)
        .add_modifier(Modifier::DIM | Modifier::ITALIC)
}

fn thinking_action_style() -> Style {
    Style::default()
        .fg(Color::DarkGray)
        .add_modifier(Modifier::DIM)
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

/// Smooth moving brightness shimmer for active status text (Codex-like).
fn shimmer_line(text: &str, tick: u64) -> Vec<Span<'static>> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return Vec::new();
    }
    let travel = chars.len() as f64 + 8.0;
    let center = (tick as f64 * 0.38) % travel - 4.0;
    let mut spans = Vec::with_capacity(chars.len());
    for (index, ch) in chars.into_iter().enumerate() {
        let distance = (index as f64 - center).abs();
        let intensity = 1.0 - distance / 3.2;
        let style = if intensity >= 0.80 {
            heading_style()
        } else if intensity >= 0.45 {
            Style::default()
        } else {
            dim_style()
        };
        spans.push(Span::styled(ch.to_string(), style));
    }
    spans
}

fn sheet_title_line(title: &str, width: usize) -> Line<'static> {
    Line::from(Span::styled(
        truncate_display(&format!("  {title}"), width),
        accent_style(),
    ))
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
    cell.output_expanded.hash(hasher);
    cell.expanded_diffs.len().hash(hasher);
    for path in &cell.expanded_diffs {
        path.hash(hasher);
    }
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

fn hash_work(work: &[WorkItem], spinner: &str, hasher: &mut DefaultHasher) {
    work.len().hash(hasher);
    for item in work {
        match item {
            WorkItem::Narration(text) => {
                1u8.hash(hasher);
                text.hash(hasher);
            }
            WorkItem::Reasoning { text, expanded } => {
                2u8.hash(hasher);
                text.hash(hasher);
                expanded.hash(hasher);
            }
            WorkItem::Activity(activity) => {
                3u8.hash(hasher);
                activity.id.hash(hasher);
                (activity.kind as u8).hash(hasher);
                activity.expanded.hash(hasher);
                activity.cells.len().hash(hasher);
                for cell in &activity.cells {
                    hash_cell(cell, spinner, hasher);
                }
            }
        }
    }
}

fn hash_turn(turn: &TurnView, spinner: &str, hasher: &mut DefaultHasher) {
    turn.started_at_ms.hash(hasher);
    turn.duration_ms.hash(hasher);
    turn.calls.hash(hasher);
    turn.probes.hash(hasher);
    turn.failures.hash(hasher);
    hash_file_edits(&turn.files, hasher);
    turn.lines_added.hash(hasher);
    turn.lines_removed.hash(hasher);
    turn.running.hash(hasher);
    turn.collapsed.hash(hasher);
    turn.pending_text.hash(hasher);
    turn.final_text.hash(hasher);
    hash_work(&turn.work, spinner, hasher);
}

fn item_key(item: &Item, spinner: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    match item {
        Item::User { text, images } => {
            1u8.hash(&mut hasher);
            text.hash(&mut hasher);
            for image in images {
                image_summary_key(image).hash(&mut hasher);
            }
        }
        Item::Turn(turn) => {
            2u8.hash(&mut hasher);
            hash_turn(turn, spinner, &mut hasher);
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
    }
    hasher.finish()
}

/// Subtle card background for user turns: a fixed dark neutral reads much
/// softer than ANSI DarkGray (which follows the theme's bright-black slot) on
/// dark terminals.
const USER_MESSAGE_BG: Color = Color::Indexed(236);
const SLAB_BG: Color = USER_MESSAGE_BG;
const OVERLAY_BG: Color = Color::Indexed(235);
const THINKING_HOVER_BG: Color = Color::Indexed(237);
const DIFF_BASE_BG: Color = Color::Rgb(27, 30, 32);
const DIFF_ADD_BG: Color = Color::Rgb(20, 40, 29);
const DIFF_DEL_BG: Color = Color::Rgb(45, 23, 26);

fn image_badge(index: usize) -> String {
    format!("[{}]", index + 1)
}

const TRANSCRIPT_IMAGE_ROWS: usize = 10;
const TRANSCRIPT_IMAGE_GAP: u16 = 2;

fn push_slab_line(
    lines: &mut Vec<Line<'static>>,
    width: usize,
    hpad: usize,
    bg: Style,
    content: Vec<Span<'static>>,
) {
    let used: usize = content
        .iter()
        .map(|span| UnicodeWidthStr::width(span.content.as_ref()))
        .sum();
    let pad = width.saturating_sub(hpad * 2 + used);
    let mut spans = vec![Span::styled(" ".repeat(hpad), bg)];
    spans.extend(content);
    spans.push(Span::styled(" ".repeat(hpad), bg));
    spans.push(Span::styled(" ".repeat(pad), bg));
    lines.push(Line::from(spans));
}

fn render_user_message(
    lines: &mut Vec<Line<'static>>,
    text: &str,
    images: &[ImageSummary],
    width: usize,
) -> Option<usize> {
    let bg = Style::default().bg(SLAB_BG);
    let text_style = Style::default().bg(SLAB_BG);
    let prefix_style = accent_style().bg(SLAB_BG);
    let hpad = 2usize.min(width.saturating_sub(3));
    let prefix_width = 2usize;
    let wrap_width = width.saturating_sub(hpad * 2 + prefix_width).max(1);
    let blank = || Line::from(Span::styled(" ".repeat(width), bg));
    lines.push(blank());
    if !text.is_empty() {
        for (index, line) in wrap_text(text, wrap_width).into_iter().enumerate() {
            let prefix = if index == 0 { "❯ " } else { "  " };
            push_slab_line(
                lines,
                width,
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
    let mut image_block = None;
    if !images.is_empty() {
        image_block = Some(lines.len());
        lines.push(blank()); // caption row drawn with image overlay
        for _ in 0..TRANSCRIPT_IMAGE_ROWS {
            lines.push(blank());
        }
    }
    lines.push(blank());
    image_block
}

fn indent_lines(lines: &mut [Line<'static>], spaces: usize) {
    if spaces == 0 {
        return;
    }
    for line in lines {
        line.spans
            .insert(0, Span::styled(" ".repeat(spaces), Style::default()));
    }
}

/// Render thinking text. Collapsed shows at most two wrapped display lines
/// followed by a "+N lines" row; expanded adds a collapse row. Returns the
/// inclusive local line range of the block so any line toggles it on click.
fn render_reasoning(
    lines: &mut Vec<Line<'static>>,
    text: &str,
    expanded: bool,
    width: usize,
) -> Option<(usize, usize)> {
    let block_start = lines.len();
    let style = thinking_style();
    let wrapped: Vec<String> = wrap_text(text.trim(), width.saturating_sub(2).max(8))
        .into_iter()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let total = wrapped.len();
    if expanded {
        for (index, line) in wrapped.iter().enumerate() {
            let prefix = if index == 0 { "∴ " } else { "  " };
            lines.push(Line::from(vec![
                Span::styled(prefix.to_string(), style),
                Span::styled(line.clone(), style),
            ]));
        }
        if total > 2 {
            lines.push(Line::from(Span::styled(
                "  − collapse",
                thinking_action_style(),
            )));
            return Some((block_start, lines.len() - 1));
        }
        return None;
    }
    if total <= 2 {
        for (index, line) in wrapped.iter().enumerate() {
            let prefix = if index == 0 { "∴ " } else { "  " };
            lines.push(Line::from(vec![
                Span::styled(prefix.to_string(), style),
                Span::styled(line.clone(), style),
            ]));
        }
        return None;
    }
    let start = total - 2;
    for offset in 0..2 {
        let prefix = if offset == 0 { "∴ " } else { "  " };
        lines.push(Line::from(vec![
            Span::styled(prefix.to_string(), style),
            Span::styled(wrapped[start + offset].clone(), style),
        ]));
    }
    let hidden = total - 2;
    lines.push(Line::from(Span::styled(
        format!("  +{hidden} line{}", if hidden == 1 { "" } else { "s" }),
        thinking_action_style(),
    )));
    Some((block_start, lines.len() - 1))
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

fn turn_clock(started_at_ms: i64) -> Option<String> {
    if started_at_ms <= 0 {
        return None;
    }
    Local
        .timestamp_millis_opt(started_at_ms)
        .single()
        .map(|time| time.format("%H:%M").to_string())
}

fn render_turn_final(lines: &mut Vec<Line<'static>>, text: &str, width: usize) {
    if text.trim().is_empty() {
        return;
    }
    lines.extend(render_markdown(
        text,
        width,
        "",
        "",
        Style::default(),
        Style::default(),
    ));
}

fn render_work_narration(lines: &mut Vec<Line<'static>>, text: &str, width: usize) {
    lines.extend(render_markdown(
        text.trim(),
        width,
        "• ",
        "  ",
        dim_style(),
        Style::default(),
    ));
}

fn full_bg_line(parts: Vec<(String, Style)>, width: usize, bg: Color) -> Line<'static> {
    let mut spans = fit_spans(parts, width);
    let used: usize = spans
        .iter()
        .map(|span| UnicodeWidthStr::width(span.content.as_ref()))
        .sum();
    if used < width {
        spans.push(Span::styled(
            " ".repeat(width - used),
            Style::default().bg(bg),
        ));
    }
    Line::from(spans)
}

fn parse_hunk_start(token: &str) -> Option<u64> {
    token
        .trim_start_matches(['-', '+'])
        .split(',')
        .next()?
        .parse::<u64>()
        .ok()
}

fn parse_hunk_header(line: &str) -> Option<(u64, u64)> {
    let mut parts = line.split_whitespace();
    if parts.next()? != "@@" {
        return None;
    }
    let old = parts.next()?;
    let new = parts.next()?;
    Some((parse_hunk_start(old)?, parse_hunk_start(new)?))
}

const DIFF_PREVIEW_LINES: usize = 16;

fn render_diff_block(
    lines: &mut Vec<Line<'static>>,
    edit: &FileEdit,
    width: usize,
    expanded: bool,
    cell_id: &str,
    cell_headers: &mut Vec<(ClickAction, usize)>,
) {
    let edit_bg = if edit.status == "added" {
        DIFF_ADD_BG
    } else if edit.status == "deleted" {
        DIFF_DEL_BG
    } else {
        DIFF_BASE_BG
    };
    let is_meta = |line: &str| {
        line.starts_with("diff --git ")
            || line.starts_with("index ")
            || line.starts_with("--- ")
            || line.starts_with("+++ ")
            || line.starts_with("new file mode ")
            || line.starts_with("deleted file mode ")
    };
    let diff_lines: Vec<&str> = edit.diff.lines().filter(|line| !is_meta(line)).collect();
    let has_more = diff_lines.len() > DIFF_PREVIEW_LINES;
    let toggle = ClickAction::ToggleDiff {
        cell: cell_id.to_string(),
        path: edit.path.clone(),
    };
    let path_budget = width.saturating_sub(26).max(12);
    let arrow = if has_more {
        if expanded { "▾ " } else { "▸ " }
    } else {
        "  "
    };
    let mut header = vec![
        (format!("  {arrow}"), dim_style().bg(edit_bg)),
        (
            format!("{} ", truncate_display(&edit.path, path_budget)),
            heading_style().bg(edit_bg),
        ),
    ];
    if edit.added > 0 || edit.removed > 0 {
        header.push((format!("+{}", edit.added), success_style().bg(edit_bg)));
        header.push((" ".to_string(), Style::default().bg(edit_bg)));
        header.push((format!("-{}", edit.removed), error_style().bg(edit_bg)));
    }
    if edit.status == "added" || edit.status == "deleted" {
        header.push((format!(" {}", edit.status), dim_style().bg(edit_bg)));
    }
    if has_more {
        cell_headers.push((toggle.clone(), lines.len()));
    }
    lines.push(full_bg_line(header, width, edit_bg));

    let language = edit
        .path
        .rsplit('.')
        .next()
        .filter(|_| edit.path.contains('.'))
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut highlighter = widgets::CodeHighlighter::new(&language);
    let mut old_next = 0u64;
    let mut new_next = 0u64;
    let mut numbered = false;
    let mut shown = 0usize;
    let limit = if expanded {
        diff_lines.len()
    } else {
        DIFF_PREVIEW_LINES
    };
    for raw in &diff_lines {
        if shown >= limit {
            break;
        }
        if raw.starts_with("@@") {
            if let Some((old_start, new_start)) = parse_hunk_header(raw) {
                old_next = old_start;
                new_next = new_start;
                numbered = true;
            }
            lines.push(full_bg_line(
                vec![
                    ("  ".to_string(), Style::default().bg(edit_bg)),
                    (raw.to_string(), dim_style().bg(edit_bg)),
                ],
                width,
                edit_bg,
            ));
            shown += 1;
            continue;
        }
        let (line_no, marker, content, line_bg, content_style) =
            if let Some(rest) = raw.strip_prefix('+') {
                let n = if numbered {
                    let n = new_next;
                    new_next += 1;
                    Some(n)
                } else {
                    None
                };
                (
                    n,
                    "+",
                    rest.to_string(),
                    DIFF_ADD_BG,
                    success_style().bg(DIFF_ADD_BG),
                )
            } else if let Some(rest) = raw.strip_prefix('-') {
                let n = if numbered {
                    let n = old_next;
                    old_next += 1;
                    Some(n)
                } else {
                    None
                };
                (
                    n,
                    "-",
                    rest.to_string(),
                    DIFF_DEL_BG,
                    error_style().bg(DIFF_DEL_BG),
                )
            } else {
                let content = raw.strip_prefix(' ').unwrap_or(raw).to_string();
                let n = if numbered {
                    let n = new_next;
                    new_next += 1;
                    old_next += 1;
                    Some(n)
                } else {
                    None
                };
                (n, " ", content, edit_bg, dim_style().bg(edit_bg))
            };
        let number = line_no
            .map(|n| format!("{n:>4} "))
            .unwrap_or_else(|| "     ".to_string());
        let plain_style = match marker {
            "+" => success_style(),
            "-" => error_style(),
            _ => dim_style(),
        }
        .bg(line_bg);
        let mut parts: Vec<(String, Style)> = vec![
            ("  ".to_string(), Style::default().bg(line_bg)),
            (number, dim_style().bg(line_bg)),
            (format!("{marker} "), content_style),
        ];
        if language.is_empty() {
            parts.push((content, plain_style));
        } else {
            for token in highlighter.highlight_line(&content) {
                let is_plain = token.style.fg.is_none()
                    && token.style.bg.is_none()
                    && token.style.add_modifier.is_empty();
                let style = if is_plain {
                    plain_style
                } else {
                    token.style.bg(line_bg)
                };
                parts.push((token.content.into_owned(), style));
            }
        }
        lines.push(full_bg_line(parts, width, line_bg));
        shown += 1;
    }
    if diff_lines.len() > shown {
        cell_headers.push((toggle, lines.len()));
        lines.push(full_bg_line(
            vec![(
                format!("  … {} more lines", diff_lines.len() - shown),
                dim_style().bg(edit_bg),
            )],
            width,
            edit_bg,
        ));
    } else if expanded && has_more {
        cell_headers.push((toggle, lines.len()));
        lines.push(full_bg_line(
            vec![("  − collapse".to_string(), dim_style().bg(edit_bg))],
            width,
            edit_bg,
        ));
    }
}

fn merge_activity_edits(cells: &[CellView]) -> Vec<FileEdit> {
    let edits: Vec<FileEdit> = cells
        .iter()
        .flat_map(|cell| cell.edits.iter().cloned())
        .collect();
    merge_file_edits(edits.iter())
}

fn render_activity(
    lines: &mut Vec<Line<'static>>,
    activity: &ActivityView,
    width: usize,
    spinner: &str,
    cell_headers: &mut Vec<(ClickAction, usize)>,
) {
    if activity.cells.is_empty() {
        return;
    }
    let dim = dim_style();
    if activity.kind == ActivityKind::Notebook {
        if !activity.expanded {
            return;
        }
        for cell in &activity.cells {
            let before = lines.len();
            draw_cell(lines, cell, width.saturating_sub(2), spinner, cell_headers);
            indent_lines(&mut lines[before..], 2);
        }
        return;
    }
    let running = activity.cells.iter().any(|cell| cell.running);
    let conflicts = activity.cells.iter().filter(|cell| cell.conflict).count();
    let failures = activity
        .cells
        .iter()
        .filter(|cell| !cell.running && !cell.conflict && cell.status != 0)
        .count();
    let header_base = if running {
        accent_style().add_modifier(Modifier::BOLD)
    } else {
        dim
    };
    let edit_files = if activity.kind == ActivityKind::Edits {
        merge_activity_edits(&activity.cells)
    } else {
        Vec::new()
    };
    let effective_kind = if activity.kind == ActivityKind::Edits && edit_files.is_empty() {
        ActivityKind::Commands
    } else {
        activity.kind
    };
    let mut parts: Vec<(String, Style)> = Vec::new();
    if running {
        parts.push((format!("  {spinner} "), accent_style()));
    } else {
        parts.push((
            format!("  {} ", if activity.expanded { "▾" } else { "▸" }),
            dim,
        ));
    }
    match effective_kind {
        ActivityKind::Explore => {
            let count = activity.cells.len();
            parts.push((
                format!(
                    "Explored files · ran {count} command{}",
                    if count == 1 { "" } else { "s" }
                ),
                header_base,
            ));
        }
        ActivityKind::Commands => {
            let count = activity.cells.len();
            parts.push((
                format!("Ran {count} command{}", if count == 1 { "" } else { "s" }),
                header_base,
            ));
        }
        ActivityKind::Edits => {
            let (added, removed) = edit_totals(&edit_files);
            let count = edit_files.len();
            parts.push((
                format!(
                    "Edited {count} file{}{}",
                    if count == 1 { "" } else { "s" },
                    if added > 0 || removed > 0 { " " } else { "" }
                ),
                header_base,
            ));
            if added > 0 || removed > 0 {
                parts.push((
                    format!("+{added}"),
                    success_style().add_modifier(Modifier::DIM),
                ));
                parts.push((" ".to_string(), dim));
                parts.push((
                    format!("-{removed}"),
                    error_style().add_modifier(Modifier::DIM),
                ));
            }
        }
        ActivityKind::Notebook => {}
    }
    if failures > 0 {
        parts.push((
            format!(" · {failures} failed"),
            error_style().add_modifier(Modifier::BOLD),
        ));
    }
    if conflicts > 0 {
        parts.push((
            format!(" · {conflicts} conflict"),
            warn_style().add_modifier(Modifier::BOLD),
        ));
    }
    if running {
        parts.push((" · working…".to_string(), dim));
    }
    cell_headers.push((
        ClickAction::ToggleActivity(activity.id.clone()),
        lines.len(),
    ));
    lines.push(Line::from(fit_spans(parts, width)));
    if !activity.expanded {
        return;
    }
    if effective_kind == ActivityKind::Edits {
        for cell in &activity.cells {
            let inner = width.saturating_sub(2);
            let before = lines.len();
            render_cell_header(lines, cell, inner, spinner, cell_headers);
            indent_lines(&mut lines[before..], 2);
            if !cell.expanded {
                continue;
            }
            let cell_edits = merge_file_edits(cell.edits.iter());
            if cell_edits.is_empty() {
                let before = lines.len();
                draw_cell_body(lines, cell, inner.saturating_sub(2), spinner, cell_headers);
                indent_lines(&mut lines[before..], 2);
            } else {
                for edit in &cell_edits {
                    let expanded = cell.expanded_diffs.contains(&edit.path);
                    let before = lines.len();
                    render_diff_block(lines, edit, inner, expanded, &cell.call_id, cell_headers);
                    indent_lines(&mut lines[before..], 2);
                }
                if cell.status != 0 || cell.conflict {
                    let before = lines.len();
                    draw_cell_body(lines, cell, inner.saturating_sub(2), spinner, cell_headers);
                    indent_lines(&mut lines[before..], 2);
                }
            }
        }
    } else {
        for cell in &activity.cells {
            let before = lines.len();
            draw_cell(lines, cell, width.saturating_sub(2), spinner, cell_headers);
            indent_lines(&mut lines[before..], 2);
        }
    }
}

fn render_turn(
    lines: &mut Vec<Line<'static>>,
    item_index: Option<usize>,
    turn: &TurnView,
    width: usize,
    spinner: &str,
    cell_headers: &mut Vec<(ClickAction, usize)>,
) {
    let header_shown = turn.calls > 0 && !turn.running;
    if header_shown {
        let dim = dim_style();
        let start = lines.len();
        let mut parts: Vec<(String, Style)> = vec![
            (format!("{} ", if turn.collapsed { "▸" } else { "▾" }), dim),
            ("Worked".to_string(), dim.add_modifier(Modifier::BOLD)),
        ];
        if turn.duration_ms > 0 {
            parts.push((format!(" for {}", format_duration(turn.duration_ms)), dim));
        }
        parts.push((
            format!(
                " · {} call{}",
                turn.calls,
                if turn.calls == 1 { "" } else { "s" }
            ),
            dim,
        ));
        if !turn.files.is_empty() {
            let count = turn.files.len();
            parts.push((
                format!(" · {count} file{} ", if count == 1 { "" } else { "s" }),
                dim,
            ));
            parts.push((
                format!("+{}", turn.lines_added),
                success_style().add_modifier(Modifier::DIM),
            ));
            parts.push((" ".to_string(), dim));
            parts.push((
                format!("-{}", turn.lines_removed),
                error_style().add_modifier(Modifier::DIM),
            ));
        }
        if turn.failures > 0 {
            parts.push((
                format!(" · {} failed", turn.failures),
                error_style().add_modifier(Modifier::BOLD),
            ));
        }
        if let Some(clock) = turn_clock(turn.started_at_ms) {
            parts.push((format!(" · {clock}"), dim));
        }
        if let Some(index) = item_index {
            cell_headers.push((ClickAction::ToggleTurn(index), start));
        }
        lines.push(Line::from(fit_spans(parts, width)));
        if turn.collapsed {
            if !turn.final_text.trim().is_empty() {
                lines.push(Line::from(""));
                render_turn_final(lines, &turn.final_text, width);
            }
            return;
        }
    }
    if !turn.running && turn.calls == 0 {
        render_turn_final(lines, &turn.final_text, width);
        return;
    }
    let work_start = lines.len();
    for (work_index, work) in turn.work.iter().enumerate() {
        match work {
            WorkItem::Narration(text) => render_work_narration(lines, text, width),
            WorkItem::Reasoning { text, expanded } => {
                let toggle = render_reasoning(lines, text, *expanded, width);
                if let (Some(turn_index), Some((first, last))) = (item_index, toggle) {
                    for local in first..=last {
                        cell_headers.push((
                            ClickAction::ToggleReasoning {
                                turn: turn_index,
                                work: work_index,
                            },
                            local,
                        ));
                    }
                }
            }
            WorkItem::Activity(activity) => {
                render_activity(lines, activity, width, spinner, cell_headers);
            }
        }
    }
    let work_rendered = lines.len() > work_start;
    let answer = if turn.running {
        turn.pending_text.as_str()
    } else {
        turn.final_text.as_str()
    };
    if !answer.trim().is_empty() {
        if work_rendered || header_shown {
            lines.push(Line::from(""));
        }
        render_turn_final(lines, answer, width);
    }
}

fn render_item_at(
    item: &Item,
    item_index: Option<usize>,
    width: usize,
    spinner: &str,
    lines: &mut Vec<Line<'static>>,
    cell_headers: &mut Vec<(ClickAction, usize)>,
) -> Option<usize> {
    let dim = dim_style();
    let inner_width = width.saturating_sub(4).max(8);
    match item {
        Item::User { text, images } => return render_user_message(lines, text, images, width),
        Item::Turn(turn) => {
            let start = lines.len();
            render_turn(lines, item_index, turn, inner_width, spinner, cell_headers);
            indent_lines(&mut lines[start..], 2);
        }
        Item::Cell(cell) => {
            let start = lines.len();
            draw_cell(lines, cell, inner_width, spinner, cell_headers);
            indent_lines(&mut lines[start..], 2);
        }
        Item::Notice(text) => {
            let start = lines.len();
            push_text_lines(lines, text, inner_width, "· ", "  ", dim, dim);
            indent_lines(&mut lines[start..], 2);
        }
        Item::Error(text) => {
            let start = lines.len();
            push_text_lines(
                lines,
                text,
                inner_width,
                "✗ ",
                "  ",
                error_style(),
                error_style(),
            );
            indent_lines(&mut lines[start..], 2);
        }
        Item::PeerConflict(text) => {
            let start = lines.len();
            push_text_lines(
                lines,
                text,
                inner_width,
                "! ",
                "  ",
                warn_style(),
                warn_style(),
            );
            indent_lines(&mut lines[start..], 2);
        }
        Item::ContextEdited { accepted, text } => {
            let start = lines.len();
            let style = if *accepted {
                accent_style()
            } else {
                error_style()
            };
            push_text_lines(lines, text, inner_width, "│ ", "  ", style, style);
            indent_lines(&mut lines[start..], 2);
        }
    }
    None
}

const DOT_GLYPH_HEIGHT: usize = 5;
/// One LED pixel spans two terminal columns (dot + spacer) so the horizontal
/// pitch matches the taller terminal row height: the matrix stays square
/// instead of being stretched vertically.
const DOT_PIXEL_STRIDE: usize = 2;

fn dot_glyph(ch: char) -> Option<[&'static str; DOT_GLYPH_HEIGHT]> {
    match ch {
        'D' => Some(["110", "101", "101", "101", "110"]),
        'O' => Some(["010", "101", "101", "101", "010"]),
        'T' => Some(["111", "010", "010", "010", "010"]),
        'C' => Some(["011", "100", "100", "100", "011"]),
        'E' => Some(["111", "100", "110", "100", "111"]),
        _ => None,
    }
}

const DOT_WORDMARK_WIDTH: usize = 57;

/// Build the LED matrix rows as logical pixels: one leading blank pixel column,
/// 3-column glyphs, 1-column letter gaps and 2-column word gaps.
fn dot_wordmark_matrix(word: &str) -> Option<Vec<Vec<bool>>> {
    let mut matrix = Vec::with_capacity(DOT_GLYPH_HEIGHT);
    for row in 0..DOT_GLYPH_HEIGHT {
        let mut pixels = vec![false];
        let mut in_word = false;
        for ch in word.chars() {
            if ch == ' ' {
                pixels.extend([false, false]);
                in_word = false;
                continue;
            }
            if in_word {
                pixels.push(false);
            }
            in_word = true;
            let glyph = dot_glyph(ch)?;
            for pixel in glyph[row].chars() {
                pixels.push(pixel == '1');
            }
        }
        matrix.push(pixels);
    }
    Some(matrix)
}

fn dot_wordmark_lines(width: usize, tick: u64) -> Option<Vec<Line<'static>>> {
    if width < DOT_WORDMARK_WIDTH {
        return None;
    }
    let matrix = dot_wordmark_matrix("DOT CODE")?;
    let unlit = dim_style();
    let sweep = tick as f64 * 0.26;
    let mut lines = Vec::with_capacity(DOT_GLYPH_HEIGHT);
    for (row_index, row) in matrix.into_iter().enumerate() {
        let mut spans = Vec::with_capacity(row.len() * DOT_PIXEL_STRIDE);
        for (index, on) in row.into_iter().enumerate() {
            if index > 0 {
                spans.push(Span::styled(" ", Style::default()));
            }
            if on {
                let wave =
                    ((index as f64 * 0.42 + row_index as f64 * 0.62) - sweep).sin() * 0.5 + 0.5;
                let style = if wave > 0.80 {
                    Style::default()
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD)
                } else if wave > 0.52 {
                    accent_style()
                } else {
                    Style::default().fg(Color::Cyan)
                };
                spans.push(Span::styled("●", style));
            } else {
                spans.push(Span::styled("·", unlit));
            }
        }
        lines.push(Line::from(spans));
    }
    Some(lines)
}

#[cfg(test)]
fn dot_wordmark_static_lines(width: usize) -> Option<Vec<Line<'static>>> {
    dot_wordmark_lines(width, 0)
}

fn braille_wave_line(
    chars: usize,
    tick: u64,
    phase: f64,
    freq: f64,
    amplitude: f64,
    primary: bool,
) -> Line<'static> {
    let t = tick as f64 * 0.16;
    let mut spans = Vec::with_capacity(chars + 1);
    spans.push(Span::styled("  ", Style::default()));
    for column in 0..chars {
        let mut bits = 0u32;
        for sub in 0..2 {
            let x = (column * 2 + sub) as f64;
            let y = 1.5 + amplitude * (x * freq - t + phase).sin();
            let row = y.round().clamp(0.0, 3.0) as usize;
            let bit = match (sub, row) {
                (0, 0) => 0x01,
                (0, 1) => 0x02,
                (0, 2) => 0x04,
                (0, 3) => 0x40,
                (1, 0) => 0x08,
                (1, 1) => 0x10,
                (1, 2) => 0x20,
                (1, 3) => 0x80,
                _ => 0,
            };
            bits |= bit;
        }
        let glyph = char::from_u32(0x2800 + bits).unwrap_or(' ');
        let style = if primary {
            let glow = ((column as f64 * 0.32 - t * 0.72 + phase).sin() + 1.0) * 0.5;
            if glow > 0.72 {
                accent_style()
            } else {
                Style::default().fg(Color::Cyan)
            }
        } else {
            dim_style()
        };
        spans.push(Span::styled(glyph.to_string(), style));
    }
    Line::from(spans)
}

fn dot_wave_lines(width: usize, tick: u64) -> Vec<Line<'static>> {
    if width < 26 {
        return Vec::new();
    }
    let chars = width.saturating_sub(4).clamp(18, 62);
    vec![
        braille_wave_line(chars, tick, 0.0, 0.18, 1.45, true),
        braille_wave_line(chars, tick, std::f64::consts::PI, 0.15, 1.45, false),
    ]
}

fn render_welcome(app: &App, width: usize) -> Vec<Line<'static>> {
    let dim = dim_style();
    let anim_tick = app.tick / 2;
    let mut lines = Vec::new();
    lines.push(Line::from(""));
    if let Some(logo) = dot_wordmark_lines(width, anim_tick) {
        lines.extend(logo);
    } else {
        lines.push(Line::from(Span::styled("  Dot Code", accent_style())));
    }
    lines.push(Line::from(""));
    let waves = dot_wave_lines(width, anim_tick);
    if !waves.is_empty() {
        lines.extend(waves);
        lines.push(Line::from(""));
    }
    // Brand-only dot wave tagline (animated while the transcript is empty).
    let phase = (anim_tick as usize / 2) % 7;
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
        "  Type a request and press Enter · type / for commands · Ctrl+V pastes images",
    ));
    lines.push(Line::from(
        "  F2 model · F3 effort · F4 code mode · Ctrl+F find · Ctrl+O expand · Ctrl+R reasoning",
    ));
    lines.push(Line::from(
        "  Mouse: click Worked/activity/cell headers to toggle · wheel scrolls",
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

fn apply_hover_highlight(frame: &mut Frame, app: &App) {
    let Some((column, row)) = app.hover else {
        return;
    };
    let Some(region) = app.click_regions.iter().rev().find(|region| {
        let rect = region.rect;
        column >= rect.x
            && column < rect.x + rect.width
            && row >= rect.y
            && row < rect.y + rect.height
    }) else {
        return;
    };
    if matches!(region.action, ClickAction::ToggleReasoning { .. }) {
        let rects: Vec<Rect> = app
            .click_regions
            .iter()
            .filter(|other| other.action == region.action)
            .map(|other| other.rect)
            .collect();
        let buffer = frame.buffer_mut();
        let area = buffer.area;
        for rect in rects {
            for y in rect.top()..rect.bottom() {
                for x in rect.left()..rect.right().min(area.right()) {
                    if y < area.bottom() {
                        buffer[(x, y)].bg = THINKING_HOVER_BG;
                    }
                }
            }
        }
        return;
    }
    let rect = region.rect;
    let buffer = frame.buffer_mut();
    let area = buffer.area;
    for y in rect.top()..rect.bottom() {
        for x in rect.left()..rect.right() {
            if x < area.right() && y < area.bottom() {
                let cell = &mut buffer[(x, y)];
                if cell.symbol().trim().is_empty() {
                    continue;
                }
                cell.fg = Color::Cyan;
                cell.modifier.remove(Modifier::DIM);
            }
        }
    }
}

pub fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    app.click_regions.clear();
    let composer_height = composer_height_for(app, area.width, area.height);
    let chunks = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(3),
        Constraint::Length(1),
        Constraint::Length(composer_height),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .split(area);
    draw_header(frame, chunks[0], app);
    draw_transcript(frame, chunks[1], app);
    draw_transcript_overlays(frame, chunks[1], app);
    // One blank row keeps the running/thinking overlay off the composer slab.
    draw_composer(frame, chunks[3], app);
    draw_info_line(frame, chunks[4], app);
    draw_hints_line(frame, chunks[5], app);
    if app.picker.is_some() {
        draw_picker(frame, area, app);
    } else if app.active_overlay().is_some() {
        draw_list_overlay(frame, area, app);
    } else if let Some(matches) = app.slash_palette() {
        if !matches.is_empty() {
            draw_slash_palette(frame, chunks[3], area, app, &matches);
        }
    }
    apply_hover_highlight(frame, app);
    capture_screen(frame, app);
}

fn fill_screen_row(buffer: &Buffer, area: Rect, y: u16, row: &mut Vec<String>) {
    let width = area.width as usize;
    row.resize_with(width, String::new);
    for cell in row.iter_mut() {
        cell.clear();
    }
    let mut x = area.left();
    let mut col = 0usize;
    while x < area.right() && col < width {
        let symbol = buffer[(x, y)].symbol();
        row[col].push_str(symbol);
        let cells = UnicodeWidthStr::width(symbol).max(1) as u16;
        let step = cells.min(area.right().saturating_sub(x));
        x += step;
        col += step as usize;
    }
}

#[cfg(test)]
fn screen_row(buffer: &Buffer, area: Rect, y: u16) -> Vec<String> {
    let mut row = Vec::new();
    fill_screen_row(buffer, area, y, &mut row);
    row
}

fn capture_screen(frame: &mut Frame, app: &mut App) {
    let buffer = frame.buffer_mut();
    let area = buffer.area;
    // Screen text is only needed for drag-copy; skip rebuilding all cells on
    // ordinary redraws (hover, streaming, animation) to keep mouse motion cheap.
    if app.selection.is_some() || app.drag_start.is_some() {
        let height = area.height as usize;
        app.screen_cells.resize_with(height, Vec::new);
        for (row_index, y) in (area.top()..area.bottom()).enumerate() {
            fill_screen_row(buffer, area, y, &mut app.screen_cells[row_index]);
        }
        app.screen_cells.truncate(height);
    }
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

fn header_lines(app: &App, width: usize) -> Vec<Line<'static>> {
    let cwd = app
        .info
        .as_ref()
        .map(|info| info.cwd.display().to_string())
        .unwrap_or_else(|| app.cwd_for_new.display().to_string());
    let version = env!("CARGO_PKG_VERSION");
    vec![
        Line::from(vec![
            Span::styled("  >_ ", accent_style()),
            Span::styled(format!("dot-code (v{version})"), accent_style()),
        ]),
        Line::from(Span::styled(
            format!("  {}", truncate_display(&cwd, width.saturating_sub(2))),
            Style::default(),
        )),
        Line::from(Span::styled("  permissions: unrestricted", dim_style())),
    ]
}

fn draw_header(frame: &mut Frame, area: Rect, app: &App) {
    let lines = header_lines(app, area.width as usize);
    frame.render_widget(Paragraph::new(Text::from(lines)), area);
}

fn draw_transcript_overlays(frame: &mut Frame, area: Rect, app: &mut App) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let bottom = Rect::new(area.x, area.y + area.height - 1, area.width, 1);
    let mut right_used = 0u16;
    if !app.auto_scroll {
        let label = " ↓ Back to bottom ";
        let width = UnicodeWidthStr::width(label).min(area.width as usize) as u16;
        let rect = Rect::new(
            bottom.x + bottom.width.saturating_sub(width),
            bottom.y,
            width,
            1,
        );
        frame.render_widget(Clear, rect);
        frame
            .buffer_mut()
            .set_style(rect, Style::default().bg(OVERLAY_BG));
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(label, dim_style()))),
            rect,
        );
        app.click_regions.push(ClickRegion {
            rect,
            action: ClickAction::FollowBottom,
        });
        right_used = right_used.saturating_add(width + 1);
    }
    let Some(running) = &app.running else {
        return;
    };
    let secs = running.started.elapsed().as_secs();
    let elapsed = running.started.elapsed().as_secs_f64().max(0.001);
    let token_rate = app.output_tokens as f64 / elapsed;
    let verb = running_verb(app, secs);
    let symbol = running_symbol(app.tick / 2);
    let budget = area.width.saturating_sub(right_used) as usize;
    if budget < 8 {
        return;
    }
    let long_tail = format!(
        " · {secs}s · ↓ {} tokens · {:.1} tok/s ",
        format_tokens(app.output_tokens),
        token_rate
    );
    let short_tail = format!(" · {secs}s · {:.1} tok/s ", token_rate);
    let verb_width = UnicodeWidthStr::width(verb.as_str()) + 3;
    let tail = if verb_width + UnicodeWidthStr::width(long_tail.as_str()) <= budget {
        long_tail
    } else {
        short_tail
    };
    let plain = format!(" {symbol} {verb}{tail}");
    let width = UnicodeWidthStr::width(plain.as_str()).min(budget).max(1) as u16;
    let rect = Rect::new(bottom.x, bottom.y, width, 1);
    frame.render_widget(Clear, rect);
    frame
        .buffer_mut()
        .set_style(rect, Style::default().bg(OVERLAY_BG));
    let mut parts: Vec<(String, Style)> = vec![(format!(" {symbol} "), accent_style())];
    parts.extend(
        shimmer_line(&verb, app.tick)
            .into_iter()
            .map(|span| (span.content.into_owned(), span.style)),
    );
    parts.push((tail, dim_style()));
    frame.render_widget(
        Paragraph::new(Line::from(fit_spans(parts, width as usize))),
        rect,
    );
}

fn item_has_running_work(item: &Item) -> bool {
    match item {
        Item::Cell(cell) => cell.running,
        Item::Turn(turn) => {
            turn.running
                || turn.work.iter().any(|work| match work {
                    WorkItem::Activity(activity) => activity.cells.iter().any(|cell| cell.running),
                    _ => false,
                })
        }
        _ => false,
    }
}

fn scale_cell_widths(mut widths: Vec<u16>, available: u16) -> Vec<u16> {
    if widths.iter().sum::<u16>() > available {
        let scale = f64::from(available) / f64::from(widths.iter().sum::<u16>());
        widths = widths
            .iter()
            .map(|width| ((f64::from(*width) * scale).floor() as u16).max(3))
            .collect();
        while widths.iter().sum::<u16>() > available {
            if let Some(slot) = widths
                .iter_mut()
                .filter(|width| **width > 3)
                .max_by_key(|width| **width)
            {
                *slot -= 1;
            } else {
                break;
            }
        }
    }
    widths
}

struct TranscriptImageDraw {
    key: u64,
    summary: ImageSummary,
    x: u16,
    width: u16,
}

fn render_transcript_images(
    frame: &mut Frame,
    area: Rect,
    app: &mut App,
    blocks: &[(usize, Vec<ImageSummary>)],
    visible_start: usize,
    visible_end: usize,
) {
    if area.width < 16 || area.height == 0 {
        return;
    }
    let width = area.width as usize;
    let hpad = 2usize.min(width.saturating_sub(3));
    let content_x = area.x + (hpad + 2) as u16;
    let content_width = width.saturating_sub(hpad * 2 + 2).max(4) as u16;
    let image_rows = TRANSCRIPT_IMAGE_ROWS as u16;
    let mut layout: Vec<(usize, Vec<TranscriptImageDraw>)> = Vec::new();
    for (block_start, images) in blocks {
        let count = images.len();
        if count == 0 {
            continue;
        }
        let gaps = TRANSCRIPT_IMAGE_GAP * count.saturating_sub(1) as u16;
        let available = content_width.saturating_sub(gaps).max(4);
        let mut widths = Vec::with_capacity(count);
        let mut keys = Vec::with_capacity(count);
        for image in images {
            let key = image_summary_key(image);
            keys.push(key);
            let width = app
                .image_protocol_for(key, image)
                .map(|protocol| {
                    protocol
                        .size_for(
                            Resize::Fit(Some(FilterType::Lanczos3)),
                            Size::new(content_width, image_rows),
                        )
                        .width
                })
                .unwrap_or(0)
                .max(4);
            widths.push(width);
        }
        let widths = scale_cell_widths(widths, available);
        let mut x = content_x;
        let mut draws = Vec::with_capacity(count);
        for (index, width) in widths.into_iter().enumerate() {
            draws.push(TranscriptImageDraw {
                key: keys[index],
                summary: images[index].clone(),
                x,
                width,
            });
            x += width + TRANSCRIPT_IMAGE_GAP;
        }
        layout.push((*block_start, draws));
    }
    for (block_start, draws) in &layout {
        if *block_start >= visible_start && *block_start < visible_end {
            let y = area.y + (*block_start - visible_start) as u16;
            for (index, draw) in draws.iter().enumerate() {
                let label = image_badge(index);
                frame
                    .buffer_mut()
                    .set_string(draw.x, y, &label, accent_style().bg(SLAB_BG));
            }
        }
    }
    let pad = image_rows + 2;
    let temp_height = area.height.saturating_add(pad.saturating_mul(2));
    let temp_area = Rect::new(0, 0, area.width, temp_height);
    let mut temp = Buffer::empty(temp_area);
    {
        let frame_buffer = frame.buffer_mut();
        for sy in 0..area.height {
            for sx in 0..area.width {
                temp[(sx, pad + sy)] = frame_buffer[(area.x + sx, area.y + sy)].clone();
            }
        }
    }
    let mut drew = false;
    for (block_start, draws) in &layout {
        let image_top = block_start + 1;
        let rel_top = image_top as i64 - visible_start as i64;
        if rel_top >= area.height as i64 || rel_top + image_rows as i64 <= 0 {
            continue;
        }
        let y = (pad as i64 + rel_top) as u16;
        for draw in draws {
            let rect = Rect::new(draw.x - area.x, y, draw.width, image_rows);
            if let Some(state) = app.image_protocol_for(draw.key, &draw.summary) {
                let widget = StatefulImage::<ratatui_image::protocol::StatefulProtocol>::default()
                    .resize(Resize::Fit(Some(FilterType::Lanczos3)));
                StatefulWidget::render(widget, rect, &mut temp, state);
                drew = true;
            }
        }
    }
    if drew {
        let frame_buffer = frame.buffer_mut();
        for sy in 0..area.height {
            for sx in 0..area.width {
                frame_buffer[(area.x + sx, area.y + sy)] = temp[(sx, pad + sy)].clone();
            }
        }
    }
}

fn draw_transcript(frame: &mut Frame, area: Rect, app: &mut App) {
    let width = area.width as usize;
    let spinner = SPINNER[(app.tick as usize / 2) % SPINNER.len()];
    let items_version = app.items.version();
    let running = app.items.iter().any(item_has_running_work);
    let reuse_all = app.render_cache.width == width
        && app.render_cache.items_version == items_version
        && app.render_cache.entries.len() == app.items.len()
        && (!running || app.render_cache.spinner == spinner);

    let mut old_entries = std::mem::take(&mut app.render_cache.entries);
    if app.render_cache.width != width {
        old_entries.clear();
        app.render_cache.width = width;
    }
    let entries: Vec<CachedRender> = if reuse_all {
        old_entries
    } else {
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
                    let mut image_block = render_item_at(
                        item,
                        Some(index),
                        width,
                        spinner,
                        &mut lines,
                        &mut cell_headers,
                    );
                    if index > 0 && matches!(item, Item::User { .. }) {
                        lines.insert(0, Line::from(""));
                        image_block = image_block.map(|start| start + 1);
                    }
                    lines.push(Line::from(""));
                    CachedRender {
                        key,
                        lines,
                        cell_headers,
                        image_block,
                    }
                }
            };
            entries.push(entry);
        }
        entries
    };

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
    let mut image_blocks: Vec<(usize, Vec<ImageSummary>)> = Vec::new();
    if app.items.is_empty() {
        for (index, line) in intro.iter().enumerate() {
            if index >= visible_start && index < visible_end {
                visible.push(line.clone());
            }
        }
    } else {
        let mut offset = 0usize;
        for (entry_index, entry) in entries.iter().enumerate() {
            let entry_end = offset + entry.lines.len();
            if entry_end > visible_start && offset < visible_end {
                for (local_index, line) in entry.lines.iter().enumerate() {
                    let global = offset + local_index;
                    if global >= visible_start && global < visible_end {
                        visible.push(line.clone());
                    }
                }
                if let Some(local_start) = entry.image_block {
                    let block_start = offset + local_start;
                    let block_end = block_start + 1 + TRANSCRIPT_IMAGE_ROWS;
                    if block_end > visible_start && block_start < visible_end {
                        if let Some(Item::User { images, .. }) = app.items.get(entry_index) {
                            if !images.is_empty() {
                                image_blocks.push((block_start, images.clone()));
                            }
                        }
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
    if !image_blocks.is_empty() {
        render_transcript_images(frame, area, app, &image_blocks, visible_start, visible_end);
    }
    app.render_cache.entries = entries;
    app.render_cache.items_version = items_version;
    app.render_cache.spinner = spinner;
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

fn push_action_row(
    lines: &mut Vec<Line<'static>>,
    text: String,
    action: ClickAction,
    cell_headers: &mut Vec<(ClickAction, usize)>,
) {
    cell_headers.push((action, lines.len()));
    lines.push(Line::from(Span::styled(text, dim_style())));
}

fn render_cell_header(
    lines: &mut Vec<Line<'static>>,
    cell: &CellView,
    width: usize,
    spinner: &str,
    cell_headers: &mut Vec<(ClickAction, usize)>,
) {
    let dim = dim_style();
    let subtle = matches!(cell.action.as_str(), "stack" | "pop" | "help");
    let (glyph, glyph_style, text_style) = if cell.running {
        (
            spinner.to_string(),
            accent_style(),
            accent_style().add_modifier(Modifier::BOLD),
        )
    } else if cell.conflict {
        (
            "!".to_string(),
            warn_style().add_modifier(Modifier::BOLD),
            warn_style().add_modifier(Modifier::BOLD),
        )
    } else if cell.status != 0 {
        (
            "✗".to_string(),
            error_style().add_modifier(Modifier::BOLD),
            error_style().add_modifier(Modifier::BOLD),
        )
    } else {
        (if cell.expanded { "▾" } else { "▸" }.to_string(), dim, dim)
    };
    let mut meta_parts: Vec<(String, Style)> = Vec::new();
    let push_sep = |parts: &mut Vec<(String, Style)>| {
        if !parts.is_empty() {
            parts.push(("  ".to_string(), dim));
        }
    };
    if cell.running {
        meta_parts.push(("working…".to_string(), dim));
    } else {
        if !subtle {
            push_sep(&mut meta_parts);
            meta_parts.push((format!("{}ms", cell.duration_ms), dim));
        }
        if cell.status != 0 {
            push_sep(&mut meta_parts);
            meta_parts.push((
                format!("exit {}", cell.status),
                error_style().add_modifier(Modifier::BOLD),
            ));
        }
        if cell.conflict {
            push_sep(&mut meta_parts);
            meta_parts.push((
                "conflict".to_string(),
                warn_style().add_modifier(Modifier::BOLD),
            ));
        }
        if let Some(table) = &cell.table {
            push_sep(&mut meta_parts);
            meta_parts.push((format!("{} rows", table.total_rows), dim));
        }
        if !cell.edits.is_empty() {
            let (added, removed) = edit_totals(&cell.edits);
            if added > 0 || removed > 0 {
                push_sep(&mut meta_parts);
                meta_parts.push((
                    format!("+{added}"),
                    success_style().add_modifier(Modifier::DIM),
                ));
                meta_parts.push((" ".to_string(), dim));
                meta_parts.push((
                    format!("-{removed}"),
                    error_style().add_modifier(Modifier::DIM),
                ));
            }
        } else if !subtle && widgets::is_diff_output(&cell.output) {
            let (added, removed) = widgets::diff_stats(&cell.output);
            if added > 0 || removed > 0 {
                push_sep(&mut meta_parts);
                meta_parts.push((
                    format!("+{added}"),
                    success_style().add_modifier(Modifier::DIM),
                ));
                meta_parts.push((" ".to_string(), dim));
                meta_parts.push((
                    format!("-{removed}"),
                    error_style().add_modifier(Modifier::DIM),
                ));
            }
        }
        if !subtle && cell.output.len() >= 1024 {
            push_sep(&mut meta_parts);
            meta_parts.push((format_size(cell.output.len()), dim));
        }
    }
    let meta_width: usize = meta_parts
        .iter()
        .map(|(text, _)| UnicodeWidthStr::width(text.as_str()))
        .sum();
    let glyph_text = format!(" {glyph} ");
    let glyph_width = UnicodeWidthStr::width(glyph_text.as_str());
    let action = cell.action.trim();
    let action_width = UnicodeWidthStr::width(action);
    let tool = cell.tool.trim();
    let tool_width = UnicodeWidthStr::width(tool);
    let description = cell.description.trim();
    let sep_width = 2usize;
    let fixed_width = glyph_width
        + action_width
        + sep_width
        + tool_width
        + if description.is_empty() { 0 } else { sep_width }
        + if meta_parts.is_empty() {
            0
        } else {
            sep_width + meta_width
        };
    let desc_budget = width.saturating_sub(fixed_width).max(4);
    let description = if description.is_empty() {
        String::new()
    } else {
        truncate_display(description, desc_budget)
    };
    let mut parts: Vec<(String, Style)> = vec![
        (glyph_text, glyph_style),
        (action.to_string(), text_style),
        ("  ".to_string(), dim),
    ];
    if !description.is_empty() {
        parts.push((description, text_style));
        parts.push(("  ".to_string(), dim));
    }
    parts.push((tool.to_string(), text_style));
    let left_width: usize = parts
        .iter()
        .map(|(text, _)| UnicodeWidthStr::width(text.as_str()))
        .sum();
    if !meta_parts.is_empty() {
        let gap = width.saturating_sub(left_width + meta_width).max(2);
        parts.push((" ".repeat(gap), dim));
        parts.extend(meta_parts);
    }
    cell_headers.push((ClickAction::ToggleCell(cell.call_id.clone()), lines.len()));
    lines.push(Line::from(fit_spans(parts, width)));
}

fn draw_cell_body(
    lines: &mut Vec<Line<'static>>,
    cell: &CellView,
    width: usize,
    _spinner: &str,
    cell_headers: &mut Vec<(ClickAction, usize)>,
) {
    let dim = dim_style();
    const PREVIEW_LINES: usize = 5;
    let output_expanded = cell.output_expanded;
    let code_lines = if cell.code.trim().is_empty() {
        Vec::new()
    } else {
        wrap_text(&cell.code, width.saturating_sub(7).max(8))
    };
    let total_code = code_lines.len();
    let code_limit = if output_expanded {
        total_code
    } else {
        total_code.min(PREVIEW_LINES)
    };
    let mut code_highlighter = widgets::CodeHighlighter::new(&cell.tool);
    for line in code_lines.iter().take(code_limit) {
        let mut spans = vec![Span::styled("     ", dim)];
        spans.extend(code_highlighter.highlight_line(line));
        lines.push(Line::from(spans));
    }
    if total_code > code_limit {
        push_action_row(
            lines,
            format!("     … {} more code lines", total_code - code_limit),
            ClickAction::ToggleOutput(cell.call_id.clone()),
            cell_headers,
        );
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
    let wrap_width = width.saturating_sub(7).max(8);
    let output_style = if cell.status == 0 {
        Style::default()
    } else {
        error_style()
    };
    let mut output_lines: Vec<Line<'static>> = Vec::new();
    let mut json_highlighter = widgets::CodeHighlighter::new("json");
    for raw in rendered.lines() {
        for piece in wrap_text(raw, wrap_width) {
            let mut spans = vec![Span::styled("     ", dim)];
            if is_diff {
                spans.push(Span::styled(piece, widgets::diff_line_style(raw)));
            } else if is_json {
                spans.extend(json_highlighter.highlight_line(&piece));
            } else {
                spans.push(Span::styled(piece, output_style));
            }
            output_lines.push(Line::from(spans));
        }
    }
    let total_output = output_lines.len();
    let output_limit = if output_expanded {
        total_output
    } else {
        total_output.min(PREVIEW_LINES)
    };
    lines.extend(output_lines.into_iter().take(output_limit));
    if total_output > output_limit {
        push_action_row(
            lines,
            format!("     … {} more output lines", total_output - output_limit),
            ClickAction::ToggleOutput(cell.call_id.clone()),
            cell_headers,
        );
    }
    if let Some(table) = &cell.table {
        lines.extend(widgets::table_lines(table));
        lines.push(Line::from(Span::styled(
            format!(
                "     {} row{} total",
                table.total_rows,
                if table.total_rows == 1 { "" } else { "s" }
            ),
            dim,
        )));
    }
    if !cell.output_path.is_empty() {
        lines.push(Line::from(Span::styled(
            format!("     ⤷ {}", cell.output_path),
            dim,
        )));
    }
    if output_expanded && (total_code > PREVIEW_LINES || total_output > PREVIEW_LINES) {
        push_action_row(
            lines,
            "     − collapse output".to_string(),
            ClickAction::ToggleOutput(cell.call_id.clone()),
            cell_headers,
        );
    }
}

fn draw_cell(
    lines: &mut Vec<Line<'static>>,
    cell: &CellView,
    width: usize,
    spinner: &str,
    cell_headers: &mut Vec<(ClickAction, usize)>,
) {
    render_cell_header(lines, cell, width, spinner, cell_headers);
    if cell.expanded {
        draw_cell_body(lines, cell, width, spinner, cell_headers);
    }
}

struct ComposerGlyph {
    text: String,
    image: bool,
    cursor_before: usize,
    width: usize,
}

struct ComposerLayoutLine {
    glyphs: Vec<ComposerGlyph>,
    start_cursor: usize,
    end_cursor: usize,
}

fn composer_hpad(width: u16) -> usize {
    2usize.min(width.saturating_sub(3) as usize)
}

fn composer_wrap_width(width: u16) -> usize {
    let hpad = composer_hpad(width);
    (width as usize).saturating_sub(hpad * 2 + 2).max(4)
}

fn composer_image_ordinals(pieces: &[ComposerPiece]) -> std::collections::HashMap<u64, usize> {
    let mut ordinals = std::collections::HashMap::new();
    let mut order = 0usize;
    for piece in pieces {
        if let ComposerPiece::Image(id) = piece {
            order += 1;
            ordinals.insert(*id, order);
        }
    }
    ordinals
}

fn composer_layout(pieces: &[ComposerPiece], wrap_width: usize) -> Vec<ComposerLayoutLine> {
    let wrap_width = wrap_width.max(1);
    let ordinals = composer_image_ordinals(pieces);
    let mut lines: Vec<ComposerLayoutLine> = Vec::new();
    let mut glyphs: Vec<ComposerGlyph> = Vec::new();
    let mut width = 0usize;
    let mut start_cursor = 0usize;
    for (index, piece) in pieces.iter().enumerate() {
        match piece {
            ComposerPiece::Char('\n') => {
                lines.push(ComposerLayoutLine {
                    glyphs: std::mem::take(&mut glyphs),
                    start_cursor,
                    end_cursor: index,
                });
                width = 0;
                start_cursor = index + 1;
            }
            ComposerPiece::Char(ch) => {
                let ch_width = ch.width().unwrap_or(0);
                if width + ch_width > wrap_width && !glyphs.is_empty() {
                    lines.push(ComposerLayoutLine {
                        glyphs: std::mem::take(&mut glyphs),
                        start_cursor,
                        end_cursor: index,
                    });
                    width = 0;
                    start_cursor = index;
                }
                glyphs.push(ComposerGlyph {
                    text: ch.to_string(),
                    image: false,
                    cursor_before: index,
                    width: ch_width,
                });
                width += ch_width;
            }
            ComposerPiece::Image(id) => {
                let ordinal = ordinals.get(id).copied().unwrap_or(1);
                let label = format!("[Image{ordinal}]");
                let label_width = UnicodeWidthStr::width(label.as_str());
                if width + label_width > wrap_width && !glyphs.is_empty() {
                    lines.push(ComposerLayoutLine {
                        glyphs: std::mem::take(&mut glyphs),
                        start_cursor,
                        end_cursor: index,
                    });
                    width = 0;
                    start_cursor = index;
                }
                glyphs.push(ComposerGlyph {
                    text: label,
                    image: true,
                    cursor_before: index,
                    width: label_width,
                });
                width += label_width;
            }
        }
    }
    lines.push(ComposerLayoutLine {
        glyphs,
        start_cursor,
        end_cursor: pieces.len(),
    });
    lines
}

fn composer_line_boundaries(line: &ComposerLayoutLine) -> Vec<(usize, usize)> {
    let mut boundaries = Vec::with_capacity(line.glyphs.len() + 1);
    boundaries.push((0, line.start_cursor));
    let mut col = 0usize;
    for glyph in &line.glyphs {
        col += glyph.width;
        boundaries.push((col, glyph.cursor_before + 1));
    }
    if boundaries.last().map(|(_, cursor)| *cursor) != Some(line.end_cursor) {
        boundaries.push((col, line.end_cursor));
    }
    boundaries
}

fn composer_cursor_position(lines: &[ComposerLayoutLine], cursor: usize) -> (usize, usize) {
    let mut found = (0, 0);
    for (line_index, line) in lines.iter().enumerate() {
        for (col, boundary) in composer_line_boundaries(line) {
            if boundary == cursor {
                found = (line_index, col);
            }
        }
    }
    found
}

fn composer_height_for(app: &App, width: u16, terminal_height: u16) -> u16 {
    let lines = composer_layout(&app.composer, composer_wrap_width(width))
        .len()
        .max(1);
    let max_height = terminal_height.saturating_sub(3 + 3 + 1 + 1 + 1).max(3);
    ((lines + 2) as u16).clamp(3, max_height)
}

fn draw_composer(frame: &mut Frame, area: Rect, app: &mut App) {
    app.composer_area = area;
    app.composer_hit_lines.clear();
    if area.width == 0 || area.height == 0 {
        return;
    }
    frame.render_widget(Clear, area);
    frame
        .buffer_mut()
        .set_style(area, Style::default().bg(SLAB_BG));
    let height = area.height as usize;
    let hpad = composer_hpad(area.width);
    let wrap_width = composer_wrap_width(area.width);
    let layout = composer_layout(&app.composer, wrap_width);
    let visible_rows = height.saturating_sub(2).max(1);
    let cursor_line = composer_cursor_position(&layout, app.composer_cursor).0;
    let start = if layout.len() <= visible_rows {
        0
    } else {
        cursor_line
            .saturating_sub(visible_rows - 1)
            .min(layout.len() - visible_rows)
    };
    let placeholder = if app.running.is_some() {
        "queued follow-up… Esc/Ctrl+C to interrupt"
    } else {
        "Ask dot-code to do anything"
    };
    let x_origin = area.x + (hpad + 2) as u16;
    let mut lines: Vec<Line<'static>> = Vec::new();
    if app.composer.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled(" ".repeat(hpad), Style::default()),
            Span::styled("❯ ", accent_style()),
            Span::styled(placeholder.to_string(), dim_style()),
        ]));
        let y = area.y + 1;
        app.composer_hit_lines.push(ComposerHitLine {
            y,
            boundaries: vec![(x_origin, 0)],
        });
    } else {
        lines.push(Line::from(""));
        for (visible_offset, line) in layout.iter().skip(start).take(visible_rows).enumerate() {
            let line_index = start + visible_offset;
            let prefix = if line_index == 0 { "❯ " } else { "  " };
            let mut spans = vec![
                Span::styled(" ".repeat(hpad), Style::default()),
                Span::styled(
                    prefix.to_string(),
                    if line_index == 0 {
                        accent_style()
                    } else {
                        dim_style()
                    },
                ),
            ];
            for glyph in &line.glyphs {
                let style = if glyph.image {
                    accent_style()
                } else {
                    Style::default()
                };
                spans.push(Span::styled(glyph.text.clone(), style));
            }
            lines.push(Line::from(spans));
            let y = area.y + 1 + visible_offset as u16;
            let mut boundaries = Vec::with_capacity(line.glyphs.len() + 1);
            let mut col = 0usize;
            boundaries.push((x_origin, line.start_cursor));
            for glyph in &line.glyphs {
                col += glyph.width;
                boundaries.push((x_origin.saturating_add(col as u16), glyph.cursor_before + 1));
            }
            if boundaries.last().map(|(_, cursor)| *cursor) != Some(line.end_cursor) {
                boundaries.push((x_origin.saturating_add(col as u16), line.end_cursor));
            }
            app.composer_hit_lines
                .push(ComposerHitLine { y, boundaries });
        }
    }
    while lines.len() < height {
        lines.push(Line::from(""));
    }
    frame.render_widget(
        Paragraph::new(Text::from(lines)).style(Style::default().bg(SLAB_BG)),
        area,
    );
    if app.composer.is_empty() {
        let y = area.y + 1;
        frame.set_cursor_position((x_origin, y.min(area.y + area.height - 1)));
    } else {
        let (line_index, col) = composer_cursor_position(&layout, app.composer_cursor);
        if let Some(rel) = line_index.checked_sub(start) {
            if rel < visible_rows {
                let y = area.y + 1 + rel as u16;
                let x = x_origin.saturating_add(col as u16);
                frame.set_cursor_position((
                    x.min(area.x + area.width.saturating_sub(1)),
                    y.min(area.y + area.height.saturating_sub(1)),
                ));
            }
        }
    }
}

fn draw_info_line(frame: &mut Frame, area: Rect, app: &App) {
    let width = area.width as usize;
    let dim = dim_style();
    let model = app
        .current_model()
        .unwrap_or_else(|| "no model".to_string());
    let tool = app
        .info
        .as_ref()
        .map(|info| info.tool.as_str())
        .unwrap_or("auto");
    let cwd = app
        .info
        .as_ref()
        .map(|info| info.cwd.display().to_string())
        .unwrap_or_else(|| app.cwd_for_new.display().to_string());
    let mut parts: Vec<(String, Style)> = vec![("  ".to_string(), dim)];
    parts.push((model, heading_style()));
    if let Some(effort) = app.current_effort() {
        parts.push((" · ".to_string(), dim));
        parts.push((effort, Style::default()));
    }
    parts.push((" · ".to_string(), dim));
    parts.push((tool.to_string(), Style::default()));
    parts.push((" · ".to_string(), dim));
    parts.push((cwd.clone(), dim));
    if let Some(info) = &app.info {
        let title = info.title.trim();
        let cwd_tail = std::path::Path::new(&cwd)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        let name = info.name.as_deref().map(str::trim).unwrap_or("");
        let role = info.role.as_deref().map(str::trim).unwrap_or("");
        let mut label_parts: Vec<String> = Vec::new();
        if !title.is_empty() && title != cwd_tail {
            label_parts.push(title.to_string());
        }
        if !name.is_empty() {
            label_parts.push(format!("@{name}"));
        }
        if !role.is_empty() {
            label_parts.push(role.to_string());
        }
        if !label_parts.is_empty() {
            parts.push((" · ".to_string(), dim));
            parts.push((label_parts.join(" "), heading_style()));
        }
    }
    if !app.peer_alerts.is_empty() {
        parts.push((" · ".to_string(), dim));
        parts.push((
            "! conflict".to_string(),
            warn_style().add_modifier(Modifier::BOLD),
        ));
    }
    if !app.followups.is_empty() {
        parts.push((" · ".to_string(), dim));
        parts.push((format!("queued {}", app.followups.len()), warn_style()));
    }
    let mut right: Vec<(String, Style)> = Vec::new();
    if app.context_window.is_some_and(|window| window > 0) || app.context_tokens > 0 {
        let (text, style) = match app.context_window.filter(|window| *window > 0) {
            Some(window) => {
                let ratio = app.context_tokens as f64 / window as f64;
                let style = if ratio >= 0.9 {
                    error_style()
                } else if ratio >= 0.7 {
                    warn_style()
                } else {
                    dim
                };
                (
                    format!(
                        "ctx {}/{} ({:.0}%)",
                        format_tokens(app.context_tokens),
                        format_tokens(window),
                        ratio * 100.0
                    ),
                    style,
                )
            }
            None => (format!("ctx {}", format_tokens(app.context_tokens)), dim),
        };
        right.push((text, style));
    }
    if app.input_tokens > 0 {
        let rate = app.cached_tokens as f64 / app.input_tokens as f64 * 100.0;
        if !right.is_empty() {
            right.push(("  ".to_string(), dim));
        }
        right.push((format!("cache {rate:.0}%"), dim));
    }
    let right_width: usize = right
        .iter()
        .map(|(text, _)| UnicodeWidthStr::width(text.as_str()))
        .sum();
    if right_width > 0 && width > right_width {
        let left_budget = width.saturating_sub(right_width + 1);
        let mut spans = fit_spans(parts, left_budget);
        let used: usize = spans
            .iter()
            .map(|span| UnicodeWidthStr::width(span.content.as_ref()))
            .sum();
        let pad = width.saturating_sub(used + right_width).max(1);
        spans.push(Span::styled(" ".repeat(pad), Style::default()));
        spans.extend(
            right
                .into_iter()
                .map(|(text, style)| Span::styled(text, style)),
        );
        frame.render_widget(Paragraph::new(Line::from(spans)), area);
    } else {
        frame.render_widget(Paragraph::new(Line::from(fit_spans(parts, width))), area);
    }
}

fn draw_hints_line(frame: &mut Frame, area: Rect, app: &App) {
    let width = area.width as usize;
    let dim = dim_style();
    if let Some(search) = &app.search {
        let total = search.matches.len();
        let current = if total == 0 { 0 } else { search.selected + 1 };
        let query = truncate_display(&search.query, width.saturating_sub(60).max(10));
        let parts = vec![
            ("  Find: ".to_string(), accent_style()),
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
    let mut parts: Vec<(String, Style)> = vec![("  ".to_string(), dim)];
    if let Some(notice) = app.active_notice() {
        parts.push(("· ".to_string(), dim));
        parts.push((notice.replace('\n', " ⏎ "), accent_style()));
    } else {
        let hints = if app.running.is_some() {
            "Enter queue · Esc/Ctrl+C cancel · / commands"
        } else if width >= 110 {
            "Enter send · Ctrl+J newline · / commands · Ctrl+V image · Ctrl+O expand · Ctrl+F find · Ctrl+Q quit"
        } else {
            "Enter send · Ctrl+J newline · / commands · Ctrl+F find · Ctrl+Q quit"
        };
        parts.push((hints.to_string(), dim));
    }
    frame.render_widget(Paragraph::new(Line::from(fit_spans(parts, width))), area);
}

fn fill_slab(frame: &mut Frame, rect: Rect) {
    frame.render_widget(Clear, rect);
    frame
        .buffer_mut()
        .set_style(rect, Style::default().bg(SLAB_BG));
}

fn draw_slash_palette(
    frame: &mut Frame,
    composer_area: Rect,
    area: Rect,
    app: &App,
    matches: &[&'static SlashCommand],
) {
    let available_height = composer_area.y.saturating_sub(area.y.saturating_add(2)) as usize;
    let height = (matches.len() + 2).min(10).min(available_height);
    if height < 3 {
        return;
    }
    let selected = app.slash_selected.min(matches.len() - 1);
    let y = composer_area.y.saturating_sub(height as u16);
    let popup = Rect::new(area.x, y, area.width, height as u16);
    fill_slab(frame, popup);
    let title = format!(
        "Commands {}/{} · ↑↓ select · Tab complete · Enter run · Esc clear",
        selected + 1,
        matches.len()
    );
    frame.render_widget(
        Paragraph::new(sheet_title_line(&title, popup.width as usize))
            .style(Style::default().bg(SLAB_BG)),
        Rect::new(popup.x, popup.y, popup.width, 1),
    );
    let inner = Rect::new(
        popup.x + 2,
        popup.y + 1,
        popup.width.saturating_sub(4),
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
    frame.render_widget(
        Paragraph::new(Text::from(lines)).style(Style::default().bg(SLAB_BG)),
        inner,
    );
}

fn draw_picker(frame: &mut Frame, area: Rect, app: &mut App) {
    let Some(picker) = app.picker.as_ref() else {
        return;
    };
    let click_regions = &mut app.click_regions;
    let list_rows = picker.filtered.len().clamp(1, 7) as u16;
    let height = (list_rows + 5)
        .min(area.height.saturating_sub(4))
        .clamp(6, 12)
        .min(area.height);
    let y = area.y + area.height.saturating_sub(height);
    let popup = Rect::new(area.x, y, area.width, height);
    fill_slab(frame, popup);
    let title = format!("{} · Enter apply · Esc cancel", picker.kind.title());
    frame.render_widget(
        Paragraph::new(sheet_title_line(&title, popup.width as usize))
            .style(Style::default().bg(SLAB_BG)),
        Rect::new(popup.x, popup.y, popup.width, 1),
    );
    let inner = Rect::new(
        popup.x + 2,
        popup.y + 1,
        popup.width.saturating_sub(4),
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
    frame.render_widget(
        Paragraph::new(filter).style(Style::default().bg(SLAB_BG)),
        rows[0],
    );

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
    frame.render_widget(
        Paragraph::new(Text::from(lines)).style(Style::default().bg(SLAB_BG)),
        rows[1],
    );
    let hint = picker.kind.hint();
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            truncate_display(hint, width_inner),
            dim,
        )))
        .style(Style::default().bg(SLAB_BG)),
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
    let item_rows = overlay.filtered.len().clamp(4, 14) as u16;
    let height = match overlay.kind {
        OverlayKind::Peers => item_rows + 4,
        OverlayKind::Stats => 18,
    }
    .min(area.height.saturating_sub(4))
    .min(18)
    .min(area.height);
    let y = area.y + area.height.saturating_sub(height);
    let popup = Rect::new(area.x, y, area.width, height);
    fill_slab(frame, popup);
    let title = match overlay.kind {
        OverlayKind::Peers => "Peers · events · messages · alerts",
        OverlayKind::Stats => "Harness stats",
    };
    frame.render_widget(
        Paragraph::new(sheet_title_line(title, popup.width as usize))
            .style(Style::default().bg(SLAB_BG)),
        Rect::new(popup.x, popup.y, popup.width, 1),
    );
    let inner = Rect::new(
        popup.x + 2,
        popup.y + 1,
        popup.width.saturating_sub(4),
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
    frame.render_widget(
        Paragraph::new(filter).style(Style::default().bg(SLAB_BG)),
        filter_rect,
    );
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
        )))
        .style(Style::default().bg(SLAB_BG)),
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
                    let (list_area, _separator, detail_area) = split_list_detail(list_body, 42);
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

    let (list_area, _separator, detail_area) = split_list_detail(body, 50);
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
        let range = render_reasoning(&mut lines, text, false, 60);
        assert_eq!(range, Some((0, lines.len() - 1)));
        let collapsed: Vec<String> = lines.iter().map(line_text).collect();
        assert!(collapsed.iter().any(|line| line.contains("+3 lines")));
        assert!(collapsed.iter().any(|line| line.contains("five")));
        let reasoning_span = lines[0].spans.last().unwrap();
        assert_eq!(reasoning_span.style.fg, Some(Color::DarkGray));
        assert!(reasoning_span.style.add_modifier.contains(Modifier::DIM));
        assert!(reasoning_span.style.add_modifier.contains(Modifier::ITALIC));
        assert!(line_text(&lines[0]).starts_with("∴ "));
        assert!(!collapsed.iter().any(|line| line.contains("one")));
        let mut expanded = Vec::new();
        let expanded_range = render_reasoning(&mut expanded, text, true, 60);
        assert_eq!(expanded_range, Some((0, expanded.len() - 1)));
        assert!(expanded.len() > lines.len());
        assert!(
            expanded
                .iter()
                .map(line_text)
                .any(|line| line.contains("one"))
        );
    }

    #[test]
    fn collapsed_reasoning_symbol_stays_on_same_line_as_preview_text() {
        let text = "first thought\n\nsecond paragraph\n\nthird paragraph";
        let mut lines = Vec::new();
        render_reasoning(&mut lines, text, false, 60);
        assert_eq!(lines.len(), 3, "two preview lines + more row");
        let texts: Vec<String> = lines.iter().map(line_text).collect();
        assert!(texts[0].starts_with("∴ "), "{texts:?}");
        assert!(texts[0].contains("second paragraph"), "{texts:?}");
        assert!(texts[1].starts_with("  "), "{texts:?}");
        assert!(texts[1].contains("third paragraph"), "{texts:?}");
        assert!(
            lines.iter().all(|line| line_text(line).trim() != "∴"),
            "symbol row never stands alone: {texts:?}"
        );
    }

    #[test]
    fn reasoning_caps_at_two_wrapped_lines_with_clickable_more_row() {
        let long = format!("{} tail\nsecond line\nthird line", "word ".repeat(24));
        let mut turn = TurnView::new(0, false);
        turn.work.push(WorkItem::Reasoning {
            text: long.clone(),
            expanded: false,
        });
        let mut lines = Vec::new();
        let mut headers = Vec::new();
        render_item_at(
            &Item::Turn(turn),
            Some(4),
            44,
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
            assert!(width <= 44, "wrapped reasoning must fit the width: {width}");
        }
        let texts: Vec<String> = lines.iter().map(line_text).collect();
        assert!(texts[0].trim_start().starts_with("∴ "));
        assert!(texts[2].contains("+"));
        assert!(texts[2].contains("line"));
        assert!(!texts[2].contains('▸'), "more row has no trailing arrow");
        assert_eq!(headers.len(), 3, "every thinking line toggles the block");
        assert_eq!(
            headers.iter().map(|(_, local)| *local).collect::<Vec<_>>(),
            vec![0, 1, 2]
        );
        assert!(headers.iter().all(|(action, _)| matches!(
            action,
            ClickAction::ToggleReasoning { turn: 4, work: 0 }
        )));

        let mut turn = TurnView::new(0, false);
        turn.work.push(WorkItem::Reasoning {
            text: long,
            expanded: true,
        });
        let mut expanded = Vec::new();
        let mut expanded_headers = Vec::new();
        render_item_at(
            &Item::Turn(turn),
            Some(4),
            44,
            "⠋",
            &mut expanded,
            &mut expanded_headers,
        );
        assert!(expanded.len() > 3);
        let last = line_text(expanded.last().unwrap());
        assert!(last.contains("collapse"));
        assert_eq!(expanded_headers.len(), expanded.len());
        assert!(
            expanded_headers
                .iter()
                .enumerate()
                .all(|(local, (action, line))| *line == local
                    && matches!(action, ClickAction::ToggleReasoning { turn: 4, work: 0 }))
        );
    }

    fn sample_edit() -> FileEdit {
        FileEdit {
            path: "src/a.rs".into(),
            status: "modified".into(),
            added: 3,
            removed: 1,
            diff: "@@ -1 +1 @@\n-old\n+new\n+extra".into(),
        }
    }

    fn sample_cell(id: &str, action: &str, edits: Vec<FileEdit>) -> CellView {
        let has_edits = !edits.is_empty();
        CellView {
            call_id: id.into(),
            tool: "bash".into(),
            action: action.into(),
            description: "do work".into(),
            code: "echo hi".into(),
            editing: if has_edits {
                vec!["src/a.rs".into()]
            } else {
                Vec::new()
            },
            edits,
            running: false,
            status: 0,
            output: String::new(),
            output_path: String::new(),
            duration_ms: 12,
            bindings: Vec::new(),
            table: None,
            conflict: false,
            expanded: has_edits,
            output_expanded: false,
            expanded_diffs: Default::default(),
        }
    }

    #[test]
    fn cell_expanded_previews_five_code_and_output_lines_and_expands() {
        let mut cell = sample_cell("c1", "eval", Vec::new());
        cell.code = (1..=8)
            .map(|n| format!("code line {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        cell.output = (1..=12)
            .map(|n| format!("output line {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        cell.expanded = true;
        let mut lines = Vec::new();
        let mut headers = Vec::new();
        draw_cell(&mut lines, &cell, 80, "⠋", &mut headers);
        let text = lines.iter().map(line_text).collect::<Vec<_>>().join("\n");
        let header = line_text(&lines[0]);
        assert!(header.contains("eval"), "{header}");
        assert!(header.contains("do work"), "{header}");
        assert!(header.contains("bash"), "{header}");
        assert!(header.contains("12ms"), "{header}");
        assert!(!header.contains(" · "), "no dotted separators: {header}");
        assert!(text.contains("code line 5"));
        assert!(!text.contains("code line 6"), "{text}");
        assert!(text.contains("… 3 more code lines"), "{text}");
        assert!(text.contains("output line 5"));
        assert!(!text.contains("output line 6"), "{text}");
        assert!(text.contains("… 7 more output lines"), "{text}");
        assert!(headers.iter().any(|(action, _)| matches!(
            action,
            ClickAction::ToggleOutput(id) if id == "c1"
        )));

        cell.output_expanded = true;
        let mut expanded = Vec::new();
        let mut expanded_headers = Vec::new();
        draw_cell(&mut expanded, &cell, 80, "⠋", &mut expanded_headers);
        let all = expanded
            .iter()
            .map(line_text)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(all.contains("code line 8"), "{all}");
        assert!(all.contains("output line 12"), "{all}");
        assert!(all.contains("− collapse output"), "{all}");
        assert!(!all.contains("more output lines"));
    }

    #[test]
    fn inspect_markdown_bullets_do_not_look_like_removed_diff_lines() {
        let mut cell = sample_cell("c1", "inspect", Vec::new());
        cell.description = "查看 README 中弹层与 palette 描述".into();
        cell.output = (1..=60)
            .map(|n| format!("- palette item {n} with enough text to exceed one kilobyte\n"))
            .collect::<String>();
        let mut lines = Vec::new();
        let mut headers = Vec::new();
        render_cell_header(&mut lines, &cell, 80, "⠋", &mut headers);
        let header = line_text(&lines[0]);
        assert!(!header.contains("+0"), "{header}");
        assert!(!header.contains("-3"), "{header}");
        assert!(header.contains("12ms"), "{header}");
        assert!(
            header.contains("4") || header.contains("B") || header.contains("KB"),
            "{header}"
        );
    }

    #[test]
    fn turn_header_collapses_and_expanded_activity_shows_background_diff() {
        let mut turn = TurnView::new(1_700_000_000_000, false);
        turn.work.push(WorkItem::Narration("plan the edit".into()));
        turn.work.push(WorkItem::Activity(ActivityView {
            id: "c1".into(),
            kind: ActivityKind::Edits,
            cells: vec![sample_cell("c1", "eval", vec![sample_edit()])],
            expanded: true,
        }));
        turn.final_text = "done".into();
        turn.running = false;
        turn.duration_ms = 1250;
        turn.recompute_stats();
        turn.collapsed = true;

        let mut lines = Vec::new();
        let mut headers = Vec::new();
        render_item_at(
            &Item::Turn(turn.clone()),
            Some(2),
            60,
            "⠋",
            &mut lines,
            &mut headers,
        );
        let header = line_text(&lines[0]);
        assert!(header.starts_with("  ▸ Worked"), "{header:?}");
        assert!(header.contains("Worked for 1.2s"), "{header}");
        assert!(header.contains("1 call"));
        assert!(header.contains("1 file"));
        assert!(header.contains("+3"));
        assert!(header.contains("-1"));
        assert!(header.contains('▸'));
        assert_eq!(headers, vec![(ClickAction::ToggleTurn(2), 0)]);
        let collapsed_text: String = lines.iter().map(line_text).collect();
        assert!(collapsed_text.contains("done"));
        assert!(!collapsed_text.contains("src/a.rs"));

        turn.collapsed = false;
        let mut expanded = Vec::new();
        let mut expanded_headers = Vec::new();
        render_item(
            &Item::Turn(turn),
            60,
            "⠋",
            &mut expanded,
            &mut expanded_headers,
        );
        let text: String = expanded.iter().map(line_text).collect();
        assert!(text.contains("plan the edit"));
        assert!(text.contains("Edited 1 file"), "{text}");
        let narration = expanded
            .iter()
            .flat_map(|line| line.spans.iter())
            .find(|span| span.content.contains("plan the edit"))
            .expect("narration span");
        assert_eq!(
            narration.style.fg, None,
            "process narration keeps the default foreground color"
        );
        let activity_label = expanded
            .iter()
            .flat_map(|line| line.spans.iter())
            .find(|span| span.content.contains("Edited 1 file"))
            .expect("activity label span");
        assert!(
            activity_label.style.add_modifier.contains(Modifier::DIM),
            "activity headers stay dim, not bright white"
        );
        assert!(text.contains("src/a.rs"));
        assert!(text.contains("+ new"), "{text}");
        assert!(text.contains("- old"), "{text}");
        assert!(text.contains("done"));
        assert!(expanded_headers.iter().any(|(action, _)| matches!(
            action,
            ClickAction::ToggleActivity(id) if id == "c1"
        )));
        let added_bg = expanded.iter().any(|line| {
            line_text(line).contains("+ new")
                && line
                    .spans
                    .iter()
                    .any(|span| span.style.bg == Some(DIFF_ADD_BG))
        });
        let removed_bg = expanded.iter().any(|line| {
            line_text(line).contains("- old")
                && line
                    .spans
                    .iter()
                    .any(|span| span.style.bg == Some(DIFF_DEL_BG))
        });
        assert!(added_bg && removed_bg, "diff lines use tinted backgrounds");
        for line in &expanded {
            let width: usize = line
                .spans
                .iter()
                .map(|span| UnicodeWidthStr::width(span.content.as_ref()))
                .sum();
            assert!(width <= 60, "line exceeds transcript width: {width}");
        }
    }

    #[test]
    fn long_diff_block_is_clickable_to_reveal_all_lines() {
        let mut diff = String::from("@@ -0,0 +1,30 @@\n");
        for line in 1..=30 {
            diff.push_str(&format!("+line {line}\n"));
        }
        let edit = FileEdit {
            path: "src/long.rs".into(),
            status: "added".into(),
            added: 30,
            removed: 0,
            diff,
        };
        let mut activity = ActivityView {
            id: "c1".into(),
            kind: ActivityKind::Edits,
            cells: vec![sample_cell("c1", "eval", vec![edit])],
            expanded: true,
        };
        let mut lines = Vec::new();
        let mut headers = Vec::new();
        render_activity(&mut lines, &activity, 80, "⠋", &mut headers);
        let collapsed: String = lines.iter().map(line_text).collect();
        assert!(collapsed.contains("… 15 more lines"), "{collapsed}");
        assert!(!collapsed.contains("line 30"), "{collapsed}");
        assert!(
            headers.iter().any(|(action, _)| matches!(
                action,
                ClickAction::ToggleDiff { cell, path } if cell == "c1" && path == "src/long.rs"
            )),
            "diff header and more row are clickable"
        );

        activity.cells[0]
            .expanded_diffs
            .insert("src/long.rs".into());
        let mut expanded = Vec::new();
        let mut expanded_headers = Vec::new();
        render_activity(&mut expanded, &activity, 80, "⠋", &mut expanded_headers);
        let all: String = expanded.iter().map(line_text).collect();
        assert!(all.contains("line 30"), "expanded diff shows every line");
        assert!(!all.contains("more lines"));
        assert!(all.contains("− collapse"));
        assert!(expanded_headers.iter().any(|(action, _)| matches!(
            action,
            ClickAction::ToggleDiff { cell, path } if cell == "c1" && path == "src/long.rs"
        )));
    }

    #[test]
    fn diff_lines_use_language_syntax_highlighting() {
        let edit = FileEdit {
            path: "src/main.rs".into(),
            status: "modified".into(),
            added: 1,
            removed: 1,
            diff: "@@ -1 +1 @@\n-fn old() {}\n+fn main() {}\n".into(),
        };
        let mut lines = Vec::new();
        let mut headers = Vec::new();
        render_diff_block(&mut lines, &edit, 80, true, "c1", &mut headers);
        let added = lines
            .iter()
            .find(|line| line_text(line).contains("main()"))
            .expect("added rust line");
        let keyword = added
            .spans
            .iter()
            .find(|span| span.content == "fn")
            .expect("rust fn keyword token");
        assert!(keyword.style.fg.is_some());
        assert_ne!(
            keyword.style.fg,
            Some(Color::Green),
            "syntect keyword color differs from plain added green"
        );
        assert_eq!(keyword.style.bg, Some(DIFF_ADD_BG));
        let function = added
            .spans
            .iter()
            .find(|span| span.content == "main")
            .expect("function name token");
        assert!(function.style.fg.is_some());
        assert_ne!(
            function.style.fg,
            Some(Color::Green),
            "syntect colors function names too"
        );
        assert!(
            added
                .spans
                .iter()
                .any(|span| span.content == "(" && span.style.fg == Some(Color::Green)),
            "plain added punctuation stays green while tokens are highlighted"
        );
        let removed = lines
            .iter()
            .find(|line| line_text(line).contains("old()"))
            .expect("removed rust line");
        assert!(removed.spans.iter().any(|span| {
            span.content == "fn" && span.style.fg.is_some() && span.style.bg == Some(DIFF_DEL_BG)
        }));
    }

    #[test]
    fn activity_groups_render_semantic_labels_and_nested_cells() {
        let cells = vec![
            sample_cell("c1", "eval", Vec::new()),
            sample_cell("c2", "eval", Vec::new()),
            sample_cell("c3", "eval", Vec::new()),
        ];
        for (kind, expected) in [
            (ActivityKind::Commands, "Ran 3 commands"),
            (ActivityKind::Explore, "Explored files · ran 3 commands"),
        ] {
            let activity = ActivityView {
                id: "c1".into(),
                kind,
                cells: cells.clone(),
                expanded: true,
            };
            let mut lines = Vec::new();
            let mut headers = Vec::new();
            render_activity(&mut lines, &activity, 80, "⠋", &mut headers);
            assert_eq!(lines.len(), 4, "header + 3 nested cells");
            assert!(line_text(&lines[0]).contains(expected));
            let cell_line = line_text(&lines[1]);
            assert!(cell_line.contains("eval"), "{cell_line}");
            assert!(cell_line.contains("do work"), "{cell_line}");
            assert!(cell_line.contains("bash"), "{cell_line}");
            assert!(
                !cell_line.contains(" · "),
                "no dotted separators: {cell_line}"
            );
            assert!(matches!(
                &headers[0].0,
                ClickAction::ToggleActivity(id) if id == "c1"
            ));
            assert!(headers.iter().skip(1).any(|(action, _)| matches!(
                action,
                ClickAction::ToggleCell(id) if id == "c1"
            )));
        }
        let platform = ActivityView {
            id: "c1".into(),
            kind: ActivityKind::Notebook,
            cells: vec![sample_cell("c1", "stack", Vec::new())],
            expanded: true,
        };
        let mut lines = Vec::new();
        render_activity(&mut lines, &platform, 80, "⠋", &mut Vec::new());
        assert_eq!(lines.len(), 1);
        let line = line_text(&lines[0]);
        assert!(line.contains("stack"), "{line}");
        assert!(line.contains("bash"), "{line}");
        assert!(line.contains('▸'), "{line}");
        assert!(
            !line.contains("0ms"),
            "notebook short rows hide 0ms: {line}"
        );
    }

    #[test]
    fn user_message_is_a_padded_soft_card() {
        let mut lines = Vec::new();
        let block = render_user_message(&mut lines, "hello world", &[], 40);
        assert!(block.is_none());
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
    fn user_message_reserves_image_block_inside_the_card() {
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
        let block = render_user_message(&mut lines, "look", &[image.clone()], 60);
        assert_eq!(block, Some(2), "caption row follows the text");
        assert_eq!(
            lines.len(),
            2 + 1 + TRANSCRIPT_IMAGE_ROWS + 1,
            "top pad, text, caption, image rows, bottom pad"
        );
        assert!(line_text(&lines[1]).contains("❯ look"));
        for line in &lines {
            let total: usize = line
                .spans
                .iter()
                .map(|span| UnicodeWidthStr::width(span.content.as_ref()))
                .sum();
            assert_eq!(total, 60);
        }

        let mut image_only = Vec::new();
        let block = render_user_message(&mut image_only, "", &[image.clone(), image], 60);
        assert_eq!(block, Some(1));
        assert_eq!(
            image_only.len(),
            1 + 1 + TRANSCRIPT_IMAGE_ROWS + 1,
            "top pad, caption, image rows, bottom pad"
        );
        assert!(
            image_only
                .iter()
                .all(|line| !line_text(line).contains("shot.png"))
        );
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
            output_expanded: false,
            expanded_diffs: Default::default(),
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
        let logo = dot_wordmark_static_lines(80).unwrap();
        assert_eq!(logo.len(), DOT_GLYPH_HEIGHT);
        let rows: Vec<String> = logo.iter().map(line_text).collect();
        let first = &rows[0];
        assert!(first.contains('●'));
        assert!(
            first.contains('·'),
            "LED panel keeps dim unlit dots in the matrix"
        );
        assert!(
            first.contains("· ·"),
            "letter and word gaps stay unlit inside the LED matrix"
        );
        let width = rows
            .iter()
            .map(|row| UnicodeWidthStr::width(row.as_str()))
            .max()
            .unwrap();
        assert_eq!(width, DOT_WORDMARK_WIDTH);
        // Each pixel is dot + spacer, so physical dot pitch is square:
        // 2 columns horizontally vs one row (2 cells tall) vertically.
        for row in &rows {
            assert!(
                row.chars()
                    .skip(1)
                    .step_by(DOT_PIXEL_STRIDE)
                    .all(|c| c == ' '),
                "LED pixels must be spaced by one column: {row:?}"
            );
        }
        let matrix = dot_wordmark_matrix("DOT CODE").unwrap();
        assert_eq!(matrix.len(), DOT_GLYPH_HEIGHT);
        assert!(
            matrix
                .iter()
                .all(|row| row.len() * DOT_PIXEL_STRIDE - 1 == DOT_WORDMARK_WIDTH),
            "square-pitch LED grid fills the wordmark width"
        );
        assert!(dot_wordmark_static_lines(DOT_WORDMARK_WIDTH).is_some());
        assert!(dot_wordmark_static_lines(DOT_WORDMARK_WIDTH - 1).is_none());
        assert!(dot_wordmark_static_lines(20).is_none());
    }

    fn test_app() -> App {
        let (tx, _rx) = std::sync::mpsc::channel();
        App::new(
            dot_code_host::Home::at("/tmp/unused-dot-code-home"),
            dot_code_host::Config::default(),
            Vec::new(),
            tx,
            std::path::PathBuf::from("/tmp"),
        )
    }

    fn render_rows(app: &mut App, width: u16, height: u16) -> Vec<(String, Vec<Color>)> {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, app)).unwrap();
        let buffer = terminal.backend().buffer();
        (0..buffer.area.height)
            .map(|y| {
                let row: String = (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect();
                let bgs: Vec<Color> = (0..buffer.area.width).map(|x| buffer[(x, y)].bg).collect();
                (row, bgs)
            })
            .collect()
    }

    #[test]
    fn bottom_sheets_are_full_width_and_use_composer_background() {
        // Slash command palette above the composer.
        let mut app = test_app();
        app.set_composer_text("/");
        let rows = render_rows(&mut app, 100, 30);
        let (y, (row, bgs)) = rows
            .iter()
            .enumerate()
            .find(|(_, (row, _))| row.contains("Commands 1/"))
            .expect("slash palette visible");
        assert!(
            !row.contains('┄'),
            "palette has no dotted title rule: {row:?}"
        );
        assert_eq!(bgs[0], SLAB_BG, "palette starts with slab background");
        assert_eq!(bgs[99], SLAB_BG, "palette spans the full width: {row:?}");
        assert!(y < 20, "palette sits near the bottom");

        // Filterable picker is a full-width bottom sheet too.
        let mut app = test_app();
        app.picker = Some(crate::state::Picker::new(
            crate::state::PickerKind::Model,
            vec![crate::state::PickerItem {
                value: "m".into(),
                label: "model".into(),
                detail: "detail".into(),
            }],
            None,
        ));
        let rows = render_rows(&mut app, 100, 24);
        let (y, (row, bgs)) = rows
            .iter()
            .enumerate()
            .find(|(_, (row, _))| row.contains("Select model"))
            .expect("picker visible");
        assert_eq!(bgs[0], SLAB_BG, "picker uses composer background");
        assert_eq!(bgs[99], SLAB_BG, "picker spans the full width: {row:?}");
        assert_eq!(y, 18, "picker fits one item and anchors to the bottom");
        assert_eq!(rows[23].1[0], SLAB_BG, "picker reaches the bottom row");

        // Peers overlay shares the same bottom-sheet geometry/background.
        let mut app = test_app();
        app.peers_overlay = Some(crate::state::ListOverlay::new(
            OverlayKind::Peers,
            Vec::new(),
            "header".into(),
        ));
        let rows = render_rows(&mut app, 100, 24);
        let (y, (row, bgs)) = rows
            .iter()
            .enumerate()
            .find(|(_, (row, _))| row.contains("Peers · events"))
            .expect("peers overlay visible");
        assert_eq!(bgs[0], SLAB_BG);
        assert_eq!(bgs[99], SLAB_BG, "overlay spans the full width: {row:?}");
        assert_eq!(y, 16, "overlay fits content and anchors to the bottom");
        assert_eq!(rows[23].1[0], SLAB_BG);
    }

    #[test]
    fn thinking_hover_tints_the_whole_block_background() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let mut app = test_app();
        let mut turn = TurnView::new(0, false);
        turn.work.push(WorkItem::Reasoning {
            text: "one\ntwo\nthree\nfour\nfive".into(),
            expanded: false,
        });
        turn.work.push(WorkItem::Activity(ActivityView {
            id: "c1".into(),
            kind: ActivityKind::Commands,
            cells: vec![sample_cell("c1", "eval", Vec::new())],
            expanded: false,
        }));
        turn.recompute_stats();
        app.items.push(Item::Turn(turn));
        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let reasoning: Vec<_> = app
            .click_regions
            .iter()
            .filter(|r| matches!(r.action, ClickAction::ToggleReasoning { .. }))
            .map(|r| r.rect)
            .collect();
        assert_eq!(reasoning.len(), 3);
        app.hover = Some((reasoning[0].x + 4, reasoning[0].y));
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let buffer = terminal.backend().buffer();
        for rect in &reasoning {
            for y in rect.top()..rect.bottom() {
                for x in rect.left()..rect.right() {
                    assert_eq!(
                        buffer[(x, y)].bg,
                        THINKING_HOVER_BG,
                        "reasoning background tint at ({x},{y})"
                    );
                }
            }
            let text_cell = (reasoning[0].x..reasoning[0].right())
                .map(|x| &buffer[(x, rect.y)])
                .find(|cell| !cell.symbol().trim().is_empty())
                .expect("reasoning text cell");
            assert_ne!(
                text_cell.fg,
                Color::Cyan,
                "thinking hover must not recolor the text"
            );
        }
    }

    #[test]
    fn screen_cells_capture_only_while_selecting() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let mut app = test_app();
        app.items.push(Item::User {
            text: "copy me".into(),
            images: Vec::new(),
        });
        let backend = TestBackend::new(60, 20);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert!(
            app.screen_cells.is_empty(),
            "normal draw skips copying the whole screen"
        );

        app.drag_start = Some((2, 3));
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert!(
            !app.screen_cells.is_empty(),
            "drag selection starts screen capture"
        );
        assert!(
            app.screen_cells
                .iter()
                .any(|row| row.iter().any(|c| c == "c"))
        );

        app.drag_start = None;
        app.selection = Some(crate::state::Selection {
            anchor: (0, 3),
            cursor: (4, 3),
        });
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert!(!app.screen_cells.is_empty());
    }

    #[test]
    fn composer_inline_image_tokens_render_and_delete_as_blocks() {
        use base64::Engine as _;

        let mut app = test_app();
        let png = base64::engine::general_purpose::STANDARD
            .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=")
            .unwrap();
        app.insert_str("look");
        app.attach_image("shot.png".into(), &png).unwrap();
        app.attach_image("two.png".into(), &png).unwrap();
        assert_eq!(app.composer_text().trim(), "look");
        assert_eq!(app.attachments.len(), 2);
        let rows = render_rows(&mut app, 80, 24);
        let composer_row = rows
            .iter()
            .map(|(row, _)| row)
            .find(|row| row.contains("[Image1]"))
            .expect("image tokens in composer");
        assert!(
            composer_row.contains("[Image1]") && composer_row.contains("[Image2]"),
            "{composer_row:?}"
        );
        assert!(
            rows.iter().all(|(row, _)| !row.contains("shot.png")),
            "composer tokens do not show filenames"
        );
        assert!(
            rows.iter()
                .all(|(row, _)| !row.contains("Backspace removes")),
            "the old preview sheet is gone"
        );
        app.backspace();
        assert_eq!(
            app.attachments.len(),
            1,
            "backspace deletes the whole token"
        );
        assert_eq!(app.composer_text().trim(), "look");
        app.backspace();
        app.backspace();
        assert!(app.attachments.is_empty());
        assert_eq!(app.composer_text().trim(), "look");
    }

    #[test]
    fn composer_click_positions_cursor_after_word() {
        let mut app = test_app();
        app.insert_str("hello world");
        let rows = render_rows(&mut app, 60, 24);
        let (row_index, row) = rows
            .iter()
            .enumerate()
            .find(|(_, (row, _))| row.contains("❯ hello world"))
            .map(|(index, (row, _))| (index, row.clone()))
            .expect("composer row");
        let display_col = |byte_index: usize| UnicodeWidthStr::width(&row[..byte_index]) as u16;
        let hello_end = display_col(row.find("hello").unwrap()) + 5;
        assert!(app.composer_cursor_from_point(hello_end, row_index as u16));
        assert_eq!(app.composer_cursor, 5);
        app.insert_str("!");
        assert_eq!(app.composer_text(), "hello! world");
        let rows = render_rows(&mut app, 60, 24);
        let (row_index, row) = rows
            .iter()
            .enumerate()
            .find(|(_, (row, _))| row.contains("❯ hello! world"))
            .map(|(index, (row, _))| (index, row.clone()))
            .expect("composer row");
        let world_end = UnicodeWidthStr::width(&row[..row.find("world").unwrap()]) as u16 + 5;
        assert!(app.composer_cursor_from_point(world_end, row_index as u16));
        assert_eq!(app.composer_cursor, app.composer.len());
    }

    #[test]
    fn composer_grows_with_newlines() {
        let mut app = test_app();
        app.insert_str("line one");
        let single = render_rows(&mut app, 60, 24);
        let single_y = single
            .iter()
            .position(|(row, _)| row.contains("❯ line one"))
            .expect("single-line composer");
        app.insert_char('\n');
        app.insert_str("line two");
        let multi = render_rows(&mut app, 60, 24);
        let y1 = multi
            .iter()
            .position(|(row, _)| row.contains("❯ line one"))
            .expect("first line");
        let y2 = multi
            .iter()
            .position(|(row, _)| row.contains("line two"))
            .expect("second line");
        assert_eq!(y1 + 1, y2, "second line sits directly under the first");
        assert_eq!(
            y2, single_y,
            "the composer grows upward, the new line fills the old row"
        );
        app.insert_char('\n');
        app.insert_str("line three");
        let tall = render_rows(&mut app, 60, 24);
        assert!(tall.iter().any(|(row, _)| row.contains("❯ line one")));
        assert!(tall.iter().any(|(row, _)| row.contains("line three")));
    }

    #[test]
    fn sent_message_renders_image_thumbnail_in_transcript() {
        use base64::Engine as _;

        let mut app = test_app();
        let png = base64::engine::general_purpose::STANDARD
            .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=")
            .unwrap();
        let data_url = dot_code_core::images::data_url("image/png", &png);
        let summary = ImageSummary {
            name: "shot.png".into(),
            mime: "image/png".into(),
            bytes: png.len() as u64,
            original_bytes: png.len() as u64,
            resized: false,
            width: 1,
            height: 1,
            data_url: Some(data_url),
        };
        app.items.push(Item::User {
            text: "look".into(),
            images: vec![summary],
        });
        let rows = render_rows(&mut app, 80, 30);
        assert!(rows.iter().any(|(row, _)| row.contains("❯ look")));
        assert!(
            rows.iter().any(|(row, _)| row.contains("[1]")),
            "transcript shows the image caption: {:?}",
            rows.iter().map(|(row, _)| row.trim()).collect::<Vec<_>>()
        );
        assert!(rows.iter().all(|(row, _)| !row.contains("shot.png")));
        assert_eq!(app.transcript_images.len(), 1);
        assert!(
            app.transcript_images[0].1.is_some(),
            "transcript image decoded into a protocol"
        );
    }

    #[test]
    fn header_is_plain_three_line_codex_style() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let mut app = App::new(
            dot_code_host::Home::at("/tmp/unused-dot-code-home"),
            dot_code_host::Config::default(),
            Vec::new(),
            tx,
            std::path::PathBuf::from("/tmp"),
        );
        app.info = Some(crate::state::ActiveInfo {
            session_id: "834f2188-aaaa-bbbb".into(),
            title: "fix parser".into(),
            name: None,
            role: None,
            cwd: std::path::PathBuf::from("/home/dev/dot-code"),
            tool: "auto".into(),
            model: None,
            effort: None,
            dir: std::path::PathBuf::from("/tmp"),
        });
        let lines = header_lines(&app, 100);
        assert_eq!(lines.len(), 3);
        let first = line_text(&lines[0]);
        assert!(first.contains(">_ dot-code (v"), "{first}");
        assert!(line_text(&lines[1]).contains("/home/dev/dot-code"));
        assert!(line_text(&lines[2]).contains("permissions: unrestricted"));
        assert!(!first.contains('⠿'));
    }

    #[test]
    fn draw_smoke_uses_quiet_codex_layout() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let (tx, _rx) = std::sync::mpsc::channel();
        let mut app = App::new(
            dot_code_host::Home::at("/tmp/unused-dot-code-home"),
            dot_code_host::Config::default(),
            Vec::new(),
            tx,
            std::path::PathBuf::from("/home/dev/dot-code"),
        );
        app.info = Some(crate::state::ActiveInfo {
            session_id: "834f2188-aaaa-bbbb".into(),
            title: "fix parser".into(),
            name: None,
            role: None,
            cwd: std::path::PathBuf::from("/home/dev/dot-code"),
            tool: "auto".into(),
            model: None,
            effort: None,
            dir: std::path::PathBuf::from("/tmp"),
        });
        app.items.push(Item::User {
            text: "fix the parser".into(),
            images: Vec::new(),
        });
        let mut turn = TurnView::new(1_700_000_000_000, false);
        turn.work.push(WorkItem::Activity(ActivityView {
            id: "c1".into(),
            kind: ActivityKind::Commands,
            cells: vec![sample_cell("c1", "eval", Vec::new())],
            expanded: true,
        }));
        turn.final_text = "Fixed the parser.".into();
        turn.running = false;
        turn.duration_ms = 4200;
        turn.recompute_stats();
        turn.collapsed = true;
        app.items.push(Item::Turn(turn));

        let backend = TestBackend::new(90, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let buffer = terminal.backend().buffer();
        let mut screen = String::new();
        for y in 0..buffer.area.height {
            for x in 0..buffer.area.width {
                screen.push_str(buffer[(x, y)].symbol());
            }
            screen.push('\n');
        }
        assert!(screen.contains(">_ dot-code (v"), "{screen}");
        assert!(screen.contains("permissions: unrestricted"));
        assert!(screen.contains("❯ fix the parser"));
        assert!(screen.contains("▸ Worked for 4.2s"), "{screen}");
        assert!(screen.contains("Fixed the parser."));
        assert!(screen.contains("Ask dot-code to do anything"));
        assert!(!screen.contains('┄'), "composer dotted rule removed");
        assert!(!screen.contains('⠿'), "header badge removed");
        assert!(!screen.contains('█'), "permanent scrollbar removed");

        let (worked_row, worked_x) = screen
            .lines()
            .enumerate()
            .find_map(|(row, line)| {
                line.find("Worked")
                    .map(|column| (row as u16, column as u16))
            })
            .expect("worked header on screen");
        app.hover = Some((worked_x, worked_row));
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let hovered = &terminal.backend().buffer()[(worked_x, worked_row)];
        assert_eq!(
            hovered.fg,
            Color::Cyan,
            "hovered clickable Worked text changes to accent color"
        );
    }

    #[test]
    fn running_overlay_keeps_a_blank_row_above_the_composer() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let (tx, _rx) = std::sync::mpsc::channel();
        let mut app = App::new(
            dot_code_host::Home::at("/tmp/unused-dot-code-home"),
            dot_code_host::Config::default(),
            Vec::new(),
            tx,
            std::path::PathBuf::from("/tmp"),
        );
        app.status = "thinking".into();
        app.running = Some(crate::state::RunningState {
            cancel: dot_code_core::cancel::CancelToken::new(),
            started: std::time::Instant::now(),
            _join: std::thread::spawn(|| {}),
        });
        let backend = TestBackend::new(90, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let buffer = terminal.backend().buffer();
        let mut overlay_row = None;
        let mut composer_top = None;
        for y in 0..buffer.area.height {
            let row: String = (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect();
            if row.contains("Thinking…") {
                overlay_row = Some(y);
            }
            if buffer[(0, y)].bg == SLAB_BG && composer_top.is_none() {
                composer_top = Some(y);
            }
        }
        let overlay_row = overlay_row.expect("thinking overlay is visible");
        let composer_top = composer_top.expect("composer slab is visible");
        assert_eq!(
            composer_top - overlay_row,
            2,
            "thinking row must be separated from the composer by one blank row"
        );
        assert_ne!(
            buffer[(0, overlay_row + 1)].bg,
            SLAB_BG,
            "the gap row keeps the default background"
        );
    }

    #[test]
    fn composer_text_is_left_aligned_and_vertically_centered() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let (tx, _rx) = std::sync::mpsc::channel();
        let mut app = App::new(
            dot_code_host::Home::at("/tmp/unused-dot-code-home"),
            dot_code_host::Config::default(),
            Vec::new(),
            tx,
            std::path::PathBuf::from("/home/dev/dot-code"),
        );
        let backend = TestBackend::new(60, 3);
        let mut terminal = Terminal::new(backend).unwrap();
        let row_text = |terminal: &Terminal<TestBackend>, y: u16| -> String {
            let buffer = terminal.backend().buffer();
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol().to_string())
                .collect()
        };

        terminal
            .draw(|frame| {
                let area = frame.area();
                draw_composer(frame, area, &mut app);
            })
            .unwrap();
        let mut placeholder_row = None;
        for y in 0..3 {
            let row = row_text(&terminal, y);
            if row.contains("Ask dot-code to do anything") {
                placeholder_row = Some((y, row));
            }
        }
        let (y, row) = placeholder_row.expect("placeholder row");
        assert_eq!(y, 1, "single-line input is vertically centered");
        let left = row.find('❯').unwrap();
        assert_eq!(left, 2, "placeholder starts at the 2-column left padding");
        let trimmed = row.trim_end();
        assert!(
            trimmed.chars().count() < 58,
            "placeholder is left-aligned, not centered: {row:?}"
        );

        app.insert_str("hi");
        terminal
            .draw(|frame| {
                let area = frame.area();
                draw_composer(frame, area, &mut app);
            })
            .unwrap();
        let mut typed_row = None;
        for y in 0..3 {
            let row = row_text(&terminal, y);
            if row.contains("❯ hi") {
                typed_row = Some((y, row));
            }
        }
        let (y, row) = typed_row.expect("typed row");
        assert_eq!(y, 1, "single-line typed text is vertically centered");
        assert_eq!(row.find('❯').unwrap(), 2, "typed text is left-aligned");
    }

    #[test]
    fn running_work_uses_rotating_dot_matrix_spinner() {
        let mut cell = sample_cell("c1", "eval", Vec::new());
        cell.running = true;
        let activity = ActivityView {
            id: "a1".into(),
            kind: ActivityKind::Commands,
            cells: vec![cell],
            expanded: true,
        };
        let mut lines = Vec::new();
        let mut headers = Vec::new();
        render_activity(&mut lines, &activity, 80, SPINNER[3], &mut headers);
        let text = lines.iter().map(line_text).collect::<Vec<_>>().join("\n");
        assert!(text.contains(SPINNER[3]), "{text}");
        assert!(
            !text.chars().any(|c| matches!(c, '░' | '▒' | '▓' | '█')),
            "running work must not use shade blocks: {text}"
        );
    }

    #[test]
    fn reasoning_block_lines_are_clickable_when_drawn() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let (tx, _rx) = std::sync::mpsc::channel();
        let mut app = App::new(
            dot_code_host::Home::at("/tmp/unused-dot-code-home"),
            dot_code_host::Config::default(),
            Vec::new(),
            tx,
            std::path::PathBuf::from("/tmp"),
        );
        let mut turn = TurnView::new(0, false);
        turn.work.push(WorkItem::Reasoning {
            text: "one\ntwo\nthree\nfour\nfive".into(),
            expanded: false,
        });
        turn.work.push(WorkItem::Activity(ActivityView {
            id: "c1".into(),
            kind: ActivityKind::Commands,
            cells: vec![sample_cell("c1", "eval", Vec::new())],
            expanded: false,
        }));
        turn.recompute_stats();
        app.items.push(Item::Turn(turn));
        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let reasoning: Vec<_> = app
            .click_regions
            .iter()
            .filter(|r| matches!(r.action, ClickAction::ToggleReasoning { .. }))
            .collect();
        assert_eq!(
            reasoning.len(),
            3,
            "all reasoning lines must be clickable, got regions: {:?}",
            app.click_regions
        );
    }

    #[test]
    fn running_symbol_cycles_through_claude_glyphs() {
        let sequence: Vec<&str> = (0..6).map(running_symbol).collect();
        assert_eq!(sequence, vec!["·", "✢", "✳", "✶", "✻", "✽"]);
        assert_eq!(running_symbol(6), "·");
        assert_eq!(running_symbol(13), "✢");
    }

    #[test]
    fn token_formatting_is_compact() {
        assert_eq!(format_tokens(42), "42");
        assert_eq!(format_tokens(1500), "1.5k");
        assert_eq!(format_tokens(1_000_000), "1M");
        assert_eq!(format_tokens(1_250_000), "1.2M");
    }
}

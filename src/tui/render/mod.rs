use crate::core::edits::{FileEdit, edit_totals, merge_file_edits};
use crate::core::images::ImageSummary;
use crate::present::{format_duration, progress_bar};
use crate::tui::markdown::render_markdown;
use crate::tui::state::{
    ActivityKind, ActivityView, App, CachedRender, CellView, ClickAction, ClickRegion, Composer,
    ComposerHitLine, ComposerPiece, Item, ListOverlay, OverlayKind, SlashCommand, TurnView,
    WorkItem, image_summary_key,
};
use crate::tui::widgets;
use chrono::{Local, TimeZone};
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

mod cache;
mod composer;
mod jobs;
mod overlays;
mod transcript;

use self::cache::*;
use self::composer::*;
use self::jobs::*;
use self::overlays::*;
use self::transcript::*;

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
        // Fast path: plain ASCII (no tabs/CR) wraps at fixed byte columns.
        // Streaming reasoning re-wraps long text on every frame, so avoid the
        // per-char unicode-width loop for the common case.
        if raw
            .bytes()
            .all(|byte| byte < 0x80 && byte != b'\t' && byte != b'\r')
        {
            for chunk in raw.as_bytes().chunks(width) {
                lines.push(std::str::from_utf8(chunk).unwrap_or_default().to_string());
            }
            continue;
        }
        let mut current = String::new();
        let mut used = 0usize;
        for ch in raw.chars() {
            if ch == '\r' {
                continue;
            }
            let ch_width = if ch == '\t' {
                0
            } else if ch.is_ascii() {
                1
            } else {
                ch.width().unwrap_or(0)
            };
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

pub(super) use crate::present::format_tokens;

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

fn format_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes}B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1}KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1}MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    app.view.click_regions.clear();
    let pending_height = pending_input_height(app, area.width);
    let composer_height = composer_height_for(app, area.width, area.height);
    let jobs_max = max_strip_lines(area.height);
    let jobs_lines = strip_lines(app, area.width, jobs_max);
    let thinking_height = u16::from(app.controller.is_running());
    let attachments_height = composer_images_height(app, area.width);
    // Always keep one blank row between the transcript and the status bands
    // (the thinking row gets its distance from the chat body here too).
    let gap_height = 1u16;
    let jobs_height = if jobs_lines.is_empty() {
        0
    } else {
        let fixed = 2u16
            .saturating_add(gap_height)
            .saturating_add(thinking_height)
            .saturating_add(attachments_height)
            .saturating_add(pending_height)
            .saturating_add(composer_height)
            .saturating_add(2);
        let available = area.height.saturating_sub(fixed.saturating_add(3));
        (jobs_lines.len() as u16).min(available.max(1))
    };
    let chunks = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(3),
        Constraint::Length(gap_height),
        Constraint::Length(thinking_height),
        Constraint::Length(jobs_height),
        Constraint::Length(pending_height),
        Constraint::Length(attachments_height),
        Constraint::Length(composer_height),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .split(area);
    draw_header(frame, chunks[0], app);
    draw_transcript(frame, chunks[1], app);
    draw_transcript_overlays(frame, chunks[1], app);
    // Thinking status band (no background), then the jobs strip between it
    // and the composer (also no background).
    if thinking_height > 0 {
        draw_thinking_line(frame, chunks[3], app);
    }
    if !jobs_lines.is_empty() {
        let shown: Vec<StripLine> = jobs_lines.into_iter().take(jobs_height as usize).collect();
        draw_jobs_strip(frame, chunks[4], app, shown);
    }
    draw_pending_input(frame, chunks[5], app);
    draw_composer_images(frame, chunks[6], app);
    draw_composer(frame, chunks[7], app);
    draw_info_line(frame, chunks[8], app);
    draw_hints_line(frame, chunks[9], app);
    if app.picker.is_some() {
        draw_picker(frame, area, app);
    } else if app.active_overlay().is_some() {
        draw_list_overlay(frame, area, app);
    } else if let Some(matches) = app.slash_palette() {
        if !matches.is_empty() {
            draw_slash_palette(frame, chunks[7], area, app, &matches);
        }
    }
    apply_hover_highlight(frame, app);
    capture_screen(frame, app);
}

fn apply_hover_highlight(frame: &mut Frame, app: &App) {
    if app.pointer.drag_start.is_some() || app.pointer.range.is_some() {
        return;
    }
    let Some((column, row)) = app.pointer.hover else {
        return;
    };
    let Some(region) = app.view.click_regions.iter().rev().find(|region| {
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
            .view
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

fn fill_screen_row(buffer: &Buffer, area: Rect, y: u16, row: &mut Vec<String>) {
    let width = area.width as usize;
    row.resize_with(width, String::new);
    for cell in row.iter_mut() {
        cell.clear();
    }
    let right = area.right();
    let mut x = area.left();
    let mut col = 0usize;
    while x < right && col < width {
        let symbol = buffer[(x, y)].symbol();
        row[col].push_str(symbol);
        let cells = if symbol.len() == 1 && symbol.as_bytes()[0] < 0x80 {
            1u16
        } else {
            UnicodeWidthStr::width(symbol).max(1) as u16
        };
        let step = cells.min(right.saturating_sub(x));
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
    if app.pointer.range.is_some() || app.pointer.drag_start.is_some() {
        let height = area.height as usize;
        app.view.screen_cells.resize_with(height, Vec::new);
        for (row_index, y) in (area.top()..area.bottom()).enumerate() {
            fill_screen_row(buffer, area, y, &mut app.view.screen_cells[row_index]);
        }
        app.view.screen_cells.truncate(height);
    }
    let Some(selection) = app.pointer.range else {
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
    let permissions = "permissions: unrestricted";
    let separator = "  ·  ";
    let reserved = UnicodeWidthStr::width(separator) + UnicodeWidthStr::width(permissions);
    let path_budget = width.saturating_sub(2 + reserved).max(4);
    vec![
        Line::from(vec![
            Span::styled("  >_ ", accent_style()),
            Span::styled(format!("dot-code (v{version})"), accent_style()),
        ]),
        Line::from(vec![
            Span::styled(
                format!("  {}", truncate_display(&cwd, path_budget)),
                Style::default(),
            ),
            Span::styled(separator, dim_style()),
            Span::styled(permissions, dim_style()),
        ]),
    ]
}

fn draw_header(frame: &mut Frame, area: Rect, app: &App) {
    let lines = header_lines(app, area.width as usize);
    frame.render_widget(Paragraph::new(Text::from(lines)), area);
}

fn fill_slab(frame: &mut Frame, rect: Rect) {
    frame.render_widget(Clear, rect);
    frame
        .buffer_mut()
        .set_style(rect, Style::default().bg(SLAB_BG));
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
        turn.live_expanded = true;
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
        assert_eq!(
            lines.len(),
            4,
            "two content lines + one more row + collapse row"
        );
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
        assert!(texts[3].contains("− collapse"));
        assert_eq!(
            headers,
            vec![
                (ClickAction::ToggleReasoning { turn: 4, work: 0 }, 0),
                (ClickAction::ToggleReasoning { turn: 4, work: 0 }, 1),
                (ClickAction::ToggleReasoning { turn: 4, work: 0 }, 2),
                (ClickAction::ToggleTurn(4), 3),
            ]
        );

        let mut turn = TurnView::new(0, false);
        turn.live_expanded = true;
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
        let (collapse_action, collapse_local) = expanded_headers.last().unwrap();
        assert_eq!(
            (collapse_action, *collapse_local),
            (&ClickAction::ToggleTurn(4), expanded.len() - 1)
        );
        assert!(
            expanded_headers[..expanded_headers.len() - 1]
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
    fn running_turn_defaults_to_working_header_and_single_instruction_preview() {
        let mut turn = TurnView::new(0, false);
        turn.work.push(WorkItem::Reasoning {
            text: "secret thought".into(),
            expanded: false,
        });
        let mut edit_cell = sample_cell("c0", "eval", vec![sample_edit()]);
        edit_cell.editing = vec!["src/a.rs".into()];
        turn.work.push(WorkItem::Activity(ActivityView {
            id: "edit".into(),
            kind: ActivityKind::Edits,
            cells: vec![edit_cell],
            expanded: true,
        }));
        let mut running = sample_cell("c1", "eval", Vec::new());
        running.running = true;
        running.description = "run the test suite".into();
        turn.work.push(WorkItem::Activity(ActivityView {
            id: "c1".into(),
            kind: ActivityKind::Commands,
            cells: vec![running],
            expanded: true,
        }));

        let mut lines = Vec::new();
        let mut headers = Vec::new();
        render_item_at(
            &Item::Turn(turn.clone()),
            Some(7),
            120,
            "⠋",
            &mut lines,
            &mut headers,
        );
        assert_eq!(
            lines.len(),
            3,
            "header + one wrapped instruction + two-line thinking tail"
        );
        let text = lines.iter().map(line_text).collect::<Vec<_>>().join("\n");
        assert!(text.contains("● Working for 0ms"), "{text}");
        assert!(text.contains("run the test suite"), "{text}");
        assert!(text.contains("editing 1 file +3 -1"), "{text}");
        assert!(text.contains("running 1 shell command"), "{text}");
        assert!(text.contains("└ $ echo hi"), "{text}");
        assert!(
            text.contains("∴ secret thought"),
            "collapsed running view shows the thinking tail below Working: {text}"
        );
        assert_eq!(
            headers,
            vec![
                (ClickAction::ToggleTurn(7), 0),
                (ClickAction::ToggleTurn(7), 1),
                (ClickAction::ToggleTurn(7), 2)
            ]
        );

        let plus = lines[0]
            .spans
            .iter()
            .find(|span| span.content.contains("+3"))
            .expect("+3 span");
        let minus = lines[0]
            .spans
            .iter()
            .find(|span| span.content.contains("-1"))
            .expect("-1 span");
        assert_eq!(plus.style.fg, Some(Color::Green));
        assert_eq!(minus.style.fg, Some(Color::Red));

        let command = &lines[1];
        assert!(
            command.spans.iter().all(|span| {
                span.content.trim().is_empty() || span.style.add_modifier.contains(Modifier::DIM)
            }),
            "instruction preview is dim: {command:?}"
        );

        let lamp_style = |spinner: &str| {
            let mut rendered = Vec::new();
            let mut ignored = Vec::new();
            render_item_at(
                &Item::Turn(turn.clone()),
                None,
                120,
                spinner,
                &mut rendered,
                &mut ignored,
            );
            rendered[0]
                .spans
                .iter()
                .find(|span| span.content.contains('●'))
                .expect("lamp span")
                .style
        };
        assert_ne!(
            lamp_style("⠋"),
            lamp_style("⠹"),
            "breathing lamp color follows the spinner phase"
        );

        let mut expanded_turn = turn.clone();
        expanded_turn.live_expanded = true;
        let mut expanded = Vec::new();
        let mut expanded_headers = Vec::new();
        render_item_at(
            &Item::Turn(expanded_turn),
            Some(7),
            120,
            "⠋",
            &mut expanded,
            &mut expanded_headers,
        );
        let expanded_text = expanded
            .iter()
            .map(line_text)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(expanded_text.contains("secret thought"), "{expanded_text}");
        assert!(expanded_text.contains("Ran 1 command"), "{expanded_text}");
        let collapse_line = expanded
            .iter()
            .position(|line| line_text(line).contains("− collapse"))
            .expect("expanded running view has a collapse row");
        assert!(
            expanded_headers.contains(&(ClickAction::ToggleTurn(7), collapse_line)),
            "collapse row toggles the running turn: {expanded_headers:?}"
        );
    }

    #[test]
    fn compact_running_header_omits_final_body_and_limits_one_instruction() {
        let mut turn = TurnView::new(0, false);
        turn.pending_text = "first line\nanalysing parser".into();
        let mut lines = Vec::new();
        let mut headers = Vec::new();
        render_item_at(
            &Item::Turn(turn.clone()),
            Some(1),
            90,
            "⠋",
            &mut lines,
            &mut headers,
        );
        let text = lines.iter().map(line_text).collect::<Vec<_>>().join("\n");
        assert!(lines[0].to_string().contains("● Working for 0ms"), "{text}");
        assert!(
            !lines[0]
                .iter()
                .any(|span| span.content.contains("analysing parser")),
            "final body must not be mixed into the Working for line: {text}"
        );
        assert!(
            !text.contains("analysing parser"),
            "collapsed running body is shown in the thinking row, not the transcript: {text}"
        );
        assert_eq!(
            headers,
            vec![(ClickAction::ToggleTurn(1), 0)],
            "only the compact header row is clickable when no instruction/thinking exists"
        );

        turn.pending_text.clear();
        let mut long = sample_cell("c1", "eval", Vec::new());
        long.running = true;
        long.description = "run something long".into();
        long.code = "echo this-is-a-long-command-".repeat(24);
        turn.work.push(WorkItem::Activity(ActivityView {
            id: "c1".into(),
            kind: ActivityKind::Commands,
            cells: vec![long],
            expanded: true,
        }));
        let mut wrapped = Vec::new();
        let mut headers = Vec::new();
        render_item_at(
            &Item::Turn(turn),
            Some(1),
            40,
            "⠋",
            &mut wrapped,
            &mut headers,
        );
        assert_eq!(wrapped.len(), 6, "header + at most five wrapped rows");
        assert_eq!(headers.len(), 6);
    }

    #[test]
    fn collapsed_views_hide_all_zero_edit_rows() {
        let mut turn = TurnView::new(0, false);
        let mut cell = sample_cell("c1", "eval", Vec::new());
        cell.running = true;
        cell.description = "edit parser".into();
        cell.editing = vec!["src/a.rs".into()];
        cell.code = "apply patch".into();
        turn.work.push(WorkItem::Activity(ActivityView {
            id: "c1".into(),
            kind: ActivityKind::Edits,
            cells: vec![cell],
            expanded: true,
        }));
        let mut lines = Vec::new();
        let mut headers = Vec::new();
        render_item_at(
            &Item::Turn(turn),
            Some(0),
            100,
            "⠋",
            &mut lines,
            &mut headers,
        );
        let text = lines.iter().map(line_text).collect::<Vec<_>>().join("\n");
        assert!(text.contains("editing 1 file"), "{text}");
        assert!(
            !text.contains("+0") && !text.contains("-0"),
            "declared editing without a diff must not show zero stats: {text}"
        );
        assert!(text.contains("└ $ apply patch"), "{text}");
        assert!(!text.contains("└ editing"), "{text}");

        let mut done = TurnView::new(0, false);
        let mut edited = sample_cell(
            "c2",
            "eval",
            vec![FileEdit {
                path: "src/a.rs".into(),
                status: "modified".into(),
                added: 0,
                removed: 0,
                diff: "@@ -1 +1 @@\n same".into(),
            }],
        );
        edited.editing = vec!["src/a.rs".into()];
        done.work.push(WorkItem::Activity(ActivityView {
            id: "c2".into(),
            kind: ActivityKind::Edits,
            cells: vec![edited],
            expanded: true,
        }));
        done.running = false;
        done.collapsed = true;
        done.recompute_stats();
        let mut worked = Vec::new();
        let mut ignored = Vec::new();
        render_item_at(
            &Item::Turn(done),
            Some(0),
            100,
            "⠋",
            &mut worked,
            &mut ignored,
        );
        let header = line_text(&worked[0]);
        assert!(header.contains("1 file changed"), "{header}");
        assert!(
            !header.contains("+0") && !header.contains("-0"),
            "Worked header omits zero diff stats: {header}"
        );
    }

    #[test]
    fn compact_running_edit_preview_keeps_diff_colors() {
        let mut turn = TurnView::new(0, false);
        let mut edit_cell = sample_cell("c0", "eval", vec![sample_edit()]);
        edit_cell.editing = vec!["src/a.rs".into()];
        edit_cell.description = "edit parser".into();
        turn.work.push(WorkItem::Activity(ActivityView {
            id: "edit".into(),
            kind: ActivityKind::Edits,
            cells: vec![edit_cell],
            expanded: true,
        }));
        let mut lines = Vec::new();
        let mut headers = Vec::new();
        render_item_at(
            &Item::Turn(turn),
            Some(2),
            90,
            "⠋",
            &mut lines,
            &mut headers,
        );
        assert!(lines.len() > 1, "edit preview rows exist");
        assert!(lines.len() <= 6, "header + up to five edit preview rows");
        let text = lines.iter().map(line_text).collect::<Vec<_>>().join("\n");
        assert!(text.contains("src/a.rs"), "{text}");
        assert!(text.contains("+3") && text.contains("-1"), "{text}");
        assert!(
            lines[1..]
                .iter()
                .flat_map(|line| line.spans.iter())
                .any(|span| { span.style.bg.is_some() || span.style.fg == Some(Color::Green) }),
            "edit preview keeps diff styling: {lines:?}"
        );
    }

    #[test]
    fn compact_running_turn_keeps_the_thinking_band() {
        let mut app = test_app();
        app.status = "thinking".into();
        app.controller
            .set_running_for_test(crate::runtime::TurnTask {
                cancel: crate::core::cancel::CancelToken::new(),
                steer: None,
                queue: None,
                started: std::time::Instant::now(),
                _join: std::thread::spawn(|| {}),
            });
        let mut turn = TurnView::new(0, false);
        let mut running = sample_cell("c1", "eval", Vec::new());
        running.running = true;
        running.description = "build the parser".into();
        turn.work.push(WorkItem::Activity(ActivityView {
            id: "c1".into(),
            kind: ActivityKind::Commands,
            cells: vec![running],
            expanded: true,
        }));
        turn.recompute_stats();
        app.items.push(Item::Turn(turn));

        let rows = render_rows(&mut app, 90, 24);
        let screen = rows
            .iter()
            .map(|(row, _)| row.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(screen.contains("● Working for 0ms"), "{screen}");
        assert!(screen.contains("build the parser"), "{screen}");
        assert!(
            screen.contains("Thinking…"),
            "the input thinking row stays visible above the composer: {screen}"
        );
        assert!(
            app.view
                .click_regions
                .iter()
                .filter(|region| matches!(region.action, ClickAction::ToggleTurn(0)))
                .count()
                >= 2,
            "the compact rows are clickable"
        );

        app.items.iter_mut().for_each(|item| {
            if let Item::Turn(turn) = item {
                turn.live_expanded = true;
            }
        });
        let rows = render_rows(&mut app, 90, 24);
        let screen = rows
            .iter()
            .map(|(row, _)| row.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            screen.contains("Thinking…"),
            "expanded view keeps the band: {screen}"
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
        assert!(header.contains("1 file changed"), "{header}");
        assert!(header.contains("+3"));
        assert!(header.contains("-1"));
        let plus = lines[0]
            .spans
            .iter()
            .find(|span| span.content.contains("+3"))
            .expect("+3 span");
        let minus = lines[0]
            .spans
            .iter()
            .find(|span| span.content.contains("-1"))
            .expect("-1 span");
        assert!(
            !plus.style.add_modifier.contains(Modifier::DIM)
                && !minus.style.add_modifier.contains(Modifier::DIM),
            "added/removed counts stay bright instead of dim"
        );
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
        let copied = crate::tui::clipboard::selection_text(&[row.clone()], (0, 0), (9, 0));
        assert_eq!(copied, "精确 a");
        let mid = crate::tui::clipboard::selection_text(&[row], (1, 0), (2, 0));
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
    fn shimmer_is_deterministic_with_varying_styles() {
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
    }

    #[test]
    fn welcome_keeps_plain_header_and_animates_braille_wordmark() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let mut app = test_app();
        let backend = TestBackend::new(100, 32);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let snapshot = |terminal: &Terminal<TestBackend>| -> String {
            (0..32)
                .map(|y| {
                    (0..100)
                        .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        let first = snapshot(&terminal);
        assert!(first.contains(">_ dot-code (v"), "{first}");
        assert!(first.contains("permissions: unrestricted"), "{first}");
        assert!(
            first
                .chars()
                .any(|ch| (0x2801..=0x28FF).contains(&(ch as u32))),
            "braille wordmark is drawn: {first}"
        );
        assert!(
            !first.contains('●'),
            "no cell-sized dots in the wordmark: {first}"
        );

        let styled = |terminal: &Terminal<TestBackend>| -> Vec<(String, ratatui::style::Style)> {
            (0..32)
                .flat_map(|y| (0..100).map(move |x| (x, y)))
                .map(|(x, y)| {
                    let cell = &terminal.backend().buffer()[(x, y)];
                    (cell.symbol().to_string(), cell.style())
                })
                .collect()
        };
        let base = styled(&terminal);

        app.tick = 20;
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let second = snapshot(&terminal);
        let moved = styled(&terminal);
        assert_ne!(
            first, second,
            "3D wordmark yaws with the tick, so its braille glyphs change"
        );
        assert!(
            base.iter().zip(moved.iter()).any(|(a, b)| a != b),
            "wordmark cells change with the tick"
        );
    }

    fn test_app() -> App {
        let (tx, _rx) = std::sync::mpsc::channel();
        App::new(
            crate::host::Home::at("/tmp/unused-dot-code-home"),
            crate::host::Config::default(),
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
        app.picker = Some(crate::tui::state::Picker::new(
            crate::tui::state::PickerKind::Model,
            vec![crate::tui::state::PickerItem {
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
        app.peers_overlay = Some(crate::tui::state::ListOverlay::new(
            OverlayKind::Peers,
            Vec::new(),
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
    fn peers_overlay_height_accounts_for_long_two_line_items() {
        use crate::tui::state::{ListOverlay, OverlayItem, OverlayKind};

        let items: Vec<OverlayItem> = (0..8)
            .map(|index| OverlayItem {
                section: "Messages",
                label: format!("message-{index}"),
                detail: format!("detail {index}"),
                badge: "unread".into(),
                summary: format!("long summary line for message {index}"),
                timestamp_ms: None,
                peer_online: None,
            })
            .collect();
        let mut overlay = ListOverlay::new(OverlayKind::Peers, items);
        overlay.select_last();
        let mut app = test_app();
        app.peers_overlay = Some(overlay);
        let rows = render_rows(&mut app, 100, 24);
        let title_y = rows
            .iter()
            .position(|(row, _)| row.contains("Peers · events"))
            .expect("peers overlay visible");
        assert!(
            title_y < 10,
            "two-line items should expand the sheet: title at y={title_y}"
        );
        assert!(rows.iter().any(|(row, _)| row.contains("message-7")));
        assert!(
            rows.iter()
                .any(|(row, _)| row.contains("long summary line for message 7")),
            "selected two-line item must stay visible"
        );
    }

    #[test]
    fn peers_overlay_expands_for_long_selected_detail() {
        use crate::tui::state::{ListOverlay, OverlayItem, OverlayKind};

        let detail = (1..=20)
            .map(|line| format!("detail line {line:02}"))
            .collect::<Vec<_>>()
            .join("\n");
        let overlay = ListOverlay::new(
            OverlayKind::Peers,
            vec![OverlayItem {
                section: "Messages",
                label: "long-message".into(),
                detail,
                badge: String::new(),
                summary: String::new(),
                timestamp_ms: None,
                peer_online: None,
            }],
        );
        let mut app = test_app();
        app.peers_overlay = Some(overlay);
        let rows = render_rows(&mut app, 100, 40);
        let title_y = rows
            .iter()
            .position(|(row, _)| row.contains("Peers · events"))
            .expect("peers overlay visible");
        assert!(
            title_y <= 18,
            "long detail should expand the sheet up to the available height: y={title_y}"
        );
        assert!(
            rows.iter().any(|(row, _)| row.contains("detail line 20")),
            "long detail should be visible without scrolling when the terminal is tall"
        );
    }

    #[test]
    fn picker_height_uses_available_terminal_space() {
        use crate::tui::state::{Picker, PickerItem, PickerKind};

        let items: Vec<PickerItem> = (0..20)
            .map(|index| PickerItem {
                value: index.to_string(),
                label: format!("item-{index}"),
                detail: "detail".into(),
            })
            .collect();
        let mut app = test_app();
        app.picker = Some(Picker::new(PickerKind::Model, items, None));
        let rows = render_rows(&mut app, 100, 30);
        let title_y = rows
            .iter()
            .position(|(row, _)| row.contains("Select model"))
            .expect("picker visible");
        assert!(
            title_y <= 8,
            "picker should grow past the old 12-row cap: y={title_y}"
        );
    }

    #[test]
    fn thinking_hover_tints_the_whole_block_background() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let mut app = test_app();
        let mut turn = TurnView::new(0, false);
        turn.live_expanded = true;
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
            .view
            .click_regions
            .iter()
            .filter(|r| matches!(r.action, ClickAction::ToggleReasoning { .. }))
            .map(|r| r.rect)
            .collect();
        assert_eq!(reasoning.len(), 3);
        app.pointer.hover = Some((reasoning[0].x + 4, reasoning[0].y));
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
            app.view.screen_cells.is_empty(),
            "normal draw skips copying the whole screen"
        );

        app.pointer.drag_start = Some((2, 3));
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert!(
            !app.view.screen_cells.is_empty(),
            "drag selection starts screen capture"
        );
        assert!(
            app.view
                .screen_cells
                .iter()
                .any(|row| row.iter().any(|c| c == "c"))
        );

        app.pointer.drag_start = None;
        app.pointer.range = Some(crate::tui::state::Selection {
            anchor: (0, 3),
            cursor: (4, 3),
        });
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert!(!app.view.screen_cells.is_empty());
    }

    #[test]
    fn composer_images_render_in_a_wrapping_strip_above_the_input() {
        use base64::Engine as _;

        let mut app = test_app();
        let png = base64::engine::general_purpose::STANDARD
            .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=")
            .unwrap();
        app.insert_str("look");
        app.attach_image("shot.png".into(), &png).unwrap();
        app.attach_image("two.png".into(), &png).unwrap();
        assert_eq!(app.composer_text().trim(), "look");
        assert_eq!(app.composer.attachments.len(), 2);
        let slots = composer_image_slots(&app.composer.attachments, 80);
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[0].y, slots[1].y, "two images sit side by side");
        assert!(slots[1].x > slots[0].x, "second image is to the right");
        assert!(
            composer_images_height(&app, 80) >= COMPOSER_IMAGE_ROWS + 1,
            "the strip is reserved above the composer"
        );

        let rows = render_rows(&mut app, 80, 24);
        assert!(
            rows.iter().any(|(row, _)| row.contains("❯ look")),
            "text stays in the input box"
        );
        assert!(
            rows.iter().all(|(row, _)| !row.contains("[Image")),
            "image tokens are no longer inline in the composer"
        );
        assert!(
            rows.iter().all(|(row, _)| !row.contains("shot.png")),
            "composer thumbnails do not show filenames"
        );
        assert_eq!(
            app.transcript_images.len(),
            2,
            "composer thumbnails are decoded for drawing"
        );

        // Narrow width wraps the strip onto multiple rows.
        let slots = composer_image_slots(&app.composer.attachments, 12);
        assert!(slots.len() == 2);
        assert!(
            slots[1].y > slots[0].y || slots[1].x <= slots[0].x,
            "narrow composer wraps images: {slots:?}"
        );

        app.backspace();
        assert_eq!(
            app.composer.attachments.len(),
            1,
            "backspace deletes the whole attachment"
        );
        assert_eq!(app.composer_text().trim(), "look");
        app.backspace();
        app.backspace();
        assert!(app.composer.attachments.is_empty());
        assert_eq!(app.composer_text().trim(), "look");
        assert_eq!(composer_images_height(&app, 80), 0);
    }

    #[test]
    fn composer_large_pasted_text_renders_as_a_text_block_token() {
        let mut app = test_app();
        let big = (0..10)
            .map(|index| format!("secret line {index}"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(app.insert_pasted_text(&big));
        let rows = render_rows(&mut app, 100, 24);
        let composer_row = rows
            .iter()
            .map(|(row, _)| row)
            .find(|row| row.contains("[Block1]"))
            .expect("text block token in composer");
        assert!(!composer_row.contains("lines"), "{composer_row:?}");
        assert!(
            rows.iter().all(|(row, _)| !row.contains("secret line")),
            "large pasted text is collapsed in the composer"
        );
        app.backspace();
        assert!(app.composer.text_blocks.is_empty());
        assert_eq!(app.composer_text(), "");
    }

    #[test]
    fn composer_file_tokens_render_and_expand_to_the_path() {
        let mut app = test_app();
        let path = std::path::PathBuf::from("/tmp/quarterly.csv");
        app.attach_file(path.clone());
        let rows = render_rows(&mut app, 100, 24);
        let composer_row = rows
            .iter()
            .map(|(row, _)| row)
            .find(|row| row.contains("[File1]"))
            .expect("file token in composer");
        assert!(composer_row.contains("[File1]"), "{composer_row:?}");
        assert!(
            rows.iter().all(|(row, _)| !row.contains("quarterly.csv")),
            "the path is collapsed in the composer"
        );
        assert_eq!(app.composer_text(), path.display().to_string());
        app.backspace();
        assert!(app.composer.files.is_empty());
        assert_eq!(app.composer_text(), "");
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
        assert_eq!(app.composer.cursor, 5);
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
        assert_eq!(app.composer.cursor, app.composer.pieces.len());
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
        let data_url = crate::core::images::data_url("image/png", &png);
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
            rows.iter().all(|(row, _)| !row.contains("[1]")),
            "sent images have no [1] caption badges: {:?}",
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
    fn header_is_plain_two_line_codex_style() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let mut app = App::new(
            crate::host::Home::at("/tmp/unused-dot-code-home"),
            crate::host::Config::default(),
            Vec::new(),
            tx,
            std::path::PathBuf::from("/tmp"),
        );
        app.info = Some(crate::tui::state::ActiveInfo {
            session_id: "834f2188-aaaa-bbbb".into(),
            title: "fix parser".into(),
            name: None,
            role: None,
            cwd: std::path::PathBuf::from("/home/dev/dot-code"),
            tool: "auto".into(),
            model: None,
            effort: None,
            context_window_override: None,
            dir: std::path::PathBuf::from("/tmp"),
        });
        let lines = header_lines(&app, 100);
        assert_eq!(lines.len(), 2);
        let first = line_text(&lines[0]);
        assert!(first.contains(">_ dot-code (v"), "{first}");
        let second = line_text(&lines[1]);
        assert!(second.contains("/home/dev/dot-code"), "{second}");
        assert!(second.contains("permissions: unrestricted"), "{second}");
        assert!(
            second.find("/home/dev/dot-code") < second.find("permissions: unrestricted"),
            "permissions follows the full path: {second}"
        );
        assert!(!first.contains('⠿'));
    }

    #[test]
    fn info_line_shows_project_name_and_git_branch() {
        let temp = tempfile::tempdir().unwrap();
        let repo = temp.path().join("dot-code");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::write(repo.join(".git/HEAD"), "ref: refs/heads/feat/tui-polish\n").unwrap();
        let mut app = test_app();
        app.info = Some(crate::tui::state::ActiveInfo {
            session_id: "s".into(),
            title: "t".into(),
            name: None,
            role: None,
            cwd: repo.clone(),
            tool: "auto".into(),
            model: None,
            effort: None,
            context_window_override: None,
            dir: std::path::PathBuf::from("/tmp"),
        });
        let rows = render_rows(&mut app, 100, 24);
        let info = rows
            .iter()
            .rev()
            .map(|(row, _)| row)
            .find(|row| row.contains("no model"))
            .expect("info line visible");
        assert!(info.contains("dot-code"), "{info}");
        assert!(info.contains("feat/tui-polish"), "{info}");
        assert!(!info.contains("📁"), "no unicode icon: {info}");
        assert!(!info.contains("⎇"), "no unicode icon: {info}");
        assert!(
            !info.contains(&repo.display().to_string()),
            "full path is not repeated in the info line: {info}"
        );
        let header = render_rows(&mut app, 100, 24)
            .into_iter()
            .map(|(row, _)| row)
            .find(|row| row.contains("permissions: unrestricted"))
            .expect("header line visible");
        assert!(header.contains(&repo.display().to_string()), "{header}");
    }

    #[test]
    fn info_line_colors_model_and_project_differently() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let temp = tempfile::tempdir().unwrap();
        let repo = temp.path().join("dot-code");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::write(repo.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        let mut app = test_app();
        app.info = Some(crate::tui::state::ActiveInfo {
            session_id: "s".into(),
            title: "".into(),
            name: None,
            role: None,
            cwd: repo,
            tool: "auto".into(),
            model: None,
            effort: None,
            context_window_override: None,
            dir: std::path::PathBuf::from("/tmp"),
        });
        let backend = TestBackend::new(100, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let buffer = terminal.backend().buffer();
        let (row, text) = (0..buffer.area.height)
            .map(|y| {
                let row: String = (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect();
                (y, row)
            })
            .rev()
            .find(|(_, row)| row.contains("no model"))
            .expect("info line visible");
        let model_x = text.find("no model").unwrap() as u16;
        let project_x = text.find("dot-code").unwrap() as u16;
        assert_eq!(buffer[(model_x, row)].fg, Color::Cyan);
        assert_eq!(buffer[(project_x, row)].fg, Color::Green);
        assert_ne!(buffer[(model_x, row)].fg, buffer[(project_x, row)].fg);
    }

    #[test]
    fn git_branch_supports_worktree_gitdir_files_and_detached_heads() {
        let temp = tempfile::tempdir().unwrap();
        let worktree = temp.path().join("worktree");
        let git_dir = temp.path().join(".git/worktrees/worktree");
        std::fs::create_dir_all(&worktree).unwrap();
        std::fs::create_dir_all(&git_dir).unwrap();
        std::fs::write(
            worktree.join(".git"),
            "gitdir: ../.git/worktrees/worktree\n",
        )
        .unwrap();
        std::fs::write(git_dir.join("HEAD"), "ref: refs/heads/fix/window\n").unwrap();
        assert_eq!(git_branch(&worktree).as_deref(), Some("fix/window"));

        let detached = temp.path().join("detached");
        std::fs::create_dir_all(detached.join(".git")).unwrap();
        std::fs::write(
            detached.join(".git/HEAD"),
            "0123456789abcdef0123456789abcdef01234567\n",
        )
        .unwrap();
        assert_eq!(git_branch(&detached).as_deref(), Some("@0123456"));

        let plain = temp.path().join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        assert_eq!(git_branch(&plain), None);
    }

    #[test]
    fn draw_smoke_uses_quiet_codex_layout() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let (tx, _rx) = std::sync::mpsc::channel();
        let mut app = App::new(
            crate::host::Home::at("/tmp/unused-dot-code-home"),
            crate::host::Config::default(),
            Vec::new(),
            tx,
            std::path::PathBuf::from("/home/dev/dot-code"),
        );
        app.info = Some(crate::tui::state::ActiveInfo {
            session_id: "834f2188-aaaa-bbbb".into(),
            title: "fix parser".into(),
            name: None,
            role: None,
            cwd: std::path::PathBuf::from("/home/dev/dot-code"),
            tool: "auto".into(),
            model: None,
            effort: None,
            context_window_override: None,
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
        app.pointer.hover = Some((worked_x, worked_row));
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let hovered = &terminal.backend().buffer()[(worked_x, worked_row)];
        assert_eq!(
            hovered.fg,
            Color::Cyan,
            "hovered clickable Worked text changes to accent color"
        );
    }

    #[test]
    fn running_overlay_does_not_decay_a_stale_token_rate_while_idle() {
        let mut app = test_app();
        app.status = "thinking".into();
        app.output_tokens = 900;
        app.controller
            .set_running_for_test(crate::runtime::TurnTask {
                cancel: crate::core::cancel::CancelToken::new(),
                steer: None,
                queue: None,
                started: std::time::Instant::now(),
                _join: std::thread::spawn(|| {}),
            });
        let rows = render_rows(&mut app, 90, 24);
        let overlay = rows
            .iter()
            .map(|(row, _)| row)
            .find(|row| row.contains("Thinking…"))
            .expect("running overlay is visible")
            .clone();
        assert!(
            overlay.contains("↓ 900 tokens"),
            "completed output stays visible: {overlay}"
        );
        assert!(
            overlay.contains("0.0 tok/s"),
            "no request is streaming, so the rate is zero: {overlay}"
        );

        app.begin_turn_usage();
        let rows = render_rows(&mut app, 90, 24);
        let overlay = rows
            .iter()
            .map(|(row, _)| row)
            .find(|row| row.contains("Thinking…"))
            .expect("running overlay is visible")
            .clone();
        assert!(
            overlay.contains("↓ 0 tokens"),
            "previous turn tokens are cleared on a new turn: {overlay}"
        );
        assert!(
            overlay.contains("0.0 tok/s"),
            "fresh turn starts at zero rate: {overlay}"
        );
    }

    #[test]
    fn collapsed_running_body_sits_before_tokens_in_thinking_row() {
        let mut app = test_app();
        app.status = "thinking".into();
        app.output_tokens = 900;
        app.controller
            .set_running_for_test(crate::runtime::TurnTask {
                cancel: crate::core::cancel::CancelToken::new(),
                steer: None,
                queue: None,
                started: std::time::Instant::now(),
                _join: std::thread::spawn(|| {}),
            });
        let mut turn = TurnView::new(0, false);
        turn.pending_text = "first line\nwatching PR 73 CI".into();
        turn.recompute_stats();
        app.items.push(Item::Turn(turn));
        let rows = render_rows(&mut app, 140, 24);
        let screen = rows
            .iter()
            .map(|(row, _)| row.clone())
            .collect::<Vec<_>>()
            .join("\n");
        let row = rows
            .iter()
            .map(|(row, _)| row.clone())
            .find(|row| row.contains("Thinking…"))
            .expect("thinking row visible");
        let body = row
            .find("watching PR 73 CI")
            .unwrap_or_else(|| panic!("body missing from thinking row: {row:?}"));
        let tokens = row.find("↓ 900 tokens").expect("token count");
        let rate = row.find("tok/s").expect("token rate");
        assert!(body < tokens && tokens < rate, "{row}");
        assert_eq!(
            screen.matches("watching PR 73 CI").count(),
            1,
            "body appears only in the thinking row, not the transcript: {screen}"
        );

        // After a tool starts, narration carries the latest model body text.
        if let Some(Item::Turn(turn)) = app.items.last_mut() {
            turn.pending_text.clear();
            turn.work
                .push(WorkItem::Narration("progress narration".into()));
        }
        let rows = render_rows(&mut app, 140, 24);
        let row = rows
            .iter()
            .map(|(row, _)| row.clone())
            .find(|row| row.contains("Thinking…"))
            .expect("thinking row visible");
        assert!(row.contains("progress narration"), "{row}");
        assert!(
            row.find("progress narration").unwrap() < row.find("↓ 900 tokens").unwrap(),
            "{row}"
        );

        // Expanded mode keeps the body in the transcript, not in the status row.
        if let Some(Item::Turn(turn)) = app.items.last_mut() {
            turn.live_expanded = true;
            turn.pending_text = "expanded body".into();
        }
        let rows = render_rows(&mut app, 140, 24);
        let screen = rows
            .iter()
            .map(|(row, _)| row.clone())
            .collect::<Vec<_>>()
            .join("\n");
        let row = rows
            .iter()
            .map(|(row, _)| row.clone())
            .find(|row| row.contains("Thinking…"))
            .expect("thinking row visible");
        assert!(!row.contains("expanded body"), "{row}");
        assert_eq!(
            screen.matches("expanded body").count(),
            1,
            "expanded body renders only in the transcript: {screen}"
        );
    }

    #[test]
    fn steered_prefix_renders_worked_user_and_new_working_block() {
        let mut app = test_app();
        app.status = "thinking".into();
        app.controller
            .set_running_for_test(crate::runtime::TurnTask {
                cancel: crate::core::cancel::CancelToken::new(),
                steer: None,
                queue: None,
                started: std::time::Instant::now(),
                _join: std::thread::spawn(|| {}),
            });
        let mut old = TurnView::new(0, false);
        old.running = false;
        old.show_worked_header = true;
        old.collapsed = true;
        old.duration_ms = 1200;
        old.final_text = "partial answer".into();
        app.items.push(Item::Turn(old));
        app.items.push(Item::User {
            text: "actually do B".into(),
            images: Vec::new(),
        });
        let mut live = TurnView::new(0, false);
        live.recompute_stats();
        app.items.push(Item::Turn(live));
        let rows = render_rows(&mut app, 100, 24);
        let screen = rows
            .iter()
            .map(|(row, _)| row.clone())
            .collect::<Vec<_>>()
            .join("\n");
        let worked = screen.find("▸ Worked for 1.2s").expect("worked header");
        let user = screen
            .find("actually do B")
            .expect("steer user message visible");
        let working = screen.find("● Working for").expect("new live block");
        assert!(
            worked < user && user < working,
            "worked prefix, steer message and new working block stay ordered: {screen}"
        );
    }

    #[test]
    fn collapsed_thinking_preview_sits_below_working_and_status_row_has_no_content() {
        let mut app = test_app();
        app.status = "thinking".into();
        app.output_tokens = 900;
        app.controller
            .set_running_for_test(crate::runtime::TurnTask {
                cancel: crate::core::cancel::CancelToken::new(),
                steer: None,
                queue: None,
                started: std::time::Instant::now(),
                _join: std::thread::spawn(|| {}),
            });
        let mut turn = TurnView::new(0, false);
        turn.work.push(WorkItem::Reasoning {
            text: "older thought\nlatest hidden thought   with spaces".into(),
            expanded: false,
        });
        turn.recompute_stats();
        app.items.push(Item::Turn(turn));

        let rows = render_rows(&mut app, 100, 24);
        let row = rows
            .iter()
            .map(|(row, _)| row.clone())
            .find(|row| row.contains("Thinking…"))
            .expect("thinking row visible");
        assert!(!row.contains(" · 0s"), "elapsed time is gone: {row}");
        assert!(row.contains("↓ 900 tokens"), "{row}");
        assert!(
            !row.contains("latest hidden thought"),
            "status row no longer carries thinking content: {row}"
        );
        let screen = rows
            .iter()
            .map(|(row, _)| row.clone())
            .collect::<Vec<_>>()
            .join("\n");
        let working_pos = screen.find("● Working for").expect("working line");
        let thinking_pos = screen
            .find("latest hidden thought")
            .expect("thinking tail preview visible");
        let status_pos = screen.find("Thinking…").expect("status row");
        assert!(
            working_pos < thinking_pos && thinking_pos < status_pos,
            "thinking preview sits between Working and the status row: {screen}"
        );

        if let Some(Item::Turn(turn)) = app.items.last_mut() {
            turn.live_expanded = true;
            if let Some(WorkItem::Reasoning { expanded, .. }) = turn.work.first_mut() {
                *expanded = true;
            }
        }
        let rows = render_rows(&mut app, 100, 24);
        let row = rows
            .iter()
            .map(|(row, _)| row.clone())
            .find(|row| row.contains("Thinking…"))
            .expect("thinking row visible");
        assert!(
            !row.contains("latest hidden thought"),
            "expanded thinking is not duplicated in the status row: {row}"
        );
        assert!(
            rows.iter()
                .any(|(row, _)| row.contains("latest hidden thought")),
            "expanded reasoning stays in the transcript"
        );
    }

    #[test]
    fn collapsed_thinking_preview_keeps_latest_two_lines_and_updates() {
        let mut turn = TurnView::new(0, false);
        turn.work.push(WorkItem::Reasoning {
            text: "first\nsecond\nthird\nfourth".into(),
            expanded: false,
        });
        let mut lines = Vec::new();
        let mut headers = Vec::new();
        render_item_at(
            &Item::Turn(turn.clone()),
            Some(0),
            80,
            "⠋",
            &mut lines,
            &mut headers,
        );
        assert_eq!(lines.len(), 3, "working line + two thinking lines");
        let texts: Vec<String> = lines.iter().map(line_text).collect();
        assert!(texts[0].contains("● Working for"), "{texts:?}");
        assert!(texts[1].contains("∴ third"), "{texts:?}");
        assert!(texts[2].contains("  fourth"), "{texts:?}");
        assert!(
            !texts
                .iter()
                .any(|text| text.contains("first") || text.contains("second")),
            "only the latest two lines are shown: {texts:?}"
        );

        let mut updated = turn.clone();
        if let Some(WorkItem::Reasoning { text, .. }) = updated.work.first_mut() {
            text.push_str("\nfifth");
        }
        let mut lines = Vec::new();
        let mut ignored = Vec::new();
        render_item_at(
            &Item::Turn(updated),
            Some(0),
            80,
            "⠋",
            &mut lines,
            &mut ignored,
        );
        let texts: Vec<String> = lines.iter().map(line_text).collect();
        assert!(texts[1].contains("∴ fourth"), "{texts:?}");
        assert!(texts[2].contains("  fifth"), "{texts:?}");
        assert!(
            !texts.iter().any(|text| text.contains("third")),
            "the two-line preview keeps advancing with streaming thinking: {texts:?}"
        );
    }

    #[test]
    fn running_overlay_keeps_a_blank_row_above_the_composer() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let (tx, _rx) = std::sync::mpsc::channel();
        let mut app = App::new(
            crate::host::Home::at("/tmp/unused-dot-code-home"),
            crate::host::Config::default(),
            Vec::new(),
            tx,
            std::path::PathBuf::from("/tmp"),
        );
        app.status = "thinking".into();
        app.controller
            .set_running_for_test(crate::runtime::TurnTask {
                cancel: crate::core::cancel::CancelToken::new(),
                steer: None,
                queue: None,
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
            1,
            "with no jobs the thinking row sits directly above the composer"
        );
        let thinking_bg = buffer[(0, overlay_row)].bg;
        assert_ne!(thinking_bg, SLAB_BG, "thinking row has no slab background");
        assert_ne!(
            thinking_bg, OVERLAY_BG,
            "thinking row has no overlay background"
        );
        let gap_row: String = (0..buffer.area.width)
            .map(|x| buffer[(x, overlay_row - 1)].symbol())
            .collect();
        assert!(
            gap_row.trim().is_empty(),
            "a blank row separates the thinking row from the chat body: {gap_row:?}"
        );
        assert_ne!(
            buffer[(0, overlay_row - 1)].bg,
            SLAB_BG,
            "the gap row keeps the default background"
        );
    }

    #[test]
    fn thinking_and_jobs_bands_have_no_background_and_jobs_sit_below_thinking() {
        use crate::core::code_mode::jobs::JobView;
        use crate::protocol::JobLifetime;

        let mut app = test_app();
        app.status = "thinking".into();
        app.controller
            .set_running_for_test(crate::runtime::TurnTask {
                cancel: crate::core::cancel::CancelToken::new(),
                steer: None,
                queue: None,
                started: std::time::Instant::now(),
                _join: std::thread::spawn(|| {}),
            });
        app.controller.set_jobs_running_for_test(vec![JobView {
            id: 4,
            command: "sleep 30".into(),
            state: "running",
            lifetime: JobLifetime::Session,
            exit_code: None,
            pid: 104,
            elapsed_s: 12,
            finished_at_ms: None,
            output_path: std::path::PathBuf::from("/tmp/j0004.out"),
        }]);
        let rows = render_rows(&mut app, 100, 30);
        let row_of = |needle: &str| {
            rows.iter()
                .position(|(row, _)| row.contains(needle))
                .unwrap_or_else(|| panic!("row containing {needle:?} not found"))
        };
        let thinking_row = row_of("Thinking…");
        let jobs_row = row_of("j0004");
        let composer_top = rows
            .iter()
            .position(|(_, bgs)| bgs[0] == SLAB_BG)
            .expect("composer slab visible");
        assert!(
            thinking_row < jobs_row && jobs_row < composer_top,
            "order must be thinking -> jobs -> composer: {thinking_row} {jobs_row} {composer_top}"
        );
        assert_eq!(
            jobs_row + 1,
            composer_top,
            "jobs strip sits directly above the composer"
        );
        assert_ne!(rows[thinking_row].1[0], SLAB_BG);
        assert_ne!(rows[thinking_row].1[0], OVERLAY_BG);
        assert_ne!(rows[jobs_row].1[0], SLAB_BG, "jobs strip has no background");
        assert!(rows[thinking_row - 1].0.trim().is_empty());
    }

    #[test]
    fn composer_text_is_left_aligned_and_vertically_centered() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let (tx, _rx) = std::sync::mpsc::channel();
        let mut app = App::new(
            crate::host::Home::at("/tmp/unused-dot-code-home"),
            crate::host::Config::default(),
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
            crate::host::Home::at("/tmp/unused-dot-code-home"),
            crate::host::Config::default(),
            Vec::new(),
            tx,
            std::path::PathBuf::from("/tmp"),
        );
        let mut turn = TurnView::new(0, false);
        turn.live_expanded = true;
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
            .view
            .click_regions
            .iter()
            .filter(|r| matches!(r.action, ClickAction::ToggleReasoning { .. }))
            .collect();
        assert_eq!(
            reasoning.len(),
            3,
            "all reasoning lines must be clickable, got regions: {:?}",
            app.view.click_regions
        );
    }

    #[test]
    fn queued_preview_shows_message_text_and_edit_hint() {
        let mut app = test_app();
        app.followups.push(crate::tui::state::QueuedMessage {
            id: 1,
            text: "queued follow-up body".into(),
            images: Vec::new(),
        });
        let rows = render_rows(&mut app, 80, 24);
        let screen = rows
            .iter()
            .map(|(row, _)| row.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            screen.contains("Messages to be submitted after next tool call"),
            "{screen}"
        );
        assert!(screen.contains("↳ queued follow-up body"), "{screen}");
        assert!(
            screen.contains("Shift+← / Alt+↑ edit last queued message"),
            "{screen}"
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

    #[test]
    fn jobs_strip_renders_running_rows_and_click_regions() {
        use crate::core::code_mode::jobs::JobView;
        use crate::protocol::JobLifetime;

        let view = |id: u64, elapsed_s: u64| JobView {
            id,
            command: format!("cmd {id}"),
            state: "running",
            lifetime: JobLifetime::Session,
            exit_code: None,
            pid: 100 + id as u32,
            elapsed_s,
            finished_at_ms: None,
            output_path: std::path::PathBuf::from(format!("/tmp/j{id:04}.out")),
        };
        let mut app = test_app();
        app.controller
            .set_jobs_running_for_test(vec![view(4, 32), view(5, 12)]);
        let rows = render_rows(&mut app, 100, 30);
        let screen = rows
            .iter()
            .map(|(row, _)| row.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(screen.contains("j0004"), "{screen}");
        assert!(screen.contains("session"), "{screen}");
        assert!(screen.contains("32s"), "{screen}");
        assert!(screen.contains("j0005"), "{screen}");
        assert!(screen.contains("/jobs"), "{screen}");
        assert!(
            app.view
                .click_regions
                .iter()
                .any(|region| matches!(region.action, ClickAction::OpenJobsOverlay(Some(4))))
        );
        assert!(
            app.view
                .click_regions
                .iter()
                .any(|region| matches!(region.action, ClickAction::OpenJobsOverlay(Some(5))))
        );
    }

    #[test]
    fn jobs_strip_narrow_short_and_toast_behavior() {
        use crate::core::code_mode::jobs::JobView;
        use crate::protocol::JobLifetime;
        use crate::tui::state::JobToast;

        let running = |id: u64, elapsed_s: u64| JobView {
            id,
            command: format!("cmd {id}"),
            state: "running",
            lifetime: JobLifetime::Turn,
            exit_code: None,
            pid: 100 + id as u32,
            elapsed_s,
            finished_at_ms: None,
            output_path: std::path::PathBuf::from(format!("/tmp/j{id:04}.out")),
        };
        // Narrow: one compact summary row.
        let mut app = test_app();
        app.controller
            .set_jobs_running_for_test(vec![running(1, 3), running(2, 4), running(3, 5)]);
        let rows = render_rows(&mut app, 60, 30);
        let screen = rows
            .iter()
            .map(|(row, _)| row.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(screen.contains("3 running"), "{screen}");
        assert!(screen.contains("j0001"), "{screen}");
        assert!(screen.contains("+2"), "{screen}");
        assert!(screen.contains("/jobs"), "{screen}");
        assert!(!screen.contains("j0003"), "{screen}");

        // Short terminal: max one strip row, first job inline.
        let mut app = test_app();
        app.controller
            .set_jobs_running_for_test(vec![running(1, 3), running(2, 4)]);
        let rows = render_rows(&mut app, 100, 14);
        let screen = rows
            .iter()
            .map(|(row, _)| row.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(screen.contains("2 running"), "{screen}");
        assert!(screen.contains("j0001"), "{screen}");
        assert!(!screen.contains("j0002"), "{screen}");

        // Toast row appears for a recently finished job.
        let mut app = test_app();
        app.jobs_toasts = vec![JobToast {
            job: JobView {
                id: 5,
                command: "echo hi".into(),
                state: "exited",
                lifetime: JobLifetime::Session,
                exit_code: Some(0),
                pid: 105,
                elapsed_s: 15,
                finished_at_ms: None,
                output_path: std::path::PathBuf::from("/tmp/j0005.out"),
            },
            at: std::time::Instant::now(),
        }];
        let rows = render_rows(&mut app, 100, 30);
        let screen = rows
            .iter()
            .map(|(row, _)| row.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(screen.contains("j0005"), "{screen}");
        assert!(screen.contains("exited(0)"), "{screen}");

        // No jobs: the strip stays empty and adds no click regions.
        let mut app = test_app();
        let _ = render_rows(&mut app, 100, 30);
        assert!(
            !app.view
                .click_regions
                .iter()
                .any(|region| matches!(region.action, ClickAction::OpenJobsOverlay(_)))
        );
    }

    #[test]
    fn overlay_detail_shows_scrollbar_when_tail_overflows() {
        use crate::tui::state::{ListOverlay, OverlayItem, OverlayKind};

        let make_overlay = |lines: usize| {
            let detail = (1..=lines)
                .map(|line| format!("output line {line}"))
                .collect::<Vec<_>>()
                .join("\n");
            ListOverlay::new(
                OverlayKind::Jobs,
                vec![OverlayItem {
                    section: "Running",
                    label: "j0001 · cmd".into(),
                    detail,
                    badge: "● running".into(),
                    summary: String::new(),
                    timestamp_ms: None,
                    peer_online: None,
                }],
            )
        };
        // Long tail: scrollbar track/thumb visible.
        let mut app = test_app();
        app.jobs_overlay = Some(make_overlay(60));
        let rows = render_rows(&mut app, 100, 24);
        let screen = rows
            .iter()
            .map(|(row, _)| row.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            screen.contains('▐') || screen.contains('│'),
            "long detail should show a scrollbar: {screen}"
        );
        // Overshooting the scroll position is clamped in place so scrolling
        // back up responds immediately.
        app.jobs_overlay.as_mut().unwrap().detail_scroll = 10_000;
        let _ = render_rows(&mut app, 100, 24);
        let clamped = app.jobs_overlay.as_ref().unwrap().detail_scroll;
        assert!(clamped > 0 && clamped < 10_000, "clamped={clamped}");

        // Short detail: no scrollbar characters.
        let mut app = test_app();
        app.jobs_overlay = Some(make_overlay(2));
        let rows = render_rows(&mut app, 100, 24);
        let screen = rows
            .iter()
            .map(|(row, _)| row.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            !screen.contains('▐'),
            "short detail must not show a scrollbar"
        );
    }

    #[test]
    fn jobs_overlay_renders_sections_labels_and_detail() {
        use crate::tui::state::{ListOverlay, OverlayItem, OverlayKind};

        let items = vec![
            OverlayItem {
                section: "Running",
                label: "j0002 · sleep 30".into(),
                detail: "command: sleep 30\ntail:\nworking".into(),
                badge: "● running".into(),
                summary: "session · running · 3s · pid 42".into(),
                timestamp_ms: None,
                peer_online: None,
            },
            OverlayItem {
                section: "Finished",
                label: "j0001 · echo hi".into(),
                detail: "tail:\nhi".into(),
                badge: "✓ exited(0)".into(),
                summary: String::new(),
                timestamp_ms: None,
                peer_online: None,
            },
        ];
        let mut app = test_app();
        app.jobs_overlay = Some(ListOverlay::new(OverlayKind::Jobs, items));
        let rows = render_rows(&mut app, 100, 24);
        let screen = rows
            .iter()
            .map(|(row, _)| row.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(screen.contains("Managed jobs"), "{screen}");
        assert!(screen.contains("Running"), "{screen}");
        assert!(screen.contains("Finished"), "{screen}");
        assert!(screen.contains("j0002"), "{screen}");
        assert!(screen.contains("working"), "{screen}");
    }
}

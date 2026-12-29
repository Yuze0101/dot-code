//! Render helpers.

use super::*;
use std::time::Instant;

pub(super) fn push_slab_line(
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

pub(super) fn render_user_message(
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

pub(super) fn render_peer_message(
    lines: &mut Vec<Line<'static>>,
    from: &str,
    text: &str,
    width: usize,
) -> Option<usize> {
    // Same slab, text and prefix styles as a normal user message; the peer
    // sender gets a `⇄ peer · from` header row above the text.
    let bg = Style::default().bg(SLAB_BG);
    let text_style = Style::default().bg(SLAB_BG);
    let prefix_style = accent_style().bg(SLAB_BG);
    let header_style = accent_style().bg(SLAB_BG);
    let hpad = 2usize.min(width.saturating_sub(3));
    let prefix_width = 2usize;
    let wrap_width = width.saturating_sub(hpad * 2 + prefix_width).max(1);
    let blank = || Line::from(Span::styled(" ".repeat(width), bg));
    lines.push(blank());
    if !from.trim().is_empty() {
        push_slab_line(
            lines,
            width,
            hpad,
            bg,
            vec![
                Span::styled("⇄ ".to_string(), header_style),
                Span::styled(format!("peer · {from}"), header_style),
            ],
        );
    }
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
    lines.push(blank());
    None
}

pub(super) fn indent_lines(lines: &mut [Line<'static>], spaces: usize) {
    if spaces == 0 {
        return;
    }
    for line in lines {
        line.spans
            .insert(0, Span::styled(" ".repeat(spaces), Style::default()));
    }
}

/// True when `text` can use the fixed-column ASCII wrap fast path.
fn ascii_plain(text: &str) -> bool {
    text.bytes()
        .all(|byte| byte < 0x80 && byte != b'\t' && byte != b'\r')
}

/// Count non-blank wrapped lines and collect the last `keep` of them without
/// allocating every wrapped line. Streaming reasoning is re-rendered on each
/// frame, and only its tail is ever displayed while collapsed.
fn wrap_tail_and_count(text: &str, width: usize, keep: usize) -> (usize, Vec<String>) {
    let width = width.max(1);
    let mut total = 0usize;
    let mut rev_tail: Vec<String> = Vec::new();
    for raw in text.split('\n').rev() {
        if raw.is_empty() {
            continue;
        }
        if ascii_plain(raw) {
            // Fixed-column chunks; count non-blank ones and retain only the
            // last `keep` lines overall.
            let mut kept: Vec<&[u8]> = Vec::new();
            for chunk in raw.as_bytes().chunks(width) {
                if chunk.iter().all(|byte| *byte == b' ') {
                    continue;
                }
                total += 1;
                if rev_tail.len() + kept.len() < keep {
                    kept.push(chunk);
                }
            }
            for chunk in kept.into_iter().rev() {
                if rev_tail.len() >= keep {
                    break;
                }
                rev_tail.push(String::from_utf8_lossy(chunk).into_owned());
            }
            continue;
        }
        let wrapped: Vec<String> = wrap_text(raw, width)
            .into_iter()
            .filter(|line| !line.trim().is_empty())
            .collect();
        total += wrapped.len();
        for line in wrapped.into_iter().rev() {
            if rev_tail.len() >= keep {
                break;
            }
            rev_tail.push(line);
        }
    }
    rev_tail.reverse();
    (total, rev_tail)
}

/// Collect only the last `keep` non-blank wrapped lines of `text`, scanning
/// from the end and stopping as soon as they are found. Used by the compact
/// running preview, which needs no total line count and must stay cheap while
/// streamed thinking grows.
fn wrap_tail_only(text: &str, width: usize, keep: usize) -> Vec<String> {
    let width = width.max(1);
    let mut rev_tail: Vec<String> = Vec::new();
    for raw in text.split('\n').rev() {
        if rev_tail.len() >= keep {
            break;
        }
        if raw.is_empty() {
            continue;
        }
        if ascii_plain(raw) {
            let mut kept: Vec<&[u8]> = Vec::new();
            for chunk in raw.as_bytes().rchunks(width) {
                if chunk.iter().all(|byte| *byte == b' ') {
                    continue;
                }
                kept.push(chunk);
                if rev_tail.len() + kept.len() >= keep {
                    break;
                }
            }
            for chunk in kept.into_iter() {
                if rev_tail.len() >= keep {
                    break;
                }
                rev_tail.push(String::from_utf8_lossy(chunk).into_owned());
            }
            continue;
        }
        let wrapped: Vec<String> = wrap_text(raw, width)
            .into_iter()
            .filter(|line| !line.trim().is_empty())
            .collect();
        for line in wrapped.into_iter().rev() {
            if rev_tail.len() >= keep {
                break;
            }
            rev_tail.push(line);
        }
    }
    rev_tail.reverse();
    rev_tail
}

/// Render thinking text. Collapsed shows at most two wrapped display lines
/// followed by a "+N lines" row; expanded adds a collapse row. Returns the
/// inclusive local line range of the block so any line toggles it on click.
pub(super) fn render_reasoning(
    lines: &mut Vec<Line<'static>>,
    text: &str,
    expanded: bool,
    width: usize,
) -> Option<(usize, usize)> {
    let block_start = lines.len();
    let style = thinking_style();
    let inner = width.saturating_sub(2).max(8);
    if expanded {
        let wrapped: Vec<String> = wrap_text(text.trim(), inner)
            .into_iter()
            .filter(|line| !line.trim().is_empty())
            .collect();
        let total = wrapped.len();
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
    let (total, wrapped) = wrap_tail_and_count(text.trim(), inner, 2);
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
    for (offset, line) in wrapped.iter().enumerate() {
        let prefix = if offset == 0 { "∴ " } else { "  " };
        lines.push(Line::from(vec![
            Span::styled(prefix.to_string(), style),
            Span::styled(line.clone(), style),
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
pub(super) fn render_item(
    item: &Item,
    width: usize,
    spinner: &str,
    lines: &mut Vec<Line<'static>>,
    cell_headers: &mut Vec<(ClickAction, usize)>,
) {
    render_item_at(item, None, width, spinner, lines, cell_headers);
}

pub(super) fn turn_clock(started_at_ms: i64) -> Option<String> {
    if started_at_ms <= 0 {
        return None;
    }
    Local
        .timestamp_millis_opt(started_at_ms)
        .single()
        .map(|time| time.format("%H:%M").to_string())
}

pub(super) fn render_turn_final(lines: &mut Vec<Line<'static>>, text: &str, width: usize) {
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

pub(super) fn render_work_narration(lines: &mut Vec<Line<'static>>, text: &str, width: usize) {
    lines.extend(render_markdown(
        text.trim(),
        width,
        "• ",
        "  ",
        dim_style(),
        Style::default(),
    ));
}

pub(super) fn full_bg_line(parts: Vec<(String, Style)>, width: usize, bg: Color) -> Line<'static> {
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

pub(super) fn parse_hunk_start(token: &str) -> Option<u64> {
    token
        .trim_start_matches(['-', '+'])
        .split(',')
        .next()?
        .parse::<u64>()
        .ok()
}

pub(super) fn parse_hunk_header(line: &str) -> Option<(u64, u64)> {
    let mut parts = line.split_whitespace();
    if parts.next()? != "@@" {
        return None;
    }
    let old = parts.next()?;
    let new = parts.next()?;
    Some((parse_hunk_start(old)?, parse_hunk_start(new)?))
}

pub(super) const DIFF_PREVIEW_LINES: usize = 16;

pub(super) fn render_diff_block(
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

pub(super) fn merge_activity_edits(cells: &[CellView]) -> Vec<FileEdit> {
    let edits: Vec<FileEdit> = cells
        .iter()
        .flat_map(|cell| cell.edits.iter().cloned())
        .collect();
    merge_file_edits(edits.iter())
}

pub(super) fn render_activity(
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
                parts.push((format!("+{added}"), success_style()));
                parts.push((" ".to_string(), dim));
                parts.push((format!("-{removed}"), error_style()));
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

const RUNNING_PREVIEW_LINES: usize = 5;

/// Pulsing circular lamp for the compact live view. The shared spinner phase
/// drives a smooth cyan breath so the block stays animated while work runs.
fn breathing_lamp_style(spinner: &str) -> Style {
    let index = SPINNER
        .iter()
        .position(|glyph| *glyph == spinner)
        .unwrap_or(0);
    let phase = index as f32 / SPINNER.len() as f32 * std::f32::consts::TAU;
    let pulse = (phase.sin() + 1.0) / 2.0;
    let blend = |low: f32, high: f32| (low + (high - low) * pulse).round().clamp(0.0, 255.0) as u8;
    let style = Style::default().fg(Color::Rgb(
        blend(30.0, 120.0),
        blend(110.0, 230.0),
        blend(125.0, 245.0),
    ));
    if pulse >= 0.75 {
        style.add_modifier(Modifier::BOLD)
    } else {
        style
    }
}

fn plural(count: usize, singular: &str, plural: &str) -> String {
    format!("{count} {}", if count == 1 { singular } else { plural })
}

fn cell_description(cell: &CellView) -> Option<String> {
    let description = cell.description.trim();
    (!description.is_empty()).then(|| description.to_string())
}

fn latest_instruction_cell(turn: &TurnView) -> Option<&CellView> {
    turn.work.iter().rev().find_map(|work| match work {
        WorkItem::Activity(activity) if activity.kind != ActivityKind::Notebook => {
            activity.cells.last()
        }
        _ => None,
    })
}

fn turn_edit_stats(turn: &TurnView) -> (usize, usize, usize) {
    // Borrowed, allocation-free equivalent of merging edits: merged totals
    // sum per-edit added/removed, and merged paths are the unique edit/editing
    // paths. Avoids cloning every diff on each streaming frame.
    let mut paths: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let mut added = 0usize;
    let mut removed = 0usize;
    for work in &turn.work {
        if let WorkItem::Activity(activity) = work {
            for cell in &activity.cells {
                for path in &cell.editing {
                    paths.insert(path.as_str());
                }
                for edit in &cell.edits {
                    paths.insert(edit.path.as_str());
                    if edit.added == 0 && edit.removed == 0 && edit.diff.trim().is_empty() {
                        continue;
                    }
                    added += edit.added;
                    removed += edit.removed;
                }
            }
        }
    }
    (paths.len(), added, removed)
}

fn is_search_cell(cell: &CellView) -> bool {
    let code = cell.code.to_ascii_lowercase();
    cell.tool == "bash" && (code.contains("rg ") || code.contains("grep "))
}

fn is_read_cell(cell: &CellView) -> bool {
    if cell.action == "inspect" {
        return true;
    }
    let code = cell.code.to_ascii_lowercase();
    cell.tool == "bash"
        && ["sed -n", "cat ", "head ", "tail ", "ls "]
            .iter()
            .any(|needle| code.contains(needle))
}

/// Background-free work counters retained from the earlier summary line.
fn running_work_counters(turn: &TurnView) -> Vec<String> {
    let mut searches = 0usize;
    let mut reads = 0usize;
    let mut tools = 0usize;
    let mut shells = 0usize;
    for work in &turn.work {
        let WorkItem::Activity(activity) = work else {
            continue;
        };
        for cell in &activity.cells {
            if !cell.editing.is_empty() || !cell.edits.is_empty() {
                continue;
            }
            if is_search_cell(cell) {
                searches += 1;
            } else if is_read_cell(cell) {
                reads += 1;
            } else if cell.tool == "bash" {
                shells += 1;
            } else {
                tools += 1;
            }
        }
    }
    let mut counters = Vec::new();
    if searches > 0 {
        counters.push(format!(
            "searching for {}",
            plural(searches, "pattern", "patterns")
        ));
    }
    if reads > 0 {
        counters.push(format!("reading {}", plural(reads, "file", "files")));
    }
    if tools > 0 {
        counters.push(format!("calling {}", plural(tools, "tool", "tools")));
    }
    if shells > 0 {
        counters.push(format!(
            "running {}",
            plural(shells, "shell command", "shell commands")
        ));
    }
    counters
}

/// Task description for the compact header: the running instruction's
/// description, otherwise the latest cell description, then narration. The
/// streaming/final model body is deliberately rendered below the compact block
/// instead of being mixed into this line.
fn running_task_description(turn: &TurnView) -> Option<String> {
    if let Some(cell) = latest_instruction_cell(turn)
        && cell.running
        && let Some(description) = cell_description(cell)
    {
        return Some(description);
    }
    if let Some(cell) = latest_instruction_cell(turn)
        && let Some(description) = cell_description(cell)
    {
        return Some(description);
    }
    for work in turn.work.iter().rev() {
        if let WorkItem::Narration(text) = work
            && let Some(line) = text.lines().rev().find(|line| !line.trim().is_empty())
        {
            return Some(line.trim().to_string());
        }
    }
    None
}

/// Only the latest execution instruction is previewed below the header:
/// commands are wrapped to at most five dim rows; edits keep the regular
/// diff colors. Declared editing paths without any diff yet fall back to the
/// command/description preview instead of showing an all-zero edit row.
fn running_instruction_lines(turn: &TurnView, width: usize) -> Vec<Line<'static>> {
    let Some(cell) = latest_instruction_cell(turn) else {
        return Vec::new();
    };
    let mut raw: Vec<Line<'static>> = Vec::new();
    if !cell.edits.is_empty() {
        let merged = merge_file_edits(cell.edits.iter());
        if let Some(edit) = merged.first() {
            let mut ignored_headers = Vec::new();
            render_diff_block(
                &mut raw,
                edit,
                width,
                false,
                &cell.call_id,
                &mut ignored_headers,
            );
        } else {
            let mut paths = std::collections::BTreeSet::new();
            paths.extend(cell.editing.iter().cloned());
            let (added, removed) = edit_totals(&cell.edits);
            if added > 0 || removed > 0 {
                raw.push(Line::from(vec![
                    Span::styled("  └ editing ".to_string(), dim_style()),
                    Span::styled(
                        format!("{} ", plural(paths.len().max(1), "file", "files")),
                        dim_style(),
                    ),
                    Span::styled(format!("+{added}"), success_style()),
                    Span::styled(" ".to_string(), Style::default()),
                    Span::styled(format!("-{removed}"), error_style()),
                ]));
            }
        }
    }
    if raw.is_empty() {
        if !cell.code.trim().is_empty() {
            let mut first = true;
            let wrap_width = width.saturating_sub(8).max(8);
            for source_line in cell.code.trim().lines() {
                if source_line.trim().is_empty() {
                    continue;
                }
                for piece in wrap_text(source_line, wrap_width) {
                    let prefix = if first { "  └ $ " } else { "      " };
                    first = false;
                    raw.push(Line::from(vec![
                        Span::styled(prefix.to_string(), dim_style()),
                        Span::styled(piece, dim_style()),
                    ]));
                }
            }
        } else if let Some(description) = cell_description(cell) {
            let mut first = true;
            for piece in wrap_text(&description, width.saturating_sub(6).max(8)) {
                let prefix = if first { "  └ " } else { "    " };
                first = false;
                raw.push(Line::from(vec![
                    Span::styled(prefix.to_string(), dim_style()),
                    Span::styled(piece, dim_style()),
                ]));
            }
        }
    }
    raw.into_iter().take(RUNNING_PREVIEW_LINES).collect()
}

/// Collapsed running preview of the latest thinking text: the last two
/// wrapped lines, styled exactly like the expanded reasoning block, with no
/// "+N lines" row so it stays two rows while streaming.
fn running_thinking_lines(turn: &TurnView, width: usize) -> Vec<Line<'static>> {
    let Some(text) = turn.work.iter().rev().find_map(|work| match work {
        WorkItem::Reasoning { text, .. } if !text.trim().is_empty() => Some(text.as_str()),
        _ => None,
    }) else {
        return Vec::new();
    };
    let style = thinking_style();
    let wrapped = wrap_tail_only(text.trim(), width.saturating_sub(2).max(8), 2);
    wrapped
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let prefix = if index == 0 { "∴ " } else { "  " };
            Line::from(vec![
                Span::styled(prefix.to_string(), style),
                Span::styled(line.clone(), style),
            ])
        })
        .collect()
}

fn render_running_compact(
    lines: &mut Vec<Line<'static>>,
    item_index: Option<usize>,
    turn: &TurnView,
    width: usize,
    spinner: &str,
    cell_headers: &mut Vec<(ClickAction, usize)>,
) {
    let start = lines.len();
    let elapsed_ms = if turn.started_at_ms > 0 {
        crate::peering::now_ms().saturating_sub(turn.started_at_ms as u64)
    } else {
        0
    };
    let working = format!("Working for {}", format_duration(elapsed_ms));
    let (files, added, removed) = turn_edit_stats(turn);
    let description = running_task_description(turn);
    let counters = running_work_counters(turn);
    let prefix = "● ";
    let separator = " · ";
    let sep_width = UnicodeWidthStr::width(separator);
    let changes_label = if files > 0 {
        format!("editing {}", plural(files, "file", "files"))
    } else {
        String::new()
    };
    let has_diff_stats = added > 0 || removed > 0;
    let plus = format!("+{added}");
    let minus = format!("-{removed}");
    let changes_width = if files > 0 {
        sep_width
            + UnicodeWidthStr::width(changes_label.as_str())
            + if has_diff_stats {
                1 + UnicodeWidthStr::width(plus.as_str())
                    + 1
                    + UnicodeWidthStr::width(minus.as_str())
            } else {
                0
            }
    } else {
        0
    };
    let fixed_without_desc =
        UnicodeWidthStr::width(prefix) + UnicodeWidthStr::width(working.as_str()) + changes_width;
    let mut spans: Vec<(String, Style)> = vec![
        (prefix.to_string(), breathing_lamp_style(spinner)),
        (working, Style::default().add_modifier(Modifier::BOLD)),
    ];
    if let Some(description) = description {
        let available = width.saturating_sub(fixed_without_desc + sep_width);
        if available >= 6 {
            spans.push((separator.to_string(), dim_style()));
            spans.push((truncate_display(&description, available), Style::default()));
        }
    }
    if files > 0 {
        spans.push((separator.to_string(), dim_style()));
        spans.push((changes_label, dim_style()));
        if has_diff_stats {
            spans.push((" ".to_string(), dim_style()));
            spans.push((plus, success_style()));
            spans.push((" ".to_string(), Style::default()));
            spans.push((minus, error_style()));
        }
    }
    let has_counters = !counters.is_empty();
    for counter in counters {
        spans.push((", ".to_string(), dim_style()));
        spans.push((counter, dim_style()));
    }
    if has_counters {
        spans.push(("…".to_string(), dim_style()));
    }
    lines.push(Line::from(fit_spans(spans, width)));
    lines.extend(running_instruction_lines(turn, width));
    lines.extend(running_thinking_lines(turn, width));
    if let Some(index) = item_index {
        for local in 0..lines.len().saturating_sub(start) {
            cell_headers.push((ClickAction::ToggleTurn(index), start + local));
        }
    }
}

pub(super) fn render_turn(
    lines: &mut Vec<Line<'static>>,
    item_index: Option<usize>,
    turn: &TurnView,
    width: usize,
    spinner: &str,
    cell_headers: &mut Vec<(ClickAction, usize)>,
) {
    if turn.running && !turn.live_expanded {
        render_running_compact(lines, item_index, turn, width, spinner, cell_headers);
        return;
    }
    let header_shown = !turn.running && (turn.calls > 0 || turn.show_worked_header);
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
                format!(
                    " · {count} file{} changed",
                    if count == 1 { "" } else { "s" }
                ),
                dim,
            ));
            if turn.lines_added > 0 || turn.lines_removed > 0 {
                parts.push((" ".to_string(), dim));
                parts.push((format!("+{}", turn.lines_added), success_style()));
                parts.push((" ".to_string(), dim));
                parts.push((format!("-{}", turn.lines_removed), error_style()));
            }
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
    if turn.running && turn.live_expanded {
        if let Some(index) = item_index {
            cell_headers.push((ClickAction::ToggleTurn(index), lines.len()));
        }
        lines.push(Line::from(Span::styled("  − collapse", dim_style())));
    }
}

pub(super) fn render_item_at(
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
        Item::PeerMessage { from, text } => {
            return render_peer_message(lines, from, text, width);
        }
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

pub(super) fn push_text_lines(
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

pub(super) const TRANSCRIPT_IMAGE_ROWS: usize = 10;

pub(super) const TRANSCRIPT_IMAGE_GAP: u16 = 2;

pub(super) fn draw_transcript_overlays(frame: &mut Frame, area: Rect, app: &mut App) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let bottom = Rect::new(area.x, area.y + area.height - 1, area.width, 1);
    if !app.view.auto_scroll {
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
        app.view.click_regions.push(ClickRegion {
            rect,
            action: ClickAction::FollowBottom,
        });
    }
}

fn normalized_last_line(text: &str) -> Option<String> {
    let line = text.lines().rev().find(|line| !line.trim().is_empty())?;
    let normalized = line.split_whitespace().collect::<Vec<_>>().join(" ");
    (!normalized.is_empty()).then_some(normalized)
}

/// Latest model body text for the collapsed running mode: pending streaming
/// text first, then the latest narration emitted before the current tool.
fn collapsed_running_body_line(app: &App) -> Option<String> {
    let turn = app.items.iter().rev().find_map(|item| match item {
        Item::Turn(turn) if turn.running && !turn.live_expanded => Some(turn),
        _ => None,
    })?;
    if let Some(line) = normalized_last_line(&turn.pending_text) {
        return Some(line);
    }
    for work in turn.work.iter().rev() {
        if let WorkItem::Narration(text) = work
            && let Some(line) = normalized_last_line(text)
        {
            return Some(line);
        }
    }
    None
}

/// Running/thinking status row shown in its own band between the transcript
/// and the jobs strip (no background, separated from the chat body).
pub(super) fn draw_thinking_line(frame: &mut Frame, area: Rect, app: &mut App) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let Some(started) = app.controller.turn_started() else {
        return;
    };
    let secs = started.elapsed().as_secs();
    let tokens = app.live_output_tokens();
    let token_rate = app.token_rate.tokens_per_sec(Instant::now());
    let verb = running_verb(app, secs);
    let symbol = running_symbol(app.tick / 2);
    let budget = area.width as usize;
    if budget < 8 {
        return;
    }
    let symbol_text = format!(" {symbol} ");
    let prefix_width =
        UnicodeWidthStr::width(symbol_text.as_str()) + UnicodeWidthStr::width(verb.as_str());
    let body = collapsed_running_body_line(app);
    let long_tail = format!(
        " · ↓ {} tokens · {:.1} tok/s",
        format_tokens(tokens),
        token_rate
    );
    let short_tail = format!(" · {:.1} tok/s", token_rate);
    let sep = " · ";
    let sep_width = UnicodeWidthStr::width(sep);
    let long_tail_width = UnicodeWidthStr::width(long_tail.as_str());
    let tail = if body.is_some() {
        if prefix_width + sep_width + 4 + long_tail_width <= budget {
            long_tail
        } else if prefix_width + long_tail_width <= budget {
            long_tail
        } else {
            short_tail
        }
    } else if prefix_width + long_tail_width <= budget {
        long_tail
    } else {
        short_tail
    };
    let tail_width = UnicodeWidthStr::width(tail.as_str());
    let mut used = prefix_width + tail_width;
    let mut parts: Vec<(String, Style)> = vec![(symbol_text, accent_style())];
    parts.extend(
        shimmer_line(&verb, app.tick)
            .into_iter()
            .map(|span| (span.content.into_owned(), span.style)),
    );
    if let Some(body) = body {
        let remaining = budget.saturating_sub(prefix_width + sep_width + tail_width);
        if remaining >= 4 {
            let shown = truncate_display(&body, remaining);
            used += sep_width + UnicodeWidthStr::width(shown.as_str());
            parts.push((sep.to_string(), dim_style()));
            parts.push((shown, Style::default()));
        }
    }
    parts.push((tail, dim_style()));
    let width = used.min(budget).max(1) as u16;
    frame.render_widget(
        Paragraph::new(Line::from(fit_spans(parts, width as usize))),
        Rect::new(area.x, area.y, width, 1),
    );
}
pub(super) fn item_has_running_work(item: &Item) -> bool {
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

pub(super) fn scale_cell_widths(mut widths: Vec<u16>, available: u16) -> Vec<u16> {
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

pub(super) struct TranscriptImageDraw {
    key: u64,
    summary: ImageSummary,
    x: u16,
    width: u16,
}

pub(super) fn render_transcript_images(
    frame: &mut Frame,
    area: Rect,
    app: &mut App,
    blocks: &[(usize, Vec<ImageSummary>)],
    visible_start: usize,
    _visible_end: usize,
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

pub(super) fn draw_transcript(frame: &mut Frame, area: Rect, app: &mut App) {
    let width = area.width as usize;
    let spinner = SPINNER[(app.tick as usize / 2) % SPINNER.len()];
    let items_version = app.items.generation();
    let running = app.items.iter().any(item_has_running_work);
    let cache_spinner = app.view.cache.spinner;
    let reuse_all = app.view.cache.width == width
        && app.view.cache.items_version == items_version
        && app.view.cache.entries.len() == app.items.len()
        && app.view.cache.stamps == app.items.stamps()
        && (!running || cache_spinner == spinner);

    let mut old_entries = std::mem::take(&mut app.view.cache.entries);
    let mut old_stamps = std::mem::take(&mut app.view.cache.stamps);
    if app.view.cache.width != width {
        old_entries.clear();
        old_stamps.clear();
        app.view.cache.width = width;
    }
    let entries: Vec<CachedRender> = if reuse_all {
        old_entries
    } else {
        let mut old_slots: Vec<Option<CachedRender>> = old_entries.into_iter().map(Some).collect();
        let mut entries: Vec<CachedRender> = Vec::with_capacity(app.items.len());
        for (index, item) in app.items.iter().enumerate() {
            // Per-item stamp: untouched items reuse their cached render without
            // recomputing a content hash. Running work also depends on the
            // spinner glyph, so re-render just those items when it changes.
            let stamp = app.items.stamp(index);
            let spinner_stale = item_has_running_work(item) && cache_spinner != spinner;
            let stamp_hit = !spinner_stale && old_stamps.get(index).copied() == Some(stamp);
            // Running items are re-rendered for every spinner phase and every
            // streamed delta, so content hashing them (large reasoning/answer
            // text) is wasted work: skip the hash and render directly.
            let streaming = item_has_running_work(item);
            let (reused, cached_key) = if stamp_hit {
                (old_slots.get_mut(index).and_then(|slot| slot.take()), None)
            } else if streaming {
                (None, None)
            } else {
                let key = item_key(item, spinner);
                let slot = old_slots
                    .get_mut(index)
                    .and_then(|slot| slot.take())
                    .filter(|entry| entry.key == key);
                (slot, Some(key))
            };
            let entry = match reused {
                Some(entry) => entry,
                None => {
                    let key = cached_key.unwrap_or(0);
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
                    if index > 0 && matches!(item, Item::User { .. } | Item::PeerMessage { .. }) {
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
        crate::tui::welcome::render_welcome(app, width, area.height as usize)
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
    app.view.max_scroll = max_scroll;
    if app.items.is_empty() {
        app.view.scroll = 0;
        app.view.unseen_lines = 0;
    } else if app.view.auto_scroll {
        app.view.scroll = max_scroll;
        app.view.unseen_lines = 0;
    } else {
        app.view.scroll = app.view.scroll.min(max_scroll);
        if content_lines > app.view.last_total_lines {
            app.view.unseen_lines += content_lines - app.view.last_total_lines;
        }
    }
    app.view.last_total_lines = content_lines;

    let mut jump_to = None;
    let items_empty = app.items.is_empty();
    if let Some(search) = app.search.as_mut() {
        if search.query.trim().is_empty() {
            search.matches.clear();
            search.selected = 0;
        } else {
            let needle = search.query.to_ascii_lowercase();
            search.matches.clear();
            let mut line_index = 0usize;
            if items_empty {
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
        app.view.auto_scroll = false;
        app.view.scroll = target.saturating_sub(height / 2).min(max_scroll);
    }

    let visible_start = app.view.scroll;
    let visible_end = (app.view.scroll + height).min(content_lines);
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
                    app.view.click_regions.push(ClickRegion {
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
    app.view.cache.entries = entries;
    app.view.cache.items_version = items_version;
    app.view.cache.stamps = app.items.stamps().to_vec();
    app.view.cache.spinner = spinner;
}

pub(super) fn push_action_row(
    lines: &mut Vec<Line<'static>>,
    text: String,
    action: ClickAction,
    cell_headers: &mut Vec<(ClickAction, usize)>,
) {
    cell_headers.push((action, lines.len()));
    lines.push(Line::from(Span::styled(text, dim_style())));
}

pub(super) fn render_cell_header(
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
                meta_parts.push((format!("+{added}"), success_style()));
                meta_parts.push((" ".to_string(), dim));
                meta_parts.push((format!("-{removed}"), error_style()));
            }
        } else if !subtle && cell.action != "inspect" && widgets::is_diff_output(&cell.output) {
            let (added, removed) = widgets::diff_stats(&cell.output);
            if added > 0 || removed > 0 {
                push_sep(&mut meta_parts);
                meta_parts.push((format!("+{added}"), success_style()));
                meta_parts.push((" ".to_string(), dim));
                meta_parts.push((format!("-{removed}"), error_style()));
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

pub(super) fn draw_cell_body(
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

pub(super) fn draw_cell(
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

//! Render helpers.

use super::*;
use crate::tui::state::ComposerImage;
use std::time::{Duration, Instant};

pub(super) struct ComposerGlyph {
    text: String,
    token: bool,
    cursor_before: usize,
    width: usize,
}

pub(super) struct ComposerLayoutLine {
    glyphs: Vec<ComposerGlyph>,
    start_cursor: usize,
    end_cursor: usize,
}

pub(super) fn composer_hpad(width: u16) -> usize {
    2usize.min(width.saturating_sub(3) as usize)
}

pub(super) fn composer_wrap_width(width: u16) -> usize {
    let hpad = composer_hpad(width);
    (width as usize).saturating_sub(hpad * 2 + 2).max(4)
}

pub(super) fn composer_file_ordinals(
    pieces: &[ComposerPiece],
) -> std::collections::HashMap<u64, usize> {
    let mut ordinals = std::collections::HashMap::new();
    let mut order = 0usize;
    for piece in pieces {
        if let ComposerPiece::File(id) = piece {
            order += 1;
            ordinals.insert(*id, order);
        }
    }
    ordinals
}

pub(super) fn composer_text_block_ordinals(
    pieces: &[ComposerPiece],
) -> std::collections::HashMap<u64, usize> {
    let mut ordinals = std::collections::HashMap::new();
    let mut order = 0usize;
    for piece in pieces {
        if let ComposerPiece::TextBlock(id) = piece {
            order += 1;
            ordinals.insert(*id, order);
        }
    }
    ordinals
}

pub(super) fn text_block_label(ordinal: usize) -> String {
    format!("[Block{ordinal}]")
}

pub(super) fn composer_layout(composer: &Composer, wrap_width: usize) -> Vec<ComposerLayoutLine> {
    let pieces = &composer.pieces;
    let wrap_width = wrap_width.max(1);
    let text_ordinals = composer_text_block_ordinals(pieces);
    let file_ordinals = composer_file_ordinals(pieces);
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
                    token: false,
                    cursor_before: index,
                    width: ch_width,
                });
                width += ch_width;
            }
            ComposerPiece::Image(_) => {
                // Images live in the thumbnail strip above the input box; keep
                // a zero-width glyph so cursor/backspace positions stay intact.
                glyphs.push(ComposerGlyph {
                    text: String::new(),
                    token: true,
                    cursor_before: index,
                    width: 0,
                });
            }
            ComposerPiece::TextBlock(id) => {
                let ordinal = text_ordinals.get(&id).copied().unwrap_or(1);
                let label = if composer.text_blocks.iter().any(|block| block.id == *id) {
                    text_block_label(ordinal)
                } else {
                    format!("[Block{ordinal}]")
                };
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
                    token: true,
                    cursor_before: index,
                    width: label_width,
                });
                width += label_width;
            }
            ComposerPiece::File(id) => {
                let ordinal = file_ordinals.get(&id).copied().unwrap_or(1);
                let label = format!("[File{ordinal}]");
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
                    token: true,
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

pub(super) fn composer_line_boundaries(line: &ComposerLayoutLine) -> Vec<(usize, usize)> {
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

pub(super) fn composer_cursor_position(
    lines: &[ComposerLayoutLine],
    cursor: usize,
) -> (usize, usize) {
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

pub(super) fn composer_height_for(app: &App, width: u16, terminal_height: u16) -> u16 {
    let lines = composer_layout(&app.composer, composer_wrap_width(width))
        .len()
        .max(1);
    let pending = pending_input_height(app, width);
    let max_height = terminal_height
        .saturating_sub(3 + 3 + 1 + pending + 1 + 1)
        .max(3);
    ((lines + 2) as u16).clamp(3, max_height)
}

const QUEUE_PREVIEW_MESSAGE_LINES: usize = 3;
const QUEUE_PREVIEW_TOTAL_LINES: usize = 10;

fn wrap_preview_text(text: &str, width: usize) -> Vec<String> {
    let width = width.max(4);
    let mut out = Vec::new();
    for raw in text.lines() {
        let mut line = String::new();
        let mut line_width = 0usize;
        for ch in raw.chars() {
            if ch == '\r' {
                continue;
            }
            let w = ch.width().unwrap_or(0);
            if line_width + w > width && !line.is_empty() {
                out.push(std::mem::take(&mut line));
                line_width = 0;
            }
            line.push(ch);
            line_width += w;
        }
        out.push(line);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

pub(super) fn pending_input_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    if app.followups.is_empty() || width < 8 {
        return Vec::new();
    }
    let hpad = composer_hpad(width);
    let pad = " ".repeat(hpad);
    let content_width = (width as usize).saturating_sub(hpad * 2 + 4).max(4);
    let mut lines: Vec<Line<'static>> = Vec::new();
    lines.push(Line::from(vec![
        Span::styled(format!("{pad}• "), dim_style()),
        Span::styled(
            "Messages to be submitted after next tool call".to_string(),
            dim_style(),
        ),
        Span::styled(
            " (Alt+Enter or Ctrl+Enter to send immediately)".to_string(),
            dim_style().add_modifier(Modifier::ITALIC),
        ),
    ]));
    let mut rendered = 0usize;
    let mut truncated = false;
    for queued in &app.followups {
        let mut raw = queued.text.clone();
        if !queued.images.is_empty() {
            let marker = format!(
                "[{} image{}]",
                queued.images.len(),
                if queued.images.len() == 1 { "" } else { "s" }
            );
            raw = if raw.trim().is_empty() {
                marker
            } else {
                format!("{marker} {}", raw.trim())
            };
        }
        let wrapped = wrap_preview_text(raw.trim_end(), content_width);
        let visible = wrapped.len().min(QUEUE_PREVIEW_MESSAGE_LINES);
        for index in 0..visible {
            if rendered >= QUEUE_PREVIEW_TOTAL_LINES {
                truncated = true;
                break;
            }
            let prefix = if index == 0 { "  ↳ " } else { "    " };
            lines.push(Line::from(Span::styled(
                format!("{pad}{prefix}{}", wrapped[index]),
                dim_style(),
            )));
            rendered += 1;
        }
        if wrapped.len() > QUEUE_PREVIEW_MESSAGE_LINES && rendered < QUEUE_PREVIEW_TOTAL_LINES {
            lines.push(Line::from(Span::styled(format!("{pad}    …"), dim_style())));
            rendered += 1;
        }
        if truncated {
            break;
        }
    }
    if truncated {
        lines.push(Line::from(Span::styled(
            format!("{pad}    … more queued messages"),
            dim_style(),
        )));
    }
    lines.push(Line::from(vec![
        Span::styled(format!("{pad}    "), Style::default()),
        Span::styled(
            "Shift+← / Alt+↑".to_string(),
            Style::default().add_modifier(Modifier::BOLD),
        ),
        Span::styled(" edit last queued message".to_string(), dim_style()),
    ]));
    lines
}

pub(super) fn pending_input_height(app: &App, width: u16) -> u16 {
    pending_input_lines(app, width).len() as u16
}

pub(super) fn draw_pending_input(frame: &mut Frame, area: Rect, app: &App) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let lines = pending_input_lines(app, area.width);
    if lines.is_empty() {
        return;
    }
    frame.render_widget(Paragraph::new(Text::from(lines)), area);
}

pub(super) const COMPOSER_IMAGE_ROWS: u16 = 4;
const COMPOSER_IMAGE_GAP_X: u16 = 2;
const COMPOSER_IMAGE_GAP_Y: u16 = 1;

#[derive(Clone, Copy, Debug)]
pub(super) struct ComposerImageSlot {
    pub index: usize,
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

fn composer_image_width(image: &ComposerImage) -> u16 {
    let width = image.prepared.width.max(1) as f32;
    let height = image.prepared.height.max(1) as f32;
    let cells = (COMPOSER_IMAGE_ROWS as f32 * (width / height) * 2.0).round() as u16;
    cells.clamp(6, 16)
}

pub(super) fn composer_image_slots(images: &[ComposerImage], width: u16) -> Vec<ComposerImageSlot> {
    if images.is_empty() || width < 8 {
        return Vec::new();
    }
    let hpad = composer_hpad(width) as u16;
    let start_x = hpad + 2;
    let max_right = width.saturating_sub(hpad).max(start_x + 4);
    let usable = max_right.saturating_sub(start_x).max(4);
    let mut slots = Vec::with_capacity(images.len());
    let mut x = start_x;
    let mut y = 0u16;
    for (index, image) in images.iter().enumerate() {
        let slot_width = composer_image_width(image).min(usable);
        if x > start_x && x + slot_width > max_right {
            x = start_x;
            y += COMPOSER_IMAGE_ROWS + COMPOSER_IMAGE_GAP_Y;
        }
        slots.push(ComposerImageSlot {
            index,
            x,
            y,
            width: slot_width,
            height: COMPOSER_IMAGE_ROWS,
        });
        x += slot_width + COMPOSER_IMAGE_GAP_X;
    }
    slots
}

pub(super) fn composer_images_height(app: &App, width: u16) -> u16 {
    let slots = composer_image_slots(&app.composer.attachments, width);
    slots
        .iter()
        .map(|slot| slot.y + slot.height)
        .max()
        .map(|bottom| bottom + 1)
        .unwrap_or(0)
}

pub(super) fn draw_composer_images(frame: &mut Frame, area: Rect, app: &mut App) {
    if area.height == 0 || area.width == 0 || app.composer.attachments.is_empty() {
        return;
    }
    let slots = composer_image_slots(&app.composer.attachments, area.width);
    if slots.is_empty() {
        return;
    }
    let entries: Vec<(u64, ImageSummary, ComposerImageSlot)> = slots
        .into_iter()
        .filter_map(|slot| {
            let image = app.composer.attachments.get(slot.index)?;
            let summary = image.summary();
            let key = image_summary_key(&summary);
            Some((key, summary, slot))
        })
        .collect();
    if entries.is_empty() {
        return;
    }
    let mut temp = Buffer::empty(Rect::new(0, 0, area.width, area.height));
    let mut drew = false;
    for (key, summary, slot) in entries {
        if slot.y >= area.height || slot.x >= area.width {
            continue;
        }
        let width = slot.width.min(area.width - slot.x);
        let height = slot.height.min(area.height - slot.y);
        if width == 0 || height == 0 {
            continue;
        }
        let rect = Rect::new(slot.x, slot.y, width, height);
        if let Some(state) = app.image_protocol_for(key, &summary) {
            let widget = StatefulImage::<ratatui_image::protocol::StatefulProtocol>::default()
                .resize(Resize::Fit(Some(FilterType::Lanczos3)));
            StatefulWidget::render(widget, rect, &mut temp, state);
            drew = true;
        }
    }
    if drew {
        let frame_buffer = frame.buffer_mut();
        for y in 0..area.height {
            for x in 0..area.width {
                frame_buffer[(area.x + x, area.y + y)] = temp[(x, y)].clone();
            }
        }
    }
}

pub(super) fn draw_composer(frame: &mut Frame, area: Rect, app: &mut App) {
    app.view.composer_area = area;
    app.view.composer_hit_lines.clear();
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
    let cursor_line = composer_cursor_position(&layout, app.composer.cursor).0;
    let start = if layout.len() <= visible_rows {
        0
    } else {
        cursor_line
            .saturating_sub(visible_rows - 1)
            .min(layout.len() - visible_rows)
    };
    let placeholder = if app.controller.is_running() {
        if !app.followups.is_empty() {
            "queued · Alt+Enter steer now · Esc Esc / Ctrl+C interrupt"
        } else {
            "queue for next tool call… Alt+Enter steer · Esc Esc interrupt"
        }
    } else {
        "Ask dot-code to do anything"
    };
    let x_origin = area.x + (hpad + 2) as u16;
    let mut lines: Vec<Line<'static>> = Vec::new();
    if app.composer.pieces.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled(" ".repeat(hpad), Style::default()),
            Span::styled("❯ ", accent_style()),
            Span::styled(placeholder.to_string(), dim_style()),
        ]));
        let y = area.y + 1;
        app.view.composer_hit_lines.push(ComposerHitLine {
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
                let style = if glyph.token {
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
            app.view
                .composer_hit_lines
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
    if app.composer.pieces.is_empty() {
        let y = area.y + 1;
        frame.set_cursor_position((x_origin, y.min(area.y + area.height - 1)));
    } else {
        let (line_index, col) = composer_cursor_position(&layout, app.composer.cursor);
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

fn project_name(cwd: &std::path::Path) -> String {
    cwd.file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| cwd.display().to_string())
}

pub(super) fn git_branch(cwd: &std::path::Path) -> Option<String> {
    let mut dir = Some(cwd);
    while let Some(current) = dir {
        let dot_git = current.join(".git");
        if dot_git.is_dir() {
            return branch_from_git_dir(&dot_git);
        }
        if dot_git.is_file() {
            let contents = std::fs::read_to_string(&dot_git).ok()?;
            let target = contents
                .lines()
                .next()?
                .trim()
                .strip_prefix("gitdir:")?
                .trim();
            let target = std::path::Path::new(target);
            let git_dir = if target.is_absolute() {
                target.to_path_buf()
            } else {
                current.join(target)
            };
            return branch_from_git_dir(&git_dir);
        }
        dir = current.parent();
    }
    None
}

fn branch_from_git_dir(git_dir: &std::path::Path) -> Option<String> {
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let head = head.trim();
    if let Some(reference) = head.strip_prefix("ref:") {
        let reference = reference.trim();
        let name = reference
            .strip_prefix("refs/heads/")
            .or_else(|| reference.strip_prefix("refs/"))
            .unwrap_or(reference);
        if name.is_empty() {
            return None;
        }
        return Some(name.to_string());
    }
    if head.len() >= 7 && head.chars().all(|character| character.is_ascii_hexdigit()) {
        return Some(format!("@{}", &head[..7]));
    }
    None
}

pub(super) fn draw_info_line(frame: &mut Frame, area: Rect, app: &mut App) {
    let width = area.width as usize;
    let dim = dim_style();
    let model = app
        .current_model()
        .unwrap_or_else(|| "no model".to_string());
    let tool = app.current_tool();
    let cwd = app
        .draft
        .as_ref()
        .and_then(|draft| draft.cwd.clone())
        .or_else(|| app.info.as_ref().map(|info| info.cwd.clone()))
        .unwrap_or_else(|| app.cwd_for_new.clone())
        .display()
        .to_string();
    let mut parts: Vec<(String, Style)> = vec![("  ".to_string(), dim)];
    parts.push((model, accent_style()));
    if let Some(effort) = app.current_effort() {
        parts.push((" · ".to_string(), dim));
        parts.push((effort, Style::default()));
    }
    parts.push((" · ".to_string(), dim));
    parts.push((tool.to_string(), Style::default()));
    parts.push((" · ".to_string(), dim));
    let cwd_path = std::path::Path::new(&cwd);
    parts.push((project_name(cwd_path), success_style()));
    let branch = if app.git_branch_cwd.as_deref() != Some(cwd_path)
        || app.git_branch_at.elapsed() > Duration::from_secs(5)
    {
        app.git_branch = git_branch(cwd_path);
        app.git_branch_cwd = Some(cwd_path.to_path_buf());
        app.git_branch_at = Instant::now();
        app.git_branch.clone()
    } else {
        app.git_branch.clone()
    };
    if let Some(branch) = branch {
        parts.push((" · ".to_string(), dim));
        parts.push((branch, Style::default()));
    }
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
    if !app.controller.peer_alerts().is_empty() {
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
    if let Some(version) = &app.update_available {
        parts.push((" · ".to_string(), dim));
        parts.push((format!("↑ {version} update"), success_style()));
    }
    let mut right: Vec<(String, Style)> = Vec::new();
    if app.context_window.is_some_and(|window| window > 0) || app.context_tokens > 0 {
        let manual = app.context_window_override().is_some();
        let manual_suffix = if manual { " · manual" } else { "" };
        let (text, style) = match app.context_window.filter(|window| *window > 0) {
            Some(window) => {
                let ratio = app.context_tokens as f64 / window as f64;
                let style = if ratio >= 0.9 {
                    error_style()
                } else if ratio >= 0.7 || manual {
                    warn_style()
                } else {
                    dim
                };
                (
                    format!(
                        "ctx {}/{} ({:.0}%){}",
                        format_tokens(app.context_tokens),
                        format_tokens(window),
                        ratio * 100.0,
                        manual_suffix
                    ),
                    style,
                )
            }
            None => (
                format!("ctx {}{}", format_tokens(app.context_tokens), manual_suffix),
                if manual { warn_style() } else { dim },
            ),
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

pub(super) fn draw_hints_line(frame: &mut Frame, area: Rect, app: &App) {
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
        let hints = if app.controller.is_running() {
            "Enter queue · Ctrl+Enter steer now · Esc Esc / Ctrl+C cancel · / commands"
        } else if width >= 110 {
            "Enter send · ↑ history · Ctrl+J newline · / commands · Ctrl+V image · Ctrl+O expand · Ctrl+F find · Ctrl+Q quit"
        } else {
            "Enter send · ↑ history · Ctrl+J newline · / commands · Ctrl+F find · Ctrl+Q quit"
        };
        parts.push((hints.to_string(), dim));
    }
    frame.render_widget(Paragraph::new(Line::from(fit_spans(parts, width))), area);
}

pub(super) fn draw_slash_palette(
    frame: &mut Frame,
    composer_area: Rect,
    area: Rect,
    app: &App,
    matches: &[&'static SlashCommand],
) {
    let available_height = composer_area.y.saturating_sub(area.y.saturating_add(2)) as usize;
    let height = (matches.len() + 2).min(available_height);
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

//! Render helpers.

use super::*;

pub(super) fn draw_picker(frame: &mut Frame, area: Rect, app: &mut App) {
    let tab_index = app.active_tab.min(app.tabs.len().saturating_sub(1));
    let Some(picker) = app.picker.as_ref() else {
        return;
    };
    let click_regions = &mut app.tabs[tab_index].view.click_regions;
    let max_height = area.height.saturating_sub(4).min(area.height).max(1);
    let list_cap = max_height.saturating_sub(5).max(1) as usize;
    let list_rows = picker.filtered.len().clamp(1, list_cap) as u16;
    let height = (list_rows + 5)
        .min(max_height)
        .max(6.min(area.height))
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

pub(super) fn draw_list_overlay(frame: &mut Frame, area: Rect, app: &mut App) {
    let tab_index = app.active_tab.min(app.tabs.len().saturating_sub(1));
    let tab = &mut app.tabs[tab_index];
    let Some(overlay) = tab
        .peers_overlay
        .as_mut()
        .or(tab.stats_overlay.as_mut())
        .or(tab.help_overlay.as_mut())
        .or(tab.jobs_overlay.as_mut())
    else {
        return;
    };
    let click_regions = &mut tab.view.click_regions;
    draw_list_overlay_inner(frame, area, overlay, click_regions);
}

pub(super) fn draw_list_overlay_inner(
    frame: &mut Frame,
    area: Rect,
    overlay: &mut ListOverlay,
    click_regions: &mut Vec<ClickRegion>,
) {
    let show_sections = matches!(
        overlay.kind,
        OverlayKind::Peers | OverlayKind::Stats | OverlayKind::Jobs
    );
    let content_rows = overlay_list_content_rows(overlay, show_sections)
        .clamp(4, usize::from(u16::MAX).saturating_sub(4));
    let inner_width = area.width.saturating_sub(4) as usize;
    let wide = area.width >= 76;
    let detail_width = if wide {
        (inner_width / 2).saturating_sub(1).max(8)
    } else {
        inner_width.max(8)
    };
    let detail_rows = overlay
        .selected_item()
        .map(|item| wrap_words_preserve(&item.detail, detail_width).len())
        .unwrap_or(0);
    let list_body_rows = content_rows.max(4);
    let content_body = if wide {
        list_body_rows.max(detail_rows)
    } else if detail_rows > 0 {
        (list_body_rows + 1 + detail_rows).max(9)
    } else {
        list_body_rows
    };
    let max_height = area.height.saturating_sub(4).min(area.height);
    let body_rows = match overlay.kind {
        OverlayKind::Peers | OverlayKind::Help | OverlayKind::Jobs => content_body,
        OverlayKind::Stats => {
            let full_body = (content_body + 10).max(17);
            if full_body.saturating_add(4) <= max_height as usize {
                full_body
            } else {
                let max_body = max_height.saturating_sub(4) as usize;
                (content_body + 2).min(16).max(14).min(max_body)
            }
        }
    };
    let height = (body_rows.saturating_add(4))
        .min(max_height as usize)
        .min(usize::from(area.height)) as u16;
    let y = area.y + area.height.saturating_sub(height);
    let popup = Rect::new(area.x, y, area.width, height);
    fill_slab(frame, popup);
    let title = match overlay.kind {
        OverlayKind::Peers => "Peers · events · messages · alerts",
        OverlayKind::Stats => "Harness stats",
        OverlayKind::Help => "Help · commands and key bindings",
        OverlayKind::Jobs => "Managed jobs · running and finished",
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
        OverlayKind::Stats | OverlayKind::Help => {
            " type to filter · ↑↓ select · Ctrl+↑↓ scroll detail · click to select · Esc close"
        }
        OverlayKind::Jobs => {
            " type to filter · ↑↓ select · Ctrl+↑↓ scroll detail · click to select · Delete cancel running · Esc close"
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
        let selected_summary = overlay
            .filtered
            .get(overlay.selected)
            .and_then(|&index| overlay.item_stats.get(index))
            .and_then(Option::as_ref)
            .or(overlay.stats.as_ref());
        if let Some(summary) = selected_summary {
            if body.height >= 17 {
                let cards = Rect::new(body.x, body.y, body.width, 4);
                draw_kpi_cards(frame, cards, summary);
                let charts = Rect::new(body.x, body.y + 4, body.width, 6);
                draw_stats_charts(frame, charts, summary);
                let list_top = body.y + 10;
                let remaining = hint_rect.y.saturating_sub(list_top);
                if remaining >= 4 {
                    let list_body = Rect::new(body.x, list_top, body.width, remaining);
                    let (list_area, _separator, detail_area) = split_list_detail(list_body, 42);
                    draw_overlay_list(frame, list_area, overlay, click_regions, true);
                    draw_overlay_detail(frame, detail_area, overlay);
                    return;
                }
            } else if body.height >= 6 {
                let kpi = format!(
                    " time {} · tokens {} · requests {} · calls {} · conflicts {} · cost {}",
                    format_duration(summary.duration_ms),
                    format_tokens(summary.input_tokens + summary.output_tokens),
                    summary.model_requests,
                    summary.tool_calls,
                    summary.stale_conflicts + summary.posthoc_conflicts,
                    if summary.priced_turns > 0 {
                        format!("${:.4}", summary.cost_usd)
                    } else {
                        "n/a".to_string()
                    },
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
    draw_overlay_list(frame, list_area, overlay, click_regions, show_sections);
    draw_overlay_detail(frame, detail_area, overlay);
}

pub(super) fn split_list_detail(body: Rect, left_percent: u16) -> (Rect, Option<Rect>, Rect) {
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

pub(super) fn draw_kpi_cards(
    frame: &mut Frame,
    area: Rect,
    summary: &crate::core::metrics::StatsSummary,
) {
    let gap = 1u16;
    let card_w = area.width.saturating_sub(gap * 3) / 4;
    if card_w < 12 {
        return;
    }
    let cards = [
        (
            "time",
            format_duration(summary.duration_ms),
            format!(
                "model {} · tools {}",
                format_duration(summary.model_request_ms),
                format_duration(summary.tool_time_ms)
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
                "avg {} · retries {}",
                format_duration(summary.avg_request_ms.round() as u64),
                summary.provider_retries
            ),
        ),
        (
            "cost",
            if summary.priced_turns > 0 {
                format!("${:.4}", summary.cost_usd)
            } else {
                "n/a".to_string()
            },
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

pub(super) fn category_style(category: &str) -> Style {
    match category {
        "work" => accent_style(),
        "error" => error_style(),
        _ => dim_style(),
    }
}

pub(super) fn draw_stats_charts(
    frame: &mut Frame,
    area: Rect,
    summary: &crate::core::metrics::StatsSummary,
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
    frame.render_widget(Paragraph::new(Text::from(right_lines)), cols[2]);
}

pub(super) fn overlay_badge_style(item: &crate::tui::state::OverlayItem, selected: bool) -> Style {
    if selected {
        return selected_style();
    }
    if let Some(online) = item.peer_online {
        return if online { success_style() } else { dim_style() };
    }
    if item.badge.starts_with('●') {
        return success_style();
    }
    if item.badge.starts_with('✗') || item.badge.starts_with('⏱') {
        return error_style();
    }
    if item.badge.starts_with('?') {
        return warn_style();
    }
    if item.badge.contains("unread") {
        accent_style()
    } else if item.badge.contains("conflict") {
        warn_style()
    } else {
        dim_style()
    }
}

pub(super) fn relative_age(timestamp_ms: u64, now: u64) -> String {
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

pub(super) fn overlay_list_content_rows(overlay: &ListOverlay, show_sections: bool) -> usize {
    let mut rows = 0usize;
    let mut last_section: Option<&'static str> = None;
    for &item_index in &overlay.filtered {
        let item = &overlay.items[item_index];
        if show_sections && last_section != Some(item.section) {
            last_section = Some(item.section);
            rows += 1;
        }
        rows += if item.summary.is_empty() { 1 } else { 2 };
    }
    rows
}

pub(super) fn draw_overlay_list(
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
    let mut last_section: Option<&'static str> = None;
    for (pos, &item_index) in overlay.filtered.iter().enumerate() {
        let item = &overlay.items[item_index];
        if show_sections && last_section != Some(item.section) {
            last_section = Some(item.section);
            rows.push(Row::Header(item.section));
        }
        rows.push(Row::Item {
            item_index,
            filtered_pos: pos,
        });
    }
    let width = list_area.width as usize;
    let now = crate::peering::now_ms();
    let dim = dim_style();
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut item_ranges: Vec<(usize, usize, usize)> = Vec::new();
    let mut selected_range = (0usize, 0usize);
    let mut has_selected = false;
    if overlay.filtered.is_empty() {
        lines.push(Line::from(Span::styled(
            "  no matches — Backspace to edit the filter",
            dim,
        )));
    } else {
        for row in &rows {
            match row {
                Row::Header(section) => {
                    lines.push(Line::from(Span::styled(
                        format!(" ─ {section} ─"),
                        accent_style(),
                    )));
                }
                Row::Item {
                    item_index,
                    filtered_pos,
                } => {
                    let item = &overlay.items[*item_index];
                    let selected = *filtered_pos == overlay.selected;
                    let row_height = if item.summary.is_empty() { 1 } else { 2 };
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
                    let start_line = lines.len();
                    lines.push(Line::from(fit_spans(parts, width)));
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
                    }
                    item_ranges.push((start_line, *item_index, row_height));
                    if selected {
                        selected_range = (start_line, start_line + row_height);
                        has_selected = true;
                    }
                }
            }
        }
    }
    let height = list_area.height as usize;
    let total = lines.len();
    let window_start = if total <= height {
        0
    } else if has_selected {
        let mut start = selected_range.0.saturating_sub(height / 2);
        if selected_range.1 > start + height {
            start = selected_range.1.saturating_sub(height);
        }
        start.min(total.saturating_sub(height))
    } else {
        0
    };
    for (start, item_index, row_height) in item_ranges {
        if start < window_start || start + row_height > window_start + height {
            continue;
        }
        let y = list_area.y + (start - window_start) as u16;
        click_regions.push(ClickRegion {
            rect: Rect::new(list_area.x, y, list_area.width, row_height as u16),
            action: ClickAction::OverlayRow(item_index),
        });
    }
    let visible: Vec<Line<'static>> = lines.into_iter().skip(window_start).take(height).collect();
    frame.render_widget(Paragraph::new(Text::from(visible)), list_area);
}

pub(super) fn wrap_words_preserve(text: &str, width: usize) -> Vec<String> {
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

pub(super) fn draw_overlay_detail(frame: &mut Frame, detail_area: Rect, overlay: &mut ListOverlay) {
    if detail_area.width <= 2 || detail_area.height <= 1 {
        return;
    }
    let Some(detail_text) = overlay.selected_item().map(|item| item.detail.clone()) else {
        return;
    };
    // Reserve the rightmost column for the scrollbar when the detail overflows.
    let wrap_width = detail_area.width.saturating_sub(3) as usize;
    let all = wrap_words_preserve(&detail_text, wrap_width);
    let height = detail_area.height as usize;
    let total = all.len();
    let scrollable = total > height;
    let max_start = total.saturating_sub(height);
    // Clamp in place so scrolling back up responds immediately after overshoot.
    overlay.detail_scroll = overlay.detail_scroll.min(max_start);
    let start = overlay.detail_scroll;
    let detail_lines: Vec<Line<'static>> = all
        .into_iter()
        .skip(start)
        .take(height)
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
        .collect();
    let text_width = if scrollable {
        detail_area.width.saturating_sub(1)
    } else {
        detail_area.width
    };
    frame.render_widget(
        Paragraph::new(Text::from(detail_lines)),
        Rect::new(detail_area.x, detail_area.y, text_width, detail_area.height),
    );
    if scrollable {
        let thumb_len = ((height * height) / total.max(1)).clamp(1, height);
        let thumb_start = if max_start == 0 {
            0
        } else {
            start * (height - thumb_len) / max_start
        };
        let bar: Vec<Line<'static>> = (0..height)
            .map(|row| {
                let thumb = row >= thumb_start && row < thumb_start + thumb_len;
                Line::from(Span::styled(
                    if thumb { "▐" } else { "│" },
                    if thumb { accent_style() } else { dim_style() },
                ))
            })
            .collect();
        frame.render_widget(
            Paragraph::new(Text::from(bar)),
            Rect::new(
                detail_area.x + detail_area.width - 1,
                detail_area.y,
                1,
                detail_area.height,
            ),
        );
    }
}

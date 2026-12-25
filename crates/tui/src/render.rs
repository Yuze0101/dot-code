use crate::markdown::render_markdown;
use crate::state::{App, CellView, Item, SlashCommand};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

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

pub fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    let composer_height = 4;
    let chunks = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(3),
        Constraint::Length(2),
        Constraint::Length(composer_height),
        Constraint::Length(1),
    ])
    .split(area);
    draw_header(frame, chunks[0], app);
    draw_transcript(frame, chunks[1], app);
    draw_near_input_info(frame, chunks[2], app);
    draw_composer(frame, chunks[3], app);
    draw_footer(frame, chunks[4], app);
    if app.picker.is_some() {
        draw_picker(frame, area, app);
    } else if let Some(matches) = app.slash_palette() {
        if !matches.is_empty() {
            draw_slash_palette(frame, chunks[3], area, app, &matches);
        }
    }
}

fn draw_header(frame: &mut Frame, area: Rect, app: &App) {
    let info = app.info.as_ref();
    let title = info.map(|info| info.title.as_str()).unwrap_or("no session");
    let id = info
        .map(|info| info.session_id.chars().take(8).collect::<String>())
        .unwrap_or_default();
    let cwd = info
        .map(|info| {
            info.cwd
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("workspace")
                .to_string()
        })
        .unwrap_or_else(|| "workspace".to_string());
    let status = if app.running.is_some() {
        format!(
            "{} {}",
            SPINNER[(app.tick as usize) % SPINNER.len()],
            app.status
        )
    } else {
        app.status.clone()
    };
    let status_color = match app.status.as_str() {
        "error" => Color::Red,
        "cancelled" => Color::Yellow,
        "idle" | "completed" => Color::Green,
        _ => Color::Cyan,
    };
    let spans = vec![
        Span::styled(
            " dot-code ",
            Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(" {title} "),
            Style::default().add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("· {id} · {cwd} "),
            Style::default().fg(Color::DarkGray),
        ),
        Span::styled(
            format!("· {status}"),
            Style::default()
                .fg(status_color)
                .add_modifier(Modifier::BOLD),
        ),
    ];
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn draw_transcript(frame: &mut Frame, area: Rect, app: &mut App) {
    let width = area.width.saturating_sub(2) as usize;
    let mut lines: Vec<Line<'static>> = Vec::new();
    let dim = Style::default().fg(Color::DarkGray);
    let normal = Style::default();
    if app.items.is_empty() {
        lines.extend([
            Line::from(Span::styled(
                " Dot Code — Freehand-style coding agent",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from(" Type a request and press Enter. Use /help for commands."),
            Line::from(" The model edits and manages transcript.json; you can edit it too."),
            Line::from(" Type / for commands (model, sessions, context, peers, archive/delete)."),
        ]);
    }
    let spinner = SPINNER[(app.tick as usize) % SPINNER.len()];
    for item in &app.items {
        match item {
            Item::User(text) => {
                push_text_lines(
                    &mut lines,
                    text,
                    width,
                    "› ",
                    "  ",
                    Style::default().fg(Color::Cyan),
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                );
            }
            Item::Assistant(text) => {
                lines.extend(render_markdown(
                    text,
                    width,
                    "● ",
                    "  ",
                    Style::default()
                        .fg(Color::Green)
                        .add_modifier(Modifier::BOLD),
                    normal,
                ));
            }
            Item::Reasoning(text) => {
                let style = Style::default()
                    .fg(Color::DarkGray)
                    .add_modifier(Modifier::ITALIC);
                push_text_lines(&mut lines, text, width, "✻ ", "  ", style, style);
            }
            Item::Cell(cell) => draw_cell(&mut lines, cell, width, spinner),
            Item::Notice(text) => {
                push_text_lines(&mut lines, text, width, "· ", "  ", dim, dim);
            }
            Item::Error(text) => {
                push_text_lines(
                    &mut lines,
                    text,
                    width,
                    "✗ ",
                    "  ",
                    Style::default().fg(Color::Red),
                    Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
                );
            }
            Item::PeerConflict(text) => {
                push_text_lines(
                    &mut lines,
                    text,
                    width,
                    "! ",
                    "  ",
                    Style::default().fg(Color::Yellow),
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                );
            }
            Item::ContextEdited { accepted, text } => {
                let color = if *accepted { Color::Blue } else { Color::Red };
                push_text_lines(
                    &mut lines,
                    text,
                    width,
                    "[context] ",
                    "          ",
                    Style::default().fg(color),
                    Style::default().fg(color).add_modifier(Modifier::BOLD),
                );
            }
        }
        lines.push(Line::from(""));
    }

    let height = area.height as usize;
    let max_scroll = lines.len().saturating_sub(height);
    if app.auto_scroll {
        app.scroll = max_scroll;
    } else if app.scroll > max_scroll {
        app.scroll = max_scroll;
    }
    let visible: Vec<Line> = lines.into_iter().skip(app.scroll).take(height).collect();
    frame.render_widget(Paragraph::new(Text::from(visible)), area);
}

fn draw_cell(lines: &mut Vec<Line<'static>>, cell: &CellView, width: usize, spinner: &str) {
    let (marker, color) = if cell.running {
        (spinner.to_string(), Color::Cyan)
    } else if cell.conflict {
        ("!".to_string(), Color::Yellow)
    } else if cell.status == 0 {
        ("✓".to_string(), Color::Green)
    } else {
        ("✗".to_string(), Color::Red)
    };
    let mut header = format!(" {marker} {} · {}", cell.tool, cell.action);
    if !cell.description.trim().is_empty() {
        header.push_str(" · ");
        header.push_str(cell.description.trim());
    }
    if !cell.running {
        header.push_str(&format!(" · {}ms", cell.duration_ms));
        if cell.status != 0 {
            header.push_str(&format!(" · status {}", cell.status));
        }
    }
    lines.push(Line::from(Span::styled(
        truncate_display(&header, width),
        Style::default().fg(color).add_modifier(Modifier::BOLD),
    )));
    let code_style = Style::default().fg(Color::Gray);
    let output_style = if cell.status == 0 {
        Style::default().fg(Color::Gray)
    } else {
        Style::default().fg(Color::LightRed)
    };
    if cell.expanded {
        if !cell.code.trim().is_empty() {
            let mut code = cell.code.clone();
            let code_lines = wrap_text(&code, width.saturating_sub(6).max(8));
            if code_lines.len() > 80 {
                code.clear();
            }
            for (index, line) in code_lines.into_iter().take(80).enumerate() {
                lines.push(Line::from(vec![
                    Span::styled("   │ ", Style::default().fg(Color::DarkGray)),
                    Span::styled(line, code_style),
                ]));
                let _ = index;
            }
        }
        let output = if cell.output.is_empty() && cell.running {
            "…".to_string()
        } else {
            cell.output.clone()
        };
        let output_lines = wrap_text(&output, width.saturating_sub(6).max(8));
        for line in output_lines.iter().take(160) {
            lines.push(Line::from(vec![
                Span::styled("   │ ", Style::default().fg(Color::DarkGray)),
                Span::styled(line.clone(), output_style),
            ]));
        }
        if output_lines.len() > 160 {
            lines.push(Line::from(Span::styled(
                format!("   │ … {} more lines", output_lines.len() - 160),
                Style::default().fg(Color::DarkGray),
            )));
        }
        if let Some(table) = &cell.table {
            let columns = table.columns.join(" │ ");
            lines.push(Line::from(Span::styled(
                format!("   ┌ {columns}"),
                Style::default().fg(Color::Blue),
            )));
            for row in table.rows.iter().take(12) {
                let row_text = row
                    .iter()
                    .map(|value| value.clone().unwrap_or_default())
                    .collect::<Vec<_>>()
                    .join(" │ ");
                lines.push(Line::from(Span::styled(
                    format!("   │ {row_text}"),
                    Style::default().fg(Color::Gray),
                )));
            }
            lines.push(Line::from(Span::styled(
                format!(
                    "   └ {} row{} total",
                    table.total_rows,
                    if table.total_rows == 1 { "" } else { "s" }
                ),
                Style::default().fg(Color::Blue),
            )));
        }
        if !cell.output_path.is_empty() {
            lines.push(Line::from(Span::styled(
                format!("   ⤷ {}", cell.output_path),
                Style::default().fg(Color::DarkGray),
            )));
        }
    } else {
        let preview: String = if cell.running {
            if cell.code.trim().is_empty() {
                "…".to_string()
            } else {
                cell.code.lines().take(1).collect::<Vec<_>>().join(" ")
            }
        } else {
            cell.output.lines().take(2).collect::<Vec<_>>().join(" ⏎ ")
        };
        if !preview.trim().is_empty() {
            let preview = truncate_display(&preview, width.saturating_sub(6));
            lines.push(Line::from(vec![
                Span::styled("   ", Style::default()),
                Span::styled(preview, Style::default().fg(Color::DarkGray)),
            ]));
        }
        if cell.conflict {
            lines.push(Line::from(Span::styled(
                "   ! stale write rejected — the model will reread",
                Style::default().fg(Color::Yellow),
            )));
        }
    }
}

fn draw_composer(frame: &mut Frame, area: Rect, app: &mut App) {
    let block = Block::default()
        .borders(Borders::TOP)
        .border_style(Style::default().fg(Color::DarkGray))
        .title(Span::styled(
            if app.running.is_some() {
                " next message (queued) "
            } else {
                " › message "
            },
            Style::default().fg(Color::Cyan),
        ));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height == 0 || inner.width == 0 {
        return;
    }
    let text = app.composer_text();
    let width = inner.width.saturating_sub(1) as usize;
    let wrapped = wrap_text(&text, width.max(4));
    let height = inner.height as usize;
    let start = wrapped.len().saturating_sub(height);
    let mut lines: Vec<Line> = wrapped
        .iter()
        .skip(start)
        .map(|line| Line::from(Span::styled(format!(" {line}"), Style::default())))
        .collect();
    if app.composer.is_empty() {
        let placeholder = if app.running.is_some() {
            "turn running… type a follow-up or Esc/Ctrl+C to interrupt"
        } else {
            "Ask the agent, or type / for commands"
        };
        lines = vec![Line::from(Span::styled(
            format!(" {placeholder}"),
            Style::default().fg(Color::DarkGray),
        ))];
    }
    frame.render_widget(Paragraph::new(Text::from(lines)), inner);
    // Place the cursor roughly where the composer cursor is.
    let prefix: String = app.composer.iter().take(app.composer_cursor).collect();
    let cursor_lines = wrap_text(&prefix, width.max(4));
    let cursor_row = start + cursor_lines.len().saturating_sub(1);
    if cursor_row < height {
        let last = cursor_lines.last().cloned().unwrap_or_default();
        let col = (UnicodeWidthStr::width(last.as_str()) + 1)
            .min(inner.width.saturating_sub(1) as usize) as u16;
        frame.set_cursor_position((inner.x + col, inner.y + cursor_row as u16));
    }
    if app.auto_scroll {
        // keep cursor visible
    }
}

fn draw_footer(frame: &mut Frame, area: Rect, app: &App) {
    let queued = if app.followups.is_empty() {
        String::new()
    } else {
        format!(" · queued:{}", app.followups.len())
    };
    let mut spans = vec![Span::styled(
        " Enter send · / commands · Ctrl+J newline · F2 model · F3 effort · F4 tool · Ctrl+O cells · Esc interrupt · double Ctrl+C quit · Ctrl+Q quit",
        Style::default().fg(Color::DarkGray),
    )];
    if !queued.is_empty() {
        spans.push(Span::styled(queued, Style::default().fg(Color::Yellow)));
    }
    if let Some(notice) = app.notices.last() {
        let remaining = (area.width as usize).saturating_sub(70).max(20);
        spans.push(Span::styled(
            format!(" · {}", truncate_display(notice, remaining)),
            Style::default().fg(Color::Yellow),
        ));
    }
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
        " Commands {}/{} · ↑↓ select · Tab complete · Enter run · Esc clear ",
        selected + 1,
        matches.len()
    );
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan))
        .title(Span::styled(
            title,
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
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
            (
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
                Style::default().fg(Color::Black).bg(Color::Cyan),
            )
        } else {
            (
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
                Style::default().fg(Color::Gray),
            )
        };
        lines.push(Line::from(vec![
            Span::styled(usage, usage_style),
            Span::styled(format!("  {description}"), desc_style),
        ]));
    }
    frame.render_widget(Paragraph::new(Text::from(lines)), inner);
}

fn draw_picker(frame: &mut Frame, area: Rect, app: &App) {
    let Some(picker) = app.picker.as_ref() else {
        return;
    };
    let width = area.width.saturating_sub(8).clamp(44, 104).min(area.width);
    let height = area.height.saturating_sub(4).clamp(10, 28).min(area.height);
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + area.height.saturating_sub(height) / 2;
    let popup = Rect::new(x, y, width, height as u16);
    frame.render_widget(Clear, popup);
    let title = format!(" {} · Enter apply · Esc cancel ", picker.kind.title());
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan))
        .title(Span::styled(
            title,
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    if inner.height < 3 || inner.width == 0 {
        return;
    }
    let rows = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(1),
    ])
    .split(inner);
    let dim = Style::default().fg(Color::DarkGray);
    let filter = Line::from(vec![
        Span::styled(" Filter: ", dim),
        Span::styled(
            picker.query.clone(),
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("▏", Style::default().fg(Color::Cyan)),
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
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else if is_current {
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Gray)
            };
            lines.push(Line::from(Span::styled(
                truncate_display(&text, width_inner),
                style,
            )));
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

fn draw_near_input_info(frame: &mut Frame, area: Rect, app: &App) {
    let width = area.width.saturating_sub(2) as usize;
    let dim = Style::default().fg(Color::DarkGray);
    let model = app
        .current_model()
        .unwrap_or_else(|| "no model".to_string());
    let effort = app.current_effort().unwrap_or_else(|| "auto".to_string());
    let tool = app
        .info
        .as_ref()
        .map(|info| info.tool.as_str())
        .unwrap_or("auto");
    let ctx = if app.context_tokens > 0 {
        format!(
            "~{}{}",
            app.context_tokens,
            app.context_window
                .map(|window| format!("/{window}"))
                .unwrap_or_default()
        )
    } else {
        "-".to_string()
    };
    let cost = app
        .cost_usd
        .map(|cost| format!(" · ${cost:.3}"))
        .unwrap_or_default();
    let line1 = Line::from(vec![
        Span::styled(" model ", dim),
        Span::styled(
            truncate_display(&model, 32),
            Style::default()
                .fg(Color::Blue)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(" · effort ", dim),
        Span::styled(effort, Style::default().fg(Color::Gray)),
        Span::styled(" · mode ", dim),
        Span::styled(tool.to_string(), Style::default().fg(Color::Magenta)),
        Span::styled(" · ctx ", dim),
        Span::styled(ctx, Style::default().fg(Color::Gray)),
        Span::styled(cost, dim),
    ]);

    let bindings = app.latest_bindings();
    let mut env_parts = Vec::new();
    for (mode, rows) in &bindings {
        if rows.is_empty() {
            continue;
        }
        let names: Vec<String> = rows
            .iter()
            .take(3)
            .map(|(_, name, detail)| {
                if detail.is_empty() {
                    name.clone()
                } else {
                    format!("{name}={}", truncate_display(detail, 10))
                }
            })
            .collect();
        let mut text = format!("{mode}({})", names.join(", "));
        if rows.len() > 3 {
            text.push_str(&format!(" +{}", rows.len() - 3));
        }
        env_parts.push(text);
    }
    let env_text = if env_parts.is_empty() {
        "no live bindings yet".to_string()
    } else {
        env_parts.join(" · ")
    };
    let cells = app
        .items
        .iter()
        .filter(|item| matches!(item, Item::Cell(_)))
        .count();
    let self_id = app.info.as_ref().map(|info| info.session_id.as_str());
    let now = dot_code_peering::now_ms();
    let others: Vec<&dot_code_peering::MemberInfo> = app
        .peers
        .iter()
        .filter(|member| Some(member.session_id.as_str()) != self_id)
        .collect();
    let online: Vec<&dot_code_peering::MemberInfo> = others
        .iter()
        .copied()
        .filter(|member| dot_code_peering::PeerSession::online(member, now))
        .collect();
    let peer_text = if others.is_empty() {
        "none".to_string()
    } else if online.is_empty() {
        format!("0/{} online", others.len())
    } else {
        let first = online[0];
        let label = dot_code_peering::member_label(first);
        let short: String = first.session_id.chars().take(8).collect();
        let mut text = format!(
            "{}/{} online · {label} ({short}) {}",
            online.len(),
            others.len(),
            first.status
        );
        if !first.plan.trim().is_empty() {
            text.push_str(&format!(
                " · {}",
                truncate_display(&first.plan.replace('\n', " "), 40)
            ));
        }
        text
    };
    let env_budget = width.saturating_sub(34).max(18);
    let mut spans = vec![
        Span::styled(" env ", dim),
        Span::styled(
            truncate_display(&env_text, env_budget),
            Style::default().fg(Color::Gray),
        ),
        Span::styled(" · cells ", dim),
        Span::styled(cells.to_string(), Style::default().fg(Color::Gray)),
        Span::styled(" · peers ", dim),
        Span::styled(peer_text, Style::default().fg(Color::Yellow)),
    ];
    if !app.peer_alerts.is_empty() {
        spans.push(Span::styled(
            " ! conflict",
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        ));
    }
    let lines = vec![line1, Line::from(spans)];
    frame.render_widget(Paragraph::new(Text::from(lines)), area);
}

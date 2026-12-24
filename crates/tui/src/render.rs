use crate::state::{App, CellView, Item, SideTab, SlashCommand};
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
        Constraint::Length(composer_height),
        Constraint::Length(1),
    ])
    .split(area);
    draw_header(frame, chunks[0], app);
    let body = chunks[1];
    if app.show_side && body.width >= 72 {
        let cols = Layout::horizontal([Constraint::Percentage(68), Constraint::Percentage(32)])
            .split(body);
        draw_transcript(frame, cols[0], app);
        draw_side(frame, cols[1], app);
    } else {
        draw_transcript(frame, body, app);
    }
    draw_composer(frame, chunks[2], app);
    draw_footer(frame, chunks[3], app);
    if app.picker.is_some() {
        draw_picker(frame, area, app);
    } else if let Some(matches) = app.slash_palette() {
        if !matches.is_empty() {
            draw_slash_palette(frame, chunks[2], area, app, &matches);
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
    let model = app
        .current_model()
        .unwrap_or_else(|| "no model".to_string());
    let effort = app.current_effort().unwrap_or_else(|| "auto".to_string());
    let tool = info.map(|info| info.tool.as_str()).unwrap_or("auto");
    let status = if app.running.is_some() {
        format!(
            "{} {}",
            SPINNER[(app.tick as usize) % SPINNER.len()],
            app.status
        )
    } else {
        app.status.clone()
    };
    let mut spans = vec![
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
        Span::styled(format!("· {tool} "), Style::default().fg(Color::Magenta)),
        Span::styled(
            format!("· {model} ({effort}) "),
            Style::default().fg(Color::Blue),
        ),
    ];
    if app.context_tokens > 0 {
        let window = app
            .context_window
            .map(|window| format!("/{window}"))
            .unwrap_or_default();
        spans.push(Span::styled(
            format!("· ~{}{window} tok ", app.context_tokens),
            Style::default().fg(Color::DarkGray),
        ));
    }
    if let Some(cost) = app.cost_usd {
        spans.push(Span::styled(
            format!("· ${cost:.3} "),
            Style::default().fg(Color::DarkGray),
        ));
    }
    let online = app
        .peers
        .iter()
        .filter(|member| {
            member.status != "offline"
                && dot_code_peering::now_ms().saturating_sub(member.updated_at_ms) < 30_000
        })
        .count();
    if !app.peers.is_empty() {
        spans.push(Span::styled(
            format!("· peers {online}/{} ", app.peers.len()),
            Style::default().fg(Color::Yellow),
        ));
    }
    let status_color = match app.status.as_str() {
        "error" => Color::Red,
        "cancelled" => Color::Yellow,
        "idle" | "completed" => Color::Green,
        _ => Color::Cyan,
    };
    spans.push(Span::styled(
        format!("· {status}"),
        Style::default()
            .fg(status_color)
            .add_modifier(Modifier::BOLD),
    ));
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
            Line::from(
                " Tab cycles side panels (Environment / Context / Peers / Sessions / Models).",
            ),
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
                push_text_lines(
                    &mut lines,
                    text,
                    width,
                    "● ",
                    "  ",
                    normal,
                    Style::default()
                        .fg(Color::Green)
                        .add_modifier(Modifier::BOLD),
                );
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
        " Enter send · / commands · Ctrl+J newline · Tab panels · F2 model · Ctrl+O cells · Esc/Ctrl+C interrupt · Ctrl+Q quit",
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
    let hint =
        " ↑↓ / PgUp PgDn select · type to filter · Backspace edit · Enter apply · Esc cancel";
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            truncate_display(hint, width_inner),
            dim,
        ))),
        rows[2],
    );
}

fn draw_side(frame: &mut Frame, area: Rect, app: &mut App) {
    let title = format!(" {} ", app.side_tab.title());
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::DarkGray))
        .title(Span::styled(
            title,
            Style::default()
                .fg(Color::Magenta)
                .add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height == 0 || inner.width == 0 {
        return;
    }
    let width = inner.width.saturating_sub(1) as usize;
    let lines: Vec<Line> = match app.side_tab {
        SideTab::Env => env_lines(app, width),
        SideTab::Context => context_lines(app, width),
        SideTab::Peers => peer_lines(app, width),
        SideTab::Sessions => session_lines(app, width),
        SideTab::Models => model_lines(app, width),
    };
    let height = inner.height as usize;
    let visible: Vec<Line> = lines.into_iter().take(height * 4).collect();
    frame.render_widget(Paragraph::new(Text::from(visible)), inner);
}

fn styled_line(
    prefix: &str,
    text: &str,
    prefix_style: Style,
    style: Style,
    width: usize,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    push_text_lines(
        &mut lines,
        text,
        width,
        prefix,
        &" ".repeat(UnicodeWidthStr::width(prefix).max(1)),
        style,
        prefix_style,
    );
    lines
}

fn env_lines(app: &App, width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let dim = Style::default().fg(Color::DarkGray);
    lines.push(Line::from(Span::styled(
        format!(
            "Tools: {}",
            if app.available_tools.is_empty() {
                "none loaded".to_string()
            } else {
                app.available_tools.join(", ")
            }
        ),
        Style::default().fg(Color::Magenta),
    )));
    lines.push(Line::from(""));
    let bindings = app.latest_bindings();
    for (tool, rows) in &bindings {
        lines.push(Line::from(Span::styled(
            format!("{tool} bindings ({})", rows.len()),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )));
        if rows.is_empty() {
            lines.push(Line::from(Span::styled("  (no live bindings yet)", dim)));
        }
        for (group, name, detail) in rows.iter().take(40) {
            lines.extend(styled_line(
                "  ",
                &format!("{group} · {name}: {detail}"),
                dim,
                Style::default().fg(Color::Gray),
                width,
            ));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Cells",
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )));
    let mut index = 0usize;
    for item in &app.items {
        if let Item::Cell(cell) = item {
            index += 1;
            let marker = if cell.running {
                "…"
            } else if cell.status == 0 {
                "✓"
            } else {
                "✗"
            };
            lines.extend(styled_line(
                " ",
                &format!(
                    "#{index} {marker} {} · {} {}",
                    cell.tool, cell.action, cell.description
                ),
                dim,
                Style::default().fg(Color::Gray),
                width,
            ));
        }
    }
    if index == 0 {
        lines.push(Line::from(Span::styled("  (no cells yet)", dim)));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Run a cell: /run <tool> <code>   (does not call the model)",
        dim,
    )));
    lines
}

fn context_lines(app: &App, width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    if let Some(error) = &app.context_error {
        lines.push(Line::from(Span::styled(
            error.clone(),
            Style::default().fg(Color::Red),
        )));
    }
    let total_tokens = dot_code_core::context::estimate_tokens(&app.context_items);
    lines.push(Line::from(Span::styled(
        format!(
            "{} items · ~{} tokens · file: transcript.json",
            app.context_items.len(),
            total_tokens
        ),
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(Span::styled(
        "Ctrl+↑/↓ select · Ctrl+D drop · /restore last_good.json",
        Style::default().fg(Color::DarkGray),
    )));
    if app.context_items.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Editable context is empty.",
            Style::default().fg(Color::DarkGray),
        )));
        return lines;
    }
    let selected = app.context_selected.min(app.context_items.len() - 1);
    let window_start = selected.saturating_sub(6);
    for (index, item) in app
        .context_items
        .iter()
        .enumerate()
        .skip(window_start)
        .take(14)
    {
        let kind = item
            .get("type")
            .and_then(|value| value.as_str())
            .unwrap_or("?");
        let label = match kind {
            "message" => format!(
                "message[{}]",
                item.get("role")
                    .and_then(|value| value.as_str())
                    .unwrap_or("?")
            ),
            "function_call" => format!(
                "call {}",
                item.get("name")
                    .and_then(|value| value.as_str())
                    .unwrap_or("?")
            ),
            "function_call_output" => "output".to_string(),
            other => other.to_string(),
        };
        let preview = if kind == "message" {
            dot_code_core::context::item_text(item)
        } else if kind == "function_call" {
            item.get("arguments")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string()
        } else {
            item.get("output")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string()
        };
        let preview = truncate_display(
            &preview.replace('\n', " ⏎ "),
            width.saturating_sub(22).max(10),
        );
        let marker = if index == selected { ">" } else { " " };
        let style = if index == selected {
            Style::default().fg(Color::Black).bg(Color::Yellow)
        } else {
            Style::default().fg(Color::Gray)
        };
        let line = format!("{marker} {} {label:<16} {preview}", index + 1);
        lines.push(Line::from(Span::styled(
            truncate_display(&line, width),
            style,
        )));
    }
    lines
}

fn peer_lines(app: &App, width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let dim = Style::default().fg(Color::DarkGray);
    if let Some(info) = &app.info {
        lines.push(Line::from(Span::styled(
            format!(
                "you · {} · {}",
                &info.session_id[..info.session_id.len().min(8)],
                info.title
            ),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )));
    } else {
        lines.push(Line::from(Span::styled("no active session", dim)));
    }
    let now = dot_code_peering::now_ms();
    let others: Vec<_> = app
        .peers
        .iter()
        .filter(|member| {
            app.info
                .as_ref()
                .is_none_or(|info| member.session_id != info.session_id)
        })
        .collect();
    if others.is_empty() {
        lines.push(Line::from(Span::styled(
            "No peers in this workspace yet. Open another terminal here to coordinate.",
            dim,
        )));
    }
    for member in others {
        let online =
            member.status != "offline" && now.saturating_sub(member.updated_at_ms) < 30_000;
        let color = if online {
            Color::Green
        } else {
            Color::DarkGray
        };
        let status = if online {
            member.status.as_str()
        } else {
            "offline"
        };
        lines.push(Line::from(Span::styled(
            format!(
                "{} · {} · gen {}",
                &member.session_id[..member.session_id.len().min(8)],
                status,
                member.generation
            ),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        )));
        if !member.plan.trim().is_empty() {
            lines.extend(styled_line(
                "  plan: ",
                &member.plan.replace('\n', " "),
                dim,
                Style::default().fg(Color::Gray),
                width,
            ));
        }
        for change in member.changes.iter().take(2) {
            let paths = change
                .paths
                .iter()
                .map(|path| path.path.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            lines.extend(styled_line(
                "  edit: ",
                &format!("{paths} — {}", change.summary),
                dim,
                Style::default().fg(Color::Gray),
                width,
            ));
        }
    }
    if !app.messages.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Messages",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )));
        for message in app
            .messages
            .iter()
            .rev()
            .take(6)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
        {
            lines.extend(styled_line(
                "  ",
                &format!(
                    "{}: {}",
                    &message.from[..message.from.len().min(8)],
                    message.text
                ),
                dim,
                Style::default().fg(Color::Gray),
                width,
            ));
        }
    }
    if !app.peer_alerts.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Conflict alerts",
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )));
        for alert in app.peer_alerts.iter().rev().take(4) {
            lines.extend(styled_line(
                "  ! ",
                alert,
                Style::default().fg(Color::Yellow),
                Style::default().fg(Color::Yellow),
                width,
            ));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "/plan <text> · /say <id> <text> · /peers refresh",
        dim,
    )));
    lines
}

fn session_lines(app: &App, width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let current = app.info.as_ref().map(|info| info.session_id.as_str());
    lines.push(Line::from(Span::styled(
        format!(
            "{} saved sessions · /resume <id> · /new · /rm <id>",
            app.sessions.len()
        ),
        Style::default().fg(Color::DarkGray),
    )));
    for meta in app.sessions.iter().take(40) {
        let marker = if Some(meta.id.as_str()) == current {
            "*"
        } else {
            " "
        };
        let style = if marker == "*" {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray)
        };
        let line = format!(
            "{marker} {}  {}  [{}]  {}",
            meta.id.chars().take(8).collect::<String>(),
            meta.title,
            meta.tool,
            meta.cwd
        );
        lines.push(Line::from(Span::styled(
            truncate_display(&line, width),
            style,
        )));
    }
    if app.sessions.is_empty() {
        lines.push(Line::from(Span::styled(
            "No sessions recorded yet.",
            Style::default().fg(Color::DarkGray),
        )));
    }
    lines
}

fn model_lines(app: &App, width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let current = app.current_model().unwrap_or_default();
    let effort = app
        .current_effort()
        .unwrap_or_else(|| "default".to_string());
    lines.push(Line::from(Span::styled(
        format!("magpie gateway · model {current} · effort {effort}"),
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(Span::styled(
        "/model (picker) · F2 model · F3 effort · /model refresh",
        Style::default().fg(Color::DarkGray),
    )));
    if let Some(error) = &app.model_error {
        lines.push(Line::from(Span::styled(
            error.clone(),
            Style::default().fg(Color::Red),
        )));
    }
    if let Some(info) = app.current_model_info() {
        let efforts = info
            .reasoning_efforts
            .clone()
            .unwrap_or_default()
            .join(", ");
        let window = info
            .context_window
            .map(|window| format!("ctx {window}"))
            .unwrap_or_default();
        lines.push(Line::from(Span::styled(
            format!(
                "{window} · efforts: {}",
                if efforts.is_empty() {
                    "default".to_string()
                } else {
                    efforts
                }
            ),
            Style::default().fg(Color::Gray),
        )));
    }
    lines.push(Line::from(""));
    for model in app.models.iter().take(60) {
        let marker = if model.id == current { "*" } else { " " };
        let style = if marker == "*" {
            Style::default()
                .fg(Color::Blue)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray)
        };
        let context = model
            .context_window
            .map(|window| format!(" · {window}"))
            .unwrap_or_default();
        lines.push(Line::from(Span::styled(
            truncate_display(&format!("{marker} {}{context}", model.id), width),
            style,
        )));
    }
    if app.models.is_empty() {
        lines.push(Line::from(Span::styled(
            "No models loaded. Is magpie running? Use /model refresh.",
            Style::default().fg(Color::DarkGray),
        )));
    }
    lines
}

// Keep SideTab referenced even if a panel is conditionally compiled out.
const _: [SideTab; 5] = SideTab::ALL;

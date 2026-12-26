pub mod clipboard;
pub mod markdown;
pub mod render;
pub mod state;
pub mod welcome;
pub mod widgets;

use crate::state::{
    App, CellView, ClickAction, ComposerImage, Handle, Item, PickerKind, QueuedMessage,
    RunningState, Selection, TuiMessage,
};
use anyhow::Result;
use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use dot_code_core::agent::AgentEvent;
use dot_code_core::cancel::CancelToken;
use dot_code_core::code_mode::{CellAction, CellArgs};
use dot_code_core::images::{ImageSummary, PreparedImage};
use dot_code_core::metrics::{aggregate, format_summary, read_session_metrics};
use dot_code_host::{Config, Home, Session};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui_image::picker::{Picker as ImagePicker, ProtocolType as ImageProtocolType};
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default)]
pub struct TuiOptions {
    pub session: Option<String>,
    pub cwd: Option<PathBuf>,
    pub tool: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub name: Option<String>,
    pub role: Option<String>,
    pub extra_dirs: Vec<PathBuf>,
}

struct TermGuard;
impl Drop for TermGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(
            io::stdout(),
            LeaveAlternateScreen,
            DisableMouseCapture,
            crossterm::event::DisableBracketedPaste,
            crossterm::cursor::Show
        );
    }
}

pub fn run(home: Home, config: Config, options: TuiOptions) -> Result<()> {
    home.ensure()?;
    let cwd = match &options.cwd {
        Some(cwd) => cwd.clone(),
        None => std::env::current_dir()?,
    };
    let mut session = match &options.session {
        Some(id) => Session::open(&home, id)?,
        None => Session::create(
            &home,
            &cwd,
            None,
            options.tool.as_deref().or(config.tool.as_deref()),
            options.model.as_deref(),
        )?,
    };
    if options.session.is_some() {
        if let Some(tool) = &options.tool {
            session.set_tool(tool)?;
        }
        if let Some(model) = &options.model {
            session.set_model(Some(model))?;
        }
    }
    if options.name.is_some() || options.role.is_some() {
        session.set_identity(options.name.as_deref(), options.role.as_deref())?;
    }
    if let Some(effort) = &options.effort {
        session.set_reasoning_effort(Some(effort))?;
    }
    let mode_warnings = dot_code_host::available_modes(&options.extra_dirs).warnings;
    let runtime = session.runtime(&options.extra_dirs)?;
    let peer = session.open_peer(&home)?;
    let resume_session_id = session.meta.id.clone();
    let handle = Handle {
        session,
        runtime,
        peer,
    };
    let (tx, rx) = channel::<TuiMessage>();
    let mut app = App::new(
        home,
        config,
        options.extra_dirs,
        tx,
        PathBuf::from(&handle.session.meta.cwd),
    );
    app.install_session(handle, true)
        .map_err(anyhow::Error::msg)?;
    for warning in mode_warnings {
        app.notice(format!("code mode warning: {warning}"));
    }
    app.refresh_models();
    app.refresh_sessions();
    app.refresh_context();
    app.refresh_peers();
    if app
        .info
        .as_ref()
        .is_some_and(|info| info.session_id.is_empty())
    {
        anyhow::bail!("TUI requires an active session");
    }

    let result = {
        enable_raw_mode()?;
        let mut stdout = io::stdout();
        execute!(
            stdout,
            EnterAlternateScreen,
            EnableMouseCapture,
            crossterm::event::EnableBracketedPaste
        )?;
        let _guard = TermGuard;
        let backend = CrosstermBackend::new(stdout);
        let mut terminal = Terminal::new(backend)?;
        // Fullscreen viewport starts on a fresh alternate screen. Ratatui's
        // `Terminal::clear` queries ESC[6n first, which aborts startup on PTYs
        // and multiplexers that do not answer cursor-position reports.
        app.image_picker = detect_image_picker();
        let result = event_loop(&mut terminal, &mut app, rx);
        drop(terminal);
        result
    };
    if !resume_session_id.is_empty() {
        println!();
        println!("To continue this session, run:");
        println!("  dot-code tui --session {resume_session_id}");
    }
    result
}

fn detect_image_picker() -> ImagePicker {
    let query = ratatui_image::picker::cap_parser::QueryStdioOptions {
        timeout_ms: 500,
        ..Default::default()
    };
    let mut picker = ImagePicker::from_query_stdio_with_options(query)
        .unwrap_or_else(|_| ImagePicker::halfblocks());
    let kitty_window = std::env::var("KITTY_WINDOW_ID").is_ok_and(|value| !value.is_empty());
    if picker.protocol_type() == ImageProtocolType::Halfblocks
        && kitty_graphics_hint(
            &std::env::var("TERM_PROGRAM").unwrap_or_default(),
            &std::env::var("TERM").unwrap_or_default(),
            kitty_window,
        )
    {
        picker.set_protocol_type(ImageProtocolType::Kitty);
    }
    picker
}

/// Capability queries are not answered by every graphics-capable terminal (herdr/ghostty only
/// reports cell size), so fall back to environment hints before settling on halfblocks.
fn kitty_graphics_hint(term_program: &str, term: &str, kitty_window: bool) -> bool {
    let program = term_program.to_ascii_lowercase();
    let term = term.to_ascii_lowercase();
    kitty_window
        || matches!(program.as_str(), "ghostty" | "kitty")
        || term.contains("kitty")
        || term.contains("ghostty")
}

fn event_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
    rx: std::sync::mpsc::Receiver<TuiMessage>,
) -> Result<()> {
    let mut dirty = true;
    let mut last_tick = Instant::now();
    loop {
        while let Ok(message) = rx.try_recv() {
            handle_message(app, message);
            dirty = true;
        }
        if app.last_peer_refresh.elapsed() > Duration::from_millis(500) {
            app.refresh_peers();
            dirty = true;
        }
        if app.should_quit {
            break;
        }
        if dirty {
            terminal.draw(|frame| render::draw(frame, app))?;
            dirty = false;
        }
        if last_tick.elapsed() >= Duration::from_millis(50) {
            app.tick = app.tick.wrapping_add(1);
            last_tick = Instant::now();
            let notice_expired = app
                .last_notice_at
                .is_some_and(|at| at.elapsed() >= Duration::from_secs(4));
            if notice_expired {
                app.last_notice_at = None;
            }
            let welcome_animating = app.items.is_empty();
            if app.running.is_some() || notice_expired || welcome_animating {
                terminal.draw(|frame| render::draw(frame, app))?;
            }
        }
        let animating = app.running.is_some();
        let poll_ms = if animating { 16 } else { 50 };
        if event::poll(Duration::from_millis(poll_ms))? {
            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    handle_key(app, key)?;
                    dirty = true;
                }
                Event::Paste(text) => {
                    if let Some(picker) = app.picker.as_mut() {
                        picker.push_str(&text);
                    } else {
                        handle_pasted_text(app, &text);
                    }
                    dirty = true;
                }
                Event::Mouse(mouse) => {
                    let previous = hover_target(app, app.hover);
                    handle_mouse(app, mouse);
                    let current = hover_target(app, app.hover);
                    if mouse.kind != MouseEventKind::Moved || previous != current {
                        dirty = true;
                    }
                }
                Event::Resize(_, _) => dirty = true,
                _ => {}
            }
        }
    }
    Ok(())
}

fn handle_message(app: &mut App, message: TuiMessage) {
    match message {
        TuiMessage::Agent(event) => app.apply_event(event),
        TuiMessage::Done { handle, result } => {
            let status = match &result {
                Ok(outcome) if outcome.cancelled => "cancelled",
                Ok(_) => "completed",
                Err(_) => "error",
            };
            app.finish_active_turn(status);
            app.running = None;
            let handle = *handle;
            if let Err(error) = app.install_session(handle, false) {
                app.notice(format!("failed to restore session: {error}"));
            }
            match result {
                Ok(outcome) => {
                    if outcome.cancelled {
                        app.status = "cancelled".to_string();
                        app.notice("turn cancelled");
                    } else {
                        app.status = "idle".to_string();
                    }
                }
                Err(error) => {
                    app.status = "error".to_string();
                    app.items.push(Item::Error(error.clone()));
                    app.notice(format!("turn failed: {error}"));
                }
            }
            app.refresh_context();
            app.refresh_peers();
            if let Some(next) = app.followups.first().cloned() {
                app.followups.remove(0);
                start_turn(app, next.text, next.images);
            }
        }
    }
}

fn start_turn(app: &mut App, text: String, images: Vec<ComposerImage>) {
    let Some(handle) = app.active.take() else {
        app.notice("No active session");
        return;
    };
    let cancel = CancelToken::new();
    let cancel_thread = cancel.clone();
    let tx = app.tx.clone();
    let home = app.home.clone();
    let config = app.config.clone();
    let user_text = text.clone();
    let summaries: Vec<ImageSummary> = images.iter().map(ComposerImage::summary).collect();
    let run_images: Vec<PreparedImage> = images.into_iter().map(|image| image.prepared).collect();
    app.items.push(Item::User {
        text,
        images: summaries,
    });
    app.auto_scroll = true;
    app.status = "thinking".to_string();
    app.ticket = 0;
    let join = thread::spawn(move || {
        let Handle {
            mut session,
            mut runtime,
            mut peer,
        } = handle;
        let model_override = session.meta.model.clone();
        let mut emit = |event: AgentEvent| {
            let _ = tx.send(TuiMessage::Agent(event));
        };
        let result = session.run_turn(
            &home,
            &mut runtime,
            Some(&mut peer),
            &config,
            model_override.as_deref(),
            &user_text,
            &run_images,
            &cancel_thread,
            &mut emit,
        );
        let _ = tx.send(TuiMessage::Done {
            handle: Box::new(Handle {
                session,
                runtime,
                peer,
            }),
            result,
        });
    });
    app.running = Some(RunningState {
        cancel,
        started: Instant::now(),
        _join: join,
    });
}

fn click_action_at(app: &App, column: u16, row: u16) -> Option<ClickAction> {
    app.click_regions
        .iter()
        .rev()
        .find(|region| {
            let rect = region.rect;
            column >= rect.x
                && column < rect.x + rect.width
                && row >= rect.y
                && row < rect.y + rect.height
        })
        .map(|region| region.action.clone())
}

fn hover_target(app: &App, point: Option<(u16, u16)>) -> Option<ClickAction> {
    let (column, row) = point?;
    click_action_at(app, column, row)
}

fn execute_click_action(app: &mut App, action: ClickAction) {
    match action {
        ClickAction::ToggleCell(call_id) => app.toggle_cell(&call_id),
        ClickAction::ToggleActivity(call_id) => app.toggle_activity(&call_id),
        ClickAction::ToggleTurn(index) => app.toggle_turn(index),
        ClickAction::FollowBottom => app.follow_bottom(),
        ClickAction::ToggleReasoning { turn, work } => app.toggle_reasoning_item(turn, work),
        ClickAction::ToggleOutput(call_id) => app.toggle_output(&call_id),
        ClickAction::ToggleDiff { cell, path } => app.toggle_diff(&cell, &path),
        ClickAction::PickerRow(rank) => {
            let confirm = app
                .picker
                .as_ref()
                .is_some_and(|picker| picker.selected == rank);
            if confirm {
                confirm_picker(app);
            } else if let Some(picker) = app.picker.as_mut() {
                picker.selected = rank.min(picker.filtered.len().saturating_sub(1));
            }
        }
        ClickAction::OverlayRow(item_index) => {
            if let Some(overlay) = app.active_overlay_mut()
                && let Some(position) = overlay
                    .filtered
                    .iter()
                    .position(|&index| index == item_index)
            {
                overlay.selected = position;
                overlay.detail_scroll = 0;
            }
        }
    }
}

fn handle_mouse(app: &mut App, mouse: MouseEvent) {
    app.hover = Some((mouse.column, mouse.row));
    match mouse.kind {
        MouseEventKind::ScrollUp => {
            if let Some(picker) = app.picker.as_mut() {
                picker.move_selection(-1);
            } else if let Some(overlay) = app.active_overlay_mut() {
                overlay.move_selection(-1);
            } else {
                app.scroll_up(3);
            }
        }
        MouseEventKind::ScrollDown => {
            if let Some(picker) = app.picker.as_mut() {
                picker.move_selection(1);
            } else if let Some(overlay) = app.active_overlay_mut() {
                overlay.move_selection(1);
            } else {
                app.scroll_down(3);
            }
        }
        MouseEventKind::Down(MouseButton::Left) => {
            let action = click_action_at(app, mouse.column, mouse.row);
            if action.is_none()
                && app.picker.is_none()
                && app.active_overlay().is_none()
                && app.search.is_none()
                && app.composer_cursor_from_point(mouse.column, mouse.row)
            {
                app.pending_click = None;
                app.drag_start = None;
                app.selection = None;
                return;
            }
            app.pending_click = action;
            app.drag_start = Some((mouse.column, mouse.row));
            app.selection = None;
        }
        MouseEventKind::Drag(MouseButton::Left) => {
            if let Some(anchor) = app.drag_start {
                app.selection = Some(Selection {
                    anchor,
                    cursor: (mouse.column, mouse.row),
                });
            }
        }
        MouseEventKind::Up(MouseButton::Left) => {
            let Some(anchor) = app.drag_start.take() else {
                return;
            };
            let pending = app.pending_click.take();
            // The terminal may coalesce a fast drag so no Drag event arrives;
            // always compare the release position too, and prefer it when it
            // moved past the last drag sample.
            let previous = app.selection.take();
            let release = (mouse.column, mouse.row);
            let cursor = if release != anchor {
                release
            } else if let Some(selection) = previous.filter(|s| s.anchor != s.cursor) {
                selection.cursor
            } else {
                anchor
            };
            if cursor != anchor {
                app.selection = Some(Selection { anchor, cursor });
                let text = clipboard::selection_text(&app.screen_cells, anchor, cursor);
                if text.trim().is_empty() {
                    app.selection = None;
                } else {
                    match clipboard::copy_to_clipboard(&text) {
                        Ok(()) => app.notice(format!(
                            "copied {} chars to clipboard",
                            text.chars().count()
                        )),
                        Err(error) => app.notice(format!("copy failed: {error}")),
                    }
                }
            } else {
                app.selection = None;
                if let Some(action) = pending {
                    execute_click_action(app, action);
                }
            }
        }
        _ => {}
    }
}

fn handle_key(app: &mut App, key: KeyEvent) -> Result<()> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    if app.picker.is_some() {
        handle_picker_key(app, key, ctrl, alt);
        return Ok(());
    }
    if app.active_overlay().is_some() {
        handle_overlay_key(app, key, ctrl, alt);
        return Ok(());
    }
    if app.search.is_some() {
        handle_search_key(app, key, ctrl, alt);
        return Ok(());
    }
    if let Some(matches) = app.slash_palette() {
        if !matches.is_empty() {
            match key.code {
                KeyCode::Up => {
                    let last = matches.len().saturating_sub(1);
                    app.slash_selected = if app.slash_selected == 0 {
                        last
                    } else {
                        app.slash_selected - 1
                    };
                    return Ok(());
                }
                KeyCode::Down => {
                    let last = matches.len().saturating_sub(1);
                    app.slash_selected = if app.slash_selected >= last {
                        0
                    } else {
                        app.slash_selected + 1
                    };
                    return Ok(());
                }
                KeyCode::Tab => {
                    let index = app.slash_selected.min(matches.len() - 1);
                    app.complete_slash_command(matches[index]);
                    return Ok(());
                }
                KeyCode::Enter if !ctrl && !alt => {
                    submit_slash(app);
                    return Ok(());
                }
                KeyCode::Esc => {
                    app.clear_composer();
                    return Ok(());
                }
                _ => {}
            }
        }
    }
    if !(ctrl && matches!(key.code, KeyCode::Char('c'))) {
        app.ctrl_c_at = None;
    }
    let super_key = key.modifiers.contains(KeyModifiers::SUPER);
    match key.code {
        KeyCode::Char('v' | 'V') if ctrl || super_key => {
            paste_clipboard(app);
        }
        KeyCode::Char('c') if ctrl => {
            if let Some(running) = &app.running {
                running.cancel.cancel();
                app.notice("cancelling turn…");
            } else if !app.composer.is_empty() || !app.attachments.is_empty() {
                app.clear_composer();
            } else if app
                .ctrl_c_at
                .is_some_and(|at| at.elapsed() < Duration::from_secs(2))
            {
                app.should_quit = true;
            } else {
                app.ctrl_c_at = Some(Instant::now());
                app.notice("Press Ctrl+C again within 2s to quit (or use /quit, Ctrl+Q)");
            }
        }
        KeyCode::Char('q') if ctrl => {
            if let Some(running) = &app.running {
                running.cancel.cancel();
            }
            app.should_quit = true;
        }
        KeyCode::Char('o') if ctrl => app.toggle_cells(),
        KeyCode::Char('j') if ctrl => app.insert_char('\n'),
        KeyCode::Char('u') if ctrl => app.clear_composer(),
        KeyCode::Char('w') if ctrl => app.delete_word_back(),
        KeyCode::Char('f') if ctrl => app.search_open(""),
        KeyCode::Char('r') if ctrl => app.toggle_reasoning(),
        KeyCode::Char(c) if ctrl => {
            let _ = c;
        }
        KeyCode::Enter if ctrl || alt || key.modifiers.contains(KeyModifiers::SHIFT) => {
            app.insert_char('\n')
        }
        KeyCode::Enter => submit(app),
        KeyCode::Backspace => app.backspace(),
        KeyCode::Delete => app.delete(),
        KeyCode::Left => app.move_left(),
        KeyCode::Right => app.move_right(),
        KeyCode::Home => app.composer_cursor = 0,
        KeyCode::End if ctrl => app.follow_bottom(),
        KeyCode::End => app.composer_cursor = app.composer.len(),
        KeyCode::Char(c) if !ctrl => app.insert_char(c),
        KeyCode::Esc => {
            if app.selection.is_some() {
                app.selection = None;
            } else if let Some(running) = &app.running {
                running.cancel.cancel();
                app.notice("cancelling turn…");
            } else if !app.composer.is_empty() || !app.attachments.is_empty() {
                app.clear_composer();
            }
        }
        KeyCode::Up if alt || ctrl => app.history_prev(),
        KeyCode::Down if alt || ctrl => app.history_next(),
        KeyCode::Up => app.scroll_up(1),
        KeyCode::Down => app.scroll_down(1),
        KeyCode::PageUp => app.scroll_up(10),
        KeyCode::PageDown => app.scroll_down(10),
        KeyCode::F(2) => open_picker_command(app, PickerKind::Model),
        KeyCode::F(3) => open_picker_command(app, PickerKind::Effort),
        KeyCode::F(4) => open_picker_command(app, PickerKind::Tool),
        KeyCode::F(5) => {
            app.refresh_models();
            app.refresh_peers();
            app.refresh_sessions();
            app.refresh_context();
        }
        _ => {}
    }
    Ok(())
}

fn open_picker_command(app: &mut App, kind: PickerKind) {
    if !require_idle(app) {
        return;
    }
    if let Err(error) = app.open_picker(kind) {
        app.notice(error);
    }
}

fn handle_overlay_key(app: &mut App, key: KeyEvent, ctrl: bool, alt: bool) {
    if ctrl && matches!(key.code, KeyCode::Char('q')) {
        app.should_quit = true;
        return;
    }
    if (ctrl && matches!(key.code, KeyCode::Char('c'))) || matches!(key.code, KeyCode::Esc) {
        app.close_overlays();
        return;
    }
    let Some(overlay) = app.active_overlay_mut() else {
        return;
    };
    match key.code {
        KeyCode::Up if ctrl || alt => {
            overlay.detail_scroll = overlay.detail_scroll.saturating_sub(1);
        }
        KeyCode::Down if ctrl || alt => {
            overlay.detail_scroll = overlay.detail_scroll.saturating_add(1);
        }
        KeyCode::Up => overlay.move_selection(-1),
        KeyCode::Down => overlay.move_selection(1),
        KeyCode::PageUp => overlay.move_selection(-10),
        KeyCode::PageDown => overlay.move_selection(10),
        KeyCode::Home => overlay.select_first(),
        KeyCode::End => overlay.select_last(),
        KeyCode::Backspace => overlay.backspace(),
        KeyCode::Char('u') if ctrl => {
            overlay.query.clear();
            overlay.refilter();
        }
        KeyCode::Char(ch) if !ctrl && !alt => overlay.push_char(ch),
        _ => {}
    }
}

fn handle_search_key(app: &mut App, key: KeyEvent, ctrl: bool, alt: bool) {
    if ctrl && matches!(key.code, KeyCode::Char('q')) {
        app.should_quit = true;
        return;
    }
    if ctrl && matches!(key.code, KeyCode::Char('c')) {
        app.search = None;
        return;
    }
    match key.code {
        KeyCode::Esc => app.search = None,
        KeyCode::Enter | KeyCode::Down => app.search_step(1),
        KeyCode::Up => app.search_step(-1),
        KeyCode::Backspace => app.search_backspace(),
        KeyCode::Char(ch) if !ctrl && !alt => app.search_push(ch),
        _ => {}
    }
}

fn confirm_picker(app: &mut App) {
    let Some(picker) = app.picker.take() else {
        return;
    };
    let kind = picker.kind;
    if matches!(kind, PickerKind::Context | PickerKind::Peers) {
        return;
    }
    if kind == PickerKind::Queue {
        if let Some(item) = picker.selected_item()
            && let Ok(index) = item.value.parse::<usize>()
            && let Some(draft) = app.remove_followup(index)
        {
            app.set_composer_draft(&draft.text, draft.images);
            app.notice(format!("editing queued message #{} in composer", index + 1));
        }
        return;
    }
    if let Some(item) = picker.selected_item() {
        let value = item.value.clone();
        let label = item.label.clone();
        match app.apply_picker_value(kind, &value) {
            Ok(message) => {
                if !message.is_empty() {
                    app.notice(message);
                }
            }
            Err(error) => app.notice(format!("{error} ({label})")),
        }
    }
}

fn queue_move(app: &mut App, delta: isize) {
    let Some(index) = app
        .picker
        .as_ref()
        .and_then(|picker| picker.selected_item())
        .and_then(|item| item.value.parse::<usize>().ok())
    else {
        return;
    };
    let query = app
        .picker
        .as_ref()
        .map(|picker| picker.query.clone())
        .unwrap_or_default();
    let target = app.move_followup(index, delta);
    if let Err(error) = app.refresh_queue_picker(query, target) {
        app.notice(error);
    }
}

fn queue_reorder_to_front(app: &mut App) {
    let Some(index) = app
        .picker
        .as_ref()
        .and_then(|picker| picker.selected_item())
        .and_then(|item| item.value.parse::<usize>().ok())
    else {
        return;
    };
    if index == 0 {
        app.notice("already next in queue");
        return;
    }
    let query = app
        .picker
        .as_ref()
        .map(|picker| picker.query.clone())
        .unwrap_or_default();
    app.move_followup(index, -(index as isize));
    if let Err(error) = app.refresh_queue_picker(query, 0) {
        app.notice(error);
    } else {
        app.notice("moved queued message to front (sent next)");
    }
}

fn handle_picker_key(app: &mut App, key: KeyEvent, ctrl: bool, alt: bool) {
    if ctrl && matches!(key.code, KeyCode::Char('q')) {
        app.should_quit = true;
        return;
    }
    if ctrl && matches!(key.code, KeyCode::Char('c')) {
        app.picker = None;
        app.pending_delete = None;
        return;
    }
    let delete_key =
        matches!(key.code, KeyCode::Delete) || (ctrl && matches!(key.code, KeyCode::Char('d')));
    let archive_key = ctrl && matches!(key.code, KeyCode::Char('a'));
    if !delete_key && !archive_key {
        app.pending_delete = None;
    }
    let kind = app.picker.as_ref().map(|picker| picker.kind);
    match key.code {
        KeyCode::Esc => {
            app.picker = None;
            app.pending_delete = None;
        }
        KeyCode::Enter if !ctrl && !alt => confirm_picker(app),
        KeyCode::Enter if ctrl && kind == Some(PickerKind::Queue) => {
            queue_reorder_to_front(app);
        }
        KeyCode::Up if (alt || ctrl) && kind == Some(PickerKind::Queue) => {
            queue_move(app, -1);
        }
        KeyCode::Down if (alt || ctrl) && kind == Some(PickerKind::Queue) => {
            queue_move(app, 1);
        }
        KeyCode::Char('a') if archive_key => {
            if kind != Some(PickerKind::Sessions) {
                return;
            }
            let Some((id, label)) = app
                .picker
                .as_ref()
                .and_then(|picker| picker.selected_item())
                .map(|item| (item.value.clone(), item.label.clone()))
            else {
                return;
            };
            let currently_archived = app
                .sessions
                .iter()
                .find(|meta| meta.id == id)
                .is_some_and(|meta| meta.archived);
            let query = app
                .picker
                .as_ref()
                .map(|picker| picker.query.clone())
                .unwrap_or_default();
            app.pending_delete = None;
            match app.archive_session(&id, !currently_archived) {
                Ok(message) => {
                    app.notice(format!("{message} ({label})"));
                    if let Err(error) = app.refresh_sessions_picker(query, Some(id)) {
                        app.notice(error);
                    }
                }
                Err(error) => app.notice(error),
            }
        }
        KeyCode::Delete | KeyCode::Char('d') if delete_key => match kind {
            Some(PickerKind::Context) => {
                let Some(index) = app
                    .picker
                    .as_ref()
                    .and_then(|picker| picker.selected_item())
                    .and_then(|item| item.value.parse::<usize>().ok())
                else {
                    return;
                };
                let query = app
                    .picker
                    .as_ref()
                    .map(|picker| picker.query.clone())
                    .unwrap_or_default();
                app.pending_delete = None;
                match app.drop_context_item(index) {
                    Ok(()) => {
                        app.notice(format!(
                            "removed transcript item {} (use /restore to undo)",
                            index + 1
                        ));
                        let max = app.context_items.len().saturating_sub(1);
                        if let Err(error) = app.refresh_context_picker(query, Some(index.min(max)))
                        {
                            app.notice(error);
                        }
                    }
                    Err(error) => app.notice(error),
                }
            }
            Some(PickerKind::Sessions) => {
                let Some((id, label)) = app
                    .picker
                    .as_ref()
                    .and_then(|picker| picker.selected_item())
                    .map(|item| (item.value.clone(), item.label.clone()))
                else {
                    return;
                };
                if app.info.as_ref().is_some_and(|info| info.session_id == id) {
                    app.pending_delete = None;
                    app.notice(
                        "Cannot delete the active session; switch with /new or /resume first",
                    );
                    return;
                }
                if app.pending_delete.as_deref() == Some(id.as_str()) {
                    let query = app
                        .picker
                        .as_ref()
                        .map(|picker| picker.query.clone())
                        .unwrap_or_default();
                    let next = app.picker.as_ref().and_then(|picker| {
                        picker
                            .filtered
                            .get(picker.selected + 1)
                            .or_else(|| {
                                picker
                                    .selected
                                    .checked_sub(1)
                                    .and_then(|index| picker.filtered.get(index))
                            })
                            .map(|&index| picker.items[index].value.clone())
                    });
                    app.pending_delete = None;
                    match app.delete_session(&id) {
                        Ok(message) => {
                            app.notice(message);
                            if let Err(error) = app.refresh_sessions_picker(query, next) {
                                app.notice(error);
                            }
                        }
                        Err(error) => app.notice(error),
                    }
                } else {
                    app.pending_delete = Some(id);
                    app.notice(format!(
                        "Press Ctrl+D or Delete again to permanently delete {label}"
                    ));
                }
            }
            Some(PickerKind::Queue) => {
                let Some(index) = app
                    .picker
                    .as_ref()
                    .and_then(|picker| picker.selected_item())
                    .and_then(|item| item.value.parse::<usize>().ok())
                else {
                    return;
                };
                let query = app
                    .picker
                    .as_ref()
                    .map(|picker| picker.query.clone())
                    .unwrap_or_default();
                app.pending_delete = None;
                app.remove_followup(index);
                let prefer = index.min(app.followups.len().saturating_sub(1));
                if let Err(error) = app.refresh_queue_picker(query, prefer) {
                    app.notice(error);
                } else {
                    app.notice(format!("removed queued message #{}", index + 1));
                }
            }
            _ => {}
        },
        KeyCode::Up => {
            if let Some(picker) = app.picker.as_mut() {
                picker.move_selection(-1);
            }
        }
        KeyCode::Down => {
            if let Some(picker) = app.picker.as_mut() {
                picker.move_selection(1);
            }
        }
        KeyCode::PageUp => {
            if let Some(picker) = app.picker.as_mut() {
                picker.move_selection(-10);
            }
        }
        KeyCode::PageDown => {
            if let Some(picker) = app.picker.as_mut() {
                picker.move_selection(10);
            }
        }
        KeyCode::Home => {
            if let Some(picker) = app.picker.as_mut() {
                picker.select_first();
            }
        }
        KeyCode::End => {
            if let Some(picker) = app.picker.as_mut() {
                picker.select_last();
            }
        }
        KeyCode::Backspace => {
            if let Some(picker) = app.picker.as_mut() {
                picker.backspace();
            }
        }
        KeyCode::Char(ch) if !ctrl && !alt => {
            if let Some(picker) = app.picker.as_mut() {
                picker.push_char(ch);
            }
        }
        _ => {}
    }
}

fn submit_slash(app: &mut App) {
    let Some(matches) = app.slash_palette() else {
        submit(app);
        return;
    };
    if matches.is_empty() {
        submit(app);
        return;
    }
    let index = app.slash_selected.min(matches.len() - 1);
    let command = matches[index];
    if command.takes_arg {
        app.complete_slash_command(command);
    } else {
        app.clear_composer();
        handle_command(app, &format!("/{}", command.name));
    }
}

fn submit(app: &mut App) {
    let text = app.composer_text().trim().to_string();
    let images = app.take_composer_images();
    if text.is_empty() && images.is_empty() {
        return;
    }
    app.clear_composer();
    if text.starts_with('/') {
        if !images.is_empty() {
            app.notice("slash commands cannot take images");
        }
        handle_command(app, &text);
        return;
    }
    if !text.is_empty() {
        app.record_history(&text);
    }
    if app.running.is_some() {
        app.followups.push(QueuedMessage { text, images });
        app.notice("queued follow-up for after the current turn (/queue to manage)");
    } else {
        start_turn(app, text, images);
    }
}

fn attach_image(app: &mut App, name: String, bytes: &[u8]) {
    match app.attach_image(name, bytes) {
        Ok(()) => app.notice(format!(
            "attached image {}/{} · Ctrl+V paste · Backspace removes",
            app.attachments.len(),
            dot_code_core::images::MAX_IMAGES
        )),
        Err(error) => app.notice(format!("image paste failed: {error}")),
    }
}

fn handle_pasted_text(app: &mut App, text: &str) {
    let files = clipboard::images_from_pasted_text(text);
    if !files.is_empty() {
        for (name, bytes) in files {
            attach_image(app, name, &bytes);
        }
        return;
    }
    app.insert_str(text);
}

fn paste_clipboard(app: &mut App) {
    match clipboard::read_clipboard_image() {
        Ok(Some((name, bytes))) => {
            attach_image(app, name, &bytes);
            return;
        }
        Ok(None) => {}
        Err(error) => app.notice(format!("clipboard image failed: {error}")),
    }
    if let Some(text) = clipboard::read_clipboard_text() {
        handle_pasted_text(app, &text);
    } else {
        app.notice("clipboard has no image or text");
    }
}

fn require_idle(app: &mut App) -> bool {
    if app.running.is_some() {
        app.notice("Wait for the current turn to finish (Esc/Ctrl+C cancels)");
        false
    } else if app.active.is_none() {
        app.notice("No active session");
        false
    } else {
        true
    }
}

fn resolve_session_id(app: &App, value: &str) -> Option<String> {
    if app.sessions.iter().any(|meta| meta.id == value) {
        return Some(value.to_string());
    }
    let matches: Vec<&String> = app
        .sessions
        .iter()
        .filter(|meta| meta.id.starts_with(value))
        .map(|meta| &meta.id)
        .collect();
    if matches.len() == 1 {
        Some(matches[0].clone())
    } else {
        None
    }
}

fn help_text() -> String {
    [
        "Commands (type / in the composer for the live palette):",
        "/help · show this help and key bindings",
        "/model · pick a magpie model (also F2)",
        "/effort · pick reasoning effort (also F3)",
        "/tool · pick code mode (also F4)",
        "/run <tool> <code> · run a cell directly in the live notebook",
        "/context · browse transcript items; Ctrl+D/Delete removes one",
        "/drop <n> · remove transcript item n · /restore · restore last_good.json",
        "/stats · open harness metrics overlay (/stats text prints summary)",
        "/find <text> · search transcript (Ctrl+F opens the search bar)",
        "/queue · manage queued follow-up messages (Enter edit, Alt+↑↓ reorder, Ctrl+Enter next, Delete remove)",
        "/peers · peers/events/messages/alerts overlay with filter and detail",
        "/plan <text> · publish outbox plan · /say <id> <text> · message a peer",
        "/sessions · manage saved sessions (archive/delete/resume)",
        "/resume · pick a non-archived session to resume (/resume <id> also works)",
        "/archive [id] · archive current or named session",
        "/unarchive <id> · show an archived session again",
        "/rm [id] · delete a session (no id opens the sessions picker; needs double confirm)",
        "/new [title] · start a new session · /rename <title> · rename current",
        "/refresh · refresh models, sessions, peers and context",
        "/quit · leave the TUI",
        "",
        "Keys: Enter send · Ctrl+J or Alt+Enter newline · Esc interrupt/clear",
        "      Up/Down/PageUp/PageDown scroll · Ctrl+End follow bottom · Ctrl+O expand work/activities/cells",
        "      Ctrl+V paste image/text · Backspace on empty input removes last image · Ctrl+U clear line · Ctrl+W delete word",
        "      Alt/Ctrl+↑↓ input history · Ctrl+F find · Ctrl+R reasoning",
        "      F2 model · F3 effort · F4 tool · F5 refresh",
        "      Ctrl+C cancel/clear · double Ctrl+C on empty input to quit · Ctrl+Q quit",
        "Mouse: click Worked/activity/cell headers to toggle · wheel scrolls transcript · click picker/overlay rows.",
        "Footer shows model, effort, mode, cwd and session; context %, cache and peers live in /stats and /peers.",
    ]
    .join("\n")
}

fn handle_command(app: &mut App, line: &str) {
    let body = line.trim_start_matches('/');
    let (command, rest) = match body.split_once(char::is_whitespace) {
        Some((command, rest)) => (command, rest.trim()),
        None => (body, ""),
    };
    match command {
        "help" | "?" => {
            app.items.push(Item::Notice(help_text()));
            app.auto_scroll = true;
        }
        "quit" | "exit" | "q" => {
            if let Some(running) = &app.running {
                running.cancel.cancel();
            }
            app.should_quit = true;
        }
        "new" => {
            if !require_idle(app) {
                return;
            }
            let cwd = app
                .info
                .as_ref()
                .map(|info| info.cwd.clone())
                .unwrap_or_else(|| app.cwd_for_new.clone());
            let current_model = app.current_model();
            let tool = app
                .info
                .as_ref()
                .map(|info| info.tool.clone())
                .unwrap_or_else(|| {
                    app.config
                        .tool
                        .clone()
                        .unwrap_or_else(|| "auto".to_string())
                });
            let title = (!rest.is_empty()).then_some(rest);
            let mut session = match Session::create(
                &app.home,
                &cwd,
                title,
                Some(&tool),
                current_model.as_deref(),
            ) {
                Ok(session) => session,
                Err(error) => {
                    app.notice(format!("cannot create session: {error}"));
                    return;
                }
            };
            if let Some(effort) = app.current_effort() {
                let _ = session.set_reasoning_effort(Some(&effort));
            }
            let runtime = match session.runtime(&app.extra_dirs) {
                Ok(runtime) => runtime,
                Err(error) => {
                    app.notice(format!("cannot start runtime: {error}"));
                    return;
                }
            };
            let peer = match session.open_peer(&app.home) {
                Ok(peer) => peer,
                Err(error) => {
                    app.notice(format!("cannot join peers: {error}"));
                    return;
                }
            };
            app.items.clear();
            if let Err(error) = app.install_session(
                Handle {
                    session,
                    runtime,
                    peer,
                },
                true,
            ) {
                app.notice(error);
            }
            app.notice(format!(
                "new session {}",
                app.info
                    .as_ref()
                    .map(|info| info.session_id.clone())
                    .unwrap_or_default()
            ));
        }
        "sessions" | "ls" => {
            if !require_idle(app) {
                return;
            }
            if let Err(error) = app.open_picker(PickerKind::Sessions) {
                app.notice(error);
            }
        }
        "resume" => {
            if !require_idle(app) {
                return;
            }
            if rest.is_empty() {
                if let Err(error) = app.open_picker(PickerKind::Session) {
                    app.notice(error);
                }
                return;
            }
            app.refresh_sessions();
            let Some(id) = resolve_session_id(app, rest) else {
                app.notice(format!("No unique session matches {rest:?}"));
                return;
            };
            let session = match Session::open(&app.home, &id) {
                Ok(session) => session,
                Err(error) => {
                    app.notice(format!("cannot open session: {error}"));
                    return;
                }
            };
            let runtime = match session.runtime(&app.extra_dirs) {
                Ok(runtime) => runtime,
                Err(error) => {
                    app.notice(format!("cannot start runtime: {error}"));
                    return;
                }
            };
            let peer = match session.open_peer(&app.home) {
                Ok(peer) => peer,
                Err(error) => {
                    app.notice(format!("cannot join peers: {error}"));
                    return;
                }
            };
            if let Err(error) = app.install_session(
                Handle {
                    session,
                    runtime,
                    peer,
                },
                true,
            ) {
                app.notice(error);
            } else {
                app.notice(format!("resumed {id}"));
            }
        }
        "rename" => {
            if !require_idle(app) {
                return;
            }
            if rest.is_empty() {
                app.notice("Usage: /rename <title>");
                return;
            }
            if let Some(handle) = app.active.as_mut() {
                match handle.session.set_title(rest) {
                    Ok(()) => {
                        app.sync_info_from_active();
                        app.refresh_sessions();
                        app.notice(format!("renamed to {rest}"));
                    }
                    Err(error) => app.notice(format!("rename failed: {error}")),
                }
            }
        }
        "rm" | "delete" => {
            if !require_idle(app) {
                return;
            }
            if rest.is_empty() {
                if let Err(error) = app.open_picker(PickerKind::Sessions) {
                    app.notice(error);
                } else {
                    app.notice("Select a session; press Ctrl+D or Delete twice to delete it");
                }
                return;
            }
            app.refresh_sessions();
            let Some(id) = resolve_session_id(app, rest) else {
                app.notice(format!("No unique session matches {rest:?}"));
                return;
            };
            match app.delete_session(&id) {
                Ok(message) => app.notice(message),
                Err(error) => app.notice(error),
            }
        }
        "archive" => {
            if !require_idle(app) {
                return;
            }
            let Some(info) = app.info.clone() else {
                app.notice("No active session");
                return;
            };
            let id = if rest.is_empty() {
                info.session_id
            } else {
                app.refresh_sessions();
                match resolve_session_id(app, rest) {
                    Some(id) => id,
                    None => {
                        app.notice(format!("No unique session matches {rest:?}"));
                        return;
                    }
                }
            };
            match app.archive_session(&id, true) {
                Ok(message) => app.notice(message),
                Err(error) => app.notice(error),
            }
        }
        "unarchive" => {
            if !require_idle(app) {
                return;
            }
            if rest.is_empty() {
                if let Err(error) = app.open_picker(PickerKind::Sessions) {
                    app.notice(error);
                } else {
                    app.notice("Select a session; Ctrl+A toggles archive/unarchive");
                }
                return;
            }
            app.refresh_sessions();
            let Some(id) = resolve_session_id(app, rest) else {
                app.notice(format!("No unique session matches {rest:?}"));
                return;
            };
            match app.archive_session(&id, false) {
                Ok(message) => app.notice(message),
                Err(error) => app.notice(error),
            }
        }
        "model" => {
            if rest.is_empty() || rest == "list" {
                if !require_idle(app) {
                    return;
                }
                if let Err(error) = app.open_picker(PickerKind::Model) {
                    app.notice(error);
                }
            } else if rest == "refresh" {
                app.refresh_models();
                match &app.model_error {
                    Some(error) => app.notice(error.clone()),
                    None => {
                        app.notice(format!("loaded {} models from magpie", app.models.len()));
                        if !require_idle(app) {
                            return;
                        }
                        if let Err(error) = app.open_picker(PickerKind::Model) {
                            app.notice(error);
                        }
                    }
                }
            } else {
                if !require_idle(app) {
                    return;
                }
                if app.models.is_empty() {
                    app.refresh_models();
                }
                if !app.models.is_empty() && !app.models.iter().any(|model| model.id == rest) {
                    app.notice(format!(
                        "Unknown model {rest}; press F2 or type /model to pick one"
                    ));
                    return;
                }
                match app.apply_picker_value(PickerKind::Model, rest) {
                    Ok(message) => app.notice(message),
                    Err(error) => app.notice(error),
                }
            }
        }
        "effort" => {
            let supported: Vec<String> = app
                .current_model_info()
                .and_then(|info| info.reasoning_efforts.clone())
                .filter(|levels| !levels.is_empty())
                .unwrap_or_else(|| {
                    vec![
                        "low".to_string(),
                        "medium".to_string(),
                        "high".to_string(),
                        "xhigh".to_string(),
                        "max".to_string(),
                    ]
                });
            if rest.is_empty() || rest == "list" {
                if !require_idle(app) {
                    return;
                }
                if let Err(error) = app.open_picker(PickerKind::Effort) {
                    app.notice(error);
                }
            } else {
                if !require_idle(app) {
                    return;
                }
                if !supported.iter().any(|level| level == rest) {
                    app.notice(format!(
                        "Unsupported effort {rest}; supported: {}",
                        supported.join(", ")
                    ));
                    return;
                }
                match app.apply_picker_value(PickerKind::Effort, rest) {
                    Ok(message) => app.notice(message),
                    Err(error) => app.notice(error),
                }
            }
        }
        "tool" => {
            if rest.is_empty() || rest == "list" {
                if !require_idle(app) {
                    return;
                }
                if let Err(error) = app.open_picker(PickerKind::Tool) {
                    app.notice(error);
                }
            } else {
                if !require_idle(app) {
                    return;
                }
                if rest != "auto" {
                    let exists = app
                        .active
                        .as_ref()
                        .is_some_and(|handle| handle.runtime.manifest(rest).is_some());
                    if !exists {
                        app.notice(format!("Unknown code mode {rest}; use /tool list"));
                        return;
                    }
                }
                match app.apply_picker_value(PickerKind::Tool, rest) {
                    Ok(message) => app.notice(message),
                    Err(error) => app.notice(error),
                }
            }
        }
        "context" => {
            if !require_idle(app) {
                return;
            }
            if let Err(error) = app.open_picker(PickerKind::Context) {
                app.notice(error);
            }
        }
        "drop" => {
            if !require_idle(app) {
                return;
            }
            match rest.parse::<usize>() {
                Ok(number) if number >= 1 => match app.drop_context_item(number - 1) {
                    Ok(()) => app.notice(format!("removed transcript item {number}")),
                    Err(error) => app.notice(format!("drop failed: {error}")),
                },
                _ => app.notice("Usage: /drop <1-based transcript item index>"),
            }
        }
        "clear" => {
            if !require_idle(app) {
                return;
            }
            match app.clear_context() {
                Ok(()) => app.notice("cleared transcript; context starts fresh"),
                Err(error) => app.notice(format!("clear failed: {error}")),
            }
        }
        "restore" => {
            if !require_idle(app) {
                return;
            }
            match app.restore_context() {
                Ok(()) => app.notice("restored transcript.json from last_good.json"),
                Err(error) => app.notice(format!("restore failed: {error}")),
            }
        }
        "run" => {
            if !require_idle(app) {
                return;
            }
            let (tool, code) = match rest.split_once(char::is_whitespace) {
                Some((tool, code)) => (tool, code.trim()),
                None => {
                    app.notice("Usage: /run <tool> <code>");
                    return;
                }
            };
            if code.is_empty() {
                app.notice("Usage: /run <tool> <code>");
                return;
            }
            let Some(handle) = app.active.as_mut() else {
                return;
            };
            if handle.runtime.manifest(tool).is_none() {
                app.notice(format!("Unknown code mode {tool}"));
                return;
            }
            let args = CellArgs {
                action: CellAction::Eval,
                code: code.to_string(),
                description: "user cell".to_string(),
                editing: Vec::new(),
                timeout_s: None,
            };
            let outcome = handle.runtime.execute(tool, &args);
            handle.session.journal(serde_json::json!({
                "event": "user_cell",
                "tool": tool,
                "status": outcome.status,
                "duration_ms": outcome.duration_ms,
            }));
            let output_preview = if outcome.output.chars().count() > 4000 {
                let mut preview: String = outcome.output.chars().take(4000).collect();
                preview.push_str("\n[truncated]");
                preview
            } else {
                outcome.output.clone()
            };
            app.items.push(Item::Cell(CellView {
                call_id: format!("user-{}", app.tick),
                tool: tool.to_string(),
                action: "eval".to_string(),
                description: "user cell".to_string(),
                code: code.to_string(),
                editing: Vec::new(),
                edits: Vec::new(),
                running: false,
                status: outcome.status,
                output: output_preview,
                output_path: outcome.output_path.display().to_string(),
                duration_ms: outcome.duration_ms,
                bindings: outcome.bindings,
                table: outcome.table,
                conflict: false,
                expanded: true,
                output_expanded: false,
                expanded_diffs: Default::default(),
            }));
            app.auto_scroll = true;
            app.notice(format!(
                "user cell {tool} finished with status {}",
                outcome.status
            ));
        }
        "stats" => {
            if rest.trim() == "text" {
                let Some(info) = app.info.as_ref() else {
                    app.notice("No active session");
                    return;
                };
                let records = read_session_metrics(&info.dir);
                if records.is_empty() {
                    app.notice("No harness metrics recorded yet for this session");
                } else {
                    let summary = format_summary(&aggregate(&records));
                    app.items.push(Item::Notice(summary));
                    app.auto_scroll = true;
                }
            } else if let Err(error) = app.open_stats_overlay() {
                app.notice(error);
            }
        }
        "find" => {
            app.search_open(rest.trim());
        }
        "queue" => {
            if let Err(error) = app.open_picker(PickerKind::Queue) {
                app.notice(error);
            }
        }
        "peers" => {
            if let Err(error) = app.open_peers_overlay() {
                app.notice(error);
            }
        }
        "plan" | "outbox" => {
            if !require_idle(app) {
                return;
            }
            let Some(handle) = app.active.as_mut() else {
                return;
            };
            match handle.peer.write_plan(rest) {
                Ok(()) => {
                    app.notice("updated outbox plan");
                    app.refresh_peers();
                }
                Err(error) => app.notice(format!("plan update failed: {error}")),
            }
        }
        "say" => {
            let Some(info) = app.info.clone() else {
                app.notice("No active session");
                return;
            };
            let (to, text) = match rest.split_once(char::is_whitespace) {
                Some((to, text)) => (to.trim(), text.trim()),
                None => {
                    app.notice("Usage: /say <session-id or prefix> <text>");
                    return;
                }
            };
            if text.is_empty() {
                app.notice("Usage: /say <session-id or prefix> <text>");
                return;
            }
            app.refresh_sessions();
            let target = resolve_session_id(app, to).unwrap_or_else(|| to.to_string());
            match dot_code_peering::send_message(
                app.home.root(),
                &info.cwd,
                &info.session_id,
                &target,
                text,
            ) {
                Ok(()) => app.notice(format!("message sent to {target}")),
                Err(error) => app.notice(format!("send failed: {error}")),
            }
        }
        "refresh" => {
            app.refresh_models();
            app.refresh_peers();
            app.refresh_sessions();
            app.refresh_context();
            app.notice("refreshed models, peers and sessions");
        }
        other => app.notice(format!("Unknown command /{other}; try /help")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ghostty_and_kitty_env_hints_request_kitty_graphics() {
        assert!(kitty_graphics_hint("ghostty", "xterm-256color", false));
        assert!(kitty_graphics_hint("kitty", "xterm-256color", false));
        assert!(kitty_graphics_hint("", "xterm-kitty", false));
        assert!(kitty_graphics_hint("", "xterm-ghostty", false));
        assert!(kitty_graphics_hint("", "xterm-256color", true));
        assert!(!kitty_graphics_hint("", "xterm-256color", false));
        assert!(!kitty_graphics_hint("wezterm", "xterm-256color", false));
    }
}

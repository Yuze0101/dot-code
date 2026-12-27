mod clipboard;
mod commands;
mod markdown;
mod render;
mod state;
mod welcome;
mod widgets;

#[cfg(test)]
use crate::core::cancel::CancelToken;
use crate::core::images::{ImageSummary, PreparedImage};
use crate::core::steer::SteerMessage;
#[cfg(test)]
use crate::core::steer::SteerQueue;
use crate::host::{Config, Home, Session};
use crate::tui::commands::handle_command;
#[cfg(test)]
use crate::tui::state::RunningState;
use crate::tui::state::{
    App, ClickAction, ComposerImage, Handle, Item, PickerKind, QueuedMessage, Selection, TuiMessage,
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
        #[cfg(unix)]
        let _ = execute!(io::stdout(), crossterm::event::PopKeyboardEnhancementFlags);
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
        Some(id) => {
            let full = crate::host::session::resolve_session_id(&home, id)?;
            Session::open(&home, &full)?
        }
        None => Session::open_or_create_for_workspace(
            &home,
            &cwd,
            None,
            options.tool.as_deref().or(config.tool.as_deref()),
            options.model.as_deref(),
        )?,
    };
    if let Some(tool) = &options.tool {
        session.set_tool(tool)?;
    }
    if let Some(model) = &options.model {
        session.set_model(Some(model))?;
    }
    if options.name.is_some() || options.role.is_some() {
        session.set_identity(options.name.as_deref(), options.role.as_deref())?;
    }
    if let Some(effort) = &options.effort {
        session.set_reasoning_effort(Some(effort))?;
    }
    let mode_warnings = crate::host::available_modes(&options.extra_dirs).warnings;
    let runtime = session.runtime(&options.extra_dirs)?;
    let peer = session.open_peer(&home)?;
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
    spawn_update_check(&app);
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
        #[cfg(unix)]
        {
            use crossterm::event::{KeyboardEnhancementFlags, PushKeyboardEnhancementFlags};
            let _ = execute!(
                stdout,
                PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
            );
        }
        let _guard = TermGuard;
        let backend = CrosstermBackend::new(stdout);
        let mut terminal = Terminal::new(backend)?;
        // Fullscreen viewport starts on a fresh alternate screen. Ratatui's
        // `Terminal::clear` queries ESC[6n first, which aborts startup on PTYs
        // and multiplexers that do not answer cursor-position reports.
        let result = event_loop(&mut terminal, &mut app, rx);
        drop(terminal);
        result
    };
    let resume_session_id = current_session_id(&app);
    if !resume_session_id.is_empty() {
        println!();
        println!("To continue this session, run:");
        println!("  dot-code tui --session {resume_session_id}");
    }
    result
}

fn current_session_id(app: &App) -> String {
    app.info
        .as_ref()
        .map(|info| info.session_id.clone())
        .unwrap_or_default()
}

fn spawn_update_check(app: &App) {
    let home = app.home.clone();
    let config = app.config.clone();
    let tx = app.tx.clone();
    thread::spawn(move || {
        if let Some(status) = crate::host::update::check_for_update(&home, &config) {
            let _ = tx.send(TuiMessage::UpdateAvailable {
                version: status.latest,
            });
        }
    });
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
    drain_terminal_replies();
    picker
}

/// Terminals answer the capability query with several sequences at once, but
/// `ratatui-image` stops reading as soon as it sees the `ESC[5n` status reply. Replies that
/// arrive after it (kitty `ESC_Gi=31;OK ESC\\`, device attributes, cell size) stay queued on
/// the tty and the event loop would parse them as typed keys (they appeared in the composer as
/// `_Gi=31;OK\\`). Drain them before the event loop starts reading.
#[cfg(unix)]
fn drain_terminal_replies() {
    let deadline = Instant::now() + Duration::from_millis(250);
    let mut buf = [0u8; 256];
    let mut read_any = false;
    loop {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        // Late kitty replies can trail the status reply by tens of ms; after the first
        // read only look for trailing bytes.
        let wait = if read_any { 20 } else { 120 };
        let wait = (deadline - now).as_millis().min(wait) as i32;
        let mut fd = libc::pollfd {
            fd: libc::STDIN_FILENO,
            events: libc::POLLIN,
            revents: 0,
        };
        let ready = unsafe { libc::poll(&mut fd, 1, wait) };
        if ready <= 0 || fd.revents & libc::POLLIN == 0 {
            break;
        }
        let count = unsafe {
            libc::read(
                libc::STDIN_FILENO,
                buf.as_mut_ptr().cast::<libc::c_void>(),
                buf.len(),
            )
        };
        if count <= 0 {
            break;
        }
        read_any = true;
    }
}

#[cfg(not(unix))]
fn drain_terminal_replies() {}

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

fn is_stream_delta(message: &TuiMessage) -> bool {
    matches!(
        message,
        TuiMessage::Agent(
            crate::core::agent::AgentEvent::TextDelta { .. }
                | crate::core::agent::AgentEvent::ReasoningDelta { .. }
        )
    )
}

fn flush_stream_deltas(app: &mut App, pending: &mut Vec<TuiMessage>) {
    for message in pending.drain(..) {
        handle_message(app, message);
    }
}

fn event_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
    rx: std::sync::mpsc::Receiver<TuiMessage>,
) -> Result<()> {
    let mut dirty = true;
    let mut last_tick = Instant::now();
    // Streaming deltas are coalesced and applied on the draw tick: re-rendering
    // the active turn on every token made wheel scrolling while thinking janky.
    let mut pending_stream: Vec<TuiMessage> = Vec::new();
    // Paint the welcome first so the capability query and its reply-drain window are not
    // visible as startup latency.
    terminal.draw(|frame| render::draw(frame, app))?;
    dirty = false;
    app.composer.image_picker = detect_image_picker();
    drain_terminal_replies();
    loop {
        while let Ok(message) = rx.try_recv() {
            if is_stream_delta(&message) {
                pending_stream.push(message);
            } else {
                flush_stream_deltas(app, &mut pending_stream);
                handle_message(app, message);
                dirty = true;
            }
        }
        if app.last_peer_refresh.elapsed() > Duration::from_millis(500) {
            if app.refresh_peers() {
                dirty = true;
            }
        }
        if app.last_jobs_refresh.elapsed() > Duration::from_millis(500) {
            app.last_jobs_refresh = Instant::now();
            let panel_changed = app.refresh_jobs_panel();
            let overlay_changed = app.refresh_jobs_overlay();
            if panel_changed || overlay_changed {
                dirty = true;
            }
        }
        let can_wake = app.running.is_none()
            && app.active.is_some()
            && app.picker.is_none()
            && app.active_overlay().is_none()
            && app.search.is_none()
            && !app.should_quit;
        if can_wake && app.last_wake_check.elapsed() > Duration::from_millis(250) {
            app.last_wake_check = Instant::now();
            if let Some(message) = app.next_peer_wake() {
                let from = crate::tui::state::peer_message_label(&message);
                let agent_text = format!("[peer message from {from}]\n{}", message.text);
                app.notice(format!("peer message from {from} · starting next turn"));
                start_turn_with_item(app, agent_text, None, Vec::new(), Vec::new(), Vec::new());
                dirty = true;
            }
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
            if !pending_stream.is_empty()
                || app.running.is_some()
                || notice_expired
                || welcome_animating
            {
                flush_stream_deltas(app, &mut pending_stream);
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
                    let previous = hover_target(app, app.pointer.hover);
                    handle_mouse(app, mouse);
                    let current = hover_target(app, app.pointer.hover);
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

/// A cancelled turn that never ran a tool has had its user message removed
/// from the transcript by the agent. Drop the matching UI items and put the
/// message back into the composer.
fn rewind_cancelled_submission(app: &mut App) -> bool {
    let Some(submission) = app.turn_submission.take() else {
        return false;
    };
    if !submission.displayed {
        return false;
    }
    if let Some(user_index) = app
        .items
        .iter()
        .rposition(|item| matches!(item, Item::User { text, .. } if *text == submission.text))
    {
        // Remove the turn item created for this submission (immediately after
        // the user bubble), never an earlier completed turn.
        let turn_index = app.items[user_index + 1..]
            .iter()
            .position(|item| matches!(item, Item::Turn(_)))
            .map(|offset| user_index + 1 + offset);
        if let Some(index) = turn_index {
            app.items.remove(index);
        }
        app.items.remove(user_index);
    }
    let restored_text = submission.text.clone();
    app.restore_turn_submission(submission);
    app.view.auto_scroll = true;
    app.notice(format!(
        "turn cancelled · message returned to composer: {restored_text}"
    ));
    true
}

fn handle_message(app: &mut App, message: TuiMessage) {
    match message {
        TuiMessage::Agent(event) => app.apply_event(event),
        TuiMessage::Done { handle, result } => {
            let running = app.running.take();
            let pending_steers = running
                .and_then(|running| running.steer)
                .map(|steer| steer.drain())
                .unwrap_or_default();
            let status = match &result {
                Ok(outcome) if outcome.cancelled => "cancelled",
                Ok(_) => "completed",
                Err(_) => "error",
            };
            let rewound = matches!(
                &result,
                Ok(outcome) if outcome.cancelled && outcome.rewound_user_message
            );
            if rewound && rewind_cancelled_submission(app) {
                // handled by helper
            } else {
                app.turn_submission = None;
            }
            app.token_rate.end_request();
            app.finish_active_turn(status);
            let handle = *handle;
            if let Err(error) = app.install_session(handle, false) {
                app.notice(format!("failed to restore session: {error}"));
            }
            match result {
                Ok(outcome) => {
                    if outcome.cancelled {
                        app.status = "cancelled".to_string();
                        if !rewound {
                            app.notice("turn cancelled");
                        }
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
            app.refresh_peers();
            if let Some(first) = pending_steers.first().cloned() {
                let rest = pending_steers[1..].to_vec();
                let images: Vec<ComposerImage> = first
                    .images
                    .iter()
                    .enumerate()
                    .map(|(index, image)| ComposerImage {
                        id: index as u64 + 1,
                        name: format!("image-{}", index + 1),
                        prepared: image.clone(),
                    })
                    .collect();
                start_turn_prepared(app, first.text, images, rest);
            } else if let Some(next) = app.followups.first().cloned() {
                app.followups.remove(0);
                start_turn(app, next.text, next.images);
            }
        }
        TuiMessage::UpdateAvailable { version } => {
            let display = if version.starts_with('v') {
                version
            } else {
                format!("v{version}")
            };
            app.update_available = Some(display.clone());
            app.notice(format!(
                "update available: {display} (current v{}) — npm install -g dot-code-cli · cargo install dot-code-cli",
                env!("CARGO_PKG_VERSION")
            ));
        }
        TuiMessage::UserCell { handle, cell } => {
            app.running = None;
            app.status = "idle".to_string();
            let tool = cell.tool.clone();
            let status = cell.status;
            let call_id = cell.call_id.clone();
            let index = app.items.iter().rposition(
                |item| matches!(item, Item::Cell(existing) if existing.call_id == call_id),
            );
            if let Some(index) = index {
                app.items[index] = Item::Cell(*cell);
            } else {
                app.items.push(Item::Cell(*cell));
            }
            if let Err(error) = app.install_session(*handle, false) {
                app.notice(format!("failed to restore session: {error}"));
            }
            app.view.auto_scroll = true;
            if status == 130 {
                app.notice(format!("user cell {tool} cancelled"));
            } else {
                app.notice(format!("user cell {tool} finished with status {status}"));
            }
            app.refresh_peers();
            if let Some(next) = app.followups.first().cloned() {
                app.followups.remove(0);
                start_turn(app, next.text, next.images);
            }
        }
    }
}

fn start_turn(app: &mut App, text: String, images: Vec<ComposerImage>) {
    app.peer_inbox.reset_wake_budget();
    start_turn_prepared(app, text, images, Vec::new());
}

fn start_turn_prepared(
    app: &mut App,
    text: String,
    images: Vec<ComposerImage>,
    pending_steers: Vec<SteerMessage>,
) {
    let summaries: Vec<ImageSummary> = images.iter().map(ComposerImage::summary).collect();
    let prepared: Vec<PreparedImage> = images.iter().map(|image| image.prepared.clone()).collect();
    let display = Item::User {
        text: text.clone(),
        images: summaries,
    };
    start_turn_with_item(app, text, Some(display), prepared, pending_steers, images);
}

fn start_turn_with_item(
    app: &mut App,
    text: String,
    display: Option<Item>,
    run_images: Vec<PreparedImage>,
    pending_steers: Vec<SteerMessage>,
    submission_images: Vec<ComposerImage>,
) {
    let Some(handle) = app.active.take() else {
        app.notice("No active session");
        return;
    };
    let queued: Vec<SteerMessage> = app
        .followups
        .iter()
        .map(QueuedMessage::to_steer_message)
        .collect();
    if let Some(item) = display {
        app.items.push(item);
        app.turn_submission = Some(crate::tui::state::TurnSubmission {
            text: text.clone(),
            images: submission_images,
            displayed: true,
        });
    } else {
        app.turn_submission = None;
    }
    app.view.auto_scroll = true;
    app.status = "thinking".to_string();
    app.ticket = 0;
    app.begin_turn_usage();
    let task = crate::runtime::spawn_turn(
        handle,
        app.home.clone(),
        app.config.clone(),
        text,
        run_images,
        pending_steers,
        queued,
        app.tx.clone(),
    );
    app.running = Some(task);
}

fn click_action_at(app: &App, column: u16, row: u16) -> Option<ClickAction> {
    app.view
        .click_regions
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
        ClickAction::OpenJobsOverlay(job_id) => {
            if let Err(error) = app.open_jobs_overlay_select(job_id) {
                app.notice(error);
            }
        }
    }
}

fn handle_mouse(app: &mut App, mouse: MouseEvent) {
    app.pointer.hover = Some((mouse.column, mouse.row));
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
                app.pointer.pending_click = None;
                app.pointer.drag_start = None;
                app.pointer.range = None;
                return;
            }
            app.pointer.pending_click = action;
            app.pointer.drag_start = Some((mouse.column, mouse.row));
            app.pointer.range = None;
        }
        MouseEventKind::Drag(MouseButton::Left) => {
            if let Some(anchor) = app.pointer.drag_start {
                app.pointer.range = Some(Selection {
                    anchor,
                    cursor: (mouse.column, mouse.row),
                });
            }
        }
        MouseEventKind::Up(MouseButton::Left) => {
            let Some(anchor) = app.pointer.drag_start.take() else {
                return;
            };
            let pending = app.pointer.pending_click.take();
            // The terminal may coalesce a fast drag so no Drag event arrives;
            // always compare the release position too, and prefer it when it
            // moved past the last drag sample.
            let previous = app.pointer.range.take();
            let release = (mouse.column, mouse.row);
            let cursor = if release != anchor {
                release
            } else if let Some(selection) = previous.filter(|s| s.anchor != s.cursor) {
                selection.cursor
            } else {
                anchor
            };
            if cursor != anchor {
                app.pointer.range = Some(Selection { anchor, cursor });
                let text = clipboard::selection_text(&app.view.screen_cells, anchor, cursor);
                if text.trim().is_empty() {
                    app.pointer.range = None;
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
                app.pointer.range = None;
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
    let interrupt =
        matches!(key.code, KeyCode::Esc) || (ctrl && matches!(key.code, KeyCode::Char('c')));
    if app.running.is_some() && interrupt && !alt {
        app.pointer.range = None;
        if let Some(running) = &app.running {
            running.cancel.cancel();
        }
        app.notice("cancelling…");
        return Ok(());
    }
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
            } else if !app.composer.pieces.is_empty() || !app.composer.attachments.is_empty() {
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
        KeyCode::Enter
            if ctrl
                && !alt
                && app
                    .running
                    .as_ref()
                    .is_some_and(|running| running.steer.is_some()) =>
        {
            if !app.composer_text().trim().is_empty() || !app.composer.attachments.is_empty() {
                steer_composer_now(app);
            } else if !app.followups.is_empty() {
                send_queued_as_steer(app, 0);
            } else {
                app.insert_char('\n');
            }
        }
        KeyCode::Enter
            if alt
                && !ctrl
                && app
                    .running
                    .as_ref()
                    .is_some_and(|running| running.steer.is_some())
                && (!app.composer_text().trim().is_empty()
                    || !app.composer.attachments.is_empty()
                    || !app.followups.is_empty()) =>
        {
            if !app.composer_text().trim().is_empty() || !app.composer.attachments.is_empty() {
                steer_composer_now(app);
            } else {
                send_queued_as_steer(app, 0);
            }
        }
        KeyCode::Enter if ctrl || alt || key.modifiers.contains(KeyModifiers::SHIFT) => {
            app.insert_char('\n')
        }
        KeyCode::Enter => {
            if app.composer_text().trim().is_empty()
                && app.composer.attachments.is_empty()
                && !app.followups.is_empty()
                && app
                    .running
                    .as_ref()
                    .is_some_and(|running| running.steer.is_some())
            {
                send_queued_as_steer(app, 0);
            } else {
                submit(app);
            }
        }
        KeyCode::Backspace => app.backspace(),
        KeyCode::Delete => app.delete(),
        KeyCode::Left
            if key.modifiers.contains(KeyModifiers::SHIFT)
                && !ctrl
                && !alt
                && !app.followups.is_empty() =>
        {
            edit_last_queued(app);
        }
        KeyCode::Left => app.move_left(),
        KeyCode::Right => app.move_right(),
        KeyCode::Home => app.composer.cursor = 0,
        KeyCode::End if ctrl => app.follow_bottom(),
        KeyCode::End => app.composer.cursor = app.composer.pieces.len(),
        KeyCode::Char(c) if !ctrl => app.insert_char(c),
        KeyCode::Esc => {
            if app.pointer.range.is_some() {
                app.pointer.range = None;
            } else if let Some(running) = &app.running {
                running.cancel.cancel();
                app.notice("cancelling turn…");
            } else if !app.composer.pieces.is_empty() || !app.composer.attachments.is_empty() {
                app.clear_composer();
            }
        }
        KeyCode::Up if alt && !ctrl && !app.followups.is_empty() => {
            edit_last_queued(app);
        }
        KeyCode::Up if alt || ctrl => app.history_prev(),
        KeyCode::Down if alt || ctrl => app.history_next(),
        KeyCode::Up
            if !alt
                && !ctrl
                && (app.composer.history_index.is_some()
                    || (app.composer_text().trim().is_empty()
                        && !app.composer.history.is_empty())) =>
        {
            app.history_prev();
        }
        KeyCode::Down if !alt && !ctrl && app.composer.history_index.is_some() => {
            app.history_next();
        }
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
    let jobs_overlay = app.jobs_overlay.is_some();
    if jobs_overlay
        && (matches!(key.code, KeyCode::Delete) || (ctrl && matches!(key.code, KeyCode::Char('d'))))
    {
        app.cancel_selected_job();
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
    if matches!(kind, PickerKind::Context) {
        return;
    }
    if kind == PickerKind::Queue {
        if let Some(item) = picker.selected_item()
            && let Ok(index) = item.value.parse::<usize>()
            && let Some(draft) = remove_followup_at(app, index)
        {
            app.set_composer_draft(&draft.text, draft.images);
            app.notice(format!(
                "editing queued message #{} in composer (Ctrl+Enter steers now)",
                index + 1
            ));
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
    let moved_id = app
        .followups
        .get(index.min(app.followups.len().saturating_sub(1)))
        .map(|queued| queued.id);
    let target = app.move_followup(index, delta);
    if let (Some(id), Some(queue)) = (
        moved_id,
        app.running
            .as_ref()
            .and_then(|running| running.queue.clone()),
    ) {
        queue.move_id(id, delta);
    }
    if let Err(error) = app.refresh_queue_picker(query, target) {
        app.notice(error);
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
        KeyCode::Enter if (ctrl || alt) && kind == Some(PickerKind::Queue) => {
            let Some(index) = app
                .picker
                .as_ref()
                .and_then(|picker| picker.selected_item())
                .and_then(|item| item.value.parse::<usize>().ok())
            else {
                return;
            };
            if send_queued_as_steer(app, index) {
                let query = app
                    .picker
                    .as_ref()
                    .map(|picker| picker.query.clone())
                    .unwrap_or_default();
                let prefer = index.min(app.followups.len().saturating_sub(1));
                if let Err(error) = app.refresh_queue_picker(query, prefer) {
                    app.picker = None;
                    app.notice(error);
                }
            } else {
                app.notice("No running turn to steer");
            }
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
                remove_followup_at(app, index);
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
        enqueue_followup(app, text, images);
        app.notice(
            "queued follow-up for the next tool call (Ctrl+Enter steers now; /queue manages)",
        );
    } else {
        start_turn(app, text, images);
    }
}

fn enqueue_followup(app: &mut App, text: String, images: Vec<ComposerImage>) {
    app.next_queued_id = app.next_queued_id.wrapping_add(1).max(1);
    let message = QueuedMessage {
        id: app.next_queued_id,
        text,
        images,
    };
    if let Some(queue) = app
        .running
        .as_ref()
        .and_then(|running| running.queue.clone())
    {
        queue.push(message.to_steer_message());
    }
    app.followups.push(message);
}

fn remove_followup_at(app: &mut App, index: usize) -> Option<QueuedMessage> {
    let removed = app.remove_followup(index)?;
    if let Some(queue) = app
        .running
        .as_ref()
        .and_then(|running| running.queue.clone())
    {
        queue.remove_id(removed.id);
    }
    Some(removed)
}

fn edit_last_queued(app: &mut App) -> bool {
    let Some(index) = app.followups.len().checked_sub(1) else {
        return false;
    };
    let Some(draft) = remove_followup_at(app, index) else {
        return false;
    };
    app.set_composer_draft(&draft.text, draft.images);
    app.notice(format!(
        "queued message #{} recalled into composer (withdrawn from queue)",
        index + 1
    ));
    true
}

fn send_queued_as_steer(app: &mut App, index: usize) -> bool {
    let Some(steer) = app
        .running
        .as_ref()
        .and_then(|running| running.steer.clone())
    else {
        return false;
    };
    let Some(queued) = remove_followup_at(app, index) else {
        return false;
    };
    let prepared: Vec<PreparedImage> = queued
        .images
        .into_iter()
        .map(|image| image.prepared)
        .collect();
    steer.push(SteerMessage {
        id: None,
        text: queued.text,
        images: prepared,
    });
    app.notice(format!(
        "queued message #{} sent now (steered into the running turn)",
        index + 1
    ));
    true
}

fn steer_composer_now(app: &mut App) {
    let text = app.composer_text().trim().to_string();
    let images = app.take_composer_images();
    if text.is_empty() && images.is_empty() {
        return;
    }
    app.clear_composer();
    if !text.is_empty() {
        app.record_history(&text);
    }
    let Some(steer) = app
        .running
        .as_ref()
        .and_then(|running| running.steer.clone())
    else {
        return;
    };
    let prepared: Vec<PreparedImage> = images.into_iter().map(|image| image.prepared).collect();
    steer.push(SteerMessage {
        id: None,
        text,
        images: prepared,
    });
    app.notice("draft sent now (steered into the running turn)");
}

fn attach_image(app: &mut App, name: String, bytes: &[u8]) {
    match app.attach_image(name, bytes) {
        Ok(()) => app.notice(format!(
            "attached image {}/{} · Ctrl+V paste · Backspace removes",
            app.composer.attachments.len(),
            crate::core::images::MAX_IMAGES
        )),
        Err(error) => app.notice(format!("image paste failed: {error}")),
    }
}

fn handle_pasted_text(app: &mut App, text: &str) {
    if let Some(files) = clipboard::pasted_files(text) {
        let mut attached_files = 0usize;
        let mut attached_images = 0usize;
        for file in files {
            match file {
                clipboard::PastedFile::Image { name, bytes } => {
                    attach_image(app, name, &bytes);
                    attached_images += 1;
                }
                clipboard::PastedFile::File { path, .. } => {
                    app.attach_file(path);
                    attached_files += 1;
                }
            }
        }
        if attached_files > 0 {
            let suffix = if attached_files == 1 { "" } else { "s" };
            let detail = if attached_images > 0 {
                format!(
                    " and {attached_images} image{}",
                    if attached_images == 1 { "" } else { "s" }
                )
            } else {
                String::new()
            };
            app.notice(format!(
                "attached {attached_files} file{suffix}{detail} · Backspace removes the last token"
            ));
        }
        return;
    }
    if app.insert_pasted_text(text) {
        app.notice(format!(
            "pasted {} chars as a [Block] token · Backspace removes it",
            text.chars().count()
        ));
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_submission_returns_to_composer_and_removes_items() {
        let (tx, _rx) = channel();
        let mut app = App::new(
            Home::at("/tmp/unused-dot-code-home"),
            Config::default(),
            Vec::new(),
            tx,
            PathBuf::from("/tmp"),
        );
        app.items.push(Item::User {
            text: "draft".into(),
            images: Vec::new(),
        });
        app.items.push(Item::User {
            text: "my message".into(),
            images: Vec::new(),
        });
        app.items
            .push(Item::Turn(crate::tui::state::TurnView::new(0, false)));
        app.turn_submission = Some(crate::tui::state::TurnSubmission {
            text: "my message".into(),
            images: Vec::new(),
            displayed: true,
        });
        assert!(rewind_cancelled_submission(&mut app));
        assert_eq!(app.composer_text(), "my message");
        assert!(app.turn_submission.is_none());
        assert_eq!(app.items.len(), 1, "only the earlier user item remains");
    }

    #[test]
    fn plain_up_down_recalls_history_from_an_empty_composer() {
        let (tx, _rx) = channel();
        let mut app = App::new(
            Home::at("/tmp/unused-dot-code-home"),
            Config::default(),
            Vec::new(),
            tx,
            PathBuf::from("/tmp"),
        );
        app.record_history("first prompt");
        app.record_history("second prompt");
        handle_key(&mut app, KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)).unwrap();
        assert_eq!(app.composer_text(), "second prompt");
        handle_key(&mut app, KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)).unwrap();
        assert_eq!(app.composer_text(), "first prompt");
        handle_key(&mut app, KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)).unwrap();
        assert_eq!(app.composer_text(), "second prompt");
        handle_key(&mut app, KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)).unwrap();
        assert_eq!(app.composer_text(), "");
    }

    #[test]
    fn esc_cancels_running_turn_before_selection_and_slash_palette() {
        let (tx, _rx) = channel();
        let mut app = App::new(
            Home::at("/tmp/unused-dot-code-home"),
            Config::default(),
            Vec::new(),
            tx,
            PathBuf::from("/tmp"),
        );
        let cancel = CancelToken::new();
        app.running = Some(RunningState {
            cancel: cancel.clone(),
            steer: None,
            queue: None,
            started: Instant::now(),
            _join: thread::spawn(|| {}),
        });
        app.pointer.range = Some(Selection {
            anchor: (0, 0),
            cursor: (4, 0),
        });
        app.insert_str("/");
        handle_key(&mut app, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)).unwrap();
        assert!(cancel.is_cancelled());
        assert!(app.pointer.range.is_none());
    }

    #[test]
    fn ctrl_enter_steers_queued_or_draft_while_up_recalls_history() {
        let (tx, _rx) = channel();
        let mut app = App::new(
            Home::at("/tmp/unused-dot-code-home"),
            Config::default(),
            Vec::new(),
            tx,
            PathBuf::from("/tmp"),
        );
        let steer = SteerQueue::new();
        let queue = SteerQueue::new();
        app.running = Some(RunningState {
            cancel: CancelToken::new(),
            steer: Some(steer.clone()),
            queue: Some(queue.clone()),
            started: Instant::now(),
            _join: thread::spawn(|| {}),
        });
        app.record_history("old prompt");
        app.insert_str("queue me");
        submit(&mut app);
        assert_eq!(app.followups.len(), 1);
        assert!(steer.is_empty());
        assert_eq!(queue.len(), 1);

        // Up recalls input history; it no longer consumes the queued follow-up.
        handle_key(&mut app, KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)).unwrap();
        assert_eq!(app.composer_text(), "queue me");
        assert_eq!(app.followups.len(), 1);
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        )
        .unwrap();
        assert_eq!(app.composer_text(), "");

        // Ctrl+Enter on an empty composer sends the next queued message now as steer.
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL),
        )
        .unwrap();
        let messages = steer.drain();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].text, "queue me");
        assert!(app.followups.is_empty());
        assert!(queue.is_empty());

        // Ctrl+Enter with a draft steers the draft immediately.
        app.insert_str("draft steer");
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL),
        )
        .unwrap();
        let messages = steer.drain();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].text, "draft steer");
        assert_eq!(app.composer_text(), "");
    }

    #[test]
    fn queued_messages_can_be_withdrawn_with_codex_shortcuts() {
        let (tx, _rx) = channel();
        let mut app = App::new(
            Home::at("/tmp/unused-dot-code-home"),
            Config::default(),
            Vec::new(),
            tx,
            PathBuf::from("/tmp"),
        );
        let steer = SteerQueue::new();
        let queue = SteerQueue::new();
        app.running = Some(RunningState {
            cancel: CancelToken::new(),
            steer: Some(steer.clone()),
            queue: Some(queue.clone()),
            started: Instant::now(),
            _join: thread::spawn(|| {}),
        });
        app.insert_str("first queued");
        submit(&mut app);
        app.insert_str("second queued");
        submit(&mut app);
        assert_eq!(app.followups.len(), 2);
        assert_eq!(queue.len(), 2);

        handle_key(&mut app, KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT)).unwrap();
        assert_eq!(app.composer_text(), "second queued");
        assert_eq!(app.followups.len(), 1);
        assert_eq!(queue.len(), 1);

        app.clear_composer();
        handle_key(&mut app, KeyEvent::new(KeyCode::Up, KeyModifiers::ALT)).unwrap();
        assert_eq!(app.composer_text(), "first queued");
        assert!(app.followups.is_empty());
        assert!(queue.is_empty());
        assert!(steer.is_empty());
    }

    #[test]
    fn alt_enter_steers_draft_and_queued_without_keyboard_protocol() {
        let (tx, _rx) = channel();
        let mut app = App::new(
            Home::at("/tmp/unused-dot-code-home"),
            Config::default(),
            Vec::new(),
            tx,
            PathBuf::from("/tmp"),
        );
        let steer = SteerQueue::new();
        let queue = SteerQueue::new();
        app.running = Some(RunningState {
            cancel: CancelToken::new(),
            steer: Some(steer.clone()),
            queue: Some(queue.clone()),
            started: Instant::now(),
            _join: thread::spawn(|| {}),
        });
        app.insert_str("draft alt steer");
        handle_key(&mut app, KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT)).unwrap();
        let messages = steer.drain();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].text, "draft alt steer");
        assert_eq!(app.composer_text(), "");

        app.insert_str("queued alt steer");
        submit(&mut app);
        assert_eq!(app.followups.len(), 1);
        handle_key(&mut app, KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT)).unwrap();
        let messages = steer.drain();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].text, "queued alt steer");
        assert!(app.followups.is_empty());
        assert!(queue.is_empty());
    }

    #[test]
    fn plain_enter_on_empty_composer_steers_queued_fallback() {
        let (tx, _rx) = channel();
        let mut app = App::new(
            Home::at("/tmp/unused-dot-code-home"),
            Config::default(),
            Vec::new(),
            tx,
            PathBuf::from("/tmp"),
        );
        let steer = SteerQueue::new();
        let queue = SteerQueue::new();
        app.running = Some(RunningState {
            cancel: CancelToken::new(),
            steer: Some(steer.clone()),
            queue: Some(queue.clone()),
            started: Instant::now(),
            _join: thread::spawn(|| {}),
        });
        app.insert_str("queued fallback");
        submit(&mut app);
        handle_key(&mut app, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)).unwrap();
        let messages = steer.drain();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].text, "queued fallback");
        assert!(app.followups.is_empty());
        assert!(queue.is_empty());
    }

    #[test]
    fn exit_resume_hint_uses_the_active_session_after_switching() {
        let (tx, _rx) = channel();
        let mut app = App::new(
            Home::at("/tmp/unused-dot-code-home"),
            Config::default(),
            Vec::new(),
            tx,
            PathBuf::from("/tmp"),
        );
        app.info = Some(crate::tui::state::ActiveInfo {
            session_id: "current-session-id".into(),
            title: "test".into(),
            name: None,
            role: None,
            cwd: PathBuf::from("/tmp"),
            tool: "auto".into(),
            model: None,
            effort: None,
            context_window_override: None,
            dir: PathBuf::from("/tmp"),
        });
        assert_eq!(current_session_id(&app), "current-session-id");
    }

    #[test]
    fn update_available_message_sets_indicator_and_notice() {
        let (tx, _rx) = channel();
        let mut app = App::new(
            Home::at("/tmp/unused-dot-code-home"),
            Config::default(),
            Vec::new(),
            tx,
            PathBuf::from("/tmp"),
        );
        handle_message(
            &mut app,
            TuiMessage::UpdateAvailable {
                version: "v9.9.9".into(),
            },
        );
        assert_eq!(app.update_available.as_deref(), Some("v9.9.9"));
        assert!(
            app.notices
                .last()
                .is_some_and(|notice| notice.contains("update available: v9.9.9"))
        );
    }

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

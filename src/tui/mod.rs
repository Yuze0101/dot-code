mod clipboard;
mod commands;
mod jobs;
mod markdown;
mod remote;
mod render;
mod state;
mod welcome;
mod widgets;

use crate::app::host::{HostRequest, HostResponse};
use crate::app::protocol::{EventEnvelope, SessionEvent, SessionSnapshot};
#[cfg(test)]
use crate::core::cancel::CancelToken;
use crate::core::images::{ImageSummary, PreparedImage};
use crate::core::steer::SteerMessage;
#[cfg(test)]
use crate::core::steer::SteerQueue;
use crate::host::{Config, Home};
use crate::tui::commands::handle_command;
use crate::tui::state::{
    App, ClickAction, ComposerImage, Item, PickerKind, QueuedMessage, Selection, SessionDraft,
    TuiMessage,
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
    /// Explicit remote app-server WebSocket URL. When set, connection failure
    /// is an error (no local daemon/embedded fallback).
    pub remote: Option<String>,
    pub remote_token: Option<String>,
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
    let mode_warnings = crate::host::available_modes(&options.extra_dirs).warnings;
    let (tx, rx) = channel::<TuiMessage>();
    let mut app = App::new(
        home.clone(),
        config.clone(),
        options.extra_dirs.clone(),
        tx,
        cwd.clone(),
    );
    let in_process = matches!(
        std::env::var("DOT_CODE_TUI_INPROCESS").as_deref(),
        Ok("1") | Ok("true")
    );
    // Production TUI always talks to an app-server (external daemon when
    // available, otherwise the in-process embedded server over the same
    // protocol and client surface).
    let remote_url = options.remote.clone().or_else(|| {
        std::env::var("DOT_CODE_REMOTE_URL")
            .ok()
            .filter(|url| !url.trim().is_empty())
    });
    let remote_token = options
        .remote_token
        .clone()
        .or_else(|| std::env::var("DOT_CODE_REMOTE_TOKEN").ok());
    let handle = if let Some(url) = remote_url {
        // Explicit remote mode: any connection/auth failure is returned rather
        // than falling back to a local server.
        remote::RemoteHandle::connect_remote(&url, remote_token.as_deref())
            .map_err(anyhow::Error::msg)?
    } else if in_process {
        remote::RemoteHandle::connect_embedded(&home, config.clone(), &options.extra_dirs)
            .map_err(anyhow::Error::msg)?
    } else {
        match remote::RemoteHandle::connect(&home, &options.extra_dirs) {
            Ok(handle) => handle,
            Err(error) => {
                eprintln!(
                    "warning: session daemon unavailable ({error}); using embedded app-server"
                );
                remote::RemoteHandle::connect_embedded(&home, config.clone(), &options.extra_dirs)
                    .map_err(anyhow::Error::msg)?
            }
        }
    };
    app.remote = Some(handle);
    match &options.session {
        Some(id) => {
            if app.is_remote() {
                let snapshot = open_remote_startup_session(&app, &options, id)?;
                app.open_remote_session_tab(&snapshot, true)
                    .map_err(anyhow::Error::msg)?;
                app.subscribe_remote(&snapshot.session_id);
            } else {
                let mut session = {
                    let full =
                        crate::app::session::resolve_id(&home, id).map_err(anyhow::Error::msg)?;
                    crate::app::session::open(&home, &full).map_err(anyhow::Error::msg)?
                };
                crate::app::session::configure(
                    &mut session,
                    &crate::app::session::SessionSpec {
                        tool: options.tool.as_deref(),
                        model: options.model.as_deref(),
                        effort: options.effort.as_deref(),
                        name: options.name.as_deref(),
                        role: options.role.as_deref(),
                        ..Default::default()
                    },
                )
                .map_err(anyhow::Error::msg)?;
                let handle = crate::app::session::build_handle(&home, &options.extra_dirs, session)
                    .map_err(anyhow::Error::msg)?;
                app.cwd_for_new = PathBuf::from(&handle.session.meta.cwd);
                app.install_session(handle, true)
                    .map_err(anyhow::Error::msg)?;
            }
        }
        None => {
            // No session id: open an unsaved draft. The session is created or
            // reused from disk only when the first message is sent.
            let draft = startup_draft(&app, &options, &cwd);
            app.open_draft_tab(draft);
        }
    }
    for warning in mode_warnings {
        app.notice(format!("code mode warning: {warning}"));
    }
    app.refresh_models();
    app.refresh_sessions();
    app.refresh_context();
    app.refresh_peers();
    spawn_update_check(&app);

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

/// Resolve the startup session through the daemon: open an existing session
/// (unarchiving it), or reuse/create a workspace session, applying launch
/// overrides.
fn open_remote_startup_session(
    app: &App,
    options: &TuiOptions,
    id: &str,
) -> Result<SessionSnapshot> {
    let response = app
        .remote_request(HostRequest::OpenSession {
            session_id: id.to_string(),
        })
        .map_err(anyhow::Error::msg)?;
    let HostResponse::Snapshot { snapshot } = response else {
        anyhow::bail!("unexpected open response: {response:?}");
    };
    if snapshot.archived {
        let _ = app
            .remote_request(HostRequest::ArchiveSession {
                session_id: snapshot.session_id.clone(),
                archived: false,
            })
            .map_err(anyhow::Error::msg)?;
    }
    apply_remote_overrides(app, &snapshot.session_id, options)?;
    snapshot_with(app, &snapshot.session_id)
}

/// Draft settings captured at launch; applied when the first message creates
/// the real session, so an unused launch never writes an empty session.
fn startup_draft(app: &App, options: &TuiOptions, cwd: &std::path::Path) -> SessionDraft {
    SessionDraft {
        title: None,
        cwd: Some(cwd.to_path_buf()),
        tool: options.tool.clone().or_else(|| app.config.tool.clone()),
        model: options.model.clone(),
        effort: options.effort.clone(),
        name: options.name.clone(),
        role: options.role.clone(),
        context_window_override: None,
    }
}

/// Re-fetch a snapshot after launch overrides so the tab reflects them.
fn snapshot_with(app: &App, session_id: &str) -> Result<SessionSnapshot, anyhow::Error> {
    let response = app
        .remote_request(HostRequest::Snapshot {
            session_id: session_id.to_string(),
        })
        .map_err(anyhow::Error::msg)?;
    match response {
        HostResponse::Snapshot { snapshot } => Ok(snapshot),
        other => anyhow::bail!("unexpected snapshot response: {other:?}"),
    }
}

/// Apply explicit CLI launch overrides to a daemon-hosted session.
fn apply_remote_overrides(app: &App, session_id: &str, options: &TuiOptions) -> Result<()> {
    if let Some(tool) = &options.tool {
        app.remote_request(HostRequest::SetTool {
            session_id: session_id.to_string(),
            tool: tool.clone(),
        })
        .map_err(anyhow::Error::msg)?;
    }
    if let Some(model) = &options.model {
        app.remote_request(HostRequest::SetModel {
            session_id: session_id.to_string(),
            model: Some(model.clone()),
        })
        .map_err(anyhow::Error::msg)?;
    }
    if options.name.is_some() || options.role.is_some() {
        app.remote_request(HostRequest::SetIdentity {
            session_id: session_id.to_string(),
            name: options.name.clone(),
            role: options.role.clone(),
        })
        .map_err(anyhow::Error::msg)?;
    }
    if let Some(effort) = &options.effort {
        app.remote_request(HostRequest::SetEffort {
            session_id: session_id.to_string(),
            effort: Some(effort.clone()),
        })
        .map_err(anyhow::Error::msg)?;
    }
    Ok(())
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
        TuiMessage::Agent {
            event: crate::core::agent::AgentEvent::TextDelta { .. }
                | crate::core::agent::AgentEvent::ReasoningDelta { .. },
            ..
        }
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
    let mut dirty = false;
    let mut last_tick = Instant::now();
    // Streaming deltas are coalesced and applied on the draw tick: re-rendering
    // the active turn on every token made wheel scrolling while thinking janky.
    let mut pending_stream: Vec<TuiMessage> = Vec::new();
    // Remote streaming deltas are coalesced the same way: applying every token
    // immediately re-renders the running turn (and re-wraps its thinking) far
    // more often than the terminal needs.
    let mut pending_remote_stream: Vec<EventEnvelope> = Vec::new();
    let mut pending_events: std::collections::VecDeque<Event> = std::collections::VecDeque::new();
    // Paint the welcome first so the capability query and its reply-drain window are not
    // visible as startup latency.
    terminal.draw(|frame| render::draw(frame, app))?;
    app.composer.image_picker = detect_image_picker();
    drain_terminal_replies();
    loop {
        if drain_remote(app, &mut pending_remote_stream) {
            dirty = true;
        }
        while let Ok(message) = rx.try_recv() {
            if is_stream_delta(&message) {
                pending_stream.push(message);
            } else {
                flush_stream_deltas(app, &mut pending_stream);
                handle_message(app, message);
                dirty = true;
            }
        }
        let home = app.home.clone();
        let mut any_changed = false;
        for index in 0..app.tabs.len() {
            let tab = &mut app.tabs[index];
            if tab.info.is_none() {
                continue;
            }
            let active = index == app.active_tab;
            if tab.last_peer_refresh.elapsed() > Duration::from_millis(500) {
                tab.last_peer_refresh = Instant::now();
                if tab.refresh_peers_with(&home) {
                    any_changed = true;
                }
            }
            if tab.last_jobs_refresh.elapsed() > Duration::from_millis(500) {
                tab.last_jobs_refresh = Instant::now();
                let panel_changed = tab.refresh_jobs_panel();
                let overlay_changed = tab.refresh_jobs_overlay();
                if panel_changed || overlay_changed {
                    any_changed = true;
                }
            }
            // The visible tab's activity is seen immediately; only background
            // tabs keep the unseen marker.
            if active {
                tab.attention = false;
            }
        }
        if any_changed {
            dirty = true;
        }
        if !app.should_quit && app.picker.is_none() {
            let max_turns = app.config.workers.auto_wake_max_turns;
            for index in 0..app.tabs.len() {
                let active = index == app.active_tab;
                if active && (app.active_overlay().is_some() || app.search.is_some()) {
                    continue;
                }
                let tab = &mut app.tabs[index];
                if tab.controller.is_running() || tab.info.is_none() {
                    continue;
                }
                if tab.last_wake_check.elapsed() <= Duration::from_millis(250) {
                    continue;
                }
                tab.last_wake_check = Instant::now();
                let Some(message) = tab.next_peer_wake_with(max_turns) else {
                    continue;
                };
                let from = crate::tui::state::peer_message_label(&message);
                let agent_text = format!("[peer message from {from}]\n{}", message.text);
                tab.notice(format!("peer message from {from} · starting next turn"));
                start_turn_with_item_for_tab(
                    app,
                    index,
                    agent_text,
                    None,
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                );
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
                || !pending_remote_stream.is_empty()
                || app.controller.is_running()
                || notice_expired
                || welcome_animating
            {
                flush_stream_deltas(app, &mut pending_stream);
                flush_remote_stream_deltas(app, &mut pending_remote_stream);
                terminal.draw(|frame| render::draw(frame, app))?;
            }
        }
        let animating = app.controller.is_running();
        let poll_ms = if animating { 16 } else { 50 };
        if !pending_events.is_empty() || event::poll(Duration::from_millis(poll_ms))? {
            if pending_events.is_empty() {
                pending_events.push_back(event::read()?);
            }
            // Drain everything already queued (mouse reports arriving faster
            // than we draw, pastes, key repeats) and collapse motion bursts to
            // the latest position; otherwise each report paints a frame and
            // the selection highlight trails behind the cursor.
            while event::poll(Duration::ZERO)? {
                pending_events.push_back(event::read()?);
            }
            for event in coalesce_mouse_events(pending_events.drain(..).collect()) {
                match event {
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
                        let previous_range = app.pointer.range;
                        handle_mouse(app, mouse);
                        let current = hover_target(app, app.pointer.hover);
                        let range_changed = app.pointer.range != previous_range;
                        if range_changed
                            || mouse.kind != MouseEventKind::Moved
                            || previous != current
                        {
                            dirty = true;
                        }
                    }
                    Event::Resize(_, _) => dirty = true,
                    _ => {}
                }
            }
        }
    }
    Ok(())
}

/// A cancelled turn that never ran a tool has had its user message removed
/// from the transcript by the agent. Drop the matching UI items and put the
/// message back into the composer.
fn rewind_cancelled_submission(tab: &mut crate::tui::state::SessionTab) -> bool {
    let Some(submission) = tab.turn_submission.take() else {
        return false;
    };
    if !submission.displayed {
        return false;
    }
    if let Some(user_index) = tab
        .items
        .iter()
        .rposition(|item| matches!(item, Item::User { text, .. } if *text == submission.text))
    {
        // Remove the turn item created for this submission (immediately after
        // the user bubble), never an earlier completed turn.
        let turn_index = tab.items[user_index + 1..]
            .iter()
            .position(|item| matches!(item, Item::Turn(_)))
            .map(|offset| user_index + 1 + offset);
        if let Some(index) = turn_index {
            tab.items.remove(index);
        }
        tab.items.remove(user_index);
    }
    let restored_text = submission.text.clone();
    tab.restore_turn_submission(submission);
    tab.view.auto_scroll = true;
    tab.notice(format!(
        "turn cancelled · message returned to composer: {restored_text}"
    ));
    true
}

/// Drain messages from the daemon event thread and apply them to the tabs.
/// Apply buffered remote stream deltas to their tabs (called on the draw tick).
fn flush_remote_stream_deltas(app: &mut App, pending: &mut Vec<EventEnvelope>) {
    for envelope in pending.drain(..) {
        handle_remote_event(app, envelope);
    }
}

fn is_remote_stream_delta(envelope: &EventEnvelope) -> bool {
    matches!(
        &envelope.event,
        SessionEvent::Agent {
            event: crate::core::agent::AgentEvent::TextDelta { .. }
                | crate::core::agent::AgentEvent::ReasoningDelta { .. },
        }
    )
}

fn drain_remote(app: &mut App, pending_stream: &mut Vec<EventEnvelope>) -> bool {
    let mut messages = Vec::new();
    let mut closed = None;
    if let Some(remote) = app.remote.as_ref() {
        loop {
            match remote.try_recv() {
                Ok(message) => messages.push(message),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    closed = Some("session daemon connection closed".to_string());
                    break;
                }
            }
        }
    }
    if messages.is_empty() && closed.is_none() {
        return false;
    }
    let mut changed = false;
    for message in messages {
        match message {
            remote::RemoteMessage::Attached { attach } => {
                flush_remote_stream_deltas(app, pending_stream);
                let Some(index) = app.tab_index_by_session(&attach.session_id) else {
                    continue;
                };
                if app.tabs[index].info.is_none() {
                    let _ = app.install_remote_session(index, &attach.snapshot, true);
                } else {
                    app.refresh_tab_from_snapshot(index, &attach.snapshot);
                }
                for envelope in attach.replayed {
                    handle_remote_event(app, envelope);
                }
                changed = true;
            }
            remote::RemoteMessage::Event(envelope) => {
                if is_remote_stream_delta(&envelope) {
                    // Coalesce: the tick draws anyway while a turn is running.
                    pending_stream.push(envelope);
                } else {
                    flush_remote_stream_deltas(app, pending_stream);
                    handle_remote_event(app, envelope);
                    changed = true;
                }
            }
            remote::RemoteMessage::Error { message } => {
                flush_remote_stream_deltas(app, pending_stream);
                app.notice(format!("session daemon: {message}"));
                changed = true;
            }
            remote::RemoteMessage::Closed { error } => {
                flush_remote_stream_deltas(app, pending_stream);
                app.notice(format!("session daemon disconnected: {error}"));
                changed = true;
            }
        }
    }
    if let Some(error) = closed {
        app.notice(error);
        changed = true;
    }
    changed
}

/// Apply one daemon session event to the matching tab. Mirrors
/// `handle_message` for local worker events, minus local handle ownership.
fn handle_remote_event(app: &mut App, envelope: EventEnvelope) {
    let session_id = envelope.session_id;
    let Some(index) = app.tab_index_by_session(&session_id) else {
        return;
    };
    let active = index == app.active_tab;
    match envelope.event {
        SessionEvent::Agent { event } => {
            if matches!(event, crate::core::agent::AgentEvent::TurnStarted { .. }) {
                app.tabs[index].controller.note_remote_turn_started();
            }
            app.tabs[index].apply_event(event);
        }
        SessionEvent::TurnFinished {
            status,
            outcome,
            error,
        } => finish_remote_turn(app, index, status, outcome, error),
        SessionEvent::UserCell { cell } => finish_remote_user_cell(app, index, cell),
        SessionEvent::JobsChanged { .. } => {
            let panel_changed = app.tabs[index].refresh_jobs_panel();
            let overlay_changed = app.tabs[index].refresh_jobs_overlay();
            if !panel_changed && !overlay_changed {
                return;
            }
        }
        SessionEvent::PeersChanged { .. } => {
            let home = app.home.clone();
            app.tabs[index].refresh_peers_with(&home);
        }
    }
    if !active {
        app.tabs[index].attention = true;
    }
}

fn finish_remote_turn(
    app: &mut App,
    index: usize,
    status: String,
    outcome: Option<crate::core::agent::TurnOutcome>,
    error: Option<String>,
) {
    let home = app.home.clone();
    let session_id = app.tabs[index]
        .info
        .as_ref()
        .map(|info| info.session_id.clone())
        .unwrap_or_default();
    let cancelled =
        outcome.as_ref().is_some_and(|outcome| outcome.cancelled) || status == "cancelled";
    let rewound = outcome
        .as_ref()
        .is_some_and(|outcome| outcome.cancelled && outcome.rewound_user_message);
    let fallback_ms = app.tabs[index]
        .controller
        .turn_started()
        .map(|started| started.elapsed().as_millis() as u64)
        .unwrap_or(0);
    {
        let tab = &mut app.tabs[index];
        if rewound && rewind_cancelled_submission(tab) {
            // message returned to composer
        } else {
            tab.turn_submission = None;
        }
        tab.token_rate.end_request();
        tab.finish_active_turn_with_fallback(
            if cancelled { "cancelled" } else { "completed" },
            fallback_ms,
        );
        tab.controller.note_remote_turn_finished();
    }
    // Refresh metadata (auto-filled title, counters) from the daemon.
    if !session_id.is_empty()
        && let Ok(snapshot) = snapshot_with(app, &session_id)
    {
        app.refresh_tab_from_snapshot(index, &snapshot);
    }
    let title = app.tabs[index]
        .info
        .as_ref()
        .map(|info| info.title.clone())
        .unwrap_or_else(|| session_id.chars().take(8).collect());
    {
        let tab = &mut app.tabs[index];
        if let Some(error) = error {
            tab.status = "error".to_string();
            tab.items.push(Item::Error(error.clone()));
            tab.notice(format!("turn failed: {error}"));
        } else if cancelled {
            tab.status = "cancelled".to_string();
            if !rewound {
                tab.notice("turn cancelled");
            }
        } else {
            tab.status = "idle".to_string();
        }
        tab.refresh_peers_with(&home);
    }
    if index != app.active_tab {
        app.tabs[index].attention = true;
        let active = app.active_tab;
        app.tabs[active].notice(format!("session {title} finished"));
    }
    if let Some(next) = app.tabs[index].followups.first().cloned() {
        app.tabs[index].followups.remove(0);
        start_turn_for_tab(app, index, next.text, next.images);
    }
}

fn finish_remote_user_cell(app: &mut App, index: usize, cell: crate::runtime::UserCellResult) {
    let home = app.home.clone();
    let cell = crate::tui::state::adapter::cell_view_from_user_cell(cell);
    {
        let tab = &mut app.tabs[index];
        tab.controller.note_remote_turn_finished();
        tab.status = "idle".to_string();
        let tool = cell.tool.clone();
        let status = cell.status;
        let call_id = cell.call_id.clone();
        let position = tab
            .items
            .iter()
            .rposition(|item| matches!(item, Item::Cell(existing) if existing.call_id == call_id));
        if let Some(position) = position {
            tab.items[position] = Item::Cell(cell);
        } else {
            tab.items.push(Item::Cell(cell));
        }
        tab.view.auto_scroll = true;
        if status == 130 {
            tab.notice(format!("user cell {tool} cancelled"));
        } else {
            tab.notice(format!("user cell {tool} finished with status {status}"));
        }
        tab.refresh_peers_with(&home);
    }
    if index != app.active_tab {
        app.tabs[index].attention = true;
    }
    if let Some(next) = app.tabs[index].followups.first().cloned() {
        app.tabs[index].followups.remove(0);
        start_turn_for_tab(app, index, next.text, next.images);
    }
}

fn handle_message(app: &mut App, message: TuiMessage) {
    match message {
        TuiMessage::Agent { session_id, event } => {
            if let Some(index) = app.tab_index_by_session(&session_id) {
                let active = index == app.active_tab;
                app.tabs[index].apply_event(event);
                if !active {
                    app.tabs[index].attention = true;
                }
            }
        }
        TuiMessage::Done { handle, result } => {
            let session_id = handle.session.meta.id.clone();
            let Some(index) = app.tab_index_by_session(&session_id) else {
                return;
            };
            let home = app.home.clone();
            let (pending_steers, rewound) = {
                let tab = &mut app.tabs[index];
                let running = tab.controller.take_turn();
                let fallback_ms = running
                    .as_ref()
                    .map(|running| running.started.elapsed().as_millis() as u64)
                    .unwrap_or(0);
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
                if rewound && rewind_cancelled_submission(tab) {
                    // handled by helper
                } else {
                    tab.turn_submission = None;
                }
                tab.token_rate.end_request();
                tab.finish_active_turn_with_fallback(status, fallback_ms);
                (pending_steers, rewound)
            };
            if let Err(error) = app.install_session_into(index, *handle, false) {
                app.tabs[index].notice(format!("failed to restore session: {error}"));
            }
            let title = app.tabs[index]
                .info
                .as_ref()
                .map(|info| info.title.clone())
                .unwrap_or_else(|| session_id.chars().take(8).collect());
            {
                let tab = &mut app.tabs[index];
                match result {
                    Ok(outcome) => {
                        if outcome.cancelled {
                            tab.status = "cancelled".to_string();
                            if !rewound {
                                tab.notice("turn cancelled");
                            }
                        } else {
                            tab.status = "idle".to_string();
                        }
                    }
                    Err(error) => {
                        tab.status = "error".to_string();
                        tab.items.push(Item::Error(error.clone()));
                        tab.notice(format!("turn failed: {error}"));
                    }
                }
                tab.refresh_peers_with(&home);
            }
            if index != app.active_tab {
                app.tabs[index].attention = true;
                let active = app.active_tab;
                app.tabs[active].notice(format!("session {title} finished"));
            }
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
                start_turn_prepared_for_tab(app, index, first.text, images, rest);
            } else if let Some(next) = app.tabs[index].followups.first().cloned() {
                app.tabs[index].followups.remove(0);
                start_turn_for_tab(app, index, next.text, next.images);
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
            let session_id = handle.session.meta.id.clone();
            let Some(index) = app.tab_index_by_session(&session_id) else {
                return;
            };
            let home = app.home.clone();
            let cell = crate::tui::state::adapter::cell_view_from_user_cell(*cell);
            {
                let tab = &mut app.tabs[index];
                let _ = tab.controller.take_turn();
                tab.status = "idle".to_string();
                let tool = cell.tool.clone();
                let status = cell.status;
                let call_id = cell.call_id.clone();
                let position = tab.items.iter().rposition(
                    |item| matches!(item, Item::Cell(existing) if existing.call_id == call_id),
                );
                if let Some(position) = position {
                    tab.items[position] = Item::Cell(cell);
                } else {
                    tab.items.push(Item::Cell(cell));
                }
                tab.view.auto_scroll = true;
                if status == 130 {
                    tab.notice(format!("user cell {tool} cancelled"));
                } else {
                    tab.notice(format!("user cell {tool} finished with status {status}"));
                }
            }
            if let Err(error) = app.install_session_into(index, *handle, false) {
                app.tabs[index].notice(format!("failed to restore session: {error}"));
            }
            app.tabs[index].refresh_peers_with(&home);
            if index != app.active_tab {
                app.tabs[index].attention = true;
            }
            if let Some(next) = app.tabs[index].followups.first().cloned() {
                app.tabs[index].followups.remove(0);
                start_turn_for_tab(app, index, next.text, next.images);
            }
        }
    }
}

fn start_turn(app: &mut App, text: String, images: Vec<ComposerImage>) {
    let index = app.active_tab;
    start_turn_for_tab(app, index, text, images);
}

fn start_turn_for_tab(app: &mut App, index: usize, text: String, images: Vec<ComposerImage>) {
    app.tabs[index].controller.reset_wake_budget();
    start_turn_prepared_for_tab(app, index, text, images, Vec::new());
}

fn start_turn_prepared_for_tab(
    app: &mut App,
    index: usize,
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
    start_turn_with_item_for_tab(
        app,
        index,
        text,
        Some(display),
        prepared,
        pending_steers,
        images,
    );
}

fn start_turn_with_item_for_tab(
    app: &mut App,
    index: usize,
    text: String,
    display: Option<Item>,
    run_images: Vec<PreparedImage>,
    pending_steers: Vec<SteerMessage>,
    submission_images: Vec<ComposerImage>,
) {
    if app.tabs[index].is_draft()
        && let Err(error) = app.materialize_draft(index)
    {
        app.tabs[index].notice(error);
        return;
    }
    let home = app.home.clone();
    let config = app.config.clone();
    let tx = app.tx.clone();
    let tab = &mut app.tabs[index];
    if !tab.controller.has_handle() {
        tab.notice("No active session");
        return;
    }
    let queued: Vec<SteerMessage> = tab
        .followups
        .iter()
        .map(QueuedMessage::to_steer_message)
        .collect();
    if let Some(item) = display {
        tab.items.push(item);
        tab.turn_submission = Some(crate::tui::state::TurnSubmission {
            text: text.clone(),
            images: submission_images,
            displayed: true,
        });
    } else {
        tab.turn_submission = None;
    }
    tab.view.auto_scroll = true;
    tab.status = "thinking".to_string();
    tab.ticket = 0;
    tab.esc_cancel_at = None;
    tab.begin_turn_usage();
    if let Err(error) =
        tab.controller
            .start_turn(&home, &config, text, run_images, pending_steers, queued, tx)
    {
        tab.notice(error);
    }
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

/// Collapse consecutive mouse motion reports (Moved/Drag) in one batch down to
/// the latest one. Button presses, releases and scrolls are preserved in order;
/// the last motion before each of them still describes where the pointer was.
fn coalesce_mouse_events(events: Vec<Event>) -> Vec<Event> {
    let is_motion = |event: &Event| {
        matches!(
            event,
            Event::Mouse(mouse) if matches!(mouse.kind, MouseEventKind::Moved | MouseEventKind::Drag(_))
        )
    };
    let mut out: Vec<Event> = Vec::with_capacity(events.len());
    let mut motion: Option<MouseEvent> = None;
    for event in events {
        if is_motion(&event) {
            if let Event::Mouse(mouse) = event {
                motion = Some(mouse);
            }
            continue;
        }
        if let Some(mouse) = motion.take() {
            out.push(Event::Mouse(mouse));
        }
        out.push(event);
    }
    if let Some(mouse) = motion.take() {
        out.push(Event::Mouse(mouse));
    }
    out
}

fn handle_mouse(app: &mut App, mouse: MouseEvent) {
    // Hover tint is suppressed while dragging or while a selection is shown:
    // moving the pointer would otherwise repaint whole blocks (thinking blocks
    // tint their full background) on every motion event and compete with the
    // selection feedback for redraws.
    let selecting = matches!(mouse.kind, MouseEventKind::Drag(_))
        || app.pointer.drag_start.is_some()
        || app.pointer.range.is_some();
    if selecting {
        app.pointer.hover = None;
    } else {
        app.pointer.hover = Some((mouse.column, mouse.row));
    }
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
    // Modal layers capture keys first: Esc closes the popup instead of
    // cancelling the running turn underneath it.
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
    // A single Esc while a turn runs arms cancellation instead of cancelling
    // immediately (accidental presses are common); a second Esc within 2s or
    // Ctrl+C cancels right away.
    if app.controller.is_running() && !alt && matches!(key.code, KeyCode::Esc) {
        app.pointer.range = None;
        if app
            .esc_cancel_at
            .is_some_and(|at| at.elapsed() < Duration::from_secs(2))
        {
            app.controller.cancel_turn();
            app.esc_cancel_at = None;
            app.notice("cancelling…");
        } else {
            app.esc_cancel_at = Some(Instant::now());
            app.notice("Press Esc again within 2s to cancel the running turn (Ctrl+C cancels now)");
        }
        return Ok(());
    }
    if app.controller.is_running() && !alt && ctrl && matches!(key.code, KeyCode::Char('c')) {
        app.pointer.range = None;
        app.controller.cancel_turn();
        app.esc_cancel_at = None;
        app.notice("cancelling…");
        return Ok(());
    }
    if !(ctrl && matches!(key.code, KeyCode::Char('c'))) {
        app.ctrl_c_at = None;
    }
    if !matches!(key.code, KeyCode::Esc) {
        app.esc_cancel_at = None;
    }
    let super_key = key.modifiers.contains(KeyModifiers::SUPER);
    match key.code {
        KeyCode::Char('v' | 'V') if ctrl || super_key => {
            paste_clipboard(app);
        }
        KeyCode::Char('c') if ctrl => {
            if app.controller.is_running() {
                app.controller.cancel_turn();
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
            for tab in &app.tabs {
                tab.controller.cancel_turn();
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
        KeyCode::Enter if ctrl && !alt && app.controller.can_steer() => {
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
                && app.controller.can_steer()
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
                && app.controller.can_steer()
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
                        "Cannot delete the active session; switch with /new or /sessions first",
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
    if app.controller.is_running() {
        enqueue_followup(app, text, images);
        app.notice("queued follow-up for the next tool call (Ctrl+Enter steers now)");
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
    app.controller.queue_message(message.to_steer_message());
    app.followups.push(message);
}

fn remove_followup_at(app: &mut App, index: usize) -> Option<QueuedMessage> {
    let removed = app.remove_followup(index)?;
    app.controller.remove_queued_id(removed.id);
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
    if !app.controller.can_steer() {
        return false;
    }
    let Some(queued) = remove_followup_at(app, index) else {
        return false;
    };
    let prepared: Vec<PreparedImage> = queued
        .images
        .into_iter()
        .map(|image| image.prepared)
        .collect();
    if !app.controller.push_steer(SteerMessage {
        id: None,
        text: queued.text,
        images: prepared,
    }) {
        return false;
    }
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
    if !app.controller.can_steer() {
        return;
    }
    let prepared: Vec<PreparedImage> = images.into_iter().map(|image| image.prepared).collect();
    app.controller.push_steer(SteerMessage {
        id: None,
        text,
        images: prepared,
    });
    app.notice("draft sent now (steered into the running turn)");
}

fn attach_image(app: &mut App, name: String, bytes: &[u8]) {
    match app.attach_image(name, bytes) {
        Ok(()) => {
            let count = app.composer.attachments.len();
            app.notice(format!(
                "attached image {count}/{} · Ctrl+V paste · Backspace removes",
                crate::core::images::MAX_IMAGES
            ));
        }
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
    if app.controller.is_running() {
        app.notice("Wait for the current turn to finish (Esc twice or Ctrl+C cancels)");
        false
    } else if !app.controller.has_handle() {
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
    fn modal_layers_capture_esc_before_cancelling_running_turn() {
        use crate::tui::state::{
            ListOverlay, OverlayItem, OverlayKind, Picker, PickerItem, PickerKind,
        };

        let make_app = || {
            let (tx, _rx) = channel();
            let mut app = App::new(
                Home::at("/tmp/unused-dot-code-home"),
                Config::default(),
                Vec::new(),
                tx,
                PathBuf::from("/tmp"),
            );
            let cancel = CancelToken::new();
            app.controller
                .set_running_for_test(crate::runtime::TurnTask {
                    cancel: cancel.clone(),
                    steer: None,
                    queue: None,
                    started: Instant::now(),
                    _join: thread::spawn(|| {}),
                });
            (app, cancel)
        };

        // Picker: Esc closes the picker, the running turn keeps going.
        let (mut app, cancel) = make_app();
        app.picker = Some(Picker::new(
            PickerKind::Model,
            vec![PickerItem {
                value: "m".into(),
                label: "m".into(),
                detail: "d".into(),
            }],
            None,
        ));
        handle_key(&mut app, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)).unwrap();
        assert!(app.picker.is_none());
        assert!(!cancel.is_cancelled(), "picker must swallow Esc first");

        // Overlay: Esc closes the overlay only.
        let (mut app, cancel) = make_app();
        app.peers_overlay = Some(ListOverlay::new(
            OverlayKind::Peers,
            vec![OverlayItem {
                section: "Peers",
                label: "peer".into(),
                detail: "detail".into(),
                badge: String::new(),
                summary: String::new(),
                timestamp_ms: None,
                peer_online: None,
            }],
        ));
        handle_key(&mut app, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)).unwrap();
        assert!(app.active_overlay().is_none());
        assert!(!cancel.is_cancelled(), "overlay must swallow Esc first");

        // Search bar: Esc closes search only.
        let (mut app, cancel) = make_app();
        app.search_open("needle");
        handle_key(&mut app, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)).unwrap();
        assert!(app.search.is_none());
        assert!(!cancel.is_cancelled(), "search must swallow Esc first");

        // Slash palette: Esc clears the palette/composer only.
        let (mut app, cancel) = make_app();
        app.insert_str("/");
        handle_key(&mut app, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)).unwrap();
        assert_eq!(app.composer_text(), "");
        assert!(
            !cancel.is_cancelled(),
            "slash palette must swallow Esc first"
        );
    }

    #[test]
    fn esc_cancel_needs_double_press_while_running() {
        let (tx, _rx) = channel();
        let mut app = App::new(
            Home::at("/tmp/unused-dot-code-home"),
            Config::default(),
            Vec::new(),
            tx,
            PathBuf::from("/tmp"),
        );
        let cancel = CancelToken::new();
        app.controller
            .set_running_for_test(crate::runtime::TurnTask {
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
        // First Esc only clears the selection and arms the confirmation.
        handle_key(&mut app, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)).unwrap();
        assert!(!cancel.is_cancelled());
        assert!(app.pointer.range.is_none());
        assert!(app.esc_cancel_at.is_some());
        assert!(
            app.notices
                .last()
                .is_some_and(|notice| notice.contains("Press Esc again")),
            "{:?}",
            app.notices.last()
        );
        // Second Esc within 2s cancels.
        handle_key(&mut app, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)).unwrap();
        assert!(cancel.is_cancelled());

        // An intervening key disarms the confirmation.
        let cancel = CancelToken::new();
        app.controller
            .set_running_for_test(crate::runtime::TurnTask {
                cancel: cancel.clone(),
                steer: None,
                queue: None,
                started: Instant::now(),
                _join: thread::spawn(|| {}),
            });
        handle_key(&mut app, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)).unwrap();
        assert!(app.esc_cancel_at.is_some());
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE),
        )
        .unwrap();
        assert!(app.esc_cancel_at.is_none());
        handle_key(&mut app, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)).unwrap();
        assert!(!cancel.is_cancelled(), "disarmed Esc must not cancel");

        // Stale confirmation (> 2s) re-arms instead of cancelling.
        app.esc_cancel_at = Some(Instant::now() - Duration::from_secs(3));
        handle_key(&mut app, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)).unwrap();
        assert!(!cancel.is_cancelled());

        // Ctrl+C still cancels immediately.
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
        )
        .unwrap();
        assert!(cancel.is_cancelled());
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
        app.controller
            .set_running_for_test(crate::runtime::TurnTask {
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
        app.controller
            .set_running_for_test(crate::runtime::TurnTask {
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
        app.controller
            .set_running_for_test(crate::runtime::TurnTask {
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
        app.controller
            .set_running_for_test(crate::runtime::TurnTask {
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
    #[test]
    fn agent_events_route_to_their_session_tab_and_mark_attention() {
        use crate::core::agent::AgentEvent;
        use crate::core::code_mode::CodeModeRuntime;
        use crate::host::{Config, Home, Session};
        use crate::tui::state::{App, Handle, Item};
        use std::collections::BTreeMap;
        use std::sync::mpsc::channel;

        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path().join("home"));
        let make = |title: &str| -> (String, Handle) {
            let session =
                Session::create(&home, temp.path(), Some(title), Some("bash"), None).unwrap();
            let id = session.meta.id.clone();
            let runtime = CodeModeRuntime::new(temp.path(), &session.dir, BTreeMap::new()).unwrap();
            let peer = session.open_peer(&home).unwrap();
            (
                id,
                Handle {
                    session,
                    runtime,
                    peer,
                },
            )
        };
        let (tx, _rx) = channel();
        let mut app = App::new(
            home.clone(),
            Config::default(),
            Vec::new(),
            tx,
            temp.path().to_path_buf(),
        );
        let (id1, h1) = make("first");
        let (_id2, h2) = make("second");
        app.open_session_tab(h1, true).unwrap();
        app.open_session_tab(h2, true).unwrap();
        assert_eq!(app.active_tab, 1);
        handle_message(
            &mut app,
            TuiMessage::Agent {
                session_id: id1.clone(),
                event: AgentEvent::TurnStarted { started_at_ms: 0 },
            },
        );
        handle_message(
            &mut app,
            TuiMessage::Agent {
                session_id: id1.clone(),
                event: AgentEvent::TextDelta {
                    delta: "background".into(),
                },
            },
        );
        assert!(app.tabs[0].attention, "background tab should be flagged");
        assert!(
            app.tabs[0]
                .items
                .iter()
                .any(|item| matches!(item, Item::Turn(_)))
        );
        assert!(
            app.tabs[1].items.is_empty(),
            "active tab transcript must stay untouched"
        );
        assert_eq!(app.active_tab, 1, "routing must not switch tabs");
        assert!(app.switch_tab(0));
        assert!(!app.tabs[0].attention, "switching clears attention");
    }
    fn mouse_event(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
        MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }
    }

    #[test]
    fn mouse_motion_bursts_coalesce_to_latest_position() {
        use crossterm::event::Event as TermEvent;
        let events = vec![
            TermEvent::Mouse(mouse_event(MouseEventKind::Moved, 1, 1)),
            TermEvent::Mouse(mouse_event(MouseEventKind::Moved, 5, 2)),
            TermEvent::Mouse(mouse_event(MouseEventKind::Drag(MouseButton::Left), 9, 3)),
            TermEvent::Mouse(mouse_event(MouseEventKind::Drag(MouseButton::Left), 12, 4)),
            TermEvent::Mouse(mouse_event(MouseEventKind::Up(MouseButton::Left), 12, 4)),
            TermEvent::Mouse(mouse_event(MouseEventKind::Moved, 20, 6)),
            TermEvent::Mouse(mouse_event(MouseEventKind::Moved, 22, 7)),
        ];
        let out = coalesce_mouse_events(events);
        let positions: Vec<(MouseEventKind, u16, u16)> = out
            .into_iter()
            .map(|event| match event {
                crossterm::event::Event::Mouse(mouse) => (mouse.kind, mouse.column, mouse.row),
                _ => panic!("unexpected event"),
            })
            .collect();
        // Consecutive motion reports collapse to the last one before each
        // non-motion event (press/release/scroll) and at the end of the batch.
        assert_eq!(
            positions,
            vec![
                (MouseEventKind::Drag(MouseButton::Left), 12, 4),
                (MouseEventKind::Up(MouseButton::Left), 12, 4),
                (MouseEventKind::Moved, 22, 7),
            ]
        );
        // A press between motions keeps the last motion before it intact and
        // preserves the press itself.
        let events = vec![
            TermEvent::Mouse(mouse_event(MouseEventKind::Moved, 1, 1)),
            TermEvent::Mouse(mouse_event(MouseEventKind::Moved, 5, 2)),
            TermEvent::Mouse(mouse_event(MouseEventKind::Down(MouseButton::Left), 5, 2)),
            TermEvent::Mouse(mouse_event(MouseEventKind::Drag(MouseButton::Left), 9, 3)),
            TermEvent::Mouse(mouse_event(MouseEventKind::Drag(MouseButton::Left), 12, 4)),
        ];
        let positions: Vec<(MouseEventKind, u16, u16)> = coalesce_mouse_events(events)
            .into_iter()
            .map(|event| match event {
                crossterm::event::Event::Mouse(mouse) => (mouse.kind, mouse.column, mouse.row),
                _ => panic!("unexpected event"),
            })
            .collect();
        assert_eq!(
            positions,
            vec![
                (MouseEventKind::Moved, 5, 2),
                (MouseEventKind::Down(MouseButton::Left), 5, 2),
                (MouseEventKind::Drag(MouseButton::Left), 12, 4),
            ]
        );
    }

    #[test]
    fn hover_is_suppressed_while_selecting() {
        let mut app = App::new(
            Home::at("/tmp/unused-dot-code-home"),
            Config::default(),
            Vec::new(),
            channel().0,
            PathBuf::from("/tmp"),
        );
        // Hovering normally tracks the pointer.
        handle_mouse(&mut app, mouse_event(MouseEventKind::Moved, 3, 4));
        assert_eq!(app.pointer.hover, Some((3, 4)));
        // Pressing starts a potential drag; hover clears and stays clear while dragging.
        handle_mouse(
            &mut app,
            mouse_event(MouseEventKind::Down(MouseButton::Left), 3, 4),
        );
        handle_mouse(
            &mut app,
            mouse_event(MouseEventKind::Drag(MouseButton::Left), 6, 5),
        );
        assert!(app.pointer.hover.is_none());
        assert_eq!(app.pointer.range.map(|r| r.cursor), Some((6, 5)));
        handle_mouse(
            &mut app,
            mouse_event(MouseEventKind::Drag(MouseButton::Left), 7, 5),
        );
        assert!(app.pointer.hover.is_none());
        // Still suppressed while a selection is shown (live range or after release).
        app.pointer.drag_start = None;
        app.pointer.range = Some(Selection {
            anchor: (3, 4),
            cursor: (7, 5),
        });
        handle_mouse(&mut app, mouse_event(MouseEventKind::Moved, 8, 6));
        assert!(app.pointer.hover.is_none());
        // Clicking clears the selection and hover resumes on the next motion.
        handle_mouse(
            &mut app,
            mouse_event(MouseEventKind::Down(MouseButton::Left), 8, 6),
        );
        app.pointer.drag_start = None;
        app.pointer.range = None;
        handle_mouse(&mut app, mouse_event(MouseEventKind::Moved, 9, 7));
        assert_eq!(app.pointer.hover, Some((9, 7)));
    }
}

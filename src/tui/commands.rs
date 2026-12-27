//! Slash command implementations and their dispatcher.

use super::{require_idle, resolve_session_id};
use crate::core::cancel::CancelToken;
use crate::core::code_mode::{CellAction, CellArgs};
use crate::host::Session;
use crate::tui::state::{
    App, CellView, Handle, Item, PickerKind, RunningState, TuiMessage, collect_stats_scopes,
    stats_scope_detail,
};
use std::time::Instant;

pub fn handle_command(app: &mut App, line: &str) {
    let body = line.trim_start_matches('/');
    let (command, rest) = match body.split_once(char::is_whitespace) {
        Some((command, rest)) => (command, rest.trim()),
        None => (body, ""),
    };
    match command {
        "help" | "?" => cmd_help(app, rest),
        "quit" | "exit" | "q" => cmd_quit(app, rest),
        "new" => cmd_new(app, rest),
        "sessions" | "ls" => cmd_sessions(app, rest),
        "resume" => cmd_resume(app, rest),
        "rename" => cmd_rename(app, rest),
        "rm" | "delete" => cmd_rm(app, rest),
        "archive" => cmd_archive(app, rest),
        "unarchive" => cmd_unarchive(app, rest),
        "model" => cmd_model(app, rest),
        "effort" => cmd_effort(app, rest),
        "tool" => cmd_tool(app, rest),
        "window" | "ctx-window" => cmd_window(app, rest),
        "context" => cmd_context(app, rest),
        "drop" => cmd_drop(app, rest),
        "clear" => cmd_clear(app, rest),
        "restore" => cmd_restore(app, rest),
        "run" => cmd_run(app, rest),
        "stats" => cmd_stats(app, rest),
        "find" => cmd_find(app, rest),
        "queue" => cmd_queue(app, rest),
        "swarm" => cmd_swarm(app, rest),
        "peers" => cmd_peers(app, rest),
        "plan" | "outbox" => cmd_plan(app, rest),
        "say" => cmd_say(app, rest),
        "refresh" => cmd_refresh(app, rest),
        other => app.notice(format!("Unknown command /{other}; try /help")),
    }
}

fn cmd_help(app: &mut App, _rest: &str) {
    if let Err(error) = app.open_help_overlay(help_sections()) {
        app.notice(error);
    }
}

fn cmd_quit(app: &mut App, _rest: &str) {
    if let Some(running) = &app.running {
        running.cancel.cancel();
    }
    app.should_quit = true;
}

fn start_new_session(app: &mut App, title: Option<&str>) -> Result<String, String> {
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
    let swarm = app.swarm_enabled();
    let mut session = Session::create(
        &app.home,
        &cwd,
        title,
        Some(&tool),
        current_model.as_deref(),
    )
    .map_err(|error| format!("cannot create session: {error}"))?;
    if !swarm {
        let _ = session.set_swarm(false);
    }
    if let Some(effort) = app.current_effort() {
        let _ = session.set_reasoning_effort(Some(&effort));
    }
    let runtime = session
        .runtime(&app.extra_dirs)
        .map_err(|error| format!("cannot start runtime: {error}"))?;
    let peer = if swarm {
        Some(
            session
                .open_peer(&app.home)
                .map_err(|error| format!("cannot join peers: {error}"))?,
        )
    } else {
        None
    };
    let id = session.meta.id.clone();
    app.items.clear();
    app.install_session(
        Handle {
            session,
            runtime,
            peer,
        },
        true,
    )?;
    Ok(id)
}

fn cmd_new(app: &mut App, rest: &str) {
    if !require_idle(app) {
        return;
    }
    let title = (!rest.is_empty()).then_some(rest);
    match start_new_session(app, title) {
        Ok(id) => app.notice(format!("new session {id}")),
        Err(error) => app.notice(error),
    }
}

fn cmd_sessions(app: &mut App, _rest: &str) {
    if !require_idle(app) {
        return;
    }
    if let Err(error) = app.open_picker(PickerKind::Sessions) {
        app.notice(error);
    }
}

fn cmd_resume(app: &mut App, rest: &str) {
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
    let peer = if session.meta.swarm {
        match session.open_peer(&app.home) {
            Ok(peer) => Some(peer),
            Err(error) => {
                app.notice(format!("cannot join peers: {error}"));
                return;
            }
        }
    } else {
        None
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

fn cmd_rename(app: &mut App, rest: &str) {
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

fn cmd_rm(app: &mut App, rest: &str) {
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

fn cmd_archive(app: &mut App, rest: &str) {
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

fn cmd_unarchive(app: &mut App, rest: &str) {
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

fn cmd_model(app: &mut App, rest: &str) {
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

fn cmd_effort(app: &mut App, rest: &str) {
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

fn cmd_tool(app: &mut App, rest: &str) {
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

fn cmd_window(app: &mut App, rest: &str) {
    if !require_idle(app) {
        return;
    }
    let rest = rest.trim();
    if rest.is_empty() {
        match app.context_window_override() {
            Some(window) => app.notice(format!(
                "context window is manually set to {}; use /window off to restore the model window",
                super::render::format_tokens(window)
            )),
            None => app.notice("Usage: /window <size|off> (e.g. 200k, 1m, or a token count)"),
        }
        return;
    }
    if matches!(
        rest.to_ascii_lowercase().as_str(),
        "off" | "auto" | "default" | "clear" | "reset"
    ) {
        match app.set_context_window_override(None) {
            Ok(message) => app.notice(message),
            Err(error) => app.notice(error),
        }
        return;
    }
    let Some(window) = parse_window_size(rest) else {
        app.notice("Invalid window size; use tokens with k/m suffix (e.g. 200k, 1m) or off");
        return;
    };
    match app.set_context_window_override(Some(window)) {
        Ok(message) => app.notice(message),
        Err(error) => app.notice(error),
    }
}

fn parse_window_size(text: &str) -> Option<u64> {
    let text = text.trim().to_ascii_lowercase();
    let (number, multiplier) = match text.strip_suffix('k') {
        Some(number) => (number, 1_000u64),
        None => match text.strip_suffix('m') {
            Some(number) => (number, 1_000_000u64),
            None => (text.as_str(), 1u64),
        },
    };
    if number.is_empty()
        || !number
            .chars()
            .all(|character| character.is_ascii_digit() || character == '.')
        || number.matches('.').count() > 1
    {
        return None;
    }
    let value: f64 = number.parse().ok()?;
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    let tokens = (value * multiplier as f64).round();
    if !tokens.is_finite() || tokens < 1.0 || tokens > u64::MAX as f64 {
        return None;
    }
    Some(tokens as u64)
}

fn cmd_context(app: &mut App, _rest: &str) {
    if !require_idle(app) {
        return;
    }
    if let Err(error) = app.open_picker(PickerKind::Context) {
        app.notice(error);
    }
}

fn cmd_drop(app: &mut App, rest: &str) {
    if !require_idle(app) {
        return;
    }
    let Some(info) = app.info.clone() else {
        app.notice("No active session");
        return;
    };
    let old_id = info.session_id;
    let old_short: String = old_id.chars().take(8).collect();
    // Release the session lock and peering lease before deleting the session
    // directory; Session::remove also clears the deleted session's member entry.
    drop(app.active.take());
    if let Err(error) = Session::remove(&app.home, &old_id) {
        app.notice(format!("drop failed: {error}"));
        if let Ok(session) = Session::open(&app.home, &old_id) {
            let runtime = session.runtime(&app.extra_dirs);
            let peer = if session.meta.swarm {
                session.open_peer(&app.home).map(Some)
            } else {
                Ok(None)
            };
            if let (Ok(runtime), Ok(peer)) = (runtime, peer) {
                let _ = app.install_session(
                    Handle {
                        session,
                        runtime,
                        peer,
                    },
                    false,
                );
            }
        }
        return;
    }
    let title = (!rest.is_empty()).then_some(rest);
    match start_new_session(app, title) {
        Ok(id) => app.notice(format!("dropped session {old_short}; new session {id}")),
        Err(error) => app.notice(format!("dropped session {old_short}, but {error}")),
    }
}

fn cmd_clear(app: &mut App, _rest: &str) {
    if !require_idle(app) {
        return;
    }
    match app.clear_context() {
        Ok(()) => app.notice("cleared transcript; context starts fresh"),
        Err(error) => app.notice(format!("clear failed: {error}")),
    }
}

fn cmd_restore(app: &mut App, _rest: &str) {
    if !require_idle(app) {
        return;
    }
    match app.restore_context() {
        Ok(()) => app.notice("restored transcript.json from last_good.json"),
        Err(error) => app.notice(format!("restore failed: {error}")),
    }
}

fn cmd_run(app: &mut App, rest: &str) {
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
    if app
        .active
        .as_ref()
        .and_then(|handle| handle.runtime.manifest(tool))
        .is_none()
    {
        app.notice(format!("Unknown code mode {tool}"));
        return;
    }
    let Some(mut handle) = app.active.take() else {
        return;
    };
    let tool = tool.to_string();
    let code = code.to_string();
    let args = CellArgs {
        action: CellAction::Eval,
        code: code.clone(),
        description: "user cell".to_string(),
        editing: Vec::new(),
        timeout_s: None,
    };
    let call_id = format!("user-{}", app.tick);
    let cancel = CancelToken::new();
    let cancel_thread = cancel.clone();
    let tx = app.tx.clone();
    let tool_thread = tool.clone();
    let code_thread = code.clone();
    let call_id_thread = call_id.clone();
    let join = std::thread::spawn(move || {
        let outcome = handle.runtime.execute(&tool_thread, &args, &cancel_thread);
        handle.session.journal(serde_json::json!({
            "event": "user_cell",
            "tool": tool_thread.as_str(),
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
        let cell = CellView {
            call_id: call_id_thread,
            tool: tool_thread,
            action: "eval".to_string(),
            description: "user cell".to_string(),
            code: code_thread,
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
        };
        let _ = tx.send(TuiMessage::UserCell {
            handle: Box::new(handle),
            cell: Box::new(cell),
        });
    });
    app.items.push(Item::Cell(CellView {
        call_id,
        tool: tool.clone(),
        action: "eval".to_string(),
        description: "user cell".to_string(),
        code,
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
        expanded: true,
        output_expanded: false,
        expanded_diffs: Default::default(),
    }));
    app.view.auto_scroll = true;
    app.status = "running".to_string();
    app.notice(format!("user cell {tool} running… (Esc/Ctrl+C to cancel)"));
    app.running = Some(RunningState {
        cancel,
        steer: None,
        queue: None,
        started: Instant::now(),
        _join: join,
    });
}

fn cmd_stats(app: &mut App, rest: &str) {
    if rest.trim() == "text" {
        let Some(info) = app.info.as_ref() else {
            app.notice("No active session");
            return;
        };
        let (all_summary, scopes) =
            collect_stats_scopes(&app.home, &info.session_id, &info.title, &info.dir);
        if scopes.is_empty() {
            app.notice("No harness metrics recorded yet");
            return;
        }
        let mut out = String::new();
        if let Some(current) = scopes.iter().find(|scope| scope.is_current) {
            out.push_str(&stats_scope_detail("this session", &current.summary, None));
        } else {
            out.push_str("scope    this session\n  no metrics recorded\n");
        }
        out.push('\n');
        out.push_str(&stats_scope_detail(
            "all sessions",
            &all_summary,
            Some(&scopes),
        ));
        app.items.push(Item::Notice(out.trim_end().to_string()));
        app.view.auto_scroll = true;
    } else if let Err(error) = app.open_stats_overlay() {
        app.notice(error);
    }
}

fn cmd_find(app: &mut App, rest: &str) {
    app.search_open(rest.trim());
}

fn cmd_queue(app: &mut App, _rest: &str) {
    if let Err(error) = app.open_picker(PickerKind::Queue) {
        app.notice(error);
    }
}

fn cmd_swarm(app: &mut App, rest: &str) {
    if !require_idle(app) {
        return;
    }
    let arg = rest.trim().to_ascii_lowercase();
    if arg.is_empty() {
        if let Err(error) = app.open_picker(PickerKind::Swarm) {
            app.notice(error);
        }
        return;
    }
    match arg.as_str() {
        "on" | "enable" | "true" | "1" => match app.set_swarm(true) {
            Ok(message) => app.notice(message),
            Err(error) => app.notice(error),
        },
        "off" | "disable" | "false" | "0" => match app.set_swarm(false) {
            Ok(message) => app.notice(message),
            Err(error) => app.notice(error),
        },
        other => app.notice(format!(
            "Unknown swarm setting {other}; use /swarm to pick on/off"
        )),
    }
}

fn cmd_peers(app: &mut App, _rest: &str) {
    if !app.swarm_enabled() {
        app.notice("swarm is off; use /swarm on");
        return;
    }
    if let Err(error) = app.open_peers_overlay() {
        app.notice(error);
    }
}

fn cmd_plan(app: &mut App, rest: &str) {
    if !require_idle(app) {
        return;
    }
    if !app.swarm_enabled() {
        app.notice("swarm is off; use /swarm on");
        return;
    }
    let Some(handle) = app.active.as_mut() else {
        return;
    };
    let Some(peer) = handle.peer.as_mut() else {
        app.notice("swarm is off; use /swarm on");
        return;
    };
    match peer.write_plan(rest) {
        Ok(()) => {
            app.notice("updated outbox plan");
            app.refresh_peers();
        }
        Err(error) => app.notice(format!("plan update failed: {error}")),
    }
}

fn cmd_say(app: &mut App, rest: &str) {
    if !app.swarm_enabled() {
        app.notice("swarm is off; use /swarm on");
        return;
    }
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
    match crate::peering::send_message(app.home.root(), &info.cwd, &info.session_id, &target, text)
    {
        Ok(()) => app.notice(format!("message sent to {target}")),
        Err(error) => app.notice(format!("send failed: {error}")),
    }
}

fn cmd_refresh(app: &mut App, _rest: &str) {
    app.refresh_models();
    app.refresh_peers();
    app.refresh_sessions();
    app.refresh_context();
    app.notice("refreshed models, peers and sessions");
}

fn help_sections() -> Vec<(&'static str, String)> {
    let commands = [
        "/help · open this help overlay",
        "/model · pick a magpie model (also F2)",
        "/effort · pick reasoning effort (also F3)",
        "/tool · pick code mode (also F4)",
        "/window <size|off> · override context window for the meter/UI (e.g. 200k, 1m)",
        "/run <tool> <code> · run a cell directly in the live notebook",
        "/context · browse transcript items; Ctrl+D/Delete removes one",
        "/drop [title] · delete current session and start a new one · /restore · restore last_good.json",
        "/stats · open harness metrics overlay (/stats text prints summary)",
        "/find <text> · search transcript (Ctrl+F opens the search bar)",
        "/queue · manage queued follow-up messages (Enter edit, Ctrl+Enter steer now, Alt+↑↓ reorder, Delete remove)",
        "/swarm [on|off] · pick shared-field/swarm mode for this session (default on)",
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
    ];
    let keys = [
        "Enter send · Ctrl+J or Alt+Enter newline · Esc interrupt/clear",
        "↑/↓ input history when the composer is empty · Alt/Ctrl+↑↓ anywhere · PageUp/PageDown scroll · Ctrl+End follow bottom · Ctrl+O expand work/activities/cells",
        "Ctrl+V paste image/text/files · files become [FileN] path tokens · large text becomes [BlockN] · Backspace removes the last token · Ctrl+U clear line · Ctrl+W delete word",
        "Ctrl+F find · Ctrl+R reasoning",
        "F2 model · F3 effort · F4 tool · F5 refresh",
        "Ctrl+C cancel/clear · double Ctrl+C on empty input to quit · Ctrl+Q quit",
    ];
    let mouse = [
        "Click Worked/activity/cell headers to toggle · wheel scrolls transcript · click picker/overlay rows.",
        "Footer shows model, effort, mode, cwd and session; context %, cache and peers live in /stats and /peers.",
    ];
    vec![
        (
            "Commands",
            format!(
                "Type / in the composer for the live palette.\n\n{}",
                commands.join("\n")
            ),
        ),
        ("Keys", keys.join("\n")),
        ("Mouse & footer", mouse.join("\n")),
    ]
}

#[cfg(test)]
mod tests {
    use super::{handle_command, parse_window_size};

    #[test]
    fn window_sizes_support_plain_k_and_m_suffixes() {
        assert_eq!(parse_window_size("200000"), Some(200_000));
        assert_eq!(parse_window_size("200k"), Some(200_000));
        assert_eq!(parse_window_size("128K"), Some(128_000));
        assert_eq!(parse_window_size("1m"), Some(1_000_000));
        assert_eq!(parse_window_size("1M"), Some(1_000_000));
        assert_eq!(parse_window_size("1.5m"), Some(1_500_000));
    }

    #[test]
    fn window_sizes_reject_invalid_values() {
        assert_eq!(parse_window_size(""), None);
        assert_eq!(parse_window_size("0"), None);
        assert_eq!(parse_window_size("-1"), None);
        assert_eq!(parse_window_size("k"), None);
        assert_eq!(parse_window_size("1.2.3m"), None);
        assert_eq!(parse_window_size("abc"), None);
        assert_eq!(parse_window_size("1e5"), None);
    }

    #[test]
    fn drop_command_deletes_current_session_and_starts_a_new_one() {
        use crate::core::code_mode::CodeModeRuntime;
        use crate::host::{Config, Home, Session};
        use crate::tui::state::{App, Handle, Item};
        use std::collections::BTreeMap;
        use std::sync::mpsc::channel;

        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path().join("home"));
        let session = Session::create(&home, temp.path(), Some("old"), Some("bash"), None).unwrap();
        let old_id = session.meta.id.clone();
        let old_dir = session.dir.clone();
        let runtime = CodeModeRuntime::new(temp.path(), &session.dir, BTreeMap::new()).unwrap();
        let peer = session.open_peer(&home).unwrap();
        let (tx, _rx) = channel();
        let mut app = App::new(
            home,
            Config::default(),
            Vec::new(),
            tx,
            temp.path().to_path_buf(),
        );
        app.install_session(
            Handle {
                session,
                runtime,
                peer: Some(peer),
            },
            true,
        )
        .unwrap();
        app.items.push(Item::User {
            text: "old transcript".into(),
            images: Vec::new(),
        });

        handle_command(&mut app, "/drop");

        assert!(
            !old_dir.exists(),
            "dropped session directory should be removed"
        );
        let info = app.info.as_ref().expect("active new session");
        assert_ne!(info.session_id, old_id);
        assert!(info.dir.is_dir());
        assert!(app.items.is_empty());
        assert!(app.active.is_some());
        assert!(!app.sessions.iter().any(|meta| meta.id == old_id));
    }
    #[test]
    fn help_command_opens_a_scrollable_overlay() {
        use crate::host::{Config, Home};
        use crate::tui::state::App;
        use std::sync::mpsc::channel;

        let temp = tempfile::tempdir().unwrap();
        let (tx, _rx) = channel();
        let mut app = App::new(
            Home::at(temp.path()),
            Config::default(),
            Vec::new(),
            tx,
            temp.path().to_path_buf(),
        );
        handle_command(&mut app, "/help");
        let overlay = app.help_overlay.as_ref().expect("help overlay opens");
        assert!(overlay.items.len() >= 3);
        assert!(
            overlay
                .items
                .iter()
                .any(|item| item.detail.contains("/swarm")),
            "commands section lists /swarm"
        );
        assert!(
            app.items.is_empty(),
            "help must not be dumped into the transcript"
        );
        assert!(app.active_overlay().is_some());
    }

    #[test]
    fn swarm_command_toggles_peer_participation_and_persists() {
        use crate::core::code_mode::CodeModeRuntime;
        use crate::host::{Config, Home, Session};
        use crate::tui::state::{App, Handle, PickerKind};
        use std::collections::BTreeMap;
        use std::sync::mpsc::channel;

        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path().join("home"));
        let session =
            Session::create(&home, temp.path(), Some("swarm"), Some("bash"), None).unwrap();
        let id = session.meta.id.clone();
        let runtime = CodeModeRuntime::new(temp.path(), &session.dir, BTreeMap::new()).unwrap();
        let peer = session.open_peer(&home).unwrap();
        let (tx, _rx) = channel();
        let mut app = App::new(
            home.clone(),
            Config::default(),
            Vec::new(),
            tx,
            temp.path().to_path_buf(),
        );
        app.install_session(
            Handle {
                session,
                runtime,
                peer: Some(peer),
            },
            true,
        )
        .unwrap();
        assert!(app.swarm_enabled());

        let meta_path = home.session_dir(&id).join("meta.json");
        handle_command(&mut app, "/swarm off");
        assert!(!app.swarm_enabled());
        assert!(app.active.as_ref().unwrap().peer.is_none());
        let meta: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&meta_path).unwrap()).unwrap();
        assert_eq!(meta["swarm"], false);

        handle_command(&mut app, "/swarm on");
        assert!(app.swarm_enabled());
        assert!(app.active.as_ref().unwrap().peer.is_some());
        let meta: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&meta_path).unwrap()).unwrap();
        assert_eq!(meta["swarm"], true);

        handle_command(&mut app, "/swarm");
        let picker = app.picker.as_ref().expect("swarm picker opens");
        assert_eq!(picker.kind, PickerKind::Swarm);
        assert_eq!(picker.items.len(), 2, "on/off choices");
        assert_eq!(
            picker.selected_item().map(|item| item.value.as_str()),
            Some("on")
        );
        app.picker = None;
        let message = app.apply_picker_value(PickerKind::Swarm, "off").unwrap();
        assert!(message.contains("swarm off"));
        assert!(!app.swarm_enabled());
        assert!(app.active.as_ref().unwrap().peer.is_none());
    }
    #[test]
    fn peer_message_wake_is_deduped_and_skips_seen_messages() {
        use crate::core::code_mode::CodeModeRuntime;
        use crate::host::{Config, Home, Session};
        use crate::peering::Message;
        use crate::tui::state::{App, Handle};
        use std::collections::BTreeMap;
        use std::sync::mpsc::channel;

        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path().join("home"));
        let session =
            Session::create(&home, temp.path(), Some("wake"), Some("bash"), None).unwrap();
        let runtime = CodeModeRuntime::new(temp.path(), &session.dir, BTreeMap::new()).unwrap();
        let peer = session.open_peer(&home).unwrap();
        let (tx, _rx) = channel();
        let mut app = App::new(
            home.clone(),
            Config::default(),
            Vec::new(),
            tx,
            temp.path().to_path_buf(),
        );
        app.install_session(
            Handle {
                session,
                runtime,
                peer: Some(peer),
            },
            true,
        )
        .unwrap();
        assert!(app.swarm_enabled());
        let message = |id: &str| Message {
            id: id.to_string(),
            from: "peer".to_string(),
            from_name: "scout".to_string(),
            to: "*".to_string(),
            text: "hello".to_string(),
            timestamp_ms: 0,
        };
        app.peer_inbox.messages.push(message("m1"));
        assert!(app.next_peer_wake().is_some());
        assert!(app.next_peer_wake().is_none());

        let dir = app.info.as_ref().unwrap().dir.clone();
        crate::peering::mark_messages_read(&dir, &["m1".to_string()]).unwrap();
        app.peer_inbox.wake_seen.clear();
        assert!(app.next_peer_wake().is_none());

        app.peer_inbox.messages.push(message("m2"));
        assert!(app.next_peer_wake().is_some());
        app.swarm = false;
        app.peer_inbox.messages.push(message("m3"));
        assert!(app.next_peer_wake().is_none());
    }
    #[test]
    fn new_peer_messages_render_once_even_while_running() {
        use crate::core::code_mode::CodeModeRuntime;
        use crate::host::{Config, Home, Session};
        use crate::tui::state::{App, Handle, Item};
        use std::collections::BTreeMap;
        use std::sync::mpsc::channel;

        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path().join("home"));
        let session =
            Session::create(&home, temp.path(), Some("tui"), Some("bash"), None).unwrap();
        let session_id = session.meta.id.clone();
        let runtime = CodeModeRuntime::new(temp.path(), &session.dir, BTreeMap::new()).unwrap();
        let peer = session.open_peer(&home).unwrap();
        crate::peering::send_message(
            home.root(),
            temp.path(),
            "peer-x",
            &session_id,
            "hello there",
        )
        .unwrap();
        let (tx, _rx) = channel();
        let mut app = App::new(
            home.clone(),
            Config::default(),
            Vec::new(),
            tx,
            temp.path().to_path_buf(),
        );
        app.install_session(
            Handle {
                session,
                runtime,
                peer: Some(peer),
            },
            true,
        )
        .unwrap();
        let count = |app: &App| {
            app.items
                .iter()
                .filter(|item| matches!(item, Item::PeerMessage { .. }))
                .count()
        };
        assert_eq!(count(&app), 1);
        app.refresh_peers();
        assert_eq!(count(&app), 1);
        let _ = app.next_peer_wake();
        assert_eq!(count(&app), 1);
    }
    #[test]
    fn peer_message_auto_wake_respects_turn_budget() {
        use crate::core::code_mode::CodeModeRuntime;
        use crate::host::{Config, Home, Session};
        use crate::peering::Message;
        use crate::tui::state::{App, Handle};
        use std::collections::BTreeMap;
        use std::sync::mpsc::channel;

        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path().join("home"));
        let session =
            Session::create(&home, temp.path(), Some("wake"), Some("bash"), None).unwrap();
        let runtime = CodeModeRuntime::new(temp.path(), &session.dir, BTreeMap::new()).unwrap();
        let peer = session.open_peer(&home).unwrap();
        let (tx, _rx) = channel();
        let mut app = App::new(
            home.clone(),
            Config::default(),
            Vec::new(),
            tx,
            temp.path().to_path_buf(),
        );
        app.install_session(
            Handle {
                session,
                runtime,
                peer: Some(peer),
            },
            true,
        )
        .unwrap();
        let message = |id: &str| Message {
            id: id.to_string(),
            from: "peer".to_string(),
            from_name: "scout".to_string(),
            to: "*".to_string(),
            text: "hello".to_string(),
            timestamp_ms: 0,
        };
        app.config.workers.auto_wake_max_turns = 1;
        app.peer_inbox.messages.push(message("m1"));
        let first = app.next_peer_wake().expect("first wake");
        assert_eq!(first.id, "m1");
        app.peer_inbox.messages.push(message("m2"));
        assert!(app.next_peer_wake().is_none(), "budget exhausted");
        assert!(!app.peer_inbox.wake_seen.contains("m2"));
        app.peer_inbox.reset_wake_budget(); // user message resets the budget
        let second = app.next_peer_wake().expect("after reset");
        assert_eq!(second.id, "m2");
        app.config.workers.auto_wake_max_turns = 0;
        app.peer_inbox.messages.push(message("m3"));
        assert!(app.next_peer_wake().is_none(), "zero disables auto wake");
    }
}

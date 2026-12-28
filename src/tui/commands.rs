//! Slash command implementations and their dispatcher.

use super::{require_idle, resolve_session_id};
use crate::core::cancel::CancelToken;
use crate::core::code_mode::{CellAction, CellArgs};
use crate::host::Session;
use crate::tui::state::{
    App, CellView, Handle, Item, PickerKind, RunningState, SLASH_COMMANDS, SlashCommand,
    TuiMessage, collect_stats_scopes, find_slash_command, stats_scope_detail,
};
use std::time::Instant;

pub fn handle_command(app: &mut App, line: &str) {
    let body = line.trim_start_matches('/').trim();
    let (command, rest) = match body.split_once(char::is_whitespace) {
        Some((command, rest)) => (command, rest.trim()),
        None => (body, ""),
    };
    if command.is_empty() {
        app.notice("Type /help for the command list, or type / to open the palette");
        return;
    }
    let Some(spec) = find_slash_command(command) else {
        app.notice(unknown_slash_notice(command));
        return;
    };
    match spec.name {
        "help" => cmd_help(app, rest),
        "quit" => cmd_quit(app, rest),
        "new" => cmd_new(app, rest),
        "sessions" => cmd_sessions(app, rest),
        "rename" => cmd_rename(app, rest),
        "rm" => cmd_rm(app, rest),
        "model" => cmd_model(app, rest),
        "effort" => cmd_effort(app, rest),
        "tool" => cmd_tool(app, rest),
        "window" => cmd_window(app, rest),
        "context" => cmd_context(app, rest),
        "drop" => cmd_drop(app, rest),
        "clear" => cmd_clear(app, rest),
        "restore" => cmd_restore(app, rest),
        "run" => cmd_run(app, rest),
        "stats" => cmd_stats(app, rest),
        "find" => cmd_find(app, rest),
        "swarm" => cmd_swarm(app, rest),
        "peers" => cmd_peers(app, rest),
        "jobs" => cmd_jobs(app, rest),
        "refresh" => cmd_refresh(app, rest),
        other => app.notice(unknown_slash_notice(other)),
    }
}

fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0usize; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        current[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            current[j + 1] = (previous[j + 1] + 1)
                .min(current[j] + 1)
                .min(previous[j] + cost);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[b.len()]
}

fn suggest_command(name: &str) -> Option<&'static str> {
    let needle = name.to_lowercase();
    let mut best: Option<(usize, &'static str)> = None;
    for command in SLASH_COMMANDS {
        for candidate in command.names() {
            let lower = candidate.to_lowercase();
            let mut distance = edit_distance(&needle, &lower);
            if lower.starts_with(&needle) || needle.starts_with(&lower) {
                distance = distance.min(1);
            }
            if best.map_or(true, |(current, _)| distance < current) {
                best = Some((distance, candidate));
            }
        }
    }
    best.filter(|(distance, _)| *distance <= 3)
        .map(|(_, candidate)| candidate)
}

fn unknown_slash_notice(command: &str) -> String {
    match suggest_command(command) {
        Some(suggestion) => {
            format!("Unknown command /{command}; did you mean /{suggestion}? Try /help")
        }
        None => format!("Unknown command /{command}; try /help"),
    }
}

fn cmd_help(app: &mut App, _rest: &str) {
    if let Err(error) = app.open_help_overlay(help_sections()) {
        app.notice(error);
    }
}

fn cmd_quit(app: &mut App, _rest: &str) {
    for tab in &app.tabs {
        if let Some(running) = &tab.running {
            running.cancel.cancel();
        }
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
    let session = Session::create(
        &app.home,
        &cwd,
        title,
        Some(&tool),
        current_model.as_deref(),
    )
    .map_err(|error| format!("cannot create session: {error}"))?;
    let mut session = session;
    if let Some(effort) = app.current_effort() {
        let _ = session.set_reasoning_effort(Some(&effort));
    }
    let runtime = session
        .runtime(&app.extra_dirs)
        .map_err(|error| format!("cannot start runtime: {error}"))?;
    let peer = session
        .open_peer(&app.home)
        .map_err(|error| format!("cannot join peers: {error}"))?;
    let id = session.meta.id.clone();
    app.open_session_tab(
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
    let title = (!rest.is_empty()).then_some(rest);
    match start_new_session(app, title) {
        Ok(id) => app.notice(format!("new session {id}")),
        Err(error) => app.notice(error),
    }
}

fn cmd_sessions(app: &mut App, rest: &str) {
    if rest.is_empty() {
        if let Err(error) = app.open_picker(PickerKind::Sessions) {
            app.notice(error);
        }
        return;
    }
    app.refresh_sessions();
    let Some(id) = resolve_session_id(app, rest) else {
        app.notice(format!("No unique session matches {rest:?}"));
        return;
    };
    match app.open_session_by_id(&id) {
        Ok(message) => app.notice(message),
        Err(error) => app.notice(error),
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

fn cmd_model(app: &mut App, rest: &str) {
    if rest.is_empty() || rest == "list" {
        if let Err(error) = app.open_picker(PickerKind::Model) {
            app.notice(error);
        }
    } else if rest == "refresh" {
        app.refresh_models();
        let model_error = app.model_error.clone();
        match model_error {
            Some(error) => app.notice(error),
            None => {
                let count = app.models.len();
                app.notice(format!("loaded {count} models from magpie"));
                if let Err(error) = app.open_picker(PickerKind::Model) {
                    app.notice(error);
                }
            }
        }
    } else {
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
        if let Err(error) = app.open_picker(PickerKind::Effort) {
            app.notice(error);
        }
    } else {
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
        if let Err(error) = app.open_picker(PickerKind::Tool) {
            app.notice(error);
        }
    } else {
        if rest != "auto" {
            let exists = app.available_tools.iter().any(|name| name == rest);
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
    let tab_index = app.active_tab;
    // Release the session lock and peering lease before deleting the session
    // directory; Session::remove also clears the deleted session's member entry.
    drop(app.tabs[tab_index].active.take());
    if let Err(error) = Session::remove(&app.home, &old_id) {
        app.notice(format!("drop failed: {error}"));
        if let Ok(session) = Session::open(&app.home, &old_id) {
            let runtime = session.runtime(&app.extra_dirs);
            let peer = session.open_peer(&app.home);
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
    app.remove_tab(tab_index);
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
    app.notice(format!(
        "user cell {tool} running… (Esc twice / Ctrl+C to cancel)"
    ));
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

fn swarm_task_prompt(task: &str) -> String {
    format!(
        "[/swarm] {task}\n\n这是用户交给你的 swarm 任务。先理解任务与仓库现状，评估复杂度：简单任务直接完成；复杂任务按可独立并行的子问题用 \"$DOT_CODE_EXE\" field spawn --name <name> --role <role> \"<明确子任务>\" 拆分子 Worker（遵守 workers 预算），所有 Worker 在同一 worktree 共享同一共享场。用 field append/read/wait 同步目标、claim、约定、发现和结果；不要为了拆而拆，最后汇总并验证。"
    )
}

fn cmd_swarm(app: &mut App, rest: &str) {
    let task = rest.trim();
    if task.is_empty() {
        app.notice("Usage: /swarm <task> — 提交一个 swarm 任务（模型按难度决定是否拆子 Worker）");
        return;
    }
    let text = swarm_task_prompt(task);
    if app.running.is_some() {
        super::enqueue_followup(app, text, Vec::new());
        app.notice(
            "queued swarm task for the next tool call (Ctrl+Enter steers now)",
        );
        return;
    }
    if app.active.is_none() {
        app.notice("No active session");
        return;
    }
    super::start_turn(app, text, Vec::new());
}

fn cmd_peers(app: &mut App, _rest: &str) {
    if let Err(error) = app.open_peers_overlay() {
        app.notice(error);
    }
}

fn cmd_jobs(app: &mut App, _rest: &str) {
    if let Err(error) = app.open_jobs_overlay() {
        app.notice(error);
    }
}

fn cmd_refresh(app: &mut App, _rest: &str) {
    app.refresh_models();
    app.refresh_peers();
    app.refresh_sessions();
    app.refresh_context();
    app.refresh_jobs_panel();
    app.refresh_jobs_overlay();
    app.notice("refreshed models, peers and sessions");
}

fn command_help_line(command: &SlashCommand) -> String {
    let aliases = if command.aliases.is_empty() {
        String::new()
    } else {
        format!(
            " (alias {})",
            command
                .aliases
                .iter()
                .map(|alias| format!("/{alias}"))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    format!("  {}{} · {}", command.usage, aliases, command.description)
}

fn help_sections() -> Vec<(&'static str, String)> {
    let commands = SLASH_COMMANDS
        .iter()
        .map(command_help_line)
        .collect::<Vec<_>>()
        .join("\n");
    vec![("Commands", commands)]
}

#[cfg(test)]
mod tests {
    use super::{handle_command, parse_window_size, suggest_command};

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
                peer,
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
        assert_eq!(overlay.items.len(), 1, "help only lists commands");
        assert!(
            overlay
                .items
                .iter()
                .any(|item| item.detail.contains("/swarm")),
            "commands section lists /swarm"
        );
        assert!(!overlay.items[0].detail.contains("Keys"));
        assert!(!overlay.items[0].detail.contains("Mouse"));
        assert!(
            app.items.is_empty(),
            "help must not be dumped into the transcript"
        );
        assert!(app.active_overlay().is_some());
    }

    #[test]
    fn help_is_generated_from_the_command_table() {
        use crate::host::{Config, Home};
        use crate::tui::state::{App, SLASH_COMMANDS};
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
        let text: String = overlay
            .items
            .iter()
            .map(|item| item.detail.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        for command in SLASH_COMMANDS {
            assert!(
                text.contains(command.usage),
                "help is missing {} ({})",
                command.name,
                command.usage
            );
        }
        assert!(text.contains("(alias /resume, /ls)"), "{text}");
        for removed in ["/archive", "/unarchive", "/queue", "/say"] {
            assert!(
                !text.lines().any(|line| line.trim_start().starts_with(removed)),
                "removed command {removed} leaked: {text}"
            );
        }
        assert_eq!(
            text.lines()
                .filter(|line| line.trim_start().starts_with("/sessions"))
                .count(),
            1,
            "merged session command must appear once: {text}"
        );
    }

    #[test]
    fn unknown_slash_command_suggests_nearest_command() {
        use crate::host::{Config, Home};
        use crate::tui::state::App;
        use std::sync::mpsc::channel;

        assert_eq!(suggest_command("serch"), Some("search"));
        assert_eq!(suggest_command("resum"), Some("resume"));
        assert_eq!(suggest_command("zzzz"), None);

        let temp = tempfile::tempdir().unwrap();
        let (tx, _rx) = channel();
        let mut app = App::new(
            Home::at(temp.path()),
            Config::default(),
            Vec::new(),
            tx,
            temp.path().to_path_buf(),
        );
        handle_command(&mut app, "/serch abc");
        let notice = app.notices.last().unwrap();
        assert!(
            notice.contains("Unknown command /serch")
                && notice.contains("did you mean /search"),
            "{notice}"
        );
        assert!(app.items.is_empty(), "unknown slash must not reach the model");

        handle_command(&mut app, "/resum");
        assert!(
            app.notices
                .last()
                .unwrap()
                .contains("did you mean /resume"),
            "{:?}",
            app.notices.last()
        );

        handle_command(&mut app, "/zzzz");
        let notice = app.notices.last().unwrap();
        assert!(
            notice.contains("Unknown command /zzzz") && !notice.contains("did you mean"),
            "{notice}"
        );

        handle_command(&mut app, "/");
        assert!(app.notices.last().unwrap().contains("/help"));
    }

    #[test]
    fn slash_aliases_are_case_insensitive() {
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
        handle_command(&mut app, "/RELOAD");
        assert!(
            app.notices
                .last()
                .unwrap()
                .contains("refreshed models, peers and sessions"),
            "{:?}",
            app.notices.last()
        );
        handle_command(&mut app, "/?");
        assert!(app.help_overlay.is_some());
    }

    #[test]
    fn swarm_command_requires_task_and_wraps_prompt() {
        use crate::host::{Config, Home};
        use crate::tui::state::App;
        use std::sync::mpsc::channel;

        let prompt = super::swarm_task_prompt("重构 parser 并补测试");
        assert!(prompt.contains("重构 parser 并补测试"));
        assert!(prompt.contains("field spawn"));
        assert!(prompt.contains("worktree"));
        let temp = tempfile::tempdir().unwrap();
        let (tx, _rx) = channel();
        let mut app = App::new(
            Home::at(temp.path()),
            Config::default(),
            Vec::new(),
            tx,
            temp.path().to_path_buf(),
        );
        handle_command(&mut app, "/swarm");
        assert!(
            app.notices
                .last()
                .is_some_and(|notice| notice.contains("Usage: /swarm")),
            "{:?}",
            app.notices.last()
        );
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
                peer,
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
        app.peer_inbox.messages.push(message("m1"));
        assert!(app.next_peer_wake().is_some());
        assert!(app.next_peer_wake().is_none());

        let dir = app.info.as_ref().unwrap().dir.clone();
        crate::peering::mark_messages_read(&dir, &["m1".to_string()]).unwrap();
        app.peer_inbox.wake_seen.clear();
        assert!(app.next_peer_wake().is_none());

        app.peer_inbox.messages.push(message("m2"));
        assert!(app.next_peer_wake().is_some());
        app.config.workers.auto_wake_max_turns = 0;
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
        let session = Session::create(&home, temp.path(), Some("tui"), Some("bash"), None).unwrap();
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
                peer,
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
                peer,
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
    #[test]
    fn interactive_slash_commands_apply_immediately_during_turn() {
        use crate::core::cancel::CancelToken;
        use crate::host::{Config, Home};
        use crate::tui::state::{App, RunningState};
        use std::sync::mpsc::channel;
        use std::time::Instant;

        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path());
        let (tx, _rx) = channel();
        let mut app = App::new(
            home,
            Config::default(),
            Vec::new(),
            tx,
            temp.path().to_path_buf(),
        );
        app.running = Some(RunningState {
            cancel: CancelToken::new(),
            steer: None,
            queue: None,
            started: Instant::now(),
            _join: std::thread::spawn(|| {}),
        });
        handle_command(&mut app, "/window 200k");
        assert_eq!(app.context_window, Some(200_000));
        assert_eq!(app.pending_session_window, Some(Some(200_000)));
        handle_command(&mut app, "/effort high");
        assert_eq!(app.pending_session_effort, Some(Some("high".to_string())));
        assert_eq!(app.current_effort().as_deref(), Some("high"));
        handle_command(&mut app, "/swarm 做一件事");
        assert_eq!(app.followups.len(), 1);
        assert!(app.followups[0].text.contains("做一件事"));
    }

    #[test]
    fn jobs_command_opens_overlay_from_session_job_records() {
        use crate::host::{Config, Home};
        use crate::model::OverlayKind;
        use crate::tui::state::{ActiveInfo, App};
        use std::sync::mpsc::channel;

        let temp = tempfile::tempdir().unwrap();
        let session_dir = temp.path().join("session");
        std::fs::create_dir_all(&session_dir).unwrap();
        let (tx, _rx) = channel();
        let mut app = App::new(
            Home::at(temp.path()),
            Config::default(),
            Vec::new(),
            tx,
            temp.path().to_path_buf(),
        );
        app.info = Some(ActiveInfo {
            session_id: "s".into(),
            title: "t".into(),
            name: None,
            role: None,
            cwd: temp.path().to_path_buf(),
            tool: "auto".into(),
            model: None,
            effort: None,
            context_window_override: None,
            dir: session_dir.clone(),
        });
        handle_command(&mut app, "/jobs");
        assert!(
            app.notices
                .last()
                .is_some_and(|notice| notice.contains("No managed jobs")),
            "{:?}",
            app.notices.last()
        );

        let jobs = session_dir.join("jobs");
        std::fs::create_dir_all(&jobs).unwrap();
        std::fs::write(
            jobs.join("j0001.json"),
            serde_json::json!({
                "id": 1,
                "command": "sleep 30",
                "lifetime": "session",
                "state": "running",
                "exit_code": null,
                "started_ms": 1000,
                "finished_ms": null,
                "timeout_s": 0,
                "pid": 4242,
                "start_ticks": null,
                "output": "j0001.out"
            })
            .to_string(),
        )
        .unwrap();
        std::fs::write(jobs.join("j0001.out"), "still working\n").unwrap();
        handle_command(&mut app, "/jobs");
        let overlay = app.jobs_overlay.as_ref().expect("/jobs overlay opens");
        assert_eq!(overlay.kind, OverlayKind::Jobs);
        assert_eq!(overlay.items.len(), 1);
        assert!(overlay.items[0].label.contains("j0001"));
        assert!(overlay.items[0].badge.contains("running"));
        assert!(overlay.items[0].detail.contains("still working"));
        assert!(app.items.is_empty(), "/jobs must not write the transcript");
        assert!(app.active_overlay().is_some());
        // Filtering goes through the shared overlay model. Use a character
        // that cannot appear in the random temp path or job output.
        app.active_overlay_mut().unwrap().push_char('☃');
        assert!(app.active_overlay().unwrap().filtered.is_empty());
    }
    #[test]
    fn sessions_and_resume_switch_open_tabs_while_a_turn_is_running() {
        use crate::core::cancel::CancelToken;
        use crate::core::code_mode::CodeModeRuntime;
        use crate::host::{Config, Home, Session};
        use crate::tui::state::{App, Handle, PickerKind, RunningState};
        use std::collections::BTreeMap;
        use std::sync::mpsc::channel;
        use std::time::Instant;

        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path().join("home"));
        let (tx, _rx) = channel();
        let mut app = App::new(
            home.clone(),
            Config::default(),
            Vec::new(),
            tx,
            temp.path().to_path_buf(),
        );
        let first = Session::create(&home, temp.path(), Some("first"), Some("bash"), None).unwrap();
        let runtime = CodeModeRuntime::new(temp.path(), &first.dir, BTreeMap::new()).unwrap();
        let peer = first.open_peer(&home).unwrap();
        app.open_session_tab(
            Handle {
                session: first,
                runtime,
                peer,
            },
            true,
        )
        .unwrap();
        let first_id = app.info.as_ref().unwrap().session_id.clone();
        // Simulate a running turn in the current tab.
        let cancel = CancelToken::new();
        app.running = Some(RunningState {
            cancel: cancel.clone(),
            steer: None,
            queue: None,
            started: Instant::now(),
            _join: std::thread::spawn(|| {}),
        });
        app.refresh_sessions();
        // /sessions no longer requires an idle session.
        handle_command(&mut app, "/sessions");
        assert_eq!(
            app.picker.as_ref().map(|picker| picker.kind),
            Some(PickerKind::Sessions)
        );
        app.picker = None;
        // /resume of another session opens a new tab; the first turn keeps running.
        let second =
            Session::create(&home, temp.path(), Some("second"), Some("bash"), None).unwrap();
        let second_id = second.meta.id.clone();
        drop(second);
        app.refresh_sessions();
        handle_command(&mut app, &format!("/resume {second_id}"));
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.active_tab, 1);
        assert_eq!(app.info.as_ref().unwrap().session_id, second_id);
        assert!(
            !cancel.is_cancelled(),
            "switching tabs must not cancel the running turn"
        );
        assert!(app.tabs[0].running.is_some(), "the turn stays in its tab");
        assert_eq!(app.tabs[0].info.as_ref().unwrap().session_id, first_id);
    }
}

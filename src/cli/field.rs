//! `dot-code field` CLI: shared field primitives (append/read/wait/search)
//! plus spawning isomorphic workers into the same workspace field.
use crate::cli::peer::optional_peer_context;
use crate::host::{Config, Home};
use crate::peering::{
    Event, EventQuery, append_field, now_ms, peers_root, query_events, read_field, read_profile,
    search_field, summarize_event, wait_field, write_event,
};
use anyhow::{Result, bail};
use clap::{Args, Subcommand};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Args)]
pub struct FieldArgs {
    #[command(subcommand)]
    command: FieldCommand,
}

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
enum FieldCommand {
    /// Append a free-form text entry to the workspace shared field.
    Append {
        #[arg(long)]
        session: Option<String>,
        #[arg(long)]
        cwd: Option<PathBuf>,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, required = true)]
        text: Vec<String>,
    },
    /// Read shared field entries, optionally after a cursor.
    Read {
        #[arg(long)]
        session: Option<String>,
        #[arg(long)]
        cwd: Option<PathBuf>,
        /// Only entries with event ID greater than this cursor.
        #[arg(long)]
        since: Option<String>,
        /// Maximum entries (default: 50 without --since, all with --since).
        #[arg(long)]
        limit: Option<usize>,
        /// Filter by event kind (e.g. note, edit, plan).
        #[arg(long)]
        kind: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Wait for new shared field entries after a cursor.
    Wait {
        #[arg(long)]
        session: Option<String>,
        #[arg(long)]
        cwd: Option<PathBuf>,
        /// Entry cursor to wait after (default: current field tail).
        #[arg(long)]
        since: Option<String>,
        /// Timeout in seconds.
        #[arg(long, default_value_t = 30)]
        timeout: u64,
        #[arg(long)]
        json: bool,
    },
    /// Search shared field entries for a substring.
    Search {
        #[arg(long)]
        session: Option<String>,
        #[arg(long)]
        cwd: Option<PathBuf>,
        #[arg(long)]
        since: Option<String>,
        #[arg(long, default_value_t = 20)]
        limit: usize,
        #[arg(long)]
        json: bool,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, required = true)]
        query: Vec<String>,
    },
    /// Spawn a new isomorphic worker in the same workspace shared field.
    Spawn {
        #[arg(long)]
        cwd: Option<PathBuf>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        role: Option<String>,
        #[arg(long)]
        tool: Option<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        effort: Option<String>,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        json: bool,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, required = true)]
        prompt: Vec<String>,
    },
}

fn field_context(
    home: &Home,
    session: Option<&str>,
    cwd: Option<PathBuf>,
) -> Result<(String, PathBuf, Option<PathBuf>)> {
    let (session, workspace, dir) = optional_peer_context(home, session, cwd)?;
    let from = session.unwrap_or_else(|| "user".to_string());
    Ok((from, workspace, dir))
}

fn author_name(from: &str, dir: Option<&Path>) -> String {
    if from == "user" {
        return "user".to_string();
    }
    dir.map(read_profile)
        .and_then(|profile| profile.name)
        .unwrap_or_default()
}

fn print_entries(events: &[Event], json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(events)?);
        return Ok(());
    }
    for event in events {
        println!("{}", entry_line(event));
    }
    Ok(())
}

fn entry_line(event: &Event) -> String {
    let from = if event.from_name.trim().is_empty() {
        event.from.chars().take(8).collect::<String>()
    } else {
        format!(
            "{} ({})",
            event.from_name,
            event.from.chars().take(8).collect::<String>()
        )
    };
    format!("{} · {} · {}", event.id, from, summarize_event(event))
}

pub fn run(home: Home, args: FieldArgs) -> Result<i32> {
    match args.command {
        FieldCommand::Append {
            session,
            cwd,
            text,
        } => {
            let (from, workspace, dir) = field_context(&home, session.as_deref(), cwd)?;
            let root = peers_root(home.root(), &workspace);
            let name = author_name(&from, dir.as_deref());
            let event = append_field(&root, &from, &name, &text.join(" "))?;
            println!("{}", event.id);
            Ok(0)
        }
        FieldCommand::Read {
            session,
            cwd,
            since,
            limit,
            kind,
            json,
        } => {
            let (_, workspace, _) = field_context(&home, session.as_deref(), cwd)?;
            let root = peers_root(home.root(), &workspace);
            let limit = limit.unwrap_or(if since.is_some() { 0 } else { 50 });
            let events = read_field(&root, since.as_deref(), limit, kind.as_deref());
            print_entries(&events, json)?;
            Ok(0)
        }
        FieldCommand::Wait {
            session,
            cwd,
            since,
            timeout,
            json,
        } => {
            let (_, workspace, _) = field_context(&home, session.as_deref(), cwd)?;
            let root = peers_root(home.root(), &workspace);
            let events = wait_field(&root, since.as_deref(), timeout.saturating_mul(1000));
            print_entries(&events, json)?;
            Ok(0)
        }
        FieldCommand::Search {
            session,
            cwd,
            since,
            limit,
            json,
            query,
        } => {
            let (_, workspace, _) = field_context(&home, session.as_deref(), cwd)?;
            let root = peers_root(home.root(), &workspace);
            let events = search_field(&root, since.as_deref(), &query.join(" "), limit);
            print_entries(&events, json)?;
            Ok(0)
        }
        FieldCommand::Spawn {
            cwd,
            name,
            role,
            tool,
            model,
            effort,
            title,
            json,
            prompt,
        } => {
            let text = prompt.join(" ");
            if text.trim().is_empty() {
                bail!("A prompt is required; usage: dot-code field spawn \"task\"");
            }
            let config = Config::load(&home)?;
            let workers = &config.workers;
            if !workers.spawn_enabled {
                bail!("worker spawning is disabled (workers.spawn_enabled = false in config.json)");
            }
            let depth: u32 = std::env::var("DOT_CODE_SPAWN_DEPTH")
                .ok()
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(0);
            if depth >= workers.max_depth {
                bail!(
                    "spawn budget exhausted: depth {depth} reached workers.max_depth {}",
                    workers.max_depth
                );
            }
            let workspace = match cwd {
                Some(cwd) => cwd,
                None => optional_peer_context(&home, None, None)?.1,
            };
            let from = std::env::var("DOT_CODE_SESSION_ID")
                .ok()
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| "user".to_string());
            let from_name = if from == "user" {
                "user".to_string()
            } else {
                std::env::var("DOT_CODE_SESSION_DIR")
                    .ok()
                    .map(PathBuf::from)
                    .map(|dir| read_profile(&dir).name.unwrap_or_default())
                    .unwrap_or_default()
            };
            let root = peers_root(home.root(), &workspace);
            let prior_spawns = query_events(
                &root,
                &EventQuery {
                    since: None,
                    limit: 0,
                    kind: Some("spawn".to_string()),
                    from: Some(from.clone()),
                },
            );
            if prior_spawns.len() as u32 >= workers.max_children {
                bail!(
                    "spawn budget exhausted: {} direct children reached workers.max_children {}",
                    prior_spawns.len(),
                    workers.max_children
                );
            }
            let spawn_events = query_events(
                &root,
                &EventQuery {
                    since: None,
                    limit: 0,
                    kind: Some("spawn".to_string()),
                    from: None,
                },
            );
            let now = now_ms();
            let live = spawn_events
                .iter()
                .filter(|event| {
                    event
                        .data
                        .get("pid")
                        .and_then(|value| value.as_u64())
                        .is_some_and(|pid| {
                            pid_alive(pid as u32)
                                && (cfg!(unix) || now.saturating_sub(event.ts_ms) < 90_000)
                        })
                })
                .count();
            if live as u32 >= workers.max_concurrent {
                bail!(
                    "spawn budget exhausted: {live} live spawned workers reached workers.max_concurrent {}",
                    workers.max_concurrent
                );
            }
            let exe = std::env::current_exe()?;
            let log_dir = home.root().join("spawn");
            std::fs::create_dir_all(&log_dir)?;
            let log_path = log_dir.join(format!("{}-worker.log", now_ms()));
            let log = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&log_path)?;
            let log_err = log.try_clone()?;
            let mut command = Command::new(exe);
            command
                .arg("exec")
                .arg("--peer")
                .arg("--cwd")
                .arg(&workspace);
            if workers.timeout_secs > 0 {
                command
                    .arg("--timeout-secs")
                    .arg(workers.timeout_secs.to_string());
            }
            for (flag, value) in [
                ("--name", name.as_deref()),
                ("--role", role.as_deref()),
                ("--tool", tool.as_deref()),
                ("--model", model.as_deref()),
                ("--effort", effort.as_deref()),
                ("--title", title.as_deref()),
            ] {
                if let Some(value) = value {
                    command.arg(flag).arg(value);
                }
            }
            for variable in [
                "DOT_CODE_SESSION_ID",
                "DOT_CODE_SESSION_DIR",
                "DOT_CODE_SESSION_TMP",
                "DOT_CODE_WORKSPACE",
            ] {
                command.env_remove(variable);
            }
            command.env("DOT_CODE_SPAWN_DEPTH", (depth + 1).to_string());
            command
                .arg("--")
                .arg(&text)
                .stdin(Stdio::null())
                .stdout(Stdio::from(log))
                .stderr(Stdio::from(log_err));
            #[cfg(unix)]
            {
                use std::os::unix::process::CommandExt as _;
                command.process_group(0);
            }
            let child = command.spawn()?;
            let pid = child.id();
            let summary: String = text.chars().take(200).collect();
            let spawn_event = write_event(
                &root,
                &from,
                &from_name,
                "spawn",
                None,
                json!({
                    "pid": pid,
                    "depth": depth + 1,
                    "parent_depth": depth,
                    "prompt": summary,
                    "log": log_path.to_string_lossy(),
                    "name": name,
                    "role": role,
                    "timeout_secs": workers.timeout_secs,
                }),
            )?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "pid": pid,
                        "depth": depth + 1,
                        "cursor": spawn_event.id,
                        "workspace": workspace,
                        "log": log_path,
                        "name": name,
                        "role": role,
                        "prompt": text,
                    }))?
                );
            } else {
                println!(
                    "spawned worker pid {pid} · depth {} · workspace {} · log {}",
                    depth + 1,
                    workspace.display(),
                    log_path.display()
                );
            }            Ok(0)
        }
    }
}


fn pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(unix)]
    {
        let result = unsafe { libc::kill(pid as i32, 0) };
        result == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        true
    }
}

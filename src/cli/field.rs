//! `dot-code field` CLI: shared field primitives (append/read/wait/search)
//! plus spawning isomorphic workers into the same workspace field.
use crate::cli::peer::optional_peer_context;
use crate::host::Home;
use crate::peering::{
    Event, append_field, now_ms, peers_root, read_field, read_profile, search_field,
    summarize_event, wait_field,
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
            let workspace = match cwd {
                Some(cwd) => cwd,
                None => optional_peer_context(&home, None, None)?.1,
            };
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
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "pid": pid,
                        "workspace": workspace,
                        "log": log_path,
                        "name": name,
                        "role": role,
                        "prompt": text,
                    }))?
                );
            } else {
                println!(
                    "spawned worker pid {pid} · workspace {} · log {}",
                    workspace.display(),
                    log_path.display()
                );
            }
            Ok(0)
        }
    }
}


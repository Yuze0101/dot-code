mod rg;

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};
use dot_code_acp::{AcpDefaults, serve};
use dot_code_core::agent::{AgentEvent, TurnOutcome};
use dot_code_core::cancel::CancelToken;
use dot_code_core::code_mode::worker::WorkerProcess;
use dot_code_host::{Config, Home, Session, SessionMeta};
use dot_code_peering::list_members;
use dot_code_tui::TuiOptions;
use serde_json::{Value, json};
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Parser)]
#[command(
    name = "dot-code",
    version,
    about = "Freehand-style coding agent with pluggable code modes and lock-free peering"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Open the Claude-Code-style TUI (default).
    Tui(TuiArgs),
    /// Run one headless turn and print the answer.
    Exec(ExecArgs),
    /// Manage saved sessions.
    Sessions(SessionsArgs),
    /// Inspect or message peers in this workspace.
    Peer(PeerArgs),
    /// Serve Agent Client Protocol v1 over stdio.
    Acp(AcpArgs),
    /// Inspect discovered code modes.
    #[command(name = "code-mode")]
    CodeMode(CodeModeArgs),
    /// Internal ripgrep fallback used by the workers.
    Rg {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
}

#[derive(Args, Clone, Debug, Default)]
struct TuiArgs {
    /// Resume a saved session.
    #[arg(long)]
    session: Option<String>,
    /// Workspace directory for a new session.
    #[arg(long)]
    cwd: Option<PathBuf>,
    /// Code mode selection: auto or a mode ID.
    #[arg(long)]
    tool: Option<String>,
    /// Model ID from the magpie catalog.
    #[arg(long)]
    model: Option<String>,
    /// Reasoning effort (low/medium/high/xhigh/max).
    #[arg(long)]
    effort: Option<String>,
    /// Extra directory containing code mode manifests.
    #[arg(long = "code-modes-dir")]
    code_modes_dir: Vec<PathBuf>,
}

#[derive(Args, Clone, Debug, Default)]
struct AcpArgs {
    #[arg(long)]
    tool: Option<String>,
    #[arg(long)]
    model: Option<String>,
    #[arg(long)]
    effort: Option<String>,
    #[arg(long = "code-modes-dir")]
    code_modes_dir: Vec<PathBuf>,
}

#[derive(Args, Clone, Debug, Default)]
struct ExecArgs {
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    prompt: Vec<String>,
    #[arg(long)]
    session: Option<String>,
    #[arg(long)]
    cwd: Option<PathBuf>,
    #[arg(long)]
    title: Option<String>,
    #[arg(long)]
    tool: Option<String>,
    #[arg(long)]
    model: Option<String>,
    #[arg(long)]
    effort: Option<String>,
    #[arg(long)]
    peer: bool,
    #[arg(long)]
    json: bool,
    #[arg(long = "code-modes-dir")]
    code_modes_dir: Vec<PathBuf>,
}

#[derive(Args)]
struct SessionsArgs {
    #[command(subcommand)]
    command: SessionsCommand,
}

#[derive(Subcommand)]
enum SessionsCommand {
    /// List saved sessions.
    List,
    /// Show session metadata and transcript location.
    Show { id: String },
    /// Rename a session.
    Rename {
        id: String,
        #[arg(trailing_var_arg = true, required = true)]
        title: Vec<String>,
    },
    /// Delete a session (requires --yes).
    Rm {
        id: String,
        #[arg(long)]
        yes: bool,
    },
    /// Hide a saved session from /resume pickers.
    Archive { id: String },
    /// Show an archived session again.
    Unarchive { id: String },
    /// Print a session transcript JSON.
    Export {
        id: String,
        #[arg(long)]
        output: Option<PathBuf>,
    },
}

#[derive(Args)]
struct PeerArgs {
    #[command(subcommand)]
    command: PeerCommand,
}

#[derive(Subcommand)]
enum PeerCommand {
    /// List peers in this workspace.
    List {
        #[arg(long)]
        cwd: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Send a message to a peer session.
    Say {
        #[arg(long)]
        to: String,
        #[arg(long)]
        from: Option<String>,
        #[arg(long)]
        session: Option<String>,
        #[arg(long)]
        cwd: Option<PathBuf>,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, required = true)]
        text: Vec<String>,
    },
}

#[derive(Args)]
struct CodeModeArgs {
    #[command(subcommand)]
    command: CodeModeCommand,
}

#[derive(Subcommand)]
enum CodeModeCommand {
    /// List discovered code modes.
    List {
        #[arg(long = "code-modes-dir")]
        code_modes_dir: Vec<PathBuf>,
    },
    /// Probe manifests and start each worker handshake.
    Check {
        name: Option<String>,
        #[arg(long = "code-modes-dir")]
        code_modes_dir: Vec<PathBuf>,
    },
}

fn main() {
    let cli = Cli::parse();
    let result = run(cli);
    match result {
        Ok(code) => std::process::exit(code),
        Err(error) => {
            eprintln!("dot-code: {error:#}");
            std::process::exit(1);
        }
    }
}

fn run(cli: Cli) -> Result<i32> {
    let home = Home::discover()?;
    home.ensure()?;
    let config = Config::load(&home)?;
    match cli
        .command
        .unwrap_or_else(|| Command::Tui(TuiArgs::default()))
    {
        Command::Tui(args) => {
            dot_code_tui::run(
                home,
                config,
                TuiOptions {
                    session: args.session,
                    cwd: args.cwd,
                    tool: args.tool,
                    model: args.model,
                    effort: args.effort,
                    extra_dirs: args.code_modes_dir,
                },
            )?;
            Ok(0)
        }
        Command::Exec(args) => run_exec(home, config, args),
        Command::Sessions(args) => run_sessions(home, args),
        Command::Peer(args) => run_peer(home, args),
        Command::Acp(args) => {
            serve(
                home,
                config,
                AcpDefaults {
                    tool: args.tool,
                    model: args.model,
                    effort: args.effort,
                    extra_dirs: args.code_modes_dir,
                },
            )?;
            Ok(0)
        }
        Command::CodeMode(args) => run_code_mode(args),
        Command::Rg { args } => Ok(rg::run(&args)),
    }
}

fn run_exec(home: Home, config: Config, args: ExecArgs) -> Result<i32> {
    let text = args.prompt.join(" ");
    if text.trim().is_empty() {
        bail!("No prompt provided; usage: dot-code exec \"your task\"");
    }
    let cwd = args.cwd.clone().unwrap_or(std::env::current_dir()?);
    let mut session = match &args.session {
        Some(id) => {
            let full = resolve_session_id(&home, id)?;
            let mut session = Session::open(&home, &full)?;
            if let Some(tool) = &args.tool {
                session.set_tool(tool)?;
            }
            if let Some(model) = &args.model {
                session.set_model(Some(model))?;
            }
            session
        }
        None => Session::create(
            &home,
            &cwd,
            args.title.as_deref(),
            args.tool.as_deref().or(config.tool.as_deref()),
            args.model.as_deref(),
        )?,
    };
    if let Some(effort) = &args.effort {
        session.set_reasoning_effort(Some(effort))?;
    }
    let mut runtime = session.runtime(&args.code_modes_dir)?;
    let mut peer = if args.peer {
        Some(session.open_peer(&home)?)
    } else {
        None
    };
    let cancel = CancelToken::new();
    let cancel_handler = cancel.clone();
    let _ = ctrlc::set_handler(move || cancel_handler.cancel());

    let mut printed_text = false;
    let mut streamed = false;
    let mut emit = |event: AgentEvent| {
        if args.json {
            println!("{}", event_json(&event));
            return;
        }
        match event {
            AgentEvent::TextDelta { delta } => {
                streamed = true;
                print!("{delta}");
                let _ = std::io::stdout().flush();
            }
            AgentEvent::AssistantMessage { text } => {
                if !streamed && !text.is_empty() {
                    print!("{text}");
                    let _ = std::io::stdout().flush();
                }
                streamed = false;
                printed_text = true;
            }
            AgentEvent::ReasoningDelta { .. } => {}
            AgentEvent::ToolStarted {
                tool,
                action,
                description,
                ..
            } => {
                streamed = false;
                if description.trim().is_empty() {
                    eprintln!("[{tool} · {action}]");
                } else {
                    eprintln!("[{tool} · {action}] {description}");
                }
            }
            AgentEvent::ToolFinished {
                tool,
                action,
                status,
                duration_ms,
                conflict,
                ..
            } => {
                streamed = false;
                eprintln!(
                    "[{tool} · {action}] status {status} · {duration_ms}ms{}",
                    if conflict { " · conflict" } else { "" }
                );
            }
            AgentEvent::Notice { message } => eprintln!("[notice] {message}"),
            AgentEvent::EffortChanged { effort } => {
                eprintln!("[effort] {}", effort.unwrap_or_else(|| "auto".to_string()))
            }
            AgentEvent::ContextEdited {
                accepted, error, ..
            } => {
                if accepted {
                    eprintln!("[context] reloaded transcript.json");
                } else {
                    eprintln!(
                        "[context] {}",
                        error.unwrap_or_else(|| "edit rejected".to_string())
                    );
                }
            }
            AgentEvent::PeerConflict { message } => eprintln!("{message}"),
            AgentEvent::Error { message } => eprintln!("[error] {message}"),
            AgentEvent::TurnFinished { .. } => {
                if printed_text || !args.json {
                    println!();
                }
            }
            AgentEvent::TurnStarted
            | AgentEvent::UserMessage { .. }
            | AgentEvent::UsageUpdated { .. } => {}
        }
    };
    let result = session.run_turn(
        &home,
        &mut runtime,
        peer.as_mut(),
        &config,
        None,
        &text,
        &cancel,
        &mut emit,
    );
    match result {
        Ok(TurnOutcome {
            cancelled: true, ..
        }) => Ok(130),
        Ok(_) => Ok(0),
        Err(error) => {
            if !args.json {
                eprintln!("dot-code: {error}");
            }
            Ok(1)
        }
    }
}

fn event_json(event: &AgentEvent) -> Value {
    match event {
        AgentEvent::TurnStarted => json!({"type":"turn_started"}),
        AgentEvent::UserMessage { text } => json!({"type":"user_message","text":text}),
        AgentEvent::TextDelta { delta } => json!({"type":"text_delta","delta":delta}),
        AgentEvent::ReasoningDelta { delta } => json!({"type":"reasoning_delta","delta":delta}),
        AgentEvent::AssistantMessage { text } => json!({"type":"assistant_message","text":text}),
        AgentEvent::ToolStarted {
            call_id,
            tool,
            action,
            description,
            code,
        } => json!({
            "type":"tool_started","call_id":call_id,"tool":tool,"action":action,
            "description":description,"code":code
        }),
        AgentEvent::ToolFinished {
            call_id,
            tool,
            action,
            status,
            duration_ms,
            output_path,
            output_preview,
            conflict,
            ..
        } => json!({
            "type":"tool_finished","call_id":call_id,"tool":tool,"action":action,
            "status":status,"duration_ms":duration_ms,"output_path":output_path,
            "output_preview":output_preview,"conflict":conflict
        }),
        AgentEvent::UsageUpdated {
            usage,
            context_tokens,
            context_window,
            cost_usd,
        } => json!({
            "type":"usage","input_tokens":usage.input_tokens,"output_tokens":usage.output_tokens,
            "cached_tokens":usage.cached_tokens,"context_tokens":context_tokens,
            "context_window":context_window,"cost_usd":cost_usd
        }),
        AgentEvent::ContextEdited {
            accepted,
            before_items,
            after_items,
            error,
            ..
        } => json!({
            "type":"context_edited","accepted":accepted,"before_items":before_items,
            "after_items":after_items,"error":error
        }),
        AgentEvent::PeerConflict { message } => json!({"type":"peer_conflict","message":message}),
        AgentEvent::Notice { message } => json!({"type":"notice","message":message}),
        AgentEvent::EffortChanged { effort } => json!({"type":"effort_changed","effort":effort}),
        AgentEvent::Error { message } => json!({"type":"error","message":message}),
        AgentEvent::TurnFinished { status } => json!({"type":"turn_finished","status":status}),
    }
}

fn run_sessions(home: Home, args: SessionsArgs) -> Result<i32> {
    match args.command {
        SessionsCommand::List => {
            let sessions = Session::list(&home)?;
            if sessions.is_empty() {
                println!("No sessions.");
            }
            for meta in sessions {
                println!(
                    "{}\t{}\t{}\t{}\t{}\t{}",
                    meta.id,
                    meta.title,
                    meta.tool,
                    meta.model.unwrap_or_default(),
                    if meta.archived { "archived" } else { "active" },
                    meta.cwd
                );
            }
            Ok(0)
        }
        SessionsCommand::Show { id } => {
            let full = resolve_session_id(&home, &id)?;
            let meta = find_meta(&home, &full)?;
            let dir = home.session_dir(&full);
            let transcript = dir.join("transcript.json");
            let items = std::fs::read_to_string(&transcript)
                .ok()
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                .and_then(|value| value.get("items").and_then(Value::as_array).map(Vec::len))
                .unwrap_or(0);
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "meta": meta,
                    "session_dir": dir,
                    "transcript": transcript,
                    "items": items
                }))?
            );
            Ok(0)
        }
        SessionsCommand::Rename { id, title } => {
            let full = resolve_session_id(&home, &id)?;
            let mut session = Session::open(&home, &full)?;
            session.set_title(&title.join(" "))?;
            println!("renamed {full}");
            Ok(0)
        }
        SessionsCommand::Archive { id } => {
            let full = resolve_session_id(&home, &id)?;
            Session::set_archived_by_id(&home, &full, true)?;
            println!("archived {full}");
            Ok(0)
        }
        SessionsCommand::Unarchive { id } => {
            let full = resolve_session_id(&home, &id)?;
            Session::set_archived_by_id(&home, &full, false)?;
            println!("unarchived {full}");
            Ok(0)
        }
        SessionsCommand::Rm { id, yes } => {
            let full = resolve_session_id(&home, &id)?;
            if !yes {
                bail!("Refusing to delete {full} without --yes");
            }
            Session::remove(&home, &full)?;
            println!("removed {full}");
            Ok(0)
        }
        SessionsCommand::Export { id, output } => {
            let full = resolve_session_id(&home, &id)?;
            let path = home.session_dir(&full).join("transcript.json");
            let bytes = std::fs::read(&path)?;
            match output {
                Some(output) => {
                    std::fs::write(&output, &bytes)?;
                    println!("exported {full} to {}", output.display());
                }
                None => {
                    print!("{}", String::from_utf8_lossy(&bytes));
                }
            }
            Ok(0)
        }
    }
}

fn run_peer(home: Home, args: PeerArgs) -> Result<i32> {
    match args.command {
        PeerCommand::List { cwd, json } => {
            let cwd = cwd.unwrap_or(std::env::current_dir()?);
            let members = list_members(home.root(), &cwd);
            if json {
                println!("{}", serde_json::to_string_pretty(&members)?);
            } else if members.is_empty() {
                println!("No peers recorded for this workspace.");
            } else {
                let now = dot_code_peering::now_ms();
                for member in members {
                    let online = member.status != "offline"
                        && now.saturating_sub(member.updated_at_ms) < 30_000;
                    let status = if online {
                        member.status.as_str()
                    } else {
                        "offline"
                    };
                    println!(
                        "{} · {} · gen {} · {}",
                        member.session_id, status, member.generation, member.cwd
                    );
                    if !member.plan.trim().is_empty() {
                        println!("  plan: {}", member.plan.replace('\n', " "));
                    }
                    for change in member.changes.iter().take(3) {
                        let paths = change
                            .paths
                            .iter()
                            .map(|path| path.path.as_str())
                            .collect::<Vec<_>>()
                            .join(", ");
                        println!("  edit: {paths} — {}", change.summary);
                    }
                }
            }
            Ok(0)
        }
        PeerCommand::Say {
            to,
            from,
            session,
            cwd,
            text,
        } => {
            let (workspace, default_from) = match session {
                Some(session_id) => {
                    let full = resolve_session_id(&home, &session_id).unwrap_or(session_id);
                    let meta = find_meta(&home, &full)?;
                    (PathBuf::from(meta.cwd), full)
                }
                None => (
                    cwd.unwrap_or(std::env::current_dir()?),
                    format!("cli-{}", std::process::id()),
                ),
            };
            let from = from.unwrap_or(default_from);
            let target = resolve_session_id(&home, &to).unwrap_or(to);
            let text = text.join(" ");
            dot_code_peering::send_message(home.root(), &workspace, &from, &target, &text)?;
            println!("message sent from {from} to {target}");
            Ok(0)
        }
    }
}

fn run_code_mode(args: CodeModeArgs) -> Result<i32> {
    match args.command {
        CodeModeCommand::List { code_modes_dir } => {
            let modes = dot_code_host::available_modes(&code_modes_dir);
            for warning in &modes.warnings {
                eprintln!("warning: {warning}");
            }
            if modes.ordered.is_empty() {
                println!("No code modes discovered.");
            }
            for name in &modes.ordered {
                let manifest = &modes.manifests[name];
                println!(
                    "{}\t{}\tpriority {}\tcommand {}\tpersistent={} inspect={} stack={} pop={} bindings={} jobs={} diagnostics={}",
                    manifest.name,
                    manifest.label(),
                    manifest.priority,
                    manifest.command.display(),
                    manifest.capabilities.persistent,
                    manifest.capabilities.inspect,
                    manifest.capabilities.stack,
                    manifest.capabilities.pop,
                    manifest.capabilities.bindings,
                    manifest.capabilities.managed_jobs,
                    manifest.capabilities.diagnostics,
                );
            }
            Ok(0)
        }
        CodeModeCommand::Check {
            name,
            code_modes_dir,
        } => {
            let modes = dot_code_host::available_modes(&code_modes_dir);
            for warning in &modes.warnings {
                eprintln!("warning: {warning}");
            }
            let selected: Vec<_> = match name {
                Some(name) => {
                    let manifest = modes
                        .manifests
                        .get(&name)
                        .cloned()
                        .with_context(|| format!("Unknown code mode {name}"))?;
                    vec![manifest]
                }
                None => modes.manifests.values().cloned().collect(),
            };
            if selected.is_empty() {
                bail!("No code modes discovered");
            }
            let mut failed = false;
            for manifest in selected {
                let result = (|| -> Result<()> {
                    let prompt = dot_code_core::code_mode::probe_prompt(&manifest)?;
                    let mut worker = WorkerProcess::spawn(&manifest)
                        .map_err(|error| anyhow::anyhow!(error.message().to_string()))?;
                    worker
                        .initialize(&manifest, false)
                        .map_err(|error| anyhow::anyhow!(error.message().to_string()))?;
                    println!(
                        "ok {} · capabilities {:?} · prompt {} chars",
                        manifest.name,
                        manifest.capabilities,
                        prompt.instructions.chars().count()
                    );
                    Ok(())
                })();
                if let Err(error) = result {
                    failed = true;
                    eprintln!("fail {}: {error:#}", manifest.name);
                }
            }
            Ok(if failed { 1 } else { 0 })
        }
    }
}

fn find_meta(home: &Home, id: &str) -> Result<SessionMeta> {
    let path = home.session_dir(id).join("meta.json");
    let text = std::fs::read_to_string(&path).with_context(|| format!("Unknown session {id}"))?;
    Ok(serde_json::from_str(&text)?)
}

fn resolve_session_id(home: &Home, value: &str) -> Result<String> {
    let sessions = Session::list(home)?;
    if let Some(meta) = sessions.iter().find(|meta| meta.id == value) {
        return Ok(meta.id.clone());
    }
    let matches: Vec<&SessionMeta> = sessions
        .iter()
        .filter(|meta| meta.id.starts_with(value))
        .collect();
    match matches.as_slice() {
        [single] => Ok(single.id.clone()),
        [] => bail!("Unknown session {value}"),
        _ => bail!("Ambiguous session prefix {value}"),
    }
}

#[allow(dead_code)]
fn _keep_arc(_: Arc<()>) {}

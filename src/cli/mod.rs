mod field;
mod peer;
mod rg;
mod web;

use crate::acp::{AcpDefaults, serve};
use crate::app;
use crate::app::host::{HostRequest, HostResponse};
use crate::app::protocol::{AttachRequest, SessionEvent};
use crate::core::agent::AgentEvent;
use crate::core::code_mode::worker::WorkerProcess;
use crate::host::{Config, Home, SessionMeta};
use crate::present::format_visual_summary;
#[cfg(feature = "tui")]
use crate::tui::TuiOptions;
use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};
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
    #[cfg(feature = "tui")]
    #[command(flatten)]
    tui: TuiArgs,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Open the Claude-Code-style TUI (default).
    #[cfg(feature = "tui")]
    Tui(TuiArgs),
    /// Run one headless turn and print the answer.
    Exec(ExecArgs),
    /// Manage saved sessions.
    Sessions(SessionsArgs),
    /// Show harness usage statistics (models, code modes, actions, steps, time).
    Stats(StatsArgs),
    /// Read or append to the workspace shared field, or spawn a worker.
    Field(field::FieldArgs),
    /// Inspect or message peers in this workspace.
    Peer(peer::PeerArgs),
    /// Serve Agent Client Protocol v1 over stdio.
    Acp(AcpArgs),
    /// Run the local session daemon (JSON-RPC over a Unix socket).
    Daemon(DaemonArgs),
    /// Inspect discovered code modes.
    #[command(name = "code-mode")]
    CodeMode(CodeModeArgs),
    /// Fetch readable page text from HTTP(S) URLs into the session cache.
    Web(web::WebArgs),
    /// Internal ripgrep fallback used by the workers.
    Rg {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
}

#[derive(Args, Clone, Debug, Default)]
struct DaemonArgs {
    /// Extra directory containing code mode manifests.
    #[arg(long = "code-modes-dir")]
    code_modes_dir: Vec<PathBuf>,
    /// Serve the remote WebSocket app-server on this address (e.g.
    /// 127.0.0.1:8787) instead of the local Unix socket / TCP loopback daemon.
    #[arg(long)]
    listen: Option<String>,
    /// Bearer token for `--listen` (generated and printed if omitted).
    #[arg(long)]
    token: Option<String>,
    #[command(subcommand)]
    command: Option<DaemonCommand>,
}

#[derive(Subcommand, Clone, Debug)]
enum DaemonCommand {
    /// Start a daemon for this home if one is not already running.
    Start,
    /// Stop the running daemon (if any) and start a fresh one from this binary.
    Restart,
    /// Ask the running daemon to stop.
    Stop,
    /// Print whether the local session daemon is running.
    Status {
        /// Print the status as a JSON object (running, pid, socket, version).
        #[arg(long)]
        json: bool,
    },
    /// Print the app-server protocol version and binary version.
    Version {
        /// Print the version information as JSON.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Args, Clone, Debug, Default)]
struct StatsArgs {
    /// Limit statistics to one saved session (ID or unique prefix).
    #[arg(long)]
    session: Option<String>,
    /// Limit statistics to sessions whose workspace is this directory.
    #[arg(long)]
    cwd: Option<PathBuf>,
    /// Print the raw aggregate summary as JSON.
    #[arg(long)]
    json: bool,
}

#[cfg(feature = "tui")]
#[derive(Args, Clone, Debug, Default)]
struct TuiArgs {
    /// Resume a saved session (full ID or unique prefix).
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
    /// Peer name visible to other sessions.
    #[arg(long)]
    name: Option<String>,
    /// Peer role visible to other sessions.
    #[arg(long)]
    role: Option<String>,
    /// Extra directory containing code mode manifests.
    #[arg(long = "code-modes-dir")]
    code_modes_dir: Vec<PathBuf>,
    /// Connect to a remote app-server (ws://host:port/ws) instead of the local
    /// daemon; fails if unreachable or unauthorized. Also read from
    /// DOT_CODE_REMOTE_URL.
    #[arg(long)]
    remote: Option<String>,
    /// Bearer token for the remote app-server (also DOT_CODE_REMOTE_TOKEN).
    #[arg(long = "remote-token")]
    remote_token: Option<String>,
}

#[derive(Args, Clone, Debug, Default)]
struct AcpArgs {
    #[arg(long)]
    tool: Option<String>,
    #[arg(long)]
    model: Option<String>,
    #[arg(long)]
    effort: Option<String>,
    #[arg(long)]
    name: Option<String>,
    #[arg(long)]
    role: Option<String>,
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
    /// Peer name visible to other sessions.
    #[arg(long)]
    name: Option<String>,
    /// Peer role visible to other sessions.
    #[arg(long)]
    role: Option<String>,
    /// Wall-clock budget in seconds; cancel this headless turn when exceeded.
    #[arg(long = "timeout-secs")]
    timeout_secs: Option<u64>,
    #[arg(long)]
    json: bool,
    #[arg(long = "code-modes-dir")]
    code_modes_dir: Vec<PathBuf>,
    /// Connect to a remote app-server (ws://host:port/ws) instead of the local
    /// daemon or embedded server; fails if unreachable or unauthorized. Also
    /// read from DOT_CODE_REMOTE_URL.
    #[arg(long)]
    remote: Option<String>,
    /// Bearer token for the remote app-server (also DOT_CODE_REMOTE_TOKEN).
    #[arg(long = "remote-token")]
    remote_token: Option<String>,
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

pub fn main() {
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
    #[cfg(feature = "tui")]
    let command = {
        let Cli { tui, command } = cli;
        command.unwrap_or(Command::Tui(tui))
    };
    #[cfg(not(feature = "tui"))]
    let command = match cli.command {
        Some(command) => command,
        None => bail!("This build has no TUI feature; pass a subcommand (try --help)"),
    };
    match command {
        #[cfg(feature = "tui")]
        Command::Tui(args) => {
            crate::tui::run(
                home,
                config,
                TuiOptions {
                    session: args.session,
                    cwd: args.cwd,
                    tool: args.tool,
                    model: args.model,
                    effort: args.effort,
                    name: args.name,
                    role: args.role,
                    extra_dirs: args.code_modes_dir,
                    remote: args.remote,
                    remote_token: args.remote_token,
                },
            )?;
            Ok(0)
        }
        Command::Exec(args) => run_exec(home, config, args),
        Command::Sessions(args) => run_sessions(home, args),
        Command::Stats(args) => run_stats(home, args),
        Command::Field(args) => field::run(home, args),
        Command::Peer(args) => peer::run(home, args),
        Command::Acp(args) => {
            serve(
                home,
                config,
                AcpDefaults {
                    tool: args.tool,
                    model: args.model,
                    effort: args.effort,
                    name: args.name,
                    role: args.role,
                    extra_dirs: args.code_modes_dir,
                },
            )?;
            Ok(0)
        }
        Command::Daemon(args) => {
            run_daemon(home, config, args)?;
            Ok(0)
        }
        Command::CodeMode(args) => run_code_mode(args),
        Command::Web(args) => web::run(config.web, args),
        Command::Rg { args } => Ok(rg::run(&args)),
    }
}

/// Server identity as JSON (matches the `initialize` / `server/info` shape).
fn server_info_json() -> String {
    json!({
        "name": "dot-code-app-server",
        "version": env!("CARGO_PKG_VERSION"),
        "protocolVersion": crate::app::protocol::PROTOCOL_VERSION,
    })
    .to_string()
}

fn run_daemon(home: Home, config: Config, args: DaemonArgs) -> Result<()> {
    if let Some(listen) = args.listen.clone() {
        if args.command.is_some() {
            bail!("--listen cannot be combined with a daemon subcommand");
        }
        let token = args
            .token
            .clone()
            .filter(|token| !token.trim().is_empty())
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let server = crate::server::remote::RemoteServer::start(
            &listen,
            token.clone(),
            home,
            config,
            args.code_modes_dir,
        )
        .map_err(anyhow::Error::msg)?;
        println!(
            "remote app-server listening on ws://{}/ws",
            server.local_addr()
        );
        println!("token: {token}");
        return server.wait().map_err(anyhow::Error::msg);
    }
    match args.command {
        None => {
            crate::server::daemon::serve(home, config, args.code_modes_dir)
                .map_err(|error| anyhow::anyhow!(error))?;
        }
        Some(DaemonCommand::Start) => {
            let already = crate::server::daemon::status(&home).running;
            crate::server::client::start_daemon(&home, &args.code_modes_dir)
                .map_err(|error| anyhow::anyhow!(error))?;
            if already {
                println!(
                    "daemon already running ({})",
                    crate::server::daemon::socket_path(&home).display()
                );
            } else {
                println!(
                    "daemon started ({})",
                    crate::server::daemon::socket_path(&home).display()
                );
            }
        }
        Some(DaemonCommand::Restart) => {
            crate::server::client::restart_daemon(&home, &args.code_modes_dir)
                .map_err(|error| anyhow::anyhow!(error))?;
            println!(
                "daemon restarted ({})",
                crate::server::daemon::socket_path(&home).display()
            );
        }
        Some(DaemonCommand::Stop) => {
            let running =
                crate::server::client::stop_daemon(&home, std::time::Duration::from_secs(5))
                    .map_err(|error| anyhow::anyhow!(error))?;
            if running {
                println!("daemon stopped");
            } else {
                println!("no daemon running");
            }
        }
        Some(DaemonCommand::Status { json }) => {
            let status = crate::server::daemon::status(&home);
            if json {
                println!(
                    "{}",
                    serde_json::to_string(&status).unwrap_or_else(|_| "{}".to_string())
                );
            } else if status.running {
                println!(
                    "daemon running (pid {}, {})",
                    status
                        .pid
                        .map(|pid| pid.to_string())
                        .unwrap_or_else(|| "?".to_string()),
                    status.socket
                );
            } else {
                println!("daemon not running");
            }
        }
        Some(DaemonCommand::Version { json }) => {
            let info = server_info_json();
            if json {
                println!("{info}");
            } else {
                println!(
                    "dot-code {} (protocol {})",
                    env!("CARGO_PKG_VERSION"),
                    crate::app::protocol::PROTOCOL_VERSION
                );
            }
        }
    }
    Ok(())
}

/// Streams/prints exec events in text or JSON mode.
struct ExecPrinter {
    json: bool,
}

impl ExecPrinter {
    fn event(&self, event: &AgentEvent, printed_text: &mut bool, streamed: &mut bool) {
        if self.json {
            println!("{}", event_json(event));
            return;
        }
        match event {
            AgentEvent::TextDelta { delta } => {
                *streamed = true;
                print!("{delta}");
                let _ = std::io::stdout().flush();
            }
            AgentEvent::AssistantMessage { text } => {
                if !*streamed && !text.is_empty() {
                    print!("{text}");
                    let _ = std::io::stdout().flush();
                }
                *streamed = false;
                *printed_text = true;
            }
            AgentEvent::ReasoningDelta { .. } => {}
            AgentEvent::ToolStarted {
                tool,
                action,
                description,
                ..
            } => {
                *streamed = false;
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
                *streamed = false;
                eprintln!(
                    "[{tool} · {action}] status {status} · {duration_ms}ms{}",
                    if *conflict { " · conflict" } else { "" }
                );
            }
            AgentEvent::Notice { message } => eprintln!("[notice] {message}"),
            AgentEvent::EffortChanged { effort } => {
                eprintln!(
                    "[effort] {}",
                    effort.clone().unwrap_or_else(|| "auto".to_string())
                )
            }
            AgentEvent::ContextEdited {
                accepted, error, ..
            } => {
                if !*accepted {
                    eprintln!(
                        "[context] {}",
                        error.clone().unwrap_or_else(|| "edit rejected".to_string())
                    );
                }
            }
            AgentEvent::PeerConflict { message } => {
                if !message.starts_with("[conflict]") && !message.starts_with("[peer conflict]") {
                    eprintln!("{message}");
                }
            }
            AgentEvent::Error { message } => eprintln!("[error] {message}"),
            AgentEvent::TurnFinished { .. } => {
                if *printed_text || !self.json {
                    println!();
                }
            }
            AgentEvent::TurnStarted { .. }
            | AgentEvent::UserMessage { .. }
            | AgentEvent::Steer { .. }
            | AgentEvent::Queued { .. }
            | AgentEvent::UsageUpdated { .. } => {}
        }
    }
}

fn run_exec(home: Home, config: Config, args: ExecArgs) -> Result<i32> {
    let text = args.prompt.join(" ");
    if text.trim().is_empty() {
        bail!("No prompt provided; usage: dot-code exec \"your task\"");
    }
    let cwd = args.cwd.clone().unwrap_or(std::env::current_dir()?);
    // Explicit remote mode: connect over WebSocket and fail loudly on errors
    // (auth, unreachable host) without falling back to a local server.
    let remote_url = args.remote.clone().or_else(|| {
        std::env::var("DOT_CODE_REMOTE_URL")
            .ok()
            .filter(|url| !url.trim().is_empty())
    });
    if let Some(url) = remote_url {
        let token = args
            .remote_token
            .clone()
            .or_else(|| std::env::var("DOT_CODE_REMOTE_TOKEN").ok());
        let mut client = crate::server::remote::RemoteClient::connect(&url, token.as_deref())
            .map_err(anyhow::Error::msg)?;
        let watchdog = if args.timeout_secs.filter(|secs| *secs > 0).is_some() {
            let watchdog = crate::server::remote::RemoteClient::connect(&url, token.as_deref())
                .map_err(anyhow::Error::msg)?;
            Some(Box::new(watchdog) as Box<dyn crate::server::AppServerClient>)
        } else {
            None
        };
        return run_exec_via_daemon(&mut client, watchdog, &home, &args, &cwd, &text);
    }
    // When a session daemon is already running, share it so a live TUI/desktop
    // session can be reused. Otherwise start the in-process embedded app-server
    // and drive it through the same client protocol (never touching Session
    // directly).
    if let Ok(mut client) = crate::server::client::Client::connect(&home) {
        return run_exec_via_daemon(&mut client, None, &home, &args, &cwd, &text);
    }
    let server = crate::server::embedded::EmbeddedServer::start(
        home.clone(),
        config,
        args.code_modes_dir.clone(),
    );
    let mut client = server.connect().map_err(anyhow::Error::msg)?;
    let watchdog = server
        .connect()
        .ok()
        .map(|client| Box::new(client) as Box<dyn crate::server::AppServerClient>);
    run_exec_via_daemon(&mut client, watchdog, &home, &args, &cwd, &text)
}

/// Run one headless turn through an app-server client (external daemon or
/// in-process embedded server).
fn run_exec_via_daemon<C: crate::server::AppServerClient>(
    client: &mut C,
    watchdog: Option<Box<dyn crate::server::AppServerClient>>,
    home: &Home,
    args: &ExecArgs,
    cwd: &std::path::Path,
    text: &str,
) -> Result<i32> {
    let created = match &args.session {
        Some(id) => {
            let session_id = resolve_session_id(home, id)?;
            let response = client
                .request(HostRequest::OpenSession {
                    session_id: session_id.clone(),
                })
                .map_err(|error| anyhow::anyhow!(error.message))?;
            let HostResponse::Snapshot { snapshot } = response else {
                bail!("unexpected open response: {response:?}");
            };
            let mut snapshot = snapshot;
            let mut apply = |request: HostRequest| -> Result<()> {
                if let HostResponse::Snapshot { snapshot: next } = client
                    .request(request)
                    .map_err(|error| anyhow::anyhow!(error.message))?
                {
                    snapshot = next;
                }
                Ok(())
            };
            if let Some(tool) = &args.tool {
                apply(HostRequest::SetTool {
                    session_id: session_id.clone(),
                    tool: tool.clone(),
                })?;
            }
            if let Some(model) = &args.model {
                apply(HostRequest::SetModel {
                    session_id: session_id.clone(),
                    model: Some(model.clone()),
                })?;
            }
            if args.name.is_some() || args.role.is_some() {
                apply(HostRequest::SetIdentity {
                    session_id: session_id.clone(),
                    name: args.name.clone(),
                    role: args.role.clone(),
                })?;
            }
            if let Some(effort) = &args.effort {
                apply(HostRequest::SetEffort {
                    session_id: session_id.clone(),
                    effort: Some(effort.clone()),
                })?;
            }
            snapshot
        }
        None => {
            let response = client
                .request(HostRequest::OpenOrCreateSession {
                    cwd: cwd.to_string_lossy().into_owned(),
                    title: args.title.clone(),
                    tool: args.tool.clone(),
                    model: args.model.clone(),
                    effort: args.effort.clone(),
                    name: args.name.clone(),
                    role: args.role.clone(),
                })
                .map_err(|error| anyhow::anyhow!(error.message))?;
            let HostResponse::Snapshot { snapshot } = response else {
                bail!("unexpected create response: {response:?}");
            };
            snapshot
        }
    };
    let session_id = created.session_id.clone();

    let timeout_secs = args.timeout_secs.filter(|secs| *secs > 0);
    if let Some(secs) = timeout_secs {
        let watchdog = watchdog.or_else(|| {
            crate::server::client::Client::connect(home)
                .ok()
                .map(|client| Box::new(client) as Box<dyn crate::server::AppServerClient>)
        });
        if let Some(mut watchdog) = watchdog {
            let budget_session = session_id.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(secs));
                let _ = watchdog.request(HostRequest::CancelTurn {
                    session_id: budget_session,
                });
            });
        }
    }

    // Subscribe before submitting so no streamed event can be missed.
    client
        .attach(AttachRequest {
            session_id: session_id.clone(),
            cursor: None,
            writer: true,
        })
        .map_err(|error| anyhow::anyhow!(error.message))?;
    let submitted = client
        .request(HostRequest::SubmitTurn {
            session_id: session_id.clone(),
            text: text.to_string(),
            images: Vec::new(),
            steers: Vec::new(),
        })
        .map_err(|error| anyhow::anyhow!(error.message))?;
    let ahead = match submitted {
        HostResponse::TurnSubmitted { ahead } => ahead,
        other => bail!("unexpected submit response: {other:?}"),
    };
    let printer = ExecPrinter { json: args.json };
    let mut printed_text = false;
    let mut streamed = false;
    let mut remaining = ahead;
    let mut cancelled = false;
    // Ctrl-C cancels through the server connection (never by dropping a local
    // session handle) and lets the turn report its cancelled outcome.
    let interrupted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let interrupted_flag = interrupted.clone();
    let _ = ctrlc::set_handler(move || {
        interrupted_flag.store(true, std::sync::atomic::Ordering::SeqCst);
    });
    loop {
        if interrupted.swap(false, std::sync::atomic::Ordering::SeqCst) {
            let _ = client.request(HostRequest::CancelTurn {
                session_id: session_id.clone(),
            });
        }
        match client.next_event_for(&session_id, Some(std::time::Duration::from_millis(200))) {
            Ok(Some(envelope)) => match envelope.event {
                SessionEvent::Agent { event } => {
                    printer.event(&event, &mut printed_text, &mut streamed);
                }
                SessionEvent::TurnFinished { status, error, .. } => {
                    if remaining > 0 {
                        remaining -= 1;
                        continue;
                    }
                    let _ = client.detach(&session_id);
                    if let Some(error) = error {
                        if !args.json {
                            eprintln!("dot-code: {error}");
                        }
                        return Ok(1);
                    }
                    if status == "cancelled" {
                        cancelled = true;
                    }
                    break;
                }
                _ => {}
            },
            Ok(None) => continue,
            Err(error) => {
                if !args.json {
                    eprintln!("dot-code: daemon connection lost: {error}");
                }
                return Ok(1);
            }
        }
    }
    Ok(if cancelled { 130 } else { 0 })
}

fn event_json(event: &AgentEvent) -> Value {
    match event {
        AgentEvent::TurnStarted { started_at_ms } => {
            json!({"type":"turn_started","started_at_ms":started_at_ms})
        }
        AgentEvent::UserMessage { text, images } => json!({
            "type":"user_message","text":text,"images":images
        }),
        AgentEvent::Steer { text, images } => json!({
            "type":"steer","text":text,"images":images
        }),
        AgentEvent::Queued { id, text, images } => json!({
            "type":"queued","id":id,"text":text,"images":images
        }),
        AgentEvent::TextDelta { delta } => json!({"type":"text_delta","delta":delta}),
        AgentEvent::ReasoningDelta { delta } => json!({"type":"reasoning_delta","delta":delta}),
        AgentEvent::AssistantMessage { text } => json!({"type":"assistant_message","text":text}),
        AgentEvent::ToolStarted {
            call_id,
            tool,
            action,
            description,
            code,
            editing,
        } => json!({
            "type":"tool_started","call_id":call_id,"tool":tool,"action":action,
            "description":description,"code":code,"editing":editing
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
            edits,
            ..
        } => json!({
            "type":"tool_finished","call_id":call_id,"tool":tool,"action":action,
            "status":status,"duration_ms":duration_ms,"output_path":output_path,
            "output_preview":output_preview,"conflict":conflict,"edits":edits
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

fn run_stats(home: Home, args: StatsArgs) -> Result<i32> {
    let result = app_result(app::stats::query(
        &home,
        &app::stats::StatsQuery {
            session: args.session.clone(),
            cwd: args.cwd.clone(),
        },
    ))?;
    if args.json {
        println!("{}", serde_json::to_string_pretty(&result.summary)?);
    } else if result.records.is_empty() {
        println!("No harness metrics recorded yet.");
    } else {
        let durations: Vec<u64> = result
            .records
            .iter()
            .map(|record| record.duration_ms)
            .collect();
        print!("{}", format_visual_summary(&result.summary, &durations));
    }
    Ok(0)
}

fn run_sessions(home: Home, args: SessionsArgs) -> Result<i32> {
    match args.command {
        SessionsCommand::List => {
            let sessions = app_result(app::session::try_list(&home))?;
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
            let overview = app_result(app::session::overview(&home, &full))?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "meta": overview.meta,
                    "session_dir": overview.dir,
                    "transcript": overview.transcript_path,
                    "items": overview.items
                }))?
            );
            Ok(0)
        }
        SessionsCommand::Rename { id, title } => {
            let full = resolve_session_id(&home, &id)?;
            app_result(app::session::rename_saved(&home, &full, &title.join(" ")))?;
            println!("renamed {full}");
            Ok(0)
        }
        SessionsCommand::Archive { id } => {
            let full = resolve_session_id(&home, &id)?;
            app_result(app::session::archive_saved(&home, &full, true))?;
            println!("archived {full}");
            Ok(0)
        }
        SessionsCommand::Unarchive { id } => {
            let full = resolve_session_id(&home, &id)?;
            app_result(app::session::archive_saved(&home, &full, false))?;
            println!("unarchived {full}");
            Ok(0)
        }
        SessionsCommand::Rm { id, yes } => {
            let full = resolve_session_id(&home, &id)?;
            if !yes {
                bail!("Refusing to delete {full} without --yes");
            }
            app_result(app::session::remove(&home, &full))?;
            println!("removed {full}");
            Ok(0)
        }
        SessionsCommand::Export { id, output } => {
            let full = resolve_session_id(&home, &id)?;
            let bytes = app_result(app::session::export_transcript(
                &home,
                &full,
                output.as_deref(),
            ))?;
            match output {
                Some(output) => {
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

fn run_code_mode(args: CodeModeArgs) -> Result<i32> {
    match args.command {
        CodeModeCommand::List { code_modes_dir } => {
            let modes = crate::host::available_modes(&code_modes_dir);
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
            let modes = crate::host::available_modes(&code_modes_dir);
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
                    let prompt = crate::core::code_mode::probe_prompt(&manifest, None)?;
                    let mut worker = WorkerProcess::spawn(&manifest)
                        .map_err(|error| anyhow::anyhow!(error.message().to_string()))?;
                    worker
                        .initialize(&manifest, false, None)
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

fn app_result<T>(result: Result<T, String>) -> Result<T> {
    result.map_err(anyhow::Error::msg)
}

pub(crate) fn find_meta(home: &Home, id: &str) -> Result<SessionMeta> {
    app_result(app::session::meta(home, id))
}

pub(crate) fn resolve_session_id(home: &Home, value: &str) -> Result<String> {
    app_result(app::session::resolve_id(home, value))
}

#[allow(dead_code)]
fn _keep_arc(_: Arc<()>) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "tui")]
    #[test]
    fn top_level_session_argument_defaults_to_tui() {
        let cli = Cli::try_parse_from(["dot-code", "--session", "abc", "--tool", "bash"]).unwrap();
        assert!(cli.command.is_none());
        assert_eq!(cli.tui.session.as_deref(), Some("abc"));
        assert_eq!(cli.tui.tool.as_deref(), Some("bash"));
    }
}

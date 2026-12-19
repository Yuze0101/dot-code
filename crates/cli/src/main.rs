use clap::{Args, CommandFactory, Parser, Subcommand};
use dot_code_host::{
    ApiLogin, Host, HostError, OAuthOptions, ProviderKind, RunOptions, RunSelection, TraceOptions,
};
use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "dot-code",
    version,
    about = "Dot Code: a headless coding agent with one Bash tool and a model-managed context file."
)]
struct Cli {
    #[arg(
        short = 'p',
        long = "print",
        value_name = "TASK",
        allow_hyphen_values = true
    )]
    task: Option<String>,
    #[arg(long)]
    json: bool,
    #[arg(short = 'c', long = "continue")]
    cont: bool,
    #[arg(long, num_args = 0..=1, default_missing_value = "", value_name = "SESSION")]
    resume: Option<String>,
    #[arg(long)]
    fork: bool,
    #[arg(long)]
    model: Option<String>,
    #[arg(long)]
    provider: Option<String>,
    #[arg(long)]
    api_base: Option<String>,
    #[arg(long)]
    api_key_env: Option<String>,
    #[arg(long, alias = "effort")]
    reasoning_effort: Option<String>,
    #[arg(long)]
    cwd: Option<PathBuf>,
    #[arg(long)]
    max_turns: Option<u32>,
    #[arg(long = "image", value_name = "PATH")]
    images: Vec<PathBuf>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand, Debug)]
enum Command {
    Login(LoginArgs),
    Logout {
        service: Option<String>,
    },
    Status {
        #[arg(long)]
        json: bool,
    },
    Models {
        connection: Option<String>,
        #[arg(long)]
        json: bool,
    },
    Sessions(SessionsArgs),
    Trace(TraceArgs),
    Skills {
        #[arg(long)]
        json: bool,
    },
    Trust {
        path: Option<PathBuf>,
    },
    Untrust {
        path: Option<PathBuf>,
    },
}

#[derive(Args, Debug)]
struct LoginArgs {
    #[arg(default_value = "openai")]
    service: String,
    #[arg(long)]
    api_key: Option<String>,
    #[arg(long = "api-key-env", alias = "key-env")]
    api_key_env: Option<String>,
    #[arg(long)]
    provider: Option<String>,
    #[arg(long)]
    api_base: Option<String>,
    #[arg(long)]
    model: Option<String>,
    #[arg(long)]
    default: bool,
    #[arg(long)]
    oauth: bool,
    #[arg(long)]
    no_browser: bool,
}

#[derive(Args, Debug)]
struct SessionsArgs {
    #[command(subcommand)]
    command: Option<SessionsCommand>,
}

#[derive(Subcommand, Debug)]
enum SessionsCommand {
    List {
        #[arg(long)]
        json: bool,
    },
    Export {
        id: String,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    Rm {
        id: String,
        #[arg(long)]
        yes: bool,
    },
    Rename {
        id: String,
        title: String,
    },
}

#[derive(Args, Debug)]
struct TraceArgs {
    id: Option<String>,
    #[arg(long)]
    request: bool,
    #[arg(long)]
    verify: bool,
}

fn main() {
    std::process::exit(run());
}

fn run() -> i32 {
    let cli = Cli::parse();
    if let Some(command) = cli.command {
        if cli.task.is_some() || cli.cont || cli.resume.is_some() || cli.fork {
            eprintln!("error: run options cannot be combined with a subcommand");
            return 2;
        }
        return dispatch(command, cli.cwd);
    }
    if cli.task.is_none() {
        if cli.cont || cli.resume.is_some() || cli.fork {
            eprintln!("error: -c, --resume, and --fork require -p TASK");
            return 2;
        }
        let mut command = Cli::command();
        if command.print_long_help().is_err() {
            return 1;
        }
        println!();
        return 0;
    }
    run_task(cli)
}

fn dispatch(command: Command, cwd: Option<PathBuf>) -> i32 {
    let host = match Host::open() {
        Ok(host) => host,
        Err(error) => return print_error(error),
    };
    match command {
        Command::Login(args) => login(&host, args),
        Command::Logout { service } => match host.logout(service.as_deref()) {
            Ok(message) => {
                println!("{message}");
                0
            }
            Err(error) => print_error(error),
        },
        Command::Status { json } => match host.status() {
            Ok(report) => {
                if json {
                    print_json(&report)
                } else {
                    print_status(&report)
                }
            }
            Err(error) => print_error(error),
        },
        Command::Models { connection, json } => match host.models(connection.as_deref()) {
            Ok(models) => {
                if json {
                    print_json(&models)
                } else {
                    for model in models {
                        println!("{}", model.id);
                    }
                    0
                }
            }
            Err(error) => print_error(error),
        },
        Command::Sessions(args) => sessions(&host, args),
        Command::Trace(args) => trace(&host, args),
        Command::Skills { json } => {
            let cwd = match current_dir(cwd) {
                Ok(cwd) => cwd,
                Err(error) => return print_error(error),
            };
            let skills = host.skills(&cwd);
            if json {
                print_json(&skills)
            } else {
                for skill in skills {
                    println!(
                        "{}\t{}\t{}\t{}",
                        skill.scope,
                        skill.name,
                        skill.description,
                        skill.path.display()
                    );
                }
                0
            }
        }
        Command::Trust { path } => match current_dir(path.or(cwd)) {
            Ok(cwd) => set_trust(&host, &cwd, true),
            Err(error) => print_error(error),
        },
        Command::Untrust { path } => match current_dir(path.or(cwd)) {
            Ok(cwd) => set_trust(&host, &cwd, false),
            Err(error) => print_error(error),
        },
    }
}

fn set_trust(host: &Host, cwd: &std::path::Path, trusted: bool) -> i32 {
    match host.set_trust(cwd, trusted) {
        Ok(root) => {
            println!(
                "{} {}",
                if trusted { "Trusted" } else { "Untrusted" },
                root.display()
            );
            0
        }
        Err(error) => print_error(error),
    }
}

fn login(host: &Host, args: LoginArgs) -> i32 {
    if args.oauth || args.service == "chatgpt" {
        let result = host.login_chatgpt(
            &OAuthOptions {
                default: args.default,
                no_browser: args.no_browser,
                auth_base: None,
            },
            &mut |line| eprintln!("{line}"),
        );
        return match result {
            Ok(outcome) => {
                println!("{}", outcome.message);
                0
            }
            Err(error) => print_error(error),
        };
    }
    let provider = match parse_provider(args.provider.as_deref()) {
        Ok(provider) => provider,
        Err(error) => {
            eprintln!("error: {error}");
            return 2;
        }
    };
    let key = match args.api_key.filter(|key| !key.trim().is_empty()) {
        Some(key) => key,
        None => {
            let env_name = args.api_key_env.clone().or_else(|| {
                dot_code_host::preset(&args.service).map(|preset| preset.api_key_env.to_string())
            });
            if let Some(env_name) = env_name {
                if let Ok(value) = std::env::var(&env_name) {
                    if !value.trim().is_empty() {
                        value
                    } else if let Some(key) = prompt_for_key(&args.service) {
                        key
                    } else {
                        return 1;
                    }
                } else if let Some(key) = prompt_for_key(&args.service) {
                    key
                } else {
                    return 1;
                }
            } else if let Some(key) = prompt_for_key(&args.service) {
                key
            } else {
                return 1;
            }
        }
    };
    let request = ApiLogin {
        service: args.service,
        api_key: key,
        default: args.default,
        provider,
        api_base: args.api_base,
        model: args.model,
        api_key_env: args.api_key_env,
    };
    match host.login_api(request) {
        Ok(outcome) => {
            println!("{}", outcome.message);
            0
        }
        Err(error) => print_error(error),
    }
}

fn prompt_for_key(service: &str) -> Option<String> {
    if io::stdin().is_terminal() {
        eprint!("API key for {service}: ");
        let _ = io::stderr().flush();
        let mut line = String::new();
        if io::stdin().read_line(&mut line).is_err() {
            return None;
        }
        let key = line.trim().to_string();
        if key.is_empty() {
            eprintln!("error: API key is empty");
            None
        } else {
            Some(key)
        }
    } else {
        let mut value = String::new();
        if io::stdin().read_to_string(&mut value).is_err() {
            eprintln!("error: could not read API key from standard input");
            return None;
        }
        let key = value.trim().to_string();
        if key.is_empty() {
            eprintln!("error: pass --api-key or provide the key on standard input");
            None
        } else {
            Some(key)
        }
    }
}

fn sessions(host: &Host, args: SessionsArgs) -> i32 {
    match args
        .command
        .unwrap_or(SessionsCommand::List { json: false })
    {
        SessionsCommand::List { json } => match host.sessions() {
            Ok(sessions) => {
                if json {
                    print_json(&sessions)
                } else {
                    for session in sessions {
                        println!(
                            "{}\t{}\t{}\t{}\t{}",
                            session.id,
                            session.updated_at,
                            session.status,
                            session.model,
                            session.title
                        );
                    }
                    0
                }
            }
            Err(error) => print_error(error),
        },
        SessionsCommand::Export { id, output } => match host.export_session(&id) {
            Ok(markdown) => {
                if let Some(path) = output {
                    if let Err(error) = fs::write(&path, markdown) {
                        return print_error(error.into());
                    }
                    println!("{}", path.display());
                } else {
                    print!("{markdown}");
                }
                0
            }
            Err(error) => print_error(error),
        },
        SessionsCommand::Rm { id, yes } => {
            if !yes {
                eprintln!("error: pass --yes to delete session {id}");
                return 2;
            }
            match host.remove_session(&id) {
                Ok(()) => {
                    println!("Moved session {id} to trash");
                    0
                }
                Err(error) => print_error(error),
            }
        }
        SessionsCommand::Rename { id, title } => match host.rename_session(&id, &title) {
            Ok(meta) => {
                println!("Renamed session {} to {}", meta.id, meta.title);
                0
            }
            Err(error) => print_error(error),
        },
    }
}

fn trace(host: &Host, args: TraceArgs) -> i32 {
    match host.trace(&TraceOptions {
        session: args.id,
        request: args.request,
        verify: args.verify,
    }) {
        Ok(report) => {
            print!("{}", report.text);
            if report.verified {
                0
            } else {
                1
            }
        }
        Err(error) => print_error(error),
    }
}

fn run_task(cli: Cli) -> i32 {
    let mut task = cli.task.expect("task checked");
    if task.trim() == "-" {
        task.clear();
        if let Err(error) = io::stdin().read_to_string(&mut task) {
            eprintln!("error: could not read task from standard input: {error}");
            return 1;
        }
        if task.trim().is_empty() {
            eprintln!("error: task on standard input is empty");
            return 2;
        }
    }
    if cli.cont && cli.resume.is_some() {
        eprintln!("error: use either -c or --resume, not both");
        return 2;
    }
    let provider = match parse_provider(cli.provider.as_deref()) {
        Ok(provider) => provider,
        Err(error) => {
            eprintln!("error: {error}");
            return 2;
        }
    };
    let selection = if cli.cont {
        RunSelection::Continue
    } else if let Some(id) = cli.resume {
        RunSelection::Resume(if id.is_empty() { None } else { Some(id) })
    } else {
        RunSelection::New
    };
    if cli.fork && matches!(&selection, RunSelection::New) {
        eprintln!("error: --fork requires -c or --resume");
        return 2;
    }
    let cwd = match current_dir(cli.cwd) {
        Ok(cwd) => cwd,
        Err(error) => return print_error(error),
    };
    let host = match Host::open() {
        Ok(host) => host,
        Err(error) => return print_error(error),
    };
    let cancel = dot_code_host::CancelToken::new();
    let signal_cancel = cancel.clone();
    if let Err(error) = ctrlc::set_handler(move || signal_cancel.cancel()) {
        eprintln!("error: could not install signal handler: {error}");
        return 1;
    }
    let options = RunOptions {
        task,
        images: cli.images,
        cwd,
        selection,
        fork: cli.fork,
        model: cli.model,
        provider,
        api_base: cli.api_base,
        api_key_env: cli.api_key_env,
        reasoning_effort: cli.reasoning_effort,
        max_turns: cli.max_turns,
        interactive: false,
        cancel,
    };
    let json = cli.json;
    let mut printed_delta = false;
    let result = host.run(options, &mut |stored| {
        if json {
            if let Ok(line) = serde_json::to_string(&stored) {
                println!("{line}");
            }
            return;
        }
        match &stored.event {
            dot_code_host::Event::TextDelta { delta, .. } => {
                print!("{delta}");
                let _ = io::stdout().flush();
                printed_delta = true;
            }
            dot_code_host::Event::ToolStarted { command, .. } => {
                eprintln!("$ {command}");
            }
            dot_code_host::Event::ToolFinished {
                status,
                exit_code,
                duration_ms,
                output_path,
                ..
            } => {
                let exit = exit_code
                    .map(|code| code.to_string())
                    .unwrap_or_else(|| "-".to_string());
                if output_path.is_empty() {
                    eprintln!("[{status}, exit {exit}, {duration_ms}ms]");
                } else {
                    eprintln!("[{status}, exit {exit}, {duration_ms}ms] {output_path}");
                }
            }
            dot_code_host::Event::ContextEdited {
                accepted,
                error,
                before_items,
                after_items,
                ..
            } => {
                if *accepted {
                    eprintln!("context edited: {before_items} -> {after_items} items");
                } else {
                    eprintln!(
                        "context edit rejected: {}",
                        error.as_deref().unwrap_or("invalid context")
                    );
                }
            }
            dot_code_host::Event::Note { message, .. } => eprintln!("note: {message}"),
            dot_code_host::Event::Error { message, .. } => eprintln!("error: {message}"),
            _ => {}
        }
    });
    let outcome = match result {
        Ok(outcome) => outcome,
        Err(error) => return print_error(error),
    };
    if !json {
        if printed_delta {
            println!();
        } else if !outcome.reply.is_empty() {
            println!("{}", outcome.reply);
        }
    }
    match outcome.status.as_str() {
        "completed" => 0,
        "cancelled" => 130,
        _ => 1,
    }
}

fn parse_provider(value: Option<&str>) -> Result<Option<ProviderKind>, String> {
    value.map(|value| value.parse::<ProviderKind>()).transpose()
}

fn current_dir(cwd: Option<PathBuf>) -> Result<PathBuf, HostError> {
    match cwd {
        Some(cwd) => Ok(cwd),
        None => Ok(std::env::current_dir()?),
    }
}

fn print_json<T: serde::Serialize>(value: &T) -> i32 {
    match serde_json::to_string_pretty(value) {
        Ok(text) => {
            println!("{text}");
            0
        }
        Err(error) => {
            eprintln!("error: {error}");
            1
        }
    }
}

fn print_status(report: &dot_code_host::StatusReport) -> i32 {
    println!("Dot Code home: {}", report.root);
    println!(
        "Default connection: {}",
        report.default_connection.as_deref().unwrap_or("none")
    );
    println!("Connections:");
    if report.connections.is_empty() {
        println!("  (none)");
    }
    for connection in &report.connections {
        println!(
            "  - {}: {} {} · {} · credential: {}",
            connection.name,
            connection.provider,
            connection.model,
            connection.api_base,
            connection.credential
        );
    }
    println!(
        "Saved API keys: {}",
        if report.api_keys.is_empty() {
            "(none)".to_string()
        } else {
            report.api_keys.join(", ")
        }
    );
    println!("OAuth accounts:");
    if report.oauth.is_empty() {
        println!("  (none)");
    }
    for account in &report.oauth {
        println!(
            "  - {}: {} ({}, expires {})",
            account.service,
            account.email.as_deref().unwrap_or("-"),
            account.account_id,
            account.expires_at
        );
    }
    0
}

fn print_error(error: HostError) -> i32 {
    eprintln!("error: {error}");
    1
}

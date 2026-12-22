use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "dot-code",
    version,
    about = "Dot Code: a headless coding agent with one Bash tool and a model-managed context file."
)]
pub struct Cli {
    #[arg(
        short = 'p',
        long = "print",
        value_name = "TASK",
        allow_hyphen_values = true
    )]
    pub task: Option<String>,
    #[arg(long)]
    pub json: bool,
    #[arg(short = 'c', long = "continue")]
    pub cont: bool,
    #[arg(long, num_args = 0..=1, default_missing_value = "", value_name = "SESSION")]
    pub resume: Option<String>,
    #[arg(long)]
    pub fork: bool,
    #[arg(long)]
    pub model: Option<String>,
    #[arg(long)]
    pub provider: Option<String>,
    #[arg(long)]
    pub api_base: Option<String>,
    #[arg(long)]
    pub api_key_env: Option<String>,
    #[arg(long, alias = "effort")]
    pub reasoning_effort: Option<String>,
    #[arg(long)]
    pub cwd: Option<PathBuf>,
    #[arg(long)]
    pub max_turns: Option<u32>,
    #[arg(long = "image", value_name = "PATH")]
    pub images: Vec<PathBuf>,
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand, Debug)]
pub enum Command {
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
    Serve {
        #[arg(long)]
        idle_ms: Option<u64>,
    },
}

#[derive(Args, Debug)]
pub struct LoginArgs {
    #[arg(default_value = "openai")]
    pub service: String,
    #[arg(long)]
    pub api_key: Option<String>,
    #[arg(long = "api-key-env", alias = "key-env")]
    pub api_key_env: Option<String>,
    #[arg(long)]
    pub provider: Option<String>,
    #[arg(long)]
    pub api_base: Option<String>,
    #[arg(long)]
    pub model: Option<String>,
    #[arg(long)]
    pub default: bool,
    #[arg(long)]
    pub oauth: bool,
    #[arg(long)]
    pub no_browser: bool,
}

#[derive(Args, Debug)]
pub struct SessionsArgs {
    #[command(subcommand)]
    pub command: Option<SessionsCommand>,
}

#[derive(Subcommand, Debug)]
pub enum SessionsCommand {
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
pub struct TraceArgs {
    pub id: Option<String>,
    #[arg(long)]
    pub request: bool,
    #[arg(long)]
    pub verify: bool,
}

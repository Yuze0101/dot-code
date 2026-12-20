mod args;
mod commands;
mod output;
mod run;

use args::Cli;
use clap::{CommandFactory, Parser};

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
        return commands::dispatch(command, cli.cwd);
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
    run::run_task(cli)
}

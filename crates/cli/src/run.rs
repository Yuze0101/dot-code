use crate::args::Cli;
use crate::output::{current_dir, parse_provider, print_error};
use dot_code_host::{Host, RunOptions, RunSelection};
use std::io::{self, Read, Write};

pub fn run_task(cli: Cli) -> i32 {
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
    let _ = host.ensure_detected_default();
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
        steer: None,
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

use crate::args::Cli;
use crate::output::{current_dir, parse_provider, print_error};
use dot_code_host::{HostError, StoredEvent};
use dot_code_server::Client;
use serde_json::{json, Value};
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static CLIENT_SEQ: AtomicU64 = AtomicU64::new(1);

fn unique_client() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let seq = CLIENT_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("cli-run-{}-{nanos}-{seq}", std::process::id())
}

fn print_event(stored: &StoredEvent, printed_delta: &mut bool) {
    match &stored.event {
        dot_code_host::Event::TextDelta { delta, .. } => {
            print!("{delta}");
            let _ = io::stdout().flush();
            *printed_delta = true;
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
}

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
    if cli.fork && !(cli.cont || cli.resume.is_some()) {
        eprintln!("error: --fork requires -c or --resume");
        return 2;
    }
    let cwd = match current_dir(cli.cwd) {
        Ok(cwd) => cwd,
        Err(error) => return print_error(error),
    };
    let client = Client::new(dot_code_server::data_root(), unique_client());
    let cancel_client = client.clone();
    if let Err(error) = ctrlc::set_handler(move || {
        let _ = cancel_client.call("cancel_cli", json!([]));
    }) {
        eprintln!("error: could not install signal handler: {error}");
        return 1;
    }
    let images: Vec<String> = cli
        .images
        .iter()
        .map(|path| path.display().to_string())
        .collect();
    let environment: Vec<(String, String)> = std::env::vars().collect();
    let params = json!([
        task,
        images,
        cwd.display().to_string(),
        cli.cont,
        cli.resume,
        cli.fork,
        cli.model,
        provider.map(|kind| kind.as_str()),
        cli.api_base,
        cli.api_key_env,
        cli.reasoning_effort,
        cli.max_turns,
        environment,
    ]);
    let json_output = cli.json;
    let mut printed_delta = false;
    let result = client.call_with_events("run_task", params, |line| {
        if line.get("type").and_then(Value::as_str) == Some("progress") {
            if let Some(text) = line.get("line").and_then(Value::as_str) {
                eprintln!("{text}");
            }
            return;
        }
        let Some(stored) = line.get("stored") else {
            return;
        };
        let stored: StoredEvent = match serde_json::from_value(stored.clone()) {
            Ok(stored) => stored,
            Err(_) => return,
        };
        if json_output {
            if let Ok(line) = serde_json::to_string(&stored) {
                println!("{line}");
            }
            return;
        }
        print_event(&stored, &mut printed_delta);
    });
    let outcome = match result {
        Ok(value) => value,
        Err(error) => return print_error(HostError::message(error)),
    };
    let status = outcome.get("status").and_then(Value::as_str).unwrap_or("");
    let reply = outcome.get("reply").and_then(Value::as_str).unwrap_or("");
    if !json_output {
        if printed_delta {
            println!();
        } else if !reply.is_empty() {
            println!("{reply}");
        }
    }
    match status {
        "completed" => 0,
        "cancelled" => 130,
        _ => 1,
    }
}

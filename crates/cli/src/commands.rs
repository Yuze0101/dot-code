use crate::args::{Command, LoginArgs, SessionsArgs, SessionsCommand, TraceArgs};
use crate::output::{current_dir, parse_provider, print_error, print_json, print_status};
use dot_code_host::{HostError, ModelInfo, SessionMeta, SkillInfo, StatusReport};
use dot_code_server::Client;
use serde_json::{json, Value};
use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn unique_client() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("cli-{}-{nanos}", std::process::id())
}

fn client() -> Client {
    Client::new(dot_code_server::data_root(), unique_client())
}

fn rpc_error(error: String) -> i32 {
    print_error(HostError::message(error))
}

pub fn dispatch(command: Command, cwd: Option<PathBuf>) -> i32 {
    if let Command::Serve { idle_ms } = command {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop_flag = std::sync::Arc::clone(&stop);
        if let Err(error) = ctrlc::set_handler(move || {
            stop_flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }) {
            eprintln!("error: could not install signal handler: {error}");
            return 1;
        }
        return match dot_code_server::serve_with_stop(dot_code_server::data_root(), idle_ms, stop) {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("error: {error}");
                1
            }
        };
    }
    let client = client();
    match command {
        Command::Serve { .. } => unreachable!(),
        Command::Login(args) => login(&client, args),
        Command::Logout { service } => match client.call("cli_logout", json!([service])) {
            Ok(value) => {
                println!("{}", value.as_str().unwrap_or_default());
                0
            }
            Err(error) => rpc_error(error),
        },
        Command::Status { json: as_json } => match client.call("cli_status", json!([])) {
            Ok(value) => match serde_json::from_value::<StatusReport>(value.clone()) {
                Ok(report) => {
                    if as_json {
                        print_json(&report)
                    } else {
                        print_status(&report)
                    }
                }
                Err(_) => {
                    if as_json {
                        print_json(&value)
                    } else {
                        eprintln!("error: invalid status from server");
                        1
                    }
                }
            },
            Err(error) => rpc_error(error),
        },
        Command::Models {
            connection,
            json: as_json,
        } => match client.call("cli_models", json!([connection])) {
            Ok(value) => {
                if as_json {
                    print_json(&value)
                } else {
                    match serde_json::from_value::<Vec<ModelInfo>>(value) {
                        Ok(models) => {
                            for model in models {
                                println!("{}", model.id);
                            }
                            0
                        }
                        Err(error) => rpc_error(error.to_string()),
                    }
                }
            }
            Err(error) => rpc_error(error),
        },
        Command::Sessions(args) => sessions(&client, args),
        Command::Trace(args) => trace(&client, args),
        Command::Skills { json: as_json } => {
            let cwd = match current_dir(cwd) {
                Ok(cwd) => cwd,
                Err(error) => return print_error(error),
            };
            match client.call("cli_skills", json!([cwd.display().to_string()])) {
                Ok(value) => {
                    if as_json {
                        print_json(&value)
                    } else {
                        match serde_json::from_value::<Vec<SkillInfo>>(value) {
                            Ok(skills) => {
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
                            Err(error) => rpc_error(error.to_string()),
                        }
                    }
                }
                Err(error) => rpc_error(error),
            }
        }
        Command::Trust { path } => match current_dir(path.or(cwd)) {
            Ok(cwd) => set_trust(&client, &cwd, true),
            Err(error) => print_error(error),
        },
        Command::Untrust { path } => match current_dir(path.or(cwd)) {
            Ok(cwd) => set_trust(&client, &cwd, false),
            Err(error) => print_error(error),
        },
    }
}

fn set_trust(client: &Client, cwd: &std::path::Path, trusted: bool) -> i32 {
    match client.call("cli_set_trust", json!([cwd.display().to_string(), trusted])) {
        Ok(value) => {
            println!(
                "{} {}",
                if trusted { "Trusted" } else { "Untrusted" },
                value.as_str().unwrap_or_default()
            );
            0
        }
        Err(error) => rpc_error(error),
    }
}

fn login(client: &Client, args: LoginArgs) -> i32 {
    if args.oauth || args.service == "chatgpt" {
        let result = client.call_with_events(
            "cli_login_chatgpt",
            json!([args.default, args.no_browser]),
            |value| {
                if let Some(line) = value.get("line").and_then(Value::as_str) {
                    eprintln!("{line}");
                }
            },
        );
        return match result {
            Ok(value) => {
                println!(
                    "{}",
                    value
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                );
                0
            }
            Err(error) => rpc_error(error),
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
    match client.call(
        "cli_login",
        json!([
            args.service,
            key,
            args.default,
            provider.map(|kind| kind.as_str()),
            args.api_base,
            args.model,
            args.api_key_env,
        ]),
    ) {
        Ok(value) => {
            println!(
                "{}",
                value
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
            );
            0
        }
        Err(error) => rpc_error(error),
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

fn sessions(client: &Client, args: SessionsArgs) -> i32 {
    match args
        .command
        .unwrap_or(SessionsCommand::List { json: false })
    {
        SessionsCommand::List { json: as_json } => {
            match client.call("cli_sessions_list", json!([])) {
                Ok(value) => {
                    if as_json {
                        print_json(&value)
                    } else {
                        match serde_json::from_value::<Vec<SessionMeta>>(value) {
                            Ok(sessions) => {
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
                            Err(error) => rpc_error(error.to_string()),
                        }
                    }
                }
                Err(error) => rpc_error(error),
            }
        }
        SessionsCommand::Export { id, output } => {
            match client.call("cli_sessions_export", json!([id])) {
                Ok(value) => {
                    let markdown = value.as_str().unwrap_or_default();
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
                Err(error) => rpc_error(error),
            }
        }
        SessionsCommand::Rm { id, yes } => {
            if !yes {
                eprintln!("error: pass --yes to delete session {id}");
                return 2;
            }
            match client.call("cli_sessions_remove", json!([id])) {
                Ok(value) => {
                    println!("{}", value.as_str().unwrap_or_default());
                    0
                }
                Err(error) => rpc_error(error),
            }
        }
        SessionsCommand::Rename { id, title } => {
            match client.call("cli_sessions_rename", json!([id, title])) {
                Ok(value) => {
                    println!("{}", value.as_str().unwrap_or_default());
                    0
                }
                Err(error) => rpc_error(error),
            }
        }
    }
}

fn trace(client: &Client, args: TraceArgs) -> i32 {
    match client.call("cli_trace", json!([args.id, args.request, args.verify])) {
        Ok(value) => {
            let text = value
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default();
            print!("{text}");
            if value
                .get("verified")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                0
            } else {
                1
            }
        }
        Err(error) => rpc_error(error),
    }
}

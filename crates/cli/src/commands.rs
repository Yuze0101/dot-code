use crate::args::{Command, LoginArgs, SessionsArgs, SessionsCommand, TraceArgs};
use crate::output::{current_dir, parse_provider, print_error, print_json, print_status};
use dot_code_host::{ApiLogin, Host, OAuthOptions, TraceOptions};
use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::PathBuf;

pub fn dispatch(command: Command, cwd: Option<PathBuf>) -> i32 {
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

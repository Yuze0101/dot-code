use dot_code_host::{HostError, ProviderKind};
use std::path::PathBuf;

pub fn parse_provider(value: Option<&str>) -> Result<Option<ProviderKind>, String> {
    value.map(|value| value.parse::<ProviderKind>()).transpose()
}

pub fn current_dir(cwd: Option<PathBuf>) -> Result<PathBuf, HostError> {
    match cwd {
        Some(cwd) => Ok(cwd),
        None => Ok(std::env::current_dir()?),
    }
}

pub fn print_json<T: serde::Serialize>(value: &T) -> i32 {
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

pub fn print_status(report: &dot_code_host::StatusReport) -> i32 {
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

pub fn print_error(error: HostError) -> i32 {
    eprintln!("error: {error}");
    1
}

//! `dot-code web fetch` CLI shared by Bash and the JavaScript worker.
use anyhow::Result;
use clap::{Args, Subcommand};
use dot_code_core::web::{self, WebConfig};

#[derive(Args)]
pub struct WebArgs {
    #[command(subcommand)]
    command: WebCommand,
}

#[derive(Subcommand)]
enum WebCommand {
    /// Fetch a URL, extract readable text and save it in the session cache.
    Fetch {
        url: String,
        /// Ignore the session cache and fetch the page again.
        #[arg(long)]
        refresh: bool,
        /// Print a JSON object with path, preview and metadata.
        #[arg(long)]
        json: bool,
    },
    /// Show the current web helper configuration.
    Usage,
}

pub fn run(config: WebConfig, args: WebArgs) -> Result<i32> {
    match args.command {
        WebCommand::Fetch { url, refresh, json } => {
            let page = web::fetch(&config, &url, refresh)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&page)?);
            } else {
                if !page.title.is_empty() {
                    println!("Title: {}", page.title);
                }
                println!("URL: {}", page.final_url);
                println!("Saved: {}", page.path);
                if page.truncated {
                    println!(
                        "Chars: {} (preview truncated; read the saved file for the rest)",
                        page.chars
                    );
                } else {
                    println!("Chars: {}", page.chars);
                }
                println!("Preview:\n{}", page.preview);
            }
            Ok(0)
        }
        WebCommand::Usage => {
            println!("web fetch cache: {}", web::cache_dir().display());
            println!("timeout: {}s", config.timeout().as_secs());
            println!("max preview chars: {}", config.max_preview_chars());
            println!("content: HTML, plain text, Markdown and JSON");
            Ok(0)
        }
    }
}

//! `dot-code web search|fetch` CLI shared by Bash and the JavaScript worker.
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
    /// Search with the configured SearXNG backend.
    Search {
        /// Search query words.
        #[arg(required = true)]
        query: Vec<String>,
        /// Maximum number of results (1-10).
        #[arg(long)]
        limit: Option<usize>,
        /// Print a JSON array of {title,url,snippet}.
        #[arg(long)]
        json: bool,
    },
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
        WebCommand::Search { query, limit, json } => {
            let query = query.join(" ");
            let hits = web::search(&config, &query, limit)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&hits)?);
            } else if hits.is_empty() {
                println!("No results.");
            } else {
                for (index, hit) in hits.iter().enumerate() {
                    if hit.title.is_empty() {
                        println!("{}. {}", index + 1, hit.url);
                    } else {
                        println!("{}. {} — {}", index + 1, hit.title, hit.url);
                    }
                    if !hit.snippet.is_empty() {
                        println!("   {}", hit.snippet);
                    }
                }
            }
            Ok(0)
        }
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
            match config
                .searxng_url
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                Some(url) => println!("web search backend: SearXNG at {url}"),
                None => println!("web search backend: TinyFish keyless MCP (default)"),
            }
            let keyed = std::env::var("TINYFISH_API_KEY")
                .ok()
                .is_some_and(|value| !value.trim().is_empty());
            if config
                .searxng_url
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .is_none()
            {
                println!(
                    "tinyfish key: {}",
                    if keyed {
                        "TINYFISH_API_KEY set"
                    } else {
                        "not set (keyless mode, 50 searches/day per network)"
                    }
                );
            }
            println!("timeout: {}s", config.timeout().as_secs());
            println!("max results: {}", config.max_results());
            println!("max preview chars: {}", config.max_preview_chars());
            Ok(0)
        }
    }
}

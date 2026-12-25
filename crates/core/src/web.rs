//! Open-web helpers: SearXNG or keyless TinyFish search and bounded HTML/text fetch.
//!
//! These helpers are environment services for code mode, not model tools. They
//! run out of process through `dot-code web ... --json` for JavaScript and
//! directly through the CLI for Bash, sharing one implementation here.
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fmt::Write as _;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const DEFAULT_TIMEOUT_S: u64 = 20;
const MAX_TIMEOUT_S: u64 = 120;
const DEFAULT_MAX_RESULTS: usize = 5;
const MAX_RESULTS: usize = 10;
const DEFAULT_MAX_PREVIEW_CHARS: usize = 4000;
const MAX_PREVIEW_CHARS: usize = 100_000;
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const MAX_REDIRECTS: u32 = 5;
const MAX_TITLE_CHARS: usize = 200;
const MAX_SNIPPET_CHARS: usize = 400;
const MAX_URL_CHARS: usize = 1000;
const CACHE_TTL_MS: u64 = 10 * 60 * 1000;
const USER_AGENT: &str = concat!("dot-code/", env!("CARGO_PKG_VERSION"));
const ACCEPT_HEADER: &str =
    "text/html,application/xhtml+xml,text/plain,text/markdown,application/json;q=0.9,*/*;q=0.1";
const HTML_WIDTH: usize = 100;
const TINYFISH_MCP_URL: &str = "https://agent.tinyfish.ai/mcp";
const MCP_MAX_RESPONSE_BYTES: usize = 512 * 1024;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct WebConfig {
    /// Base URL of a SearXNG instance, e.g. `http://127.0.0.1:8080`.
    /// When unset, `web_search` uses TinyFish's keyless MCP search.
    #[serde(default)]
    pub searxng_url: Option<String>,
    #[serde(default)]
    pub timeout_s: Option<u64>,
    #[serde(default)]
    pub max_results: Option<usize>,
    #[serde(default)]
    pub max_preview_chars: Option<usize>,
}

impl WebConfig {
    pub fn timeout(&self) -> Duration {
        Duration::from_secs(
            self.timeout_s
                .unwrap_or(DEFAULT_TIMEOUT_S)
                .clamp(1, MAX_TIMEOUT_S),
        )
    }

    pub fn max_results(&self) -> usize {
        self.max_results
            .unwrap_or(DEFAULT_MAX_RESULTS)
            .clamp(1, MAX_RESULTS)
    }

    pub fn max_preview_chars(&self) -> usize {
        self.max_preview_chars
            .unwrap_or(DEFAULT_MAX_PREVIEW_CHARS)
            .clamp(1, MAX_PREVIEW_CHARS)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SearchHit {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FetchedPage {
    /// The requested URL.
    pub url: String,
    /// The URL after redirects.
    pub final_url: String,
    pub title: String,
    /// Extracted full text saved under the session web cache.
    pub path: String,
    /// Number of Unicode scalar values in the saved text.
    pub chars: usize,
    /// Leading slice of the saved text (bounded by `max_preview_chars`).
    pub preview: String,
    /// Whether the preview omits part of the page.
    pub truncated: bool,
}

#[derive(Serialize, Deserialize)]
struct CacheMeta {
    url: String,
    final_url: String,
    title: String,
    fetched_at_ms: u64,
    chars: usize,
}

/// Directory where fetched pages are cached for this session.
pub fn cache_dir() -> PathBuf {
    let root = std::env::var_os("DOT_CODE_SESSION_TMP")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("dot-code"));
    root.join("web")
}

fn agent(config: &WebConfig) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(config.timeout())
        .redirects(MAX_REDIRECTS)
        .build()
}

fn validate_http_url(url: &str) -> Result<String> {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    let rest = if lower.starts_with("https://") {
        &trimmed["https://".len()..]
    } else if lower.starts_with("http://") {
        &trimmed["http://".len()..]
    } else {
        bail!("Only http:// and https:// URLs are supported");
    };
    if trimmed.contains(char::is_whitespace) || trimmed.contains(['\r', '\n']) {
        bail!("URL contains whitespace");
    }
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    if host_end == 0 {
        bail!("URL is missing a host");
    }
    Ok(trimmed.to_string())
}

fn read_limited(response: ureq::Response, limit: usize, what: &str) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .with_context(|| format!("Reading {what}"))?;
    ensure!(
        bytes.len() <= limit,
        "{what} exceeds the {} MiB response limit",
        limit / (1024 * 1024)
    );
    Ok(bytes)
}

fn http_get(agent: &ureq::Agent, url: &str, accept: &str, what: &str) -> Result<ureq::Response> {
    match agent
        .get(url)
        .set("User-Agent", USER_AGENT)
        .set("Accept", accept)
        .call()
    {
        Ok(response) => Ok(response),
        Err(ureq::Error::Status(code, _)) => bail!("{what} failed with HTTP {code} for {url}"),
        Err(ureq::Error::Transport(error)) => bail!("{what} failed for {url}: {error}"),
    }
}

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_chars(text: &str, limit: usize) -> String {
    let mut out: String = text.chars().take(limit).collect();
    if text.chars().count() > limit {
        out.push('…');
    }
    out
}

fn clean_inline(text: &str, limit: usize) -> String {
    let collapsed = collapse_whitespace(text);
    let trimmed = collapsed.trim();
    if trimmed.chars().count() <= limit {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(limit).collect();
        out.push('…');
        out
    }
}

fn normalize_text(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines = Vec::new();
    let mut pending_blank = false;
    for line in normalized.lines() {
        let line = line.trim_end();
        if line.trim().is_empty() {
            pending_blank = true;
            continue;
        }
        if !lines.is_empty() && pending_blank {
            lines.push(String::new());
        }
        lines.push(line.to_string());
        pending_blank = false;
    }
    lines.join("\n").trim().to_string()
}

fn decode_basic_entities(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

fn extract_title_tag(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let open_end = lower[start..].find('>')? + start + 1;
    let close = lower[open_end..].find("</title>")? + open_end;
    let raw = html[open_end..close].trim();
    if raw.is_empty() {
        None
    } else {
        Some(clean_inline(&decode_basic_entities(raw), 300))
    }
}

fn extract_html(html: &str, url: &str) -> (String, String) {
    let mut title = String::new();
    let mut body = String::new();
    if let Ok(mut readability) = dom_smoothie::Readability::new(html, Some(url), None)
        && let Ok(article) = readability.parse()
    {
        title = clean_inline(&article.title, 300);
        let content = article.content.to_string();
        if !content.trim().is_empty()
            && let Ok(text) = html2text::from_read(content.as_bytes(), HTML_WIDTH)
        {
            body = normalize_text(&text);
        }
        if body.is_empty() {
            body = normalize_text(&article.text_content.to_string());
        }
    }
    if title.is_empty() {
        title = extract_title_tag(html).unwrap_or_default();
    }
    if body.is_empty()
        && let Ok(text) = html2text::from_read(html.as_bytes(), HTML_WIDTH)
    {
        body = normalize_text(&text);
    }
    (title, body)
}

fn title_from_text(text: &str, markdown: bool) -> String {
    let line = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("");
    let line = if markdown {
        line.trim().trim_start_matches('#').trim()
    } else {
        line.trim()
    };
    clean_inline(line, 120)
}

pub fn search(config: &WebConfig, query: &str, limit: Option<usize>) -> Result<Vec<SearchHit>> {
    let query = query.trim();
    ensure!(!query.is_empty(), "Search query is empty");
    let desired = limit
        .unwrap_or_else(|| config.max_results())
        .clamp(1, MAX_RESULTS);
    let searxng = config
        .searxng_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if let Some(base) = searxng {
        return search_searxng(config, base, query, desired);
    }
    let key = std::env::var("TINYFISH_API_KEY")
        .ok()
        .filter(|value| !value.trim().is_empty());
    search_tinyfish(config, TINYFISH_MCP_URL, key.as_deref(), query, desired)
}

fn search_searxng(
    config: &WebConfig,
    base: &str,
    query: &str,
    desired: usize,
) -> Result<Vec<SearchHit>> {
    let base = validate_http_url(base)?;
    let base = base.trim_end_matches('/');
    let endpoint = if base.ends_with("/search") {
        base.to_string()
    } else {
        format!("{base}/search")
    };
    let agent = agent(config);
    let response = match agent
        .get(&endpoint)
        .query("q", query)
        .query("format", "json")
        .set("User-Agent", USER_AGENT)
        .set("Accept", "application/json")
        .call()
    {
        Ok(response) => response,
        Err(ureq::Error::Status(code, _)) => {
            bail!("SearXNG search failed with HTTP {code} for {endpoint}")
        }
        Err(ureq::Error::Transport(error)) => {
            bail!("SearXNG search failed for {endpoint}: {error}")
        }
    };
    let bytes = read_limited(response, MAX_RESPONSE_BYTES, "search response")?;
    let value: serde_json::Value =
        serde_json::from_slice(&bytes).context("SearXNG did not return valid JSON")?;
    let results = value
        .get("results")
        .and_then(serde_json::Value::as_array)
        .context("SearXNG response is missing a results array")?;
    collect_hits(results, desired)
}

fn collect_hits(results: &[serde_json::Value], desired: usize) -> Result<Vec<SearchHit>> {
    let mut seen = HashSet::new();
    let mut hits = Vec::new();
    for item in results {
        let url = item
            .get("url")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if url.is_empty() || !seen.insert(url.to_string()) {
            continue;
        }
        let title = item
            .get("title")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let snippet = item
            .get("content")
            .or_else(|| item.get("snippet"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        hits.push(SearchHit {
            title: clean_inline(title, MAX_TITLE_CHARS),
            url: truncate_chars(url, MAX_URL_CHARS),
            snippet: clean_inline(snippet, MAX_SNIPPET_CHARS),
        });
        if hits.len() >= desired {
            break;
        }
    }
    Ok(hits)
}

fn mcp_post(
    agent: &ureq::Agent,
    url: &str,
    payload: &serde_json::Value,
    headers: &[(&str, &str)],
    what: &str,
) -> Result<(Option<String>, String)> {
    let body = serde_json::to_string(payload)?;
    let mut request = agent
        .post(url)
        .set("Content-Type", "application/json")
        .set("Accept", "application/json, text/event-stream")
        .set("User-Agent", USER_AGENT);
    for (name, value) in headers {
        request = request.set(name, value);
    }
    let response = match request.send_string(&body) {
        Ok(response) => response,
        Err(ureq::Error::Status(code, response)) => {
            let detail = read_limited(response, 16 * 1024, what)
                .ok()
                .map(|bytes| String::from_utf8_lossy(&bytes).trim().to_string())
                .filter(|text| !text.is_empty())
                .map(|text| {
                    serde_json::from_str::<serde_json::Value>(&text)
                        .ok()
                        .and_then(|value| {
                            value
                                .pointer("/error/message")
                                .or_else(|| value.get("error"))
                                .or_else(|| value.pointer("/result/content/0/text"))
                                .and_then(serde_json::Value::as_str)
                                .map(str::to_string)
                        })
                        .unwrap_or(text)
                });
            if let Some(detail) = detail {
                bail!(
                    "{what} failed with HTTP {code}: {}",
                    truncate_chars(&clean_inline(&detail, 500), 500)
                );
            }
            bail!("{what} failed with HTTP {code} for {url}")
        }
        Err(ureq::Error::Transport(error)) => bail!("{what} failed for {url}: {error}"),
    };
    let session = response.header("mcp-session-id").map(str::to_string);
    let bytes = read_limited(response, MCP_MAX_RESPONSE_BYTES, what)?;
    Ok((session, String::from_utf8_lossy(&bytes).into_owned()))
}

fn decode_jsonrpc(body: &str, what: &str) -> Result<serde_json::Value> {
    fn from_message(value: &serde_json::Value) -> Option<Result<serde_json::Value, String>> {
        let object = value.as_object()?;
        if !object.contains_key("id") || object.contains_key("method") {
            return None;
        }
        if let Some(error) = object.get("error") {
            let message = error
                .get("message")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("MCP request failed");
            return Some(Err(message.to_string()));
        }
        Some(
            object
                .get("result")
                .cloned()
                .ok_or_else(|| "MCP response has no result".to_string()),
        )
    }
    let handle = |value: &serde_json::Value| -> Option<Result<serde_json::Value>> {
        from_message(value)
            .map(|result| result.map_err(|error| anyhow::anyhow!("{what} failed: {error}")))
    };
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(body)
        && let Some(result) = handle(&value)
    {
        return result;
    }
    for line in body.lines() {
        let line = line.trim();
        let payload = line.strip_prefix("data:").map(str::trim).unwrap_or(line);
        if !payload.starts_with('{') {
            continue;
        }
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(payload)
            && let Some(result) = handle(&value)
        {
            return result;
        }
    }
    bail!("{what} returned an invalid MCP response")
}

fn first_text(result: &serde_json::Value) -> Option<&str> {
    result
        .get("content")
        .and_then(serde_json::Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find_map(|item| item.get("text").and_then(serde_json::Value::as_str))
        })
}

fn tinyfish_tool_error(result: &serde_json::Value) -> Option<String> {
    if result.get("isError").and_then(serde_json::Value::as_bool) != Some(true) {
        return None;
    }
    if let Some(error) = result
        .pointer("/structuredContent/error")
        .and_then(serde_json::Value::as_str)
        && !error.trim().is_empty()
    {
        return Some(error.trim().to_string());
    }
    let text = first_text(result)?;
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(text)
        && let Some(error) = value.get("error").and_then(serde_json::Value::as_str)
        && !error.trim().is_empty()
    {
        return Some(error.trim().to_string());
    }
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn search_tinyfish(
    config: &WebConfig,
    endpoint: &str,
    api_key: Option<&str>,
    query: &str,
    desired: usize,
) -> Result<Vec<SearchHit>> {
    let agent = agent(config);
    let mut session: Option<String> = None;
    let mut call_headers: Vec<(&str, &str)> = Vec::new();
    if let Some(key) = api_key {
        call_headers.push(("X-API-Key", key));
        let initialize = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "dot-code", "version": env!("CARGO_PKG_VERSION")}
            }
        });
        let init_headers = [("X-API-Key", key)];
        let (mcp_session, body) = mcp_post(
            &agent,
            endpoint,
            &initialize,
            &init_headers,
            "TinyFish initialize",
        )?;
        decode_jsonrpc(&body, "TinyFish initialize")?;
        let mcp_session = mcp_session
            .context("TinyFish MCP initialize did not return an Mcp-Session-Id header")?;
        let notification = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        });
        let notify_headers = [("X-API-Key", key), ("Mcp-Session-Id", mcp_session.as_str())];
        mcp_post(
            &agent,
            endpoint,
            &notification,
            &notify_headers,
            "TinyFish initialize",
        )?;
        session = Some(mcp_session);
    } else {
        call_headers.push(("X-TinyFish-Access-Mode", "keyless"));
    }
    if let Some(session) = &session {
        call_headers.push(("Mcp-Session-Id", session.as_str()));
    }
    let call = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {"name": "search", "arguments": {"query": query}}
    });
    let (_, body) = mcp_post(&agent, endpoint, &call, &call_headers, "TinyFish search")?;
    let result = decode_jsonrpc(&body, "TinyFish search")?;
    if let Some(error) = tinyfish_tool_error(&result) {
        bail!("TinyFish search failed: {error}");
    }
    let text = first_text(&result).context("TinyFish search returned no text content")?;
    let payload: serde_json::Value =
        serde_json::from_str(text).context("TinyFish search returned invalid JSON")?;
    let results = payload
        .get("results")
        .and_then(serde_json::Value::as_array)
        .context("TinyFish search response is missing results")?;
    collect_hits(results, desired)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ContentKind {
    Html,
    Text,
    Markdown,
    Json,
}

fn sniff_content_kind(bytes: &[u8]) -> ContentKind {
    let sample = String::from_utf8_lossy(&bytes[..bytes.len().min(2048)]).to_ascii_lowercase();
    let trimmed = sample.trim_start();
    if trimmed.starts_with("<!doctype html")
        || trimmed.starts_with("<html")
        || trimmed.contains("<head")
        || trimmed.contains("<body")
    {
        ContentKind::Html
    } else {
        ContentKind::Text
    }
}

fn classify_content_type(mime: &str, bytes: &[u8]) -> Result<ContentKind> {
    let mime = mime.trim().to_ascii_lowercase();
    if mime.is_empty() {
        return Ok(sniff_content_kind(bytes));
    }
    match mime.as_str() {
        "text/html" | "application/xhtml+xml" => Ok(ContentKind::Html),
        "text/plain" => Ok(ContentKind::Text),
        "text/markdown" | "text/x-markdown" => Ok(ContentKind::Markdown),
        "application/json" | "text/json" => Ok(ContentKind::Json),
        other if other.ends_with("+json") => Ok(ContentKind::Json),
        other if other.starts_with("text/") => Ok(ContentKind::Text),
        other => bail!(
            "Unsupported content type {other}; web_fetch supports HTML, plain text, Markdown and JSON"
        ),
    }
}

fn url_hash(url: &str) -> String {
    let digest = Sha256::digest(url.as_bytes());
    let mut out = String::with_capacity(32);
    for byte in &digest[..16] {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn page_from_text(config: &WebConfig, meta: CacheMeta, path: &Path, text: &str) -> FetchedPage {
    let chars = text.chars().count();
    let limit = config.max_preview_chars();
    let preview: String = text.chars().take(limit).collect();
    FetchedPage {
        url: meta.url,
        final_url: meta.final_url,
        title: meta.title,
        path: path.display().to_string(),
        chars,
        preview,
        truncated: chars > limit,
    }
}

fn load_cache(config: &WebConfig, dir: &Path, url: &str) -> Option<FetchedPage> {
    let hash = url_hash(url);
    let text_path = dir.join(format!("{hash}.md"));
    let meta_path = dir.join(format!("{hash}.json"));
    let meta_text = std::fs::read_to_string(meta_path).ok()?;
    let meta: CacheMeta = serde_json::from_str(&meta_text).ok()?;
    if meta.url != url {
        return None;
    }
    let age = now_ms().saturating_sub(meta.fetched_at_ms);
    if age > CACHE_TTL_MS {
        return None;
    }
    let text = std::fs::read_to_string(&text_path).ok()?;
    Some(page_from_text(config, meta, &text_path, &text))
}

fn truncate_preview(config: &WebConfig, path: &Path, meta: &CacheMeta, text: &str) -> FetchedPage {
    page_from_text(
        config,
        CacheMeta {
            url: meta.url.clone(),
            final_url: meta.final_url.clone(),
            title: meta.title.clone(),
            fetched_at_ms: meta.fetched_at_ms,
            chars: meta.chars,
        },
        path,
        text,
    )
}

/// Fetch a URL, extract readable text, and save it under the session web cache.
pub fn fetch(config: &WebConfig, url: &str, refresh: bool) -> Result<FetchedPage> {
    fetch_to(config, url, refresh, &cache_dir())
}

/// Fetch variant with an explicit cache directory (used by tests and the CLI).
pub fn fetch_to(config: &WebConfig, url: &str, refresh: bool, dir: &Path) -> Result<FetchedPage> {
    let url = validate_http_url(url)?;
    if !refresh && let Some(page) = load_cache(config, dir, &url) {
        return Ok(page);
    }
    let agent = agent(config);
    let response = http_get(&agent, &url, ACCEPT_HEADER, "Fetch")?;
    let final_url = validate_http_url(response.get_url())?;
    let mime = response
        .header("content-type")
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let bytes = read_limited(response, MAX_RESPONSE_BYTES, "Page")?;
    let kind = classify_content_type(&mime, &bytes)?;
    let raw = String::from_utf8_lossy(&bytes).into_owned();
    let (title, text) = match kind {
        ContentKind::Html => extract_html(&raw, &final_url),
        ContentKind::Text => (title_from_text(&raw, false), normalize_text(&raw)),
        ContentKind::Markdown => (title_from_text(&raw, true), normalize_text(&raw)),
        ContentKind::Json => (String::new(), normalize_text(&raw)),
    };
    ensure!(
        !text.is_empty(),
        "No readable text extracted from {final_url}"
    );

    std::fs::create_dir_all(dir)
        .with_context(|| format!("Creating web cache directory {}", dir.display()))?;
    let hash = url_hash(&url);
    let text_path = dir.join(format!("{hash}.md"));
    let meta_path = dir.join(format!("{hash}.json"));
    let meta = CacheMeta {
        url: url.clone(),
        final_url: final_url.clone(),
        title: title.clone(),
        fetched_at_ms: now_ms(),
        chars: text.chars().count(),
    };
    std::fs::write(&text_path, text.as_bytes())
        .with_context(|| format!("Saving fetched page to {}", text_path.display()))?;
    let meta_json = serde_json::to_vec_pretty(&meta)?;
    std::fs::write(&meta_path, meta_json)
        .with_context(|| format!("Saving fetch metadata to {}", meta_path.display()))?;
    Ok(truncate_preview(config, &text_path, &meta, &text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread::{self, JoinHandle};

    struct Reply {
        status: u16,
        content_type: &'static str,
        headers: Vec<(&'static str, String)>,
        body: Vec<u8>,
    }

    impl Reply {
        fn new(status: u16, content_type: &'static str, body: impl Into<Vec<u8>>) -> Self {
            Self {
                status,
                content_type,
                headers: Vec::new(),
                body: body.into(),
            }
        }

        fn header(mut self, name: &'static str, value: impl Into<String>) -> Self {
            self.headers.push((name, value.into()));
            self
        }
    }

    struct TestServer {
        addr: SocketAddr,
        hits: Arc<Mutex<Vec<String>>>,
        raw: Arc<Mutex<Vec<String>>>,
        stop: Arc<AtomicBool>,
        handle: Option<JoinHandle<()>>,
    }

    impl TestServer {
        fn start(responder: impl Fn(&str) -> Reply + Send + 'static) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
            listener
                .set_nonblocking(true)
                .expect("nonblocking listener");
            let addr = listener.local_addr().expect("server addr");
            let hits = Arc::new(Mutex::new(Vec::new()));
            let raw = Arc::new(Mutex::new(Vec::new()));
            let stop = Arc::new(AtomicBool::new(false));
            let thread_hits = hits.clone();
            let thread_raw = raw.clone();
            let thread_stop = stop.clone();
            let handle = thread::spawn(move || {
                while !thread_stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let hits = thread_hits.clone();
                            let raw = thread_raw.clone();
                            let _ = handle_connection(stream, &responder, &hits, &raw);
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => break,
                    }
                }
            });
            Self {
                addr,
                hits,
                raw,
                stop,
                handle: Some(handle),
            }
        }

        fn url(&self) -> String {
            format!("http://{}", self.addr)
        }

        fn hits(&self) -> Vec<String> {
            self.hits.lock().unwrap().clone()
        }

        fn raw(&self) -> Vec<String> {
            self.raw.lock().unwrap().clone()
        }
    }

    impl Drop for TestServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    fn handle_connection(
        mut stream: TcpStream,
        responder: &impl Fn(&str) -> Reply,
        hits: &Arc<Mutex<Vec<String>>>,
        raw: &Arc<Mutex<Vec<String>>>,
    ) -> std::io::Result<()> {
        use std::io::{Read as _, Write as _};
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        let mut request = Vec::new();
        let mut buf = [0u8; 1024];
        let mut header_end = None;
        while header_end.is_none() && request.len() <= 64 * 1024 {
            let n = stream.read(&mut buf)?;
            if n == 0 {
                break;
            }
            request.extend_from_slice(&buf[..n]);
            header_end = request
                .windows(4)
                .position(|window| window == b"\r\n\r\n")
                .map(|index| index + 4);
        }
        if let Some(header_end) = header_end {
            let headers = String::from_utf8_lossy(&request[..header_end]);
            let content_length = headers
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);
            let expected = header_end + content_length;
            while request.len() < expected {
                let n = stream.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&buf[..n]);
            }
        }
        let text = String::from_utf8_lossy(&request).into_owned();
        let target = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .unwrap_or("/")
            .to_string();
        hits.lock().unwrap().push(target.clone());
        raw.lock().unwrap().push(text);
        let reply = responder(&target);
        let reason = match reply.status {
            200 => "OK",
            302 => "Found",
            404 => "Not Found",
            500 => "Internal Server Error",
            _ => "Response",
        };
        let mut head = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
            reply.status,
            reason,
            reply.content_type,
            reply.body.len()
        );
        for (name, value) in &reply.headers {
            let _ = write!(head, "{name}: {value}\r\n");
        }
        head.push_str("\r\n");
        stream.write_all(head.as_bytes())?;
        stream.write_all(&reply.body)?;
        stream.flush()?;
        Ok(())
    }

    fn searx_config(server: &TestServer) -> WebConfig {
        WebConfig {
            searxng_url: Some(server.url()),
            timeout_s: Some(5),
            max_results: Some(5),
            max_preview_chars: Some(4000),
        }
    }

    #[test]
    fn search_uses_tinyfish_keyless_when_searxng_is_not_configured() {
        let inner = serde_json::json!({
            "query": "tiny",
            "results": [
                {"position": 1, "title": " Tiny Hit ", "url": "https://tiny.test/1", "snippet": "free snippet"},
                {"position": 2, "title": "Duplicate", "url": "https://tiny.test/1", "snippet": "dup"},
                {"position": 3, "title": "Second", "url": "https://tiny.test/2", "snippet": "second"}
            ]
        })
        .to_string();
        let body = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "content": [{"type": "text", "text": inner}]
            }
        })
        .to_string();
        let server = TestServer::start(move |path| {
            assert_eq!(path, "/mcp");
            Reply::new(200, "application/json", body.clone())
        });
        let config = WebConfig {
            timeout_s: Some(5),
            ..WebConfig::default()
        };
        let hits =
            search_tinyfish(&config, &format!("{}/mcp", server.url()), None, "tiny", 2).unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].title, "Tiny Hit");
        assert_eq!(hits[0].url, "https://tiny.test/1");
        assert_eq!(hits[0].snippet, "free snippet");
        assert_eq!(hits[1].url, "https://tiny.test/2");
        let raw = server.raw();
        assert_eq!(raw.len(), 1);
        let lower = raw[0].to_ascii_lowercase();
        assert!(
            lower.contains("x-tinyfish-access-mode: keyless"),
            "{}",
            raw[0]
        );
        assert!(raw[0].contains("\"name\":\"search\""), "{}", raw[0]);
    }

    #[test]
    fn search_tinyfish_surfaces_keyless_quota_errors_and_sse_responses() {
        let error_body = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "isError": true,
                "content": [{"type": "text", "text": "quota used up"}],
                "structuredContent": {"error": "Free TinyFish search quota exhausted"}
            }
        })
        .to_string();
        let server =
            TestServer::start(move |_| Reply::new(200, "application/json", error_body.clone()));
        let config = WebConfig {
            timeout_s: Some(5),
            ..WebConfig::default()
        };
        let error = search_tinyfish(&config, &format!("{}/mcp", server.url()), None, "tiny", 2)
            .unwrap_err();
        assert!(
            format!("{error:#}").contains("Free TinyFish search quota exhausted"),
            "{error:#}"
        );

        let inner = serde_json::json!({
            "results": [{"title": "SSE Hit", "url": "https://sse.test/1", "snippet": "event data"}]
        })
        .to_string();
        let message = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {"content": [{"type": "text", "text": inner}]}
        })
        .to_string();
        let sse_body = format!("event: message\ndata: {message}\n\n");
        let sse_server =
            TestServer::start(move |_| Reply::new(200, "text/event-stream", sse_body.clone()));
        let hits = search_tinyfish(
            &config,
            &format!("{}/mcp", sse_server.url()),
            None,
            "tiny",
            5,
        )
        .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "SSE Hit");
    }

    #[test]
    fn search_parses_limits_dedups_and_truncates() {
        let body = serde_json::json!({
            "results": [
                {"title": " One ", "url": "https://a.test/1", "content": "first result"},
                {"title": "Duplicate", "url": "https://a.test/1", "content": "ignored"},
                {"title": "Two", "url": "https://a.test/2", "content": "x".repeat(500)},
                {"title": "Three", "url": "https://a.test/3", "content": "third"}
            ]
        })
        .to_string();
        let server = TestServer::start(move |_| Reply::new(200, "application/json", body.clone()));
        let config = searx_config(&server);
        let hits = search(&config, "rust lang", Some(2)).unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].title, "One");
        assert_eq!(hits[0].url, "https://a.test/1");
        assert_eq!(hits[0].snippet, "first result");
        assert_eq!(hits[1].url, "https://a.test/2");
        assert!(hits[1].snippet.chars().count() <= MAX_SNIPPET_CHARS + 1);
        assert!(hits[1].snippet.ends_with('…'));
        let requests = server.hits();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].starts_with("/search?"), "{}", requests[0]);
        assert!(requests[0].contains("format=json"), "{}", requests[0]);
        assert!(requests[0].contains("q=rust"), "{}", requests[0]);
    }

    #[test]
    fn fetch_html_extracts_article_saves_preview_and_caches() {
        let html = r#"<!doctype html>
            <html><head><title>Rust Guide &amp; Notes</title>
            <style>.hidden{display:none}</style>
            <script>bad_script()</script></head>
            <body>
            <nav>Nav junk menu</nav>
            <main><article>
            <h1>Rust Guide</h1>
            <p>Hello from article. This paragraph is intentionally long enough for the
            readability extractor to keep the article body instead of falling back to the
            site chrome. It also mentions several words so the text density is clearly higher
            than the navigation and footer.</p>
            <p>A second paragraph continues with details about fetching pages, extracting
            readable text, bounding response sizes and storing the result for later reads.</p>
            <ul><li>First item</li><li>Second item</li></ul>
            </article></main>
            <footer>Footer junk content</footer>
            </body></html>"#;
        let body = html.as_bytes().to_vec();
        let server =
            TestServer::start(move |_| Reply::new(200, "text/html; charset=utf-8", body.clone()));
        let dir = tempfile::tempdir().unwrap();
        let config = WebConfig {
            max_preview_chars: Some(40),
            ..searx_config(&server)
        };
        let page = fetch_to(&config, &server.url(), false, dir.path()).unwrap();
        assert_eq!(page.title, "Rust Guide & Notes");
        assert_eq!(page.url, server.url());
        assert!(
            page.final_url == server.url() || page.final_url == format!("{}/", server.url()),
            "{}",
            page.final_url
        );
        assert!(page.preview.chars().count() <= 40);
        assert!(page.truncated);
        assert!(page.chars > 40);
        let saved = std::fs::read_to_string(&page.path).unwrap();
        assert!(saved.contains("Hello from article"), "{saved}");
        assert!(saved.contains("First item"), "{saved}");
        assert!(!saved.contains("bad_script"), "{saved}");
        assert!(!saved.contains("Nav junk"), "{saved}");
        assert!(!saved.contains("Footer junk"), "{saved}");
        assert_eq!(server.hits().len(), 1);

        let cached = fetch_to(&config, &server.url(), false, dir.path()).unwrap();
        assert_eq!(cached.path, page.path);
        assert_eq!(cached.chars, page.chars);
        assert_eq!(server.hits().len(), 1);

        let refreshed = fetch_to(&config, &server.url(), true, dir.path()).unwrap();
        assert_eq!(refreshed.path, page.path);
        assert_eq!(server.hits().len(), 2);
    }

    #[test]
    fn fetch_supports_text_markdown_and_json() {
        let server = TestServer::start(|path| match path {
            "/text" => Reply::new(200, "text/plain; charset=utf-8", "hello\r\nworld\r\n"),
            "/markdown" => Reply::new(200, "text/markdown", "# Markdown Title\n\nBody text\n"),
            "/json" => Reply::new(200, "application/json", r#"{"ok":true}"#),
            "/sniff" => Reply::new(
                200,
                "application/octet-stream",
                "<html><title>Sniffed</title><body>Hello</body></html>",
            ),
            _ => Reply::new(404, "text/plain", "missing"),
        });
        let dir = tempfile::tempdir().unwrap();
        let config = WebConfig {
            max_preview_chars: None,
            ..WebConfig::default()
        };
        let text = fetch_to(
            &config,
            &format!("{}/text", server.url()),
            false,
            dir.path(),
        )
        .unwrap();
        assert_eq!(text.title, "hello");
        let saved = std::fs::read_to_string(&text.path).unwrap();
        assert_eq!(saved, "hello\nworld");

        let markdown = fetch_to(
            &config,
            &format!("{}/markdown", server.url()),
            false,
            dir.path(),
        )
        .unwrap();
        assert_eq!(markdown.title, "Markdown Title");
        let saved = std::fs::read_to_string(&markdown.path).unwrap();
        assert!(saved.contains("Body text"));
        assert!(!markdown.truncated);

        let json = fetch_to(
            &config,
            &format!("{}/json", server.url()),
            false,
            dir.path(),
        )
        .unwrap();
        assert_eq!(json.title, "");
        assert_eq!(
            std::fs::read_to_string(&json.path).unwrap(),
            r#"{"ok":true}"#
        );

        let unsupported = fetch_to(
            &config,
            &format!("{}/sniff", server.url()),
            false,
            dir.path(),
        )
        .unwrap_err();
        assert!(
            format!("{unsupported:#}").contains("Unsupported content type"),
            "{unsupported:#}"
        );
    }

    #[test]
    fn fetch_rejects_bad_schemes_binary_and_oversized_pages() {
        let dir = tempfile::tempdir().unwrap();
        let config = WebConfig::default();
        let error = fetch_to(&config, "file:///etc/passwd", false, dir.path()).unwrap_err();
        assert!(format!("{error:#}").contains("http://"), "{error:#}");

        let big = vec![b'x'; MAX_RESPONSE_BYTES + 1];
        let server = TestServer::start(move |path| match path {
            "/image" => Reply::new(200, "image/png", b"png".to_vec()),
            "/big" => Reply::new(200, "text/plain", big.clone()),
            "/empty" => Reply::new(200, "text/plain", ""),
            _ => Reply::new(404, "text/plain", "missing"),
        });
        let error = fetch_to(
            &config,
            &format!("{}/image", server.url()),
            false,
            dir.path(),
        )
        .unwrap_err();
        assert!(
            format!("{error:#}").contains("Unsupported content type"),
            "{error:#}"
        );

        let error =
            fetch_to(&config, &format!("{}/big", server.url()), false, dir.path()).unwrap_err();
        assert!(format!("{error:#}").contains("response limit"), "{error:#}");

        let error = fetch_to(
            &config,
            &format!("{}/empty", server.url()),
            false,
            dir.path(),
        )
        .unwrap_err();
        assert!(
            format!("{error:#}").contains("No readable text"),
            "{error:#}"
        );

        let error = fetch_to(
            &config,
            &format!("{}/missing", server.url()),
            false,
            dir.path(),
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("HTTP 404"), "{error:#}");
    }

    #[test]
    fn fetch_follows_redirects_and_records_final_url() {
        let server = TestServer::start(|path| match path {
            "/old" => Reply::new(302, "text/plain", "").header("Location", "/new"),
            "/new" => Reply::new(200, "text/plain", "redirected body"),
            _ => Reply::new(404, "text/plain", "missing"),
        });
        let dir = tempfile::tempdir().unwrap();
        let config = WebConfig::default();
        let page = fetch_to(&config, &format!("{}/old", server.url()), false, dir.path()).unwrap();
        assert_eq!(page.final_url, format!("{}/new", server.url()));
        assert_eq!(page.url, format!("{}/old", server.url()));
        assert_eq!(
            std::fs::read_to_string(&page.path).unwrap(),
            "redirected body"
        );
    }
}

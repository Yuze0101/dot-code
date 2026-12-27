//! Immutable, file-per-event workspace event field.
//!
//! Events are written once (temp file + atomic rename) into hourly buckets and
//! never modified. There is no cross-process append lock and no shared log file.
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub const EVENT_TTL_MS: u64 = 7 * 24 * 60 * 60 * 1000;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {
    pub id: String,
    pub ts_ms: u64,
    #[serde(rename = "from")]
    pub from: String,
    #[serde(default)]
    pub from_name: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    #[serde(default)]
    pub data: Value,
}

#[derive(Clone, Debug, Default)]
pub struct EventQuery {
    /// Return only events with `id > since`.
    pub since: Option<String>,
    /// Maximum number of events (0 means all when `since` is set, else 100).
    pub limit: usize,
    pub kind: Option<String>,
    pub from: Option<String>,
}

pub fn events_dir(root: &Path) -> PathBuf {
    root.join("events")
}

pub fn bucket_name(ts_ms: u64) -> String {
    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ts_ms as i64)
        .unwrap_or_else(chrono::Utc::now)
        .format("%Y%m%d-%H")
        .to_string()
}

fn is_bucket_name(name: &str) -> bool {
    name.len() == 11
        && name.as_bytes()[8] == b'-'
        && name
            .bytes()
            .enumerate()
            .all(|(index, byte)| index == 8 || byte.is_ascii_digit())
}

fn bucket_dirs(root: &Path) -> Vec<(String, PathBuf)> {
    let mut dirs = Vec::new();
    let Ok(entries) = fs::read_dir(events_dir(root)) else {
        return dirs;
    };
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(ToString::to_string) else {
            continue;
        };
        if is_bucket_name(&name) && entry.path().is_dir() {
            dirs.push((name, entry.path()));
        }
    }
    dirs.sort_by(|a, b| a.0.cmp(&b.0));
    dirs
}

fn event_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return files;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "json") {
            files.push(path);
        }
    }
    files.sort();
    files
}

fn read_event_file(path: &Path) -> Option<Event> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn atomic_write_unique(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!(
        "{}.tmp-{}",
        path.extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("json"),
        Uuid::new_v4().simple()
    ));
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all().ok();
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Append an immutable event to the workspace event field.
pub fn now_ns() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0)
}

pub fn write_event(
    root: &Path,
    from: &str,
    from_name: &str,
    kind: &str,
    to: Option<&str>,
    data: Value,
) -> Result<Event> {
    write_event_with_ns(root, from, from_name, kind, to, data, now_ns())
}

pub fn write_event_with_ts(
    root: &Path,
    from: &str,
    from_name: &str,
    kind: &str,
    to: Option<&str>,
    data: Value,
    ts_ms: u64,
) -> Result<Event> {
    write_event_with_ns(
        root,
        from,
        from_name,
        kind,
        to,
        data,
        ts_ms.saturating_mul(1_000_000),
    )
}

pub fn write_event_with_ns(
    root: &Path,
    from: &str,
    from_name: &str,
    kind: &str,
    to: Option<&str>,
    data: Value,
    ts_ns: u64,
) -> Result<Event> {
    let ts_ms = ts_ns / 1_000_000;
    // Nanosecond prefix keeps lexicographic ID order monotonic for events
    // written within the same millisecond.
    let id = format!("{:020}-{}", ts_ns, Uuid::new_v4().simple());
    let event = Event {
        id: id.clone(),
        ts_ms,
        from: from.to_string(),
        from_name: from_name.to_string(),
        kind: kind.to_string(),
        to: to.map(ToString::to_string),
        data,
    };
    let dir = events_dir(root).join(bucket_name(ts_ms));
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{id}.json"));
    let bytes = serde_json::to_vec(&event)?;
    atomic_write_unique(&path, &bytes)?;
    Ok(event)
}

fn matches_filter(event: &Event, query: &EventQuery) -> bool {
    if let Some(since) = query.since.as_deref()
        && event.id.as_str() <= since
    {
        return false;
    }
    if let Some(kind) = query.kind.as_deref()
        && event.kind != kind
    {
        return false;
    }
    if let Some(from) = query.from.as_deref()
        && event.from != from
    {
        return false;
    }
    true
}

/// Read events ordered oldest to newest.
///
/// With `since`, only events strictly newer than the cursor are considered and
/// bucket scanning starts at the cursor's hour bucket. Without `since`, the
/// most recent `limit` events are returned.
pub fn query_events(root: &Path, query: &EventQuery) -> Vec<Event> {
    let dirs = bucket_dirs(root);
    let mut events = Vec::new();
    let limit = if query.limit == 0 {
        usize::MAX
    } else {
        query.limit
    };
    if query.since.is_some() {
        let since_bucket = query
            .since
            .as_deref()
            .and_then(|id| id.get(..20))
            .and_then(|prefix| prefix.parse::<u64>().ok())
            .map(|ns| bucket_name(ns / 1_000_000));
        for (name, dir) in dirs {
            if let Some(since_bucket) = &since_bucket
                && &name < since_bucket
            {
                continue;
            }
            for path in event_files(&dir) {
                // Event file names are `{id}.json`, so the filename stem sorts
                // and compares exactly like the event id. Skip files at or
                // before the cursor without reading/parsing them.
                if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str())
                    && let Some(since) = query.since.as_deref()
                    && stem <= since
                {
                    continue;
                }
                let Some(event) = read_event_file(&path) else {
                    continue;
                };
                if !matches_filter(&event, query) {
                    continue;
                }
                events.push(event);
                if events.len() >= limit {
                    return events;
                }
            }
        }
        return events;
    }
    'outer: for (_, dir) in dirs.into_iter().rev() {
        for path in event_files(&dir).into_iter().rev() {
            let Some(event) = read_event_file(&path) else {
                continue;
            };
            if !matches_filter(&event, query) {
                continue;
            }
            events.push(event);
            if events.len() >= limit {
                break 'outer;
            }
        }
    }
    events.reverse();
    events
}

/// Latest event ID currently in the field (or `None` when empty).
pub fn latest_event_id(root: &Path) -> Option<String> {
    let dirs = bucket_dirs(root);
    for (_, dir) in dirs.into_iter().rev() {
        for path in event_files(&dir).into_iter().rev() {
            if let Some(event) = read_event_file(&path) {
                return Some(event.id);
            }
            if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) {
                return Some(stem.to_string());
            }
        }
    }
    None
}

/// Remove hour buckets older than the retention window.
pub fn cleanup_events(root: &Path, now_ms: u64) -> usize {
    let cutoff = bucket_name(now_ms.saturating_sub(EVENT_TTL_MS));
    let mut removed = 0;
    for (name, dir) in bucket_dirs(root) {
        if name < cutoff && fs::remove_dir_all(&dir).is_ok() {
            removed += 1;
        }
    }
    removed
}

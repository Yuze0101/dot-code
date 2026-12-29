//! Harness metrics aggregation and session usage restoration.
use crate::core::metrics::{StatsSummary, TurnMetrics, aggregate, read_session_metrics};
use crate::host::{Home, Session};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct SessionStatsScope {
    pub id: String,
    pub title: String,
    pub is_current: bool,
    pub summary: StatsSummary,
}

/// Gather per-session metric scopes (current session first) and the aggregate
/// across every session that has recorded metrics.
pub fn collect_scopes(
    home: &Home,
    current_id: &str,
    current_title: &str,
    current_dir: &Path,
) -> (StatsSummary, Vec<SessionStatsScope>) {
    let mut sessions: Vec<(String, String, std::path::PathBuf)> = Vec::new();
    let mut seen_current = false;
    for meta in Session::list(home).unwrap_or_default() {
        let dir = if meta.id == current_id {
            seen_current = true;
            current_dir.to_path_buf()
        } else {
            home.session_dir(&meta.id)
        };
        sessions.push((meta.id, meta.title, dir));
    }
    if !seen_current {
        sessions.insert(
            0,
            (
                current_id.to_string(),
                current_title.to_string(),
                current_dir.to_path_buf(),
            ),
        );
    }
    let mut all_records = Vec::new();
    let mut scopes: Vec<SessionStatsScope> = Vec::new();
    for (id, title, dir) in sessions {
        let records = read_session_metrics(&dir);
        if records.is_empty() {
            continue;
        }
        all_records.extend(records.iter().cloned());
        scopes.push(SessionStatsScope {
            is_current: id == current_id,
            summary: aggregate(&records),
            id,
            title,
        });
    }
    scopes.sort_by(|a, b| b.is_current.cmp(&a.is_current));
    (aggregate(&all_records), scopes)
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct SessionUsage {
    pub context_tokens: u64,
    pub context_window: Option<u64>,
    pub output_tokens: u64,
    pub input_tokens: u64,
    pub cached_tokens: u64,
    pub cost_usd: Option<f64>,
}

/// Restore the meter values shown for a resumed session from its metrics log.
pub fn restore_session_usage(
    session_dir: &Path,
    model_window: Option<u64>,
    override_window: Option<u64>,
) -> SessionUsage {
    let records = read_session_metrics(session_dir);
    usage_from_records(&records, model_window, override_window)
}

/// Derive the restored meter values from metric records (shared by the local
/// reader and the server-backed `stats/read` path).
pub fn usage_from_records(
    records: &[TurnMetrics],
    model_window: Option<u64>,
    override_window: Option<u64>,
) -> SessionUsage {
    let mut usage = SessionUsage::default();
    if let Some(last) = records.last() {
        usage.context_tokens = last.context_tokens;
        usage.context_window = last.context_window;
        usage.output_tokens = last.usage.output_tokens;
        usage.input_tokens = last.usage.input_tokens;
        usage.cached_tokens = last.usage.cached_tokens;
        usage.cost_usd = last.cost_usd;
    }
    if usage.input_tokens == 0
        && let Some(record) = records
            .iter()
            .rev()
            .find(|record| record.usage.input_tokens > 0)
    {
        usage.output_tokens = record.usage.output_tokens;
        usage.input_tokens = record.usage.input_tokens;
        usage.cached_tokens = record.usage.cached_tokens;
        usage.cost_usd = record.cost_usd;
    }
    if usage.context_window.is_none() {
        usage.context_window = model_window;
    }
    if let Some(window) = override_window {
        usage.context_window = Some(window);
    }
    usage
}

#[derive(Clone, Debug, Default)]
pub struct StatsQuery {
    pub session: Option<String>,
    pub cwd: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct StatsResult {
    pub summary: StatsSummary,
    pub records: Vec<TurnMetrics>,
}

/// Collect metrics records and their aggregate for CLI/ACP-style queries.
pub fn query(home: &Home, query: &StatsQuery) -> Result<StatsResult, String> {
    let records = if let Some(session) = &query.session {
        let full = crate::app::session::resolve_id(home, session)?;
        read_session_metrics(&home.session_dir(&full))
    } else {
        let filter = query
            .cwd
            .as_ref()
            .map(|cwd| std::fs::canonicalize(cwd).unwrap_or_else(|_| cwd.clone()));
        let mut records = Vec::new();
        for meta in crate::app::session::try_list(home)? {
            if let Some(filter) = &filter {
                let cwd =
                    std::fs::canonicalize(&meta.cwd).unwrap_or_else(|_| PathBuf::from(&meta.cwd));
                if &cwd != filter {
                    continue;
                }
            }
            records.extend(read_session_metrics(&home.session_dir(&meta.id)));
        }
        records
    };
    let summary = aggregate(&records);
    Ok(StatsResult { summary, records })
}

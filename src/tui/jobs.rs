//! TUI formatting for managed jobs: glyphs, labels, `/jobs` overlay rows.
use crate::app::jobs::{JobOverlayEntry, JobSection, overlay_entries};
use crate::core::code_mode::jobs::JobView;
use crate::model::OverlayItem;
use crate::present::truncate_inline;
use std::path::Path;

pub(crate) const TAIL_LINES: usize = 40;

/// Human-readable state label shared by overlay badges, strip rows and notices.
pub fn job_status_text(job: &JobView) -> String {
    match job.state {
        "running" => "running".to_string(),
        "exited" => match job.exit_code {
            Some(code) => format!("exited({code})"),
            None => "exited".to_string(),
        },
        "timed_out" => match job.exit_code {
            Some(code) => format!("timed_out({code})"),
            None => "timed_out".to_string(),
        },
        "cancelled" => "cancelled".to_string(),
        "lost" => "lost".to_string(),
        other => other.to_string(),
    }
}

/// Single-glyph state marker for compact strip rows.
pub fn job_glyph(job: &JobView) -> &'static str {
    match job.state {
        "running" => "●",
        "exited" if job.exit_code == Some(0) => "✓",
        "exited" => "✗",
        "timed_out" => "⏱",
        "cancelled" => "✗",
        "lost" => "?",
        _ => "·",
    }
}

fn badge(job: &JobView) -> String {
    format!("{} {}", job_glyph(job), job_status_text(job))
}

fn overlay_item(entry: &JobOverlayEntry) -> OverlayItem {
    let job = &entry.job;
    let mut detail = format!(
        "job: j{:04}\ncommand: {}\nlifetime: {}\nstate: {}{}\npid: {}\nelapsed: {}s\noutput: {}",
        job.id,
        job.command,
        job.lifetime.as_str(),
        job.state,
        job.exit_code
            .map(|code| format!(" · exit code {code}"))
            .unwrap_or_default(),
        job.pid,
        job.elapsed_s,
        job.output_path.display()
    );
    match &entry.tail {
        Some(tail) if !tail.text.trim().is_empty() => {
            detail.push_str("\n\ntail:\n");
            detail.push_str(&tail.text);
            if tail.truncated {
                detail.push_str("\n[truncated; full output is in the file]");
            }
        }
        _ => detail.push_str("\n\ntail: (no output yet)"),
    }
    OverlayItem {
        section: match entry.section {
            JobSection::Running => "Running",
            JobSection::Finished => "Finished",
        },
        label: format!("j{:04} · {}", job.id, truncate_inline(&job.command, 70)),
        detail,
        badge: badge(job),
        summary: format!(
            "{} · {} · {}s · pid {}",
            job.lifetime.as_str(),
            job.state,
            job.elapsed_s,
            job.pid
        ),
        timestamp_ms: None,
        peer_online: None,
    }
}

/// Build the `/jobs` overlay rows: running jobs first, then finished jobs
/// (newest first), each with a tail preview of its output file.
pub fn job_overlay_items(session_dir: &Path) -> Vec<OverlayItem> {
    overlay_items_from_entries(&overlay_entries(session_dir, TAIL_LINES))
}

/// Format already-fetched job entries (used by the server-backed `/jobs`
/// overlay path, which reads jobs/tails through RPC).
pub fn overlay_items_from_entries(entries: &[JobOverlayEntry]) -> Vec<OverlayItem> {
    entries.iter().map(overlay_item).collect()
}

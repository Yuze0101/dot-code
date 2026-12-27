//! View-model rows for the `/jobs` overlay (pure data; no terminal dependencies).
use super::OverlayItem;
use crate::core::code_mode::jobs::{JobView, list_jobs, tail_job};
use std::path::Path;

const TAIL_LINES: usize = 40;

fn truncate_inline(text: &str, max: usize) -> String {
    let line = text.replace('\n', " ");
    if line.chars().count() <= max {
        line
    } else {
        let mut out: String = line.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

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

/// Build the `/jobs` overlay rows: running jobs first, then finished jobs
/// (newest first), each with a tail preview of its output file.
pub fn job_overlay_items(session_dir: &Path) -> Vec<OverlayItem> {
    let jobs = list_jobs(session_dir);
    let mut items = Vec::new();
    let mut push = |job: &JobView, section: &'static str| {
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
        match tail_job(session_dir, job.id, TAIL_LINES) {
            Some((tail, truncated)) if !tail.trim().is_empty() => {
                detail.push_str("\n\ntail:\n");
                detail.push_str(&tail);
                if truncated {
                    detail.push_str("\n[truncated; full output is in the file]");
                }
            }
            _ => detail.push_str("\n\ntail: (no output yet)"),
        }
        items.push(OverlayItem {
            section,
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
        });
    };
    for job in jobs.iter().filter(|job| job.state == "running") {
        push(job, "Running");
    }
    for job in jobs.iter().rev().filter(|job| job.state != "running") {
        push(job, "Finished");
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_job(dir: &Path, id: u64, state: &str, exit_code: Option<i32>, output: &str) {
        let jobs = dir.join("jobs");
        std::fs::create_dir_all(&jobs).unwrap();
        std::fs::write(
            jobs.join(format!("j{id:04}.json")),
            serde_json::json!({
                "id": id,
                "command": format!("cmd {id}"),
                "lifetime": "session",
                "state": state,
                "exit_code": exit_code,
                "started_ms": 1_000,
                "finished_ms": if state == "running" { serde_json::Value::Null } else { 4_000u64.into() },
                "timeout_s": 0,
                "pid": 42 + id,
                "start_ticks": null,
                "output": format!("j{id:04}.out")
            })
            .to_string(),
        )
        .unwrap();
        std::fs::write(jobs.join(format!("j{id:04}.out")), output).unwrap();
    }

    #[test]
    fn overlay_items_group_running_first_then_finished_with_tail() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        write_job(dir, 1, "exited", Some(0), "done one\n");
        write_job(dir, 2, "running", None, "working\n");
        write_job(dir, 3, "exited", Some(7), "line a\nline b\n");
        let items = job_overlay_items(dir);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].section, "Running");
        assert_eq!(items[0].label, "j0002 · cmd 2");
        assert!(items[0].badge.starts_with('●'));
        assert!(items[0].detail.contains("working"), "{}", items[0].detail);
        assert_eq!(items[1].section, "Finished");
        assert_eq!(items[1].label, "j0003 · cmd 3");
        assert!(items[1].badge.contains("exited(7)"));
        assert!(items[1].detail.contains("line b"), "{}", items[1].detail);
        assert_eq!(items[2].label, "j0001 · cmd 1");
        assert!(items[2].badge.contains("exited(0)"));
        let filtered: Vec<_> = items
            .iter()
            .filter(|item| item.detail.contains("line a"))
            .collect();
        assert_eq!(filtered.len(), 1);
        assert!(job_overlay_items(&temp.path().join("missing")).is_empty());
    }
}

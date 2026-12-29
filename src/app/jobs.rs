//! Managed-job queries, overlay data and poll-to-poll tracking.
use crate::core::code_mode::jobs::{JobControl, JobView, list_jobs, tail_job};
use std::collections::HashMap;
use std::path::Path;

/// Newly observed finished jobs within this window still surface as toasts.
pub const FRESH_FINISHED_WINDOW_MS: u64 = 2_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobSection {
    Running,
    Finished,
}

#[derive(Clone, Debug)]
pub struct JobTail {
    pub text: String,
    pub truncated: bool,
}

#[derive(Clone, Debug)]
pub struct JobOverlayEntry {
    pub section: JobSection,
    pub job: JobView,
    pub tail: Option<JobTail>,
}

/// Structured rows for the `/jobs` overlay: running first, then finished
/// newest-first, each with its output tail when available.
pub fn overlay_entries(session_dir: &Path, tail_lines: usize) -> Vec<JobOverlayEntry> {
    let jobs = list_jobs(session_dir);
    let mut entries = Vec::new();
    let mut push = |job: &JobView, section: JobSection| {
        let tail = tail_job(session_dir, job.id, tail_lines)
            .map(|(text, truncated)| JobTail { text, truncated });
        entries.push(JobOverlayEntry {
            section,
            job: job.clone(),
            tail,
        });
    };
    for job in jobs.iter().filter(|job| job.state == "running") {
        push(job, JobSection::Running);
    }
    for job in jobs.iter().rev().filter(|job| job.state != "running") {
        push(job, JobSection::Finished);
    }
    entries
}

pub fn cancel(control: &JobControl, id: u64) {
    control.cancel(id);
}

#[derive(Clone, Debug, Default)]
pub struct JobPoll {
    pub running: Vec<JobView>,
    pub newly_finished: Vec<JobView>,
}

/// Tracks the previous job states across polls so transitions can be reported.
#[derive(Default)]
pub struct JobMonitor {
    known: HashMap<u64, String>,
}

impl JobMonitor {
    pub fn reset(&mut self) {
        self.known.clear();
    }

    pub fn refresh(&mut self, session_dir: &Path, now_ms: u64) -> JobPoll {
        let jobs = list_jobs(session_dir);
        self.refresh_jobs(jobs, now_ms)
    }

    /// Poll transition tracking from a job list supplied by a server RPC
    /// (`jobs/read`) instead of reading the session directory.
    pub fn refresh_jobs(&mut self, jobs: Vec<JobView>, now_ms: u64) -> JobPoll {
        let mut running = Vec::new();
        let mut newly_finished = Vec::new();
        let mut known = HashMap::new();
        for job in jobs {
            known.insert(job.id, job.state.to_string());
            if job.state == "running" {
                running.push(job);
                continue;
            }
            let previous = self.known.get(&job.id).map(String::as_str);
            let transition = previous == Some("running");
            let fresh = previous.is_none()
                && job.finished_at_ms.is_some_and(|finished| {
                    now_ms.saturating_sub(finished) < FRESH_FINISHED_WINDOW_MS
                });
            if transition || fresh {
                newly_finished.push(job);
            }
        }
        self.known = known;
        JobPoll {
            running,
            newly_finished,
        }
    }
}

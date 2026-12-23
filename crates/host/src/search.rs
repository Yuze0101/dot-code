use crate::changes::current_branch;
use crate::config::Config;
use crate::error::HostError;
use crate::host::Host;
use crate::session_store::{read_events, try_load_session, StoredEvent};
use dot_code_core::event::Event;
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

const MAX_HITS: usize = 60;
const SNIPPET_CHARS: usize = 160;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub id: String,
    pub title: String,
    pub cwd: String,
    pub project: String,
    pub archived: bool,
    pub updated_at: String,
    pub line: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchProject {
    pub cwd: String,
    pub name: String,
    pub exists: bool,
    pub count: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResults {
    pub query: String,
    pub hits: Vec<SearchHit>,
    pub projects: Vec<SearchProject>,
}

fn project_name(cwd: &str) -> String {
    Path::new(cwd)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(cwd)
        .to_string()
}

fn matching_line(text: &str, query: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .find(|line| line.to_lowercase().contains(query))
        .map(|line| line.chars().take(SNIPPET_CHARS).collect())
}

fn event_line(events: &[StoredEvent], query: &str) -> String {
    for stored in events {
        let found = match &stored.event {
            Event::UserMessage { text, .. } => matching_line(text, query),
            Event::AssistantMessage { text, .. } => matching_line(text, query),
            Event::Note { message, .. } => matching_line(message, query),
            Event::ToolStarted {
                command,
                description,
                ..
            } => matching_line(command, query).or_else(|| matching_line(description, query)),
            Event::ToolFinished { description, .. } => matching_line(description, query),
            _ => None,
        };
        if let Some(line) = found {
            return line;
        }
    }
    String::new()
}

impl Host {
    pub fn search_files(cwd: &Path, query: &str, limit: u32) -> Result<Vec<String>, HostError> {
        if !cwd.is_dir() {
            return Err(HostError::message(format!(
                "working directory not found: {}",
                cwd.display()
            )));
        }
        let mut files = git_files(cwd).unwrap_or_else(|| walk_files(cwd));
        if files.len() > 20_000 {
            files.truncate(20_000);
        }
        let needle = query.trim().to_lowercase();
        let cap = limit.clamp(1, 30) as usize;
        let mut ranked: Vec<(u8, usize, String)> = files
            .into_iter()
            .filter_map(|path| {
                let lower = path.to_lowercase();
                if !needle.is_empty() && !lower.contains(&needle) {
                    return None;
                }
                let basename = lower.rsplit('/').next().unwrap_or(&lower);
                let rank = if needle.is_empty() || basename.starts_with(&needle) {
                    0
                } else if basename.contains(&needle) {
                    1
                } else {
                    2
                };
                let length = path.chars().count();
                Some((rank, length, path))
            })
            .collect();
        ranked.sort_by(|left, right| {
            left.0
                .cmp(&right.0)
                .then_with(|| left.1.cmp(&right.1))
                .then_with(|| left.2.cmp(&right.2))
        });
        ranked.truncate(cap);
        Ok(ranked.into_iter().map(|(_, _, path)| path).collect())
    }

    pub fn search_sessions(&self, query: &str) -> Result<SearchResults, HostError> {
        let query_text = query.trim();
        if query_text.is_empty() {
            return Ok(SearchResults {
                query: String::new(),
                hits: Vec::new(),
                projects: Vec::new(),
            });
        }
        let needle = query_text.to_lowercase();
        let sessions_dir = self.home.sessions_dir();
        let mut sessions = Vec::new();
        if let Ok(entries) = fs::read_dir(&sessions_dir) {
            for entry in entries.flatten() {
                if !entry.file_type().is_ok_and(|file_type| file_type.is_dir()) {
                    continue;
                }
                if let Ok(Some(meta)) = try_load_session(&entry.path()) {
                    sessions.push(meta);
                }
            }
        }
        sessions.sort_by(|left, right| {
            right
                .updated_at
                .cmp(&left.updated_at)
                .then_with(|| left.id.cmp(&right.id))
        });
        let mut branches: BTreeMap<String, String> = BTreeMap::new();
        let mut branch_for = |cwd: &str| -> String {
            branches
                .entry(cwd.to_string())
                .or_insert_with(|| {
                    current_branch(Path::new(cwd))
                        .unwrap_or_default()
                        .to_lowercase()
                })
                .clone()
        };
        let mut matched_counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut hits = Vec::new();
        for meta in &sessions {
            let branch = branch_for(&meta.cwd);
            let metadata_match = [
                meta.title.as_str(),
                meta.model.as_str(),
                meta.id.as_str(),
                meta.cwd.as_str(),
                branch.as_str(),
                meta.status.as_str(),
            ]
            .iter()
            .any(|value| value.to_lowercase().contains(&needle));
            let events = read_events(&self.home.session_dir(&meta.id)).unwrap_or_default();
            let line = event_line(&events, &needle);
            if !metadata_match && line.is_empty() {
                continue;
            }
            *matched_counts.entry(meta.cwd.clone()).or_default() += 1;
            let project = if self.is_workspace_dir(Path::new(&meta.cwd)) {
                "Conversations".to_string()
            } else {
                project_name(&meta.cwd)
            };
            hits.push(SearchHit {
                id: meta.id.clone(),
                title: meta.title.clone(),
                cwd: meta.cwd.clone(),
                project,
                archived: meta.archived,
                updated_at: meta.updated_at.clone(),
                line,
            });
        }
        hits.truncate(MAX_HITS);
        let mut project_cwds = Vec::new();
        let mut push_project = |cwd: &str| {
            if !cwd.is_empty()
                && !self.is_workspace_dir(Path::new(cwd))
                && !project_cwds.iter().any(|existing| existing == cwd)
            {
                project_cwds.push(cwd.to_string());
            }
        };
        let config = Config::load(&self.home).ok();
        let ignored = config
            .as_ref()
            .map(|config| config.ignored_projects.clone())
            .unwrap_or_default();
        let ignored_dir = |cwd: &str| ignored.iter().any(|dir| dir == cwd);
        for dir in config.map(|config| config.recent_dirs).unwrap_or_default() {
            if !ignored_dir(&dir) {
                push_project(&dir);
            }
        }
        for meta in &sessions {
            if !ignored_dir(&meta.cwd) {
                push_project(&meta.cwd);
            }
        }
        let mut projects: Vec<SearchProject> = project_cwds
            .into_iter()
            .filter_map(|cwd| {
                let name = project_name(&cwd);
                let matches =
                    name.to_lowercase().contains(&needle) || cwd.to_lowercase().contains(&needle);
                matches.then(|| SearchProject {
                    count: matched_counts.get(&cwd).copied().unwrap_or(0),
                    exists: Path::new(&cwd).is_dir(),
                    cwd,
                    name,
                })
            })
            .collect();
        projects.sort_by(|left, right| {
            right
                .count
                .cmp(&left.count)
                .then_with(|| left.name.cmp(&right.name))
                .then_with(|| left.cwd.cmp(&right.cwd))
        });
        Ok(SearchResults {
            query: query_text.to_string(),
            hits,
            projects,
        })
    }
}

fn git_files(cwd: &Path) -> Option<Vec<String>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(cwd)
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(
        output
            .stdout
            .split(|byte| *byte == 0)
            .filter_map(|field| std::str::from_utf8(field).ok())
            .filter(|path| {
                !path.is_empty() && !path.bytes().any(|byte| byte < 0x20 || byte == 0x7f)
            })
            .map(str::to_string)
            .collect(),
    )
}

fn walk_files(root: &Path) -> Vec<String> {
    let mut files = Vec::new();
    walk_dir(root, "", &mut files);
    files
}

fn walk_dir(directory: &Path, prefix: &str, files: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if file_type.is_dir() {
            if name.starts_with('.') || matches!(name.as_str(), "node_modules" | "__pycache__") {
                continue;
            }
            let next = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            walk_dir(&entry.path(), &next, files);
        } else if file_type.is_file() {
            files.push(if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::Home;
    use crate::session_store::{new_session_dir, save_session, EventLog, SessionMeta};

    fn add_session(home: &Home, cwd: &str, title: &str, updated_at: &str) -> String {
        let (id, dir) = new_session_dir(home).unwrap();
        let mut meta = SessionMeta::new(id.clone(), cwd.to_string());
        meta.title = title.to_string();
        meta.updated_at = updated_at.to_string();
        save_session(&dir, &meta).unwrap();
        id
    }

    fn append(home: &Home, id: &str, event: Event) {
        let dir = home.session_dir(id);
        let mut log = EventLog::open(&dir).unwrap();
        log.append(event);
    }

    #[test]
    fn search_matches_metadata_event_content_and_projects() {
        let root = tempfile::tempdir().unwrap();
        let home = Home::at(root.path().to_path_buf());
        let project_dir = root.path().join("needle-project");
        fs::create_dir_all(&project_dir).unwrap();
        let cwd = project_dir.display().to_string();
        let older = add_session(&home, &cwd, "Unrelated title", "2026-01-01T00:00:00Z");
        append(
            &home,
            &older,
            Event::UserMessage {
                session_id: older.clone(),
                text: "first line\n  needle lives in this snippet  \nlast".to_string(),
                images: Vec::new(),
                turn: Some(1),
            },
        );
        let newer = add_session(&home, &cwd, "Needle in title", "2026-01-02T00:00:00Z");
        append(
            &home,
            &newer,
            Event::AssistantMessage {
                session_id: newer.clone(),
                text: "nothing relevant".to_string(),
            },
        );
        let corrupt = home.sessions_dir().join("corrupt-session");
        fs::create_dir_all(&corrupt).unwrap();
        fs::write(corrupt.join("session.json"), "not json").unwrap();

        let host = Host::at(root.path().to_path_buf()).unwrap();
        let results = host.search_sessions("needle").unwrap();
        assert_eq!(results.query, "needle");
        assert_eq!(results.hits.len(), 2);
        assert_eq!(results.hits[0].id, newer);
        assert_eq!(results.hits[0].line, "");
        assert_eq!(results.hits[1].id, older);
        assert_eq!(results.hits[1].line, "needle lives in this snippet");
        assert_eq!(results.hits[1].project, "needle-project");
        assert!(!results.hits[1].archived);
        let projects = results.projects;
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].name, "needle-project");
        assert_eq!(projects[0].count, 2);
        assert!(projects[0].exists);

        let empty = host.search_sessions("   ").unwrap();
        assert_eq!(empty.query, "");
        assert!(empty.hits.is_empty());
        assert!(empty.projects.is_empty());
    }

    #[test]
    fn search_snippet_is_trimmed_and_bounded() {
        let root = tempfile::tempdir().unwrap();
        let home = Home::at(root.path().to_path_buf());
        let cwd = root.path().display().to_string();
        let id = add_session(&home, &cwd, "Long", "2026-01-01T00:00:00Z");
        let long = format!("{}needle{}", "x".repeat(100), "y".repeat(300));
        append(
            &home,
            &id,
            Event::Note {
                session_id: id.clone(),
                message: format!("  {long}  "),
                error: false,
            },
        );
        let host = Host::at(root.path().to_path_buf()).unwrap();
        let results = host.search_sessions("needle").unwrap();
        assert_eq!(results.hits.len(), 1);
        assert_eq!(results.hits[0].line.chars().count(), SNIPPET_CHARS);
        assert!(results.hits[0].line.starts_with('x'));
    }
}

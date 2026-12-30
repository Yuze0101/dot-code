//! Persistent project registry: workspace folders the user added in a frontend.
//!
//! Projects live in `<home>/projects.json` as an ordered list. Adding a project
//! only records the canonical folder path (and a display name); removing it
//! never touches the folder or its sessions.
use crate::core::session::write_atomic;
use crate::host::Home;
use crate::peering::now_ms;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub created_at_ms: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct ProjectFile {
    #[serde(default)]
    projects: Vec<Project>,
}

fn projects_path(home: &Home) -> PathBuf {
    home.root().join("projects.json")
}

/// Ordered projects saved in this home. A missing or unreadable file is an
/// empty list (a corrupt registry must not prevent the daemon from starting).
pub fn list(home: &Home) -> Vec<Project> {
    let bytes = match std::fs::read(projects_path(home)) {
        Ok(bytes) => bytes,
        Err(_) => return Vec::new(),
    };
    serde_json::from_slice::<ProjectFile>(&bytes)
        .map(|file| file.projects)
        .unwrap_or_default()
}

fn save(home: &Home, projects: &[Project]) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(&ProjectFile {
        projects: projects.to_vec(),
    })
    .map_err(|error| error.to_string())?;
    write_atomic(&projects_path(home), &bytes)
}

/// Expand a leading `~` (or `~/...`) against the user's home directory.
fn expand_tilde(input: &str) -> PathBuf {
    if input == "~" || input.starts_with("~/") {
        if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
            let mut path = PathBuf::from(home);
            if let Some(rest) = input.strip_prefix("~/") {
                path.push(rest);
            }
            return path;
        }
    }
    PathBuf::from(input)
}

/// Register an existing folder as a project. Returns the existing record when
/// the folder was already added, so adding is idempotent.
pub fn add(home: &Home, path: &str) -> Result<Project, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("Enter a project folder path".to_string());
    }
    let expanded = expand_tilde(trimmed);
    let canonical = std::fs::canonicalize(&expanded)
        .map_err(|error| format!("Project folder not found: {trimmed}: {error}"))?;
    if !canonical.is_dir() {
        return Err(format!("Not a folder: {}", canonical.display()));
    }
    let canonical_path = canonical.to_string_lossy().into_owned();
    let mut projects = list(home);
    if let Some(existing) = projects
        .iter()
        .find(|project| same_path(&project.path, &canonical_path))
    {
        return Ok(existing.clone());
    }
    let name = folder_name(&canonical);
    let project = Project {
        id: uuid::Uuid::new_v4().to_string(),
        name,
        path: canonical_path,
        created_at_ms: now_ms(),
    };
    projects.push(project.clone());
    save(home, &projects)?;
    Ok(project)
}

/// Rename a registered project. The folder path is unchanged.
pub fn rename(home: &Home, id: &str, name: &str) -> Result<Project, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Project name cannot be empty".to_string());
    }
    let mut projects = list(home);
    let project = projects
        .iter_mut()
        .find(|project| project.id == id)
        .ok_or_else(|| "Project not found".to_string())?;
    project.name = name.to_string();
    let updated = project.clone();
    save(home, &projects)?;
    Ok(updated)
}

/// Forget a registered project. The folder and its sessions stay on disk.
pub fn remove(home: &Home, id: &str) -> Result<(), String> {
    let mut projects = list(home);
    let before = projects.len();
    projects.retain(|project| project.id != id);
    if projects.len() == before {
        return Err("Project not found".to_string());
    }
    save(home, &projects)
}

fn same_path(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    // On case-insensitive filesystems canonicalize keeps the on-disk casing,
    // but a user may add the same folder through a differently-cased link.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        return a.eq_ignore_ascii_case(b);
    }
    false
}

fn folder_name(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or("Project")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(temp: &tempfile::TempDir) -> Home {
        Home::at(temp.path().join("home"))
    }

    #[test]
    fn add_list_rename_and_remove_round_trip() {
        let temp = tempfile::tempdir().unwrap();
        let home = home(&temp);
        let folder = temp.path().join("stuff");
        std::fs::create_dir_all(&folder).unwrap();

        let project = add(&home, folder.to_str().unwrap()).unwrap();
        assert_eq!(project.name, "stuff");
        assert_eq!(project.path, std::fs::canonicalize(&folder).unwrap().to_string_lossy());
        assert_eq!(list(&home), vec![project.clone()]);

        // Adding the same folder again is idempotent.
        let again = add(&home, folder.to_str().unwrap()).unwrap();
        assert_eq!(again, project);
        assert_eq!(list(&home).len(), 1);

        let renamed = rename(&home, &project.id, "  Backend  ").unwrap();
        assert_eq!(renamed.name, "Backend");
        assert_eq!(list(&home)[0].name, "Backend");

        remove(&home, &project.id).unwrap();
        assert!(list(&home).is_empty());
        assert!(remove(&home, &project.id).is_err());
    }

    #[test]
    fn add_accepts_a_trailing_slash() {
        let temp = tempfile::tempdir().unwrap();
        let home = home(&temp);
        let folder = temp.path().join("slash-app");
        std::fs::create_dir_all(&folder).unwrap();
        let canonical = std::fs::canonicalize(&folder).unwrap();
        let with_slash = format!("{}/", canonical.display());
        let project = add(&home, &with_slash).unwrap();
        assert_eq!(project.path, canonical.to_string_lossy());
        assert_eq!(project.name, "slash-app");
    }

    #[test]
    fn add_rejects_missing_empty_and_file_paths_and_rename_rejects_blank() {
        let temp = tempfile::tempdir().unwrap();
        let home = home(&temp);
        assert!(add(&home, "   ").unwrap_err().contains("Enter a project folder path"));
        assert!(add(&home, temp.path().join("missing").to_str().unwrap())
            .unwrap_err()
            .contains("Project folder not found"));
        let file = temp.path().join("notes.txt");
        std::fs::write(&file, "x").unwrap();
        assert!(add(&home, file.to_str().unwrap()).unwrap_err().contains("Not a folder"));

        let folder = temp.path().join("app");
        std::fs::create_dir_all(&folder).unwrap();
        let project = add(&home, folder.to_str().unwrap()).unwrap();
        assert!(rename(&home, &project.id, " ").unwrap_err().contains("cannot be empty"));
        assert!(rename(&home, "missing-id", "Name").unwrap_err().contains("not found"));
    }
}

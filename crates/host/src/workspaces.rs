use crate::error::HostError;
use crate::home::{scan_tree, SCAN_FILE_LIMIT};
use crate::host::Host;
use crate::session_store::{list_sessions, try_load_session, SessionMeta};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceOwner {
    pub id: String,
    pub title: String,
    pub trashed: bool,
    pub archived: bool,
    pub no_project: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceItem {
    pub id: String,
    pub path: String,
    pub bytes: u64,
    pub files: u64,
    pub partial: bool,
    pub owners: Vec<WorkspaceOwner>,
    pub removable: bool,
    pub remove_reason: Option<String>,
    pub can_move: bool,
    pub move_reason: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceInventory {
    pub items: Vec<WorkspaceItem>,
    pub total_bytes: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceTransfer {
    pub id: String,
    pub path: String,
    pub original_kept: bool,
    pub moved: bool,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id != "."
        && id != ".."
        && id.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')
        })
}

fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn owner_from_meta(meta: &SessionMeta, trashed: bool) -> WorkspaceOwner {
    WorkspaceOwner {
        id: meta.id.clone(),
        title: meta.title.clone(),
        trashed,
        archived: meta.archived,
        no_project: meta.no_project,
    }
}

fn all_owners(home: &crate::home::Home) -> Vec<(PathBuf, WorkspaceOwner)> {
    let mut owners = Vec::new();
    for meta in list_sessions(home).unwrap_or_default() {
        if meta.cwd.is_empty() {
            continue;
        }
        owners.push((
            canonical(Path::new(&meta.cwd)),
            owner_from_meta(&meta, false),
        ));
    }
    if let Ok(entries) = fs::read_dir(home.trash_dir()) {
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if !kind.is_dir() || kind.is_symlink() {
                continue;
            }
            let Ok(Some(meta)) = try_load_session(&entry.path()) else {
                continue;
            };
            if meta.cwd.is_empty() {
                continue;
            }
            owners.push((
                canonical(Path::new(&meta.cwd)),
                owner_from_meta(&meta, true),
            ));
        }
    }
    owners
}

impl Host {
    pub fn workspace_inventory(&self) -> Result<WorkspaceInventory, HostError> {
        let root = self.home.workspaces_dir();
        let Ok(entries) = fs::read_dir(&root) else {
            return Ok(WorkspaceInventory::default());
        };
        let owners = all_owners(&self.home);
        let mut grouped: BTreeMap<PathBuf, Vec<WorkspaceOwner>> = BTreeMap::new();
        for (cwd, owner) in owners {
            grouped.entry(cwd).or_default().push(owner);
        }
        let mut items = Vec::new();
        for entry in entries.flatten() {
            let Ok(metadata) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if !metadata.is_dir() || metadata.file_type().is_symlink() {
                continue;
            }
            let Some(id) = entry.file_name().to_str().map(ToString::to_string) else {
                continue;
            };
            let path = entry.path();
            let owners = grouped.get(&canonical(&path)).cloned().unwrap_or_default();
            let (bytes, files, partial) = scan_tree(&path, SCAN_FILE_LIMIT);
            let live = owners.iter().filter(|owner| !owner.trashed).count();
            let trashed = owners.iter().filter(|owner| owner.trashed).count();
            let removable = owners.is_empty();
            let remove_reason = (!removable).then(|| {
                "This workspace is still owned by sessions (including Trash). Restore or remove them first."
                    .to_string()
            });
            let (can_move, move_reason) = if trashed > 0 || live > 1 {
                (
                    false,
                    Some(
                        "This workspace is shared with another conversation or Trash entry. Copy it instead, so the other conversation keeps its files."
                            .to_string(),
                    ),
                )
            } else if live == 0 {
                (
                    false,
                    Some(
                        "No conversation owns this workspace; copy or clean it up instead."
                            .to_string(),
                    ),
                )
            } else {
                (true, None)
            };
            items.push(WorkspaceItem {
                id,
                path: path.display().to_string(),
                bytes,
                files,
                partial,
                owners,
                removable,
                remove_reason,
                can_move,
                move_reason,
            });
        }
        items.sort_by(|left, right| left.id.cmp(&right.id));
        let total_bytes = items.iter().map(|item| item.bytes).sum();
        Ok(WorkspaceInventory { items, total_bytes })
    }

    pub fn remove_workspace(&self, id: &str, confirm: &str) -> Result<String, HostError> {
        if !valid_id(id) {
            return Err(HostError::message("Select a workspace."));
        }
        let root = self.home.workspaces_dir();
        let path = root.join(id);
        let metadata = fs::symlink_metadata(&path)
            .map_err(|_| HostError::message("That workspace no longer exists."))?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(HostError::message("Select a workspace."));
        }
        if confirm.trim() != id {
            return Err(HostError::message(
                "Type the workspace ID to confirm removal.",
            ));
        }
        let owners = all_owners(&self.home);
        let workspace = canonical(&path);
        if owners.iter().any(|(cwd, _)| *cwd == workspace) {
            return Err(HostError::message(
                "This workspace is still owned by sessions (including Trash). Restore or remove them first.",
            ));
        }
        fs::remove_dir_all(&path)?;
        Ok(format!("Removed workspace {id}."))
    }

    pub fn transfer_workspace(
        &self,
        id: &str,
        destination: &str,
        mode: &str,
        confirm_move: bool,
    ) -> Result<WorkspaceTransfer, HostError> {
        if !valid_id(id) {
            return Err(HostError::message("Select a workspace."));
        }
        let source = self.home.workspaces_dir().join(id);
        let metadata = fs::symlink_metadata(&source)
            .map_err(|_| HostError::message("That workspace no longer exists."))?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(HostError::message("Select a workspace."));
        }
        let move_files = match mode {
            "copy" => false,
            "move" => true,
            _ => return Err(HostError::message("Choose copy or move.")),
        };
        let destination = expand_destination(destination)?;
        let workspace = canonical(&source);
        if destination == workspace
            || destination.starts_with(&workspace)
            || workspace.starts_with(&destination)
        {
            return Err(HostError::message(
                "Choose a destination outside the workspace.",
            ));
        }
        if destination.starts_with(canonical(&self.home.workspaces_dir())) {
            return Err(HostError::message(
                "Choose a project folder outside Dot Code's workspaces.",
            ));
        }
        let owners = all_owners(&self.home);
        let mine: Vec<&(PathBuf, WorkspaceOwner)> =
            owners.iter().filter(|(cwd, _)| *cwd == workspace).collect();
        if move_files {
            if !confirm_move {
                return Err(HostError::message(
                    "Confirm moving the files; the old conversation stays in place.",
                ));
            }
            let trashed = mine.iter().any(|(_, owner)| owner.trashed);
            let live = mine.iter().filter(|(_, owner)| !owner.trashed).count();
            if trashed || live > 1 {
                return Err(HostError::message(
                    "This workspace is shared with another conversation or Trash entry. Copy it instead, so the other conversation keeps its files.",
                ));
            }
            if live != 1 {
                return Err(HostError::message(
                    "No conversation owns this workspace; copy or clean it up instead.",
                ));
            }
        }
        let destination_existed = destination.exists();
        if destination_existed {
            let target_meta = fs::symlink_metadata(&destination)?;
            if !target_meta.is_dir() || target_meta.file_type().is_symlink() {
                return Err(HostError::message(
                    "The destination is not a project folder.",
                ));
            }
        } else if let Some(parent) = destination.parent() {
            if !parent.is_dir() {
                return Err(HostError::message(
                    "The destination's parent folder does not exist.",
                ));
            }
        }
        preflight_copy(&source, &destination)?;
        if !destination_existed {
            fs::create_dir_all(&destination)?;
        }
        if let Err(error) = copy_contents(&source, &destination) {
            if !destination_existed {
                let _ = fs::remove_dir_all(&destination);
            }
            return Err(error);
        }
        if move_files {
            clear_directory(&source)?;
        }
        Ok(WorkspaceTransfer {
            id: id.to_string(),
            path: destination.display().to_string(),
            original_kept: !move_files,
            moved: move_files,
        })
    }
}

fn expand_destination(raw: &str) -> Result<PathBuf, HostError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(HostError::message("Choose a destination folder."));
    }
    let expanded = if raw == "~" {
        home_dir().unwrap_or_else(|| PathBuf::from(raw))
    } else if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        home_dir().map_or_else(|| PathBuf::from(raw), |home| home.join(rest))
    } else {
        PathBuf::from(raw)
    };
    if !expanded.is_absolute() {
        return Err(HostError::message("Choose an absolute destination path."));
    }
    let resolved = if expanded.exists() {
        expanded.canonicalize().unwrap_or(expanded)
    } else {
        match (expanded.parent(), expanded.file_name()) {
            (Some(parent), Some(name)) => canonical(parent).join(name),
            _ => expanded,
        }
    };
    Ok(resolved)
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn preflight_copy(source: &Path, destination: &Path) -> Result<(), HostError> {
    let mut stack = vec![(source.to_path_buf(), destination.to_path_buf())];
    while let Some((from_dir, to_dir)) = stack.pop() {
        let entries = fs::read_dir(&from_dir)?;
        for entry in entries.flatten() {
            let from = entry.path();
            let to = to_dir.join(entry.file_name());
            if fs::symlink_metadata(&to).is_ok() {
                let relative = from
                    .strip_prefix(source)
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|_| entry.file_name().to_string_lossy().into_owned());
                return Err(HostError::message(format!(
                    "The destination already contains {relative}; nothing was overwritten."
                )));
            }
            let metadata = fs::symlink_metadata(&from)?;
            if metadata.is_dir() && !metadata.file_type().is_symlink() {
                stack.push((from, to));
            }
        }
    }
    Ok(())
}

fn copy_contents(source: &Path, destination: &Path) -> Result<(), HostError> {
    for entry in fs::read_dir(source)?.flatten() {
        copy_entry(&entry.path(), &destination.join(entry.file_name()))?;
    }
    Ok(())
}

fn copy_entry(from: &Path, to: &Path) -> Result<(), HostError> {
    let metadata = fs::symlink_metadata(from)?;
    if metadata.file_type().is_symlink() {
        let target = fs::read_link(from)?;
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(target, to).map_err(|error| {
                HostError::message(format!("could not copy symbolic link: {error}"))
            })?;
            return Ok(());
        }
        #[cfg(not(unix))]
        {
            let _ = target;
            return Err(HostError::message(
                "Symbolic links cannot be copied on this platform.",
            ));
        }
    }
    if metadata.is_dir() {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)?.flatten() {
            copy_entry(&entry.path(), &to.join(entry.file_name()))?;
        }
        return Ok(());
    }
    if metadata.is_file() {
        fs::copy(from, to)?;
    }
    Ok(())
}

fn clear_directory(path: &Path) -> Result<(), HostError> {
    for entry in fs::read_dir(path)?.flatten() {
        let metadata = fs::symlink_metadata(entry.path())?;
        if metadata.file_type().is_symlink() || metadata.is_file() {
            fs::remove_file(entry.path())?;
        } else if metadata.is_dir() {
            fs::remove_dir_all(entry.path())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_lists_owners_including_trash_and_protects_referenced_workspaces() {
        let root = tempfile::tempdir().unwrap();
        let host = Host::at(root.path().to_path_buf()).unwrap();
        let created = host.create_session_without_project().unwrap();
        let workspace = PathBuf::from(&created.cwd);
        fs::create_dir_all(workspace.join("src")).unwrap();
        fs::write(workspace.join("src/main.txt"), "hello").unwrap();

        let orphan = root.path().join("workspaces").join("orphan-1");
        fs::create_dir_all(&orphan).unwrap();
        fs::write(orphan.join("left.txt"), "left").unwrap();

        let listed = host.workspace_inventory().unwrap();
        let ours = listed
            .items
            .iter()
            .find(|item| item.id == created.id)
            .unwrap();
        assert_eq!(ours.owners.len(), 1);
        assert_eq!(ours.owners[0].id, created.id);
        assert!(!ours.owners[0].trashed);
        assert!(!ours.removable);
        assert!(ours.can_move);
        assert_eq!(ours.files, 1);
        assert_eq!(ours.bytes, 5);
        let orphan_item = listed
            .items
            .iter()
            .find(|item| item.id == "orphan-1")
            .unwrap();
        assert!(orphan_item.removable);
        assert!(!orphan_item.can_move);

        assert!(host
            .remove_workspace(&created.id, &created.id)
            .unwrap_err()
            .to_string()
            .contains("still owned"));
        assert!(host
            .remove_workspace("orphan-1", "wrong")
            .unwrap_err()
            .to_string()
            .contains("Type the workspace ID"));
        host.remove_workspace("orphan-1", "orphan-1").unwrap();
        assert!(!orphan.exists());

        host.remove_session(&created.id).unwrap();
        let trashed = host.workspace_inventory().unwrap();
        let item = trashed
            .items
            .iter()
            .find(|item| item.id == created.id)
            .unwrap();
        assert_eq!(item.owners.len(), 1);
        assert!(item.owners[0].trashed);
        assert!(!item.removable);
        assert!(!item.can_move);
        assert!(workspace.is_dir());
    }

    #[test]
    fn copy_and_move_transfer_files_without_touching_session_context() {
        let root = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let host = Host::at(root.path().to_path_buf()).unwrap();
        let created = host.create_session_without_project().unwrap();
        let workspace = PathBuf::from(&created.cwd);
        fs::write(workspace.join("note.txt"), "keep me").unwrap();
        let context_before = fs::read_to_string(
            root.path()
                .join("sessions")
                .join(&created.id)
                .join("context.json"),
        )
        .unwrap();

        let copy_target = target.path().join("copied");
        let copied = host
            .transfer_workspace(
                &created.id,
                &copy_target.display().to_string(),
                "copy",
                false,
            )
            .unwrap();
        assert!(copied.original_kept);
        assert!(!copied.moved);
        assert_eq!(
            fs::read_to_string(copy_target.join("note.txt")).unwrap(),
            "keep me"
        );
        assert_eq!(
            fs::read_to_string(workspace.join("note.txt")).unwrap(),
            "keep me"
        );

        assert!(host
            .transfer_workspace(
                &created.id,
                &copy_target.display().to_string(),
                "copy",
                false,
            )
            .unwrap_err()
            .to_string()
            .contains("already contains"));

        let move_target = target.path().join("moved");
        assert!(host
            .transfer_workspace(
                &created.id,
                &move_target.display().to_string(),
                "move",
                false
            )
            .unwrap_err()
            .to_string()
            .contains("Confirm moving"));
        let moved = host
            .transfer_workspace(
                &created.id,
                &move_target.display().to_string(),
                "move",
                true,
            )
            .unwrap();
        assert!(moved.moved);
        assert!(!moved.original_kept);
        assert_eq!(
            fs::read_to_string(move_target.join("note.txt")).unwrap(),
            "keep me"
        );
        assert!(workspace.is_dir());
        assert!(!workspace.join("note.txt").exists());
        assert_eq!(
            fs::read_to_string(
                root.path()
                    .join("sessions")
                    .join(&created.id)
                    .join("context.json")
            )
            .unwrap(),
            context_before
        );

        fs::write(workspace.join("again.txt"), "back").unwrap();
        let other = tempfile::tempdir().unwrap();
        host.remove_session(&created.id).unwrap();
        assert!(host
            .transfer_workspace(
                &created.id,
                &other.path().join("x").display().to_string(),
                "move",
                true
            )
            .unwrap_err()
            .to_string()
            .contains("shared with another conversation or Trash entry"));
        assert!(workspace.join("again.txt").is_file());
    }

    #[test]
    fn move_into_existing_project_folder_refuses_overwrite() {
        let root = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let host = Host::at(root.path().to_path_buf()).unwrap();
        let created = host.create_session_without_project().unwrap();
        let workspace = PathBuf::from(&created.cwd);
        fs::write(workspace.join("a.txt"), "new").unwrap();
        fs::write(project.path().join("a.txt"), "old").unwrap();
        let raw: Result<WorkspaceTransfer, HostError> = host.transfer_workspace(
            &created.id,
            &project.path().display().to_string(),
            "move",
            true,
        );
        assert!(raw.is_err());
        assert_eq!(
            fs::read_to_string(project.path().join("a.txt")).unwrap(),
            "old"
        );
        assert_eq!(fs::read_to_string(workspace.join("a.txt")).unwrap(), "new");
    }
}

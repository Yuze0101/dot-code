use crate::error::HostError;
use crate::home::{ensure_dir, Home};
use crate::host::Host;
use crate::session_store::{try_load_session, SessionMeta};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::Serialize;
use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashItem {
    pub id: String,
    pub title: String,
    pub cwd: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

struct TrashEntry {
    id: String,
    dir: PathBuf,
    meta: SessionMeta,
    deleted_at: Option<String>,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '-' || character == '_'
        })
}

fn timestamp_string(time: SystemTime) -> Option<String> {
    let datetime: DateTime<Utc> = time.into();
    Some(datetime.to_rfc3339_opts(SecondsFormat::Secs, true))
}

fn load_entries(home: &Home) -> Vec<TrashEntry> {
    let Ok(entries) = fs::read_dir(home.trash_dir()) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_dir() {
            continue;
        }
        let dir = entry.path();
        let Ok(Some(meta)) = try_load_session(&dir) else {
            continue;
        };
        let Some(id) = entry.file_name().to_str().map(ToString::to_string) else {
            continue;
        };
        let deleted_at = fs::metadata(&dir)
            .ok()
            .and_then(|metadata| metadata.modified().ok())
            .and_then(timestamp_string);
        items.push(TrashEntry {
            id,
            dir,
            meta,
            deleted_at,
        });
    }
    items.sort_by(|left, right| {
        let left_key = left
            .deleted_at
            .clone()
            .unwrap_or_else(|| left.meta.updated_at.clone());
        let right_key = right
            .deleted_at
            .clone()
            .unwrap_or_else(|| right.meta.updated_at.clone());
        right_key
            .cmp(&left_key)
            .then_with(|| left.id.cmp(&right.id))
    });
    items
}

fn resolve_entry(home: &Home, id: &str) -> Result<TrashEntry, HostError> {
    if !valid_id(id) {
        return Err(HostError::message("invalid trash id"));
    }
    let entries = load_entries(home);
    if let Some(entry) = entries.iter().find(|entry| entry.id == id) {
        return Ok(TrashEntry {
            id: entry.id.clone(),
            dir: entry.dir.clone(),
            meta: entry.meta.clone(),
            deleted_at: entry.deleted_at.clone(),
        });
    }
    let matches: Vec<&TrashEntry> = entries.iter().filter(|entry| entry.meta.id == id).collect();
    match matches.as_slice() {
        [] => {
            if home.trash_dir().join(id).exists() {
                Err(HostError::message(format!(
                    "trash entry is unreadable: {id}"
                )))
            } else {
                Err(HostError::SessionNotFound(id.to_string()))
            }
        }
        [entry] => Ok(TrashEntry {
            id: entry.id.clone(),
            dir: entry.dir.clone(),
            meta: entry.meta.clone(),
            deleted_at: entry.deleted_at.clone(),
        }),
        _ => Err(HostError::message(format!(
            "multiple trash entries match session {id}"
        ))),
    }
}

impl Host {
    pub fn list_trash(&self) -> Result<Vec<TrashItem>, HostError> {
        Ok(load_entries(&self.home)
            .into_iter()
            .map(|entry| TrashItem {
                id: entry.id,
                title: entry.meta.title,
                cwd: entry.meta.cwd,
                deleted_at: entry.deleted_at,
                path: Some(entry.dir.display().to_string()),
            })
            .collect())
    }

    pub fn restore_trash(&self, id: &str) -> Result<SessionMeta, HostError> {
        let entry = resolve_entry(&self.home, id)?;
        let target = self.home.session_dir(&entry.meta.id);
        if target.exists() {
            return Err(HostError::message(format!(
                "a session with id {} already exists; purge or rename it before restoring",
                entry.meta.id
            )));
        }
        ensure_dir(&self.home.sessions_dir(), true)?;
        fs::rename(&entry.dir, &target)?;
        Ok(entry.meta)
    }

    pub fn purge_trash(&self, id: &str) -> Result<(), HostError> {
        if !valid_id(id) {
            return Err(HostError::message("invalid trash id"));
        }
        let candidate = self.home.trash_dir().join(id);
        if let Ok(metadata) = fs::symlink_metadata(&candidate) {
            if metadata.file_type().is_symlink() {
                return Err(HostError::message("invalid trash entry"));
            }
            if metadata.is_dir() {
                fs::remove_dir_all(&candidate)?;
                return Ok(());
            }
        }
        let entries = load_entries(&self.home);
        let matches: Vec<&TrashEntry> =
            entries.iter().filter(|entry| entry.meta.id == id).collect();
        match matches.as_slice() {
            [] => Err(HostError::SessionNotFound(id.to_string())),
            [entry] => {
                fs::remove_dir_all(&entry.dir)?;
                Ok(())
            }
            _ => Err(HostError::message(format!(
                "multiple trash entries match session {id}"
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delete_list_restore_and_purge_round_trip() {
        let root = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let host = Host::at(root.path().to_path_buf()).unwrap();
        let created = host.create_session(work.path()).unwrap();
        host.remove_session(&created.id).unwrap();
        let listed = host.list_trash().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, created.id);
        assert_eq!(listed[0].title, "New chat");
        assert_eq!(listed[0].cwd, created.cwd);
        assert!(listed[0].path.as_deref().unwrap().ends_with(&created.id));
        assert!(listed[0].deleted_at.is_some());

        let restored = host.restore_trash(&created.id).unwrap();
        assert_eq!(restored.id, created.id);
        assert!(host.list_trash().unwrap().is_empty());
        assert_eq!(host.sessions().unwrap().len(), 1);
        assert!(root.path().join("sessions").join(&created.id).is_dir());

        host.remove_session(&created.id).unwrap();
        assert_eq!(host.list_trash().unwrap().len(), 1);
        host.purge_trash(&created.id).unwrap();
        assert!(host.list_trash().unwrap().is_empty());
        assert!(!root.path().join("trash").join(&created.id).exists());
        assert!(host.purge_trash(&created.id).is_err());
    }

    #[test]
    fn trash_skips_unrelated_and_corrupt_entries_and_rejects_restore_conflict() {
        let root = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let host = Host::at(root.path().to_path_buf()).unwrap();
        let created = host.create_session(work.path()).unwrap();
        let trash = root.path().join("trash");
        fs::create_dir_all(trash.join("corrupt")).unwrap();
        fs::write(trash.join("corrupt").join("session.json"), "not json").unwrap();
        fs::write(trash.join("unrelated.txt"), "note").unwrap();
        host.remove_session(&created.id).unwrap();
        let listed = host.list_trash().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, created.id);

        fs::create_dir_all(root.path().join("sessions").join(&created.id)).unwrap();
        let conflict = host.restore_trash(&created.id).unwrap_err();
        assert!(
            conflict.to_string().contains("already exists"),
            "{conflict}"
        );
        fs::remove_dir_all(root.path().join("sessions").join(&created.id)).unwrap();
        host.restore_trash(&created.id).unwrap();
    }
}

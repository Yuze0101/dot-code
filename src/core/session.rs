//! Editable transcript persistence: `transcript.json` is the source of truth.
use crate::core::context::ContextFile;
use serde_json::Value;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use uuid::Uuid;

/// Persistence boundary used by the agent loop. Host implements it with a
/// session directory; tests can use an in-memory or temporary implementation.
pub trait TranscriptStore {
    fn path(&self) -> &Path;
    fn load(&mut self) -> Result<ContextFile, String>;
    fn save(&mut self, transcript: &ContextFile) -> Result<(), String>;
    /// Persist transcript.json without promoting it to last_good.json (used
    /// when adopting external edits or re-adding the current user message).
    fn save_external(&mut self, transcript: &ContextFile) -> Result<(), String>;
    fn write_pending(&mut self, transcript: &ContextFile) -> Result<(), String>;
    fn clear_pending(&mut self) -> Result<(), String>;
    fn restore_last_good(&mut self) -> Result<ContextFile, String>;
    fn last_good(&self) -> Option<ContextFile> {
        None
    }
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let tmp = path.with_extension(format!("tmp-{}", Uuid::new_v4().simple()));
    {
        let mut file = fs::File::create(&tmp).map_err(|error| error.to_string())?;
        file.write_all(bytes).map_err(|error| error.to_string())?;
        file.sync_all().ok();
    }
    fs::rename(&tmp, path).map_err(|error| {
        let _ = fs::remove_file(&tmp);
        error.to_string()
    })?;
    Ok(())
}

/// Session-directory backed transcript store.
pub struct FileTranscriptStore {
    dir: PathBuf,
    transcript: PathBuf,
    last_good: Option<ContextFile>,
    /// Transcript content the in-memory transcript was based on (last load or
    /// the last non-append-only write). External edits to transcript.json are
    /// detected by comparing it with the file on disk.
    baseline: Option<ContextFile>,
    /// Last transcript.json content written by this store.
    written: Option<ContextFile>,
    /// External prefix adopted since the baseline (without the items appended
    /// by the agent), so later saves in the same step extend it rather than
    /// dropping it.
    external: Option<ContextFile>,
    /// (len, mtime, ctime) of transcript.json after this store's last
    /// read/write. Matching metadata proves nobody else touched the file, so
    /// saves can skip the full read+parse used for external-edit detection.
    transcript_stamp: Option<FileStamp>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct FileStamp {
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    ctime: i64,
    #[cfg(unix)]
    ctime_nsec: i64,
}

fn file_stamp(path: &Path) -> Option<FileStamp> {
    let meta = fs::metadata(path).ok()?;
    Some(stamp_from_metadata(&meta))
}

fn stamp_from_metadata(meta: &fs::Metadata) -> FileStamp {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        FileStamp {
            len: meta.len(),
            modified: meta.modified().ok(),
            ctime: meta.ctime(),
            ctime_nsec: meta.ctime_nsec(),
        }
    }
    #[cfg(not(unix))]
    {
        FileStamp {
            len: meta.len(),
            modified: meta.modified().ok(),
        }
    }
}

impl FileTranscriptStore {
    pub fn new(session_dir: impl Into<PathBuf>) -> Self {
        let dir = session_dir.into();
        let transcript = dir.join("transcript.json");
        Self {
            dir,
            transcript,
            last_good: None,
            baseline: None,
            written: None,
            external: None,
            transcript_stamp: None,
        }
    }

    fn disk_stamp(&self) -> Option<FileStamp> {
        file_stamp(&self.transcript)
    }

    fn stamp_matches(&self) -> bool {
        self.transcript_stamp.is_some() && self.transcript_stamp == self.disk_stamp()
    }

    pub fn transcript_path(&self) -> &Path {
        &self.transcript
    }

    pub fn last_good_path(&self) -> PathBuf {
        self.dir.join("last_good.json")
    }

    pub fn pending_path(&self) -> PathBuf {
        self.dir.join("pending.json")
    }

    pub fn journal_path(&self) -> PathBuf {
        self.dir.join("journal.jsonl")
    }

    pub fn append_journal(&self, entry: &serde_json::Value) {
        if let Ok(mut file) = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.journal_path())
        {
            let _ = serde_json::to_writer(&mut file, entry);
            let _ = file.write_all(b"\n");
        }
    }

    fn read_context(path: &Path) -> Result<Option<ContextFile>, String> {
        match fs::read(path) {
            Ok(bytes) => ContextFile::parse(&bytes).map(Some),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!("cannot read {}: {error}", path.display())),
        }
    }

    /// Items this store appended over the external prefix in its last write.
    fn prior_delta(&self, external: &ContextFile) -> Option<Vec<Value>> {
        let written = self.written.as_ref()?;
        if written.items.len() < external.items.len()
            || written.items[..external.items.len()] != external.items[..]
        {
            return None;
        }
        Some(written.items[external.items.len()..].to_vec())
    }

    /// Merge an external edit to transcript.json with the items the agent
    /// appended since the last load. Memory is normally an append-only
    /// extension of the baseline; when the file on disk diverged, the external
    /// version wins as the prefix and the appended items are replayed on top.
    /// Returns `None` when the caller can write `transcript` unchanged.
    fn merge_for_save(&mut self, transcript: &ContextFile) -> Option<ContextFile> {
        let Some(base) = self.baseline.clone() else {
            self.baseline = Some(transcript.clone());
            self.external = None;
            return None;
        };
        let append_only = transcript.version == base.version
            && transcript.items.len() >= base.items.len()
            && transcript.items[..base.items.len()] == base.items[..];
        if !append_only {
            self.baseline = Some(transcript.clone());
            self.external = None;
            return None;
        }
        // If transcript.json's metadata is exactly what this store last
        // read/wrote, disk equals `written` and there is no external edit to
        // merge; skip reading and parsing the file.
        if self.stamp_matches() && self.written.is_some() {
            return match &self.external {
                Some(external) => {
                    let delta = transcript.items[base.items.len()..].to_vec();
                    let mut merged = external.clone();
                    merged.items.extend(delta);
                    Some(merged)
                }
                None => None,
            };
        }
        let disk = match Self::read_context(&self.transcript_path()) {
            Ok(Some(disk)) => disk,
            _ => {
                // Missing or unreadable file: keep the old overwrite behavior.
                self.baseline = Some(transcript.clone());
                self.external = None;
                return None;
            }
        };
        let delta: Vec<Value> = transcript.items[base.items.len()..].to_vec();
        if self.written.as_ref() != Some(&disk) {
            // The file changed since this store last wrote or loaded it. Adopt
            // it as the external prefix, stripping our previously merged delta
            // when it is still the file suffix.
            let mut prefix = disk;
            if let Some(previous) = &self.external {
                if let Some(prior) = self.prior_delta(previous) {
                    if !prior.is_empty()
                        && prefix.items.len() >= prior.len()
                        && prefix.items[prefix.items.len() - prior.len()..] == prior[..]
                    {
                        prefix.items.truncate(prefix.items.len() - prior.len());
                    }
                }
            }
            self.external = Some(prefix);
            self.transcript_stamp = self.disk_stamp();
        }
        match &self.external {
            Some(external) => {
                let mut merged = external.clone();
                merged.items.extend(delta);
                Some(merged)
            }
            None => None,
        }
    }
}

impl TranscriptStore for FileTranscriptStore {
    fn path(&self) -> &Path {
        &self.transcript
    }

    fn load(&mut self) -> Result<ContextFile, String> {
        // A leftover pending.json means a previous process died mid-tool. It
        // cannot be replayed safely; discard it and leave an audit trail.
        let pending = self.pending_path();
        if pending.is_file() {
            let _ = fs::remove_file(&pending);
            self.append_journal(&serde_json::json!({
                "event": "pending_discarded",
                "reason": "unfinished turn checkpoint from a previous process",
            }));
        }
        let Some(transcript) = Self::read_context(&self.transcript_path())? else {
            let context = ContextFile::empty();
            self.save(&context)?;
            return Ok(context);
        };
        if self.last_good.is_none() {
            self.last_good =
                Self::read_context(&self.last_good_path())?.or(Some(transcript.clone()));
        }
        self.baseline = Some(transcript.clone());
        self.written = Some(transcript.clone());
        self.external = None;
        self.transcript_stamp = self.disk_stamp();
        Ok(transcript)
    }

    fn save(&mut self, transcript: &ContextFile) -> Result<(), String> {
        let merged = self.merge_for_save(transcript);
        let source = merged.as_ref().unwrap_or(transcript);
        let bytes = source.to_bytes()?;
        write_atomic(&self.transcript_path(), &bytes)?;
        self.transcript_stamp = self.disk_stamp();
        write_atomic(&self.last_good_path(), &bytes)?;
        self.last_good = Some(source.clone());
        self.written = Some(source.clone());
        Ok(())
    }

    fn save_external(&mut self, transcript: &ContextFile) -> Result<(), String> {
        let merged = self.merge_for_save(transcript);
        let source = merged.as_ref().unwrap_or(transcript);
        let bytes = source.to_bytes()?;
        write_atomic(&self.transcript_path(), &bytes)?;
        self.transcript_stamp = self.disk_stamp();
        self.written = Some(source.clone());
        Ok(())
    }

    fn write_pending(&mut self, transcript: &ContextFile) -> Result<(), String> {
        let bytes = transcript.to_compact_bytes()?;
        write_atomic(&self.pending_path(), &bytes)
    }

    fn clear_pending(&mut self) -> Result<(), String> {
        match fs::remove_file(self.pending_path()) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }

    fn restore_last_good(&mut self) -> Result<ContextFile, String> {
        let restored = match Self::read_context(&self.last_good_path())? {
            Some(context) => context,
            None => self
                .last_good
                .clone()
                .ok_or_else(|| "no last good transcript".to_string())?,
        };
        let bytes = restored.to_bytes()?;
        write_atomic(&self.transcript_path(), &bytes)?;
        self.transcript_stamp = self.disk_stamp();
        self.last_good = Some(restored.clone());
        self.baseline = Some(restored.clone());
        self.written = Some(restored.clone());
        self.external = None;
        Ok(restored)
    }

    fn last_good(&self) -> Option<ContextFile> {
        self.last_good.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::context::user_message;

    #[test]
    fn stale_pending_checkpoint_is_discarded_on_load() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("session");
        fs::create_dir_all(&dir).unwrap();
        let mut store = FileTranscriptStore::new(&dir);
        let mut saved = ContextFile::empty();
        saved.items.push(user_message("kept transcript"));
        store.save(&saved).unwrap();
        let mut pending = saved.clone();
        pending
            .items
            .push(user_message("unfinished tool checkpoint"));
        store.write_pending(&pending).unwrap();
        assert!(store.pending_path().is_file());

        let mut reopened = FileTranscriptStore::new(&dir);
        let loaded = reopened.load().unwrap();
        assert_eq!(loaded, saved);
        assert!(!reopened.pending_path().exists());
        let journal = fs::read_to_string(reopened.journal_path()).unwrap();
        assert!(journal.contains("pending_discarded"));
    }

    #[test]
    fn save_preserves_external_edit_made_during_a_step() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("session");
        fs::create_dir_all(&dir).unwrap();
        let mut store = FileTranscriptStore::new(&dir);
        let mut base = ContextFile::empty();
        base.items.push(user_message("trimmed away"));
        base.items.push(user_message("kept"));
        store.save(&base).unwrap();

        // Agent step starts by loading the transcript into memory.
        let mut memory = store.load().unwrap();

        // Another writer trims transcript.json while tools are running.
        let mut trimmed = base.clone();
        trimmed.items.remove(0);
        write_atomic(store.transcript_path(), &trimmed.to_bytes().unwrap()).unwrap();

        // The agent then appends its tool result and saves.
        memory.items.push(user_message("new tool result"));
        store.save(&memory).unwrap();

        let mut reopened = FileTranscriptStore::new(&dir);
        let disk = reopened.load().unwrap();
        assert_eq!(
            disk.items,
            vec![user_message("kept"), user_message("new tool result")]
        );
    }

    #[test]
    fn multiple_saves_in_one_step_merge_external_edit_once() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("session");
        fs::create_dir_all(&dir).unwrap();
        let mut store = FileTranscriptStore::new(&dir);
        let mut base = ContextFile::empty();
        base.items.push(user_message("trimmed away"));
        base.items.push(user_message("kept"));
        store.save(&base).unwrap();

        let mut memory = store.load().unwrap();
        let mut trimmed = base.clone();
        trimmed.items.remove(0);
        write_atomic(store.transcript_path(), &trimmed.to_bytes().unwrap()).unwrap();

        memory.items.push(user_message("steer"));
        store.save_external(&memory).unwrap();
        memory.items.push(user_message("tool result"));
        store.save(&memory).unwrap();

        let mut reopened = FileTranscriptStore::new(&dir);
        let disk = reopened.load().unwrap();
        assert_eq!(
            disk.items,
            vec![
                user_message("kept"),
                user_message("steer"),
                user_message("tool result")
            ]
        );
    }

    #[test]
    fn non_append_only_save_still_replaces_transcript() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("session");
        fs::create_dir_all(&dir).unwrap();
        let mut store = FileTranscriptStore::new(&dir);
        let mut base = ContextFile::empty();
        base.items.push(user_message("first"));
        base.items.push(user_message("second"));
        store.save(&base).unwrap();

        let mut memory = store.load().unwrap();
        memory.items.remove(0);
        store.save(&memory).unwrap();

        let mut reopened = FileTranscriptStore::new(&dir);
        assert_eq!(reopened.load().unwrap().items, vec![user_message("second")]);
    }
}

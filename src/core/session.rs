//! Editable transcript persistence: `transcript.json` is the source of truth.
use crate::core::context::ContextFile;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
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
}

impl FileTranscriptStore {
    pub fn new(session_dir: impl Into<PathBuf>) -> Self {
        let dir = session_dir.into();
        let transcript = dir.join("transcript.json");
        Self {
            dir,
            transcript,
            last_good: None,
        }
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
        Ok(transcript)
    }

    fn save(&mut self, transcript: &ContextFile) -> Result<(), String> {
        let bytes = transcript.to_bytes()?;
        write_atomic(&self.transcript_path(), &bytes)?;
        write_atomic(&self.last_good_path(), &bytes)?;
        self.last_good = Some(transcript.clone());
        Ok(())
    }

    fn save_external(&mut self, transcript: &ContextFile) -> Result<(), String> {
        let bytes = transcript.to_bytes()?;
        write_atomic(&self.transcript_path(), &bytes)?;
        Ok(())
    }

    fn write_pending(&mut self, transcript: &ContextFile) -> Result<(), String> {
        let bytes = transcript.to_bytes()?;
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
        self.last_good = Some(restored.clone());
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
}

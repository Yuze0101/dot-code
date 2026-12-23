use crate::config::ContextWindowSource;
use crate::error::HostError;
use crate::home::{ensure_dir, write_atomic, Home};
use chrono::{SecondsFormat, Utc};
use dot_code_core::context::{ContextFile, ContextStore};
use dot_code_core::event::{Event, Usage};
use dot_code_core::provider::ProviderKind;
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub const SESSION_VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionMeta {
    #[serde(default = "default_session_version")]
    pub version: u32,
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub title_user_set: bool,
    #[serde(default)]
    pub title_auto_attempted: bool,
    #[serde(default)]
    pub title_auto_enabled: bool,
    pub cwd: String,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub connection: Option<String>,
    #[serde(default = "default_provider")]
    pub provider: ProviderKind,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub api_base: String,
    #[serde(default)]
    pub api_key_env: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub context_window: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window_source: Option<ContextWindowSource>,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub user_turns: u32,
    #[serde(default)]
    pub usage: Usage,
    #[serde(default)]
    pub cost_usd: Option<f64>,
    #[serde(default)]
    pub last_elapsed_ms: u64,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub progress_updates: Option<bool>,
    #[serde(default)]
    pub no_project: bool,
}

fn default_session_version() -> u32 {
    SESSION_VERSION
}

fn default_provider() -> ProviderKind {
    ProviderKind::Responses
}

impl SessionMeta {
    pub fn new(id: String, cwd: String) -> Self {
        let now = now_string();
        Self {
            version: SESSION_VERSION,
            id,
            title: "New chat".to_string(),
            title_user_set: false,
            title_auto_attempted: false,
            title_auto_enabled: true,
            cwd,
            created_at: now.clone(),
            updated_at: now,
            connection: None,
            provider: ProviderKind::Responses,
            model: String::new(),
            api_base: String::new(),
            api_key_env: None,
            reasoning_effort: None,
            context_window: None,
            context_window_source: None,
            status: "idle".to_string(),
            user_turns: 0,
            usage: Usage::default(),
            cost_usd: None,
            last_elapsed_ms: 0,
            archived: false,
            pinned: false,
            progress_updates: None,
            no_project: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StoredEvent {
    pub seq: u64,
    pub timestamp: String,
    pub event: Event,
}

pub fn now_string() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

pub fn clean_title(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("New chat");
    let title: String = line.chars().take(60).collect();
    if title.is_empty() {
        "New chat".to_string()
    } else {
        title
    }
}

fn is_title_wrapping(character: char) -> bool {
    matches!(
        character,
        '*' | '_' | '`' | '"' | '\'' | '“' | '”' | '‘' | '’' | '「' | '」' | '『' | '』'
    )
}

fn trim_title_punctuation(line: &str) -> &str {
    line.trim().trim_end_matches(['.', '。', '!', '！']).trim()
}

fn strip_title_label(line: &str) -> &str {
    let trimmed = line.trim();
    let rest = if trimmed
        .get(..5)
        .is_some_and(|head| head.eq_ignore_ascii_case("title"))
    {
        &trimmed[5..]
    } else if let Some(rest) = trimmed.strip_prefix("标题") {
        rest
    } else {
        return trimmed;
    };
    let rest = rest.trim_start();
    if let Some(rest) = rest.strip_prefix(':').or_else(|| rest.strip_prefix('：')) {
        rest.trim_start()
    } else {
        trimmed
    }
}

pub fn clean_model_title(reply: &str) -> Option<String> {
    let mut line = reply.lines().map(str::trim).find(|line| !line.is_empty())?;
    for _ in 0..2 {
        line = trim_title_punctuation(line);
        line = line
            .trim_start_matches('#')
            .trim()
            .trim_matches(is_title_wrapping)
            .trim();
        line = strip_title_label(line).trim();
    }
    let title = trim_title_punctuation(line);
    let title: String = title.chars().take(80).collect();
    let title = title.trim().to_string();
    (!title.is_empty()).then_some(title)
}

pub fn new_session_dir(home: &Home) -> Result<(String, PathBuf), HostError> {
    for _ in 0..10 {
        let stamp = Utc::now().format("%Y%m%d-%H%M%S");
        let suffix = &Uuid::new_v4().simple().to_string()[..8];
        let id = format!("{stamp}-{suffix}");
        let dir = home.session_dir(&id);
        if dir.exists() {
            continue;
        }
        ensure_dir(&dir, true)?;
        ensure_dir(&dir.join("outputs"), true)?;
        return Ok((id, dir));
    }
    Err(HostError::message("could not allocate a unique session id"))
}

pub fn save_session(dir: &Path, meta: &SessionMeta) -> Result<(), HostError> {
    ensure_dir(dir, true)?;
    let mut bytes = serde_json::to_vec_pretty(meta)?;
    bytes.push(b'\n');
    write_atomic(&dir.join("session.json"), &bytes, true)?;
    Ok(())
}

pub fn try_load_session(dir: &Path) -> Result<Option<SessionMeta>, HostError> {
    match fs::read_to_string(dir.join("session.json")) {
        Ok(text) => Ok(Some(serde_json::from_str(&text)?)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub fn list_sessions(home: &Home) -> Result<Vec<SessionMeta>, HostError> {
    let dir = home.sessions_dir();
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut sessions = Vec::new();
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        if let Some(mut meta) = try_load_session(&entry.path())? {
            if meta.status == "running" && !SessionLock::is_locked(&entry.path()) {
                meta.status = "interrupted".to_string();
                meta.updated_at = now_string();
                let _ = save_session(&entry.path(), &meta);
            }
            sessions.push(meta);
        }
    }
    sessions.sort_by(|left, right| {
        right
            .updated_at
            .cmp(&left.updated_at)
            .then_with(|| left.id.cmp(&right.id))
    });
    Ok(sessions)
}

pub fn find_session(home: &Home, prefix: &str) -> Result<(SessionMeta, PathBuf), HostError> {
    if prefix.is_empty() {
        return Err(HostError::SessionNotFound(prefix.to_string()));
    }
    let sessions = list_sessions(home)?;
    if let Some(meta) = sessions.iter().find(|meta| meta.id == prefix) {
        let dir = home.session_dir(&meta.id);
        return Ok((meta.clone(), dir));
    }
    let matches: Vec<SessionMeta> = sessions
        .into_iter()
        .filter(|meta| meta.id.starts_with(prefix))
        .collect();
    match matches.len() {
        0 => Err(HostError::SessionNotFound(prefix.to_string())),
        1 => {
            let meta = matches.into_iter().next().expect("one match");
            let dir = home.session_dir(&meta.id);
            Ok((meta, dir))
        }
        _ => Err(HostError::AmbiguousSession(prefix.to_string())),
    }
}

pub fn latest_for_cwd(home: &Home, cwd: &Path) -> Result<(SessionMeta, PathBuf), HostError> {
    let target = canonical_string(cwd);
    let sessions = list_sessions(home)?;
    let meta = sessions
        .into_iter()
        .find(|meta| meta.cwd == target)
        .ok_or_else(|| HostError::message(format!("no earlier session in {}", cwd.display())))?;
    let dir = home.session_dir(&meta.id);
    Ok((meta, dir))
}

pub fn canonical_string(path: &Path) -> String {
    path.canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

pub fn fork_session(
    home: &Home,
    source: &SessionMeta,
) -> Result<(SessionMeta, PathBuf), HostError> {
    let source_dir = home.session_dir(&source.id);
    let _source_lock = SessionLock::acquire(&source_dir, &source.id)?;
    let source = try_load_session(&source_dir)?.unwrap_or_else(|| source.clone());
    let (id, target_dir) = new_session_dir(home)?;
    copy_dir_contents(&source_dir, &target_dir)?;
    ensure_dir(&target_dir.join("outputs"), true)?;
    let mut meta = try_load_session(&target_dir)?.unwrap_or_else(|| source.clone());
    meta.id = id;
    meta.title = format!("{} (fork)", source.title);
    meta.title_auto_enabled = false;
    meta.title_auto_attempted = true;
    meta.created_at = now_string();
    meta.updated_at = meta.created_at.clone();
    meta.status = "idle".to_string();
    meta.archived = false;
    meta.pinned = false;
    save_session(&target_dir, &meta)?;
    Ok((meta, target_dir))
}

pub(crate) fn copy_dir_contents(source: &Path, target: &Path) -> Result<(), HostError> {
    let entries = fs::read_dir(source).map_err(|error| {
        HostError::message(format!("cannot read {}: {error}", source.display()))
    })?;
    for entry in entries {
        let entry = entry.map_err(|error| {
            HostError::message(format!(
                "cannot read an entry in {}: {error}",
                source.display()
            ))
        })?;
        let name = entry.file_name();
        if name == ".lock" {
            continue;
        }
        let file_type = entry.file_type().map_err(|error| {
            HostError::message(format!(
                "cannot inspect {}: {error}",
                entry.path().display()
            ))
        })?;
        let destination = target.join(&name);
        if file_type.is_dir() {
            ensure_dir(&destination, true)?;
            copy_dir_contents(&entry.path(), &destination)?;
        } else if file_type.is_file() {
            fs::copy(entry.path(), &destination).map_err(|error| {
                HostError::message(format!(
                    "cannot copy {} to {}: {error}",
                    entry.path().display(),
                    destination.display()
                ))
            })?;
        }
    }
    Ok(())
}

pub fn remove_session(home: &Home, id: &str) -> Result<(), HostError> {
    if id.is_empty()
        || !id.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '-' || character == '_'
        })
    {
        return Err(HostError::message("invalid session id"));
    }
    let dir = home.session_dir(id);
    let metadata = match fs::symlink_metadata(&dir) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(HostError::SessionNotFound(id.to_string()));
        }
        Err(error) => return Err(error.into()),
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(HostError::message("session path is not a directory"));
    }
    let _lock = SessionLock::acquire(&dir, id)?;
    let trash = home.trash_dir();
    ensure_dir(&trash, true)?;
    let mut target = trash.join(id);
    if target.exists() {
        target = trash.join(format!("{id}-{}", Utc::now().timestamp()));
    }
    if target.exists() {
        target = trash.join(format!(
            "{id}-{}-{}",
            Utc::now().timestamp(),
            &Uuid::new_v4().simple().to_string()[..8]
        ));
    }
    fs::rename(&dir, target)?;
    Ok(())
}

pub fn rename_session(home: &Home, id: &str, title: &str) -> Result<SessionMeta, HostError> {
    if id.is_empty()
        || !id.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '-' || character == '_'
        })
    {
        return Err(HostError::message("invalid session id"));
    }
    let title = title.trim();
    if title.is_empty() {
        return Err(HostError::message("session title cannot be empty"));
    }
    let dir = home.session_dir(id);
    let _lock = SessionLock::acquire(&dir, id)?;
    let mut meta =
        try_load_session(&dir)?.ok_or_else(|| HostError::SessionNotFound(id.to_string()))?;
    meta.title = title.chars().take(120).collect();
    meta.title_user_set = true;
    meta.updated_at = now_string();
    save_session(&dir, &meta)?;
    Ok(meta)
}

pub fn outputs_dir(dir: &Path) -> PathBuf {
    dir.join("outputs")
}

pub struct DiskContextStore {
    context_path: PathBuf,
    last_good_path: PathBuf,
}

impl DiskContextStore {
    pub fn new(dir: &Path) -> Self {
        Self {
            context_path: dir.join("context.json"),
            last_good_path: dir.join("context.last-good.json"),
        }
    }

    pub fn initialize(dir: &Path, context: &ContextFile) -> Result<(), HostError> {
        let mut store = Self::new(dir);
        store.save(context).map_err(HostError::message)?;
        Ok(())
    }

    pub fn reload_or_restore(&mut self) -> Result<(ContextFile, Option<String>), String> {
        match <Self as ContextStore>::reload(self) {
            Ok(context) => Ok((context, None)),
            Err(error) => match <Self as ContextStore>::reload(self) {
                Ok(context) => Ok((context, Some(error))),
                Err(_) => Err(error),
            },
        }
    }
}

impl ContextStore for DiskContextStore {
    fn reload(&mut self) -> Result<ContextFile, String> {
        let loaded = fs::read(&self.context_path)
            .map_err(|error| format!("cannot read {}: {error}", self.context_path.display()))
            .and_then(|bytes| ContextFile::parse(&bytes));
        match loaded {
            Ok(context) => Ok(context),
            Err(error) => {
                let fallback = fs::read(&self.last_good_path)
                    .map_err(|fallback_error| {
                        format!("cannot read last valid context: {fallback_error}")
                    })
                    .and_then(|bytes| ContextFile::parse(&bytes));
                match fallback {
                    Ok(context) => {
                        let bytes = context.to_bytes()?;
                        write_atomic(&self.context_path, &bytes, true)
                            .map_err(|write_error| write_error.to_string())?;
                        Err(format!(
                            "context edit rejected: {error}; restored last valid context"
                        ))
                    }
                    Err(fallback_error) => Err(format!(
                        "context edit rejected: {error}; no valid fallback: {fallback_error}"
                    )),
                }
            }
        }
    }

    fn save(&mut self, context: &ContextFile) -> Result<(), String> {
        let bytes = context.to_bytes()?;
        write_atomic(&self.last_good_path, &bytes, true).map_err(|error| error.to_string())?;
        write_atomic(&self.context_path, &bytes, true).map_err(|error| error.to_string())
    }
}

pub struct SessionLock {
    file: File,
}

impl SessionLock {
    pub fn acquire(dir: &Path, session_id: &str) -> Result<Self, HostError> {
        ensure_dir(dir, true)?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join(".lock"))?;
        FileExt::try_lock_exclusive(&file)
            .map_err(|_| HostError::SessionBusy(session_id.to_string()))?;
        Ok(Self { file })
    }

    pub fn acquire_existing(dir: &Path, session_id: &str) -> Result<Self, HostError> {
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join(".lock"))
            .map_err(|error| {
                if error.kind() == io::ErrorKind::NotFound {
                    HostError::SessionNotFound(session_id.to_string())
                } else {
                    error.into()
                }
            })?;
        FileExt::try_lock_exclusive(&file)
            .map_err(|_| HostError::SessionBusy(session_id.to_string()))?;
        Ok(Self { file })
    }

    pub fn is_locked(dir: &Path) -> bool {
        let path = dir.join(".lock");
        if !path.exists() {
            return false;
        }
        let Ok(file) = OpenOptions::new().read(true).write(true).open(path) else {
            return false;
        };
        match FileExt::try_lock_exclusive(&file) {
            Ok(()) => {
                let _ = FileExt::unlock(&file);
                false
            }
            Err(_) => true,
        }
    }
}

impl Drop for SessionLock {
    fn drop(&mut self) {
        let _ = FileExt::unlock(&self.file);
    }
}

pub struct EventLog {
    file: File,
    seq: u64,
    write_error: Option<String>,
}

impl EventLog {
    pub fn open(dir: &Path) -> Result<Self, HostError> {
        ensure_dir(dir, true)?;
        let path = dir.join("events.jsonl");
        let mut seq = 0_u64;
        let mut needs_newline = false;
        if let Ok(text) = fs::read_to_string(&path) {
            needs_newline = !text.is_empty() && !text.ends_with('\n');
            for line in text.lines().filter(|line| !line.trim().is_empty()) {
                if let Ok(stored) = serde_json::from_str::<StoredEvent>(line) {
                    seq = seq.max(stored.seq);
                }
            }
        }
        let mut file = OpenOptions::new().create(true).append(true).open(path)?;
        if needs_newline {
            file.write_all(b"\n")?;
            file.flush()?;
        }
        Ok(Self {
            file,
            seq,
            write_error: None,
        })
    }

    pub fn append(&mut self, event: Event) -> StoredEvent {
        self.seq += 1;
        let stored = StoredEvent {
            seq: self.seq,
            timestamp: now_string(),
            event,
        };
        if stored.event.is_durable() && self.write_error.is_none() {
            let result = (|| -> io::Result<()> {
                serde_json::to_writer(&mut self.file, &stored).map_err(io::Error::other)?;
                self.file.write_all(b"\n")?;
                self.file.flush()
            })();
            if let Err(error) = result {
                self.write_error = Some(error.to_string());
            }
        }
        stored
    }

    pub fn write_error(&self) -> Option<&str> {
        self.write_error.as_deref()
    }
}

pub fn read_events(dir: &Path) -> Result<Vec<StoredEvent>, HostError> {
    let path = dir.join("events.jsonl");
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut events = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        if let Ok(event) = serde_json::from_str::<StoredEvent>(line) {
            events.push(event);
        }
    }
    Ok(events)
}

pub fn export_markdown(meta: &SessionMeta, events: &[StoredEvent]) -> String {
    let mut output = format!(
        "# {}\n\n- Session: `{}`\n- Working directory: `{}`\n- Model: `{}`\n- Created: {}\n- Updated: {}\n",
        meta.title, meta.id, meta.cwd, meta.model, meta.created_at, meta.updated_at
    );
    for stored in events {
        match &stored.event {
            Event::UserMessage { text, images, .. } => {
                output.push_str(&format!("\n## User\n\n{text}\n"));
                if !images.is_empty() {
                    output.push_str("\nAttached images:\n");
                    for image in images {
                        output.push_str(&format!(
                            "- {} ({} · {} bytes{})\n",
                            image.name,
                            image.mime,
                            image.bytes,
                            if image.resized { " · resized" } else { "" }
                        ));
                    }
                }
            }
            Event::AssistantMessage { text, .. } => {
                output.push_str(&format!("\n## Assistant\n\n{text}\n"));
            }
            Event::ToolFinished {
                status,
                exit_code,
                output_path,
                output_preview,
                ..
            } => {
                output.push_str(&format!(
                    "\n### Bash\n\n- Status: {status}\n- Exit code: {}\n- Output: `{output_path}`\n\n```text\n{output_preview}\n```\n",
                    exit_code.map(|code| code.to_string()).unwrap_or_else(|| "none".to_string())
                ));
            }
            Event::Note { message, .. } => {
                output.push_str(&format!("\n> Note: {message}\n"));
            }
            Event::Error { message, .. } => {
                output.push_str(&format!("\n> Error: {message}\n"));
            }
            _ => {}
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use dot_code_core::context::user_message;

    #[test]
    fn invalid_context_is_restored_from_last_good() {
        let dir = tempfile::tempdir().unwrap();
        let mut context = ContextFile::empty();
        context.items.push(user_message("hello"));
        DiskContextStore::initialize(dir.path(), &context).unwrap();
        fs::write(dir.path().join("context.json"), b"not json").unwrap();
        let mut store = DiskContextStore::new(dir.path());
        let error = store.reload().unwrap_err();
        assert!(error.contains("rejected"), "{error}");
        let restored =
            ContextFile::parse(&fs::read(dir.path().join("context.json")).unwrap()).unwrap();
        assert_eq!(restored, context);
    }

    #[test]
    fn reload_or_restore_keeps_working_after_a_bad_edit() {
        let dir = tempfile::tempdir().unwrap();
        let mut context = ContextFile::empty();
        context.items.push(user_message("hello"));
        DiskContextStore::initialize(dir.path(), &context).unwrap();
        fs::write(dir.path().join("context.json"), b"not json").unwrap();
        let mut store = DiskContextStore::new(dir.path());
        let (restored, warning) = store.reload_or_restore().unwrap();
        assert_eq!(restored, context);
        assert!(warning.unwrap().contains("rejected"));
    }

    #[test]
    fn session_lock_rejects_a_second_handle() {
        let dir = tempfile::tempdir().unwrap();
        let _lock = SessionLock::acquire(dir.path(), "session").unwrap();
        assert!(matches!(
            SessionLock::acquire(dir.path(), "session"),
            Err(HostError::SessionBusy(_))
        ));
    }

    #[test]
    fn truncated_event_tail_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let event = StoredEvent {
            seq: 1,
            timestamp: now_string(),
            event: Event::Note {
                session_id: "session".to_string(),
                message: "kept".to_string(),
                error: false,
            },
        };
        let text = format!(
            "{}\n{{\"seq\":2,\"timestamp\":\"unfinished",
            serde_json::to_string(&event).unwrap()
        );
        fs::write(dir.path().join("events.jsonl"), text).unwrap();
        let events = read_events(dir.path()).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].seq, 1);
    }

    #[test]
    fn events_append_after_a_truncated_tail() {
        let dir = tempfile::tempdir().unwrap();
        let first = StoredEvent {
            seq: 1,
            timestamp: now_string(),
            event: Event::Note {
                session_id: "session".to_string(),
                message: "first".to_string(),
                error: false,
            },
        };
        let text = format!(
            "{}\n{{\"seq\":2,\"timestamp\":",
            serde_json::to_string(&first).unwrap()
        );
        fs::write(dir.path().join("events.jsonl"), text).unwrap();
        let mut log = EventLog::open(dir.path()).unwrap();
        log.append(Event::Note {
            session_id: "session".to_string(),
            message: "second".to_string(),
            error: false,
        });
        drop(log);
        let events = read_events(dir.path()).unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[1].seq, 2);
    }

    #[test]
    fn stale_running_session_is_marked_interrupted() {
        let root = tempfile::tempdir().unwrap();
        let home = Home::at(root.path().to_path_buf());
        let (id, dir) = new_session_dir(&home).unwrap();
        let mut meta = SessionMeta::new(id.clone(), "/work".to_string());
        meta.status = "running".to_string();
        save_session(&dir, &meta).unwrap();
        let sessions = list_sessions(&home).unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].status, "interrupted");
    }

    #[test]
    fn busy_session_rejects_fork_and_remove() {
        let root = tempfile::tempdir().unwrap();
        let home = Home::at(root.path().to_path_buf());
        let (id, dir) = new_session_dir(&home).unwrap();
        let meta = SessionMeta::new(id.clone(), "/work".to_string());
        save_session(&dir, &meta).unwrap();
        let _lock = SessionLock::acquire(&dir, &id).unwrap();
        assert!(SessionLock::is_locked(&dir));
        assert!(matches!(
            fork_session(&home, &meta),
            Err(HostError::SessionBusy(_))
        ));
        assert!(matches!(
            remove_session(&home, &id),
            Err(HostError::SessionBusy(_))
        ));
    }

    #[test]
    fn clean_model_title_strips_wrapping_labels_and_trailing_punctuation() {
        assert_eq!(
            clean_model_title("  **Title: \"Weekly plan\"**  "),
            Some("Weekly plan".to_string())
        );
        assert_eq!(
            clean_model_title("### 标题：项目进度！\nignored"),
            Some("项目进度".to_string())
        );
        assert_eq!(
            clean_model_title("「读书笔记」"),
            Some("读书笔记".to_string())
        );
        assert_eq!(
            clean_model_title("`Rust migration.`"),
            Some("Rust migration".to_string())
        );
        assert_eq!(clean_model_title("\n\n  \n"), None);
        assert_eq!(clean_model_title("Title:"), None);
        let long = "a".repeat(100);
        assert_eq!(clean_model_title(&long).unwrap().chars().count(), 80);
    }

    #[test]
    fn new_sessions_enable_auto_titles_and_legacy_sessions_do_not() {
        let root = tempfile::tempdir().unwrap();
        let home = Home::at(root.path().to_path_buf());
        let (id, dir) = new_session_dir(&home).unwrap();
        let meta = SessionMeta::new(id, "/work".to_string());
        assert!(meta.title_auto_enabled);
        assert!(!meta.title_auto_attempted);
        assert!(!meta.title_user_set);
        fs::write(
            dir.join("session.json"),
            r#"{"id":"legacy","title":"Old","cwd":"/work","created_at":"","updated_at":""}"#,
        )
        .unwrap();
        let legacy = try_load_session(&dir).unwrap().unwrap();
        assert!(!legacy.title_auto_enabled);
        assert!(!legacy.title_auto_attempted);
        assert!(!legacy.title_user_set);
    }

    #[test]
    fn manual_rename_locks_title_and_fork_disables_auto_titles() {
        let root = tempfile::tempdir().unwrap();
        let home = Home::at(root.path().to_path_buf());
        let (id, dir) = new_session_dir(&home).unwrap();
        let meta = SessionMeta::new(id.clone(), "/work".to_string());
        save_session(&dir, &meta).unwrap();
        let renamed = rename_session(&home, &id, "Mine").unwrap();
        assert_eq!(renamed.title, "Mine");
        assert!(renamed.title_user_set);
        let (forked, _) = fork_session(&home, &renamed).unwrap();
        assert_eq!(forked.title, "Mine (fork)");
        assert!(!forked.title_auto_enabled);
        assert!(forked.title_auto_attempted);
        assert!(forked.title_user_set);
    }

    #[test]
    fn removed_session_is_moved_to_trash() {
        let root = tempfile::tempdir().unwrap();
        let home = Home::at(root.path().to_path_buf());
        let (id, dir) = new_session_dir(&home).unwrap();
        let meta = SessionMeta::new(id.clone(), "/work".to_string());
        save_session(&dir, &meta).unwrap();
        remove_session(&home, &id).unwrap();
        assert!(!dir.exists());
        assert!(home.trash_dir().join(&id).is_dir());
        assert!(list_sessions(&home).unwrap().is_empty());
    }
}

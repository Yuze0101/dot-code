use crate::core::agent::{Agent, AgentConfig, AgentEvent, TurnOutcome};
use crate::core::cancel::CancelToken;
use crate::core::code_mode::CodeModeRuntime;
use crate::core::images::PreparedImage;
use crate::core::session::{FileTranscriptStore, TranscriptStore, write_atomic};
use crate::host::code_modes::select_modes_from_runtime;
use crate::host::provider;
use crate::host::{Config, Home};
use crate::peering::{PeerSession, now_ms};
use anyhow::{Context, Result, bail};
use fs2::FileExt as _;
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionMeta {
    pub id: String,
    pub title: String,
    pub cwd: String,
    /// Optional human/agent-readable peer name.
    #[serde(default)]
    pub name: Option<String>,
    /// Optional peer role description.
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub created_at_ms: u64,
    #[serde(default)]
    pub updated_at_ms: u64,
    /// "auto" or one code mode ID.
    #[serde(default = "default_tool")]
    pub tool: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    /// User-set context window override; replaces the model window in the meter and UI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window_override: Option<u64>,
    #[serde(default)]
    pub turns: u32,
    #[serde(default)]
    pub calls: u64,
    #[serde(default)]
    pub archived: bool,
    /// True until the first turn fills an auto-generated title (or user renames).
    #[serde(default)]
    pub title_auto: bool,
    /// Runtime-only: a hosted session has a turn in flight. Never persisted.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub running: bool,
}

fn default_tool() -> String {
    "auto".to_string()
}

pub struct Session {
    pub meta: SessionMeta,
    pub dir: PathBuf,
    pub store: FileTranscriptStore,
    _lock: File,
}

fn validate_session_id(id: &str) -> Result<()> {
    if id.is_empty()
        || !id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
    {
        bail!("Invalid session id");
    }
    Ok(())
}

fn meta_path(dir: &Path) -> PathBuf {
    dir.join("meta.json")
}

/// Take the exclusive per-session file lock.
///
/// `flock` belongs to the open file description. A concurrent `Command::spawn`
/// in this multi-threaded process forks and inherits open descriptors until
/// exec closes them (`O_CLOEXEC`), so a lock can transiently report
/// `EWOULDBLOCK` right after a session was closed by another thread. Retry
/// briefly before declaring the session owned by another process.
fn acquire_session_lock(lock: &File, message: &str) -> Result<()> {
    const RETRY_WINDOW: std::time::Duration = std::time::Duration::from_millis(200);
    const RETRY_STEP: std::time::Duration = std::time::Duration::from_millis(5);
    let deadline = std::time::Instant::now() + RETRY_WINDOW;
    loop {
        match lock.try_lock_exclusive() {
            Ok(()) => return Ok(()),
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock
                    || error.raw_os_error() == Some(11) =>
            {
                if std::time::Instant::now() >= deadline {
                    return Err(anyhow::anyhow!("{message}"));
                }
                std::thread::sleep(RETRY_STEP);
            }
            Err(error) => return Err(error.into()),
        }
    }
}

impl Session {
    pub fn create(
        home: &Home,
        cwd: &Path,
        title: Option<&str>,
        tool: Option<&str>,
        model: Option<&str>,
    ) -> Result<Self> {
        home.ensure()?;
        let cwd = std::fs::canonicalize(cwd)
            .with_context(|| format!("Workspace not found: {}", cwd.display()))?;
        if !cwd.is_dir() {
            bail!("Workspace is not a directory: {}", cwd.display());
        }
        let id = uuid::Uuid::new_v4().to_string();
        let dir = home.session_dir(&id);
        std::fs::create_dir_all(&dir)?;
        let lock = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(dir.join(".lock"))?;
        acquire_session_lock(&lock, &format!("Session {id} is already open"))?;
        let now = now_ms();
        let explicit_title = title
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .map(ToString::to_string);
        let title_auto = explicit_title.is_none();
        let title = explicit_title.unwrap_or_else(|| {
            cwd.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("New session")
                .to_string()
        });
        let meta = SessionMeta {
            id: id.clone(),
            title,
            cwd: cwd.to_string_lossy().into_owned(),
            name: None,
            role: None,
            created_at_ms: now,
            updated_at_ms: now,
            tool: tool.unwrap_or("auto").to_string(),
            model: model.map(ToString::to_string),
            reasoning_effort: None,
            context_window_override: None,
            turns: 0,
            calls: 0,
            archived: false,
            title_auto,
            running: false,
        };
        let mut store = FileTranscriptStore::new(&dir);
        store.load().map_err(anyhow::Error::msg)?;
        let session = Self {
            meta,
            dir,
            store,
            _lock: lock,
        };
        session.save_meta()?;
        session.journal(serde_json::json!({
            "event": "session_created",
            "id": session.meta.id,
            "cwd": session.meta.cwd,
            "tool": session.meta.tool,
        }));
        Ok(session)
    }

    /// Resume an existing never-used session for the same workspace, or create one.
    pub fn open_or_create_for_workspace(
        home: &Home,
        cwd: &Path,
        title: Option<&str>,
        tool: Option<&str>,
        model: Option<&str>,
    ) -> Result<Self> {
        let canonical = std::fs::canonicalize(cwd)
            .with_context(|| format!("Workspace not found: {}", cwd.display()))?;
        if !canonical.is_dir() {
            bail!("Workspace is not a directory: {}", canonical.display());
        }
        for meta in reusable_empty_sessions(home, &canonical)? {
            if let Ok(session) = Session::open(home, &meta.id) {
                return Ok(session);
            }
        }
        Self::create(home, &canonical, title, tool, model)
    }

    pub fn open(home: &Home, id: &str) -> Result<Self> {
        validate_session_id(id)?;
        let dir = home.session_dir(id);
        let text = std::fs::read_to_string(meta_path(&dir))
            .with_context(|| format!("Unknown session {id}"))?;
        let mut meta: SessionMeta = serde_json::from_str(&text)?;
        if meta.tool.is_empty() {
            meta.tool = default_tool();
        }
        let lock = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(dir.join(".lock"))?;
        acquire_session_lock(
            &lock,
            &format!("Session {id} is already open in another process"),
        )?;
        let store = FileTranscriptStore::new(&dir);
        Ok(Self {
            meta,
            dir,
            store,
            _lock: lock,
        })
    }

    pub fn save_meta(&self) -> Result<()> {
        // `updated_at_ms` is the last user-activity timestamp, bumped when a
        // turn starts. Metadata-only writes (rename/model/effort/archive/turn
        // bookkeeping) must not reshuffle the session list.
        let meta = self.meta.clone();
        let mut bytes = serde_json::to_vec_pretty(&meta)?;
        bytes.push(b'\n');
        write_atomic(&meta_path(&self.dir), &bytes).map_err(anyhow::Error::msg)
    }

    pub fn set_title(&mut self, title: &str) -> Result<()> {
        let title = title.trim();
        if title.is_empty() {
            bail!("Title cannot be empty");
        }
        self.meta.title = title.to_string();
        self.meta.title_auto = false;
        self.save_meta()
    }

    pub fn set_identity(&mut self, name: Option<&str>, role: Option<&str>) -> Result<()> {
        if let Some(name) = name {
            let name = name.trim();
            self.meta.name = if name.is_empty() {
                None
            } else {
                Some(name.to_string())
            };
        }
        if let Some(role) = role {
            let role = role.trim();
            self.meta.role = if role.is_empty() {
                None
            } else {
                Some(role.to_string())
            };
        }
        self.save_meta()
    }

    pub fn set_model(&mut self, model: Option<&str>) -> Result<()> {
        self.meta.model = model
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string);
        self.save_meta()
    }

    pub fn set_reasoning_effort(&mut self, effort: Option<&str>) -> Result<()> {
        self.meta.reasoning_effort = effort
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string);
        // An explicit user effort change overrides any model-managed knob file.
        let _ = std::fs::remove_file(self.dir.join("effort"));
        self.save_meta()
    }

    pub fn set_tool(&mut self, tool: &str) -> Result<()> {
        self.meta.tool = tool.to_string();
        self.save_meta()
    }

    pub fn set_context_window_override(&mut self, window: Option<u64>) -> Result<()> {
        self.meta.context_window_override = window;
        self.save_meta()
    }

    pub fn set_archived(&mut self, archived: bool) -> Result<()> {
        self.meta.archived = archived;
        self.save_meta()
    }

    /// Archive or unarchive a saved session by opening it (takes its lock).
    pub fn set_archived_by_id(home: &Home, id: &str, archived: bool) -> Result<SessionMeta> {
        let mut session = Session::open(home, id)?;
        session.set_archived(archived)?;
        Ok(session.meta.clone())
    }

    pub fn journal(&self, entry: serde_json::Value) {
        self.store.append_journal(&entry);
    }

    pub fn list(home: &Home) -> Result<Vec<SessionMeta>> {
        let mut sessions = Vec::new();
        let dir = home.sessions_dir();
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(sessions),
            Err(error) => return Err(error.into()),
        };
        for entry in entries.flatten() {
            let meta_file = entry.path().join("meta.json");
            let Ok(text) = std::fs::read_to_string(&meta_file) else {
                continue;
            };
            if let Ok(meta) = serde_json::from_str::<SessionMeta>(&text) {
                sessions.push(meta);
            }
        }
        sessions.sort_by(|a, b| {
            b.updated_at_ms
                .cmp(&a.updated_at_ms)
                .then_with(|| b.created_at_ms.cmp(&a.created_at_ms))
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(sessions)
    }

    pub fn remove(home: &Home, id: &str) -> Result<()> {
        validate_session_id(id)?;
        let dir = home.session_dir(id);
        if !dir.is_dir() {
            bail!("Unknown session {id}");
        }
        std::fs::remove_dir_all(&dir)
            .with_context(|| format!("Cannot remove {}", dir.display()))?;
        // A deleted session must not remain as a peer/member in any workspace.
        let _ = crate::peering::remove_member(home.root(), id);
        Ok(())
    }

    pub fn title_from_meta(&self) -> String {
        self.meta.title.clone()
    }

    pub fn runtime(&self, extra_dirs: &[PathBuf]) -> Result<CodeModeRuntime> {
        let modes = crate::host::available_modes(extra_dirs);
        CodeModeRuntime::new(&self.meta.cwd, &self.dir, modes.manifests)
            .with_context(|| format!("Cannot create code mode runtime for {}", self.meta.id))
    }

    pub fn open_peer(&self, home: &Home) -> Result<PeerSession> {
        PeerSession::open_with_identity(
            home.root(),
            Path::new(&self.meta.cwd),
            &self.dir,
            &self.meta.id,
            self.meta.name.as_deref(),
            self.meta.role.as_deref(),
        )
    }

    pub fn run_turn(
        &mut self,
        home: &Home,
        runtime: &mut CodeModeRuntime,
        mut peer: Option<&mut PeerSession>,
        config: &Config,
        model_override: Option<&str>,
        user_text: &str,
        images: &[PreparedImage],
        cancel: &CancelToken,
        steer: Option<&crate::core::steer::SteerQueue>,
        queue: Option<&crate::core::steer::SteerQueue>,
        emit: &mut dyn FnMut(AgentEvent),
    ) -> std::result::Result<TurnOutcome, String> {
        let _ = home;
        self.meta.updated_at_ms = now_ms();
        if let Err(error) = self.save_meta() {
            self.journal(serde_json::json!({
                "event": "meta_save_failed",
                "error": error.to_string(),
            }));
        }
        if self.meta.turns == 0 && self.meta.title_auto {
            let title = if cancel.is_cancelled() {
                provider::fallback_session_title(user_text)
            } else {
                provider::generate_session_title(
                    config,
                    &self.meta,
                    model_override,
                    user_text,
                    cancel,
                )
                .unwrap_or_else(|_| provider::fallback_session_title(user_text))
            };
            self.meta.title = title;
            self.meta.title_auto = false;
            if let Err(error) = self.save_meta() {
                self.journal(serde_json::json!({
                    "event": "meta_save_failed",
                    "error": error.to_string(),
                }));
            }
            self.journal(serde_json::json!({
                "event": "session_title",
                "title": self.meta.title,
            }));
        }
        let setup = (|| -> std::result::Result<AgentConfig, String> {
            let connection = provider::resolve_connection(config, &self.meta, model_override)?;
            let (tools, auto) = select_modes_from_runtime(
                runtime,
                Some(&self.meta.tool),
                config.auto_providers.as_deref(),
            )?;
            let mut agent_config = AgentConfig::new(connection, tools, auto);
            agent_config.context_window_override = self.meta.context_window_override;
            Ok(agent_config)
        })();
        let result = match setup {
            Ok(agent_config) => match Agent::new(&mut self.store, runtime, agent_config) {
                Ok(mut agent) => agent.run_turn(
                    user_text,
                    images,
                    cancel,
                    steer,
                    queue,
                    peer.as_deref_mut(),
                    emit,
                ),
                Err(error) => Err(error),
            },
            Err(error) => Err(error),
        };
        self.meta.turns = self.meta.turns.saturating_add(1);
        if let Ok(outcome) = &result {
            self.meta.calls = self.meta.calls.saturating_add(outcome.tool_calls as u64);
        }
        if let Err(error) = self.save_meta() {
            self.journal(serde_json::json!({
                "event": "meta_save_failed",
                "error": error.to_string(),
            }));
        }
        match &result {
            Ok(outcome) => self.journal(serde_json::json!({
                "event": "turn_finished",
                "status": if outcome.cancelled { "cancelled" } else { "completed" },
                "steps": outcome.steps,
                "input_tokens": outcome.usage.input_tokens,
                "output_tokens": outcome.usage.output_tokens,
                "cached_tokens": outcome.usage.cached_tokens,
            })),
            Err(error) => self.journal(serde_json::json!({
                "event": "turn_error",
                "error": error,
            })),
        }
        result
    }
}

/// Sessions that can be reused instead of creating another empty one for the
/// same workspace: unarchived, never had a turn or tool call, and an empty
/// transcript. Newest first. This is the single empty-session reuse rule shared
/// by the in-process TUI/CLI path and the daemon host.
pub fn reusable_empty_sessions(home: &Home, cwd: &Path) -> Result<Vec<SessionMeta>> {
    let canonical = std::fs::canonicalize(cwd)
        .with_context(|| format!("Workspace not found: {}", cwd.display()))?;
    if !canonical.is_dir() {
        bail!("Workspace is not a directory: {}", canonical.display());
    }
    let cwd_text = canonical.to_string_lossy().into_owned();
    let mut sessions = Vec::new();
    for meta in Session::list(home)? {
        if meta.archived || meta.cwd != cwd_text || meta.turns != 0 || meta.calls != 0 {
            continue;
        }
        if !transcript_is_empty(&home.session_dir(&meta.id)) {
            continue;
        }
        sessions.push(meta);
    }
    Ok(sessions)
}

/// True when a session has no transcript file yet or its transcript has no
/// items. Used to decide whether a persisted session is still an empty draft.
pub fn transcript_is_empty(session_dir: &Path) -> bool {
    let transcript = session_dir.join("transcript.json");
    let Ok(text) = std::fs::read_to_string(&transcript) else {
        return true;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return false;
    };
    value
        .get("items")
        .and_then(serde_json::Value::as_array)
        .map(|items| items.is_empty())
        .unwrap_or(true)
}

pub fn resolve_session_id(home: &Home, value: &str) -> Result<String> {
    let sessions = Session::list(home)?;
    if let Some(meta) = sessions.iter().find(|meta| meta.id == value) {
        return Ok(meta.id.clone());
    }
    let matches: Vec<&SessionMeta> = sessions
        .iter()
        .filter(|meta| meta.id.starts_with(value))
        .collect();
    match matches.as_slice() {
        [single] => Ok(single.id.clone()),
        [] => bail!("Unknown session {value}"),
        _ => bail!("Ambiguous session prefix {value}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_or_create_for_workspace_reuses_empty_session() {
        let home_dir = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let home = Home::at(home_dir.path());
        let first =
            Session::open_or_create_for_workspace(&home, work.path(), None, Some("bash"), None)
                .unwrap();
        let id = first.meta.id.clone();
        drop(first);
        let second =
            Session::open_or_create_for_workspace(&home, work.path(), None, None, None).unwrap();
        assert_eq!(second.meta.id, id);
        assert_eq!(second.meta.tool, "bash");
    }

    #[test]
    fn open_or_create_for_workspace_creates_new_when_used_or_other_workspace() {
        let home_dir = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let home = Home::at(home_dir.path());
        let first =
            Session::open_or_create_for_workspace(&home, work.path(), None, None, None).unwrap();
        let first_id = first.meta.id.clone();
        drop(first);

        let other_session =
            Session::open_or_create_for_workspace(&home, other.path(), None, None, None).unwrap();
        assert_ne!(other_session.meta.id, first_id);
        drop(other_session);

        let mut used = Session::open(&home, &first_id).unwrap();
        used.meta.turns = 1;
        used.save_meta().unwrap();
        drop(used);

        let next =
            Session::open_or_create_for_workspace(&home, work.path(), None, None, None).unwrap();
        assert_ne!(next.meta.id, first_id);
    }

    #[test]
    fn reusable_empty_sessions_only_lists_unarchived_empty_workspace_sessions() {
        let home_dir = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let home = Home::at(home_dir.path());

        let empty = Session::create(&home, work.path(), None, None, None).unwrap();
        let empty_id = empty.meta.id.clone();
        drop(empty);

        // A session in another workspace is not reusable here.
        let elsewhere = Session::create(&home, other.path(), None, None, None).unwrap();
        let elsewhere_id = elsewhere.meta.id.clone();
        drop(elsewhere);

        // An archived empty session is not reusable.
        let archived = Session::create(&home, work.path(), None, None, None).unwrap();
        let archived_id = archived.meta.id.clone();
        drop(archived);
        Session::set_archived_by_id(&home, &archived_id, true).unwrap();

        // A session with a real transcript item is not reusable.
        let used = Session::create(&home, work.path(), None, None, None).unwrap();
        let used_id = used.meta.id.clone();
        std::fs::write(
            used.dir.join("transcript.json"),
            r#"{"version":1,"items":[{"role":"user","content":"hi"}]}"#,
        )
        .unwrap();
        drop(used);

        let reusable = reusable_empty_sessions(&home, work.path()).unwrap();
        assert_eq!(
            reusable
                .iter()
                .map(|meta| meta.id.as_str())
                .collect::<Vec<_>>(),
            vec![empty_id.as_str()]
        );
        assert!(
            !reusable
                .iter()
                .any(|meta| meta.id == elsewhere_id || meta.id == used_id)
        );
    }

    #[test]
    fn open_or_create_for_workspace_reuses_an_empty_session_without_transcript_file() {
        // A persisted session with no transcript.json yet is still empty and
        // reusable (draft sessions created by old builds may look like this).
        let home_dir = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let home = Home::at(home_dir.path());
        let first =
            Session::open_or_create_for_workspace(&home, work.path(), None, None, None).unwrap();
        let id = first.meta.id.clone();
        drop(first);
        let second =
            Session::open_or_create_for_workspace(&home, work.path(), None, None, None).unwrap();
        assert_eq!(second.meta.id, id);
    }

    #[test]
    fn context_window_override_defaults_for_old_meta_and_persists() {
        let meta: SessionMeta =
            serde_json::from_str(r#"{"id":"s","title":"t","cwd":"/tmp","tool":"auto"}"#).unwrap();
        assert_eq!(meta.context_window_override, None);

        let home_dir = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let home = Home::at(home_dir.path());
        let mut session = Session::create(&home, work.path(), None, None, None).unwrap();
        session
            .set_context_window_override(Some(200 * 1024))
            .unwrap();
        let id = session.meta.id.clone();
        drop(session);
        let reopened = Session::open(&home, &id).unwrap();
        assert_eq!(reopened.meta.context_window_override, Some(204_800));
    }
}

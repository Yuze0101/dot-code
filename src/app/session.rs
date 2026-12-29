//! Session lifecycle, deferred settings and persisted defaults.
use crate::host::session::resolve_session_id;
use crate::host::{Config, Home, Session, SessionMeta};
use crate::runtime::Handle;
use std::path::{Path, PathBuf};

pub fn list(home: &Home) -> Vec<SessionMeta> {
    Session::list(home).unwrap_or_default()
}

pub fn try_list(home: &Home) -> Result<Vec<SessionMeta>, String> {
    Session::list(home).map_err(|error| error.to_string())
}

/// Read a saved session's metadata without taking its lock.
pub fn meta(home: &Home, id: &str) -> Result<SessionMeta, String> {
    let path = home.session_dir(id).join("meta.json");
    let text =
        std::fs::read_to_string(&path).map_err(|error| format!("Unknown session {id}: {error}"))?;
    serde_json::from_str(&text).map_err(|error| error.to_string())
}

#[derive(Clone, Debug)]
pub struct SessionOverview {
    pub meta: SessionMeta,
    pub dir: PathBuf,
    pub transcript_path: PathBuf,
    pub items: usize,
}

/// Structured metadata + transcript location/count for `sessions show`.
pub fn overview(home: &Home, id: &str) -> Result<SessionOverview, String> {
    let meta = meta(home, id)?;
    let dir = home.session_dir(id);
    let transcript_path = dir.join("transcript.json");
    let items = std::fs::read_to_string(&transcript_path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|value| {
            value
                .get("items")
                .and_then(serde_json::Value::as_array)
                .map(Vec::len)
        })
        .unwrap_or(0);
    Ok(SessionOverview {
        meta,
        dir,
        transcript_path,
        items,
    })
}

/// Read `transcript.json` bytes, optionally writing them to `output`.
pub fn export_transcript(home: &Home, id: &str, output: Option<&Path>) -> Result<Vec<u8>, String> {
    let path = home.session_dir(id).join("transcript.json");
    let bytes = std::fs::read(&path).map_err(|error| error.to_string())?;
    if let Some(output) = output {
        std::fs::write(output, &bytes).map_err(|error| error.to_string())?;
    }
    Ok(bytes)
}

pub fn resolve_id(home: &Home, value: &str) -> Result<String, String> {
    resolve_session_id(home, value).map_err(|error| error.to_string())
}

pub fn open(home: &Home, id: &str) -> Result<Session, String> {
    Session::open(home, id).map_err(|error| error.to_string())
}

pub fn open_prefix(home: &Home, value: &str) -> Result<Session, String> {
    let id = resolve_id(home, value)?;
    open(home, &id)
}

pub fn reusable_empty_sessions(home: &Home, cwd: &Path) -> Result<Vec<SessionMeta>, String> {
    crate::host::session::reusable_empty_sessions(home, cwd).map_err(|error| error.to_string())
}

pub fn open_or_create(
    home: &Home,
    cwd: &Path,
    title: Option<&str>,
    tool: Option<&str>,
    model: Option<&str>,
) -> Result<Session, String> {
    Session::open_or_create_for_workspace(home, cwd, title, tool, model)
        .map_err(|error| error.to_string())
}

/// Reuse an empty session for the workspace or create one, applying launch
/// overrides, and assemble its runtime handle. Shared by all frontends.
pub fn open_or_create_configured(
    home: &Home,
    cwd: &Path,
    extra_dirs: &[PathBuf],
    spec: &SessionSpec<'_>,
    context_window: Option<u64>,
) -> Result<Handle, String> {
    let mut session = Session::open_or_create_for_workspace(
        home,
        cwd,
        spec.title,
        spec.tool,
        spec.model,
    )
    .map_err(|error| error.to_string())?;
    configure(&mut session, spec)?;
    if let Some(window) = context_window {
        set_context_window(&mut session, Some(window))?;
    }
    build_handle(home, extra_dirs, session)
}

pub fn create(
    home: &Home,
    cwd: &Path,
    title: Option<&str>,
    tool: Option<&str>,
    model: Option<&str>,
    effort: Option<&str>,
) -> Result<Session, String> {
    let mut session =
        Session::create(home, cwd, title, tool, model).map_err(|error| error.to_string())?;
    if let Some(effort) = effort {
        set_effort(&mut session, Some(effort))?;
    }
    Ok(session)
}

/// Assemble the runtime handle a frontend needs to run turns for a session.
pub fn build_handle(
    home: &Home,
    extra_dirs: &[PathBuf],
    session: Session,
) -> Result<Handle, String> {
    let runtime = session
        .runtime(extra_dirs)
        .map_err(|error| format!("cannot start runtime: {error}"))?;
    let peer = session
        .open_peer(home)
        .map_err(|error| format!("cannot join peers: {error}"))?;
    Ok(Handle {
        session,
        runtime,
        peer,
    })
}

pub fn open_handle(home: &Home, extra_dirs: &[PathBuf], id: &str) -> Result<Handle, String> {
    let session = open(home, id)?;
    build_handle(home, extra_dirs, session)
}

pub fn open_prefix_handle(
    home: &Home,
    extra_dirs: &[PathBuf],
    value: &str,
) -> Result<Handle, String> {
    let session = open_prefix(home, value)?;
    build_handle(home, extra_dirs, session)
}

pub fn remove(home: &Home, id: &str) -> Result<(), String> {
    Session::remove(home, id).map_err(|error| error.to_string())
}

pub fn rename(session: &mut Session, title: &str) -> Result<(), String> {
    session.set_title(title).map_err(|error| error.to_string())
}

pub fn rename_saved(home: &Home, id: &str, title: &str) -> Result<(), String> {
    let mut session = open(home, id)?;
    rename(&mut session, title)
}

pub fn set_identity(
    session: &mut Session,
    name: Option<&str>,
    role: Option<&str>,
) -> Result<(), String> {
    session
        .set_identity(name, role)
        .map_err(|error| error.to_string())
}

pub fn set_model(session: &mut Session, model: Option<&str>) -> Result<(), String> {
    session.set_model(model).map_err(|error| error.to_string())
}

pub fn set_effort(session: &mut Session, effort: Option<&str>) -> Result<(), String> {
    session
        .set_reasoning_effort(effort)
        .map_err(|error| error.to_string())
}

pub fn set_tool(session: &mut Session, tool: &str) -> Result<(), String> {
    session.set_tool(tool).map_err(|error| error.to_string())
}

pub fn set_context_window(session: &mut Session, window: Option<u64>) -> Result<(), String> {
    session
        .set_context_window_override(window)
        .map_err(|error| error.to_string())?;
    session.journal(serde_json::json!({
        "event": "context_window_override",
        "window": window,
    }));
    Ok(())
}

pub fn clear_effort_file(session_dir: &Path) {
    let _ = std::fs::remove_file(session_dir.join("effort"));
}

pub fn archive_current(session: &mut Session, archived: bool) -> Result<(), String> {
    session
        .set_archived(archived)
        .map_err(|error| error.to_string())
}

pub fn archive_saved(home: &Home, id: &str, archived: bool) -> Result<(), String> {
    let mut session = open(home, id)?;
    archive_current(&mut session, archived)
}

/// Apply explicit CLI/ACP launch overrides to a session before opening its handle.
#[derive(Clone, Debug, Default)]
pub struct SessionSpec<'a> {
    pub title: Option<&'a str>,
    pub tool: Option<&'a str>,
    pub model: Option<&'a str>,
    pub effort: Option<&'a str>,
    pub name: Option<&'a str>,
    pub role: Option<&'a str>,
}

pub fn configure(session: &mut Session, spec: &SessionSpec<'_>) -> Result<(), String> {
    if let Some(title) = spec.title {
        rename(session, title)?;
    }
    if let Some(tool) = spec.tool {
        set_tool(session, tool)?;
    }
    if let Some(model) = spec.model {
        set_model(session, Some(model))?;
    }
    if spec.name.is_some() || spec.role.is_some() {
        set_identity(session, spec.name, spec.role)?;
    }
    if let Some(effort) = spec.effort {
        set_effort(session, Some(effort))?;
    }
    Ok(())
}

/// Create a session with overrides and assemble its runtime handle.
pub fn create_configured(
    home: &Home,
    cwd: &Path,
    extra_dirs: &[PathBuf],
    spec: &SessionSpec<'_>,
) -> Result<Handle, String> {
    let mut session = Session::create(home, cwd, spec.title, spec.tool, spec.model)
        .map_err(|error| error.to_string())?;
    configure(&mut session, spec)?;
    build_handle(home, extra_dirs, session)
}

/// Validate and apply an ACP-style config option (`model` / `effort`).
pub fn set_config_option(
    session: &mut Session,
    config: &Config,
    config_id: &str,
    value: &str,
) -> Result<(), String> {
    match config_id {
        "model" => {
            let models = crate::app::models::list_models(config)?;
            if !models.iter().any(|model| model.id == value)
                && session.meta.model.as_deref() != Some(value)
            {
                return Err(format!("Unknown model {value}"));
            }
            set_model(session, Some(value))
        }
        "effort" => {
            let allowed = ["auto", "low", "medium", "high", "xhigh", "max", "ultra"];
            if !allowed.contains(&value) {
                return Err(format!("Unsupported effort {value}"));
            }
            let effort = if value == "auto" { None } else { Some(value) };
            set_effort(session, effort)
        }
        _ => Err(format!("Unknown config option {config_id}")),
    }
}

pub fn save_default_model(home: &Home, config: &Config, model: &str) -> Result<Config, String> {
    let mut config = config.clone();
    config.default_model = Some(model.to_string());
    config.save(home).map_err(|error| error.to_string())?;
    Ok(config)
}

pub fn save_default_effort(
    home: &Home,
    config: &Config,
    effort: Option<&str>,
) -> Result<Config, String> {
    let mut config = config.clone();
    config.reasoning_effort = effort.map(ToString::to_string);
    config.save(home).map_err(|error| error.to_string())?;
    Ok(config)
}

/// Resolve display identity for a live session (profile overrides metadata).
pub fn identity(session: &Session) -> (Option<String>, Option<String>) {
    let profile = crate::peering::read_profile(&session.dir);
    (
        profile.name.or_else(|| session.meta.name.clone()),
        profile.role.or_else(|| session.meta.role.clone()),
    )
}

/// Resolve display identity for a saved session without opening its lock.
pub fn saved_identity(home: &Home, meta: &SessionMeta) -> (Option<String>, Option<String>) {
    let profile = crate::peering::read_profile(&home.session_dir(&meta.id));
    (
        profile.name.or_else(|| meta.name.clone()),
        profile.role.or_else(|| meta.role.clone()),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingSetting {
    Model,
    Effort,
    Tool,
    Window,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingApplyError {
    pub setting: PendingSetting,
    pub message: String,
}

/// Settings requested while a turn owns the `Handle`; applied when it returns.
#[derive(Clone, Debug, Default)]
pub struct PendingSessionSettings {
    pub model: Option<Option<String>>,
    pub effort: Option<Option<String>>,
    pub tool: Option<String>,
    pub window: Option<Option<u64>>,
}

impl PendingSessionSettings {
    pub fn is_empty(&self) -> bool {
        self.model.is_none()
            && self.effort.is_none()
            && self.tool.is_none()
            && self.window.is_none()
    }

    /// Apply every deferred setting to the session that just returned from a
    /// turn thread. Each setting is consumed whether it succeeds or fails.
    pub fn apply(&mut self, session: &mut Session) -> Vec<PendingApplyError> {
        let mut errors = Vec::new();
        if let Some(model) = self.model.take()
            && let Err(message) = set_model(session, model.as_deref())
        {
            errors.push(PendingApplyError {
                setting: PendingSetting::Model,
                message,
            });
        }
        if let Some(effort) = self.effort.take()
            && let Err(message) = set_effort(session, effort.as_deref())
        {
            errors.push(PendingApplyError {
                setting: PendingSetting::Effort,
                message,
            });
        }
        if let Some(tool) = self.tool.take()
            && let Err(message) = set_tool(session, &tool)
        {
            errors.push(PendingApplyError {
                setting: PendingSetting::Tool,
                message,
            });
        }
        if let Some(window) = self.window.take()
            && let Err(message) = set_context_window(session, window)
        {
            errors.push(PendingApplyError {
                setting: PendingSetting::Window,
                message,
            });
        }
        errors
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_settings_apply_to_the_session_that_returns_from_a_turn() {
        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path().join("home"));
        let work = temp.path().join("work");
        std::fs::create_dir_all(&work).unwrap();
        let mut session = Session::create(&home, &work, None, Some("bash"), None).unwrap();
        let mut pending = PendingSessionSettings {
            model: Some(Some("test-model".into())),
            effort: Some(Some("high".into())),
            tool: Some("javascript".into()),
            window: Some(Some(200_000)),
            ..Default::default()
        };
        let errors = pending.apply(&mut session);
        assert!(errors.is_empty(), "unexpected pending errors: {errors:?}");
        assert!(pending.is_empty());
        assert_eq!(session.meta.model.as_deref(), Some("test-model"));
        assert_eq!(session.meta.reasoning_effort.as_deref(), Some("high"));
        assert_eq!(session.meta.tool, "javascript");
        assert_eq!(session.meta.context_window_override, Some(200_000));
    }
}

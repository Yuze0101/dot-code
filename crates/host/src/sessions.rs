use crate::attachment::{self, ImageInfo};
use crate::changes;
use crate::config::Config;
use crate::error::HostError;
use crate::files::{self, ContextChunk, OutputChunk};
use crate::home::{ensure_dir, write_atomic};
use crate::host::{Host, TraceOptions, TraceReport};
use crate::revert::{self, RevertPreview};
use crate::rewind::{self, RewindOutcome, RewindPreview};
use crate::session_store::{
    canonical_string, copy_dir_contents, export_markdown, find_session, fork_session,
    list_sessions, new_session_dir, now_string, outputs_dir, read_events, remove_session,
    rename_session, save_session, try_load_session, DiskContextStore, EventLog, SessionLock,
    SessionMeta, StoredEvent,
};
use crate::trace;
use dot_code_core::context::ContextFile;
use dot_code_core::event::{
    ApprovalRequest, ApprovalResolution, Event, Plan, QuestionRequest, QuestionResponse, TaskList,
    Usage,
};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

fn copy_workspace_tree(source: &Path, destination: &Path) -> Result<(), HostError> {
    ensure_dir(destination, true)?;
    let result = copy_workspace_entries(source, destination);
    if result.is_err() {
        let _ = fs::remove_dir_all(destination);
    }
    result
}

fn copy_workspace_entries(source: &Path, destination: &Path) -> Result<(), HostError> {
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
        if name == ".git" {
            continue;
        }
        let file_type = entry.file_type().map_err(|error| {
            HostError::message(format!(
                "cannot inspect {}: {error}",
                entry.path().display()
            ))
        })?;
        let from = entry.path();
        let to = destination.join(&name);
        if file_type.is_dir() {
            ensure_dir(&to, true)?;
            copy_workspace_entries(&from, &to)?;
        } else if file_type.is_file() {
            fs::copy(&from, &to).map_err(|error| {
                HostError::message(format!(
                    "cannot copy {} to {}: {error}",
                    from.display(),
                    to.display()
                ))
            })?;
        } else if file_type.is_symlink() {
            copy_workspace_symlink(&from, &to)?;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn copy_workspace_symlink(source: &Path, destination: &Path) -> Result<(), HostError> {
    let target = fs::read_link(source).map_err(|error| {
        HostError::message(format!("cannot read link {}: {error}", source.display()))
    })?;
    std::os::unix::fs::symlink(&target, destination).map_err(|error| {
        HostError::message(format!(
            "cannot copy link {} to {}: {error}",
            source.display(),
            destination.display()
        ))
    })
}

#[cfg(target_os = "windows")]
fn copy_workspace_symlink(source: &Path, destination: &Path) -> Result<(), HostError> {
    let target = fs::read_link(source).map_err(|error| {
        HostError::message(format!("cannot read link {}: {error}", source.display()))
    })?;
    let result = match fs::metadata(source) {
        Ok(metadata) if metadata.is_dir() => {
            std::os::windows::fs::symlink_dir(&target, destination)
        }
        _ => std::os::windows::fs::symlink_file(&target, destination),
    };
    result.map_err(|error| {
        HostError::message(format!(
            "cannot copy link {} to {}: {error}",
            source.display(),
            destination.display()
        ))
    })
}

impl Host {
    pub fn sessions(&self) -> Result<Vec<SessionMeta>, HostError> {
        let config = Config::load(&self.home)?;
        let mut sessions = list_sessions(&self.home)?;
        for meta in &mut sessions {
            if self.refresh_session_window(&config, meta) {
                let dir = self.home.session_dir(&meta.id);
                if let Ok(_lock) = SessionLock::acquire_existing(&dir, &meta.id) {
                    let _ = save_session(&dir, meta);
                }
            }
        }
        Ok(sessions)
    }

    pub fn archive_session(&self, id: &str) -> Result<SessionMeta, HostError> {
        self.set_session_archived(id, true)
    }

    pub fn restore_session(&self, id: &str) -> Result<SessionMeta, HostError> {
        self.set_session_archived(id, false)
    }

    pub fn set_session_pinned(&self, id: &str, pinned: bool) -> Result<SessionMeta, HostError> {
        let (meta, dir) = find_session(&self.home, id)?;
        let _lock = SessionLock::acquire(&dir, &meta.id)?;
        let mut meta = try_load_session(&dir)?.unwrap_or(meta);
        meta.pinned = pinned;
        save_session(&dir, &meta)?;
        Ok(meta)
    }

    fn set_session_archived(&self, id: &str, archived: bool) -> Result<SessionMeta, HostError> {
        let (meta, dir) = find_session(&self.home, id)?;
        let _lock = SessionLock::acquire(&dir, &meta.id)?;
        let mut meta = try_load_session(&dir)?.unwrap_or(meta);
        meta.archived = archived;
        save_session(&dir, &meta)?;
        Ok(meta)
    }

    pub fn workspace_dir(&self, id: &str) -> PathBuf {
        self.home.workspace_dir(id)
    }

    pub fn is_workspace_dir(&self, cwd: &Path) -> bool {
        let workspaces = self.home.workspaces_dir();
        let workspaces = workspaces.canonicalize().unwrap_or(workspaces);
        let cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
        cwd.starts_with(&workspaces)
    }

    pub fn create_session(&self, cwd: &Path) -> Result<SessionMeta, HostError> {
        if cwd.as_os_str().is_empty() {
            return self.create_session_without_project();
        }
        if !cwd.is_dir() {
            return Err(HostError::message(format!(
                "working directory not found: {}",
                cwd.display()
            )));
        }
        let cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
        if self.is_workspace_dir(&cwd) {
            return Err(HostError::message(
                "workspace directories cannot be added as projects",
            ));
        }
        self.create_session_record(canonical_string(&cwd), true)
    }

    pub fn create_session_without_project(&self) -> Result<SessionMeta, HostError> {
        let (id, dir) = new_session_dir(&self.home)?;
        let workspace = self.home.workspace_dir(&id);
        ensure_dir(&workspace, true)?;
        let cwd = workspace.canonicalize().unwrap_or(workspace);
        self.create_session_record_in(id, dir, canonical_string(&cwd), true)
    }

    fn create_session_record(&self, cwd: String, remember: bool) -> Result<SessionMeta, HostError> {
        let (id, dir) = new_session_dir(&self.home)?;
        let meta = self.create_session_record_in(id, dir, cwd, false)?;
        if remember {
            let mut config = Config::load(&self.home)?;
            config.remember_dir(&meta.cwd);
            config.save(&self.home)?;
        }
        Ok(meta)
    }

    fn create_session_record_in(
        &self,
        id: String,
        dir: PathBuf,
        cwd: String,
        no_project: bool,
    ) -> Result<SessionMeta, HostError> {
        let config = Config::load(&self.home)?;
        let mut meta = SessionMeta::new(id, cwd);
        meta.no_project = no_project;
        if let Some((name, connection)) = config.select_default() {
            meta.reasoning_effort = self.clamp_reasoning_effort(
                Some(&name),
                &connection.model,
                connection.reasoning_effort.as_deref(),
            );
            let (context_window, context_window_source) =
                self.resolve_connection_window(Some(&name), &connection);
            meta.context_window = context_window;
            meta.context_window_source = context_window_source;
            meta.connection = Some(name);
            meta.provider = connection.provider;
            meta.model = connection.model;
            meta.api_base = connection.api_base;
            meta.api_key_env = connection.api_key_env;
        }
        DiskContextStore::initialize(&dir, &ContextFile::empty())?;
        save_session(&dir, &meta)?;
        Ok(meta)
    }

    pub fn export_session(&self, id: &str) -> Result<String, HostError> {
        let (meta, dir) = find_session(&self.home, id)?;
        let _lock = SessionLock::acquire(&dir, &meta.id)?;
        let meta = try_load_session(&dir)?.unwrap_or(meta);
        let events = read_events(&dir)?;
        Ok(export_markdown(&meta, &events))
    }

    pub fn remove_session(&self, id: &str) -> Result<(), HostError> {
        let (meta, _) = find_session(&self.home, id)?;
        remove_session(&self.home, &meta.id)
    }

    pub fn fork_session(&self, id: &str) -> Result<SessionMeta, HostError> {
        let (meta, _) = find_session(&self.home, id)?;
        let (mut forked, dir) = fork_session(&self.home, &meta)?;
        if meta.no_project || self.is_workspace_dir(Path::new(&meta.cwd)) {
            let workspace = self.home.workspace_dir(&forked.id);
            ensure_dir(&workspace, true)?;
            forked.no_project = true;
            forked.cwd = canonical_string(&workspace);
            save_session(&dir, &forked)?;
        }
        Ok(forked)
    }

    pub fn promote_workspace(
        &self,
        session_id: &str,
        destination: &str,
        move_files: bool,
    ) -> Result<(String, bool), HostError> {
        let sessions = list_sessions(&self.home)?;
        let meta = sessions
            .iter()
            .find(|meta| meta.id == session_id)
            .ok_or_else(|| HostError::SessionNotFound(session_id.to_string()))?;
        if !meta.no_project && !self.is_workspace_dir(Path::new(&meta.cwd)) {
            return Err(HostError::message(
                "Only No project workspaces can be moved to a project.",
            ));
        }
        let source = Path::new(&meta.cwd)
            .canonicalize()
            .map_err(|error| HostError::message(format!("workspace is unavailable: {error}")))?;
        if !source.is_dir() || !self.is_workspace_dir(&source) {
            return Err(HostError::message(
                "Only No project workspaces can be moved to a project.",
            ));
        }
        let raw = destination.trim();
        if raw.is_empty() || raw.chars().any(char::is_control) {
            return Err(HostError::message("Choose an absolute destination path."));
        }
        let destination = PathBuf::from(raw);
        if !destination.is_absolute() {
            return Err(HostError::message("Choose an absolute destination path."));
        }
        let parent = destination
            .parent()
            .ok_or_else(|| HostError::message("The destination's parent folder does not exist."))?;
        if !parent.is_dir() {
            return Err(HostError::message(
                "The destination's parent folder does not exist.",
            ));
        }
        if fs::symlink_metadata(&destination).is_ok() {
            return Err(HostError::message(
                "The destination already exists. Choose a new name; nothing was overwritten.",
            ));
        }
        let parent = parent
            .canonicalize()
            .map_err(|_| HostError::message("The destination's parent folder does not exist."))?;
        let file_name = destination
            .file_name()
            .ok_or_else(|| HostError::message("Choose an absolute destination path."))?;
        let destination = parent.join(file_name);
        if destination == source || destination.starts_with(&source) {
            return Err(HostError::message(
                "Choose a destination outside the source.",
            ));
        }
        if self.is_workspace_dir(&destination) {
            return Err(HostError::message(
                "workspace directories cannot be added as projects",
            ));
        }
        if move_files {
            if source.join(".git").is_file() {
                return Err(HostError::message(
                    "This is a linked worktree. Manage its location in Git instead.",
                ));
            }
            let session_refs = sessions
                .iter()
                .filter(|meta| {
                    Path::new(&meta.cwd)
                        .canonicalize()
                        .is_ok_and(|cwd| cwd == source)
                })
                .count();
            let trash_refs = self
                .list_trash()?
                .into_iter()
                .filter(|entry| {
                    Path::new(&entry.cwd)
                        .canonicalize()
                        .is_ok_and(|cwd| cwd == source)
                })
                .count();
            if session_refs + trash_refs != 1 {
                return Err(HostError::message(
                    "This workspace is shared with another conversation or Trash entry. Copy it instead, so the other conversation keeps its files.",
                ));
            }
            if fs::rename(&source, &destination).is_err() {
                copy_workspace_tree(&source, &destination)?;
                if fs::remove_dir_all(&source).is_err() {
                    let _ = fs::remove_dir_all(&destination);
                    return Err(HostError::message(format!(
                        "failed to move the workspace to {}",
                        destination.display()
                    )));
                }
            }
            ensure_dir(&source, true)?;
        } else {
            copy_workspace_tree(&source, &destination)?;
        }
        let project = self.remember_dir(&destination)?;
        Ok((project.cwd, !move_files))
    }

    pub fn rename_session(&self, id: &str, title: &str) -> Result<SessionMeta, HostError> {
        let (meta, _) = find_session(&self.home, id)?;
        rename_session(&self.home, &meta.id, title)
    }

    pub fn events(&self, id: &str) -> Result<Vec<StoredEvent>, HostError> {
        let (_, dir) = find_session(&self.home, id)?;
        read_events(&dir)
    }

    pub fn request_approval(
        &self,
        id: &str,
        request: ApprovalRequest,
    ) -> Result<StoredEvent, HostError> {
        request.validate().map_err(HostError::message)?;
        self.append_session_event(id, |meta, events| {
            if events.iter().any(|stored| {
                matches!(
                    &stored.event,
                    Event::ApprovalRequested { request: existing, .. }
                        if existing.id == request.id
                )
            }) {
                return Err(HostError::message(format!(
                    "duplicate approval request: {}",
                    request.id
                )));
            }
            Ok(Event::ApprovalRequested {
                session_id: meta.id.clone(),
                request,
            })
        })
    }

    pub fn resolve_approval(
        &self,
        id: &str,
        resolution: ApprovalResolution,
    ) -> Result<StoredEvent, HostError> {
        if let Some(stored) = self.interactions.resolve_approval(id, &resolution)? {
            return Ok(stored);
        }
        self.append_session_event(id, |meta, events| {
            let request = events
                .iter()
                .find_map(|stored| match &stored.event {
                    Event::ApprovalRequested { request, .. }
                        if request.id == resolution.request_id =>
                    {
                        Some(request)
                    }
                    _ => None,
                })
                .ok_or_else(|| {
                    HostError::message(format!(
                        "unknown approval request: {}",
                        resolution.request_id
                    ))
                })?;
            if events.iter().any(|stored| {
                matches!(
                    &stored.event,
                    Event::ApprovalResolved { resolution: existing, .. }
                        if existing.request_id == resolution.request_id
                )
            }) {
                return Err(HostError::message(format!(
                    "approval request {} is already resolved",
                    resolution.request_id
                )));
            }
            request
                .validate_resolution(&resolution)
                .map_err(HostError::message)?;
            Ok(Event::ApprovalResolved {
                session_id: meta.id.clone(),
                resolution,
            })
        })
    }

    pub fn request_question(
        &self,
        id: &str,
        request: QuestionRequest,
    ) -> Result<StoredEvent, HostError> {
        request.validate().map_err(HostError::message)?;
        self.append_session_event(id, |meta, events| {
            if events.iter().any(|stored| {
                matches!(
                    &stored.event,
                    Event::QuestionRequested { request: existing, .. }
                        if existing.id == request.id
                )
            }) {
                return Err(HostError::message(format!(
                    "duplicate question request: {}",
                    request.id
                )));
            }
            Ok(Event::QuestionRequested {
                session_id: meta.id.clone(),
                request,
            })
        })
    }

    pub fn resolve_question(
        &self,
        id: &str,
        response: QuestionResponse,
    ) -> Result<StoredEvent, HostError> {
        if let Some(stored) = self.interactions.resolve_question(id, &response)? {
            return Ok(stored);
        }
        self.append_session_event(id, |meta, events| {
            let request = events
                .iter()
                .find_map(|stored| match &stored.event {
                    Event::QuestionRequested { request, .. }
                        if request.id == response.request_id =>
                    {
                        Some(request)
                    }
                    _ => None,
                })
                .ok_or_else(|| {
                    HostError::message(format!("unknown question request: {}", response.request_id))
                })?;
            if events.iter().any(|stored| {
                matches!(
                    &stored.event,
                    Event::QuestionResolved { response: existing, .. }
                        if existing.request_id == response.request_id
                )
            }) {
                return Err(HostError::message(format!(
                    "question request {} is already resolved",
                    response.request_id
                )));
            }
            request
                .validate_response(&response)
                .map_err(HostError::message)?;
            Ok(Event::QuestionResolved {
                session_id: meta.id.clone(),
                response,
            })
        })
    }

    pub fn update_tasks(&self, id: &str, tasks: TaskList) -> Result<StoredEvent, HostError> {
        tasks.validate().map_err(HostError::message)?;
        self.append_session_event(id, |meta, _| {
            Ok(Event::TasksUpdated {
                session_id: meta.id.clone(),
                tasks,
            })
        })
    }

    pub fn update_plan(&self, id: &str, plan: Plan) -> Result<StoredEvent, HostError> {
        plan.validate().map_err(HostError::message)?;
        self.append_session_event(id, |meta, events| {
            let previous = events.iter().rev().find_map(|stored| match &stored.event {
                Event::PlanUpdated { plan: existing, .. } if existing.id == plan.id => {
                    Some(existing)
                }
                _ => None,
            });
            if let Some(previous) = previous {
                if plan.revision.number <= previous.revision.number {
                    return Err(HostError::message(format!(
                        "plan {} revision {} must be greater than revision {}",
                        plan.id, plan.revision.number, previous.revision.number
                    )));
                }
            }
            Ok(Event::PlanUpdated {
                session_id: meta.id.clone(),
                plan,
            })
        })
    }

    fn append_session_event(
        &self,
        id: &str,
        build: impl FnOnce(&SessionMeta, &[StoredEvent]) -> Result<Event, HostError>,
    ) -> Result<StoredEvent, HostError> {
        let (mut meta, dir) = find_session(&self.home, id)?;
        let _lock = SessionLock::acquire(&dir, &meta.id)?;
        let events = read_events(&dir)?;
        let event = build(&meta, &events)?;
        let mut log = EventLog::open(&dir)?;
        let stored = log.append(event);
        if let Some(error) = log.write_error() {
            return Err(HostError::message(format!(
                "failed to write the session event log: {error}"
            )));
        }
        meta.updated_at = now_string();
        save_session(&dir, &meta)?;
        Ok(stored)
    }

    pub fn read_output(
        &self,
        path: &Path,
        offset: u64,
        limit: usize,
    ) -> Result<OutputChunk, HostError> {
        let path = self.session_output_path(path)?;
        files::read_chunk(&path, offset, limit, false)
    }

    pub fn open_output(&self, path: &Path) -> Result<(), HostError> {
        let path = self.session_output_path(path)?;
        let mut command = files::open_command(&path);
        let status = command
            .status()
            .map_err(|error| HostError::message(format!("failed to open output file: {error}")))?;
        if status.success() {
            Ok(())
        } else {
            Err(HostError::message("failed to open output file"))
        }
    }

    pub fn read_patch(
        &self,
        id: &str,
        step: u32,
        offset: u64,
        limit: usize,
    ) -> Result<OutputChunk, HostError> {
        let (_, dir) = find_session(&self.home, id)?;
        let path = files::checked_patch_path(&dir, step)?;
        files::read_chunk(&path, offset, limit, true)
    }

    pub fn open_patch(&self, id: &str, step: u32) -> Result<(), HostError> {
        let (_, dir) = find_session(&self.home, id)?;
        let path = files::checked_patch_path(&dir, step)?;
        let mut command = files::open_command(&path);
        let status = command
            .status()
            .map_err(|error| HostError::message(format!("failed to open patch file: {error}")))?;
        if status.success() {
            Ok(())
        } else {
            Err(HostError::message("failed to open patch file"))
        }
    }

    pub fn read_context(
        &self,
        id: &str,
        offset: u64,
        limit: usize,
    ) -> Result<ContextChunk, HostError> {
        let (_, dir) = find_session(&self.home, id)?;
        let root = dir.canonicalize().map_err(|error| {
            HostError::message(format!("session directory is unavailable: {error}"))
        })?;
        let real = root
            .join("context.json")
            .canonicalize()
            .map_err(|error| HostError::message(format!("context file is unavailable: {error}")))?;
        if real.parent() != Some(root.as_path()) || !real.is_file() {
            return Err(HostError::message("invalid context file path"));
        }
        let chunk = files::read_chunk(&real, offset, limit, false)?;
        Ok(ContextChunk {
            path: real.display().to_string(),
            text: chunk.text,
            next_offset: chunk.next_offset,
            eof: chunk.eof,
            size: chunk.size,
        })
    }

    pub fn inspect_image(&self, path: &Path) -> Result<ImageInfo, HostError> {
        Ok(attachment::prepare(path, dot_code_core::images::MAX_OUTPUT_BYTES)?.info)
    }

    fn session_output_path(&self, path: &Path) -> Result<PathBuf, HostError> {
        let root = self.home.sessions_dir().canonicalize()?;
        let real = path
            .canonicalize()
            .map_err(|error| HostError::message(format!("output file is unavailable: {error}")))?;
        let relative = real
            .strip_prefix(&root)
            .map_err(|_| HostError::message("output path is outside the session store"))?;
        let mut parts = relative.components();
        let Some(std::path::Component::Normal(_)) = parts.next() else {
            return Err(HostError::message("invalid session output path"));
        };
        let Some(std::path::Component::Normal(outputs)) = parts.next() else {
            return Err(HostError::message("invalid session output path"));
        };
        if outputs != "outputs" || parts.next().is_none() {
            return Err(HostError::message("invalid session output path"));
        }
        if !real.is_file() {
            return Err(HostError::message("session output is not a file"));
        }
        Ok(real)
    }

    pub fn revert_step(&self, id: &str, step: u32) -> Result<(), HostError> {
        let (meta, dir) = find_session(&self.home, id)?;
        let _lock = SessionLock::acquire(&dir, &meta.id)?;
        let patch = changes::patch_file(&dir.join("changes"), step);
        if !patch.is_file() {
            return Err(HostError::message(format!(
                "step {step} has no recorded changes"
            )));
        }
        let root = changes::apply_root(Path::new(&meta.cwd))
            .ok_or_else(|| HostError::message("the session working directory is unavailable"))?;
        changes::apply_reverse(&root, &patch).map_err(HostError::message)?;
        let mut log = EventLog::open(&dir)?;
        log.append(Event::Note {
            session_id: meta.id.clone(),
            message: format!("reverted step {step}"),
            error: false,
        });
        Ok(())
    }

    pub fn preview_revert(&self, id: &str, step: u32) -> Result<RevertPreview, HostError> {
        let (meta, dir) = find_session(&self.home, id)?;
        let patch = changes::patch_file(&dir.join("changes"), step);
        if !patch.is_file() {
            return Err(HostError::message(format!(
                "step {step} has no recorded changes"
            )));
        }
        let root = changes::apply_root(Path::new(&meta.cwd))
            .ok_or_else(|| HostError::message("the session working directory is unavailable"))?;
        revert::preview(&meta.id, step, &root, &patch)
    }

    pub fn preview_rewind_to_checkpoint(
        &self,
        id: &str,
        checkpoint_id: &str,
    ) -> Result<RewindPreview, HostError> {
        rewind::preview(self, id, checkpoint_id)
    }

    pub fn rewind_to_checkpoint(
        &self,
        id: &str,
        checkpoint_id: &str,
        overwrite_confirmed: bool,
    ) -> Result<RewindOutcome, HostError> {
        self.rewind_to_checkpoint_mode(id, checkpoint_id, overwrite_confirmed, true)
    }

    pub fn rewind_to_checkpoint_mode(
        &self,
        id: &str,
        checkpoint_id: &str,
        overwrite_confirmed: bool,
        revert_files: bool,
    ) -> Result<RewindOutcome, HostError> {
        rewind::rewind_to_checkpoint_mode(
            self,
            id,
            checkpoint_id,
            overwrite_confirmed,
            revert_files,
        )
    }

    pub fn rewind_to_turn(
        &self,
        id: &str,
        turn: u32,
        overwrite_confirmed: bool,
    ) -> Result<RewindOutcome, HostError> {
        self.rewind_to_turn_mode(id, turn, overwrite_confirmed, true)
    }

    pub fn rewind_to_turn_mode(
        &self,
        id: &str,
        turn: u32,
        overwrite_confirmed: bool,
        revert_files: bool,
    ) -> Result<RewindOutcome, HostError> {
        rewind::rewind_to_turn_mode(self, id, turn, overwrite_confirmed, revert_files)
    }

    pub fn put_back_rewind(&self, id: &str) -> Result<rewind::PutBackOutcome, HostError> {
        rewind::put_back(self, id)
    }

    pub fn revert_files(&self, id: &str, paths: Vec<String>) -> Result<Vec<String>, HostError> {
        rewind::revert_files(self, id, paths)
    }

    pub fn branch_session(
        &self,
        session_id: &str,
        turn: u32,
        name: Option<String>,
    ) -> Result<SessionMeta, HostError> {
        if turn == 0 {
            return Err(HostError::message("turn must be at least 1"));
        }
        let (source_meta, source_dir) = find_session(&self.home, session_id)?;
        let _lock = SessionLock::acquire(&source_dir, &source_meta.id)?;
        let source = try_load_session(&source_dir)?.unwrap_or(source_meta);
        let events = read_events(&source_dir)?;
        let mut included = Vec::new();
        let mut seen_user_turns = 0_u32;
        let mut found_turn = false;
        for stored in events.iter().cloned() {
            let (effective_turn, is_user) = match &stored.event {
                Event::UserMessage {
                    turn: Some(value), ..
                } => (Some(*value), true),
                Event::UserMessage { turn: None, .. } => {
                    seen_user_turns += 1;
                    (Some(seen_user_turns), true)
                }
                Event::TurnStarted { turn, .. } => (Some(*turn), false),
                Event::CheckpointCreated { checkpoint, .. } => (Some(checkpoint.turn), false),
                Event::RewindApplied { turn, .. } => (Some(*turn), false),
                _ => (None, false),
            };
            if let Some(value) = effective_turn {
                if value > turn {
                    break;
                }
                if value == turn {
                    found_turn = true;
                }
                if is_user && value > seen_user_turns {
                    seen_user_turns = value;
                }
            }
            included.push(stored);
        }
        if !found_turn {
            return Err(HostError::message(format!(
                "turn {turn} not found in session {}",
                source.id
            )));
        }
        let restored_context = next_turn_context(&source_dir, &events, turn)
            .or_else(|| {
                fs::read(source_dir.join("context.json"))
                    .ok()
                    .and_then(|bytes| ContextFile::parse(&bytes).ok())
            })
            .ok_or_else(|| HostError::message("the session context is unavailable"))?;
        let (new_id, target_dir) = new_session_dir(&self.home)?;
        copy_dir_contents(&source_dir.join("outputs"), &outputs_dir(&target_dir)).map_err(
            |error| HostError::message(format!("failed to copy session outputs: {error}")),
        )?;
        if source_dir.join("changes").is_dir() {
            ensure_dir(&target_dir.join("changes"), true)?;
            copy_dir_contents(&source_dir.join("changes"), &target_dir.join("changes")).map_err(
                |error| HostError::message(format!("failed to copy session changes: {error}")),
            )?;
        }
        for stored in &included {
            if let Event::CheckpointCreated { checkpoint, .. } = &stored.event {
                if let Some(relative) = checkpoint.context_path.as_deref() {
                    let source_file = source_dir.join(relative);
                    if source_file.is_file() {
                        let target_file = target_dir.join(relative);
                        if let Some(parent) = target_file.parent() {
                            ensure_dir(parent, true)?;
                        }
                        fs::copy(&source_file, &target_file).map_err(|error| {
                            HostError::message(format!(
                                "failed to copy checkpoint context {}: {error}",
                                source_file.display()
                            ))
                        })?;
                    }
                }
            }
        }
        DiskContextStore::initialize(&target_dir, &restored_context).map_err(|error| {
            HostError::message(format!("failed to write branch context: {error}"))
        })?;
        let title = match name
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(value) => value.chars().take(120).collect(),
            None => format!("{} (branch)", source.title),
        };
        let mut meta = source.clone();
        meta.id = new_id.clone();
        meta.title = title.clone();
        meta.created_at = now_string();
        meta.updated_at = meta.created_at.clone();
        meta.status = "idle".to_string();
        meta.archived = false;
        meta.pinned = false;
        let mut usage = Usage::default();
        let mut cost_usd: Option<f64> = None;
        let mut last_elapsed_ms = 0_u64;
        let mut user_turns = 0_u32;
        for stored in &included {
            match &stored.event {
                Event::UserMessage { .. } => user_turns += 1,
                Event::TurnFinished {
                    usage: turn_usage,
                    cost_usd: turn_cost,
                    elapsed_ms,
                    ..
                } => {
                    usage.add_assign(*turn_usage);
                    if let Some(cost) = turn_cost {
                        cost_usd = Some(cost_usd.unwrap_or(0.0) + cost);
                    }
                    last_elapsed_ms = *elapsed_ms;
                }
                _ => {}
            }
        }
        meta.user_turns = user_turns;
        meta.usage = usage;
        meta.cost_usd = cost_usd;
        meta.last_elapsed_ms = last_elapsed_ms;
        let mut event_bytes = Vec::new();
        for (index, stored) in included.iter().enumerate() {
            let mut value = serde_json::to_value(&stored.event)?;
            if let Some(object) = value.as_object_mut() {
                object.insert("session_id".to_string(), Value::String(new_id.clone()));
                if object.get("type").and_then(Value::as_str) == Some("session") {
                    object.insert("title".to_string(), Value::String(title.clone()));
                    object.insert("cwd".to_string(), Value::String(meta.cwd.clone()));
                }
            }
            let event: Event = serde_json::from_value(value)?;
            let rewritten = StoredEvent {
                seq: (index as u64) + 1,
                timestamp: stored.timestamp.clone(),
                event,
            };
            serde_json::to_writer(&mut event_bytes, &rewritten)?;
            event_bytes.push(b'\n');
        }
        write_atomic(&target_dir.join("events.jsonl"), &event_bytes, true)?;
        save_session(&target_dir, &meta)?;
        Ok(meta)
    }

    pub fn trace(&self, options: &TraceOptions) -> Result<TraceReport, HostError> {
        let (meta, _) =
            if let Some(session) = options.session.as_deref().filter(|value| !value.is_empty()) {
                find_session(&self.home, session)?
            } else {
                let mut sessions = list_sessions(&self.home)?;
                if sessions.is_empty() {
                    return Err(HostError::message("no sessions found"));
                }
                let meta = sessions.remove(0);
                let dir = self.home.session_dir(&meta.id);
                (meta, dir)
            };
        let session_dir = self.home.session_dir(&meta.id);
        let _lock = SessionLock::acquire(&session_dir, &meta.id)?;
        let dir = self.home.trace_dir().join(&meta.id);
        let entries = trace::read_index(&dir)?;
        if entries.is_empty() {
            return Ok(TraceReport {
                session_id: meta.id,
                text: "No model calls were traced for this session.\n".to_string(),
                verified: true,
            });
        }
        let mut verified = true;
        let mut text = String::new();
        if options.verify {
            let problems = trace::verify(&dir)?;
            if problems.is_empty() {
                text.push_str("Trace verification passed.\n");
            } else {
                verified = false;
                text.push_str("Trace verification failed:\n");
                for problem in problems {
                    text.push_str(&format!("- {problem}\n"));
                }
            }
        }
        if options.request {
            for entry in &entries {
                let request = trace::read_request(&dir, entry)?;
                text.push_str(&format!(
                    "## call {}\n```json\n{}\n```\n",
                    entry.seq,
                    serde_json::to_string_pretty(&request)?
                ));
            }
        } else {
            for entry in &entries {
                text.push_str(&trace::render_entry(entry));
            }
        }
        Ok(TraceReport {
            session_id: meta.id,
            text,
            verified,
        })
    }
}

fn next_turn_context(source_dir: &Path, events: &[StoredEvent], turn: u32) -> Option<ContextFile> {
    let relative = events.iter().find_map(|stored| {
        if let Event::CheckpointCreated { checkpoint, .. } = &stored.event {
            if checkpoint.turn == turn + 1 {
                checkpoint.context_path.clone()
            } else {
                None
            }
        } else {
            None
        }
    })?;
    let bytes = fs::read(source_dir.join(relative)).ok()?;
    ContextFile::parse(&bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinning_persists_across_reload_and_keeps_updated_at() {
        let home_root = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let host = Host::at(home_root.path().to_path_buf()).unwrap();
        let created = host.create_session(work.path()).unwrap();
        assert!(!created.pinned);
        let pinned = host.set_session_pinned(&created.id, true).unwrap();
        assert!(pinned.pinned);
        assert_eq!(pinned.updated_at, created.updated_at);
        let reloaded = Host::at(home_root.path().to_path_buf()).unwrap();
        let meta = reloaded
            .sessions()
            .unwrap()
            .into_iter()
            .find(|meta| meta.id == created.id)
            .unwrap();
        assert!(meta.pinned);
        let unpinned = reloaded.set_session_pinned(&created.id, false).unwrap();
        assert!(!unpinned.pinned);
        let meta = Host::at(home_root.path().to_path_buf())
            .unwrap()
            .sessions()
            .unwrap()
            .into_iter()
            .find(|meta| meta.id == created.id)
            .unwrap();
        assert!(!meta.pinned);
    }

    #[test]
    fn projectless_sessions_keep_persistent_workspaces_out_of_projects() {
        let home_root = tempfile::tempdir().unwrap();
        let host = Host::at(home_root.path().to_path_buf()).unwrap();
        let created = host.create_session_without_project().unwrap();
        assert!(created.no_project);
        let workspace = home_root.path().join("workspaces").join(&created.id);
        assert_eq!(
            Path::new(&created.cwd),
            workspace.canonicalize().unwrap().as_path()
        );
        assert!(workspace.is_dir());
        assert!(host.recent_dirs().unwrap().is_empty());
        assert!(host.remember_dir(&workspace).is_err());
        assert!(host.create_session(&workspace).is_err());
        assert!(host
            .sessions()
            .unwrap()
            .iter()
            .any(|meta| meta.id == created.id && meta.no_project));

        fs::write(workspace.join("note.txt"), "keep").unwrap();
        let forked = host.fork_session(&created.id).unwrap();
        assert!(forked.no_project);
        assert_ne!(forked.cwd, created.cwd);
        assert!(Path::new(&forked.cwd).is_dir());

        host.remove_session(&created.id).unwrap();
        assert!(workspace.join("note.txt").is_file());
        assert!(host
            .sessions()
            .unwrap()
            .iter()
            .all(|meta| meta.id != created.id));

        let empty = host.create_session(Path::new("")).unwrap();
        assert!(empty.no_project);
        assert!(Path::new(&empty.cwd).is_dir());
    }

    #[test]
    fn promote_workspace_copies_then_moves_only_unshared_projectless_workspaces() {
        let home_root = tempfile::tempdir().unwrap();
        let destinations = tempfile::tempdir().unwrap();
        let host = Host::at(home_root.path().to_path_buf()).unwrap();
        let created = host.create_session_without_project().unwrap();
        let source = PathBuf::from(&created.cwd);
        fs::write(source.join("note.txt"), "hello").unwrap();
        fs::write(source.join(".gitignore"), "target\n").unwrap();
        fs::create_dir_all(source.join(".git")).unwrap();
        fs::write(source.join(".git").join("config"), "[core]\n").unwrap();
        fs::create_dir_all(source.join("src")).unwrap();
        fs::write(source.join("src").join("main.rs"), "fn main() {}\n").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("note.txt", source.join("link.txt")).unwrap();

        let copy_dest = destinations.path().join("copy-project");
        let (copied, original_kept) = host
            .promote_workspace(&created.id, &copy_dest.display().to_string(), false)
            .unwrap();
        assert!(original_kept);
        assert_eq!(Path::new(&copied), copy_dest.canonicalize().unwrap());
        assert_eq!(
            fs::read_to_string(copy_dest.join("note.txt")).unwrap(),
            "hello"
        );
        assert_eq!(
            fs::read_to_string(copy_dest.join("src").join("main.rs")).unwrap(),
            "fn main() {}\n"
        );
        assert!(!copy_dest.join(".git").exists());
        assert!(copy_dest.join(".gitignore").is_file());
        #[cfg(unix)]
        assert!(fs::symlink_metadata(copy_dest.join("link.txt"))
            .unwrap()
            .file_type()
            .is_symlink());
        assert!(source.join("note.txt").is_file());
        assert!(host
            .recent_dirs()
            .unwrap()
            .iter()
            .any(|dir| Path::new(dir).ends_with("copy-project")));
        assert!(host
            .promote_workspace(&created.id, &copy_dest.display().to_string(), false)
            .is_err());
        assert!(host
            .promote_workspace(&created.id, "relative-project", false)
            .is_err());
        assert!(host
            .promote_workspace(
                &created.id,
                &destinations
                    .path()
                    .join("missing")
                    .join("x")
                    .display()
                    .to_string(),
                false,
            )
            .is_err());
        assert!(host
            .promote_workspace(
                &created.id,
                &source.join("inside").display().to_string(),
                false,
            )
            .is_err());

        let mut shared = created.clone();
        shared.id = "shared".to_string();
        let shared_dir = home_root.path().join("sessions").join("shared");
        fs::create_dir_all(&shared_dir).unwrap();
        save_session(&shared_dir, &shared).unwrap();
        let move_dest = destinations.path().join("moved-project");
        let blocked = host
            .promote_workspace(&created.id, &move_dest.display().to_string(), true)
            .unwrap_err();
        assert!(blocked.to_string().contains("shared"));
        assert!(source.join("note.txt").is_file());
        host.remove_session("shared").unwrap();
        assert!(host
            .promote_workspace(&created.id, &move_dest.display().to_string(), true)
            .is_err());
        for entry in host.list_trash().unwrap() {
            if entry.id == "shared" {
                host.purge_trash(&entry.id).unwrap();
            }
        }
        let (moved, original_kept) = host
            .promote_workspace(&created.id, &move_dest.display().to_string(), true)
            .unwrap();
        assert!(!original_kept);
        assert_eq!(Path::new(&moved), move_dest.canonicalize().unwrap());
        assert_eq!(
            fs::read_to_string(move_dest.join("note.txt")).unwrap(),
            "hello"
        );
        assert!(move_dest.join(".git").is_dir());
        assert!(source.is_dir());
        assert_eq!(fs::read_dir(&source).unwrap().count(), 0);
        let session = host
            .sessions()
            .unwrap()
            .into_iter()
            .find(|meta| meta.id == created.id)
            .unwrap();
        assert_eq!(session.cwd, created.cwd);
        assert!(session.no_project);

        let work = tempfile::tempdir().unwrap();
        let regular = host.create_session(work.path()).unwrap();
        let rejected = host
            .promote_workspace(
                &regular.id,
                &destinations.path().join("regular").display().to_string(),
                false,
            )
            .unwrap_err();
        assert!(rejected.to_string().contains("No project"));
    }
}

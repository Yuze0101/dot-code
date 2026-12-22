use crate::changes;
use crate::error::HostError;
use crate::home::{ensure_dir, write_atomic};
use crate::host::Host;
use crate::revert::{self, RevertFilePreview};
use crate::session_store::{
    find_session, now_string, read_events, save_session, try_load_session, DiskContextStore,
    EventLog, SessionLock, SessionMeta,
};
use dot_code_core::context::{ContextFile, ContextStore};
use dot_code_core::event::{Checkpoint, Event};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;

const BASE_DIR: &str = "base";
const BACKUP_DIR: &str = "rewind-backup";

#[derive(Clone, Debug)]
pub struct RewindError {
    pub code: &'static str,
    pub message: String,
    pub details: Option<Value>,
}

impl RewindError {
    pub(crate) fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            details: None,
        }
    }

    fn with_details(mut self, details: Value) -> Self {
        self.details = Some(details);
        self
    }
}

impl fmt::Display for RewindError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for RewindError {}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RewindPreview {
    pub session_id: String,
    pub checkpoint_id: String,
    pub turn: u32,
    pub checkpoint_ids: Vec<String>,
    pub step_ids: Vec<u32>,
    pub files: Vec<RevertFilePreview>,
    pub can_rewind: bool,
    pub overwrite_count: usize,
    pub reason: Option<String>,
    pub context_available: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RewindOutcome {
    pub session_id: String,
    pub checkpoint_id: String,
    pub turn: u32,
    pub reverted_checkpoint_ids: Vec<String>,
    pub restored_context: bool,
    pub overwrite_applied: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PutBackOutcome {
    pub session_id: String,
    pub restored: Vec<String>,
    pub message: Option<String>,
}

pub(crate) fn context_snapshot_path(checkpoint_id: &str) -> String {
    format!("checkpoints/{checkpoint_id}/context.before.json")
}

pub(crate) fn save_context_snapshot(
    session_dir: &Path,
    checkpoint_id: &str,
    context: &ContextFile,
) -> Result<String, HostError> {
    let relative = context_snapshot_path(checkpoint_id);
    let path = session_dir.join(&relative);
    if let Some(parent) = path.parent() {
        ensure_dir(parent, true)?;
    }
    let bytes = context.to_bytes().map_err(HostError::message)?;
    write_atomic(&path, &bytes, true)?;
    Ok(relative)
}

pub(crate) fn remove_context_snapshot(session_dir: &Path, checkpoint_id: &str) {
    let _ = fs::remove_dir_all(session_dir.join("checkpoints").join(checkpoint_id));
}

pub(crate) fn preview(
    host: &Host,
    session_id: &str,
    checkpoint_id: &str,
) -> Result<RewindPreview, HostError> {
    let (meta, dir) = find_session(&host.home, session_id)?;
    if SessionLock::is_locked(&dir) {
        return Err(HostError::SessionBusy(meta.id));
    }
    let meta = try_load_session(&dir)?.unwrap_or(meta);
    let root = git_root(&meta)?;
    let timeline = timeline(&dir)?;
    let target = resolve_target(&timeline, checkpoint_id)?;
    let checkpoint = &timeline.checkpoints[target];
    let (context_available, context_error) = inspect_context(&dir, checkpoint);
    if let Some(error) = context_error {
        return Err(error.into());
    }
    let (checkpoint_ids, chain) = load_chain(&dir, &timeline, target)?;
    let summaries = simulate(&root, &chain)?;
    let files: Vec<RevertFilePreview> = summaries.iter().map(FileSummary::preview).collect();
    let overwrite_count = files
        .iter()
        .filter(|file| file.status == "overwrite")
        .count();
    let read_only = meta.archived;
    let can_rewind = context_available && !read_only;
    let reason = if read_only {
        Some("Archived sessions are read-only.".to_string())
    } else if !context_available {
        Some("This session has no pre-turn context snapshot.".to_string())
    } else if overwrite_count > 0 {
        Some("Conflicting files need explicit overwrite confirmation.".to_string())
    } else {
        None
    };
    Ok(RewindPreview {
        session_id: meta.id,
        checkpoint_id: checkpoint.id.clone(),
        turn: checkpoint.turn,
        checkpoint_ids,
        step_ids: chain.iter().map(|step| step.step).collect(),
        files,
        can_rewind,
        overwrite_count,
        reason,
        context_available,
    })
}

pub(crate) fn rewind_to_checkpoint_mode(
    host: &Host,
    session_id: &str,
    checkpoint_id: &str,
    overwrite_confirmed: bool,
    revert_files: bool,
) -> Result<RewindOutcome, HostError> {
    let (meta, dir) = find_session(&host.home, session_id)?;
    let _lock = SessionLock::acquire(&dir, &meta.id)?;
    let mut meta = try_load_session(&dir)?.unwrap_or(meta);
    ensure_writable(&meta)?;
    if revert_files {
        git_root(&meta)?;
    }
    let timeline = timeline(&dir)?;
    let target = resolve_target(&timeline, checkpoint_id)?;
    rewind_resolved(
        &dir,
        &timeline,
        target,
        overwrite_confirmed,
        revert_files,
        &mut meta,
    )
}

pub(crate) fn rewind_to_turn_mode(
    host: &Host,
    session_id: &str,
    turn: u32,
    overwrite_confirmed: bool,
    revert_files: bool,
) -> Result<RewindOutcome, HostError> {
    let (meta, dir) = find_session(&host.home, session_id)?;
    let _lock = SessionLock::acquire(&dir, &meta.id)?;
    let mut meta = try_load_session(&dir)?.unwrap_or(meta);
    ensure_writable(&meta)?;
    if revert_files {
        git_root(&meta)?;
    }
    let timeline = timeline(&dir)?;
    let target = resolve_turn(&timeline, turn)?;
    rewind_resolved(
        &dir,
        &timeline,
        target,
        overwrite_confirmed,
        revert_files,
        &mut meta,
    )
}

fn rewind_resolved(
    dir: &Path,
    timeline: &Timeline,
    target: usize,
    overwrite_confirmed: bool,
    revert_files: bool,
    meta: &mut SessionMeta,
) -> Result<RewindOutcome, HostError> {
    let checkpoint = &timeline.checkpoints[target];
    let context_relative = checkpoint.context_path.as_deref().ok_or_else(|| {
        HostError::Rewind(RewindError::new(
            "context_unavailable",
            "This session has no pre-turn context snapshot.",
        ))
    })?;
    let context = load_context_snapshot(dir, context_relative)?;
    let restored_context_tokens = u32::try_from(context.tokens_estimate()).unwrap_or(u32::MAX);
    if !revert_files {
        let checkpoint_ids: Vec<String> = timeline.checkpoints[target..]
            .iter()
            .map(|checkpoint| checkpoint.id.clone())
            .collect();
        apply_context_only(
            dir,
            &context,
            restored_context_tokens,
            checkpoint,
            &checkpoint_ids,
            meta,
        )?;
        return Ok(RewindOutcome {
            session_id: meta.id.clone(),
            checkpoint_id: checkpoint.id.clone(),
            turn: checkpoint.turn,
            reverted_checkpoint_ids: checkpoint_ids,
            restored_context: true,
            overwrite_applied: false,
        });
    }
    let root = git_root(meta)?;
    let (checkpoint_ids, chain) = load_chain(dir, timeline, target)?;
    let summaries = simulate(&root, &chain)?;
    let conflicts: Vec<String> = summaries
        .iter()
        .filter(|summary| summary.status == "overwrite")
        .map(|summary| summary.path.clone())
        .collect();
    if !conflicts.is_empty() && !overwrite_confirmed {
        return Err(RewindError::new(
            "conflict",
            "Conflicting files need explicit overwrite confirmation.",
        )
        .with_details(json!({ "paths": conflicts }))
        .into());
    }
    let overwrite_applied = apply_with_rollback(
        ApplyPlan {
            dir,
            root: &root,
            timeline,
            chain: &chain,
            summaries: &summaries,
            context: &context,
            restored_context_tokens,
            checkpoint,
            checkpoint_ids: &checkpoint_ids,
        },
        meta,
    )?;
    Ok(RewindOutcome {
        session_id: meta.id.clone(),
        checkpoint_id: checkpoint.id.clone(),
        turn: checkpoint.turn,
        reverted_checkpoint_ids: checkpoint_ids,
        restored_context: true,
        overwrite_applied,
    })
}

fn apply_context_only(
    dir: &Path,
    context: &ContextFile,
    restored_context_tokens: u32,
    checkpoint: &Checkpoint,
    checkpoint_ids: &[String],
    meta: &mut SessionMeta,
) -> Result<(), HostError> {
    let context_backup = ContextBackup::capture(dir)?;
    let meta_before = meta.clone();
    let result = (|| -> Result<(), HostError> {
        let mut store = DiskContextStore::new(dir);
        store
            .save(context)
            .map_err(|error| apply_failure(format!("Failed to restore the context: {error}")))?;
        meta.status = "idle".to_string();
        meta.updated_at = now_string();
        save_session(dir, meta)?;
        let mut log = EventLog::open(dir)?;
        log.append(Event::RewindApplied {
            session_id: meta.id.clone(),
            checkpoint_id: checkpoint.id.clone(),
            turn: checkpoint.turn,
            reverted_checkpoint_ids: checkpoint_ids.to_vec(),
            restored_context: true,
            restored_context_tokens,
            overwrite_confirmed: false,
        });
        if let Some(error) = log.write_error() {
            return Err(HostError::Rewind(RewindError::new(
                "apply_failed",
                format!("Failed to write the session event log: {error}"),
            )));
        }
        Ok(())
    })();
    match result {
        Ok(()) => Ok(()),
        Err(error) => {
            let context_result = context_backup.restore();
            *meta = meta_before;
            let meta_result = save_session(dir, meta);
            let mut problems = Vec::new();
            if let Err(problem) = context_result {
                problems.push(format!("context: {problem}"));
            }
            if let Err(problem) = meta_result {
                problems.push(format!("session: {problem}"));
            }
            if problems.is_empty() {
                Err(error)
            } else {
                Err(HostError::Rewind(RewindError::new(
                    "rollback_failed",
                    format!(
                        "The rewind failed ({error}) and rollback was incomplete ({}).",
                        problems.join("; ")
                    ),
                )))
            }
        }
    }
}

fn ensure_writable(meta: &SessionMeta) -> Result<(), HostError> {
    if meta.archived {
        return Err(
            RewindError::new("read_only_session", "Archived sessions are read-only.").into(),
        );
    }
    Ok(())
}

fn git_root(meta: &SessionMeta) -> Result<PathBuf, HostError> {
    changes::repository_root(Path::new(&meta.cwd)).ok_or_else(|| {
        RewindError::new(
            "not_git_repository",
            "This session is not in a Git repository.",
        )
        .into()
    })
}

struct Timeline {
    checkpoints: Vec<Checkpoint>,
    reverted: HashSet<String>,
}

fn timeline(dir: &Path) -> Result<Timeline, HostError> {
    let events = read_events(dir)?;
    let mut checkpoints = Vec::new();
    let mut reverted = HashSet::new();
    for stored in events {
        match stored.event {
            Event::CheckpointCreated { checkpoint, .. } => checkpoints.push(checkpoint),
            Event::RewindApplied {
                reverted_checkpoint_ids,
                ..
            } => reverted.extend(reverted_checkpoint_ids),
            _ => {}
        }
    }
    Ok(Timeline {
        checkpoints,
        reverted,
    })
}

fn resolve_target(timeline: &Timeline, checkpoint_id: &str) -> Result<usize, RewindError> {
    let index = timeline
        .checkpoints
        .iter()
        .position(|checkpoint| checkpoint.id == checkpoint_id)
        .ok_or_else(|| {
            RewindError::new(
                "checkpoint_not_found",
                format!("checkpoint not found: {checkpoint_id}"),
            )
        })?;
    if timeline.reverted.contains(checkpoint_id) {
        return Err(RewindError::new(
            "already_reverted",
            "This checkpoint has already been reverted.",
        ));
    }
    Ok(index)
}

fn resolve_turn(timeline: &Timeline, turn: u32) -> Result<usize, RewindError> {
    let matches: Vec<usize> = timeline
        .checkpoints
        .iter()
        .enumerate()
        .filter(|(_, checkpoint)| checkpoint.turn == turn)
        .map(|(index, _)| index)
        .collect();
    match matches.as_slice() {
        [] => Err(RewindError::new(
            "turn_not_found",
            format!("turn {turn} has no checkpoint"),
        )),
        [index] => {
            if timeline.reverted.contains(&timeline.checkpoints[*index].id) {
                Err(RewindError::new(
                    "already_reverted",
                    "This turn has already been reverted.",
                ))
            } else {
                Ok(*index)
            }
        }
        _ => Err(RewindError::new(
            "ambiguous_turn",
            format!("turn {turn} matches more than one checkpoint"),
        )),
    }
}

#[derive(Clone)]
struct Section {
    path: String,
    bytes: Vec<u8>,
    binary: bool,
    is_added: bool,
    is_deleted: bool,
    added: u32,
    removed: u32,
}

#[derive(Clone)]
struct ChainStep {
    step: u32,
    checkpoint: usize,
    sections: Vec<Section>,
}

fn load_step_sections(dir: &Path, step: u32) -> Result<Vec<Section>, RewindError> {
    let patch_path = changes::patch_file(&dir.join("changes"), step);
    let bytes = fs::read(&patch_path).map_err(|error| {
        RewindError::new(
            "expired",
            format!("the recorded patch for step {step} is unavailable: {error}"),
        )
    })?;
    let raw_sections = revert::patch_sections(&bytes);
    if raw_sections.is_empty() {
        return Err(RewindError::new(
            "expired",
            format!("the recorded patch for step {step} is empty or invalid"),
        ));
    }
    let mut sections = Vec::with_capacity(raw_sections.len());
    for raw in raw_sections {
        let path = revert::section_path(raw).ok_or_else(|| {
            RewindError::new(
                "expired",
                format!("a recorded patch for step {step} has no file path"),
            )
        })?;
        if !safe_relative(&path) {
            return Err(RewindError::new(
                "expired",
                format!("the recorded patch for step {step} contains an unsafe path"),
            ));
        }
        let binary = raw
            .split(|byte| *byte == b'\n')
            .any(|line| line.starts_with(b"Binary files "));
        let mut is_added = false;
        let mut is_deleted = false;
        for line in raw.split(|byte| *byte == b'\n') {
            let line = String::from_utf8_lossy(line);
            let line = line.trim();
            if line == "--- /dev/null" {
                is_added = true;
            } else if line == "+++ /dev/null" {
                is_deleted = true;
            }
        }
        sections.push(Section {
            path,
            binary,
            is_added,
            is_deleted,
            added: changes::count_patch_lines(raw, b'+'),
            removed: changes::count_patch_lines(raw, b'-'),
            bytes: raw.to_vec(),
        });
    }
    Ok(sections)
}

fn load_chain(
    dir: &Path,
    timeline: &Timeline,
    target: usize,
) -> Result<(Vec<String>, Vec<ChainStep>), RewindError> {
    let suffix = &timeline.checkpoints[target..];
    let checkpoint_ids = suffix
        .iter()
        .map(|checkpoint| checkpoint.id.clone())
        .collect();
    let mut chain = Vec::new();
    for (offset, checkpoint) in suffix.iter().enumerate().rev() {
        if timeline.reverted.contains(&checkpoint.id) {
            continue;
        }
        for step in checkpoint.steps.iter().rev() {
            let sections = load_step_sections(dir, step.step)?;
            chain.push(ChainStep {
                step: step.step,
                checkpoint: target + offset,
                sections,
            });
        }
    }
    Ok((checkpoint_ids, chain))
}

fn safe_relative(path: &str) -> bool {
    let path = Path::new(path);
    !path.is_absolute()
        && path.components().next().is_some()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

fn load_context_snapshot(dir: &Path, relative: &str) -> Result<ContextFile, RewindError> {
    if !safe_relative(relative) {
        return Err(RewindError::new(
            "expired",
            "The context snapshot path is invalid.",
        ));
    }
    let path = dir.join(relative);
    let canonical = path.canonicalize().map_err(|error| {
        RewindError::new(
            "expired",
            format!("The context snapshot is unavailable: {error}"),
        )
    })?;
    let session = dir.canonicalize().map_err(|error| {
        RewindError::new(
            "expired",
            format!("The session directory is unavailable: {error}"),
        )
    })?;
    if !canonical.starts_with(&session) || !canonical.is_file() {
        return Err(RewindError::new(
            "expired",
            "The context snapshot is unavailable.",
        ));
    }
    let bytes = fs::read(&canonical).map_err(|error| {
        RewindError::new(
            "expired",
            format!("The context snapshot is unreadable: {error}"),
        )
    })?;
    ContextFile::parse(&bytes).map_err(|error| {
        RewindError::new(
            "expired",
            format!("The context snapshot is invalid: {error}"),
        )
    })
}

fn inspect_context(dir: &Path, checkpoint: &Checkpoint) -> (bool, Option<RewindError>) {
    let Some(relative) = checkpoint.context_path.as_deref() else {
        return (false, None);
    };
    match load_context_snapshot(dir, relative) {
        Ok(_) => (true, None),
        Err(error) => (false, Some(error)),
    }
}

struct FileSummary {
    path: String,
    status: &'static str,
    added: u32,
    removed: u32,
    binary: bool,
}

impl FileSummary {
    fn detail(&self) -> String {
        match self.status {
            "restore" => "The turn's edits will be removed from this file.".to_string(),
            "delete" => {
                "The file was created by the reverted turn and will be deleted.".to_string()
            }
            "preserve" => {
                "This file already matches the state before the reverted turn; it stays untouched."
                    .to_string()
            }
            "overwrite" if self.binary => {
                "Binary changes cannot be applied automatically; review the file first.".to_string()
            }
            _ => {
                "Changes made after the checkpoint overlap the reverted range; confirm before applying."
                    .to_string()
            }
        }
    }

    fn preview(&self) -> RevertFilePreview {
        RevertFilePreview {
            path: self.path.clone(),
            status: self.status.to_string(),
            added: self.added,
            removed: self.removed,
            binary: self.binary,
            detail: self.detail(),
        }
    }
}

struct FileSim {
    existed_before: bool,
    applied_any: bool,
    overwrite: bool,
    binary: bool,
    added: u32,
    removed: u32,
}

fn simulate(root: &Path, chain: &[ChainStep]) -> Result<Vec<FileSummary>, RewindError> {
    let scratch = TempDir::new("sim")?;
    let patches = TempDir::new("sim-patches")?;
    let mut order = Vec::new();
    let mut files: HashMap<String, FileSim> = HashMap::new();
    for step in chain {
        for section in &step.sections {
            if !files.contains_key(&section.path) {
                let existed_before = seed_file(root, &scratch.path, &section.path)?;
                order.push(section.path.clone());
                files.insert(
                    section.path.clone(),
                    FileSim {
                        existed_before,
                        applied_any: false,
                        overwrite: false,
                        binary: false,
                        added: 0,
                        removed: 0,
                    },
                );
            }
            let entry = files.get_mut(&section.path).expect("seeded file");
            entry.added += section.added;
            entry.removed += section.removed;
            entry.binary |= section.binary;
            if entry.overwrite {
                continue;
            }
            if section.binary {
                entry.overwrite = true;
                continue;
            }
            let patch = patches.write_patch(&section.bytes)?;
            if changes::apply_check(&scratch.path, &patch, true) {
                if changes::apply_reverse(&scratch.path, &patch).is_ok() {
                    entry.applied_any = true;
                } else {
                    entry.overwrite = true;
                }
            } else if changes::apply_check(&scratch.path, &patch, false) {
                continue;
            } else {
                entry.overwrite = true;
            }
        }
    }
    let mut summaries = Vec::with_capacity(order.len());
    for path in order {
        let entry = files.remove(&path).expect("seeded file");
        let after = scratch.path.join(&path);
        let exists_after = after.is_file();
        let status = if entry.overwrite || entry.binary {
            "overwrite"
        } else if !exists_after && entry.existed_before {
            "delete"
        } else if exists_after && !entry.existed_before {
            "restore"
        } else if exists_after && entry.existed_before {
            let unchanged = fs::read(&after).ok() == fs::read(root.join(&path)).ok();
            if unchanged {
                "preserve"
            } else {
                "restore"
            }
        } else {
            "preserve"
        };
        summaries.push(FileSummary {
            path,
            status,
            added: entry.added,
            removed: entry.removed,
            binary: entry.binary,
        });
    }
    Ok(summaries)
}

fn seed_file(root: &Path, scratch: &Path, path: &str) -> Result<bool, RewindError> {
    let source = root.join(path);
    match fs::symlink_metadata(&source) {
        Ok(meta) if meta.file_type().is_file() => {
            let target = scratch.join(path);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|error| {
                    io_rewind_error(
                        "apply_failed",
                        "failed to prepare the simulation directory",
                        error,
                    )
                })?;
            }
            fs::copy(&source, &target).map_err(|error| {
                io_rewind_error(
                    "apply_failed",
                    "failed to copy a file for the simulation",
                    error,
                )
            })?;
            Ok(true)
        }
        Ok(meta) if meta.file_type().is_symlink() => Err(RewindError::new(
            "apply_failed",
            format!("Refusing to rewind a symlink: {path}"),
        )),
        Ok(_) => Err(RewindError::new(
            "apply_failed",
            format!("Path is not a regular file: {path}"),
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(io_rewind_error(
            "apply_failed",
            "failed to inspect a working tree file",
            error,
        )),
    }
}

struct ApplyPlan<'a> {
    dir: &'a Path,
    root: &'a Path,
    timeline: &'a Timeline,
    chain: &'a [ChainStep],
    summaries: &'a [FileSummary],
    context: &'a ContextFile,
    restored_context_tokens: u32,
    checkpoint: &'a Checkpoint,
    checkpoint_ids: &'a [String],
}

fn apply_with_rollback(plan: ApplyPlan<'_>, meta: &mut SessionMeta) -> Result<bool, HostError> {
    let ApplyPlan {
        dir,
        root,
        timeline,
        chain,
        summaries,
        context,
        restored_context_tokens,
        checkpoint,
        checkpoint_ids,
    } = plan;
    let overwrite_paths: Vec<String> = summaries
        .iter()
        .filter(|summary| summary.status == "overwrite")
        .map(|summary| summary.path.clone())
        .collect();
    let backup = Backup::capture(root, summaries)?;
    let context_backup = ContextBackup::capture(dir)?;
    let meta_before = meta.clone();
    let result = (|| -> Result<(), HostError> {
        let patches = TempDir::new("apply")?;
        let base_dir = dir.join("changes").join(BASE_DIR);
        for summary in summaries {
            if summary.status == "preserve" {
                continue;
            }
            let steps: Vec<&ChainStep> = chain
                .iter()
                .filter(|step| {
                    step.sections
                        .iter()
                        .any(|section| section.path == summary.path)
                })
                .collect();
            if summary.status == "overwrite" {
                reconstruct_overwrite(root, &base_dir, &summary.path, &steps, timeline, &patches)?;
            } else {
                let sections: Vec<&Section> = steps
                    .iter()
                    .flat_map(|step| step.sections.iter())
                    .filter(|section| section.path == summary.path)
                    .collect();
                apply_sections(root, &sections, &patches)?;
            }
        }
        let mut store = DiskContextStore::new(dir);
        store
            .save(context)
            .map_err(|error| apply_failure(format!("Failed to restore the context: {error}")))?;
        meta.status = "idle".to_string();
        meta.updated_at = now_string();
        save_session(dir, meta)?;
        let mut log = EventLog::open(dir)?;
        log.append(Event::RewindApplied {
            session_id: meta.id.clone(),
            checkpoint_id: checkpoint.id.clone(),
            turn: checkpoint.turn,
            reverted_checkpoint_ids: checkpoint_ids.to_vec(),
            restored_context: true,
            restored_context_tokens,
            overwrite_confirmed: !overwrite_paths.is_empty(),
        });
        if let Some(error) = log.write_error() {
            return Err(HostError::Rewind(RewindError::new(
                "apply_failed",
                format!("Failed to write the session event log: {error}"),
            )));
        }
        let changed: Vec<String> = summaries
            .iter()
            .filter(|summary| summary.status != "preserve")
            .map(|summary| summary.path.clone())
            .collect();
        if !changed.is_empty() {
            backup.persist(dir, &changed)?;
        }
        Ok(())
    })();
    match result {
        Ok(()) => Ok(!overwrite_paths.is_empty()),
        Err(error) => {
            let files = backup.restore(root);
            let context = context_backup.restore();
            *meta = meta_before;
            let meta_saved = save_session(dir, meta);
            let mut problems = Vec::new();
            if let Err(problem) = files {
                problems.push(format!("files: {problem}"));
            }
            if let Err(problem) = context {
                problems.push(format!("context: {problem}"));
            }
            if let Err(problem) = meta_saved {
                problems.push(format!("session: {problem}"));
            }
            if problems.is_empty() {
                Err(error)
            } else {
                Err(HostError::Rewind(RewindError::new(
                    "rollback_failed",
                    format!(
                        "The rewind failed ({error}) and rollback was incomplete ({}).",
                        problems.join("; ")
                    ),
                )))
            }
        }
    }
}

fn apply_sections(root: &Path, sections: &[&Section], patches: &TempDir) -> Result<(), HostError> {
    for section in sections {
        if section.binary {
            return Err(RewindError::new(
                "apply_failed",
                format!(
                    "Binary changes cannot be applied automatically: {}",
                    section.path
                ),
            )
            .into());
        }
        let patch = patches.write_patch(&section.bytes)?;
        if changes::apply_check(root, &patch, true) {
            changes::apply_reverse(root, &patch).map_err(|error| {
                apply_failure(format!("Failed to reverse {}: {error}", section.path))
            })?;
        } else if changes::apply_check(root, &patch, false) {
            continue;
        } else {
            return Err(RewindError::new(
                "apply_failed",
                format!("The recorded patch for {} no longer applies.", section.path),
            )
            .into());
        }
    }
    Ok(())
}

fn reconstruct_overwrite(
    root: &Path,
    base_dir: &Path,
    path: &str,
    steps: &[&ChainStep],
    timeline: &Timeline,
    patches: &TempDir,
) -> Result<(), HostError> {
    let sections: Vec<&Section> = steps
        .iter()
        .flat_map(|step| step.sections.iter())
        .filter(|section| section.path == path)
        .collect();
    let newest = steps.first().map(|step| step.checkpoint);
    let latest = timeline
        .checkpoints
        .len()
        .checked_sub(1)
        .filter(|index| !timeline.reverted.contains(&timeline.checkpoints[*index].id));
    let safe_baseline = match (newest, latest) {
        (Some(newest), Some(latest)) => {
            newest == latest && steps.iter().all(|step| step.checkpoint == newest)
        }
        _ => false,
    };
    if !safe_baseline {
        return Err(unsafe_overwrite(path, steps, timeline));
    }
    let created_by_chain = sections.last().is_some_and(|section| section.is_added);
    if created_by_chain {
        let target = root.join(path);
        if target.is_file() {
            fs::remove_file(&target).map_err(|error| {
                io_rewind_error("apply_failed", &format!("failed to remove {path}"), error)
            })?;
        }
        return Ok(());
    }
    let deleted_by_chain = sections.first().is_some_and(|section| section.is_deleted);
    let scratch = TempDir::new("overwrite")?;
    let base = base_dir.join(path);
    if !deleted_by_chain {
        match fs::symlink_metadata(&base) {
            Ok(meta) if meta.file_type().is_file() => {
                let target = scratch.path.join(path);
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(|error| {
                        io_rewind_error(
                            "apply_failed",
                            "failed to prepare the overwrite directory",
                            error,
                        )
                    })?;
                }
                fs::copy(&base, &target).map_err(|error| {
                    io_rewind_error("apply_failed", "failed to stage the stored baseline", error)
                })?;
            }
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(RewindError::new(
                    "apply_failed",
                    format!("Stored baseline is a symlink: {path}"),
                )
                .into());
            }
            Ok(_) => {
                return Err(RewindError::new(
                    "apply_failed",
                    format!("Stored baseline is not a regular file: {path}"),
                )
                .into());
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(io_rewind_error(
                    "apply_failed",
                    "failed to inspect the stored baseline",
                    error,
                )
                .into());
            }
        }
    }
    apply_sections(&scratch.path, &sections, patches).map_err(|error| {
        HostError::Rewind(RewindError::new(
            "apply_failed",
            format!("Cannot reconstruct the conflicting file {path}: {}", error),
        ))
    })?;
    let source = scratch.path.join(path);
    let target = root.join(path);
    if source.is_file() {
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                io_rewind_error(
                    "apply_failed",
                    "failed to prepare the working tree directory",
                    error,
                )
            })?;
        }
        fs::copy(&source, &target).map_err(|error| {
            io_rewind_error(
                "apply_failed",
                &format!("failed to overwrite {path}"),
                error,
            )
        })?;
    } else if target.is_file() {
        fs::remove_file(&target).map_err(|error| {
            io_rewind_error("apply_failed", &format!("failed to remove {path}"), error)
        })?;
    }
    Ok(())
}

fn unsafe_overwrite(path: &str, steps: &[&ChainStep], timeline: &Timeline) -> HostError {
    let mut checkpoints = Vec::new();
    let mut turns = Vec::new();
    for step in steps.iter().rev() {
        if !checkpoints.contains(&step.checkpoint) {
            checkpoints.push(step.checkpoint);
            let turn = timeline.checkpoints[step.checkpoint].turn;
            if !turns.contains(&turn) {
                turns.push(turn);
            }
        }
    }
    let latest_reverted = timeline
        .checkpoints
        .last()
        .is_some_and(|checkpoint| timeline.reverted.contains(&checkpoint.id));
    let (reason, explanation) = if checkpoints.len() > 1 {
        (
            "multi_turn_overwrite",
            "its recorded changes span more than one turn, and the stored baseline only covers the latest turn",
        )
    } else if latest_reverted {
        (
            "baseline_invalidated_by_rewind",
            "the stored baseline predates a rewind and no longer matches the working tree",
        )
    } else {
        (
            "stale_baseline",
            "later turns refreshed the stored baseline after the turn that changed this file",
        )
    };
    HostError::Rewind(
        RewindError::new(
            "apply_failed",
            format!("Cannot safely reconstruct the conflicting file {path}: {explanation}."),
        )
        .with_details(json!({
            "path": path,
            "reason": reason,
            "turns": turns,
        })),
    )
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct BackupEntry {
    path: String,
    existed: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct BackupManifest {
    #[serde(default)]
    entries: Vec<BackupEntry>,
}

struct Backup {
    dir: TempDir,
    entries: Vec<(String, bool)>,
}

impl Backup {
    fn capture(root: &Path, summaries: &[FileSummary]) -> Result<Self, HostError> {
        let dir = TempDir::new("backup")?;
        let mut entries = Vec::with_capacity(summaries.len());
        for summary in summaries {
            let path = &summary.path;
            let source = root.join(path);
            match fs::symlink_metadata(&source) {
                Ok(meta) if meta.file_type().is_file() => {
                    let target = dir.path.join(path);
                    if let Some(parent) = target.parent() {
                        fs::create_dir_all(parent).map_err(|error| {
                            io_rewind_error(
                                "apply_failed",
                                "failed to prepare the backup directory",
                                error,
                            )
                        })?;
                    }
                    fs::copy(&source, &target).map_err(|error| {
                        io_rewind_error(
                            "apply_failed",
                            "failed to back up a working tree file",
                            error,
                        )
                    })?;
                    entries.push((path.clone(), true));
                }
                Ok(meta) if meta.file_type().is_symlink() => {
                    return Err(RewindError::new(
                        "apply_failed",
                        format!("Refusing to rewind a symlink: {path}"),
                    )
                    .into());
                }
                Ok(_) => {
                    return Err(RewindError::new(
                        "apply_failed",
                        format!("Path is not a regular file: {path}"),
                    )
                    .into());
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    entries.push((path.clone(), false));
                }
                Err(error) => {
                    return Err(io_rewind_error(
                        "apply_failed",
                        "failed to inspect a working tree file",
                        error,
                    )
                    .into());
                }
            }
        }
        Ok(Self { dir, entries })
    }

    fn restore(&self, root: &Path) -> Result<(), String> {
        for (path, existed) in &self.entries {
            let target = root.join(path);
            if *existed {
                let source = self.dir.path.join(path);
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
                }
                fs::copy(&source, &target).map_err(|error| error.to_string())?;
            } else if target.is_file() {
                fs::remove_file(&target).map_err(|error| error.to_string())?;
            }
        }
        Ok(())
    }

    fn persist(&self, session_dir: &Path, paths: &[String]) -> Result<(), HostError> {
        let selected: Vec<&(String, bool)> = self
            .entries
            .iter()
            .filter(|(path, _)| paths.iter().any(|wanted| wanted == path))
            .collect();
        if selected.is_empty() {
            return Ok(());
        }
        let temp = session_dir.join(format!(".rewind-backup-{}", Uuid::new_v4().simple()));
        fs::create_dir_all(temp.join("files")).map_err(|error| {
            io_rewind_error("apply_failed", "failed to prepare the rewind backup", error)
        })?;
        let mut entries = Vec::with_capacity(selected.len());
        for (path, existed) in selected {
            if *existed {
                let source = self.dir.path.join(path);
                let target = temp.join("files").join(path);
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(|error| {
                        io_rewind_error(
                            "apply_failed",
                            "failed to prepare the rewind backup",
                            error,
                        )
                    })?;
                }
                fs::copy(&source, &target).map_err(|error| {
                    io_rewind_error("apply_failed", "failed to persist the rewind backup", error)
                })?;
            }
            entries.push(BackupEntry {
                path: path.clone(),
                existed: *existed,
            });
        }
        let manifest = serde_json::to_vec_pretty(&BackupManifest { entries })?;
        fs::write(temp.join("manifest.json"), manifest).map_err(|error| {
            io_rewind_error(
                "apply_failed",
                "failed to write the rewind backup manifest",
                error,
            )
        })?;
        let destination = session_dir.join(BACKUP_DIR);
        if destination.exists() {
            fs::remove_dir_all(&destination).map_err(|error| {
                io_rewind_error(
                    "apply_failed",
                    "failed to replace the previous rewind backup",
                    error,
                )
            })?;
        }
        if let Err(error) = fs::rename(&temp, &destination) {
            let _ = fs::remove_dir_all(&temp);
            return Err(io_rewind_error(
                "apply_failed",
                "failed to store the rewind backup",
                error,
            )
            .into());
        }
        Ok(())
    }
}

struct ContextBackup {
    files: Vec<(PathBuf, Option<Vec<u8>>)>,
}

impl ContextBackup {
    fn capture(dir: &Path) -> Result<Self, HostError> {
        let mut files = Vec::new();
        for name in ["context.json", "context.last-good.json"] {
            let path = dir.join(name);
            let bytes = match fs::read(&path) {
                Ok(bytes) => Some(bytes),
                Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                Err(error) => {
                    return Err(io_rewind_error(
                        "apply_failed",
                        "failed to read the current context",
                        error,
                    )
                    .into());
                }
            };
            files.push((path, bytes));
        }
        Ok(Self { files })
    }

    fn restore(&self) -> Result<(), String> {
        for (path, bytes) in &self.files {
            match bytes {
                Some(bytes) => {
                    write_atomic(path, bytes, true).map_err(|error| error.to_string())?
                }
                None => {
                    if path.exists() {
                        fs::remove_file(path).map_err(|error| error.to_string())?;
                    }
                }
            }
        }
        Ok(())
    }
}

struct TempDir {
    path: PathBuf,
    counter: Cell<usize>,
}

impl TempDir {
    fn new(label: &str) -> Result<Self, RewindError> {
        let path = std::env::temp_dir().join(format!(
            "dot-code-rewind-{label}-{}",
            Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&path).map_err(|error| {
            io_rewind_error(
                "apply_failed",
                "failed to create a temporary directory",
                error,
            )
        })?;
        Ok(Self {
            path,
            counter: Cell::new(0),
        })
    }

    fn write_patch(&self, bytes: &[u8]) -> Result<PathBuf, RewindError> {
        let index = self.counter.get();
        self.counter.set(index + 1);
        let dir = self.path.join(".patches");
        fs::create_dir_all(&dir).map_err(|error| {
            io_rewind_error(
                "apply_failed",
                "failed to prepare the patch directory",
                error,
            )
        })?;
        let path = dir.join(format!("{index:04}.patch"));
        fs::write(&path, bytes).map_err(|error| {
            io_rewind_error("apply_failed", "failed to write a temporary patch", error)
        })?;
        Ok(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn io_rewind_error(default_code: &'static str, action: &str, error: io::Error) -> RewindError {
    let code = if error.kind() == io::ErrorKind::PermissionDenied {
        "permission_denied"
    } else {
        default_code
    };
    RewindError::new(code, format!("{action}: {error}"))
}

fn apply_failure(message: String) -> HostError {
    let code = if message.to_lowercase().contains("permission denied") {
        "permission_denied"
    } else {
        "apply_failed"
    };
    HostError::Rewind(RewindError::new(code, message))
}

pub(crate) fn put_back(host: &Host, session_id: &str) -> Result<PutBackOutcome, HostError> {
    let (meta, dir) = find_session(&host.home, session_id)?;
    let _lock = SessionLock::acquire(&dir, &meta.id)?;
    let mut meta = try_load_session(&dir)?.unwrap_or(meta);
    ensure_writable(&meta)?;
    let backup_dir = dir.join(BACKUP_DIR);
    if !backup_dir.is_dir() {
        return Err(HostError::message("no rewound files to put back"));
    }
    let manifest_path = backup_dir.join("manifest.json");
    let manifest_text = fs::read_to_string(&manifest_path).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            HostError::message("no rewound files to put back")
        } else {
            io_rewind_error("apply_failed", "failed to read the rewind backup", error).into()
        }
    })?;
    let manifest: BackupManifest = serde_json::from_str(&manifest_text)
        .map_err(|error| HostError::message(format!("invalid rewind backup: {error}")))?;
    if manifest.entries.is_empty() {
        let _ = fs::remove_dir_all(&backup_dir);
        return Ok(PutBackOutcome {
            session_id: meta.id.clone(),
            restored: Vec::new(),
            message: Some("No overwritten files to restore.".to_string()),
        });
    }
    let root = git_root(&meta)?;
    let backup_root = backup_dir
        .canonicalize()
        .map_err(|error| HostError::message(format!("rewind backup is unavailable: {error}")))?;
    for entry in &manifest.entries {
        if !safe_relative(&entry.path) {
            return Err(HostError::message("rewind backup contains an unsafe path"));
        }
        let target = root.join(&entry.path);
        if entry.existed {
            let source = backup_root.join("files").join(&entry.path);
            let real = source.canonicalize().map_err(|error| {
                HostError::message(format!(
                    "rewind backup for {} is incomplete: {error}",
                    entry.path
                ))
            })?;
            if !real.starts_with(&backup_root) {
                return Err(HostError::message("rewind backup contains an unsafe path"));
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|error| {
                    io_rewind_error(
                        "apply_failed",
                        "failed to prepare the working tree directory",
                        error,
                    )
                })?;
            }
            fs::copy(&real, &target).map_err(|error| {
                io_rewind_error(
                    "apply_failed",
                    &format!("failed to restore {}", entry.path),
                    error,
                )
            })?;
        } else if target.is_file() || target.is_symlink() {
            fs::remove_file(&target).map_err(|error| {
                io_rewind_error(
                    "apply_failed",
                    &format!("failed to remove {}", entry.path),
                    error,
                )
            })?;
        }
    }
    fs::remove_dir_all(&backup_dir).map_err(|error| {
        io_rewind_error("apply_failed", "failed to clear the rewind backup", error)
    })?;
    meta.updated_at = now_string();
    save_session(&dir, &meta)?;
    let restored: Vec<String> = manifest
        .entries
        .iter()
        .map(|entry| entry.path.clone())
        .collect();
    Ok(PutBackOutcome {
        session_id: meta.id.clone(),
        message: Some(format!(
            "Restored {} file(s) from the rewind.",
            restored.len()
        )),
        restored,
    })
}

pub(crate) fn revert_files(
    host: &Host,
    session_id: &str,
    paths: Vec<String>,
) -> Result<Vec<String>, HostError> {
    if paths.is_empty() {
        return Err(HostError::message("no files specified"));
    }
    let mut requested: Vec<String> = Vec::new();
    for raw in &paths {
        let raw = raw.trim();
        if raw.is_empty() {
            return Err(HostError::message("file path is empty"));
        }
        if !requested.iter().any(|existing| existing == raw) {
            requested.push(raw.to_string());
        }
    }
    let (meta, dir) = find_session(&host.home, session_id)?;
    let _lock = SessionLock::acquire(&dir, &meta.id)?;
    let mut meta = try_load_session(&dir)?.unwrap_or(meta);
    ensure_writable(&meta)?;
    let root = git_root(&meta)?;
    let timeline = timeline(&dir)?;
    let chain = pending_chain(&dir, &timeline)?;
    if chain.is_empty() {
        return Err(HostError::message(
            "this session has no pending file changes",
        ));
    }
    let mut available: Vec<String> = Vec::new();
    for step in &chain {
        for section in &step.sections {
            if !available.iter().any(|existing| existing == &section.path) {
                available.push(section.path.clone());
            }
        }
    }
    let mut planned: Vec<(String, String)> = Vec::with_capacity(requested.len());
    for raw in &requested {
        let path = normalize_requested(raw, &meta.cwd, &root, &available)?;
        if planned.iter().any(|(_, planned)| planned == &path) {
            continue;
        }
        let path_chain: Vec<ChainStep> = chain
            .iter()
            .filter_map(|step| {
                let sections: Vec<Section> = step
                    .sections
                    .iter()
                    .filter(|section| section.path == path)
                    .cloned()
                    .collect();
                (!sections.is_empty()).then_some(ChainStep {
                    step: step.step,
                    checkpoint: step.checkpoint,
                    sections,
                })
            })
            .collect();
        let summaries = simulate(&root, &path_chain)?;
        let summary = summaries
            .first()
            .ok_or_else(|| HostError::message(format!("no pending changes for {raw}")))?;
        if summary.binary || summary.status == "overwrite" {
            return Err(HostError::message(format!(
                "cannot revert {raw}: it has conflicting changes that need manual review"
            )));
        }
        if summary.status == "preserve" {
            return Err(HostError::message(format!(
                "cannot revert {raw}: it already matches its saved state"
            )));
        }
        planned.push((raw.clone(), path));
    }
    let summaries: Vec<FileSummary> = planned
        .iter()
        .map(|(_, path)| FileSummary {
            path: path.clone(),
            status: "restore",
            added: 0,
            removed: 0,
            binary: false,
        })
        .collect();
    let backup = Backup::capture(&root, &summaries)?;
    let meta_before = meta.clone();
    let changed_paths: Vec<String> = planned.iter().map(|(_, path)| path.clone()).collect();
    let result = (|| -> Result<(), HostError> {
        let patches = TempDir::new("apply")?;
        for (_, path) in &planned {
            let sections: Vec<&Section> = chain
                .iter()
                .flat_map(|step| step.sections.iter())
                .filter(|section| &section.path == path)
                .collect();
            apply_sections(&root, &sections, &patches)?;
        }
        backup.persist(&dir, &changed_paths)?;
        meta.updated_at = now_string();
        save_session(&dir, &meta)?;
        let mut log = EventLog::open(&dir)?;
        log.append(Event::Note {
            session_id: meta.id.clone(),
            message: format!("reverted {}", changed_paths.join(", ")),
            error: false,
        });
        if let Some(error) = log.write_error() {
            return Err(HostError::message(format!(
                "failed to write the session event log: {error}"
            )));
        }
        Ok(())
    })();
    match result {
        Ok(()) => Ok(planned.into_iter().map(|(raw, _)| raw).collect()),
        Err(error) => {
            let files = backup.restore(&root);
            meta = meta_before;
            let saved = save_session(&dir, &meta);
            let mut problems = Vec::new();
            if let Err(problem) = files {
                problems.push(format!("files: {problem}"));
            }
            if let Err(problem) = saved {
                problems.push(format!("session: {problem}"));
            }
            if problems.is_empty() {
                Err(error)
            } else {
                Err(HostError::message(format!(
                    "reverting failed ({error}) and rollback was incomplete ({}).",
                    problems.join("; ")
                )))
            }
        }
    }
}

fn pending_chain(dir: &Path, timeline: &Timeline) -> Result<Vec<ChainStep>, HostError> {
    if !timeline.checkpoints.is_empty() {
        let (_, chain) = load_chain(dir, timeline, 0)?;
        return Ok(chain);
    }
    let events = read_events(dir)?;
    let mut steps: Vec<u32> = Vec::new();
    for stored in events {
        if let Event::Changes { step, .. } = &stored.event {
            if !steps.contains(step) {
                steps.push(*step);
            }
        }
    }
    let mut chain = Vec::new();
    for step in steps.into_iter().rev() {
        let sections = load_step_sections(dir, step)?;
        chain.push(ChainStep {
            step,
            checkpoint: 0,
            sections,
        });
    }
    Ok(chain)
}

fn normalize_requested(
    raw: &str,
    cwd: &str,
    root: &Path,
    available: &[String],
) -> Result<String, HostError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(HostError::message("file path is empty"));
    }
    let raw_path = Path::new(raw);
    let cwd_path = Path::new(cwd);
    let canonical_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let canonical_cwd = cwd_path
        .canonicalize()
        .unwrap_or_else(|_| cwd_path.to_path_buf());
    let cwd_relative = canonical_cwd
        .strip_prefix(&canonical_root)
        .ok()
        .map(Path::to_path_buf);
    let mut candidates: Vec<String> = Vec::new();
    if raw_path.is_absolute() {
        if let Ok(relative) = raw_path.strip_prefix(&canonical_root) {
            let text = relative.to_string_lossy().replace('\\', "/");
            if safe_relative(&text) {
                candidates.push(text);
            }
        }
        if let (Some(cwd_relative), Ok(relative)) = (
            cwd_relative.as_deref(),
            raw_path.strip_prefix(&canonical_cwd),
        ) {
            if let Some(normalized) = lexical_join(cwd_relative, relative) {
                candidates.push(normalized);
            }
        }
    } else {
        let text = raw.replace('\\', "/");
        let text = text.strip_prefix("./").unwrap_or(&text).to_string();
        if safe_relative(&text) {
            candidates.push(text.clone());
        }
        if let Some(cwd_relative) = cwd_relative.as_deref() {
            if let Some(normalized) = lexical_join(cwd_relative, Path::new(&text)) {
                candidates.push(normalized);
            }
        }
    }
    for candidate in candidates {
        if available.iter().any(|path| path == &candidate) {
            return Ok(candidate);
        }
    }
    Err(HostError::message(format!("no pending changes for {raw}")))
}

fn lexical_join(base: &Path, relative: &Path) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    for component in base.components().chain(relative.components()) {
        match component {
            Component::Normal(value) => parts.push(value.to_string_lossy().into_owned()),
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop()?;
            }
            _ => return None,
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

use crate::view::*;
use dot_code_host::{
    ApprovalOutcome, ApprovalPolicy, CancelToken, ChangeStatus, CommitSummary, Event, FileChange,
    GitStatus, HighlightsStatus, ImageSummary, InboxStatus, ModelInfo, ProfileInfo, ProjectInfo,
    RecapStatus, RecoveryStatus, ReviewStatus, SessionMeta, SkillInfo, StoredEvent,
    ToolPermissionMatrix, TurnStats, UsageLimitStatus, UsageSummary, WorktreeList,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};

#[derive(Clone, Debug, Default)]
pub(crate) struct RetryTarget {
    pub(crate) turn: Option<u32>,
    pub(crate) text: String,
    pub(crate) images: Vec<ImageSummary>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct SessionData {
    events: Vec<UiEvent>,
    pub(crate) context_tokens: u64,
    pub(crate) context_window: Option<u64>,
    pub(crate) cost_usd: Option<f64>,
    pub(crate) error: Option<String>,
    pub(crate) approvals: Vec<UiApproval>,
    pub(crate) questions: Vec<UiQuestion>,
    pub(crate) tasks: Option<UiTaskList>,
    pub(crate) plans: Vec<UiPlan>,
    pub(crate) context_details: Option<UiContextDetails>,
    pub(crate) checkpoints: Vec<UiCheckpoint>,
    pub(crate) reconnect: Option<UiReconnect>,
}

impl SessionData {
    pub(crate) fn set_context_window(&mut self, window: Option<u64>) {
        self.context_window = window;
        if let Some(details) = self.context_details.as_mut() {
            details.compaction_threshold_tokens = window;
            details.free_tokens = window.map(|window| window.saturating_sub(self.context_tokens));
        }
    }

    pub(crate) fn from_meta(meta: &SessionMeta) -> Self {
        Self {
            events: Vec::new(),
            context_tokens: meta.usage.input_tokens + meta.usage.output_tokens,
            context_window: meta.context_window,
            cost_usd: meta.cost_usd,
            error: None,
            approvals: Vec::new(),
            questions: Vec::new(),
            tasks: None,
            plans: Vec::new(),
            context_details: None,
            checkpoints: Vec::new(),
            reconnect: None,
        }
    }

    pub(crate) fn from_events(meta: &SessionMeta, stored: &[StoredEvent]) -> Self {
        let mut data = Self::from_meta(meta);
        for event in stored {
            data.apply(&event.event, false);
        }
        data.set_context_window(meta.context_window);
        if meta.status != "running" {
            for event in &mut data.events {
                if matches!(event.kind, "assistant" | "thinking") {
                    event.streaming = false;
                }
                if event.kind == "tool" && event.running {
                    event.running = false;
                    if event.status.is_empty() {
                        event.status = "stopped".to_string();
                    }
                }
            }
        }
        data
    }

    pub(crate) fn apply(&mut self, event: &Event, live: bool) {
        match event {
            Event::Session { .. } | Event::TurnStarted { .. } | Event::ContextEdited { .. } => {}
            Event::ReasoningDelta { delta, .. } => {
                if let Some(last) = self
                    .events
                    .last_mut()
                    .filter(|event| event.kind == "thinking" && event.streaming)
                {
                    last.text.push_str(delta);
                } else {
                    let mut thinking = UiEvent::new("thinking");
                    thinking.text = delta.clone();
                    thinking.streaming = true;
                    self.events.push(thinking);
                }
            }
            Event::UserMessage {
                text, images, turn, ..
            } => {
                self.finish_thinking();
                let mut event = UiEvent::user(text);
                event.images = images.iter().map(UiImage::from).collect();
                event.turn = *turn;
                self.events.push(event);
            }
            Event::TextDelta { delta, .. } => {
                self.finish_thinking();
                if let Some(last) = self
                    .events
                    .last_mut()
                    .filter(|event| event.kind == "assistant" && event.streaming)
                {
                    last.text.push_str(delta);
                } else {
                    self.events.push(UiEvent::assistant(delta, true));
                }
            }
            Event::AssistantMessage { text, .. } => {
                self.finish_thinking();
                if text.is_empty() {
                    return;
                }
                if let Some(last) = self
                    .events
                    .last_mut()
                    .filter(|event| event.kind == "assistant" && event.streaming)
                {
                    last.text = text.clone();
                    last.streaming = false;
                } else {
                    self.events.push(UiEvent::assistant(text, false));
                }
            }
            Event::ToolStarted {
                call_id,
                command,
                description,
                ..
            } => {
                self.events
                    .push(UiEvent::tool(call_id, command, description));
            }
            Event::ToolFinished {
                call_id,
                description,
                exit_code,
                status,
                duration_ms,
                output_path,
                output_preview,
                ..
            } => {
                if let Some(tool) = self
                    .events
                    .iter_mut()
                    .rev()
                    .find(|event| event.kind == "tool" && event.call_id == *call_id)
                {
                    if !description.is_empty() {
                        tool.description = description.clone();
                    }
                    tool.running = false;
                    tool.exit_code = *exit_code;
                    tool.status = status.clone();
                    tool.duration_ms = *duration_ms;
                    tool.output_path = output_path.clone();
                    tool.output_preview = output_preview.clone();
                } else {
                    let mut tool = UiEvent::tool(call_id, "", description);
                    tool.running = false;
                    tool.exit_code = *exit_code;
                    tool.status = status.clone();
                    tool.duration_ms = *duration_ms;
                    tool.output_path = output_path.clone();
                    tool.output_preview = output_preview.clone();
                    self.events.push(tool);
                }
            }
            Event::Changes {
                call_id,
                step,
                patch_path,
                files,
                ..
            } => {
                let changed = files.iter().map(UiFileChange::from).collect::<Vec<_>>();
                if let Some(tool) = self
                    .events
                    .iter_mut()
                    .rev()
                    .find(|event| event.kind == "tool" && event.call_id == *call_id)
                {
                    tool.step = *step;
                    tool.patch_path = patch_path.clone();
                    tool.files.extend(changed);
                } else {
                    let mut tool = UiEvent::tool(call_id, "", "");
                    tool.running = false;
                    tool.status = "changed".to_string();
                    tool.step = *step;
                    tool.patch_path = patch_path.clone();
                    tool.files = changed;
                    self.events.push(tool);
                }
            }
            Event::UsageUpdated {
                context_tokens,
                context_window,
                context,
                ..
            } => {
                self.context_tokens = *context_tokens;
                self.context_window = *context_window;
                if let Some(context) = context {
                    self.context_details = Some(UiContextDetails::from(context));
                }
            }
            Event::ApprovalRequested { request, .. } => {
                self.approvals.push(UiApproval::from(request));
            }
            Event::ApprovalResolved { resolution, .. } => {
                if let Some(approval) = self
                    .approvals
                    .iter_mut()
                    .find(|approval| approval.request.id == resolution.request_id)
                {
                    approval.resolution = Some(UiApprovalResolution::from(resolution));
                    let text = format!(
                        "approval {} · {}",
                        approval_outcome_label(resolution.outcome),
                        approval.request.title
                    );
                    let error = matches!(
                        resolution.outcome,
                        ApprovalOutcome::Denied
                            | ApprovalOutcome::Expired
                            | ApprovalOutcome::Cancelled
                    );
                    self.events.push(UiEvent::note(&text, error));
                }
            }
            Event::QuestionRequested { request, .. } => {
                self.questions.push(UiQuestion {
                    request: UiQuestionRequest::from(request),
                    response: None,
                });
            }
            Event::QuestionResolved { response, .. } => {
                if let Some(question) = self
                    .questions
                    .iter_mut()
                    .find(|question| question.request.id == response.request_id)
                {
                    question.response = Some(UiQuestionResponse::from(response));
                    let text = format!(
                        "question {} · {}",
                        question_outcome_label(response.outcome),
                        question.request.title
                    );
                    self.events.push(UiEvent::note(&text, false));
                }
            }
            Event::TasksUpdated { tasks, .. } => {
                self.tasks = Some(UiTaskList::from(tasks));
            }
            Event::PlanUpdated { plan, .. } => {
                let next = UiPlan::from(plan);
                if let Some(existing) = self
                    .plans
                    .iter_mut()
                    .find(|existing| existing.id == next.id)
                {
                    *existing = next;
                } else {
                    self.plans.push(next);
                }
            }
            Event::ReconnectChanged { status, .. } => {
                self.reconnect = Some(UiReconnect::from(status));
            }
            Event::CheckpointCreated { checkpoint, .. } => {
                self.checkpoints.push(UiCheckpoint::from(checkpoint));
            }
            Event::RewindApplied {
                turn,
                reverted_checkpoint_ids,
                restored_context_tokens,
                ..
            } => {
                for checkpoint in &mut self.checkpoints {
                    if reverted_checkpoint_ids.contains(&checkpoint.id) {
                        checkpoint.reverted = true;
                    }
                }
                self.context_tokens = u64::from(*restored_context_tokens);
                if let Some(index) = self
                    .events
                    .iter()
                    .rposition(|event| event.kind == "user" && event.turn == Some(*turn))
                {
                    self.events.truncate(index);
                }
            }
            Event::TurnFinished {
                status,
                usage,
                cost_usd,
                ..
            } => {
                if self.context_tokens == 0 {
                    self.context_tokens = usage.input_tokens + usage.output_tokens;
                }
                if let (true, Some(cost)) = (live, *cost_usd) {
                    self.cost_usd = Some(self.cost_usd.unwrap_or(0.0) + cost);
                }
                if status == "cancelled" {
                    self.events.push(UiEvent::cancelled());
                }
            }
            Event::Note { message, error, .. } => {
                self.events.push(UiEvent::note(message, *error));
            }
            Event::Error { message, .. } => {
                self.error = Some(message.clone());
            }
        }
    }

    pub(crate) fn finish_live(&mut self) {
        for event in &mut self.events {
            if matches!(event.kind, "assistant" | "thinking") {
                event.streaming = false;
            }
            if event.kind == "tool" && event.running {
                event.running = false;
                event.status = "stopped".to_string();
            }
        }
    }

    fn finish_thinking(&mut self) {
        if let Some(event) = self
            .events
            .last_mut()
            .filter(|event| event.kind == "thinking" && event.streaming)
        {
            event.streaming = false;
        }
    }

    pub(crate) fn has_pending_interaction(&self) -> bool {
        self.approvals
            .iter()
            .any(|approval| approval.resolution.is_none())
            || self
                .questions
                .iter()
                .any(|question| question.response.is_none())
    }

    fn retry_user_index(&self, status: &str) -> Option<usize> {
        if !matches!(status, "cancelled" | "error" | "failed") {
            return None;
        }
        let end = if status == "cancelled" {
            self.events
                .iter()
                .rposition(|event| event.kind == "cancelled")?
        } else {
            self.events.len()
        };
        self.events[..end]
            .iter()
            .rposition(|event| event.kind == "user")
    }

    pub(crate) fn retry_text(&self, status: &str) -> Option<String> {
        let index = self.retry_user_index(status)?;
        Some(self.events[index].text.clone())
    }

    pub(crate) fn retry_target(&self, status: &str) -> Option<RetryTarget> {
        let index = self.retry_user_index(status)?;
        let event = &self.events[index];
        let images = event
            .images
            .iter()
            .map(|image| ImageSummary {
                name: image.name.clone(),
                mime: image.mime.clone(),
                bytes: image.bytes,
                original_bytes: image.original_bytes,
                resized: image.resized,
                data_url: image.data_url.clone(),
            })
            .collect();
        Some(RetryTarget {
            turn: event.turn,
            text: event.text.clone(),
            images,
        })
    }

    fn checkpoints_snapshot(&self) -> Vec<UiCheckpoint> {
        let mut checkpoints = self.checkpoints.clone();
        let current = checkpoints
            .iter()
            .rposition(|checkpoint| !checkpoint.reverted);
        for (index, checkpoint) in checkpoints.iter_mut().enumerate() {
            checkpoint.current = Some(index) == current;
        }
        checkpoints
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ModelCatalog {
    pub(crate) connection: String,
    pub(crate) loading: bool,
    pub(crate) models: Vec<ModelInfo>,
    pub(crate) error: Option<String>,
    #[serde(skip)]
    pub(crate) request: u64,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct PendingModel {
    pub(crate) connection: Option<String>,
    pub(crate) model: Option<String>,
    pub(crate) effort: Option<Option<String>>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiPendingModel {
    pub(crate) connection: String,
    pub(crate) model: String,
    pub(crate) reasoning_effort: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ModelProbe {
    pub(crate) key: String,
    pub(crate) request: u64,
    pub(crate) loading: bool,
    pub(crate) models: Vec<ModelInfo>,
    pub(crate) error: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OAuthState {
    pub(crate) pending: bool,
    pub(crate) url: Option<String>,
    pub(crate) message: Option<String>,
    pub(crate) error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReviewState {
    pub(crate) loading: bool,
    pub(crate) cwd: String,
    pub(crate) status: ReviewStatus,
    pub(crate) error: Option<String>,
}

impl Default for ReviewState {
    fn default() -> Self {
        Self {
            loading: false,
            cwd: String::new(),
            status: ReviewStatus {
                reason: Some("PR status has not been loaded.".to_string()),
                ..ReviewStatus::default()
            },
            error: None,
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct RevisionSignal {
    revision: Mutex<u64>,
    ready: Condvar,
}

impl RevisionSignal {
    pub(crate) fn notify(&self) {
        let mut revision = self
            .revision
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *revision = revision.wrapping_add(1);
        self.ready.notify_all();
    }

    pub(crate) fn current(&self) -> u64 {
        *self
            .revision
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(crate) fn wait(&self, seen: u64) -> u64 {
        let mut revision = self
            .revision
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        while *revision == seen {
            revision = self
                .ready
                .wait(revision)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        *revision
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct State {
    pub(crate) revision: u64,
    pub(crate) loading_sessions: BTreeSet<String>,
    pub(crate) error: Option<String>,
    pub(crate) default_model: String,
    pub(crate) default_connection: Option<String>,
    pub(crate) sessions: Vec<SessionMeta>,
    pub(crate) active: Option<String>,
    pub(crate) cache: BTreeMap<String, SessionData>,
    pub(crate) running: BTreeSet<String>,
    pub(crate) cancelling: BTreeSet<String>,
    pub(crate) query: String,
    pub(crate) profiles: Vec<ProfileInfo>,
    pub(crate) recent_dirs: Vec<String>,
    pub(crate) ignored_projects: Vec<String>,
    pub(crate) project_meta: BTreeMap<String, ProjectInfo>,
    pub(crate) cwd: String,
    pub(crate) project_root: String,
    pub(crate) trusted: bool,
    pub(crate) current_project: String,
    pub(crate) all_sessions: bool,
    pub(crate) archived_view: bool,
    pub(crate) initialized: bool,
    pub(crate) models: ModelCatalog,
    pub(crate) model_catalogs: BTreeMap<String, ModelCatalog>,
    pub(crate) pending_models: BTreeMap<String, PendingModel>,
    pub(crate) model_probes: BTreeMap<String, ModelProbe>,
    pub(crate) next_model_request: u64,
    pub(crate) oauth: OAuthState,
    pub(crate) approval_policy: ApprovalPolicy,
    pub(crate) git: GitStatus,
    pub(crate) commit: CommitSummary,
    pub(crate) worktrees: WorktreeList,
    pub(crate) skills: Vec<SkillInfo>,
    pub(crate) review: ReviewState,
    pub(crate) tool_permissions: ToolPermissionMatrix,
    pub(crate) recovery: RecoveryStatus,
    pub(crate) highlights: HighlightsStatus,
    pub(crate) inbox: InboxStatus,
    pub(crate) usage: UsageSummary,
    pub(crate) usage_limit: UsageLimitStatus,
    pub(crate) turn_stats: TurnStats,
    pub(crate) recap: RecapStatus,
    pub(crate) suggestion_cache: BTreeMap<(String, u32), UiSuggestion>,
    pub(crate) suggestion_last: Option<UiSuggestion>,
    pub(crate) suggestion_cancels: BTreeMap<(String, u32), CancelToken>,
    pub(crate) shell: Option<ShellState>,
    pub(crate) signal: Option<Arc<RevisionSignal>>,
}

impl State {
    pub(crate) fn apply_stored(&mut self, session_id: &str, stored: &StoredEvent, live: bool) {
        if live {
            self.loading_sessions.remove(session_id);
            self.sync_meta(session_id, &stored.event);
        }
        self.cache
            .entry(session_id.to_string())
            .or_default()
            .apply(&stored.event, live);
        self.bump();
    }

    pub(crate) fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        if let Some(signal) = &self.signal {
            signal.notify();
        }
    }

    fn sync_meta(&mut self, session_id: &str, event: &Event) {
        let Some(meta) = self.sessions.iter_mut().find(|meta| meta.id == session_id) else {
            return;
        };
        match event {
            Event::Session { title, .. } => meta.title = title.clone(),
            Event::TurnFinished { status, .. } => meta.status = status.clone(),
            Event::Error { .. } => meta.status = "error".to_string(),
            _ => {}
        }
    }

    pub(crate) fn snapshot(&self) -> Snapshot {
        let active_meta = self
            .active
            .as_deref()
            .and_then(|id| self.sessions.iter().find(|meta| meta.id == id));
        let active_data = self.active.as_deref().and_then(|id| self.cache.get(id));
        let active_running = self
            .active
            .as_ref()
            .is_some_and(|id| self.running.contains(id));
        let active_cancelling = self
            .active
            .as_ref()
            .is_some_and(|id| self.cancelling.contains(id));
        let active_loading = self
            .active
            .as_ref()
            .is_some_and(|id| self.loading_sessions.contains(id));
        let query = self.query.trim().to_lowercase();
        let status = if active_running {
            if active_cancelling {
                "cancelling"
            } else if active_data.is_some_and(SessionData::has_pending_interaction) {
                "waiting"
            } else {
                "running"
            }
        } else {
            active_meta
                .map(|meta| meta.status.as_str())
                .unwrap_or("idle")
        };
        let retry_text = if active_running {
            None
        } else {
            active_data.and_then(|data| data.retry_text(status))
        };
        let branch_for = |cwd: &str| {
            self.project_meta
                .get(cwd)
                .and_then(|info| info.branch.clone())
                .unwrap_or_default()
        };
        let session_row = |meta: &SessionMeta| SessionRow {
            id: meta.id.clone(),
            title: meta.title.clone(),
            model: if meta.model.is_empty() {
                self.default_model.clone()
            } else {
                meta.model.clone()
            },
            status: meta.status.clone(),
            updated_at: meta.updated_at.clone(),
            running: self.running.contains(&meta.id),
            cancelling: self.cancelling.contains(&meta.id),
            cwd: meta.cwd.clone(),
            branch: branch_for(&meta.cwd),
            archived: meta.archived,
            pinned: meta.pinned,
            no_project: meta.no_project,
        };
        let conversation_cwds: Vec<&str> = self
            .sessions
            .iter()
            .filter(|meta| meta.no_project)
            .map(|meta| meta.cwd.as_str())
            .collect();
        let is_conversation_cwd = |cwd: &str| conversation_cwds.contains(&cwd);
        let conversations = self
            .sessions
            .iter()
            .filter(|meta| {
                meta.no_project
                    && meta.archived == self.archived_view
                    && session_matches(meta, &self.default_model, &query, "")
            })
            .map(&session_row)
            .collect::<Vec<_>>();
        let ignored_dir = |cwd: &str| self.ignored_projects.iter().any(|ignored| ignored == cwd);
        let mut scope_cwds = Vec::new();
        let mut push_cwd = |value: &str| {
            if !value.is_empty()
                && !is_conversation_cwd(value)
                && !ignored_dir(value)
                && !scope_cwds.iter().any(|existing| existing == value)
            {
                scope_cwds.push(value.to_string());
            }
        };
        if self.all_sessions {
            for dir in &self.recent_dirs {
                push_cwd(dir);
            }
            for meta in &self.sessions {
                if meta.archived == self.archived_view && !meta.no_project {
                    push_cwd(&meta.cwd);
                }
            }
            push_cwd(&self.current_project);
        } else if !self.current_project.is_empty() {
            push_cwd(&self.current_project);
        }
        let mut projects = Vec::new();
        for cwd in scope_cwds {
            let sessions = self
                .sessions
                .iter()
                .filter(|meta| meta.cwd == cwd && !meta.no_project)
                .filter(|meta| meta.archived == self.archived_view)
                .filter(|meta| {
                    session_matches(meta, &self.default_model, &query, &branch_for(&meta.cwd))
                })
                .map(&session_row)
                .collect::<Vec<_>>();
            if (query.is_empty() && !self.archived_view) || !sessions.is_empty() {
                projects.push(self.project_row(&cwd, sessions));
            }
        }
        let mut sessions = projects
            .iter()
            .flat_map(|project| project.sessions.iter().cloned())
            .collect::<Vec<_>>();
        sessions.extend(conversations.iter().cloned());
        let visible_ids = sessions
            .iter()
            .map(|session| session.id.as_str())
            .collect::<BTreeSet<_>>();
        let attention_sessions = self
            .sessions
            .iter()
            .filter(|meta| !visible_ids.contains(meta.id.as_str()))
            .filter(|meta| {
                self.running.contains(&meta.id)
                    || (meta.archived == self.archived_view
                        && matches!(
                            meta.status.as_str(),
                            "error" | "failed" | "interrupted" | "cancelled" | "stopped"
                        ))
            })
            .map(&session_row)
            .collect::<Vec<_>>();
        let current_project = if self.current_project.is_empty()
            || is_conversation_cwd(&self.current_project)
            || ignored_dir(&self.current_project)
        {
            ProjectRow::empty()
        } else {
            let mut row = self.project_row(&self.current_project, Vec::new());
            if !self.project_meta.contains_key(&self.current_project) {
                row.root = self.project_root.clone();
                row.trusted = self.trusted;
            }
            row
        };
        let mut catalog_cwds = Vec::new();
        let mut push_catalog = |value: &str| {
            if !value.is_empty()
                && !is_conversation_cwd(value)
                && !ignored_dir(value)
                && !catalog_cwds.iter().any(|existing| existing == value)
            {
                catalog_cwds.push(value.to_string());
            }
        };
        for dir in &self.recent_dirs {
            push_catalog(dir);
        }
        for meta in &self.sessions {
            if !meta.no_project {
                push_catalog(&meta.cwd);
            }
        }
        push_catalog(&self.current_project);
        let project_catalog = catalog_cwds
            .iter()
            .map(|cwd| self.project_row(cwd, Vec::new()))
            .collect();
        let suggestion = match &self.active {
            Some(active) => self
                .suggestion_cache
                .iter()
                .filter(|((session, _), _)| session == active)
                .max_by_key(|((_, turn), _)| *turn)
                .map(|(_, suggestion)| suggestion.clone())
                .or_else(|| {
                    self.suggestion_last
                        .as_ref()
                        .filter(|suggestion| &suggestion.session_id == active)
                        .cloned()
                }),
            None => self.suggestion_last.clone(),
        };
        let shell_running = self.shell.as_ref().map(|shell| ShellRunning {
            session_id: shell.session_id.clone(),
            command: shell.command.clone(),
            share: shell.share,
        });
        let pending = self
            .active
            .as_deref()
            .and_then(|id| self.pending_models.get(id));
        let model = pending
            .and_then(|pending| pending.model.clone())
            .or_else(|| {
                active_meta.map(|meta| {
                    if meta.model.is_empty() {
                        self.default_model.clone()
                    } else {
                        meta.model.clone()
                    }
                })
            })
            .filter(|model| !model.is_empty())
            .or_else(|| (!self.default_model.is_empty()).then(|| self.default_model.clone()))
            .unwrap_or_else(|| "NO MODEL".to_string());
        let connection = pending
            .and_then(|pending| pending.connection.clone())
            .or_else(|| active_meta.and_then(|meta| meta.connection.clone()))
            .or_else(|| self.default_connection.clone())
            .unwrap_or_default();
        let reasoning_effort = pending
            .and_then(|pending| pending.effort.clone())
            .unwrap_or_else(|| match active_meta {
                Some(meta) => meta.reasoning_effort.clone(),
                None => self
                    .profiles
                    .iter()
                    .find(|profile| profile.name == connection)
                    .and_then(|profile| profile.reasoning_effort.clone()),
            });
        let reasoning_efforts = if model == "NO MODEL" {
            Vec::new()
        } else {
            let reported = self
                .models
                .connection
                .eq(&connection)
                .then(|| {
                    self.models
                        .models
                        .iter()
                        .find(|item| item.id == model)
                        .and_then(|info| info.reasoning_efforts.clone())
                })
                .flatten()
                .or_else(|| {
                    self.model_catalogs.get(&connection).and_then(|catalog| {
                        catalog
                            .models
                            .iter()
                            .find(|item| item.id == model)
                            .and_then(|info| info.reasoning_efforts.clone())
                    })
                });
            reported.unwrap_or_else(|| dot_code_host::reasoning_efforts_for(&model))
        };
        let pending_row = pending.map(|_| UiPendingModel {
            connection: connection.clone(),
            model: model.clone(),
            reasoning_effort: reasoning_effort.clone(),
        });
        Snapshot {
            revision: self.revision,
            loading: active_loading && active_running,
            error: active_data
                .and_then(|data| data.error.clone())
                .or_else(|| self.error.clone()),
            busy: !self.running.is_empty(),
            running: active_running,
            cancelling: active_cancelling,
            sessions,
            conversations,
            attention_sessions,
            total_sessions: self.sessions.len(),
            query: self.query.clone(),
            active_id: self.active.clone(),
            active_archived: active_meta.is_some_and(|meta| meta.archived),
            connection,
            cwd: active_meta
                .map(|meta| meta.cwd.clone())
                .filter(|cwd| !cwd.is_empty())
                .unwrap_or_else(|| current_project.cwd.clone()),
            project_root: current_project.root.clone(),
            trusted: current_project.trusted,
            recent_dirs: self
                .recent_dirs
                .iter()
                .filter(|dir| !is_conversation_cwd(dir))
                .cloned()
                .collect(),
            current_project,
            projects,
            project_catalog,
            all_sessions: self.all_sessions,
            archived_view: self.archived_view,
            profiles: self.profiles.clone(),
            models: self.models.clone(),
            model_catalogs: self.model_catalogs.clone(),
            pending: pending_row,
            model_probes: self.model_probes.clone(),
            oauth: self.oauth.clone(),
            approval_policy: self.approval_policy.as_str().to_string(),
            retry_text,
            title: active_meta
                .map(|meta| meta.title.clone())
                .unwrap_or_else(|| "NEW CHAT".to_string()),
            model,
            status: status.to_string(),
            context_tokens: active_data.map_or(0, |data| data.context_tokens),
            context_window: active_data.and_then(|data| data.context_window),
            cost_usd: active_data.and_then(|data| data.cost_usd),
            reasoning_effort,
            reasoning_efforts,
            approvals: active_data
                .map(|data| data.approvals.clone())
                .unwrap_or_default(),
            questions: active_data
                .map(|data| data.questions.clone())
                .unwrap_or_default(),
            tasks: active_data.and_then(|data| data.tasks.clone()),
            plans: active_data
                .map(|data| data.plans.clone())
                .unwrap_or_default(),
            context_details: active_data.and_then(|data| data.context_details.clone()),
            checkpoints: active_data
                .map(|data| data.checkpoints_snapshot())
                .unwrap_or_default(),
            reconnect: active_data.and_then(|data| data.reconnect.clone()),
            events: active_data
                .map(|data| data.events.clone())
                .unwrap_or_default(),
            git: self.git.clone(),
            commit: self.commit.clone(),
            worktrees: self.worktrees.clone(),
            skills: self.skills.iter().map(UiSkill::from).collect(),
            review: self.review.clone(),
            tool_permissions: self.tool_permissions.clone(),
            recovery: self.recovery.clone(),
            highlights: self.highlights.clone(),
            inbox: self.inbox.clone(),
            usage: self.usage.clone(),
            usage_limit: self.usage_limit.clone(),
            turn_stats: self.turn_stats.clone(),
            recap: self.recap.clone(),
            suggestion,
            shell_running,
        }
    }

    pub(crate) fn retry_target_for_active(&self) -> Option<(String, RetryTarget)> {
        let active = self.active.as_deref()?;
        if self.running.contains(active) {
            return None;
        }
        let meta = self.sessions.iter().find(|meta| meta.id == active)?;
        let data = self.cache.get(active)?;
        Some((active.to_string(), data.retry_target(&meta.status)?))
    }

    fn project_row(&self, cwd: &str, sessions: Vec<SessionRow>) -> ProjectRow {
        let info = self.project_meta.get(cwd);
        ProjectRow {
            cwd: cwd.to_string(),
            name: project_name(cwd),
            root: info
                .map(|project| project.root.clone())
                .unwrap_or_else(|| cwd.to_string()),
            branch: info
                .and_then(|project| project.branch.clone())
                .unwrap_or_default(),
            trusted: info.is_some_and(|project| project.trusted),
            exists: info.is_none_or(|project| project.exists),
            sessions,
            archived_count: self
                .sessions
                .iter()
                .filter(|meta| meta.cwd == cwd && !meta.no_project && meta.archived)
                .count() as u32,
        }
    }
}

fn project_name(cwd: &str) -> String {
    let path = Path::new(cwd);
    path.file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(cwd)
        .to_string()
}

fn session_matches(meta: &SessionMeta, default_model: &str, query: &str, branch: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let model = if meta.model.is_empty() {
        default_model
    } else {
        meta.model.as_str()
    };
    [
        meta.title.as_str(),
        model,
        meta.status.as_str(),
        meta.id.as_str(),
        meta.cwd.as_str(),
        branch,
    ]
    .iter()
    .any(|value| value.to_lowercase().contains(query))
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiSuggestion {
    pub(crate) session_id: String,
    pub(crate) turn: u32,
    pub(crate) status: String,
    pub(crate) text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellRunning {
    pub(crate) session_id: String,
    pub(crate) command: String,
    pub(crate) share: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct ShellState {
    pub(crate) session_id: String,
    pub(crate) command: String,
    pub(crate) share: bool,
    pub(crate) run_id: u64,
    pub(crate) cancel: CancelToken,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Snapshot {
    revision: u64,
    loading: bool,
    error: Option<String>,
    busy: bool,
    running: bool,
    cancelling: bool,
    sessions: Vec<SessionRow>,
    conversations: Vec<SessionRow>,
    attention_sessions: Vec<SessionRow>,
    total_sessions: usize,
    query: String,
    active_id: Option<String>,
    active_archived: bool,
    connection: String,
    cwd: String,
    project_root: String,
    trusted: bool,
    recent_dirs: Vec<String>,
    current_project: ProjectRow,
    projects: Vec<ProjectRow>,
    project_catalog: Vec<ProjectRow>,
    all_sessions: bool,
    archived_view: bool,
    profiles: Vec<ProfileInfo>,
    models: ModelCatalog,
    model_catalogs: BTreeMap<String, ModelCatalog>,
    pending: Option<UiPendingModel>,
    model_probes: BTreeMap<String, ModelProbe>,
    oauth: OAuthState,
    approval_policy: String,
    retry_text: Option<String>,
    title: String,
    model: String,
    status: String,
    context_tokens: u64,
    context_window: Option<u64>,
    cost_usd: Option<f64>,
    reasoning_effort: Option<String>,
    reasoning_efforts: Vec<String>,
    approvals: Vec<UiApproval>,
    questions: Vec<UiQuestion>,
    tasks: Option<UiTaskList>,
    plans: Vec<UiPlan>,
    context_details: Option<UiContextDetails>,
    checkpoints: Vec<UiCheckpoint>,
    reconnect: Option<UiReconnect>,
    events: Vec<UiEvent>,
    git: GitStatus,
    commit: CommitSummary,
    worktrees: WorktreeList,
    skills: Vec<UiSkill>,
    review: ReviewState,
    tool_permissions: ToolPermissionMatrix,
    recovery: RecoveryStatus,
    highlights: HighlightsStatus,
    inbox: InboxStatus,
    usage: UsageSummary,
    usage_limit: UsageLimitStatus,
    turn_stats: TurnStats,
    recap: RecapStatus,
    suggestion: Option<UiSuggestion>,
    shell_running: Option<ShellRunning>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionRow {
    id: String,
    title: String,
    model: String,
    status: String,
    updated_at: String,
    running: bool,
    cancelling: bool,
    cwd: String,
    branch: String,
    archived: bool,
    pinned: bool,
    no_project: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProjectRow {
    cwd: String,
    name: String,
    root: String,
    branch: String,
    trusted: bool,
    exists: bool,
    sessions: Vec<SessionRow>,
    archived_count: u32,
}

impl ProjectRow {
    fn empty() -> Self {
        Self {
            exists: false,
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct UiEvent {
    kind: &'static str,
    turn: Option<u32>,
    text: String,
    images: Vec<UiImage>,
    streaming: bool,
    call_id: String,
    command: String,
    description: String,
    status: String,
    running: bool,
    exit_code: Option<i32>,
    duration_ms: u64,
    output_path: String,
    output_preview: String,
    step: u32,
    patch_path: String,
    files: Vec<UiFileChange>,
    error: bool,
}

impl UiEvent {
    fn new(kind: &'static str) -> Self {
        Self {
            kind,
            turn: None,
            text: String::new(),
            images: Vec::new(),
            streaming: false,
            call_id: String::new(),
            command: String::new(),
            description: String::new(),
            status: String::new(),
            running: false,
            exit_code: None,
            duration_ms: 0,
            output_path: String::new(),
            output_preview: String::new(),
            step: 0,
            patch_path: String::new(),
            files: Vec::new(),
            error: false,
        }
    }

    fn user(text: &str) -> Self {
        let mut event = Self::new("user");
        event.text = text.to_string();
        event
    }

    fn assistant(text: &str, streaming: bool) -> Self {
        let mut event = Self::new("assistant");
        event.text = text.to_string();
        event.streaming = streaming;
        event
    }

    fn tool(call_id: &str, command: &str, description: &str) -> Self {
        let mut event = Self::new("tool");
        event.call_id = call_id.to_string();
        event.command = command.to_string();
        event.description = description.to_string();
        event.running = true;
        event
    }

    fn note(text: &str, error: bool) -> Self {
        let mut event = Self::new("note");
        event.text = text.to_string();
        event.error = error;
        event
    }

    fn cancelled() -> Self {
        let mut event = Self::new("cancelled");
        event.text = "Turn cancelled".to_string();
        event
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct UiSkill {
    name: String,
    description: String,
    path: String,
    scope: String,
    model_invocation: bool,
    content: String,
}

impl From<&SkillInfo> for UiSkill {
    fn from(skill: &SkillInfo) -> Self {
        Self {
            name: skill.name.clone(),
            description: skill.description.clone(),
            path: skill.path.display().to_string(),
            scope: skill.scope.clone(),
            model_invocation: skill.model_invocation,
            content: skill.content.clone(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct UiImage {
    name: String,
    mime: String,
    bytes: u64,
    original_bytes: u64,
    resized: bool,
    data_url: Option<String>,
}

impl From<&ImageSummary> for UiImage {
    fn from(image: &ImageSummary) -> Self {
        Self {
            name: image.name.clone(),
            mime: image.mime.clone(),
            bytes: image.bytes,
            original_bytes: image.original_bytes,
            resized: image.resized,
            data_url: image.data_url.clone(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct UiFileChange {
    path: String,
    status: &'static str,
    added: u32,
    removed: u32,
    binary: bool,
}

impl From<&FileChange> for UiFileChange {
    fn from(change: &FileChange) -> Self {
        Self {
            path: change.path.clone(),
            status: match change.status {
                ChangeStatus::Added => "added",
                ChangeStatus::Modified => "modified",
                ChangeStatus::Deleted => "deleted",
            },
            added: change.added,
            removed: change.removed,
            binary: change.binary,
        }
    }
}

pub(crate) fn snapshot_json(state: &State) -> String {
    snapshot_json_from(&state.snapshot())
}

pub(crate) fn snapshot_json_from(snapshot: &Snapshot) -> String {
    serde_json::to_string(snapshot).unwrap_or_else(|_| "{}".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dot_code_host::{
        ApprovalAction, ApprovalKind, ApprovalOutcome, ApprovalRequest, ApprovalResolution,
        ApprovalRisk, Checkpoint, Usage,
    };

    #[test]
    fn reasoning_deltas_stay_live_until_text_starts() {
        let mut data = SessionData::default();
        data.apply(
            &Event::ReasoningDelta {
                session_id: "session".to_string(),
                delta: "first ".to_string(),
            },
            true,
        );
        data.apply(
            &Event::ReasoningDelta {
                session_id: "session".to_string(),
                delta: "second".to_string(),
            },
            true,
        );
        assert_eq!(data.events.len(), 1);
        assert_eq!(data.events[0].kind, "thinking");
        assert_eq!(data.events[0].text, "first second");
        assert!(data.events[0].streaming);
        data.apply(
            &Event::TextDelta {
                session_id: "session".to_string(),
                delta: "answer".to_string(),
            },
            true,
        );
        assert_eq!(data.events.len(), 2);
        assert!(!data.events[0].streaming);
        assert_eq!(data.events[0].text, "first second");
        assert_eq!(data.events[1].kind, "assistant");
        assert!(data.events[1].streaming);
    }

    #[test]
    fn streaming_reply_finalizes_into_one_assistant_event() {
        let mut data = SessionData::default();
        data.apply(
            &Event::TextDelta {
                session_id: "session".to_string(),
                delta: "hel".to_string(),
            },
            true,
        );
        data.apply(
            &Event::TextDelta {
                session_id: "session".to_string(),
                delta: "lo".to_string(),
            },
            true,
        );
        assert_eq!(data.events.len(), 1);
        assert_eq!(data.events[0].text, "hello");
        assert!(data.events[0].streaming);

        data.apply(
            &Event::AssistantMessage {
                session_id: "session".to_string(),
                text: "hello".to_string(),
            },
            true,
        );
        assert_eq!(data.events.len(), 1);
        assert_eq!(data.events[0].kind, "assistant");
        assert!(!data.events[0].streaming);
    }

    #[test]
    fn tool_finish_and_changes_merge_into_the_started_call() {
        let mut data = SessionData::default();
        data.apply(
            &Event::ToolStarted {
                session_id: "session".to_string(),
                call_id: "call".to_string(),
                command: "cargo test".to_string(),
                description: "Run the test suite".to_string(),
            },
            true,
        );
        data.apply(
            &Event::ToolFinished {
                session_id: "session".to_string(),
                call_id: "call".to_string(),
                description: "Run the test suite".to_string(),
                exit_code: Some(0),
                status: "ok".to_string(),
                duration_ms: 140,
                output_path: "/tmp/output.txt".to_string(),
                output_preview: "ok".to_string(),
            },
            true,
        );
        data.apply(
            &Event::Changes {
                session_id: "session".to_string(),
                step: 1,
                call_id: "call".to_string(),
                patch_path: "/tmp/patch.diff".to_string(),
                files: vec![FileChange {
                    path: "src/lib.rs".to_string(),
                    status: ChangeStatus::Modified,
                    added: 2,
                    removed: 1,
                    binary: false,
                }],
            },
            true,
        );
        data.apply(
            &Event::UsageUpdated {
                session_id: "session".to_string(),
                usage: Usage::default(),
                cost_usd: Some(0.1),
                context_tokens: 42,
                context_window: Some(128_000),
                context: None,
            },
            true,
        );

        assert_eq!(data.events.len(), 1);
        let tool = &data.events[0];
        assert_eq!(tool.kind, "tool");
        assert_eq!(tool.command, "cargo test");
        assert_eq!(tool.description, "Run the test suite");
        assert!(!tool.running);
        assert_eq!(tool.exit_code, Some(0));
        assert_eq!(tool.files.len(), 1);
        assert_eq!(tool.files[0].path, "src/lib.rs");
        assert_eq!(tool.step, 1);
        assert_eq!(tool.patch_path, "/tmp/patch.diff");
        assert_eq!(data.context_tokens, 42);
        assert_eq!(data.context_window, Some(128_000));
    }

    #[test]
    fn stored_turn_cost_is_not_added_to_session_meta_cost() {
        let mut meta = SessionMeta::new("session".to_string(), "/tmp".to_string());
        meta.cost_usd = Some(0.5);
        let mut data = SessionData::from_meta(&meta);
        data.apply(
            &Event::TurnFinished {
                session_id: "session".to_string(),
                status: "completed".to_string(),
                reply: String::new(),
                turns: 1,
                usage: Usage::default(),
                cost_usd: Some(0.1),
                elapsed_ms: 1,
            },
            false,
        );
        assert_eq!(data.cost_usd, Some(0.5));

        data.apply(
            &Event::TurnFinished {
                session_id: "session".to_string(),
                status: "completed".to_string(),
                reply: String::new(),
                turns: 1,
                usage: Usage::default(),
                cost_usd: Some(0.1),
                elapsed_ms: 1,
            },
            true,
        );
        assert_eq!(data.cost_usd, Some(0.6));
    }

    #[test]
    fn cancelled_turn_updates_status_without_becoming_an_error() {
        let mut state = State::default();
        let mut meta = SessionMeta::new("session".to_string(), "/tmp".to_string());
        meta.status = "running".to_string();
        state.sessions.push(meta);
        state.active = Some("session".to_string());
        state.running.insert("session".to_string());
        state.apply_stored(
            "session",
            &StoredEvent {
                seq: 1,
                timestamp: String::new(),
                event: Event::TurnFinished {
                    session_id: "session".to_string(),
                    status: "cancelled".to_string(),
                    reply: String::new(),
                    turns: 1,
                    usage: Usage::default(),
                    cost_usd: None,
                    elapsed_ms: 1,
                },
            },
            true,
        );
        assert_eq!(state.sessions[0].status, "cancelled");
        assert!(state.snapshot().error.is_none());
        assert_eq!(state.snapshot().status, "running");
        state.running.clear();
        assert_eq!(state.snapshot().status, "cancelled");
        assert!(state.snapshot().error.is_none());
    }

    #[test]
    fn cancelled_turn_appends_a_divider_and_exposes_retry_text() {
        let mut data = SessionData::default();
        data.apply(
            &Event::UserMessage {
                session_id: "session".to_string(),
                text: "Retry this turn".to_string(),
                images: Vec::new(),
                turn: Some(1),
            },
            true,
        );
        data.apply(
            &Event::TurnFinished {
                session_id: "session".to_string(),
                status: "cancelled".to_string(),
                reply: String::new(),
                turns: 1,
                usage: Usage::default(),
                cost_usd: None,
                elapsed_ms: 1,
            },
            true,
        );
        assert_eq!(data.events.len(), 2);
        assert_eq!(data.events[0].kind, "user");
        assert_eq!(data.events[1].kind, "cancelled");
        assert_eq!(data.events[1].text, "Turn cancelled");
        assert_eq!(
            data.retry_text("cancelled").as_deref(),
            Some("Retry this turn")
        );
        assert!(data.retry_text("completed").is_none());
        assert!(data.retry_text("running").is_none());
    }

    #[test]
    fn error_and_failed_turns_retry_with_the_same_message_and_images() {
        let mut data = SessionData::default();
        data.apply(
            &Event::UserMessage {
                session_id: "session".to_string(),
                text: "Retry this failed turn".to_string(),
                images: vec![ImageSummary {
                    name: "shot.png".to_string(),
                    mime: "image/png".to_string(),
                    bytes: 68,
                    original_bytes: 68,
                    resized: false,
                    data_url: Some("data:image/png;base64,AAAA".to_string()),
                }],
                turn: Some(2),
            },
            true,
        );
        data.apply(
            &Event::Error {
                session_id: "session".to_string(),
                message: "boom".to_string(),
            },
            true,
        );
        assert_eq!(
            data.retry_text("error").as_deref(),
            Some("Retry this failed turn")
        );
        assert_eq!(
            data.retry_text("failed").as_deref(),
            Some("Retry this failed turn")
        );
        let target = data.retry_target("error").unwrap();
        assert_eq!(target.turn, Some(2));
        assert_eq!(target.images.len(), 1);
        assert_eq!(
            target.images[0].data_url.as_deref(),
            Some("data:image/png;base64,AAAA")
        );
        assert!(data.retry_text("completed").is_none());
        assert!(data.retry_text("idle").is_none());
    }

    #[test]
    fn session_query_filters_by_title_model_and_status() {
        let mut state = State::default();
        let mut first = SessionMeta::new("first".to_string(), "/tmp".to_string());
        first.title = "Fix login flow".to_string();
        first.model = "gpt-one".to_string();
        first.status = "completed".to_string();
        let mut second = SessionMeta::new("second".to_string(), "/tmp".to_string());
        second.title = "Audit storage".to_string();
        second.model = "claude-two".to_string();
        second.status = "cancelled".to_string();
        state.sessions = vec![first, second];
        state.current_project = "/tmp".to_string();

        state.query = "login".to_string();
        let snapshot = state.snapshot();
        assert_eq!(snapshot.sessions.len(), 1);
        assert_eq!(snapshot.sessions[0].id, "first");
        assert_eq!(snapshot.total_sessions, 2);

        state.query = "claude".to_string();
        assert_eq!(state.snapshot().sessions[0].id, "second");
        state.query = "cancelled".to_string();
        assert_eq!(state.snapshot().sessions[0].id, "second");
        state.query = "missing".to_string();
        assert!(state.snapshot().sessions.is_empty());
        state.query.clear();
        assert_eq!(state.snapshot().sessions.len(), 2);
    }

    #[test]
    fn projectless_sessions_group_as_conversations_not_projects() {
        let mut state = State::default();
        let mut project = SessionMeta::new("project-session".to_string(), "/work".to_string());
        project.cwd = "/work".to_string();
        let mut conversation = SessionMeta::new(
            "conversation".to_string(),
            "/home/user/.dot-code/workspaces/conversation".to_string(),
        );
        conversation.no_project = true;
        state.sessions = vec![project, conversation.clone()];
        state.recent_dirs = vec!["/work".to_string(), conversation.cwd.clone()];
        state.current_project = "/work".to_string();
        state.all_sessions = true;
        let snapshot = state.snapshot();
        assert_eq!(snapshot.projects.len(), 1);
        assert_eq!(snapshot.projects[0].cwd, "/work");
        assert_eq!(snapshot.conversations.len(), 1);
        assert_eq!(snapshot.conversations[0].id, "conversation");
        assert!(snapshot.conversations[0].no_project);
        assert!(snapshot.sessions.iter().any(|row| row.id == "conversation"));
        assert!(
            snapshot
                .project_catalog
                .iter()
                .all(|project| project.cwd != conversation.cwd)
        );
        assert!(
            snapshot
                .recent_dirs
                .iter()
                .all(|dir| dir != &conversation.cwd)
        );
    }

    #[test]
    fn snapshot_reports_waiting_only_while_an_interaction_is_pending() {
        use dot_code_host::ApprovalOption;

        let mut state = State::default();
        let mut meta = SessionMeta::new("session".to_string(), "/tmp".to_string());
        meta.status = "running".to_string();
        state.sessions.push(meta);
        state.active = Some("session".to_string());
        state.running.insert("session".to_string());
        let mut data = SessionData::default();
        data.apply(
            &Event::ApprovalRequested {
                session_id: "session".to_string(),
                request: ApprovalRequest {
                    id: "approval-1".to_string(),
                    kind: ApprovalKind::Command,
                    title: "Allow this command?".to_string(),
                    body: "Removes the marker file.".to_string(),
                    tool: "bash".to_string(),
                    command: Some("rm -f marker.txt".to_string()),
                    paths: vec!["marker.txt".to_string()],
                    preview: "$ rm -f marker.txt".to_string(),
                    risk: ApprovalRisk::High,
                    risk_label: Some("destructive".to_string()),
                    default_option_id: Some("deny".to_string()),
                    options: vec![
                        ApprovalOption {
                            id: "once".to_string(),
                            label: "Allow once".to_string(),
                            action: ApprovalAction::AllowOnce,
                            disabled: false,
                            reason: None,
                        },
                        ApprovalOption {
                            id: "deny".to_string(),
                            label: "Deny".to_string(),
                            action: ApprovalAction::Deny,
                            disabled: false,
                            reason: None,
                        },
                    ],
                    note: None,
                    expires_at: None,
                },
            },
            true,
        );
        state.cache.insert("session".to_string(), data);

        let snapshot = state.snapshot();
        assert_eq!(snapshot.status, "waiting");
        assert_eq!(snapshot.approval_policy, "allow_all");
        assert_eq!(snapshot.approvals.len(), 1);
        assert!(snapshot.approvals[0].resolution.is_none());

        let mut data = state.cache.remove("session").unwrap();
        data.apply(
            &Event::ApprovalResolved {
                session_id: "session".to_string(),
                resolution: ApprovalResolution {
                    request_id: "approval-1".to_string(),
                    outcome: ApprovalOutcome::AllowedOnce,
                    option_id: Some("once".to_string()),
                    note: None,
                },
            },
            true,
        );
        state.cache.insert("session".to_string(), data);
        assert_eq!(state.snapshot().status, "running");
    }

    fn checkpoint(id: &str, turn: u32, title: &str, context_path: Option<&str>) -> Checkpoint {
        Checkpoint {
            id: id.to_string(),
            turn,
            title: title.to_string(),
            created_at: "2026-12-21T00:00:00Z".to_string(),
            turn_status: "completed".to_string(),
            steps: Vec::new(),
            files: Vec::new(),
            file_count: 0,
            context_path: context_path.map(str::to_string),
        }
    }

    #[test]
    fn snapshot_replays_rewind_and_trims_active_transcript() {
        let mut meta = SessionMeta::new("session".to_string(), "/tmp".to_string());
        meta.status = "completed".to_string();
        let stored = vec![
            StoredEvent {
                seq: 1,
                timestamp: String::new(),
                event: Event::UserMessage {
                    session_id: "session".to_string(),
                    text: "first".to_string(),
                    images: Vec::new(),
                    turn: Some(1),
                },
            },
            StoredEvent {
                seq: 2,
                timestamp: String::new(),
                event: Event::AssistantMessage {
                    session_id: "session".to_string(),
                    text: "one".to_string(),
                },
            },
            StoredEvent {
                seq: 3,
                timestamp: String::new(),
                event: Event::CheckpointCreated {
                    session_id: "session".to_string(),
                    checkpoint: checkpoint(
                        "checkpoint-1",
                        1,
                        "First",
                        Some("checkpoints/checkpoint-1/context.before.json"),
                    ),
                },
            },
            StoredEvent {
                seq: 4,
                timestamp: String::new(),
                event: Event::UserMessage {
                    session_id: "session".to_string(),
                    text: "second".to_string(),
                    images: Vec::new(),
                    turn: Some(2),
                },
            },
            StoredEvent {
                seq: 5,
                timestamp: String::new(),
                event: Event::AssistantMessage {
                    session_id: "session".to_string(),
                    text: "two".to_string(),
                },
            },
            StoredEvent {
                seq: 6,
                timestamp: String::new(),
                event: Event::CheckpointCreated {
                    session_id: "session".to_string(),
                    checkpoint: checkpoint(
                        "checkpoint-2",
                        2,
                        "Second",
                        Some("checkpoints/checkpoint-2/context.before.json"),
                    ),
                },
            },
            StoredEvent {
                seq: 7,
                timestamp: String::new(),
                event: Event::RewindApplied {
                    session_id: "session".to_string(),
                    checkpoint_id: "checkpoint-2".to_string(),
                    turn: 2,
                    reverted_checkpoint_ids: vec!["checkpoint-2".to_string()],
                    restored_context: true,
                    restored_context_tokens: 77,
                    overwrite_confirmed: false,
                },
            },
        ];
        let data = SessionData::from_events(&meta, &stored);
        assert_eq!(data.context_tokens, 77);
        assert_eq!(data.events.len(), 2);
        assert_eq!(data.events[0].turn, Some(1));
        assert_eq!(data.events[0].text, "first");
        assert!(data.events.iter().all(|event| event.turn != Some(2)));
        assert_eq!(data.checkpoints.len(), 2);
        assert!(!data.checkpoints[0].reverted);
        assert!(data.checkpoints[1].reverted);

        let mut state = State {
            active: Some("session".to_string()),
            ..State::default()
        };
        state.sessions.push(meta);
        state.cache.insert("session".to_string(), data);
        let value: serde_json::Value = serde_json::from_str(&snapshot_json(&state)).unwrap();
        assert_eq!(value["contextTokens"], 77);
        let checkpoints = value["checkpoints"].as_array().unwrap();
        assert_eq!(checkpoints[0]["title"], "First");
        assert_eq!(checkpoints[0]["createdAt"], "2026-12-21T00:00:00Z");
        assert_eq!(checkpoints[0]["turnStatus"], "completed");
        assert_eq!(checkpoints[0]["fileCount"], 0);
        assert_eq!(checkpoints[0]["contextAvailable"], true);
        assert_eq!(checkpoints[0]["reverted"], false);
        assert_eq!(checkpoints[0]["current"], true);
        assert_eq!(checkpoints[1]["title"], "Second");
        assert_eq!(checkpoints[1]["reverted"], true);
        assert_eq!(checkpoints[1]["current"], false);
        let events = value["events"].as_array().unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0]["turn"], 1);
        assert_eq!(events[0]["text"], "first");
    }

    #[test]
    fn snapshot_rewind_trims_legacy_duplicate_turn_at_last_user_message() {
        let meta = SessionMeta::new("session".to_string(), "/tmp".to_string());
        let stored = vec![
            StoredEvent {
                seq: 1,
                timestamp: String::new(),
                event: Event::UserMessage {
                    session_id: "session".to_string(),
                    text: "first attempt".to_string(),
                    images: Vec::new(),
                    turn: Some(1),
                },
            },
            StoredEvent {
                seq: 2,
                timestamp: String::new(),
                event: Event::AssistantMessage {
                    session_id: "session".to_string(),
                    text: "partial".to_string(),
                },
            },
            StoredEvent {
                seq: 3,
                timestamp: String::new(),
                event: Event::CheckpointCreated {
                    session_id: "session".to_string(),
                    checkpoint: checkpoint(
                        "checkpoint-legacy-1",
                        1,
                        "First attempt",
                        Some("checkpoints/checkpoint-legacy-1/context.before.json"),
                    ),
                },
            },
            StoredEvent {
                seq: 4,
                timestamp: String::new(),
                event: Event::UserMessage {
                    session_id: "session".to_string(),
                    text: "second attempt".to_string(),
                    images: Vec::new(),
                    turn: Some(1),
                },
            },
            StoredEvent {
                seq: 5,
                timestamp: String::new(),
                event: Event::AssistantMessage {
                    session_id: "session".to_string(),
                    text: "done".to_string(),
                },
            },
            StoredEvent {
                seq: 6,
                timestamp: String::new(),
                event: Event::CheckpointCreated {
                    session_id: "session".to_string(),
                    checkpoint: checkpoint(
                        "checkpoint-legacy-2",
                        1,
                        "Second attempt",
                        Some("checkpoints/checkpoint-legacy-2/context.before.json"),
                    ),
                },
            },
            StoredEvent {
                seq: 7,
                timestamp: String::new(),
                event: Event::RewindApplied {
                    session_id: "session".to_string(),
                    checkpoint_id: "checkpoint-legacy-2".to_string(),
                    turn: 1,
                    reverted_checkpoint_ids: vec!["checkpoint-legacy-2".to_string()],
                    restored_context: true,
                    restored_context_tokens: 12,
                    overwrite_confirmed: false,
                },
            },
        ];
        let data = SessionData::from_events(&meta, &stored);
        let texts: Vec<&str> = data
            .events
            .iter()
            .map(|event| event.text.as_str())
            .collect();
        assert_eq!(texts, vec!["first attempt", "partial"]);
        assert!(!data.checkpoints[0].reverted);
        assert!(data.checkpoints[1].reverted);
    }
}

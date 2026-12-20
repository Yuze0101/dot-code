use dot_code_host::{
    ApprovalAction, ApprovalKind, ApprovalOutcome, ApprovalPolicy, ApprovalRequest,
    ApprovalResolution, ApprovalRisk, ChangeStatus, Checkpoint, ContextDetails, Event, FileChange,
    ImageSummary, ModelInfo, Plan, PlanFileAction, PlanStatus, ProfileInfo, ProjectInfo,
    QuestionKind, QuestionOutcome, QuestionRequest, QuestionResponse, ReconnectPhase,
    ReconnectStage, ReconnectStatus, SessionMeta, StoredEvent, TaskList, TaskStatus,
};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;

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
            Event::UserMessage { text, images, .. } => {
                self.finish_thinking();
                let mut event = UiEvent::user(text);
                event.images = images.iter().map(UiImage::from).collect();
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
                self.context_window = context_window.or(self.context_window);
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

    pub(crate) fn retry_text(&self, status: &str) -> Option<String> {
        if status != "cancelled" {
            return None;
        }
        let index = self
            .events
            .iter()
            .rposition(|event| event.kind == "cancelled")?;
        self.events[..index]
            .iter()
            .rev()
            .find(|event| event.kind == "user")
            .map(|event| event.text.clone())
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ModelCatalog {
    pub(crate) connection: String,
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
pub(crate) struct UiApprovalOption {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) action: String,
    pub(crate) disabled: bool,
    pub(crate) reason: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiApprovalNote {
    pub(crate) label: String,
    pub(crate) placeholder: Option<String>,
    pub(crate) required: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiApprovalRequest {
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) title: String,
    pub(crate) body: String,
    pub(crate) tool: String,
    pub(crate) command: Option<String>,
    pub(crate) paths: Vec<String>,
    pub(crate) preview: String,
    pub(crate) risk: String,
    pub(crate) risk_label: Option<String>,
    pub(crate) default_option_id: Option<String>,
    pub(crate) options: Vec<UiApprovalOption>,
    pub(crate) note: Option<UiApprovalNote>,
    pub(crate) expires_at: Option<String>,
}

impl From<&ApprovalRequest> for UiApprovalRequest {
    fn from(request: &ApprovalRequest) -> Self {
        Self {
            id: request.id.clone(),
            kind: approval_kind_label(request.kind).to_string(),
            title: request.title.clone(),
            body: request.body.clone(),
            tool: request.tool.clone(),
            command: request.command.clone(),
            paths: request.paths.clone(),
            preview: request.preview.clone(),
            risk: approval_risk_label(request.risk).to_string(),
            risk_label: request.risk_label.clone(),
            default_option_id: request.default_option_id.clone(),
            options: request
                .options
                .iter()
                .map(|option| UiApprovalOption {
                    id: option.id.clone(),
                    label: option.label.clone(),
                    action: approval_action_label(option.action).to_string(),
                    disabled: option.disabled,
                    reason: option.reason.clone(),
                })
                .collect(),
            note: request.note.as_ref().map(|note| UiApprovalNote {
                label: note.label.clone(),
                placeholder: note.placeholder.clone(),
                required: note.required,
            }),
            expires_at: request.expires_at.clone(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiApprovalResolution {
    pub(crate) outcome: String,
    pub(crate) option_id: Option<String>,
    pub(crate) note: Option<String>,
}

impl From<&ApprovalResolution> for UiApprovalResolution {
    fn from(resolution: &ApprovalResolution) -> Self {
        Self {
            outcome: approval_outcome_label(resolution.outcome).to_string(),
            option_id: resolution.option_id.clone(),
            note: resolution.note.clone(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiApproval {
    pub(crate) request: UiApprovalRequest,
    pub(crate) resolution: Option<UiApprovalResolution>,
}

impl From<&ApprovalRequest> for UiApproval {
    fn from(request: &ApprovalRequest) -> Self {
        Self {
            request: UiApprovalRequest::from(request),
            resolution: None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiQuestionOption {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) description: Option<String>,
    pub(crate) disabled: bool,
    pub(crate) disabled_reason: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiQuestionPrompt {
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) prompt: String,
    pub(crate) description: Option<String>,
    pub(crate) required: bool,
    pub(crate) options: Vec<UiQuestionOption>,
    pub(crate) allow_other: bool,
    pub(crate) other_label: Option<String>,
    pub(crate) min_selections: Option<u32>,
    pub(crate) max_selections: Option<u32>,
    pub(crate) placeholder: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiQuestionRequest {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) description: Option<String>,
    pub(crate) questions: Vec<UiQuestionPrompt>,
    pub(crate) allow_skip: bool,
    pub(crate) submit_label: Option<String>,
    pub(crate) expires_at: Option<String>,
}

impl From<&QuestionRequest> for UiQuestionRequest {
    fn from(request: &QuestionRequest) -> Self {
        Self {
            id: request.id.clone(),
            title: request.title.clone(),
            description: request.description.clone(),
            questions: request
                .questions
                .iter()
                .map(|question| UiQuestionPrompt {
                    id: question.id.clone(),
                    kind: question_kind_label(question.kind).to_string(),
                    prompt: question.prompt.clone(),
                    description: question.description.clone(),
                    required: question.required,
                    options: question
                        .options
                        .iter()
                        .map(|option| UiQuestionOption {
                            id: option.id.clone(),
                            label: option.label.clone(),
                            description: option.description.clone(),
                            disabled: option.disabled,
                            disabled_reason: option.disabled_reason.clone(),
                        })
                        .collect(),
                    allow_other: question.allow_other,
                    other_label: question.other_label.clone(),
                    min_selections: question.min_selections,
                    max_selections: question.max_selections,
                    placeholder: question.placeholder.clone(),
                })
                .collect(),
            allow_skip: request.allow_skip,
            submit_label: request.submit_label.clone(),
            expires_at: request.expires_at.clone(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiQuestionAnswer {
    pub(crate) question_id: String,
    pub(crate) selected: Vec<String>,
    pub(crate) text: Option<String>,
    pub(crate) boolean: Option<bool>,
    pub(crate) other: Option<String>,
    pub(crate) skipped: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiQuestionResponse {
    pub(crate) outcome: String,
    pub(crate) answers: Vec<UiQuestionAnswer>,
}

impl From<&QuestionResponse> for UiQuestionResponse {
    fn from(response: &QuestionResponse) -> Self {
        Self {
            outcome: question_outcome_label(response.outcome).to_string(),
            answers: response
                .answers
                .iter()
                .map(|answer| UiQuestionAnswer {
                    question_id: answer.question_id.clone(),
                    selected: answer.selected.clone(),
                    text: answer.text.clone(),
                    boolean: answer.boolean,
                    other: answer.other.clone(),
                    skipped: answer.skipped,
                })
                .collect(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiQuestion {
    pub(crate) request: UiQuestionRequest,
    pub(crate) response: Option<UiQuestionResponse>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiTaskItem {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) detail: Option<String>,
    pub(crate) status: String,
    pub(crate) blocked_reason: Option<String>,
    pub(crate) call_id: Option<String>,
    pub(crate) output_path: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiTaskList {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) items: Vec<UiTaskItem>,
}

impl From<&TaskList> for UiTaskList {
    fn from(tasks: &TaskList) -> Self {
        Self {
            id: tasks.id.clone(),
            title: tasks.title.clone(),
            items: tasks
                .items
                .iter()
                .map(|item| UiTaskItem {
                    id: item.id.clone(),
                    title: item.title.clone(),
                    detail: item.detail.clone(),
                    status: task_status_label(item.status).to_string(),
                    blocked_reason: item.blocked_reason.clone(),
                    call_id: item.call_id.clone(),
                    output_path: item.output_path.clone(),
                })
                .collect(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiPlanFile {
    pub(crate) path: String,
    pub(crate) action: String,
    pub(crate) added: u32,
    pub(crate) removed: u32,
    pub(crate) binary: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiPlanRevision {
    pub(crate) number: u32,
    pub(crate) added_item_ids: Vec<String>,
    pub(crate) changed_item_ids: Vec<String>,
    pub(crate) removed_item_ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiPlan {
    pub(crate) id: String,
    pub(crate) goal: String,
    pub(crate) summary: Option<String>,
    pub(crate) status: String,
    pub(crate) tasks: UiTaskList,
    pub(crate) files: Vec<UiPlanFile>,
    pub(crate) revision: UiPlanRevision,
}

impl From<&Plan> for UiPlan {
    fn from(plan: &Plan) -> Self {
        Self {
            id: plan.id.clone(),
            goal: plan.goal.clone(),
            summary: plan.summary.clone(),
            status: plan_status_label(plan.status).to_string(),
            tasks: UiTaskList::from(&plan.tasks),
            files: plan
                .files
                .iter()
                .map(|file| UiPlanFile {
                    path: file.path.clone(),
                    action: plan_file_action_label(file.action).to_string(),
                    added: file.added,
                    removed: file.removed,
                    binary: file.binary,
                })
                .collect(),
            revision: UiPlanRevision {
                number: plan.revision.number,
                added_item_ids: plan.revision.added_item_ids.clone(),
                changed_item_ids: plan.revision.changed_item_ids.clone(),
                removed_item_ids: plan.revision.removed_item_ids.clone(),
            },
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiContextBreakdown {
    pub(crate) system_tokens: u64,
    pub(crate) tool_schema_tokens: u64,
    pub(crate) tool_result_tokens: u64,
    pub(crate) message_tokens: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiContextDetails {
    pub(crate) estimated_tokens: u64,
    pub(crate) breakdown: UiContextBreakdown,
    pub(crate) free_tokens: Option<u64>,
    pub(crate) cache_read_tokens: u64,
    pub(crate) compaction_threshold_tokens: Option<u64>,
    pub(crate) manual_compaction_available: bool,
}

impl From<&ContextDetails> for UiContextDetails {
    fn from(context: &ContextDetails) -> Self {
        Self {
            estimated_tokens: context.estimated_tokens,
            breakdown: UiContextBreakdown {
                system_tokens: context.breakdown.system_tokens,
                tool_schema_tokens: context.breakdown.tool_schema_tokens,
                tool_result_tokens: context.breakdown.tool_result_tokens,
                message_tokens: context.breakdown.message_tokens,
            },
            free_tokens: context.free_tokens,
            cache_read_tokens: context.cache_read_tokens,
            compaction_threshold_tokens: context.compaction_threshold_tokens,
            manual_compaction_available: context.manual_compaction_available,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiCheckpointStep {
    pub(crate) step: u32,
    pub(crate) call_id: String,
    pub(crate) patch_path: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiCheckpointFile {
    pub(crate) step: u32,
    pub(crate) path: String,
    pub(crate) status: String,
    pub(crate) added: u32,
    pub(crate) removed: u32,
    pub(crate) binary: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiCheckpoint {
    pub(crate) id: String,
    pub(crate) turn: u32,
    pub(crate) created_at: String,
    pub(crate) turn_status: String,
    pub(crate) steps: Vec<UiCheckpointStep>,
    pub(crate) files: Vec<UiCheckpointFile>,
    pub(crate) file_count: u32,
}

impl From<&Checkpoint> for UiCheckpoint {
    fn from(checkpoint: &Checkpoint) -> Self {
        Self {
            id: checkpoint.id.clone(),
            turn: checkpoint.turn,
            created_at: checkpoint.created_at.clone(),
            turn_status: checkpoint.turn_status.clone(),
            steps: checkpoint
                .steps
                .iter()
                .map(|step| UiCheckpointStep {
                    step: step.step,
                    call_id: step.call_id.clone(),
                    patch_path: step.patch_path.clone(),
                })
                .collect(),
            files: checkpoint
                .files
                .iter()
                .map(|file| UiCheckpointFile {
                    step: file.step,
                    path: file.path.clone(),
                    status: change_status_label(file.status).to_string(),
                    added: file.added,
                    removed: file.removed,
                    binary: file.binary,
                })
                .collect(),
            file_count: checkpoint.file_count,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiReconnect {
    pub(crate) phase: String,
    pub(crate) stage: String,
    pub(crate) attempt: u32,
    pub(crate) max_attempts: u32,
    pub(crate) delay_ms: u64,
    pub(crate) message: String,
    pub(crate) resumes_turn: bool,
    pub(crate) can_retry_now: bool,
    pub(crate) can_cancel: bool,
}

impl From<&ReconnectStatus> for UiReconnect {
    fn from(status: &ReconnectStatus) -> Self {
        Self {
            phase: reconnect_phase_label(status.phase).to_string(),
            stage: reconnect_stage_label(status.stage).to_string(),
            attempt: status.attempt,
            max_attempts: status.max_attempts,
            delay_ms: status.delay_ms,
            message: status.message.clone(),
            resumes_turn: status.resumes_turn,
            can_retry_now: status.can_retry_now,
            can_cancel: status.can_cancel,
        }
    }
}

fn approval_kind_label(kind: ApprovalKind) -> &'static str {
    match kind {
        ApprovalKind::Command => "command",
        ApprovalKind::FileWrite => "file_write",
        ApprovalKind::ExternalRead => "external_read",
        ApprovalKind::Network => "network",
        ApprovalKind::Mcp => "mcp",
        ApprovalKind::Other => "other",
    }
}

fn approval_risk_label(risk: ApprovalRisk) -> &'static str {
    match risk {
        ApprovalRisk::Low => "low",
        ApprovalRisk::Medium => "medium",
        ApprovalRisk::High => "high",
        ApprovalRisk::Critical => "critical",
    }
}

fn approval_action_label(action: ApprovalAction) -> &'static str {
    match action {
        ApprovalAction::AllowOnce => "allow_once",
        ApprovalAction::AllowSession => "allow_session",
        ApprovalAction::AllowAlways => "allow_always",
        ApprovalAction::Deny => "deny",
    }
}

fn approval_outcome_label(outcome: ApprovalOutcome) -> &'static str {
    match outcome {
        ApprovalOutcome::AllowedOnce => "allowed_once",
        ApprovalOutcome::AllowedSession => "allowed_session",
        ApprovalOutcome::AllowedAlways => "allowed_always",
        ApprovalOutcome::Denied => "denied",
        ApprovalOutcome::Expired => "expired",
        ApprovalOutcome::Cancelled => "cancelled",
    }
}

fn question_kind_label(kind: QuestionKind) -> &'static str {
    match kind {
        QuestionKind::SingleSelect => "single_select",
        QuestionKind::MultiSelect => "multi_select",
        QuestionKind::Boolean => "boolean",
        QuestionKind::Text => "text",
    }
}

fn question_outcome_label(outcome: QuestionOutcome) -> &'static str {
    match outcome {
        QuestionOutcome::Answered => "answered",
        QuestionOutcome::Skipped => "skipped",
        QuestionOutcome::Cancelled => "cancelled",
    }
}

fn task_status_label(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Pending => "pending",
        TaskStatus::InProgress => "in_progress",
        TaskStatus::Completed => "completed",
        TaskStatus::Blocked => "blocked",
    }
}

fn plan_status_label(status: PlanStatus) -> &'static str {
    match status {
        PlanStatus::Draft => "draft",
        PlanStatus::AwaitingConfirmation => "awaiting_confirmation",
        PlanStatus::Confirmed => "confirmed",
        PlanStatus::Executing => "executing",
        PlanStatus::Completed => "completed",
        PlanStatus::Cancelled => "cancelled",
    }
}

fn plan_file_action_label(action: PlanFileAction) -> &'static str {
    match action {
        PlanFileAction::Create => "create",
        PlanFileAction::Modify => "modify",
        PlanFileAction::Delete => "delete",
    }
}

fn change_status_label(status: ChangeStatus) -> &'static str {
    match status {
        ChangeStatus::Added => "added",
        ChangeStatus::Modified => "modified",
        ChangeStatus::Deleted => "deleted",
    }
}

fn reconnect_phase_label(phase: ReconnectPhase) -> &'static str {
    match phase {
        ReconnectPhase::Disconnected => "disconnected",
        ReconnectPhase::Reconnecting => "reconnecting",
        ReconnectPhase::Recovered => "recovered",
        ReconnectPhase::Failed => "failed",
        ReconnectPhase::Cancelled => "cancelled",
    }
}

fn reconnect_stage_label(stage: ReconnectStage) -> &'static str {
    match stage {
        ReconnectStage::Request => "request",
        ReconnectStage::Stream => "stream",
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct State {
    pub(crate) revision: u64,
    pub(crate) loading: bool,
    pub(crate) error: Option<String>,
    pub(crate) default_model: String,
    pub(crate) default_connection: Option<String>,
    pub(crate) sessions: Vec<SessionMeta>,
    pub(crate) active: Option<String>,
    pub(crate) cache: BTreeMap<String, SessionData>,
    pub(crate) running: Option<String>,
    pub(crate) cancelling: bool,
    pub(crate) query: String,
    pub(crate) profiles: Vec<ProfileInfo>,
    pub(crate) recent_dirs: Vec<String>,
    pub(crate) project_meta: BTreeMap<String, ProjectInfo>,
    pub(crate) cwd: String,
    pub(crate) project_root: String,
    pub(crate) trusted: bool,
    pub(crate) current_project: String,
    pub(crate) all_sessions: bool,
    pub(crate) archived_view: bool,
    pub(crate) initialized: bool,
    pub(crate) models: ModelCatalog,
    pub(crate) oauth: OAuthState,
    pub(crate) approval_policy: ApprovalPolicy,
}

impl State {
    pub(crate) fn apply_stored(&mut self, session_id: &str, stored: &StoredEvent, live: bool) {
        if live {
            self.loading = false;
            self.sync_meta(session_id, &stored.event);
        }
        self.cache
            .entry(session_id.to_string())
            .or_default()
            .apply(&stored.event, live);
        self.revision = self.revision.wrapping_add(1);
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

    fn snapshot(&self) -> Snapshot {
        let active_meta = self
            .active
            .as_deref()
            .and_then(|id| self.sessions.iter().find(|meta| meta.id == id));
        let active_data = self.active.as_deref().and_then(|id| self.cache.get(id));
        let active_running = self.running.is_some() && self.running == self.active;
        let query = self.query.trim().to_lowercase();
        let status = if active_running {
            if self.cancelling {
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
            running: self.running.as_deref() == Some(meta.id.as_str()),
            cwd: meta.cwd.clone(),
            branch: branch_for(&meta.cwd),
            archived: meta.archived,
        };
        let mut scope_cwds = Vec::new();
        let mut push_cwd = |value: &str| {
            if !value.is_empty() && !scope_cwds.iter().any(|existing| existing == value) {
                scope_cwds.push(value.to_string());
            }
        };
        if self.all_sessions {
            for dir in &self.recent_dirs {
                push_cwd(dir);
            }
            for meta in &self.sessions {
                if meta.archived == self.archived_view {
                    push_cwd(&meta.cwd);
                }
            }
            push_cwd(&self.current_project);
        } else if !self.current_project.is_empty() {
            scope_cwds.push(self.current_project.clone());
        }
        let mut projects = Vec::new();
        for cwd in scope_cwds {
            let sessions = self
                .sessions
                .iter()
                .filter(|meta| meta.cwd == cwd && meta.archived == self.archived_view)
                .filter(|meta| {
                    session_matches(meta, &self.default_model, &query, &branch_for(&meta.cwd))
                })
                .map(&session_row)
                .collect::<Vec<_>>();
            if (query.is_empty() && !self.archived_view) || !sessions.is_empty() {
                projects.push(self.project_row(&cwd, sessions));
            }
        }
        let sessions = projects
            .iter()
            .flat_map(|project| project.sessions.iter().cloned())
            .collect::<Vec<_>>();
        let current_project = if self.current_project.is_empty() {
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
            if !value.is_empty() && !catalog_cwds.iter().any(|existing| existing == value) {
                catalog_cwds.push(value.to_string());
            }
        };
        for dir in &self.recent_dirs {
            push_catalog(dir);
        }
        for meta in &self.sessions {
            push_catalog(&meta.cwd);
        }
        push_catalog(&self.current_project);
        let project_catalog = catalog_cwds
            .iter()
            .map(|cwd| self.project_row(cwd, Vec::new()))
            .collect();
        Snapshot {
            revision: self.revision,
            loading: self.loading && active_running,
            error: active_data
                .and_then(|data| data.error.clone())
                .or_else(|| self.error.clone()),
            busy: self.running.is_some(),
            running: active_running,
            cancelling: self.cancelling,
            sessions,
            total_sessions: self.sessions.len(),
            query: self.query.clone(),
            active_id: self.active.clone(),
            active_archived: active_meta.is_some_and(|meta| meta.archived),
            connection: active_meta
                .and_then(|meta| meta.connection.clone())
                .or_else(|| self.default_connection.clone())
                .unwrap_or_default(),
            cwd: active_meta
                .map(|meta| meta.cwd.clone())
                .filter(|cwd| !cwd.is_empty())
                .unwrap_or_else(|| current_project.cwd.clone()),
            project_root: current_project.root.clone(),
            trusted: current_project.trusted,
            recent_dirs: self.recent_dirs.clone(),
            current_project,
            projects,
            project_catalog,
            all_sessions: self.all_sessions,
            archived_view: self.archived_view,
            profiles: self.profiles.clone(),
            models: self.models.clone(),
            oauth: self.oauth.clone(),
            approval_policy: self.approval_policy.as_str().to_string(),
            retry_text,
            title: active_meta
                .map(|meta| meta.title.clone())
                .unwrap_or_else(|| "NEW CHAT".to_string()),
            model: active_meta
                .map(|meta| {
                    if meta.model.is_empty() {
                        self.default_model.clone()
                    } else {
                        meta.model.clone()
                    }
                })
                .filter(|model| !model.is_empty())
                .or_else(|| (!self.default_model.is_empty()).then(|| self.default_model.clone()))
                .unwrap_or_else(|| "NO MODEL".to_string()),
            status: status.to_string(),
            context_tokens: active_data.map_or(0, |data| data.context_tokens),
            context_window: active_data.and_then(|data| data.context_window),
            cost_usd: active_data.and_then(|data| data.cost_usd),
            reasoning_effort: active_meta.and_then(|meta| meta.reasoning_effort.clone()),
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
                .map(|data| data.checkpoints.clone())
                .unwrap_or_default(),
            reconnect: active_data.and_then(|data| data.reconnect.clone()),
            events: active_data
                .map(|data| data.events.clone())
                .unwrap_or_default(),
        }
    }

    pub(crate) fn retry_text_for_active(&self) -> Option<String> {
        let active = self.active.as_deref()?;
        if self.running.is_some() {
            return None;
        }
        let meta = self.sessions.iter().find(|meta| meta.id == active)?;
        self.cache.get(active)?.retry_text(&meta.status)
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    revision: u64,
    loading: bool,
    error: Option<String>,
    busy: bool,
    running: bool,
    cancelling: bool,
    sessions: Vec<SessionRow>,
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
    approvals: Vec<UiApproval>,
    questions: Vec<UiQuestion>,
    tasks: Option<UiTaskList>,
    plans: Vec<UiPlan>,
    context_details: Option<UiContextDetails>,
    checkpoints: Vec<UiCheckpoint>,
    reconnect: Option<UiReconnect>,
    events: Vec<UiEvent>,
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
    cwd: String,
    branch: String,
    archived: bool,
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
struct UiImage {
    name: String,
    mime: String,
    bytes: u64,
    original_bytes: u64,
    resized: bool,
}

impl From<&ImageSummary> for UiImage {
    fn from(image: &ImageSummary) -> Self {
        Self {
            name: image.name.clone(),
            mime: image.mime.clone(),
            bytes: image.bytes,
            original_bytes: image.original_bytes,
            resized: image.resized,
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
    serde_json::to_string(&state.snapshot()).unwrap_or_else(|_| "{}".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dot_code_host::Usage;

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
        state.running = Some("session".to_string());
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
        state.running = None;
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
    fn snapshot_reports_waiting_only_while_an_interaction_is_pending() {
        use dot_code_host::ApprovalOption;

        let mut state = State::default();
        let mut meta = SessionMeta::new("session".to_string(), "/tmp".to_string());
        meta.status = "running".to_string();
        state.sessions.push(meta);
        state.active = Some("session".to_string());
        state.running = Some("session".to_string());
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
}

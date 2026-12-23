use dot_code_host::{
    ApprovalAction, ApprovalKind, ApprovalOutcome, ApprovalRequest, ApprovalResolution,
    ApprovalRisk, ChangeStatus, Checkpoint, ContextDetails, ContextTokenSource, Plan,
    PlanFileAction, PlanStatus, QuestionKind, QuestionOutcome, QuestionRequest, QuestionResponse,
    ReconnectPhase, ReconnectStage, ReconnectStatus, TaskList, TaskStatus,
};
use serde::Serialize;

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
    pub(crate) image_tokens: u64,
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
    pub(crate) tokens_source: ContextTokenSource,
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
                image_tokens: context.breakdown.image_tokens,
            },
            free_tokens: context.free_tokens,
            cache_read_tokens: context.cache_read_tokens,
            compaction_threshold_tokens: context.compaction_threshold_tokens,
            manual_compaction_available: context.manual_compaction_available,
            tokens_source: context.tokens_source,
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
    pub(crate) title: String,
    pub(crate) created_at: String,
    pub(crate) turn_status: String,
    pub(crate) steps: Vec<UiCheckpointStep>,
    pub(crate) files: Vec<UiCheckpointFile>,
    pub(crate) file_count: u32,
    pub(crate) context_available: bool,
    pub(crate) reverted: bool,
    pub(crate) current: bool,
}

impl From<&Checkpoint> for UiCheckpoint {
    fn from(checkpoint: &Checkpoint) -> Self {
        Self {
            id: checkpoint.id.clone(),
            turn: checkpoint.turn,
            title: checkpoint.title.clone(),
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
            context_available: checkpoint.context_path.is_some(),
            reverted: false,
            current: false,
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

pub(crate) fn approval_outcome_label(outcome: ApprovalOutcome) -> &'static str {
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

pub(crate) fn question_outcome_label(outcome: QuestionOutcome) -> &'static str {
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

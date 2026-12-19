use crate::images::ImageSummary;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_tokens: u64,
}

impl Usage {
    pub fn add_assign(&mut self, other: Usage) {
        self.input_tokens += other.input_tokens;
        self.output_tokens += other.output_tokens;
        self.cached_tokens += other.cached_tokens;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeStatus {
    Added,
    Modified,
    Deleted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChange {
    pub path: String,
    pub status: ChangeStatus,
    pub added: u32,
    pub removed: u32,
    pub binary: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalKind {
    Command,
    FileWrite,
    ExternalRead,
    Network,
    Mcp,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalRisk {
    Low,
    Medium,
    High,
    Critical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalAction {
    AllowOnce,
    AllowSession,
    AllowAlways,
    Deny,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalOutcome {
    AllowedOnce,
    AllowedSession,
    AllowedAlways,
    Denied,
    Expired,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalOption {
    pub id: String,
    pub label: String,
    pub action: ApprovalAction,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalNote {
    pub label: String,
    #[serde(default)]
    pub placeholder: Option<String>,
    #[serde(default)]
    pub required: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalRequest {
    pub id: String,
    pub kind: ApprovalKind,
    pub title: String,
    pub body: String,
    pub tool: String,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub preview: String,
    pub risk: ApprovalRisk,
    #[serde(default)]
    pub risk_label: Option<String>,
    #[serde(default)]
    pub default_option_id: Option<String>,
    pub options: Vec<ApprovalOption>,
    #[serde(default)]
    pub note: Option<ApprovalNote>,
    #[serde(default)]
    pub expires_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalResolution {
    pub request_id: String,
    pub outcome: ApprovalOutcome,
    #[serde(default)]
    pub option_id: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
}

impl ApprovalRequest {
    pub fn validate(&self) -> Result<(), String> {
        require_text("approval id", &self.id)?;
        require_text("approval title", &self.title)?;
        require_text("approval body", &self.body)?;
        require_text("approval tool", &self.tool)?;
        if self.options.is_empty() {
            return Err("approval must include at least one option".to_string());
        }
        let mut ids = HashSet::new();
        let mut has_allow = false;
        let mut has_deny = false;
        for option in &self.options {
            require_text("approval option id", &option.id)?;
            require_text("approval option label", &option.label)?;
            if !ids.insert(option.id.as_str()) {
                return Err(format!("duplicate approval option id: {}", option.id));
            }
            if option.disabled
                && option
                    .reason
                    .as_deref()
                    .is_none_or(|reason| reason.trim().is_empty())
            {
                return Err(format!(
                    "disabled approval option {} needs a reason",
                    option.id
                ));
            }
            if self.risk == ApprovalRisk::Critical
                && matches!(
                    option.action,
                    ApprovalAction::AllowSession | ApprovalAction::AllowAlways
                )
            {
                return Err(format!(
                    "critical approval option {} cannot persist approval",
                    option.id
                ));
            }
            if !option.disabled {
                has_allow |= option.action != ApprovalAction::Deny;
                has_deny |= option.action == ApprovalAction::Deny;
            }
        }
        if !has_allow || !has_deny {
            return Err(
                "approval must include an enabled allow option and an enabled deny option"
                    .to_string(),
            );
        }
        if let Some(default_id) = self.default_option_id.as_deref() {
            let Some(option) = self
                .options
                .iter()
                .find(|option| option.id == default_id && !option.disabled)
            else {
                return Err(format!(
                    "approval default option {default_id} is not an enabled option"
                ));
            };
            if !matches!(
                option.action,
                ApprovalAction::AllowOnce | ApprovalAction::Deny
            ) {
                return Err("approval default option must be deny or allow-once".to_string());
            }
        }
        if let Some(note) = &self.note {
            require_text("approval note label", &note.label)?;
        }
        Ok(())
    }

    pub fn validate_resolution(&self, resolution: &ApprovalResolution) -> Result<(), String> {
        if resolution.request_id != self.id {
            return Err(format!(
                "approval resolution {} does not match request {}",
                resolution.request_id, self.id
            ));
        }
        match resolution.outcome {
            ApprovalOutcome::Expired | ApprovalOutcome::Cancelled => {
                if resolution.option_id.is_some() {
                    return Err("expired or cancelled approval cannot select an option".to_string());
                }
                return Ok(());
            }
            _ => {}
        }
        let Some(option_id) = resolution.option_id.as_deref() else {
            return Err("approval decision requires an option_id".to_string());
        };
        let Some(option) = self.options.iter().find(|option| option.id == option_id) else {
            return Err(format!("unknown approval option: {option_id}"));
        };
        if option.disabled {
            return Err(format!("approval option {option_id} is disabled"));
        }
        let expected = match resolution.outcome {
            ApprovalOutcome::AllowedOnce => ApprovalAction::AllowOnce,
            ApprovalOutcome::AllowedSession => ApprovalAction::AllowSession,
            ApprovalOutcome::AllowedAlways => ApprovalAction::AllowAlways,
            ApprovalOutcome::Denied => ApprovalAction::Deny,
            ApprovalOutcome::Expired | ApprovalOutcome::Cancelled => unreachable!(),
        };
        if option.action != expected {
            return Err(format!(
                "approval option {option_id} does not match the recorded outcome"
            ));
        }
        if self.note.as_ref().is_some_and(|note| note.required)
            && resolution
                .note
                .as_deref()
                .is_none_or(|note| note.trim().is_empty())
        {
            return Err("approval resolution requires a note".to_string());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionKind {
    SingleSelect,
    MultiSelect,
    Boolean,
    Text,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionOption {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub disabled_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionPrompt {
    pub id: String,
    pub kind: QuestionKind,
    pub prompt: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default = "default_true")]
    pub required: bool,
    #[serde(default)]
    pub options: Vec<QuestionOption>,
    #[serde(default)]
    pub allow_other: bool,
    #[serde(default)]
    pub other_label: Option<String>,
    #[serde(default)]
    pub min_selections: Option<u32>,
    #[serde(default)]
    pub max_selections: Option<u32>,
    #[serde(default)]
    pub placeholder: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionRequest {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    pub questions: Vec<QuestionPrompt>,
    #[serde(default = "default_true")]
    pub allow_skip: bool,
    #[serde(default)]
    pub submit_label: Option<String>,
    #[serde(default)]
    pub expires_at: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionOutcome {
    Answered,
    Skipped,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionAnswer {
    pub question_id: String,
    #[serde(default)]
    pub selected: Vec<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub boolean: Option<bool>,
    #[serde(default)]
    pub other: Option<String>,
    #[serde(default)]
    pub skipped: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionResponse {
    pub request_id: String,
    pub outcome: QuestionOutcome,
    #[serde(default)]
    pub answers: Vec<QuestionAnswer>,
}

impl QuestionRequest {
    pub fn validate(&self) -> Result<(), String> {
        require_text("question request id", &self.id)?;
        require_text("question request title", &self.title)?;
        if self.questions.is_empty() {
            return Err("question request must include at least one question".to_string());
        }
        let mut question_ids = HashSet::new();
        for question in &self.questions {
            require_text("question id", &question.id)?;
            require_text("question prompt", &question.prompt)?;
            if !question_ids.insert(question.id.as_str()) {
                return Err(format!("duplicate question id: {}", question.id));
            }
            let selectable = matches!(
                question.kind,
                QuestionKind::SingleSelect | QuestionKind::MultiSelect
            );
            if selectable && question.options.is_empty() {
                return Err(format!(
                    "question {} needs at least one option",
                    question.id
                ));
            }
            if !selectable && !question.options.is_empty() {
                return Err(format!(
                    "question {} does not accept selectable options",
                    question.id
                ));
            }
            if question.allow_other && !selectable {
                return Err(format!(
                    "question {} cannot allow Other without selectable options",
                    question.id
                ));
            }
            if question.kind != QuestionKind::MultiSelect
                && (question.min_selections.is_some() || question.max_selections.is_some())
            {
                return Err(format!(
                    "question {} only supports selection bounds for multi-select",
                    question.id
                ));
            }
            let mut option_ids = HashSet::new();
            for option in &question.options {
                require_text("question option id", &option.id)?;
                require_text("question option label", &option.label)?;
                if !option_ids.insert(option.id.as_str()) {
                    return Err(format!(
                        "duplicate question option id {} in {}",
                        option.id, question.id
                    ));
                }
                if option.disabled
                    && option
                        .disabled_reason
                        .as_deref()
                        .is_none_or(|reason| reason.trim().is_empty())
                {
                    return Err(format!(
                        "disabled question option {} needs a reason",
                        option.id
                    ));
                }
            }
            let min = question.min_selections.unwrap_or(0);
            let selectable_count = question.options.len() as u32 + u32::from(question.allow_other);
            if let Some(max) = question.max_selections {
                if max < min {
                    return Err(format!(
                        "question {} has max_selections below min_selections",
                        question.id
                    ));
                }
                if max > selectable_count {
                    return Err(format!(
                        "question {} has max_selections beyond its option count",
                        question.id
                    ));
                }
            }
            if min > selectable_count {
                return Err(format!(
                    "question {} has min_selections beyond its option count",
                    question.id
                ));
            }
        }
        Ok(())
    }

    pub fn validate_response(&self, response: &QuestionResponse) -> Result<(), String> {
        if response.request_id != self.id {
            return Err(format!(
                "question response {} does not match request {}",
                response.request_id, self.id
            ));
        }
        match response.outcome {
            QuestionOutcome::Skipped => {
                if !self.allow_skip {
                    return Err("this question request cannot be skipped".to_string());
                }
                if !response.answers.is_empty() {
                    return Err("a skipped question response cannot include answers".to_string());
                }
                return Ok(());
            }
            QuestionOutcome::Cancelled => return Ok(()),
            QuestionOutcome::Answered => {}
        }
        let mut answers = HashSet::new();
        for answer in &response.answers {
            if !answers.insert(answer.question_id.as_str()) {
                return Err(format!(
                    "duplicate answer for question {}",
                    answer.question_id
                ));
            }
            let Some(question) = self
                .questions
                .iter()
                .find(|question| question.id == answer.question_id)
            else {
                return Err(format!("unknown answered question: {}", answer.question_id));
            };
            validate_question_answer(question, answer)?;
        }
        for question in &self.questions {
            if question.required && !answers.contains(question.id.as_str()) {
                return Err(format!(
                    "required question {} was not answered",
                    question.id
                ));
            }
        }
        Ok(())
    }
}

fn validate_question_answer(
    question: &QuestionPrompt,
    answer: &QuestionAnswer,
) -> Result<(), String> {
    if answer.skipped {
        if question.required {
            return Err(format!(
                "required question {} cannot be skipped",
                question.id
            ));
        }
        return Ok(());
    }
    match question.kind {
        QuestionKind::SingleSelect => {
            if answer.text.is_some() || answer.boolean.is_some() {
                return Err(format!(
                    "single-select question {} accepts selected or other text",
                    question.id
                ));
            }
            let other = answer
                .other
                .as_deref()
                .filter(|value| !value.trim().is_empty());
            if answer.selected.len() + usize::from(other.is_some()) != 1 {
                return Err(format!(
                    "single-select question {} needs one choice",
                    question.id
                ));
            }
            if other.is_some() && !question.allow_other {
                return Err(format!("question {} does not allow Other", question.id));
            }
            validate_selected_options(question, &answer.selected)?;
        }
        QuestionKind::MultiSelect => {
            if answer.text.is_some() || answer.boolean.is_some() {
                return Err(format!(
                    "multi-select question {} accepts selected or other text",
                    question.id
                ));
            }
            validate_selected_options(question, &answer.selected)?;
            let other = answer
                .other
                .as_deref()
                .filter(|value| !value.trim().is_empty());
            if other.is_some() && !question.allow_other {
                return Err(format!("question {} does not allow Other", question.id));
            }
            let count = answer.selected.len() as u32 + u32::from(other.is_some());
            if count == 0 {
                return Err(format!(
                    "multi-select question {} needs at least one choice",
                    question.id
                ));
            }
            if count < question.min_selections.unwrap_or(1) {
                return Err(format!(
                    "multi-select question {} needs more choices",
                    question.id
                ));
            }
            if question.max_selections.is_some_and(|max| count > max) {
                return Err(format!(
                    "multi-select question {} has too many choices",
                    question.id
                ));
            }
        }
        QuestionKind::Boolean => {
            if answer.boolean.is_none()
                || !answer.selected.is_empty()
                || answer.text.is_some()
                || answer.other.is_some()
            {
                return Err(format!(
                    "boolean question {} needs only a boolean value",
                    question.id
                ));
            }
        }
        QuestionKind::Text => {
            if !answer.selected.is_empty() || answer.boolean.is_some() || answer.other.is_some() {
                return Err(format!("text question {} needs only text", question.id));
            }
            if answer
                .text
                .as_deref()
                .is_none_or(|value| value.trim().is_empty())
            {
                return Err(format!("text question {} needs an answer", question.id));
            }
        }
    }
    Ok(())
}

fn validate_selected_options(question: &QuestionPrompt, selected: &[String]) -> Result<(), String> {
    let mut seen = HashSet::new();
    for selected_id in selected {
        if !seen.insert(selected_id.as_str()) {
            return Err(format!(
                "question {} repeats option {selected_id}",
                question.id
            ));
        }
        let Some(option) = question
            .options
            .iter()
            .find(|option| option.id == *selected_id)
        else {
            return Err(format!(
                "question {} has unknown option {selected_id}",
                question.id
            ));
        };
        if option.disabled {
            return Err(format!(
                "question {} option {selected_id} is disabled",
                question.id
            ));
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Pending,
    InProgress,
    Completed,
    Blocked,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskItem {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub detail: Option<String>,
    pub status: TaskStatus,
    #[serde(default)]
    pub blocked_reason: Option<String>,
    #[serde(default)]
    pub call_id: Option<String>,
    #[serde(default)]
    pub output_path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskList {
    pub id: String,
    pub title: String,
    pub items: Vec<TaskItem>,
}

impl TaskList {
    pub fn validate(&self) -> Result<(), String> {
        require_text("task list id", &self.id)?;
        require_text("task list title", &self.title)?;
        validate_task_items(&self.items)
    }
}

fn validate_task_items(items: &[TaskItem]) -> Result<(), String> {
    let mut ids = HashSet::new();
    for item in items {
        require_text("task item id", &item.id)?;
        require_text("task item title", &item.title)?;
        if !ids.insert(item.id.as_str()) {
            return Err(format!("duplicate task item id: {}", item.id));
        }
        if item.status == TaskStatus::Blocked
            && item
                .blocked_reason
                .as_deref()
                .is_none_or(|reason| reason.trim().is_empty())
        {
            return Err(format!("blocked task {} needs a reason", item.id));
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanStatus {
    Draft,
    AwaitingConfirmation,
    Confirmed,
    Executing,
    Completed,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanFileAction {
    Create,
    Modify,
    Delete,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanFileEstimate {
    pub path: String,
    pub action: PlanFileAction,
    #[serde(default)]
    pub added: u32,
    #[serde(default)]
    pub removed: u32,
    #[serde(default)]
    pub binary: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanRevision {
    pub number: u32,
    #[serde(default)]
    pub added_item_ids: Vec<String>,
    #[serde(default)]
    pub changed_item_ids: Vec<String>,
    #[serde(default)]
    pub removed_item_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub id: String,
    pub goal: String,
    #[serde(default)]
    pub summary: Option<String>,
    pub status: PlanStatus,
    pub tasks: TaskList,
    #[serde(default)]
    pub files: Vec<PlanFileEstimate>,
    pub revision: PlanRevision,
}

impl Plan {
    pub fn validate(&self) -> Result<(), String> {
        require_text("plan id", &self.id)?;
        require_text("plan goal", &self.goal)?;
        self.tasks.validate()?;
        if self.revision.number == 0 {
            return Err("plan revision must start at 1".to_string());
        }
        let mut paths = HashSet::new();
        for file in &self.files {
            require_text("plan file path", &file.path)?;
            if !paths.insert(file.path.as_str()) {
                return Err(format!("duplicate plan file path: {}", file.path));
            }
        }
        let item_ids: HashSet<&str> = self
            .tasks
            .items
            .iter()
            .map(|item| item.id.as_str())
            .collect();
        let added = unique_ids("plan added item", &self.revision.added_item_ids)?;
        let changed = unique_ids("plan changed item", &self.revision.changed_item_ids)?;
        let removed = unique_ids("plan removed item", &self.revision.removed_item_ids)?;
        for id in &added {
            if !item_ids.contains(id) {
                return Err(format!("added plan item {id} is not in the task list"));
            }
        }
        for id in &changed {
            if !item_ids.contains(id) {
                return Err(format!("changed plan item {id} is not in the task list"));
            }
        }
        for id in &removed {
            if item_ids.contains(id) {
                return Err(format!("removed plan item {id} is still in the task list"));
            }
        }
        if added.iter().any(|id| changed.contains(id)) {
            return Err("plan item cannot be both added and changed".to_string());
        }
        Ok(())
    }
}

fn unique_ids<'a>(label: &str, values: &'a [String]) -> Result<HashSet<&'a str>, String> {
    let mut ids = HashSet::new();
    for value in values {
        require_text(label, value)?;
        if !ids.insert(value.as_str()) {
            return Err(format!("duplicate {label}: {value}"));
        }
    }
    Ok(ids)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextBreakdown {
    pub system_tokens: u64,
    pub tool_schema_tokens: u64,
    pub tool_result_tokens: u64,
    pub message_tokens: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextDetails {
    pub estimated_tokens: u64,
    pub breakdown: ContextBreakdown,
    #[serde(default)]
    pub free_tokens: Option<u64>,
    #[serde(default)]
    pub cache_read_tokens: u64,
    #[serde(default)]
    pub compaction_threshold_tokens: Option<u64>,
    #[serde(default)]
    pub manual_compaction_available: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReconnectPhase {
    Disconnected,
    Reconnecting,
    Recovered,
    Failed,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReconnectStage {
    Request,
    Stream,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReconnectStatus {
    pub phase: ReconnectPhase,
    pub stage: ReconnectStage,
    pub attempt: u32,
    pub max_attempts: u32,
    #[serde(default)]
    pub delay_ms: u64,
    pub message: String,
    pub resumes_turn: bool,
    pub can_retry_now: bool,
    pub can_cancel: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointStep {
    pub step: u32,
    pub call_id: String,
    pub patch_path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointFile {
    pub step: u32,
    pub path: String,
    pub status: ChangeStatus,
    pub added: u32,
    pub removed: u32,
    pub binary: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub id: String,
    pub turn: u32,
    pub created_at: String,
    pub turn_status: String,
    pub steps: Vec<CheckpointStep>,
    pub files: Vec<CheckpointFile>,
    pub file_count: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Session {
        session_id: String,
        title: String,
        cwd: String,
        resumed: bool,
    },
    UserMessage {
        session_id: String,
        text: String,
        #[serde(default)]
        images: Vec<ImageSummary>,
    },
    TurnStarted {
        session_id: String,
        turn: u32,
    },
    TextDelta {
        session_id: String,
        delta: String,
    },
    ReasoningDelta {
        session_id: String,
        delta: String,
    },
    AssistantMessage {
        session_id: String,
        text: String,
    },
    ToolStarted {
        session_id: String,
        call_id: String,
        command: String,
        #[serde(default)]
        description: String,
    },
    ToolFinished {
        session_id: String,
        call_id: String,
        #[serde(default)]
        description: String,
        exit_code: Option<i32>,
        status: String,
        duration_ms: u64,
        output_path: String,
        output_preview: String,
    },
    ContextEdited {
        session_id: String,
        accepted: bool,
        before_items: usize,
        after_items: usize,
        tokens_before: u64,
        tokens_after: u64,
        error: Option<String>,
    },
    UsageUpdated {
        session_id: String,
        usage: Usage,
        cost_usd: Option<f64>,
        context_tokens: u64,
        #[serde(default)]
        context_window: Option<u64>,
        #[serde(default)]
        context: Option<ContextDetails>,
    },
    Changes {
        session_id: String,
        step: u32,
        call_id: String,
        patch_path: String,
        files: Vec<FileChange>,
    },
    ApprovalRequested {
        session_id: String,
        request: ApprovalRequest,
    },
    ApprovalResolved {
        session_id: String,
        resolution: ApprovalResolution,
    },
    QuestionRequested {
        session_id: String,
        request: QuestionRequest,
    },
    QuestionResolved {
        session_id: String,
        response: QuestionResponse,
    },
    TasksUpdated {
        session_id: String,
        tasks: TaskList,
    },
    PlanUpdated {
        session_id: String,
        plan: Plan,
    },
    ReconnectChanged {
        session_id: String,
        status: ReconnectStatus,
    },
    CheckpointCreated {
        session_id: String,
        checkpoint: Checkpoint,
    },
    Note {
        session_id: String,
        message: String,
        error: bool,
    },
    TurnFinished {
        session_id: String,
        status: String,
        reply: String,
        turns: u32,
        usage: Usage,
        cost_usd: Option<f64>,
        #[serde(default)]
        elapsed_ms: u64,
    },
    Error {
        session_id: String,
        message: String,
    },
}

impl Event {
    pub fn is_durable(&self) -> bool {
        !matches!(
            self,
            Event::TextDelta { .. } | Event::ReasoningDelta { .. } | Event::ReconnectChanged { .. }
        )
    }
}

fn default_true() -> bool {
    true
}

fn require_text(label: &str, value: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        Err(format!("{label} cannot be empty"))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn approval_request() -> ApprovalRequest {
        ApprovalRequest {
            id: "approval-1".to_string(),
            kind: ApprovalKind::Command,
            title: "Allow this command?".to_string(),
            body: "Removes the build directory.".to_string(),
            tool: "bash".to_string(),
            command: Some("rm -rf build".to_string()),
            paths: vec!["build".to_string()],
            preview: "$ rm -rf build".to_string(),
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
                    id: "session".to_string(),
                    label: "Allow for session".to_string(),
                    action: ApprovalAction::AllowSession,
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
            note: Some(ApprovalNote {
                label: "Reason for denial".to_string(),
                placeholder: Some("Optional note".to_string()),
                required: false,
            }),
            expires_at: Some("2026-12-20T12:00:00Z".to_string()),
        }
    }

    #[test]
    fn approval_schema_and_resolution_are_stable() {
        let request = approval_request();
        request.validate().unwrap();
        let event = Event::ApprovalRequested {
            session_id: "session-1".to_string(),
            request: request.clone(),
        };
        let value = serde_json::to_value(&event).unwrap();
        assert_eq!(value["type"], "approval_requested");
        assert_eq!(value["request"]["kind"], "command");
        assert_eq!(value["request"]["risk"], "high");
        assert_eq!(value["request"]["options"][0]["action"], "allow_once");
        assert_eq!(value["request"]["default_option_id"], "deny");
        assert!(event.is_durable());

        let resolution = ApprovalResolution {
            request_id: request.id.clone(),
            outcome: ApprovalOutcome::Denied,
            option_id: Some("deny".to_string()),
            note: Some("Keep the build directory.".to_string()),
        };
        request.validate_resolution(&resolution).unwrap();
        let event = Event::ApprovalResolved {
            session_id: "session-1".to_string(),
            resolution,
        };
        let value = serde_json::to_value(&event).unwrap();
        assert_eq!(value["type"], "approval_resolved");
        assert_eq!(value["resolution"]["outcome"], "denied");
    }

    #[test]
    fn critical_approval_cannot_persist_authority() {
        let mut request = approval_request();
        request.risk = ApprovalRisk::Critical;
        assert!(request.validate().unwrap_err().contains("cannot persist"));

        request.options.retain(|option| {
            !matches!(
                option.action,
                ApprovalAction::AllowSession | ApprovalAction::AllowAlways
            )
        });
        request.validate().unwrap();
    }

    #[test]
    fn question_schema_carries_typed_answers_and_validation() {
        let request = QuestionRequest {
            id: "question-1".to_string(),
            title: "Clarify the implementation".to_string(),
            description: None,
            questions: vec![
                QuestionPrompt {
                    id: "scope".to_string(),
                    kind: QuestionKind::MultiSelect,
                    prompt: "Which targets should change?".to_string(),
                    description: None,
                    required: true,
                    options: vec![
                        QuestionOption {
                            id: "api".to_string(),
                            label: "API".to_string(),
                            description: None,
                            disabled: false,
                            disabled_reason: None,
                        },
                        QuestionOption {
                            id: "ui".to_string(),
                            label: "UI".to_string(),
                            description: None,
                            disabled: false,
                            disabled_reason: None,
                        },
                    ],
                    allow_other: true,
                    other_label: Some("Other".to_string()),
                    min_selections: Some(1),
                    max_selections: Some(3),
                    placeholder: None,
                },
                QuestionPrompt {
                    id: "confirm".to_string(),
                    kind: QuestionKind::Boolean,
                    prompt: "Continue?".to_string(),
                    description: None,
                    required: true,
                    options: Vec::new(),
                    allow_other: false,
                    other_label: None,
                    min_selections: None,
                    max_selections: None,
                    placeholder: None,
                },
            ],
            allow_skip: true,
            submit_label: Some("Apply".to_string()),
            expires_at: None,
        };
        request.validate().unwrap();
        let response = QuestionResponse {
            request_id: request.id.clone(),
            outcome: QuestionOutcome::Answered,
            answers: vec![
                QuestionAnswer {
                    question_id: "scope".to_string(),
                    selected: vec!["api".to_string()],
                    text: None,
                    boolean: None,
                    other: Some("CLI".to_string()),
                    skipped: false,
                },
                QuestionAnswer {
                    question_id: "confirm".to_string(),
                    selected: Vec::new(),
                    text: None,
                    boolean: Some(true),
                    other: None,
                    skipped: false,
                },
            ],
        };
        request.validate_response(&response).unwrap();
        let event = Event::QuestionResolved {
            session_id: "session-1".to_string(),
            response,
        };
        let value = serde_json::to_value(&event).unwrap();
        assert_eq!(value["type"], "question_resolved");
        assert_eq!(value["response"]["outcome"], "answered");
        assert_eq!(value["response"]["answers"][0]["selected"][0], "api");
        assert_eq!(value["response"]["answers"][1]["boolean"], true);
    }

    #[test]
    fn plan_revision_and_checkpoint_schema_are_explicit() {
        let plan = Plan {
            id: "plan-1".to_string(),
            goal: "Add word count".to_string(),
            summary: None,
            status: PlanStatus::AwaitingConfirmation,
            tasks: TaskList {
                id: "tasks-1".to_string(),
                title: "Implementation".to_string(),
                items: vec![TaskItem {
                    id: "step-1".to_string(),
                    title: "Update parser".to_string(),
                    detail: None,
                    status: TaskStatus::Pending,
                    blocked_reason: None,
                    call_id: None,
                    output_path: None,
                }],
            },
            files: vec![PlanFileEstimate {
                path: "src/lib.rs".to_string(),
                action: PlanFileAction::Modify,
                added: 14,
                removed: 2,
                binary: false,
            }],
            revision: PlanRevision {
                number: 1,
                added_item_ids: vec!["step-1".to_string()],
                changed_item_ids: Vec::new(),
                removed_item_ids: Vec::new(),
            },
        };
        plan.validate().unwrap();
        let event = Event::PlanUpdated {
            session_id: "session-1".to_string(),
            plan,
        };
        let value = serde_json::to_value(&event).unwrap();
        assert_eq!(value["type"], "plan_updated");
        assert_eq!(value["plan"]["status"], "awaiting_confirmation");
        assert_eq!(value["plan"]["revision"]["added_item_ids"][0], "step-1");

        let checkpoint = Checkpoint {
            id: "checkpoint-1".to_string(),
            turn: 2,
            created_at: "2026-12-20T12:41:08Z".to_string(),
            turn_status: "completed".to_string(),
            steps: vec![CheckpointStep {
                step: 3,
                call_id: "call-3".to_string(),
                patch_path: "/tmp/0003.patch".to_string(),
            }],
            files: vec![CheckpointFile {
                step: 3,
                path: "src/lib.rs".to_string(),
                status: ChangeStatus::Modified,
                added: 14,
                removed: 2,
                binary: false,
            }],
            file_count: 1,
        };
        let event = Event::CheckpointCreated {
            session_id: "session-1".to_string(),
            checkpoint,
        };
        let value = serde_json::to_value(&event).unwrap();
        assert_eq!(value["type"], "checkpoint_created");
        assert_eq!(value["checkpoint"]["files"][0]["status"], "modified");
        assert!(event.is_durable());
    }

    #[test]
    fn reconnect_status_is_transient_and_carries_recovery_state() {
        let event = Event::ReconnectChanged {
            session_id: "session-1".to_string(),
            status: ReconnectStatus {
                phase: ReconnectPhase::Reconnecting,
                stage: ReconnectStage::Stream,
                attempt: 2,
                max_attempts: 5,
                delay_ms: 400,
                message: "stream ended unexpectedly".to_string(),
                resumes_turn: true,
                can_retry_now: false,
                can_cancel: true,
            },
        };
        let value = serde_json::to_value(&event).unwrap();
        assert_eq!(value["type"], "reconnect_changed");
        assert_eq!(value["status"]["phase"], "reconnecting");
        assert_eq!(value["status"]["stage"], "stream");
        assert_eq!(
            value,
            json!({
                "type": "reconnect_changed",
                "session_id": "session-1",
                "status": {
                    "phase": "reconnecting",
                    "stage": "stream",
                    "attempt": 2,
                    "max_attempts": 5,
                    "delay_ms": 400,
                    "message": "stream ended unexpectedly",
                    "resumes_turn": true,
                    "can_retry_now": false,
                    "can_cancel": true
                }
            })
        );
        assert!(!event.is_durable());
    }
}

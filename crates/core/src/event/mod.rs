mod approval;
mod checkpoint;
mod plan;
mod question;
mod status;
mod task;

pub use approval::*;
pub use checkpoint::*;
pub use plan::*;
pub use question::*;
pub use status::*;
pub use task::*;

use crate::images::ImageSummary;
use serde::{Deserialize, Serialize};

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
        #[serde(default)]
        turn: Option<u32>,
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
    RewindApplied {
        session_id: String,
        checkpoint_id: String,
        turn: u32,
        reverted_checkpoint_ids: Vec<String>,
        restored_context: bool,
        restored_context_tokens: u32,
        #[serde(default)]
        overwrite_confirmed: bool,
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
    pub fn session_id(&self) -> &str {
        match self {
            Event::Session { session_id, .. }
            | Event::UserMessage { session_id, .. }
            | Event::TurnStarted { session_id, .. }
            | Event::TextDelta { session_id, .. }
            | Event::ReasoningDelta { session_id, .. }
            | Event::AssistantMessage { session_id, .. }
            | Event::ToolStarted { session_id, .. }
            | Event::ToolFinished { session_id, .. }
            | Event::ContextEdited { session_id, .. }
            | Event::UsageUpdated { session_id, .. }
            | Event::Changes { session_id, .. }
            | Event::ApprovalRequested { session_id, .. }
            | Event::ApprovalResolved { session_id, .. }
            | Event::QuestionRequested { session_id, .. }
            | Event::QuestionResolved { session_id, .. }
            | Event::TasksUpdated { session_id, .. }
            | Event::PlanUpdated { session_id, .. }
            | Event::ReconnectChanged { session_id, .. }
            | Event::CheckpointCreated { session_id, .. }
            | Event::RewindApplied { session_id, .. }
            | Event::Note { session_id, .. }
            | Event::TurnFinished { session_id, .. }
            | Event::Error { session_id, .. } => session_id,
        }
    }

    pub fn is_durable(&self) -> bool {
        !matches!(
            self,
            Event::TextDelta { .. } | Event::ReasoningDelta { .. } | Event::ReconnectChanged { .. }
        )
    }
}

pub(super) fn require_text(label: &str, value: &str) -> Result<(), String> {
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
            title: "Fix parser".to_string(),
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
            context_path: Some("checkpoints/checkpoint-1/context.before.json".to_string()),
        };
        let event = Event::CheckpointCreated {
            session_id: "session-1".to_string(),
            checkpoint,
        };
        let value = serde_json::to_value(&event).unwrap();
        assert_eq!(value["type"], "checkpoint_created");
        assert_eq!(value["checkpoint"]["files"][0]["status"], "modified");
        assert_eq!(value["checkpoint"]["title"], "Fix parser");
        assert_eq!(
            value["checkpoint"]["context_path"],
            "checkpoints/checkpoint-1/context.before.json"
        );
        assert!(event.is_durable());
    }

    #[test]
    fn old_checkpoint_and_user_message_events_keep_their_defaults() {
        let checkpoint: Event = serde_json::from_value(json!({
            "type": "checkpoint_created",
            "session_id": "session-1",
            "checkpoint": {
                "id": "checkpoint-1",
                "turn": 1,
                "created_at": "2026-12-20T12:41:08Z",
                "turn_status": "completed",
                "steps": [],
                "files": [],
                "file_count": 0
            }
        }))
        .unwrap();
        let Event::CheckpointCreated { checkpoint, .. } = checkpoint else {
            panic!("expected checkpoint event");
        };
        assert_eq!(checkpoint.title, "");
        assert_eq!(checkpoint.context_path, None);

        let user: Event = serde_json::from_value(json!({
            "type": "user_message",
            "session_id": "session-1",
            "text": "hello"
        }))
        .unwrap();
        let Event::UserMessage { turn, .. } = user else {
            panic!("expected user message event");
        };
        assert_eq!(turn, None);
    }

    #[test]
    fn rewind_applied_is_durable_and_round_trips() {
        let event = Event::RewindApplied {
            session_id: "session-1".to_string(),
            checkpoint_id: "checkpoint-2".to_string(),
            turn: 2,
            reverted_checkpoint_ids: vec!["checkpoint-2".to_string(), "checkpoint-3".to_string()],
            restored_context: true,
            restored_context_tokens: 1820,
            overwrite_confirmed: true,
        };
        assert!(event.is_durable());
        let value = serde_json::to_value(&event).unwrap();
        assert_eq!(value["type"], "rewind_applied");
        assert_eq!(value["checkpoint_id"], "checkpoint-2");
        assert_eq!(value["reverted_checkpoint_ids"][1], "checkpoint-3");
        assert_eq!(value["restored_context_tokens"], 1820);
        let decoded: Event = serde_json::from_value(value).unwrap();
        assert_eq!(
            serde_json::to_value(&decoded).unwrap(),
            serde_json::to_value(&event).unwrap()
        );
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

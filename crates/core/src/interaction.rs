use crate::cancel::CancelToken;
use crate::event::{
    ApprovalAction, ApprovalNote, ApprovalOption, ApprovalOutcome, ApprovalRequest,
    ApprovalResolution, ApprovalRisk, Event, QuestionOutcome, QuestionPrompt, QuestionRequest,
    QuestionResponse,
};
use serde::Deserialize;
use std::str::FromStr;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalPolicy {
    #[default]
    AllowAll,
    Dangerous,
    Ask,
}

impl ApprovalPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            ApprovalPolicy::AllowAll => "allow_all",
            ApprovalPolicy::Dangerous => "dangerous",
            ApprovalPolicy::Ask => "ask",
        }
    }

    pub fn needs_approval(self, command: &str) -> bool {
        match self {
            ApprovalPolicy::AllowAll => false,
            ApprovalPolicy::Dangerous => {
                matches!(
                    command_risk(command),
                    ApprovalRisk::High | ApprovalRisk::Critical
                )
            }
            ApprovalPolicy::Ask => true,
        }
    }
}

impl FromStr for ApprovalPolicy {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim() {
            "allow_all" => Ok(ApprovalPolicy::AllowAll),
            "dangerous" => Ok(ApprovalPolicy::Dangerous),
            "ask" => Ok(ApprovalPolicy::Ask),
            other => Err(format!(
                "unknown approval policy {other:?}; expected allow_all, dangerous, or ask"
            )),
        }
    }
}

pub trait UserInput {
    fn approve(
        &mut self,
        request: ApprovalRequest,
        cancel: &CancelToken,
        emit: &mut dyn FnMut(Event),
    ) -> ApprovalResolution;

    fn ask(
        &mut self,
        request: QuestionRequest,
        cancel: &CancelToken,
        emit: &mut dyn FnMut(Event),
    ) -> QuestionResponse;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoUserInput;

impl UserInput for NoUserInput {
    fn approve(
        &mut self,
        request: ApprovalRequest,
        _cancel: &CancelToken,
        _emit: &mut dyn FnMut(Event),
    ) -> ApprovalResolution {
        ApprovalResolution {
            request_id: request.id,
            outcome: ApprovalOutcome::Denied,
            option_id: request
                .options
                .iter()
                .find(|option| option.action == ApprovalAction::Deny)
                .map(|option| option.id.clone()),
            note: Some("Approval is unavailable in this run.".to_string()),
        }
    }

    fn ask(
        &mut self,
        request: QuestionRequest,
        _cancel: &CancelToken,
        _emit: &mut dyn FnMut(Event),
    ) -> QuestionResponse {
        QuestionResponse {
            request_id: request.id,
            outcome: QuestionOutcome::Cancelled,
            answers: Vec::new(),
        }
    }
}

pub fn command_risk(command: &str) -> ApprovalRisk {
    let lower = command.to_ascii_lowercase();
    let compact = lower.split_whitespace().collect::<Vec<_>>().join(" ");
    let critical = [
        "rm -rf /", "rm -fr /", "rm -rf ~", "rm -fr ~", "mkfs", "of=/dev/", ">/dev/sd", ":(){",
    ];
    if critical.iter().any(|pattern| compact.contains(pattern)) {
        return ApprovalRisk::Critical;
    }
    let high_phrases = [
        "git reset --hard",
        "git clean -",
        "git push --force",
        "git push -f",
        "git rm ",
        "chmod -r",
        "chown -r",
        " -delete",
    ];
    let words = compact
        .split(|character: char| {
            character.is_whitespace()
                || matches!(character, ';' | '&' | '|' | '(' | ')' | '<' | '>')
        })
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>();
    let destructive_word = words.iter().any(|word| {
        matches!(
            *word,
            "rm" | "rmdir" | "shred" | "truncate" | "chmod" | "chown"
        )
    });
    if destructive_word || high_phrases.iter().any(|pattern| compact.contains(pattern)) {
        return ApprovalRisk::High;
    }
    let medium_phrases = [
        ">>",
        " >",
        "sed -i",
        "perl -i",
        "npm publish",
        "cargo publish",
        "git commit",
        "git push",
    ];
    let writing_word = words.iter().any(|word| {
        matches!(
            *word,
            "tee" | "mv" | "cp" | "install" | "curl" | "wget" | "touch"
        )
    });
    if writing_word
        || medium_phrases
            .iter()
            .any(|pattern| compact.contains(pattern))
    {
        return ApprovalRisk::Medium;
    }
    ApprovalRisk::Low
}

pub fn build_approval_request(
    turn: u32,
    call_id: &str,
    command: &str,
    description: &str,
) -> ApprovalRequest {
    let risk = command_risk(command);
    let risk_label = match risk {
        ApprovalRisk::Low => "standard command",
        ApprovalRisk::Medium => "writes or changes files",
        ApprovalRisk::High => "destructive · review carefully",
        ApprovalRisk::Critical => "critical · irreversible",
    };
    let mut options = vec![ApprovalOption {
        id: "allow-once".to_string(),
        label: "Allow once".to_string(),
        action: ApprovalAction::AllowOnce,
        disabled: false,
        reason: None,
    }];
    if risk != ApprovalRisk::Critical {
        options.push(ApprovalOption {
            id: "allow-session".to_string(),
            label: "Allow for session".to_string(),
            action: ApprovalAction::AllowSession,
            disabled: false,
            reason: None,
        });
    }
    options.push(ApprovalOption {
        id: "deny".to_string(),
        label: "Deny".to_string(),
        action: ApprovalAction::Deny,
        disabled: false,
        reason: None,
    });
    let body = if description.trim().is_empty() {
        "The agent wants to run this Bash command.".to_string()
    } else {
        description.trim().to_string()
    };
    let request = ApprovalRequest {
        id: format!("approval-{turn}-{call_id}"),
        kind: crate::event::ApprovalKind::Command,
        title: "Allow this command?".to_string(),
        body,
        tool: "bash".to_string(),
        command: Some(command.to_string()),
        paths: Vec::new(),
        preview: format!("$ {command}"),
        risk,
        risk_label: Some(risk_label.to_string()),
        default_option_id: Some("deny".to_string()),
        options,
        note: Some(ApprovalNote {
            label: "Reason for denial".to_string(),
            placeholder: Some("Optional note for the agent".to_string()),
            required: false,
        }),
        expires_at: None,
    };
    debug_assert!(request.validate().is_ok());
    request
}

pub fn approval_is_allowed(resolution: &ApprovalResolution) -> bool {
    matches!(
        resolution.outcome,
        ApprovalOutcome::AllowedOnce
            | ApprovalOutcome::AllowedSession
            | ApprovalOutcome::AllowedAlways
    )
}

#[derive(Deserialize)]
struct QuestionRequestDraft {
    #[serde(default)]
    id: Option<String>,
    title: String,
    #[serde(default)]
    description: Option<String>,
    questions: Vec<QuestionPrompt>,
    #[serde(default = "default_true")]
    allow_skip: bool,
    #[serde(default)]
    submit_label: Option<String>,
    #[serde(default)]
    expires_at: Option<String>,
}

fn default_true() -> bool {
    true
}

pub fn extract_question_request(
    text: &str,
    turn: u32,
) -> Option<Result<(String, QuestionRequest), String>> {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines
        .iter()
        .position(|line| line.trim() == "```dot-code-question")?;
    let Some(end) = lines
        .iter()
        .enumerate()
        .skip(start + 1)
        .find_map(|(index, line)| (line.trim() == "```").then_some(index))
    else {
        return Some(Err(
            "unterminated dot-code-question block; close it with ```".to_string(),
        ));
    };
    let payload = lines[start + 1..end].join("\n");
    let draft = match serde_json::from_str::<QuestionRequestDraft>(&payload) {
        Ok(draft) => draft,
        Err(error) => {
            return Some(Err(format!("invalid dot-code-question JSON: {error}")));
        }
    };
    let request = QuestionRequest {
        id: draft
            .id
            .filter(|id| !id.trim().is_empty())
            .unwrap_or_else(|| {
                format!(
                    "question-{turn}-{}",
                    &Uuid::new_v4().simple().to_string()[..8]
                )
            }),
        title: draft.title,
        description: draft.description,
        questions: draft.questions,
        allow_skip: draft.allow_skip,
        submit_label: draft.submit_label,
        expires_at: draft.expires_at,
    };
    if let Err(error) = request.validate() {
        return Some(Err(format!("invalid dot-code-question request: {error}")));
    }
    let mut cleaned: Vec<&str> = Vec::with_capacity(lines.len());
    cleaned.extend_from_slice(&lines[..start]);
    cleaned.extend_from_slice(&lines[end + 1..]);
    while cleaned.last().is_some_and(|line| line.trim().is_empty()) {
        cleaned.pop();
    }
    let cleaned = cleaned.join("\n").trim_end().to_string();
    Some(Ok((cleaned, request)))
}

pub fn question_response_message(response: &QuestionResponse) -> String {
    let outcome = match response.outcome {
        QuestionOutcome::Answered => "answered",
        QuestionOutcome::Skipped => "skipped",
        QuestionOutcome::Cancelled => "cancelled",
    };
    let payload = serde_json::to_string(response).unwrap_or_else(|_| "{}".to_string());
    format!("[question response · {outcome}] {payload}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_policy_selects_dangerous_commands_only_when_configured() {
        assert!(!ApprovalPolicy::AllowAll.needs_approval("rm -rf build"));
        assert!(ApprovalPolicy::Dangerous.needs_approval("rm -rf build"));
        assert!(!ApprovalPolicy::Dangerous.needs_approval("ls -la"));
        assert!(ApprovalPolicy::Ask.needs_approval("ls -la"));
    }

    #[test]
    fn critical_approval_does_not_offer_session_persistence() {
        let request = build_approval_request(1, "call", "rm -rf /", "Remove the filesystem");
        assert_eq!(request.risk, ApprovalRisk::Critical);
        assert!(request.options.iter().all(|option| {
            !matches!(
                option.action,
                ApprovalAction::AllowSession | ApprovalAction::AllowAlways
            )
        }));
        assert!(request.validate().is_ok());
    }

    #[test]
    fn question_protocol_is_removed_from_visible_text() {
        let text = "I need one choice.\n\n```dot-code-question\n{\"title\":\"Pick\",\"questions\":[{\"id\":\"q\",\"kind\":\"text\",\"prompt\":\"Name?\"}]}\n```\n";
        let (cleaned, request) = extract_question_request(text, 2).unwrap().unwrap();
        assert_eq!(cleaned, "I need one choice.");
        assert_eq!(request.title, "Pick");
        assert_eq!(request.questions.len(), 1);
        assert!(request.validate().is_ok());
    }

    #[test]
    fn malformed_question_protocol_is_reported() {
        let text = "```dot-code-question\n{\"title\":\"Pick\"}\n```";
        assert!(extract_question_request(text, 1)
            .unwrap()
            .unwrap_err()
            .contains("missing field"));
    }
}

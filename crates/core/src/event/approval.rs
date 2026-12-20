use super::require_text;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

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

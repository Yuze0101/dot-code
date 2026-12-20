use super::require_text;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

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

fn default_true() -> bool {
    true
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

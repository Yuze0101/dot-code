use super::require_text;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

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

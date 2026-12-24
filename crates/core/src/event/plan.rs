use super::{TaskList, require_text};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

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

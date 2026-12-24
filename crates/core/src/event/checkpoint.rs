use super::ChangeStatus;
use serde::{Deserialize, Serialize};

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
    #[serde(default)]
    pub title: String,
    pub created_at: String,
    pub turn_status: String,
    pub steps: Vec<CheckpointStep>,
    pub files: Vec<CheckpointFile>,
    pub file_count: u32,
    #[serde(default)]
    pub context_path: Option<String>,
}

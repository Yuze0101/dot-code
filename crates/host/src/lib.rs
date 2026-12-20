mod accounts;
mod attachment;
mod auth;
mod catalog;
mod changes;
mod config;
mod error;
mod files;
mod home;
mod host;
mod interaction;
mod oauth;
mod project;
mod revert;
mod session_store;
mod sessions;
mod skills;
mod trace;

pub use attachment::ImageInfo;
pub use catalog::{preset, presets, Preset};
pub use dot_code_core::cancel::CancelToken;
pub use dot_code_core::event::{
    ApprovalAction, ApprovalKind, ApprovalNote, ApprovalOption, ApprovalOutcome, ApprovalRequest,
    ApprovalResolution, ApprovalRisk, ChangeStatus, Checkpoint, CheckpointFile, CheckpointStep,
    ContextBreakdown, ContextDetails, Event, FileChange, Plan, PlanFileAction, PlanFileEstimate,
    PlanRevision, PlanStatus, QuestionAnswer, QuestionKind, QuestionOption, QuestionOutcome,
    QuestionPrompt, QuestionRequest, QuestionResponse, ReconnectPhase, ReconnectStage,
    ReconnectStatus, TaskItem, TaskList, TaskStatus, Usage,
};
pub use dot_code_core::images::ImageSummary;
pub use dot_code_core::interaction::{ApprovalPolicy, UserInput};
pub use dot_code_core::provider::{ModelInfo, ProviderKind};
pub use error::HostError;
pub use files::{ContextChunk, OutputChunk};
pub use host::{
    ApiLogin, Host, LoginOutcome, OAuthOptions, ProfileInfo, ProjectInfo, RunOptions, RunOutcome,
    RunSelection, StatusReport, TraceOptions, TraceReport,
};
pub use revert::{RevertFilePreview, RevertPreview};
pub use session_store::{clean_title, SessionMeta, StoredEvent};
pub use skills::SkillInfo;

mod auth;
mod catalog;
mod changes;
mod config;
mod error;
mod home;
mod host;
mod interaction;
mod oauth;
mod session;
mod skills;
mod trace;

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
pub use host::{
    ApiLogin, ContextChunk, Host, ImageInfo, LoginOutcome, OAuthOptions, OutputChunk, ProfileInfo,
    ProjectInfo, RevertFilePreview, RevertPreview, RunOptions, RunOutcome, RunSelection,
    StatusReport, TraceOptions, TraceReport,
};
pub use session::{clean_title, SessionMeta, StoredEvent};
pub use skills::SkillInfo;

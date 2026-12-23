mod accounts;
mod attachment;
mod auth;
mod catalog;
mod changes;
mod commands;
mod config;
mod error;
mod files;
mod git;
mod highlights;
mod home;
mod host;
mod inbox;
mod interaction;
mod magpie;
mod mcp;
mod oauth;
mod permissions;
mod project;
mod recovery;
mod revert;
mod review;
mod rewind;
mod search;
mod session_store;
mod sessions;
mod settings;
mod shell;
mod skills;
mod suggestion;
mod trace;
mod trash;
mod usage;
pub mod workspace_files;
mod workspaces;
mod worktrees;

pub use attachment::ImageInfo;
pub use catalog::{preset, presets, reasoning_efforts_for, Preset};
pub use commands::UserCommand;
pub use config::{
    Connection, ContextWindowSource, McpServerConfig, ModelMetadata, ProjectScript, ProjectScripts,
};
pub use dot_code_core::agent::SteerInput;
pub use dot_code_core::cancel::CancelToken;
pub use dot_code_core::event::{
    ApprovalAction, ApprovalKind, ApprovalNote, ApprovalOption, ApprovalOutcome, ApprovalRequest,
    ApprovalResolution, ApprovalRisk, ChangeStatus, Checkpoint, CheckpointFile, CheckpointStep,
    ContextBreakdown, ContextDetails, ContextTokenSource, Event, FileChange, Plan, PlanFileAction,
    PlanFileEstimate, PlanRevision, PlanStatus, QuestionAnswer, QuestionKind, QuestionOption,
    QuestionOutcome, QuestionPrompt, QuestionRequest, QuestionResponse, ReconnectPhase,
    ReconnectStage, ReconnectStatus, TaskItem, TaskList, TaskStatus, Usage,
};
pub use dot_code_core::images::ImageSummary;
pub use dot_code_core::interaction::{ApprovalPolicy, UserInput};
pub use dot_code_core::provider::{
    clamp_reasoning_effort, normalize_reasoning_effort, ModelInfo, ProviderKind,
};
pub use error::HostError;
pub use files::{ContextChunk, OutputChunk};
pub use git::{
    CommitInfo, CommitSummary, GitAction, GitBranch, GitCommitDetail, GitCommitFile, GitDiff,
    GitFile, GitLogEntry, GitRemote, GitStatus, PullRequestResult,
};
pub use highlights::{HighlightRelease, HighlightsStatus};
pub use host::{
    ApiLogin, ConnectionDraft, Host, LoginOutcome, OAuthOptions, ProfileInfo, ProjectInfo,
    RunOptions, RunOutcome, RunSelection, StatusReport, TraceOptions, TraceReport,
};
pub use inbox::{InboxMessage, InboxStatus};
pub use mcp::{McpServerInfo, McpToolInfo};
pub use permissions::{PermissionEffect, ToolPermission, ToolPermissionMatrix};
pub use recovery::{RecoveryIssue, RecoveryStatus, RecoverySummaryItem, ServiceHealth};
pub use revert::{RevertFilePreview, RevertPreview};
pub use review::{ReviewChecks, ReviewInfo, ReviewStatus};
pub use rewind::{PutBackOutcome, RewindError, RewindOutcome, RewindPreview};
pub use search::{SearchHit, SearchProject, SearchResults};
pub use session_store::{clean_model_title, clean_title, SessionMeta, StoredEvent};
pub use settings::SettingsSummary;
pub use shell::ShellOutcome;
pub use skills::SkillInfo;
pub use trash::TrashItem;
pub use usage::{
    RecapStatus, TurnStats, UsageHistory, UsageHistoryItem, UsageHistoryTotals, UsageLimitStatus,
    UsageSummary,
};
pub use workspace_files::{AttachmentInfo, BrowseItem, BrowseResult, ReadFileResult};
pub use workspaces::{WorkspaceInventory, WorkspaceItem, WorkspaceOwner, WorkspaceTransfer};
pub use worktrees::{WorktreeInfo, WorktreeList};

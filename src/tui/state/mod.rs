use crate::app::context;
use crate::app::controller::SessionController;
use crate::app::host::{HostRequest, HostResponse};
use crate::app::protocol::SessionSnapshot;
use crate::app::session::{self, PendingSetting};
use crate::app::stats::SessionStatsScope;
use crate::app::transport::HostTransport;
use crate::app::{models, peers, stats};
use crate::core::agent::AgentEvent;
use crate::core::images::{self, ImageSummary, PreparedImage};
use crate::core::metrics::StatsSummary;
use crate::core::provider::ModelInfo;
use crate::core::steer::SteerMessage;
use crate::core::usage::Usage;
use crate::host::{Config, Home, Session, SessionMeta};
use crate::peering::Message;
use crate::present::format_duration;
use base64::Engine as _;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui_image::picker::Picker as ImagePicker;
use ratatui_image::protocol::StatefulProtocol as ImageProtocol;
use std::hash::{Hash, Hasher};
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Instant;

pub(crate) mod adapter;

#[cfg(test)]
use crate::core::code_mode::CodeModeRuntime;
#[cfg(test)]
use crate::core::edits::FileEdit;

use self::adapter::*;
use crate::tui::remote::RemoteHandle;

pub use crate::model::{
    ActiveInfo, ActivityKind, ActivityView, CellView, Item, ItemList, ListOverlay, OverlayItem,
    OverlayKind, TokenRateTracker, TurnView, WorkItem,
};
pub use crate::present::peer_message_label;
pub use crate::runtime::{Handle, WorkerEvent as TuiMessage};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: (u16, u16),
    pub cursor: (u16, u16),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClickAction {
    ToggleCell(String),
    ToggleActivity(String),
    ToggleTurn(usize),
    ToggleReasoning { turn: usize, work: usize },
    ToggleOutput(String),
    ToggleDiff { cell: String, path: String },
    PickerRow(usize),
    OverlayRow(usize),
    OpenJobsOverlay(Option<u64>),
    FollowBottom,
}

#[derive(Clone, Debug)]
pub struct ClickRegion {
    pub rect: Rect,
    pub action: ClickAction,
}

pub struct CachedRender {
    pub key: u64,
    pub lines: Vec<Line<'static>>,
    pub cell_headers: Vec<(ClickAction, usize)>,
    pub image_block: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct ComposerHitLine {
    pub y: u16,
    pub boundaries: Vec<(u16, usize)>,
}

#[derive(Default)]
pub struct RenderCache {
    pub width: usize,
    pub entries: Vec<CachedRender>,
    pub items_version: u64,
    pub stamps: Vec<u64>,
    pub spinner: &'static str,
}

pub struct SearchState {
    pub query: String,
    pub matches: Vec<usize>,
    pub selected: usize,
    pub pending_scroll: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComposerPiece {
    Char(char),
    Image(u64),
    TextBlock(u64),
    File(u64),
}

/// A pasted large text kept as one atomic composer token; expanded on submit.
#[derive(Clone, Debug)]
pub struct ComposerTextBlock {
    pub id: u64,
    pub text: String,
}

/// A pasted non-image file path kept as an atomic token; expanded to its path on submit.
#[derive(Clone, Debug)]
pub struct ComposerFile {
    pub id: u64,
    pub path: PathBuf,
}

/// Pasted text at or above either limit becomes a block token in the composer.
pub const PASTED_TEXT_BLOCK_CHARS: usize = 600;
pub const PASTED_TEXT_BLOCK_LINES: usize = 8;

pub fn should_block_pasted_text(text: &str) -> bool {
    text.chars().count() >= PASTED_TEXT_BLOCK_CHARS
        || text.lines().count() >= PASTED_TEXT_BLOCK_LINES
}

#[derive(Clone, Debug)]
pub struct ComposerImage {
    pub id: u64,
    pub name: String,
    pub prepared: PreparedImage,
}

impl ComposerImage {
    pub fn summary(&self) -> ImageSummary {
        let mut summary = self.prepared.summary(&self.name);
        summary.data_url = Some(self.prepared.data_url());
        summary
    }
}

pub fn image_summary_key(summary: &ImageSummary) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    summary.name.hash(&mut hasher);
    summary.mime.hash(&mut hasher);
    summary.bytes.hash(&mut hasher);
    summary.width.hash(&mut hasher);
    summary.height.hash(&mut hasher);
    // Hash only a compact fingerprint of the data URL: hashing megabytes of base64 on every
    // redraw would stall the 60fps transcript loop.
    if let Some(url) = summary.data_url.as_deref() {
        let bytes = url.as_bytes();
        bytes.len().hash(&mut hasher);
        let edge = bytes.len().min(64);
        bytes[..edge].hash(&mut hasher);
        bytes[bytes.len() - edge..].hash(&mut hasher);
    }
    hasher.finish()
}

#[derive(Clone, Debug)]
pub struct QueuedMessage {
    pub id: u64,
    pub text: String,
    pub images: Vec<ComposerImage>,
}

/// User message submitted for the current turn, kept so a cancellation before
/// any tool ran can put it back into the composer.
pub struct TurnSubmission {
    pub text: String,
    pub images: Vec<ComposerImage>,
    pub displayed: bool,
}

impl QueuedMessage {
    pub fn to_steer_message(&self) -> SteerMessage {
        SteerMessage {
            id: Some(self.id),
            text: self.text.clone(),
            images: self
                .images
                .iter()
                .map(|image| image.prepared.clone())
                .collect(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SlashCommand {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub usage: &'static str,
    pub description: &'static str,
    /// True when completion should append a space for a required argument.
    pub takes_arg: bool,
}

impl SlashCommand {
    pub fn names(&self) -> impl Iterator<Item = &'static str> + '_ {
        std::iter::once(self.name).chain(self.aliases.iter().copied())
    }

    pub fn matches_name(&self, name: &str) -> bool {
        self.names()
            .any(|candidate| candidate.eq_ignore_ascii_case(name))
    }
}

pub fn find_slash_command(name: &str) -> Option<&'static SlashCommand> {
    SLASH_COMMANDS
        .iter()
        .find(|command| command.matches_name(name))
}

/// Lower is better: exact canonical, prefix canonical, substring canonical,
/// then the same qualities for aliases. Used to rank palette matches.
fn slash_name_match_rank(command: &SlashCommand, needle: &str) -> Option<u8> {
    let mut best: Option<u8> = None;
    for (position, name) in command.names().enumerate() {
        let lower = name.to_lowercase();
        let quality = if lower == needle {
            0
        } else if lower.starts_with(needle) {
            1
        } else if lower.contains(needle) {
            2
        } else {
            continue;
        };
        let rank = quality + if position == 0 { 0 } else { 3 };
        best = Some(best.map_or(rank, |current| current.min(rank)));
    }
    best
}

/// Curated palette order: frequently used commands first. Aliases are hidden
/// from the list but matched (and completed to the canonical name).
pub const SLASH_COMMANDS: &[SlashCommand] = &[
    SlashCommand {
        name: "help",
        aliases: &["?"],
        usage: "/help",
        description: "show all commands and key bindings",
        takes_arg: false,
    },
    SlashCommand {
        name: "sessions",
        aliases: &["resume", "ls"],
        usage: "/sessions [id|prefix]",
        description: "switch/open session tabs, resume or manage saved sessions",
        takes_arg: false,
    },
    SlashCommand {
        name: "new",
        aliases: &[],
        usage: "/new [title]",
        description: "open a new session tab in this workspace",
        takes_arg: false,
    },
    SlashCommand {
        name: "model",
        aliases: &[],
        usage: "/model [id]",
        description: "pick or set a magpie model (also F2)",
        takes_arg: false,
    },
    SlashCommand {
        name: "effort",
        aliases: &[],
        usage: "/effort [level]",
        description: "pick or set reasoning effort (also F3)",
        takes_arg: false,
    },
    SlashCommand {
        name: "tool",
        aliases: &[],
        usage: "/tool [mode]",
        description: "pick code mode auto/bash/javascript/sql (also F4)",
        takes_arg: false,
    },
    SlashCommand {
        name: "context",
        aliases: &[],
        usage: "/context",
        description: "browse transcript items; Ctrl+D/Delete removes one",
        takes_arg: false,
    },
    SlashCommand {
        name: "clear",
        aliases: &[],
        usage: "/clear",
        description: "clear transcript and start a fresh context",
        takes_arg: false,
    },
    SlashCommand {
        name: "stats",
        aliases: &[],
        usage: "/stats [text]",
        description: "open the harness metrics overlay (/stats text prints)",
        takes_arg: false,
    },
    SlashCommand {
        name: "jobs",
        aliases: &[],
        usage: "/jobs",
        description: "manage managed jobs (suspended jobs, output tail, cancel)",
        takes_arg: false,
    },
    SlashCommand {
        name: "peers",
        aliases: &[],
        usage: "/peers",
        description: "browse peers, messages and conflict alerts",
        takes_arg: false,
    },
    SlashCommand {
        name: "swarm",
        aliases: &[],
        usage: "/swarm <task>",
        description: "start a swarm task (model decides how many workers to spawn)",
        takes_arg: true,
    },
    SlashCommand {
        name: "find",
        aliases: &["search"],
        usage: "/find <text>",
        description: "search transcript; Ctrl+F also opens the search bar",
        takes_arg: true,
    },
    SlashCommand {
        name: "window",
        aliases: &[],
        usage: "/window <size|off>",
        description: "override context window for the model meter (e.g. 200k, 1m)",
        takes_arg: true,
    },
    SlashCommand {
        name: "run",
        aliases: &[],
        usage: "/run <tool> <code>",
        description: "run a cell directly in the live notebook",
        takes_arg: true,
    },
    SlashCommand {
        name: "rename",
        aliases: &[],
        usage: "/rename <title>",
        description: "rename the current session",
        takes_arg: true,
    },
    SlashCommand {
        name: "rm",
        aliases: &["delete"],
        usage: "/rm [id|prefix]",
        description: "delete a saved session (no id opens the sessions picker)",
        takes_arg: false,
    },
    SlashCommand {
        name: "drop",
        aliases: &[],
        usage: "/drop [title]",
        description: "delete this session and start a new one",
        takes_arg: false,
    },
    SlashCommand {
        name: "restore",
        aliases: &[],
        usage: "/restore",
        description: "restore transcript.json from last_good.json",
        takes_arg: false,
    },
    SlashCommand {
        name: "refresh",
        aliases: &["reload"],
        usage: "/refresh",
        description: "refresh models, sessions, peers, jobs and context",
        takes_arg: false,
    },
    SlashCommand {
        name: "restart",
        aliases: &["restart-daemon"],
        usage: "/restart",
        description: "restart the session daemon and reattach (no manual kill)",
        takes_arg: false,
    },
    SlashCommand {
        name: "quit",
        aliases: &["exit", "q"],
        usage: "/quit",
        description: "leave the TUI",
        takes_arg: false,
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerKind {
    Model,
    Effort,
    Tool,
    Sessions,
    Context,
}

impl PickerKind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Model => "Select model",
            Self::Effort => "Select reasoning effort",
            Self::Tool => "Select code mode",
            Self::Sessions => "Sessions",
            Self::Context => "Context",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Sessions => {
                " ↑↓ select · Enter resume · Ctrl+A archive/unarchive · Ctrl+D or Delete twice to delete · Esc close"
            }
            Self::Context => {
                " ↑↓ select · Ctrl+D or Delete removes the item · /restore restores last_good.json · Esc close"
            }
            _ => {
                " ↑↓ / PgUp PgDn select · type to filter · Backspace edit · Enter apply · Esc cancel"
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct PickerItem {
    pub value: String,
    pub label: String,
    pub detail: String,
}

#[derive(Clone, Debug)]
pub struct Picker {
    pub kind: PickerKind,
    pub items: Vec<PickerItem>,
    pub filtered: Vec<usize>,
    pub selected: usize,
    pub query: String,
    pub current: Option<String>,
}

impl Picker {
    pub fn new(kind: PickerKind, items: Vec<PickerItem>, current: Option<String>) -> Self {
        let mut picker = Self {
            kind,
            items,
            filtered: Vec::new(),
            selected: 0,
            query: String::new(),
            current,
        };
        picker.refilter();
        picker.selected = picker
            .filtered
            .iter()
            .position(|&index| {
                picker.current.as_deref() == Some(picker.items[index].value.as_str())
            })
            .unwrap_or(0);
        picker
    }

    pub fn refilter(&mut self) {
        let needle = self.query.trim().to_lowercase();
        self.filtered = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                needle.is_empty()
                    || item.label.to_lowercase().contains(&needle)
                    || item.value.to_lowercase().contains(&needle)
                    || item.detail.to_lowercase().contains(&needle)
            })
            .map(|(index, _)| index)
            .collect();
        if self.filtered.is_empty() {
            self.selected = 0;
        } else {
            self.selected = self.selected.min(self.filtered.len() - 1);
            if !self.query.is_empty() {
                self.selected = 0;
            }
        }
    }

    pub fn push_char(&mut self, ch: char) {
        if self.query.chars().count() < 128 {
            self.query.push(ch);
            self.refilter();
        }
    }

    pub fn push_str(&mut self, text: &str) {
        for ch in text.chars() {
            self.push_char(ch);
        }
    }

    pub fn backspace(&mut self) {
        if self.query.pop().is_some() {
            self.refilter();
        }
    }

    pub fn move_selection(&mut self, delta: isize) {
        if self.filtered.is_empty() {
            self.selected = 0;
            return;
        }
        let max = self.filtered.len() as isize - 1;
        self.selected = (self.selected as isize + delta).clamp(0, max) as usize;
    }

    pub fn select_first(&mut self) {
        self.selected = 0;
    }

    pub fn select_last(&mut self) {
        self.selected = self.filtered.len().saturating_sub(1);
    }

    pub fn selected_item(&self) -> Option<&PickerItem> {
        self.filtered
            .get(self.selected)
            .and_then(|&index| self.items.get(index))
    }
}

/// Composer buffer, attachments and input history.
pub struct Composer {
    pub pieces: Vec<ComposerPiece>,
    pub cursor: usize,
    pub attachments: Vec<ComposerImage>,
    pub text_blocks: Vec<ComposerTextBlock>,
    pub files: Vec<ComposerFile>,
    pub next_image: u64,
    pub next_text_block: u64,
    pub next_file: u64,
    pub history: Vec<String>,
    pub history_index: Option<usize>,
    pub history_draft: String,
    pub image_picker: ImagePicker,
}

impl Default for Composer {
    fn default() -> Self {
        Self {
            pieces: Vec::new(),
            cursor: 0,
            attachments: Vec::new(),
            text_blocks: Vec::new(),
            files: Vec::new(),
            next_image: 0,
            next_text_block: 0,
            next_file: 0,
            history: Vec::new(),
            history_index: None,
            history_draft: String::new(),
            image_picker: ImagePicker::halfblocks(),
        }
    }
}

/// Scroll position, render cache and layout output; written by `render::draw`.
pub struct ViewState {
    pub scroll: usize,
    pub max_scroll: usize,
    pub auto_scroll: bool,
    pub unseen_lines: usize,
    pub last_total_lines: usize,
    pub cache: RenderCache,
    pub click_regions: Vec<ClickRegion>,
    pub composer_area: Rect,
    pub composer_hit_lines: Vec<ComposerHitLine>,
    pub screen_cells: Vec<Vec<String>>,
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            scroll: 0,
            max_scroll: 0,
            auto_scroll: true,
            unseen_lines: 0,
            last_total_lines: 0,
            cache: RenderCache::default(),
            click_regions: Vec::new(),
            composer_area: Rect::default(),
            composer_hit_lines: Vec::new(),
            screen_cells: Vec::new(),
        }
    }
}

/// Mouse selection, drag state and hover feedback.
pub const JOB_TOAST_TTL: std::time::Duration = std::time::Duration::from_secs(8);

#[derive(Clone, Debug)]
pub struct JobToast {
    pub job: crate::core::code_mode::jobs::JobView,
    pub at: Instant,
}

#[derive(Default)]
pub struct PointerState {
    pub range: Option<Selection>,
    pub drag_start: Option<(u16, u16)>,
    pub pending_click: Option<ClickAction>,
    pub hover: Option<(u16, u16)>,
}

/// Unsaved draft settings for a tab that has not created a session yet.
/// Applying them when the first message is sent keeps empty tabs off disk.
#[derive(Clone, Debug, Default)]
pub struct SessionDraft {
    pub title: Option<String>,
    pub cwd: Option<PathBuf>,
    pub tool: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub name: Option<String>,
    pub role: Option<String>,
    pub context_window_override: Option<u64>,
}

/// Per-session TUI state. `App` derefs to the active tab so existing field
/// accesses (`app.items`, `app.composer`, ...) keep working unchanged.
pub struct SessionTab {
    /// Session ownership, turn lifecycle, deferred settings, jobs and peers.
    pub controller: SessionController,
    pub info: Option<ActiveInfo>,
    pub draft: Option<SessionDraft>,
    pub items: ItemList,
    pub composer: Composer,
    pub view: ViewState,
    pub pointer: PointerState,
    pub transcript_images: Vec<(u64, Option<ImageProtocol>)>,
    pub followups: Vec<QueuedMessage>,
    pub next_queued_id: u64,
    pub peers_overlay: Option<ListOverlay>,
    pub stats_overlay: Option<ListOverlay>,
    pub help_overlay: Option<ListOverlay>,
    pub jobs_overlay: Option<ListOverlay>,
    /// Recently finished jobs shown briefly as strip toasts.
    pub jobs_toasts: Vec<JobToast>,
    pub search: Option<SearchState>,
    pub context_items: Vec<serde_json::Value>,
    pub context_error: Option<String>,
    pub notices: Vec<String>,
    pub last_notice_at: Option<Instant>,
    pub status: String,
    pub ticket: u64,
    pub context_tokens: u64,
    pub context_window: Option<u64>,
    pub output_tokens: u64,
    pub input_tokens: u64,
    pub cached_tokens: u64,
    pub token_rate: TokenRateTracker,
    pub cost_usd: Option<f64>,
    pub model_effort: Option<String>,
    pub last_peer_refresh: Instant,
    pub last_jobs_refresh: Instant,
    pub last_wake_check: Instant,
    /// Cached git branch for this tab's cwd (info footer is drawn every frame).
    pub git_branch: Option<String>,
    pub git_branch_cwd: Option<PathBuf>,
    pub git_branch_at: Instant,
    pub turn_submission: Option<TurnSubmission>,
    pub expand_all_cells: bool,
    pub expand_all_reasoning: bool,
    /// A background tab finished a turn or has unseen activity (shown in /sessions).
    pub attention: bool,
    pub slash_selected: usize,
    /// First Esc while a turn runs arms cancellation; a second Esc within 2s cancels.
    pub esc_cancel_at: Option<Instant>,
}

impl Default for SessionTab {
    fn default() -> Self {
        Self {
            controller: SessionController::new(),
            info: None,
            draft: None,
            items: ItemList::default(),
            composer: Composer::default(),
            view: ViewState::default(),
            pointer: PointerState::default(),
            transcript_images: Vec::new(),
            followups: Vec::new(),
            next_queued_id: 0,
            peers_overlay: None,
            stats_overlay: None,
            help_overlay: None,
            jobs_overlay: None,
            jobs_toasts: Vec::new(),
            search: None,
            context_items: Vec::new(),
            context_error: None,
            notices: Vec::new(),
            last_notice_at: None,
            status: "idle".to_string(),
            ticket: 0,
            context_tokens: 0,
            context_window: None,
            output_tokens: 0,
            input_tokens: 0,
            cached_tokens: 0,
            token_rate: TokenRateTracker::default(),
            cost_usd: None,
            model_effort: None,
            last_peer_refresh: Instant::now(),
            last_jobs_refresh: Instant::now(),
            last_wake_check: Instant::now(),
            git_branch: None,
            git_branch_cwd: None,
            git_branch_at: Instant::now(),
            turn_submission: None,
            expand_all_cells: false,
            expand_all_reasoning: false,
            attention: false,
            slash_selected: 0,
            esc_cancel_at: None,
        }
    }
}

impl SessionTab {
    fn insert_composer_token(&mut self, piece: ComposerPiece) {
        let at = self.composer.cursor.min(self.composer.pieces.len());
        let prev_needs_space = at > 0
            && !matches!(
                self.composer.pieces[at - 1],
                ComposerPiece::Char(ch) if ch.is_whitespace()
            );
        let next_needs_space = at < self.composer.pieces.len()
            && !matches!(
                self.composer.pieces[at],
                ComposerPiece::Char(ch) if ch.is_whitespace()
            );
        let mut inserted = Vec::new();
        if prev_needs_space {
            inserted.push(ComposerPiece::Char(' '));
        }
        inserted.push(piece);
        if next_needs_space {
            inserted.push(ComposerPiece::Char(' '));
        }
        let count = inserted.len();
        self.composer.pieces.splice(at..at, inserted);
        self.composer.cursor = at + count;
        self.slash_selected = 0;
        self.composer.history_index = None;
    }

    pub fn attach_text_block(&mut self, text: String) -> u64 {
        self.composer.next_text_block = self.composer.next_text_block.wrapping_add(1).max(1);
        let id = self.composer.next_text_block;
        self.composer
            .text_blocks
            .push(ComposerTextBlock { id, text });
        self.insert_composer_token(ComposerPiece::TextBlock(id));
        id
    }

    pub fn is_placeholder(&self) -> bool {
        self.info.is_none() && !self.controller.has_live_session() && self.items.is_empty()
    }

    /// True when this tab is an unsaved draft: it has draft settings but no
    /// session id/handle yet. Sending the first message materializes it.
    pub fn is_draft(&self) -> bool {
        self.info.is_none() && self.draft.is_some() && !self.controller.has_live_session()
    }
}

pub struct App {
    pub home: Home,
    pub config: Config,
    pub extra_dirs: Vec<PathBuf>,
    pub tx: Sender<TuiMessage>,
    /// Open session tabs (the first default tab is an empty placeholder until a
    /// session is installed). Switching tabs only changes `active_tab`.
    pub tabs: Vec<SessionTab>,
    pub active_tab: usize,
    pub update_available: Option<String>,
    pub models: Vec<ModelInfo>,
    pub model_error: Option<String>,
    pub sessions: Vec<SessionMeta>,
    pub tick: u64,
    pub should_quit: bool,
    pub cwd_for_new: PathBuf,
    pub available_tools: Vec<String>,
    pub last_models_refresh: Option<Instant>,
    pub picker: Option<Picker>,
    pub pending_delete: Option<String>,
    pub ctrl_c_at: Option<Instant>,
    /// Daemon-backed session runtime; `None` runs sessions in-process.
    pub remote: Option<RemoteHandle>,
}

impl Deref for App {
    type Target = SessionTab;

    fn deref(&self) -> &SessionTab {
        &self.tabs[self.active_tab.min(self.tabs.len().saturating_sub(1))]
    }
}

impl DerefMut for App {
    fn deref_mut(&mut self) -> &mut SessionTab {
        let index = self.active_tab.min(self.tabs.len().saturating_sub(1));
        &mut self.tabs[index]
    }
}

fn seed_history(history: &mut Vec<String>, items: &ItemList) {
    let texts: Vec<String> = items
        .iter()
        .filter_map(|item| match item {
            Item::User { text, .. } if !text.trim().is_empty() => Some(text.trim().to_string()),
            _ => None,
        })
        .collect();
    history.clear();
    for text in texts {
        if history.last().map(String::as_str) != Some(text.as_str()) {
            history.push(text);
            if history.len() > 100 {
                history.remove(0);
            }
        }
    }
}

impl crate::model::event::EventSink for SessionTab {
    fn items(&mut self) -> &mut ItemList {
        &mut self.items
    }

    fn token_rate(&mut self) -> &mut TokenRateTracker {
        &mut self.token_rate
    }

    fn expand_all_reasoning(&self) -> bool {
        self.expand_all_reasoning
    }

    fn expand_all_cells(&self) -> bool {
        self.expand_all_cells
    }

    fn reset_turn_usage(&mut self) {
        self.begin_turn_usage();
    }

    fn set_status(&mut self, status: String) {
        self.status = status;
    }

    fn set_ticket(&mut self, ticket: u64) {
        self.ticket = ticket;
    }

    fn set_usage(
        &mut self,
        usage: Usage,
        context_tokens: u64,
        context_window: Option<u64>,
        cost_usd: Option<f64>,
    ) {
        self.output_tokens = usage.output_tokens;
        self.input_tokens = usage.input_tokens;
        self.cached_tokens = usage.cached_tokens;
        self.context_tokens = context_tokens;
        self.context_window = context_window;
        self.cost_usd = cost_usd;
    }

    fn set_model_effort(&mut self, effort: Option<String>) {
        self.model_effort = effort;
    }

    fn push_notice(&mut self, message: String) {
        self.notice(message);
    }

    fn on_queued(&mut self, id: Option<u64>) {
        if let Some(id) = id {
            self.remove_followup_by_id(id);
        }
    }

    fn on_peer_conflict(&mut self, alert: String) {
        self.controller.push_peer_alert(alert);
    }

    fn on_context_edited(&mut self) {
        self.refresh_context();
    }

    fn finish_turn(&mut self, status: &str) {
        self.finish_active_turn(status);
    }
}

impl SessionTab {
    /// Output tokens for the running turn: exact provider usage for completed
    /// requests plus an estimate for the stream still in flight.
    pub fn live_output_tokens(&self) -> u64 {
        self.output_tokens
            .saturating_add(self.token_rate.live_tokens())
    }

    /// Clear per-turn usage and live throughput when a new turn begins.
    pub fn begin_turn_usage(&mut self) {
        self.output_tokens = 0;
        self.input_tokens = 0;
        self.cached_tokens = 0;
        self.cost_usd = None;
        self.token_rate.reset();
    }

    pub fn composer_text(&self) -> String {
        let mut text = String::new();
        for piece in &self.composer.pieces {
            match piece {
                ComposerPiece::Char(ch) => text.push(*ch),
                ComposerPiece::Image(_) => {}
                ComposerPiece::TextBlock(id) => {
                    if let Some(block) = self
                        .composer
                        .text_blocks
                        .iter()
                        .find(|block| block.id == *id)
                    {
                        text.push_str(&block.text);
                    }
                }
                ComposerPiece::File(id) => {
                    if let Some(file) = self.composer.files.iter().find(|file| file.id == *id) {
                        text.push_str(&file.path.display().to_string());
                    }
                }
            }
        }
        text
    }

    pub fn set_composer_draft(&mut self, text: &str, images: Vec<ComposerImage>) {
        self.composer.pieces.clear();
        self.composer.text_blocks.clear();
        self.composer.files.clear();
        if should_block_pasted_text(text) {
            self.attach_text_block(text.to_string());
        } else {
            self.composer.pieces = text.chars().map(ComposerPiece::Char).collect();
        }
        self.composer.attachments = images;
        for image in &self.composer.attachments {
            self.composer.next_image = self.composer.next_image.max(image.id);
            if self.composer.pieces.last().is_some_and(
                |piece| !matches!(piece, ComposerPiece::Char(ch) if ch.is_whitespace()),
            ) {
                self.composer.pieces.push(ComposerPiece::Char(' '));
            }
            self.composer.pieces.push(ComposerPiece::Image(image.id));
        }
        self.composer.cursor = self.composer.pieces.len();
        self.slash_selected = 0;
    }

    /// Put a cancelled-before-tools user message back into the composer.
    /// Existing drafts are preserved; the restored message goes first.
    pub fn restore_turn_submission(&mut self, submission: TurnSubmission) {
        let existing = self.composer_text();
        let had_attachments = !self.composer.attachments.is_empty();
        if existing.trim().is_empty() && !had_attachments {
            self.set_composer_draft(&submission.text, submission.images);
            return;
        }
        let mut images = submission.images;
        images.extend(std::mem::take(&mut self.composer.attachments));
        let text = if existing.trim().is_empty() {
            submission.text
        } else {
            format!("{}\n{existing}", submission.text.trim_end())
        };
        self.set_composer_draft(&text, images);
    }

    pub fn notice(&mut self, text: impl Into<String>) {
        self.notices.push(text.into());
        if self.notices.len() > 50 {
            self.notices.remove(0);
        }
        self.last_notice_at = Some(Instant::now());
    }

    pub fn active_notice(&self) -> Option<&str> {
        self.last_notice_at
            .filter(|at| at.elapsed() < std::time::Duration::from_secs(4))
            .and_then(|_| self.notices.last())
            .map(String::as_str)
    }

    pub fn finish_active_turn(&mut self, status: &str) {
        let fallback_ms = self
            .controller
            .turn_started()
            .map(|started| started.elapsed().as_millis() as u64)
            .unwrap_or(0);
        self.finish_active_turn_with_fallback(status, fallback_ms);
    }

    pub fn finish_active_turn_with_fallback(&mut self, status: &str, fallback_ms: u64) {
        self.esc_cancel_at = None;
        let active = self
            .items
            .iter()
            .rposition(|item| matches!(item, Item::Turn(turn) if turn.running));
        if let Some(index) = active
            && let Some(Item::Turn(turn)) = self.items.get_mut(index)
        {
            // A steered turn starts a fresh live block with its own start time.
            let duration_ms = if turn.started_at_ms > 0 {
                (crate::peering::now_ms() as u64).saturating_sub(turn.started_at_ms as u64)
            } else {
                fallback_ms
            };
            turn.finish(status, duration_ms);
        }
    }

    pub fn remove_followup_by_id(&mut self, id: u64) -> Option<QueuedMessage> {
        let index = self.followups.iter().position(|queued| queued.id == id)?;
        Some(self.followups.remove(index))
    }

    pub fn refresh_context(&mut self) {
        let Some(info) = &self.info else {
            self.context_items.clear();
            return;
        };
        let result = if self.controller.is_remote() {
            self.controller
                .remote_context_items(&info.session_id)
                .map(|context| context.items)
        } else {
            self.controller.refresh_context_items(&info.dir)
        };
        match result {
            Ok(items) => {
                self.context_items = items;
                self.context_error = None;
            }
            Err(error) => {
                if error == "transcript.json has not been written yet" {
                    self.context_items.clear();
                }
                self.context_error = Some(error);
            }
        }
    }

    /// Build the `/jobs` overlay rows. Remote sessions fetch jobs and output
    /// tails through RPC; local sessions still read the session directory.
    fn jobs_overlay_items(&self) -> Result<Vec<OverlayItem>, String> {
        let Some(info) = self.info.as_ref() else {
            return Ok(Vec::new());
        };
        if !self.controller.is_remote() {
            return Ok(crate::tui::jobs::job_overlay_items(&info.dir));
        }
        let jobs = self.controller.remote_job_views(&info.session_id)?;
        let mut entries = Vec::new();
        let mut push = |job: &crate::core::code_mode::jobs::JobView,
                        section: crate::app::jobs::JobSection| {
            let tail = self
                .controller
                .remote_job_tail(&info.session_id, job.id, crate::tui::jobs::TAIL_LINES)
                .ok()
                .map(|(text, truncated)| crate::app::jobs::JobTail { text, truncated });
            entries.push(crate::app::jobs::JobOverlayEntry {
                section,
                job: job.clone(),
                tail,
            });
        };
        use crate::app::jobs::JobSection;
        for job in jobs.iter().filter(|job| job.state == "running") {
            push(job, JobSection::Running);
        }
        for job in jobs.iter().rev().filter(|job| job.state != "running") {
            push(job, JobSection::Finished);
        }
        Ok(crate::tui::jobs::overlay_items_from_entries(&entries))
    }

    pub fn open_jobs_overlay(&mut self) -> Result<(), String> {
        if self.info.is_none() {
            return Err("No active session".to_string());
        }
        let items = self.jobs_overlay_items()?;
        if items.is_empty() {
            return Err("No managed jobs in this session".to_string());
        }
        self.jobs_overlay = Some(ListOverlay::new(OverlayKind::Jobs, items));
        self.last_jobs_refresh = Instant::now();
        Ok(())
    }

    /// Rebuild the open `/jobs` overlay from the session snapshot, keeping
    /// filter and selection.
    pub fn refresh_jobs_overlay(&mut self) -> bool {
        if self.info.is_none() {
            return false;
        }
        let Some(existing) = self.jobs_overlay.take() else {
            return false;
        };
        let query = existing.query.clone();
        let selected_label = existing.selected_item().map(|item| item.label.clone());
        let Ok(items) = self.jobs_overlay_items() else {
            self.jobs_overlay = Some(existing);
            return false;
        };
        let mut overlay = ListOverlay::new(OverlayKind::Jobs, items);
        overlay.query = query;
        overlay.refilter();
        if let Some(label) = selected_label
            && let Some(position) = overlay
                .filtered
                .iter()
                .position(|&index| overlay.items[index].label == label)
        {
            overlay.selected = position;
        }
        self.jobs_overlay = Some(overlay);
        true
    }

    /// Open the `/jobs` overlay and optionally preselect one job id.
    pub fn open_jobs_overlay_select(&mut self, id: Option<u64>) -> Result<(), String> {
        self.open_jobs_overlay()?;
        if let Some(id) = id {
            self.select_job_in_overlay(id);
        }
        Ok(())
    }

    pub fn select_job_in_overlay(&mut self, id: u64) {
        let prefix = format!("j{id:04}");
        if let Some(overlay) = self.jobs_overlay.as_mut()
            && let Some(position) = overlay
                .filtered
                .iter()
                .position(|&index| overlay.items[index].label.starts_with(&prefix))
        {
            overlay.selected = position;
            overlay.detail_scroll = 0;
        }
    }

    /// Refresh the fixed jobs strip state from `$SESSION/jobs/`.
    /// Returns true when the rendered strip changed (caller marks dirty).
    pub fn refresh_jobs_panel(&mut self) -> bool {
        let dir = self.info.as_ref().map(|info| info.dir.clone());
        let now_ms = crate::peering::now_ms();
        let now = Instant::now();
        let mut changed = false;
        let before_toasts = self.jobs_toasts.len();
        self.jobs_toasts
            .retain(|toast| now.duration_since(toast.at) < JOB_TOAST_TTL);
        if self.jobs_toasts.len() != before_toasts {
            changed = true;
        }
        let refresh = if self.controller.is_remote() {
            let session_id = self.info.as_ref().map(|info| info.session_id.clone());
            match session_id {
                Some(session_id) => match self.controller.remote_jobs(&session_id) {
                    Ok(jobs) => self.controller.refresh_jobs_panel_remote(jobs, now_ms),
                    Err(_) => crate::app::controller::JobPanelRefresh::default(),
                },
                None => crate::app::controller::JobPanelRefresh::default(),
            }
        } else {
            self.controller.refresh_jobs_panel(dir.as_deref(), now_ms)
        };
        if refresh.changed {
            changed = true;
        }
        if !refresh.newly_finished.is_empty() {
            changed = true;
            let mut notices = Vec::new();
            for job in refresh.newly_finished {
                if !self.jobs_toasts.iter().any(|toast| toast.job.id == job.id) {
                    self.jobs_toasts.push(JobToast {
                        job: job.clone(),
                        at: now,
                    });
                }
                notices.push(format!(
                    "job j{:04} {} · {}",
                    job.id,
                    if job.state == "exited" {
                        "finished"
                    } else {
                        "stopped"
                    },
                    crate::tui::jobs::job_status_text(&job)
                ));
            }
            if self.jobs_toasts.len() > 4 {
                let drop_count = self.jobs_toasts.len() - 4;
                self.jobs_toasts.drain(..drop_count);
            }
            if !self.controller.is_running() {
                let notice = match notices.len() {
                    0 => String::new(),
                    1 => notices.remove(0),
                    n => format!("{} · {n} jobs finished", notices.remove(0)),
                };
                if !notice.is_empty() {
                    self.notice(notice);
                }
            }
            self.attention = true;
        }
        changed
    }

    /// Cancel the running job selected in the `/jobs` overlay.
    pub fn cancel_selected_job(&mut self) -> bool {
        let Some(item) = self
            .jobs_overlay
            .as_ref()
            .and_then(ListOverlay::selected_item)
            .cloned()
        else {
            return false;
        };
        if !item.badge.starts_with('●') {
            self.notice("Selected job is not running");
            return false;
        }
        let id = item
            .label
            .strip_prefix('j')
            .and_then(|rest| rest.get(..4))
            .and_then(|digits| digits.parse::<u64>().ok());
        let Some(id) = id else {
            return false;
        };
        if !self.controller.cancel_job(id) {
            self.notice("Job control unavailable");
            return false;
        }
        self.notice(format!("cancel requested for job j{id:04}"));
        self.refresh_jobs_overlay();
        true
    }

    pub fn apply_event(&mut self, event: AgentEvent) {
        crate::model::event::apply_event(self, event);
    }

    /// Newest unread peer message that has not yet auto-woken this session.
    /// Each message wakes at most once; failed/cancelled turns keep it unread
    /// for manual handling but do not loop forever.
    pub fn next_peer_wake_with(&mut self, max_turns: u32) -> Option<Message> {
        if self.controller.is_remote() {
            return self.controller.next_peer_wake_remote(max_turns);
        }
        let dir = self.info.as_ref()?.dir.clone();
        self.controller.next_peer_wake(max_turns, &dir)
    }

    pub fn refresh_peers_with(&mut self, home: &Home) -> bool {
        let Some(info) = &self.info else {
            self.controller.clear_peer_state();
            return false;
        };
        let cwd = info.cwd.clone();
        let session_id = info.session_id.clone();
        let (new_messages, changed) = if self.controller.is_remote() {
            match self.controller.remote_peers(&session_id) {
                Ok(HostResponse::Peers {
                    members,
                    messages,
                    alerts,
                    read_ids,
                    ..
                }) => self
                    .controller
                    .refresh_peers_remote(members, messages, alerts, read_ids),
                _ => (Vec::new(), false),
            }
        } else {
            self.controller.refresh_peers(home, &cwd, &session_id)
        };
        let has_new_messages = !new_messages.is_empty();
        for message in new_messages {
            crate::model::event::push_peer_message(
                self,
                peer_message_label(&message),
                message.text,
            );
            self.view.auto_scroll = true;
        }
        self.last_peer_refresh = Instant::now();
        if has_new_messages {
            self.attention = true;
        }
        changed
    }
}

impl App {
    pub fn new(
        home: Home,
        config: Config,
        extra_dirs: Vec<PathBuf>,
        tx: Sender<TuiMessage>,
        cwd: PathBuf,
    ) -> Self {
        Self {
            home,
            config,
            extra_dirs,
            tx,
            tabs: vec![SessionTab::default()],
            active_tab: 0,
            update_available: None,
            models: Vec::new(),
            model_error: None,
            sessions: Vec::new(),
            tick: 0,
            should_quit: false,
            cwd_for_new: cwd,
            available_tools: Vec::new(),
            last_models_refresh: None,
            picker: None,
            pending_delete: None,
            ctrl_c_at: None,
            remote: None,
        }
    }

    pub fn clear_composer(&mut self) {
        self.composer.pieces.clear();
        self.composer.cursor = 0;
        self.composer.attachments.clear();
        self.composer.text_blocks.clear();
        self.composer.files.clear();
        self.slash_selected = 0;
        self.composer.history_index = None;
    }

    pub fn attach_image(&mut self, name: String, data: &[u8]) -> Result<(), String> {
        if self.composer.attachments.len() >= images::MAX_IMAGES {
            return Err(format!("at most {} images per message", images::MAX_IMAGES));
        }
        let prepared = images::prepare(data, images::MAX_OUTPUT_BYTES)?;
        self.composer.next_image = self.composer.next_image.wrapping_add(1).max(1);
        let id = self.composer.next_image;
        self.composer
            .attachments
            .push(ComposerImage { id, name, prepared });
        self.insert_composer_token(ComposerPiece::Image(id));
        Ok(())
    }

    /// Attach a pasted non-image file path as an atomic [FileN] token.
    pub fn attach_file(&mut self, path: PathBuf) -> u64 {
        self.composer.next_file = self.composer.next_file.wrapping_add(1).max(1);
        let id = self.composer.next_file;
        self.composer.files.push(ComposerFile { id, path });
        self.insert_composer_token(ComposerPiece::File(id));
        id
    }

    /// Insert a large pasted text as one atomic block token; returns true when
    /// the text became a block.
    pub fn insert_pasted_text(&mut self, text: &str) -> bool {
        if should_block_pasted_text(text) {
            self.attach_text_block(text.to_string());
            true
        } else {
            self.insert_str(text);
            false
        }
    }

    pub fn take_composer_images(&mut self) -> Vec<ComposerImage> {
        let ids: Vec<u64> = self
            .composer
            .pieces
            .iter()
            .filter_map(|piece| match piece {
                ComposerPiece::Image(id) => Some(*id),
                _ => None,
            })
            .collect();
        let attachments = std::mem::take(&mut self.composer.attachments);
        let mut by_id: std::collections::HashMap<u64, ComposerImage> = attachments
            .into_iter()
            .map(|image| (image.id, image))
            .collect();
        ids.into_iter().filter_map(|id| by_id.remove(&id)).collect()
    }

    pub fn image_protocol_for(
        &mut self,
        key: u64,
        summary: &ImageSummary,
    ) -> Option<&mut ImageProtocol> {
        if !self
            .transcript_images
            .iter()
            .any(|(cached, _)| *cached == key)
        {
            let protocol =
                summary.data_url.as_deref().and_then(|url| {
                    match images::parse_image_url(url).ok()? {
                        images::ImageUrl::Data { payload, .. } => {
                            let bytes = base64::engine::general_purpose::STANDARD
                                .decode(payload)
                                .ok()?;
                            let image = image::load_from_memory(&bytes).ok()?;
                            Some(self.composer.image_picker.new_resize_protocol(image))
                        }
                        images::ImageUrl::Remote(_) => None,
                    }
                });
            if self.transcript_images.len() >= 64 {
                self.transcript_images.remove(0);
            }
            self.transcript_images.push((key, protocol));
        }
        self.transcript_images
            .iter_mut()
            .find(|(cached, _)| *cached == key)
            .and_then(|(_, protocol)| protocol.as_mut())
    }

    pub fn composer_cursor_from_point(&mut self, column: u16, row: u16) -> bool {
        let area = self.view.composer_area;
        if column < area.x
            || column >= area.x + area.width
            || row < area.y
            || row >= area.y + area.height
        {
            return false;
        }
        let Some(line) = self
            .view
            .composer_hit_lines
            .iter()
            .min_by_key(|line| line.y.abs_diff(row))
        else {
            self.composer.cursor = self.composer.pieces.len();
            return true;
        };
        if let Some((_, cursor)) = line
            .boundaries
            .iter()
            .min_by_key(|(x, _)| (x.abs_diff(column), std::cmp::Reverse(*x)))
        {
            self.composer.cursor = (*cursor).min(self.composer.pieces.len());
        }
        self.slash_selected = 0;
        true
    }

    fn remove_composer_piece(&mut self, piece: ComposerPiece) {
        match piece {
            ComposerPiece::Image(id) => self.composer.attachments.retain(|image| image.id != id),
            ComposerPiece::TextBlock(id) => {
                self.composer.text_blocks.retain(|block| block.id != id)
            }
            ComposerPiece::File(id) => self.composer.files.retain(|file| file.id != id),
            ComposerPiece::Char(_) => {}
        }
    }

    pub fn insert_char(&mut self, ch: char) {
        let at = self.composer.cursor.min(self.composer.pieces.len());
        self.composer.pieces.insert(at, ComposerPiece::Char(ch));
        self.composer.cursor = at + 1;
        self.slash_selected = 0;
        self.composer.history_index = None;
    }

    pub fn insert_str(&mut self, text: &str) {
        let at = self.composer.cursor.min(self.composer.pieces.len());
        let pieces: Vec<ComposerPiece> = text.chars().map(ComposerPiece::Char).collect();
        let count = pieces.len();
        self.composer.pieces.splice(at..at, pieces);
        self.composer.cursor = at + count;
        self.slash_selected = 0;
        self.composer.history_index = None;
    }

    pub fn backspace(&mut self) {
        if self.composer.cursor > 0 && !self.composer.pieces.is_empty() {
            self.composer.cursor -= 1;
            let cursor = self.composer.cursor;
            let piece = self.composer.pieces.remove(cursor);
            self.remove_composer_piece(piece);
            self.slash_selected = 0;
            self.composer.history_index = None;
        }
    }

    pub fn delete(&mut self) {
        if self.composer.cursor < self.composer.pieces.len() {
            let cursor = self.composer.cursor;
            let piece = self.composer.pieces.remove(cursor);
            self.remove_composer_piece(piece);
            self.slash_selected = 0;
            self.composer.history_index = None;
        }
    }

    pub fn record_history(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        if self.composer.history.last().map(String::as_str) != Some(text) {
            self.composer.history.push(text.to_string());
            if self.composer.history.len() > 100 {
                self.composer.history.remove(0);
            }
        }
        self.composer.history_index = None;
        self.composer.history_draft.clear();
    }

    pub fn set_composer_text(&mut self, text: &str) {
        let tokens: Vec<ComposerPiece> = self
            .composer
            .pieces
            .iter()
            .filter(|piece| {
                matches!(
                    piece,
                    ComposerPiece::Image(_) | ComposerPiece::TextBlock(_) | ComposerPiece::File(_)
                )
            })
            .cloned()
            .collect();
        self.composer.pieces = text.chars().map(ComposerPiece::Char).collect();
        self.composer.pieces.extend(tokens);
        self.composer.cursor = self.composer.pieces.len();
        self.slash_selected = 0;
    }

    pub fn history_prev(&mut self) {
        if self.composer.history.is_empty() {
            return;
        }
        if self.composer.history_index.is_none() {
            self.composer.history_draft = self.composer_text();
            self.composer.history_index = Some(self.composer.history.len());
        }
        let index = self.composer.history_index.unwrap_or(0).saturating_sub(1);
        if let Some(text) = self.composer.history.get(index).cloned() {
            self.composer.history_index = Some(index);
            self.set_composer_text(&text);
        }
    }

    pub fn history_next(&mut self) {
        let Some(index) = self.composer.history_index else {
            return;
        };
        if index + 1 < self.composer.history.len() {
            let next = index + 1;
            if let Some(text) = self.composer.history.get(next).cloned() {
                self.composer.history_index = Some(next);
                self.set_composer_text(&text);
            }
        } else {
            let draft = self.composer.history_draft.clone();
            self.composer.history_index = None;
            self.set_composer_text(&draft);
        }
    }

    pub fn delete_word_back(&mut self) {
        while self.composer.cursor > 0
            && matches!(
                self.composer.pieces[self.composer.cursor - 1],
                ComposerPiece::Char(ch) if ch.is_whitespace()
            )
        {
            self.composer.cursor -= 1;
            let cursor = self.composer.cursor;
            self.composer.pieces.remove(cursor);
        }
        while self.composer.cursor > 0 {
            match self.composer.pieces[self.composer.cursor - 1] {
                ComposerPiece::Char(ch) if !ch.is_whitespace() => {
                    self.composer.cursor -= 1;
                    let cursor = self.composer.cursor;
                    self.composer.pieces.remove(cursor);
                }
                ComposerPiece::Image(_) | ComposerPiece::TextBlock(_) | ComposerPiece::File(_) => {
                    self.composer.cursor -= 1;
                    let cursor = self.composer.cursor;
                    let piece = self.composer.pieces.remove(cursor);
                    self.remove_composer_piece(piece);
                    break;
                }
                ComposerPiece::Char(_) => break,
            }
        }
        self.slash_selected = 0;
        self.composer.history_index = None;
    }

    pub fn scroll_up(&mut self, lines: usize) {
        if self.view.max_scroll == 0 {
            return;
        }
        self.view.scroll = self.view.scroll.saturating_sub(lines);
        self.view.auto_scroll = false;
    }

    pub fn scroll_down(&mut self, lines: usize) {
        if self.view.auto_scroll {
            return;
        }
        self.view.scroll = (self.view.scroll.saturating_add(lines)).min(self.view.max_scroll);
        if self.view.scroll >= self.view.max_scroll {
            self.view.auto_scroll = true;
            self.view.unseen_lines = 0;
        }
    }

    pub fn follow_bottom(&mut self) {
        self.view.auto_scroll = true;
        self.view.unseen_lines = 0;
    }

    pub fn search_open(&mut self, query: &str) {
        self.search = Some(SearchState {
            query: query.to_string(),
            matches: Vec::new(),
            selected: 0,
            pending_scroll: true,
        });
    }

    pub fn search_push(&mut self, ch: char) {
        if let Some(search) = self.search.as_mut() {
            if search.query.chars().count() < 128 {
                search.query.push(ch);
                search.selected = 0;
                search.pending_scroll = true;
            }
        }
    }

    pub fn search_backspace(&mut self) {
        if let Some(search) = self.search.as_mut() {
            if search.query.pop().is_some() {
                search.selected = 0;
                search.pending_scroll = true;
            }
        }
    }

    pub fn search_step(&mut self, delta: isize) {
        if let Some(search) = self.search.as_mut() {
            if search.matches.is_empty() {
                return;
            }
            let len = search.matches.len() as isize;
            search.selected = ((search.selected as isize + delta).rem_euclid(len)) as usize;
            search.pending_scroll = true;
        }
    }

    pub fn move_left(&mut self) {
        self.composer.cursor = self.composer.cursor.saturating_sub(1);
    }

    pub fn move_right(&mut self) {
        if self.composer.cursor < self.composer.pieces.len() {
            self.composer.cursor += 1;
        }
    }

    pub fn tab_index_by_session(&self, id: &str) -> Option<usize> {
        self.tabs
            .iter()
            .position(|tab| tab.info.as_ref().is_some_and(|info| info.session_id == id))
    }

    /// Switch the visible tab. Running turns in other tabs keep running; the
    /// target tab's unseen-activity marker is cleared.
    pub fn switch_tab(&mut self, index: usize) -> bool {
        let Some(tab) = self.tabs.get(index) else {
            return false;
        };
        if tab.info.is_none() && tab.draft.is_none() {
            return false;
        }
        self.active_tab = index;
        self.tabs[index].attention = false;
        self.tabs[index].esc_cancel_at = None;
        self.picker = None;
        self.pending_delete = None;
        true
    }

    pub fn remove_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        let mut tab = self.tabs.remove(index);
        tab.controller.cancel_turn();
        let _ = tab.controller.take_turn();
        if let (Some(remote), Some(info)) = (self.remote.as_ref(), tab.info.as_ref()) {
            remote.detach(&info.session_id);
        }
        drop(tab);
        if self.tabs.is_empty() {
            self.tabs.push(SessionTab::default());
            self.active_tab = 0;
        } else if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        } else if index < self.active_tab {
            self.active_tab -= 1;
        }
    }

    /// True when sessions are driven through the local daemon.
    pub fn is_remote(&self) -> bool {
        self.remote.is_some()
    }

    fn remote_transport(&self) -> Option<Arc<dyn HostTransport>> {
        self.remote.as_ref().map(RemoteHandle::transport)
    }

    /// Send a blocking host request on the shared daemon connection.
    pub fn remote_request(&self, request: HostRequest) -> Result<HostResponse, String> {
        let Some(remote) = self.remote.as_ref() else {
            return Err("not connected to the session daemon".to_string());
        };
        remote.request(request)
    }

    /// Ask the event thread to subscribe to a session.
    pub fn subscribe_remote(&self, session_id: &str) {
        if let Some(remote) = self.remote.as_ref() {
            remote.attach(session_id, None, true);
        }
    }

    /// Install a daemon-hosted session snapshot into a tab (same layout rules
    /// as a local handle install).
    pub fn install_remote_session(
        &mut self,
        index: usize,
        snapshot: &SessionSnapshot,
        reload_history: bool,
    ) -> Result<(), String> {
        let Some(transport) = self.remote_transport() else {
            return Err("not connected to the session daemon".to_string());
        };
        let home = self.home.clone();
        let meta = SessionMeta {
            id: snapshot.session_id.clone(),
            title: snapshot.title.clone(),
            cwd: snapshot.cwd.clone(),
            name: snapshot.name.clone(),
            role: snapshot.role.clone(),
            created_at_ms: 0,
            updated_at_ms: 0,
            tool: snapshot.tool.clone(),
            model: snapshot.model.clone(),
            reasoning_effort: snapshot.effort.clone(),
            context_window_override: snapshot.context_window_override,
            turns: 0,
            calls: 0,
            archived: snapshot.archived,
            title_auto: false,
            running: false,
        };
        let session_dir = home.session_dir(&meta.id);
        let history = if reload_history {
            snapshot
                .history
                .as_ref()
                .map(crate::model::history::history_from_snapshot)
        } else {
            None
        };
        let available_tools = snapshot.tools.clone();
        let previous_dir = self.tabs[index].info.as_ref().map(|info| info.dir.clone());
        self.tabs[index]
            .controller
            .install_remote(snapshot, &home, transport, reload_history);
        self.tabs[index].draft = None;
        if reload_history || previous_dir.as_ref() != Some(&session_dir) {
            self.tabs[index].controller.reset_jobs();
        }
        {
            let tab = &mut self.tabs[index];
            tab.info = Some(ActiveInfo {
                session_id: meta.id.clone(),
                title: meta.title.clone(),
                name: snapshot.name.clone(),
                role: snapshot.role.clone(),
                cwd: PathBuf::from(&meta.cwd),
                tool: meta.tool.clone(),
                model: meta.model.clone(),
                effort: meta.reasoning_effort.clone(),
                context_window_override: meta.context_window_override,
                dir: session_dir.clone(),
            });
            if reload_history || previous_dir.as_ref() != Some(&session_dir) {
                tab.jobs_toasts.clear();
                tab.jobs_overlay = None;
            }
            if reload_history {
                if let Some(items) = history {
                    tab.items.replace(items);
                    seed_history(&mut tab.composer.history, &tab.items);
                }
                tab.composer.history_index = None;
                tab.composer.history_draft.clear();
                tab.view.scroll = 0;
                tab.view.auto_scroll = true;
                tab.view.unseen_lines = 0;
                tab.view.last_total_lines = 0;
                tab.view.cache = RenderCache::default();
                tab.peers_overlay = None;
                tab.stats_overlay = None;
                tab.help_overlay = None;
                tab.jobs_overlay = None;
                tab.search = None;
                tab.pointer.range = None;
                tab.context_tokens = 0;
                tab.context_window = None;
                tab.output_tokens = 0;
                tab.input_tokens = 0;
                tab.cached_tokens = 0;
                tab.token_rate.reset();
                tab.cost_usd = None;
            }
        }
        if index == self.active_tab {
            self.cwd_for_new = PathBuf::from(&meta.cwd);
        }
        self.available_tools = available_tools;
        self.tabs[index].refresh_context();
        self.tabs[index].refresh_jobs_panel();
        self.tabs[index].last_jobs_refresh = Instant::now();
        if reload_history {
            self.restore_usage_into(index);
        }
        self.tabs[index].refresh_peers_with(&home);
        if index == self.active_tab {
            self.tabs[index].attention = false;
        }
        self.refresh_sessions();
        Ok(())
    }

    /// Open a daemon session snapshot in a tab, reusing the placeholder or an
    /// existing tab for the same id.
    pub fn open_remote_session_tab(
        &mut self,
        snapshot: &SessionSnapshot,
        reload_history: bool,
    ) -> Result<(), String> {
        let id = snapshot.session_id.clone();
        if let Some(index) = self.tab_index_by_session(&id) {
            self.switch_tab(index);
            return Ok(());
        }
        let reuse_placeholder =
            self.tabs[self.active_tab.min(self.tabs.len() - 1)].is_placeholder();
        let index = if reuse_placeholder {
            0
        } else {
            self.tabs.push(SessionTab::default());
            self.tabs.len() - 1
        };
        self.install_remote_session(index, snapshot, reload_history)?;
        self.tabs[index].attention = false;
        self.active_tab = index;
        self.picker = None;
        self.pending_delete = None;
        Ok(())
    }

    /// Refresh one tab's metadata from a daemon snapshot (for example after
    /// another client changed settings or after a reconnect).
    pub fn refresh_tab_from_snapshot(&mut self, index: usize, snapshot: &SessionSnapshot) {
        let session_id = snapshot.session_id.clone();
        if self.tabs[index].controller.session_id() != Some(session_id.as_str()) {
            return;
        }
        let was_running = self.tabs[index].controller.is_running();
        self.tabs[index].controller.apply_remote_snapshot(snapshot);
        if let Some(info) = self.tabs[index].info.as_mut() {
            info.title = snapshot.title.clone();
            info.name = snapshot.name.clone();
            info.role = snapshot.role.clone();
            info.tool = snapshot.tool.clone();
            info.model = snapshot.model.clone();
            info.effort = snapshot.effort.clone();
            info.context_window_override = snapshot.context_window_override;
        }
        self.tabs[index].refresh_jobs_panel();
        self.tabs[index].refresh_peers_with(&self.home.clone());
        if snapshot.running {
            self.tabs[index].controller.note_remote_turn_started();
            if !was_running {
                self.tabs[index].status = "thinking".to_string();
            }
        } else if was_running {
            self.tabs[index].controller.note_remote_turn_finished();
            self.tabs[index].finish_active_turn("completed");
            self.tabs[index].status = "idle".to_string();
        }
    }

    /// Open a session handle in a tab: switch to an existing tab with the same
    /// session id, reuse the empty placeholder tab, or push a new tab.
    pub fn open_session_tab(&mut self, handle: Handle, reload_history: bool) -> Result<(), String> {
        let id = handle.session.meta.id.clone();
        if let Some(index) = self.tab_index_by_session(&id) {
            drop(handle);
            self.switch_tab(index);
            return Ok(());
        }
        let reuse_placeholder = self.tabs.len() == 1 && self.tabs[0].is_placeholder();
        let index = if reuse_placeholder {
            0
        } else {
            self.tabs.push(SessionTab::default());
            self.tabs.len() - 1
        };
        self.install_session_into(index, handle, reload_history)?;
        self.tabs[index].attention = false;
        self.active_tab = index;
        self.picker = None;
        self.pending_delete = None;
        Ok(())
    }

    /// Switch to an open tab for `value`, or open the saved session in a new tab.
    pub fn open_session_by_id(&mut self, value: &str) -> Result<String, String> {
        if let Some(index) = self.tab_index_by_session(value) {
            let title = self.tabs[index]
                .info
                .as_ref()
                .map(|info| info.title.clone())
                .unwrap_or_default();
            self.switch_tab(index);
            return Ok(format!(
                "switched to {title} ({})",
                value.chars().take(8).collect::<String>()
            ));
        }
        if self.remote.is_some() {
            let response = self
                .remote_request(HostRequest::OpenSession {
                    session_id: value.to_string(),
                })
                .map_err(|error| format!("cannot open session: {error}"))?;
            let HostResponse::Snapshot { snapshot } = response else {
                return Err(format!("unexpected open response: {response:?}"));
            };
            let snapshot = if snapshot.archived {
                match self.remote_request(HostRequest::ArchiveSession {
                    session_id: snapshot.session_id.clone(),
                    archived: false,
                }) {
                    Ok(HostResponse::Snapshot { snapshot }) => snapshot,
                    Ok(_) | Err(_) => snapshot,
                }
            } else {
                snapshot
            };
            let title = snapshot.title.clone();
            self.open_remote_session_tab(&snapshot, true)?;
            self.subscribe_remote(&snapshot.session_id);
            return Ok(format!(
                "resumed {title} ({})",
                value.chars().take(8).collect::<String>()
            ));
        }
        let mut session = session::open(&self.home, value)
            .map_err(|error| format!("cannot open session: {error}"))?;
        if session.meta.archived {
            session::archive_current(&mut session, false)
                .map_err(|error| format!("unarchive failed: {error}"))?;
        }
        let title = session.meta.title.clone();
        let handle = session::build_handle(&self.home, &self.extra_dirs, session)?;
        self.open_session_tab(handle, true)?;
        Ok(format!(
            "resumed {title} ({})",
            value.chars().take(8).collect::<String>()
        ))
    }

    /// Open a fresh unsaved draft tab. Nothing is written to disk until the
    /// first message is sent and the draft is materialized.
    pub fn open_draft_tab(&mut self, draft: SessionDraft) -> usize {
        if self.tabs.len() == 1 && self.tabs[0].is_placeholder() && self.tabs[0].draft.is_none() {
            self.tabs[0].draft = Some(draft);
            self.tabs[0].status = "idle".to_string();
            self.active_tab = 0;
            self.picker = None;
            self.pending_delete = None;
            return 0;
        }
        let mut tab = SessionTab::default();
        tab.draft = Some(draft);
        self.tabs.push(tab);
        let index = self.tabs.len() - 1;
        self.active_tab = index;
        self.picker = None;
        self.pending_delete = None;
        index
    }

    /// Populate available tool IDs for draft tabs (the runtime handle normally
    /// provides them once a session is installed).
    pub fn load_available_tools(&mut self) {
        if !self.available_tools.is_empty() {
            return;
        }
        let modes = crate::host::available_modes(&self.extra_dirs);
        let mut names: Vec<String> = modes.manifests.keys().cloned().collect();
        names.sort();
        self.available_tools = names;
    }

    /// Materialize a draft tab into a real session on first message: reuse an
    /// empty session for the workspace or create one, applying draft settings.
    pub fn materialize_draft(&mut self, index: usize) -> Result<(), String> {
        let Some(draft) = self.tabs.get(index).and_then(|tab| tab.draft.clone()) else {
            return Ok(());
        };
        if self.tabs[index].controller.has_handle() {
            return Ok(());
        }
        let cwd = draft
            .cwd
            .clone()
            .or_else(|| self.tabs[index].info.as_ref().map(|info| info.cwd.clone()))
            .unwrap_or_else(|| self.cwd_for_new.clone());
        let tool = draft.tool.clone().or_else(|| self.config.tool.clone());
        let model = draft.model.clone();
        let effort = draft.effort.clone();
        let title = draft.title.clone();
        let name = draft.name.clone();
        let role = draft.role.clone();
        let context_window = draft.context_window_override;
        if self.remote.is_some() {
            let response = self
                .remote_request(HostRequest::OpenOrCreateSession {
                    cwd: cwd.to_string_lossy().into_owned(),
                    title,
                    tool,
                    model,
                    effort,
                    name,
                    role,
                })
                .map_err(|error| format!("cannot create session: {error}"))?;
            let HostResponse::Snapshot { mut snapshot } = response else {
                return Err(format!("unexpected open response: {response:?}"));
            };
            self.install_remote_session(index, &snapshot, false)?;
            if let Some(window) = context_window {
                let id = snapshot.session_id.clone();
                if let Ok(HostResponse::Snapshot { snapshot: next }) =
                    self.remote_request(HostRequest::SetContextWindow {
                        session_id: id.clone(),
                        window: Some(window),
                    })
                {
                    snapshot = next;
                    self.refresh_tab_from_snapshot(index, &snapshot);
                }
            }
            let id = snapshot.session_id.clone();
            self.subscribe_remote(&id);
            self.cwd_for_new = cwd;
            return Ok(());
        }
        let spec = session::SessionSpec {
            title: title.as_deref(),
            tool: tool.as_deref(),
            model: model.as_deref(),
            effort: effort.as_deref(),
            name: name.as_deref(),
            role: role.as_deref(),
        };
        let handle = session::open_or_create_configured(
            &self.home,
            &cwd,
            &self.extra_dirs,
            &spec,
            context_window,
        )?;
        self.cwd_for_new = cwd;
        self.install_session_into(index, handle, false)
    }

    pub fn install_session(&mut self, handle: Handle, reload_history: bool) -> Result<(), String> {
        let index = self.active_tab;
        self.install_session_into(index, handle, reload_history)
    }

    pub fn install_session_into(
        &mut self,
        index: usize,
        handle: Handle,
        reload_history: bool,
    ) -> Result<(), String> {
        let home = self.home.clone();
        let meta = handle.session.meta.clone();
        let (identity_name, identity_role) = session::identity(&handle.session);
        let session_dir = handle.session.dir.clone();
        let available_tools: Vec<String> = handle.runtime.manifests().keys().cloned().collect();
        let history = if reload_history {
            Some(history_from_session(&handle.session))
        } else {
            None
        };
        let previous_dir = self.tabs[index].info.as_ref().map(|info| info.dir.clone());
        let pending_errors =
            self.tabs[index]
                .controller
                .install_handle(handle, &home, reload_history);
        self.tabs[index].draft = None;
        let notes: Vec<String> = pending_errors
            .into_iter()
            .map(|error| {
                let name = match error.setting {
                    PendingSetting::Model => "model",
                    PendingSetting::Effort => "effort",
                    PendingSetting::Tool => "tool",
                    PendingSetting::Window => "window",
                };
                format!("pending {name} change failed: {}", error.message)
            })
            .collect();
        if reload_history || previous_dir.as_ref() != Some(&session_dir) {
            self.tabs[index].controller.reset_jobs();
        }
        {
            let tab = &mut self.tabs[index];
            tab.info = Some(ActiveInfo {
                session_id: meta.id.clone(),
                title: meta.title.clone(),
                name: identity_name,
                role: identity_role,
                cwd: PathBuf::from(&meta.cwd),
                tool: meta.tool.clone(),
                model: meta.model.clone(),
                effort: meta.reasoning_effort.clone(),
                context_window_override: meta.context_window_override,
                dir: session_dir.clone(),
            });
            if reload_history || previous_dir.as_ref() != Some(&session_dir) {
                tab.jobs_toasts.clear();
                tab.jobs_overlay = None;
            }
            if reload_history {
                if let Some(items) = history {
                    tab.items.replace(items);
                    seed_history(&mut tab.composer.history, &tab.items);
                }
                tab.composer.history_index = None;
                tab.composer.history_draft.clear();
                tab.view.scroll = 0;
                tab.view.auto_scroll = true;
                tab.view.unseen_lines = 0;
                tab.view.last_total_lines = 0;
                tab.view.cache = RenderCache::default();
                tab.peers_overlay = None;
                tab.stats_overlay = None;
                tab.help_overlay = None;
                tab.jobs_overlay = None;
                tab.search = None;
                tab.pointer.range = None;
                tab.context_tokens = 0;
                tab.context_window = None;
                tab.output_tokens = 0;
                tab.input_tokens = 0;
                tab.cached_tokens = 0;
                tab.token_rate.reset();
                tab.cost_usd = None;
            }
        }
        if index == self.active_tab {
            self.cwd_for_new = PathBuf::from(&meta.cwd);
        }
        self.available_tools = available_tools;
        for note in notes {
            self.tabs[index].notice(note);
        }
        self.tabs[index].refresh_context();
        self.tabs[index].refresh_jobs_panel();
        self.tabs[index].last_jobs_refresh = Instant::now();
        if reload_history {
            self.restore_usage_into(index);
        }
        self.tabs[index].refresh_peers_with(&home);
        if index == self.active_tab {
            self.tabs[index].attention = false;
        }
        self.refresh_sessions();
        Ok(())
    }

    fn restore_usage_into(&mut self, index: usize) {
        if !self.tabs[index].controller.is_remote()
            && self.tabs[index].controller.session_dir().is_none()
        {
            return;
        }
        let model = self.tabs[index]
            .info
            .as_ref()
            .and_then(|info| info.model.clone())
            .or_else(|| self.config.default_model.clone());
        let model_window = model
            .as_deref()
            .and_then(|model| self.models.iter().find(|info| info.id == model))
            .and_then(|info| info.context_window);
        let override_window = self.tabs[index]
            .info
            .as_ref()
            .and_then(|info| info.context_window_override);
        let usage = if self.tabs[index].controller.is_remote() {
            let session_id = self.tabs[index]
                .info
                .as_ref()
                .map(|info| info.session_id.clone())
                .unwrap_or_default();
            match self.tabs[index]
                .controller
                .remote_stats_records(&session_id)
            {
                Ok(records) => stats::usage_from_records(&records, model_window, override_window),
                Err(_) => stats::SessionUsage {
                    context_window: override_window.or(model_window),
                    ..Default::default()
                },
            }
        } else {
            let Some(dir) = self.tabs[index]
                .controller
                .session_dir()
                .map(Path::to_path_buf)
            else {
                return;
            };
            stats::restore_session_usage(&dir, model_window, override_window)
        };
        let context_items = &self.tabs[index].context_items;
        let fallback_tokens = if context_items.is_empty() {
            0
        } else {
            context::estimate_tokens(context_items)
        };
        let tab = &mut self.tabs[index];
        tab.context_tokens = usage.context_tokens;
        tab.context_window = usage.context_window;
        tab.output_tokens = usage.output_tokens;
        tab.input_tokens = usage.input_tokens;
        tab.cached_tokens = usage.cached_tokens;
        tab.cost_usd = usage.cost_usd;
        if tab.context_tokens == 0 && !tab.context_items.is_empty() {
            tab.context_tokens = fallback_tokens;
        }
    }

    /// Newest unread peer message for the active tab (test/helper wrapper).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn next_peer_wake(&mut self) -> Option<Message> {
        let max_turns = self.config.workers.auto_wake_max_turns;
        let index = self.active_tab;
        self.tabs[index].next_peer_wake_with(max_turns)
    }

    pub fn refresh_peers(&mut self) -> bool {
        let home = self.home.clone();
        let index = self.active_tab;
        self.tabs[index].refresh_peers_with(&home)
    }

    pub fn sync_info_from_active(&mut self) {
        if let Some(meta) = self.controller.session_meta().cloned() {
            let (name, role) = self.controller.identity().unwrap_or((None, None));
            let dir = self
                .controller
                .session_dir()
                .map(Path::to_path_buf)
                .unwrap_or_default();
            self.info = Some(ActiveInfo {
                session_id: meta.id.clone(),
                title: meta.title.clone(),
                name,
                role,
                cwd: PathBuf::from(&meta.cwd),
                tool: meta.tool.clone(),
                model: meta.model.clone(),
                effort: meta.reasoning_effort.clone(),
                context_window_override: meta.context_window_override,
                dir,
            });
        }
    }

    /// Return matching slash commands when the composer is still typing a bare
    /// `/command` (no whitespace yet). `None` hides the command palette.
    pub fn slash_palette(&self) -> Option<Vec<&'static SlashCommand>> {
        if self.picker.is_some() {
            return None;
        }
        let text = self.composer_text();
        let rest = text.strip_prefix('/')?;
        if rest.chars().any(char::is_whitespace) {
            return None;
        }
        let needle = rest.to_lowercase();
        if needle.is_empty() {
            return Some(SLASH_COMMANDS.iter().collect());
        }
        let mut ranked: Vec<(u8, usize, &'static SlashCommand)> = SLASH_COMMANDS
            .iter()
            .enumerate()
            .filter_map(|(index, command)| {
                slash_name_match_rank(command, &needle).map(|rank| (rank, index, command))
            })
            .collect();
        if ranked.is_empty() {
            // Descriptions are a fallback only: `/mod` must prefer `/model`
            // instead of also matching every command mentioning "mode".
            ranked = SLASH_COMMANDS
                .iter()
                .enumerate()
                .filter(|(_, command)| command.description.to_lowercase().contains(&needle))
                .map(|(index, command)| (0, index, command))
                .collect();
        }
        ranked.sort_by_key(|(rank, index, _)| (*rank, *index));
        Some(ranked.into_iter().map(|(_, _, command)| command).collect())
    }

    pub fn complete_slash_command(&mut self, command: &SlashCommand) {
        let tokens: Vec<ComposerPiece> = self
            .composer
            .pieces
            .iter()
            .filter(|piece| {
                matches!(
                    piece,
                    ComposerPiece::Image(_) | ComposerPiece::TextBlock(_) | ComposerPiece::File(_)
                )
            })
            .cloned()
            .collect();
        self.composer.pieces = format!("/{}", command.name)
            .chars()
            .map(ComposerPiece::Char)
            .collect();
        if command.takes_arg {
            self.composer.pieces.push(ComposerPiece::Char(' '));
        }
        self.composer.pieces.extend(tokens);
        self.composer.cursor = self.composer.pieces.len();
        self.slash_selected = 0;
    }

    pub fn open_picker(&mut self, kind: PickerKind) -> Result<(), String> {
        match kind {
            PickerKind::Model => {
                if self.models.is_empty() {
                    self.refresh_models();
                }
                if self.models.is_empty() {
                    return Err(self
                        .model_error
                        .clone()
                        .unwrap_or_else(|| "No models loaded from magpie".to_string()));
                }
                let items = self
                    .models
                    .iter()
                    .map(|model| {
                        let mut detail = String::new();
                        if let Some(window) = model.context_window {
                            detail.push_str(&format!("ctx {window}"));
                        }
                        if let Some(efforts) = &model.reasoning_efforts {
                            if !efforts.is_empty() {
                                if !detail.is_empty() {
                                    detail.push_str(" · ");
                                }
                                detail.push_str(&format!("effort {}", efforts.join("/")));
                            }
                        }
                        PickerItem {
                            value: model.id.clone(),
                            label: model.id.clone(),
                            detail,
                        }
                    })
                    .collect();
                let current = self.current_model();
                self.picker = Some(Picker::new(PickerKind::Model, items, current));
                Ok(())
            }
            PickerKind::Effort => {
                let supported: Vec<String> = self
                    .current_model_info()
                    .and_then(|info| info.reasoning_efforts.clone())
                    .filter(|levels| !levels.is_empty())
                    .unwrap_or_else(|| {
                        vec![
                            "low".to_string(),
                            "medium".to_string(),
                            "high".to_string(),
                            "xhigh".to_string(),
                            "max".to_string(),
                        ]
                    });
                let mut items = vec![PickerItem {
                    value: String::new(),
                    label: "(default / auto)".to_string(),
                    detail: "let the provider choose".to_string(),
                }];
                items.extend(supported.into_iter().map(|level| PickerItem {
                    value: level.clone(),
                    label: level,
                    detail: "reasoning effort".to_string(),
                }));
                let current = self.current_effort().unwrap_or_default();
                self.picker = Some(Picker::new(PickerKind::Effort, items, Some(current)));
                Ok(())
            }
            PickerKind::Tool => {
                if !self.controller.has_live_session() && self.draft.is_none() {
                    return Err("No active session".to_string());
                }
                if self.draft.is_some() {
                    self.load_available_tools();
                }
                let mut names = vec!["auto".to_string()];
                for name in &self.available_tools {
                    if !names.contains(name) {
                        names.push(name.clone());
                    }
                }
                let items = names
                    .into_iter()
                    .map(|name| PickerItem {
                        value: name.clone(),
                        label: if name == "auto" {
                            "auto".to_string()
                        } else {
                            name.clone()
                        },
                        detail: if name == "auto" {
                            "let the model choose a mode per call".to_string()
                        } else {
                            "code mode".to_string()
                        },
                    })
                    .collect();
                let current = self.current_tool();
                self.picker = Some(Picker::new(PickerKind::Tool, items, Some(current)));
                Ok(())
            }
            PickerKind::Sessions => {
                self.refresh_sessions();
                let current_id = self.info.as_ref().map(|info| info.session_id.clone());
                let mut items =
                    session_manager_items(&self.sessions, current_id.as_deref(), &self.home);
                annotate_session_items(&mut items, &self.tabs, self.active_tab);
                if items.is_empty() {
                    return Err("No saved sessions yet".to_string());
                }
                self.picker = Some(Picker::new(PickerKind::Sessions, items, None));
                Ok(())
            }
            PickerKind::Context => {
                self.refresh_context();
                let items = context_picker_items(&self.context_items);
                if items.is_empty() {
                    return Err(self
                        .context_error
                        .clone()
                        .unwrap_or_else(|| "Transcript has no items yet".to_string()));
                }
                self.picker = Some(Picker::new(PickerKind::Context, items, None));
                Ok(())
            }
        }
    }

    pub fn remove_followup(&mut self, index: usize) -> Option<QueuedMessage> {
        if index < self.followups.len() {
            Some(self.followups.remove(index))
        } else {
            None
        }
    }

    #[cfg(test)]
    pub fn move_followup(&mut self, index: usize, delta: isize) -> usize {
        if self.followups.is_empty() {
            return 0;
        }
        let len = self.followups.len();
        let index = index.min(len - 1);
        let target = (index as isize + delta).clamp(0, len as isize - 1) as usize;
        if target != index {
            let item = self.followups.remove(index);
            self.followups.insert(target, item);
        }
        target
    }

    pub fn active_overlay(&self) -> Option<&ListOverlay> {
        self.peers_overlay
            .as_ref()
            .or(self.stats_overlay.as_ref())
            .or(self.help_overlay.as_ref())
            .or(self.jobs_overlay.as_ref())
    }

    pub fn active_overlay_mut(&mut self) -> Option<&mut ListOverlay> {
        if self.peers_overlay.is_some() {
            self.peers_overlay.as_mut()
        } else if self.stats_overlay.is_some() {
            self.stats_overlay.as_mut()
        } else if self.help_overlay.is_some() {
            self.help_overlay.as_mut()
        } else {
            self.jobs_overlay.as_mut()
        }
    }

    pub fn close_overlays(&mut self) {
        self.peers_overlay = None;
        self.stats_overlay = None;
        self.help_overlay = None;
        self.jobs_overlay = None;
    }

    pub fn open_help_overlay(
        &mut self,
        sections: Vec<(&'static str, String)>,
    ) -> Result<(), String> {
        if sections.is_empty() {
            return Err("No help available".to_string());
        }
        let items = sections
            .into_iter()
            .map(|(title, detail)| OverlayItem {
                section: "Help",
                label: title.to_string(),
                detail,
                badge: String::new(),
                summary: String::new(),
                timestamp_ms: None,
                peer_online: None,
            })
            .collect();
        self.help_overlay = Some(ListOverlay::new(OverlayKind::Help, items));
        Ok(())
    }

    pub fn open_peers_overlay(&mut self) -> Result<(), String> {
        self.refresh_peers();
        let info = self.info.clone();
        let snapshot = peers::snapshot(
            &self.home,
            info.as_ref().map(|info| info.cwd.as_path()),
            info.as_ref().map(|info| info.session_id.as_str()),
            info.as_ref().map(|info| info.dir.as_path()),
            &self.controller.peer_inbox().members,
            &self.controller.peer_inbox().messages,
            self.controller.peer_alerts(),
        );
        let now = snapshot.now_ms;
        let mut items = Vec::new();
        for member in &snapshot.members {
            let online = crate::peering::PeerSession::online(member, now);
            let label_name = crate::peering::member_label(member);
            let short: String = member.session_id.chars().take(8).collect();
            let mut label = format!("{label_name} ({short})");
            if !member.role.trim().is_empty() {
                label.push_str(&format!(" · {}", member.role));
            }
            let badge = if online {
                format!("● {}", member.status)
            } else {
                "○ offline".to_string()
            };
            let mut summary = String::new();
            if !member.plan.trim().is_empty() {
                summary.push_str(&format!("plan: {} · ", member.plan.replace('\n', " ")));
            }
            if !member.last_edit_summary.trim().is_empty() {
                summary.push_str(&format!("last edit: {}", member.last_edit_summary));
            }
            let mut detail = format!(
                "session: {}
name: {}
role: {}
status: {}
pid: {}
cwd: {}
plan: {}
last edit: {}",
                member.session_id,
                member.name,
                member.role,
                if online {
                    member.status.as_str()
                } else {
                    "offline"
                },
                member.pid,
                member.cwd,
                member.plan.replace('\n', " "),
                member.last_edit_summary
            );
            for change in member.changes.iter().take(5) {
                let paths = change
                    .paths
                    .iter()
                    .map(|path| path.path.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                detail.push_str(&format!("\n  edit: {paths} — {}", change.summary));
            }
            items.push(OverlayItem {
                section: "Peers",
                label,
                detail,
                badge,
                summary,
                timestamp_ms: Some(member.updated_at_ms),
                peer_online: Some(online),
            });
        }
        for event in snapshot.events.iter().rev() {
            let from = if event.from_name.trim().is_empty() {
                event.from.chars().take(8).collect::<String>()
            } else {
                format!(
                    "{} ({})",
                    event.from_name,
                    event.from.chars().take(8).collect::<String>()
                )
            };
            let summary = crate::peering::summarize_event(event);
            items.push(OverlayItem {
                section: "Events",
                label: format!("{from} · {summary}"),
                detail: format!(
                    "id: {}\ntime_ms: {}\nfrom: {}\nkind: {}\nto: {}\nsummary: {}\ndata:\n{}",
                    event.id,
                    event.ts_ms,
                    from,
                    event.kind,
                    event.to.clone().unwrap_or_default(),
                    summary,
                    serde_json::to_string_pretty(&event.data).unwrap_or_default()
                ),
                badge: event.kind.clone(),
                summary: String::new(),
                timestamp_ms: Some(event.ts_ms),
                peer_online: None,
            });
        }
        for entry in &snapshot.messages {
            let message = &entry.message;
            let from = if message.from_name.trim().is_empty() {
                message.from.chars().take(8).collect::<String>()
            } else {
                format!(
                    "{} ({})",
                    message.from_name,
                    message.from.chars().take(8).collect::<String>()
                )
            };
            items.push(OverlayItem {
                section: "Messages",
                label: format!("from {from}"),
                detail: format!(
                    "id: {}\nfrom: {}\nto: {}\ntime_ms: {}\n\n{}",
                    message.id, from, message.to, message.timestamp_ms, message.text
                ),
                badge: if entry.unread {
                    "✉ unread".into()
                } else {
                    "✉".into()
                },
                summary: truncate_inline(&message.text, 80),
                timestamp_ms: Some(message.timestamp_ms),
                peer_online: None,
            });
        }
        for (index, alert) in snapshot.alerts.iter().rev().enumerate() {
            items.push(OverlayItem {
                section: "Alerts",
                label: format!("conflict alert #{}", index + 1),
                detail: alert.clone(),
                badge: "! conflict".into(),
                summary: truncate_inline(alert, 80),
                timestamp_ms: None,
                peer_online: None,
            });
        }
        if items.is_empty() {
            return Err(
                "No peers, events, messages or conflict alerts in this workspace".to_string(),
            );
        }
        self.peers_overlay = Some(ListOverlay::new(OverlayKind::Peers, items));
        Ok(())
    }

    /// Gather stats scopes for this session. Remote sessions ask the
    /// app-server (`stats/scopes`) instead of reading metric files directly.
    pub fn collect_stats_scopes(
        &self,
    ) -> Result<(crate::core::metrics::StatsSummary, Vec<SessionStatsScope>), String> {
        let info = self
            .info
            .as_ref()
            .ok_or_else(|| "No active session".to_string())?;
        if self.controller.is_remote() {
            self.controller.remote_stats_scopes(&info.session_id)
        } else {
            Ok(stats::collect_scopes(
                &self.home,
                &info.session_id,
                &info.title,
                &info.dir,
            ))
        }
    }

    pub fn open_stats_overlay(&mut self) -> Result<(), String> {
        if self.info.is_none() {
            return Err("No active session".to_string());
        }
        let (all_summary, scopes) = self.collect_stats_scopes()?;
        if scopes.is_empty() {
            return Err("No harness metrics recorded yet".to_string());
        }
        let mut items = Vec::new();
        let mut item_stats = Vec::new();
        items.push(OverlayItem {
            section: "Scope",
            label: "all sessions".to_string(),
            detail: stats_scope_detail("all sessions", &all_summary, Some(&scopes)),
            badge: format!("{} sessions", scopes.len()),
            summary: stats_item_summary(&all_summary),
            timestamp_ms: None,
            peer_online: None,
        });
        item_stats.push(Some(all_summary.clone()));
        let mut current_index = None;
        for scope in &scopes {
            let index = items.len();
            let short: String = scope.id.chars().take(8).collect();
            items.push(OverlayItem {
                section: "Sessions",
                label: format!("{short} · {}", scope.title),
                detail: stats_scope_detail(
                    &format!("session {short} · {}", scope.title),
                    &scope.summary,
                    None,
                ),
                badge: if scope.is_current {
                    "current".to_string()
                } else {
                    String::new()
                },
                summary: stats_item_summary(&scope.summary),
                timestamp_ms: None,
                peer_online: None,
            });
            item_stats.push(Some(scope.summary.clone()));
            if scope.is_current {
                current_index = Some(index);
            }
        }
        let mut overlay = ListOverlay::new(OverlayKind::Stats, items);
        overlay.stats = Some(all_summary);
        overlay.item_stats = item_stats;
        if let Some(index) = current_index
            && let Some(position) = overlay.filtered.iter().position(|&item| item == index)
        {
            overlay.selected = position;
        }
        self.stats_overlay = Some(overlay);
        Ok(())
    }

    pub fn toggle_cell(&mut self, call_id: &str) {
        for item in &mut self.items {
            match item {
                Item::Cell(cell) if cell.call_id == call_id => {
                    cell.expanded = !cell.expanded;
                    return;
                }
                Item::Turn(turn) => {
                    if let Some(cell) = turn.cell_mut(call_id) {
                        cell.expanded = !cell.expanded;
                        return;
                    }
                }
                _ => {}
            }
        }
    }

    pub fn toggle_activity(&mut self, call_id: &str) {
        for item in &mut self.items {
            if let Item::Turn(turn) = item {
                for work in &mut turn.work {
                    if let WorkItem::Activity(activity) = work
                        && (activity.id == call_id
                            || activity.cells.iter().any(|cell| cell.call_id == call_id))
                    {
                        activity.expanded = !activity.expanded;
                        return;
                    }
                }
            }
        }
    }

    pub fn toggle_output(&mut self, call_id: &str) {
        for item in &mut self.items {
            match item {
                Item::Cell(cell) if cell.call_id == call_id => {
                    cell.output_expanded = !cell.output_expanded;
                    return;
                }
                Item::Turn(turn) => {
                    if let Some(cell) = turn.cell_mut(call_id) {
                        cell.output_expanded = !cell.output_expanded;
                        return;
                    }
                }
                _ => {}
            }
        }
    }

    pub fn toggle_diff(&mut self, cell_id: &str, path: &str) {
        for item in &mut self.items {
            match item {
                Item::Cell(cell) if cell.call_id == cell_id => {
                    if !cell.expanded_diffs.remove(path) {
                        cell.expanded_diffs.insert(path.to_string());
                    }
                    return;
                }
                Item::Turn(turn) => {
                    if let Some(cell) = turn.cell_mut(cell_id) {
                        if !cell.expanded_diffs.remove(path) {
                            cell.expanded_diffs.insert(path.to_string());
                        }
                        return;
                    }
                }
                _ => {}
            }
        }
    }

    pub fn toggle_turn(&mut self, index: usize) {
        if let Some(Item::Turn(turn)) = self.items.get_mut(index) {
            if turn.running {
                turn.live_expanded = !turn.live_expanded;
                if turn.live_expanded {
                    for work in &mut turn.work {
                        if let WorkItem::Activity(activity) = work {
                            activity.expanded = true;
                        }
                    }
                }
            } else {
                turn.collapsed = !turn.collapsed;
            }
        }
    }

    pub fn toggle_reasoning_item(&mut self, turn_index: usize, work_index: usize) {
        if let Some(Item::Turn(turn)) = self.items.get_mut(turn_index)
            && let Some(WorkItem::Reasoning { expanded, .. }) = turn.work.get_mut(work_index)
        {
            *expanded = !*expanded;
        }
    }

    pub fn toggle_reasoning(&mut self) {
        let any_expanded = self.items.iter().any(|item| {
            matches!(
                item,
                Item::Turn(turn)
                    if turn.work.iter().any(|work| matches!(work, WorkItem::Reasoning { expanded: true, .. }))
            )
        });
        let target = !any_expanded;
        self.expand_all_reasoning = target;
        for item in &mut self.items {
            if let Item::Turn(turn) = item {
                for work in &mut turn.work {
                    if let WorkItem::Reasoning { expanded, .. } = work {
                        *expanded = target;
                    }
                }
            }
        }
    }

    /// Rebuild the open `/sessions` overlay in place after archive/delete.
    pub fn refresh_sessions_picker(
        &mut self,
        query: String,
        prefer: Option<String>,
    ) -> Result<(), String> {
        self.refresh_sessions();
        let current_id = self.info.as_ref().map(|info| info.session_id.clone());
        let mut items = session_manager_items(&self.sessions, current_id.as_deref(), &self.home);
        annotate_session_items(&mut items, &self.tabs, self.active_tab);
        if items.is_empty() {
            self.picker = None;
            return Err("No saved sessions left".to_string());
        }
        let mut picker = Picker::new(PickerKind::Sessions, items, None);
        picker.query = query;
        picker.refilter();
        if let Some(prefer) = prefer {
            if let Some(position) = picker
                .filtered
                .iter()
                .position(|&index| picker.items[index].value == prefer)
            {
                picker.selected = position;
            }
        }
        self.picker = Some(picker);
        Ok(())
    }

    /// Rebuild the open `/context` overlay in place after removing an item.
    pub fn refresh_context_picker(
        &mut self,
        query: String,
        prefer: Option<usize>,
    ) -> Result<(), String> {
        self.refresh_context();
        let items = context_picker_items(&self.context_items);
        if items.is_empty() {
            self.picker = None;
            return Err("Transcript has no items left".to_string());
        }
        let mut picker = Picker::new(PickerKind::Context, items, None);
        picker.query = query;
        picker.refilter();
        if let Some(prefer) = prefer {
            let value = prefer.to_string();
            if let Some(position) = picker
                .filtered
                .iter()
                .position(|&index| picker.items[index].value == value)
            {
                picker.selected = position;
            }
        }
        self.picker = Some(picker);
        Ok(())
    }

    pub fn archive_session(&mut self, id: &str, archived: bool) -> Result<String, String> {
        let short = id.chars().take(8).collect::<String>();
        let is_current = self.info.as_ref().is_some_and(|info| info.session_id == id);
        if self.remote.is_some() {
            if is_current && self.controller.is_running() {
                return Err("Wait for the current turn to finish".to_string());
            }
            let snapshot = self
                .remote_request(HostRequest::ArchiveSession {
                    session_id: id.to_string(),
                    archived,
                })
                .map_err(|error| format!("archive failed: {error}"))?;
            if let HostResponse::Snapshot { snapshot } = snapshot
                && is_current
            {
                let mut snapshot = Some(snapshot);
                if let Some(index) = self.tab_index_by_session(id) {
                    if let Some(snapshot) = snapshot.take() {
                        self.refresh_tab_from_snapshot(index, &snapshot);
                    }
                }
            }
            self.refresh_sessions();
            return Ok(format!(
                "{} {short}{}",
                if archived { "archived" } else { "unarchived" },
                if is_current { " (current)" } else { "" }
            ));
        }
        if is_current {
            self.controller.archive_current(archived).map_err(|error| {
                if error == "Wait for the current turn to finish" {
                    error
                } else {
                    format!("archive failed: {error}")
                }
            })?;
        } else {
            let mut saved = session::open(&self.home, id)
                .map_err(|error| format!("cannot open session: {error}"))?;
            session::archive_current(&mut saved, archived)
                .map_err(|error| format!("archive failed: {error}"))?;
        }
        self.refresh_sessions();
        Ok(format!(
            "{} {short}{}",
            if archived { "archived" } else { "unarchived" },
            if is_current { " (current)" } else { "" }
        ))
    }

    pub fn delete_session(&mut self, id: &str) -> Result<String, String> {
        if self.info.as_ref().is_some_and(|info| info.session_id == id) {
            return Err(
                "Cannot delete the active session; switch with /new or /sessions first".to_string(),
            );
        }
        let title = self
            .sessions
            .iter()
            .find(|meta| meta.id == id)
            .map(|meta| meta.title.clone())
            .unwrap_or_else(|| "session".to_string());
        if self.remote.is_some() {
            self.remote_request(HostRequest::RemoveSession {
                session_id: id.to_string(),
            })
            .map_err(|error| format!("delete failed: {error}"))?;
        } else {
            session::remove(&self.home, id).map_err(|error| format!("delete failed: {error}"))?;
        }
        self.refresh_sessions();
        Ok(format!(
            "deleted {title} ({})",
            id.chars().take(8).collect::<String>()
        ))
    }

    pub fn apply_picker_value(&mut self, kind: PickerKind, value: &str) -> Result<String, String> {
        match kind {
            PickerKind::Model => {
                let model = value.trim();
                if let Some(draft) = self.draft.as_mut() {
                    draft.model = Some(model.to_string());
                } else {
                    let applied = self
                        .controller
                        .set_model(Some(model))
                        .map_err(|error| format!("model change failed: {error}"))?;
                    if !applied && let Some(info) = self.info.as_mut() {
                        info.model = Some(model.to_string());
                    }
                }
                self.config = session::save_default_model(&self.home, &self.config, model)
                    .map_err(|error| {
                        format!("model set for this session, but saving default failed: {error}")
                    })?;
                self.sync_info_from_active();
                Ok(format!("model set to {model} (saved as default)"))
            }
            PickerKind::Effort => {
                let effort = if value.trim().is_empty() {
                    None
                } else {
                    Some(value.trim())
                };
                if let Some(draft) = self.draft.as_mut() {
                    draft.effort = effort.map(ToString::to_string);
                } else {
                    let dir = self.info.as_ref().map(|info| info.dir.clone());
                    let applied = self
                        .controller
                        .set_effort(effort, dir.as_deref())
                        .map_err(|error| format!("effort change failed: {error}"))?;
                    if !applied && let Some(info) = self.info.as_mut() {
                        info.effort = effort.map(ToString::to_string);
                    }
                }
                self.config = session::save_default_effort(&self.home, &self.config, effort)
                    .map_err(|error| {
                        format!("effort set for this session, but saving default failed: {error}")
                    })?;
                self.model_effort = None;
                self.sync_info_from_active();
                Ok(match effort {
                    None => "effort reset to provider default (saved as default)".to_string(),
                    Some(effort) => format!("effort set to {effort} (saved as default)"),
                })
            }
            PickerKind::Tool => {
                if value != "auto" && !self.available_tools.iter().any(|name| name == value) {
                    return Err(format!("Unknown code mode {value}"));
                }
                if let Some(draft) = self.draft.as_mut() {
                    draft.tool = Some(value.to_string());
                } else {
                    let applied = self
                        .controller
                        .set_tool(value)
                        .map_err(|error| format!("tool change failed: {error}"))?;
                    if !applied && let Some(info) = self.info.as_mut() {
                        info.tool = value.to_string();
                    }
                }
                self.sync_info_from_active();
                Ok(format!("tool set to {value}"))
            }
            PickerKind::Sessions => {
                if self
                    .info
                    .as_ref()
                    .is_some_and(|info| info.session_id == value)
                {
                    return Ok("Already in this session".to_string());
                }
                self.open_session_by_id(value)
            }
            PickerKind::Context => Ok(String::new()),
        }
    }

    pub fn refresh_models(&mut self) {
        if self.remote.is_some() {
            match self.remote_request(HostRequest::ListModels) {
                Ok(HostResponse::Models { models }) => {
                    self.models = models;
                    self.model_error = None;
                    self.last_models_refresh = Some(Instant::now());
                    if let Some(window) = self.context_window_override() {
                        self.context_window = Some(window);
                    } else if self.context_window.is_none() {
                        self.context_window = self
                            .current_model_info()
                            .and_then(|info| info.context_window);
                    }
                    return;
                }
                Err(error) => {
                    self.model_error = Some(error);
                    self.models.clear();
                    return;
                }
                _ => {}
            }
        }
        match models::list_models(&self.config) {
            Ok(models) => {
                self.models = models;
                self.model_error = None;
                self.last_models_refresh = Some(Instant::now());
                if let Some(window) = self.context_window_override() {
                    self.context_window = Some(window);
                } else if self.context_window.is_none() {
                    self.context_window = self
                        .current_model_info()
                        .and_then(|info| info.context_window);
                }
            }
            Err(error) => {
                self.model_error = Some(error);
                self.models.clear();
            }
        }
    }

    pub fn refresh_sessions(&mut self) {
        if self.remote.is_some() {
            match self.remote_request(HostRequest::ListSessions) {
                Ok(HostResponse::Sessions { sessions }) => {
                    self.sessions = sessions;
                    return;
                }
                _ => {}
            }
        }
        self.sessions = session::list(&self.home);
    }

    pub fn current_model(&self) -> Option<String> {
        self.draft
            .as_ref()
            .and_then(|draft| draft.model.clone())
            .or_else(|| self.info.as_ref().and_then(|info| info.model.clone()))
            .or_else(|| self.config.default_model.clone())
            .or_else(|| self.models.first().map(|model| model.id.clone()))
    }

    pub fn current_effort(&self) -> Option<String> {
        self.model_effort.clone().or_else(|| {
            self.draft
                .as_ref()
                .and_then(|draft| draft.effort.clone())
                .or_else(|| self.info.as_ref().and_then(|info| info.effort.clone()))
                .or_else(|| self.config.reasoning_effort.clone())
        })
    }

    pub fn current_tool(&self) -> String {
        self.draft
            .as_ref()
            .and_then(|draft| draft.tool.clone())
            .or_else(|| self.info.as_ref().map(|info| info.tool.clone()))
            .or_else(|| self.config.tool.clone())
            .unwrap_or_else(|| "auto".to_string())
    }

    pub fn current_model_info(&self) -> Option<&ModelInfo> {
        let model = self.current_model()?;
        self.models.iter().find(|info| info.id == model)
    }

    pub fn context_window_override(&self) -> Option<u64> {
        self.draft
            .as_ref()
            .and_then(|draft| draft.context_window_override)
            .or_else(|| {
                self.info
                    .as_ref()
                    .and_then(|info| info.context_window_override)
            })
    }

    pub fn set_context_window_override(&mut self, window: Option<u64>) -> Result<String, String> {
        let message = match window {
            Some(window) => format!(
                "context window set to {} (manual; shown in the meter and footer)",
                crate::present::format_tokens(window)
            ),
            None => "context window override cleared; using the model window".to_string(),
        };
        if let Some(draft) = self.draft.as_mut() {
            draft.context_window_override = window;
        } else {
            let applied = self
                .controller
                .set_context_window(window)
                .map_err(|error| format!("context window change failed: {error}"))?;
            if applied {
                self.sync_info_from_active();
            } else if let Some(info) = self.info.as_mut() {
                info.context_window_override = window;
            }
        }
        self.context_window = window.or_else(|| {
            self.current_model_info()
                .and_then(|info| info.context_window)
        });
        Ok(message)
    }

    pub fn toggle_cells(&mut self) {
        let any_open = self.items.iter().any(|item| match item {
            Item::Cell(cell) => cell.expanded,
            Item::Turn(turn) => {
                (!turn.running && !turn.collapsed)
                    || (turn.running && turn.live_expanded)
                    || turn.work.iter().any(|work| match work {
                        WorkItem::Reasoning { .. } => false,
                        WorkItem::Activity(activity) => {
                            activity.expanded || activity.cells.iter().any(|cell| cell.expanded)
                        }
                        WorkItem::Narration(_) => false,
                    })
            }
            _ => false,
        });
        let target = !any_open;
        self.expand_all_cells = target;
        for item in &mut self.items {
            match item {
                Item::Cell(cell) => cell.expanded = target,
                Item::Turn(turn) => {
                    if turn.running {
                        turn.live_expanded = target;
                    } else {
                        turn.collapsed = !target;
                    }
                    for work in &mut turn.work {
                        match work {
                            WorkItem::Reasoning { .. } => {}
                            WorkItem::Activity(activity) => {
                                activity.expanded = target;
                                for cell in &mut activity.cells {
                                    cell.expanded = target;
                                }
                            }
                            WorkItem::Narration(_) => {}
                        }
                    }
                }
                _ => {}
            }
        }
    }

    pub fn drop_context_item(&mut self, index: usize) -> Result<(), String> {
        self.controller.drop_context_item(index)?;
        self.refresh_context();
        Ok(())
    }

    pub fn restore_context(&mut self) -> Result<(), String> {
        let snapshot = self.controller.restore_context()?;
        let history = crate::model::history::history_from_snapshot(&snapshot);
        self.items.replace(history);
        self.refresh_context();
        Ok(())
    }

    pub fn clear_context(&mut self) -> Result<(), String> {
        self.controller.clear_context()?;
        self.items.clear();
        self.view.scroll = 0;
        self.view.max_scroll = 0;
        self.view.auto_scroll = true;
        self.view.unseen_lines = 0;
        self.view.last_total_lines = 0;
        self.view.cache = RenderCache::default();
        self.peers_overlay = None;
        self.stats_overlay = None;
        self.help_overlay = None;
        self.jobs_overlay = None;
        self.search = None;
        self.pointer.range = None;
        self.refresh_context();
        Ok(())
    }
}
fn stats_item_summary(summary: &StatsSummary) -> String {
    format!(
        "tokens {} · cost {} · time {}",
        compact_count(summary.input_tokens + summary.output_tokens),
        if summary.priced_turns > 0 {
            format!("${:.4}", summary.cost_usd)
        } else {
            "n/a".to_string()
        },
        format_duration(summary.duration_ms),
    )
}

/// Session-level stats detail shared by the stats overlay and /stats text.
/// Deliberately omits per-turn breakdowns; all numbers are aggregated per scope.
pub(super) fn stats_scope_detail(
    scope: &str,
    summary: &StatsSummary,
    sessions: Option<&[SessionStatsScope]>,
) -> String {
    let mut detail = String::new();
    detail.push_str(&format!("scope    {scope}\n"));
    if let Some(sessions) = sessions {
        detail.push_str(&format!("sessions {}\n", sessions.len()));
    }
    if !summary.by_model.is_empty() {
        detail.push_str("models\n");
        for (model, stats) in &summary.by_model {
            detail.push_str(&format!(
                "  {} · requests {} · tokens {} / {} · {}\n",
                model,
                stats.requests,
                compact_count(stats.input_tokens),
                compact_count(stats.output_tokens),
                format_duration(stats.duration_ms),
            ));
        }
    }
    detail.push_str(&format!(
        "time     total {} · model {} · tools {}\n",
        format_duration(summary.duration_ms),
        format_duration(summary.model_request_ms),
        format_duration(summary.tool_time_ms),
    ));
    detail.push_str(&format!(
        "tokens   in {} · out {} · cached {} ({:.1}%) · {:.1} tok/s · cost {}\n",
        compact_count(summary.input_tokens),
        compact_count(summary.output_tokens),
        compact_count(summary.cached_tokens),
        summary.cache_hit_rate * 100.0,
        summary.output_tokens_per_sec,
        if summary.priced_turns > 0 {
            format!("${:.4}", summary.cost_usd)
        } else {
            "n/a".to_string()
        },
    ));
    detail.push_str(&format!(
        "requests {} · avg {}{} · retries {} · provider errors {}\n",
        summary.model_requests,
        format_duration(summary.avg_request_ms.round() as u64),
        summary
            .avg_first_delta_ms
            .map(|first| format!(" · first delta {}", format_duration(first.round() as u64)))
            .unwrap_or_default(),
        summary.provider_retries,
        summary.provider_errors,
    ));
    detail.push_str(&format!(
        "calls    {} · conflicts stale {} · posthoc {}\n",
        summary.tool_calls, summary.stale_conflicts, summary.posthoc_conflicts,
    ));
    detail.push_str(&format!(
        "context  reloads {} · rollbacks {} · effort changes {}\n",
        summary.context_reloads, summary.context_rollbacks, summary.effort_changes,
    ));
    if summary.edited_files > 0 || summary.lines_added > 0 || summary.lines_removed > 0 {
        detail.push_str(&format!(
            "edited   {} files · +{} -{}\n",
            summary.edited_files, summary.lines_added, summary.lines_removed,
        ));
    }
    if !summary.by_action_category.is_empty() {
        detail.push_str("\nactions\n");
        for (category, stats) in &summary.by_action_category {
            detail.push_str(&format!(
                "  {:<9} {} calls · {} ok · {} failed · {}\n",
                category,
                stats.calls,
                stats.ok,
                stats.failed,
                format_duration(stats.duration_ms),
            ));
        }
    }
    if !summary.by_tool.is_empty() {
        detail.push_str("\ntools\n");
        for (tool, stats) in &summary.by_tool {
            detail.push_str(&format!(
                "  {:<10} {} calls · {} ok · {} failed · {} conflict · {}\n",
                tool,
                stats.calls,
                stats.ok,
                stats.failed,
                stats.conflicts,
                format_duration(stats.duration_ms),
            ));
        }
    }
    if !summary.by_tool_action.is_empty() {
        detail.push_str("\ntool actions\n");
        for (key, stats) in &summary.by_tool_action {
            detail.push_str(&format!(
                "  {} · {} calls · {} ok · {} failed · {} conflict\n",
                key, stats.calls, stats.ok, stats.failed, stats.conflicts,
            ));
        }
    }
    if let Some(sessions) = sessions {
        detail.push_str("\nsessions\n");
        for scope in sessions {
            let short: String = scope.id.chars().take(8).collect();
            detail.push_str(&format!(
                "  {} {} · tokens {} · cost {} · {}\n",
                short,
                scope.title,
                compact_count(scope.summary.input_tokens + scope.summary.output_tokens),
                if scope.summary.priced_turns > 0 {
                    format!("${:.4}", scope.summary.cost_usd)
                } else {
                    "n/a".to_string()
                },
                format_duration(scope.summary.duration_ms),
            ));
        }
    }
    detail
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picker() -> Picker {
        Picker::new(
            PickerKind::Model,
            vec![
                PickerItem {
                    value: "a/model-one".into(),
                    label: "a/model-one".into(),
                    detail: "ctx 100".into(),
                },
                PickerItem {
                    value: "b/model-two".into(),
                    label: "b/model-two".into(),
                    detail: "ctx 200".into(),
                },
                PickerItem {
                    value: "a/model-three".into(),
                    label: "a/model-three".into(),
                    detail: "ctx 300".into(),
                },
            ],
            Some("b/model-two".into()),
        )
    }

    #[test]
    fn picker_starts_on_current_and_filters_by_query() {
        let mut picker = picker();
        assert_eq!(picker.selected_item().unwrap().value, "b/model-two");
        picker.push_str("model");
        assert_eq!(picker.filtered.len(), 3);
        for _ in 0..5 {
            picker.backspace();
        }
        assert_eq!(picker.query, "");
        picker.push_str("a/");
        assert_eq!(picker.filtered.len(), 2);
        assert_eq!(picker.selected_item().unwrap().value, "a/model-one");
        picker.query.clear();
        picker.refilter();
        picker.push_str("three");
        assert_eq!(picker.selected_item().unwrap().value, "a/model-three");
        picker.push_str("zzz");
        assert!(picker.selected_item().is_none());
        picker.move_selection(-1);
        assert_eq!(picker.selected, 0);
    }

    #[test]
    fn picker_selection_clamps_and_select_last() {
        let mut picker = picker();
        picker.move_selection(99);
        assert_eq!(picker.selected_item().unwrap().value, "a/model-three");
        picker.select_first();
        assert_eq!(picker.selected_item().unwrap().value, "a/model-one");
        picker.select_last();
        assert_eq!(picker.selected_item().unwrap().value, "a/model-three");
        let empty = Picker::new(PickerKind::Model, Vec::new(), None);
        assert!(empty.selected_item().is_none());
    }
}

#[cfg(test)]
mod slash_tests {
    use super::*;
    use crate::core::session::TranscriptStore;
    use crate::present::{conflict_ui_alert, conflict_ui_output};
    use std::sync::mpsc::channel;

    fn app() -> App {
        let (tx, _rx) = channel();
        App::new(
            Home::at("/tmp/unused-dot-code-home"),
            Config::default(),
            Vec::new(),
            tx,
            PathBuf::from("/tmp"),
        )
    }

    #[test]
    fn session_tabs_keep_state_and_switch_without_dropping_handles() {
        use crate::core::code_mode::CodeModeRuntime;
        use crate::host::{Config, Home, Session};
        use crate::tui::state::{App, Handle, Item};
        use std::collections::BTreeMap;
        use std::sync::mpsc::channel;

        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path().join("home"));
        let make_handle = |title: &str| -> Handle {
            let session =
                Session::create(&home, temp.path(), Some(title), Some("bash"), None).unwrap();
            let runtime = CodeModeRuntime::new(temp.path(), &session.dir, BTreeMap::new()).unwrap();
            let peer = session.open_peer(&home).unwrap();
            Handle {
                session,
                runtime,
                peer,
            }
        };
        let (tx, _rx) = channel();
        let mut app = App::new(
            home.clone(),
            Config::default(),
            Vec::new(),
            tx,
            temp.path().to_path_buf(),
        );
        let h1 = make_handle("first");
        let id1 = h1.session.meta.id.clone();
        app.open_session_tab(h1, true).unwrap();
        assert_eq!(app.tabs.len(), 1);
        app.items.push(Item::User {
            text: "first tab content".into(),
            images: Vec::new(),
        });
        app.insert_str("draft one");
        let h2 = make_handle("second");
        let id2 = h2.session.meta.id.clone();
        app.open_session_tab(h2, true).unwrap();
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.active_tab, 1);
        assert!(
            app.items.is_empty(),
            "new tab starts with its own transcript"
        );
        app.items.push(Item::User {
            text: "second tab content".into(),
            images: Vec::new(),
        });
        // Switching keeps each tab's transcript and composer draft.
        assert!(app.switch_tab(0));
        assert_eq!(app.active_tab, 0);
        assert!(
            app.items
                .iter()
                .any(|item| matches!(item, Item::User { text, .. } if text == "first tab content"))
        );
        assert_eq!(app.composer_text(), "draft one");
        // Selecting an already-open session switches instead of adding a tab.
        assert!(app.switch_tab(1));
        let message = app.open_session_by_id(&id1).unwrap();
        assert!(message.starts_with("switched to"), "message={message}");
        assert_eq!(app.active_tab, 0);
        assert_eq!(app.tabs.len(), 2);
        // Attention is cleared when a tab becomes active.
        app.tabs[1].attention = true;
        assert!(app.switch_tab(1));
        assert!(!app.tabs[1].attention);
        // Closing a tab removes only that session.
        app.switch_tab(0);
        app.remove_tab(0);
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.active_tab, 0);
        assert_eq!(app.tab_index_by_session(&id2), Some(0));
        assert_eq!(app.tab_index_by_session(&id1), None);
    }

    #[cfg(unix)]
    #[test]
    fn jobs_panel_detects_finished_transitions_notices_and_expires_toasts() {
        use crate::core::code_mode::jobs::JobHandle;
        use crate::host::{Config, Home};
        use crate::protocol::{JobLifetime, Reply, Request};

        let temp = tempfile::tempdir().unwrap();
        let session_dir = temp.path().join("session");
        let workspace = temp.path().join("workspace");
        std::fs::create_dir_all(&workspace).unwrap();
        let mut handle = JobHandle::start(session_dir.join("jobs"), workspace).unwrap();
        let id = match handle.handle(
            Request::Spawn {
                program: "/bin/sh".into(),
                args: vec!["-c".into(), "sleep 0.3; exit 0".into()],
                timeout_s: 0,
                lifetime: JobLifetime::Turn,
            },
            None,
        ) {
            Reply::Spawned(id) => id,
            other => panic!("spawn failed: {other:?}"),
        };
        let mut app = App::new(
            Home::at(temp.path().join("home")),
            Config::default(),
            Vec::new(),
            std::sync::mpsc::channel().0,
            temp.path().to_path_buf(),
        );
        app.info = Some(ActiveInfo {
            session_id: "s".into(),
            title: "t".into(),
            name: None,
            role: None,
            cwd: temp.path().to_path_buf(),
            tool: "auto".into(),
            model: None,
            effort: None,
            context_window_override: None,
            dir: session_dir.clone(),
        });
        app.refresh_jobs_panel();
        assert_eq!(app.controller.jobs_running().len(), 1);
        assert_eq!(app.controller.jobs_running()[0].id, id);
        match handle.handle(
            Request::Await {
                id,
                timeout_ms: None,
            },
            None,
        ) {
            Reply::Collected { code, .. } => assert_eq!(code, 0),
            other => panic!("await failed: {other:?}"),
        }
        assert!(app.refresh_jobs_panel());
        assert!(app.controller.jobs_running().is_empty());
        assert_eq!(app.jobs_toasts.len(), 1);
        assert_eq!(app.jobs_toasts[0].job.id, id);
        let notice = app.notices.last().expect("finish notice").clone();
        assert!(
            notice.contains(&format!("j{id:04}")) && notice.contains("exited(0)"),
            "notice={notice}"
        );
        // Expire the toast.
        app.jobs_toasts[0].at =
            Instant::now() - JOB_TOAST_TTL - std::time::Duration::from_millis(10);
        assert!(app.refresh_jobs_panel());
        assert!(app.jobs_toasts.is_empty());
        handle.shutdown();
    }

    #[test]
    fn jobs_overlay_selects_requested_job() {
        let temp = tempfile::tempdir().unwrap();
        let session_dir = temp.path().join("session");
        let jobs = session_dir.join("jobs");
        std::fs::create_dir_all(&jobs).unwrap();
        for (id, state, code, finished) in [
            (1u64, "exited", Some(0i32), Some(4000u64)),
            (2, "running", None, None),
        ] {
            std::fs::write(
                jobs.join(format!("j{id:04}.json")),
                serde_json::json!({
                    "id": id,
                    "command": format!("cmd {id}"),
                    "lifetime": "session",
                    "state": state,
                    "exit_code": code,
                    "started_ms": 1000,
                    "finished_ms": finished,
                    "timeout_s": 0,
                    "pid": 100 + id,
                    "start_ticks": null,
                    "output": format!("j{id:04}.out")
                })
                .to_string(),
            )
            .unwrap();
        }
        let mut app = App::new(
            Home::at(temp.path().join("home")),
            Config::default(),
            Vec::new(),
            std::sync::mpsc::channel().0,
            temp.path().to_path_buf(),
        );
        app.info = Some(ActiveInfo {
            session_id: "s".into(),
            title: "t".into(),
            name: None,
            role: None,
            cwd: temp.path().to_path_buf(),
            tool: "auto".into(),
            model: None,
            effort: None,
            context_window_override: None,
            dir: session_dir,
        });
        app.open_jobs_overlay_select(Some(2)).unwrap();
        assert_eq!(
            app.jobs_overlay
                .as_ref()
                .unwrap()
                .selected_item()
                .unwrap()
                .label,
            "j0002 · cmd 2"
        );
        app.close_overlays();
        app.open_jobs_overlay_select(Some(1)).unwrap();
        assert_eq!(
            app.jobs_overlay
                .as_ref()
                .unwrap()
                .selected_item()
                .unwrap()
                .label,
            "j0001 · cmd 1"
        );
        app.close_overlays();
        app.open_jobs_overlay_select(None).unwrap();
        assert_eq!(app.jobs_overlay.as_ref().unwrap().selected, 0);
    }

    #[cfg(unix)]
    #[test]
    fn jobs_overlay_rebuilds_and_cancels_selected_running_job() {
        use crate::core::code_mode::jobs::{self, JobHandle};
        use crate::host::{Config, Home};
        use crate::protocol::{JobLifetime, Reply, Request};
        use std::time::Duration;

        let temp = tempfile::tempdir().unwrap();
        let session_dir = temp.path().join("session");
        let workspace = temp.path().join("workspace");
        std::fs::create_dir_all(&workspace).unwrap();
        let mut handle = JobHandle::start(session_dir.join("jobs"), workspace).unwrap();
        let id = match handle.handle(
            Request::Spawn {
                program: "/bin/sh".into(),
                args: vec!["-c".into(), "sleep 30".into()],
                timeout_s: 0,
                lifetime: JobLifetime::Session,
            },
            None,
        ) {
            Reply::Spawned(id) => id,
            other => panic!("spawn failed: {other:?}"),
        };
        let mut app = App::new(
            Home::at(temp.path().join("home")),
            Config::default(),
            Vec::new(),
            std::sync::mpsc::channel().0,
            temp.path().to_path_buf(),
        );
        app.info = Some(ActiveInfo {
            session_id: "s".into(),
            title: "t".into(),
            name: None,
            role: None,
            cwd: temp.path().to_path_buf(),
            tool: "auto".into(),
            model: None,
            effort: None,
            context_window_override: None,
            dir: session_dir.clone(),
        });
        app.controller
            .set_jobs_control_for_test(Some(handle.control()));
        app.open_jobs_overlay().unwrap();
        {
            let overlay = app.jobs_overlay.as_ref().unwrap();
            assert_eq!(overlay.items.len(), 1);
            assert!(overlay.items[0].label.contains(&format!("j{id:04}")));
            assert!(overlay.items[0].badge.starts_with('●'));
        }
        // Selection and filter survive a refresh.
        app.jobs_overlay.as_mut().unwrap().push_char('s');
        assert!(app.refresh_jobs_overlay());
        assert_eq!(app.jobs_overlay.as_ref().unwrap().query, "s");
        app.jobs_overlay.as_mut().unwrap().backspace();
        assert!(app.refresh_jobs_overlay());

        assert!(app.cancel_selected_job());
        let mut state = String::new();
        for _ in 0..60 {
            state = jobs::list_jobs(&session_dir)
                .first()
                .map(|job| job.state.to_string())
                .unwrap_or_default();
            if state == "cancelled" {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(state, "cancelled");
        app.refresh_jobs_overlay();
        assert!(
            app.jobs_overlay.as_ref().unwrap().items[0]
                .badge
                .contains("cancelled")
        );
        assert!(
            !app.cancel_selected_job(),
            "finished jobs cannot be cancelled"
        );
        handle.shutdown();
    }

    #[test]
    fn composer_history_seeds_from_session_user_messages() {
        let mut items = ItemList::default();
        items.push(Item::User {
            text: "first".into(),
            images: Vec::new(),
        });
        items.push(Item::User {
            text: "second".into(),
            images: Vec::new(),
        });
        items.push(Item::User {
            text: "second".into(),
            images: Vec::new(),
        });
        let mut history = Vec::new();
        seed_history(&mut history, &items);
        assert_eq!(history, ["first", "second"]);
    }

    #[test]
    fn slash_command_table_has_unique_names_and_aliases() {
        let mut seen = std::collections::HashSet::new();
        for command in SLASH_COMMANDS {
            assert!(
                seen.insert(command.name),
                "duplicate command name {}",
                command.name
            );
            for alias in command.aliases {
                assert!(seen.insert(*alias), "duplicate alias {alias}");
            }
        }
        assert_eq!(find_slash_command("LS").unwrap().name, "sessions");
        assert_eq!(find_slash_command("resume").unwrap().name, "sessions");
        assert_eq!(find_slash_command("delete").unwrap().name, "rm");
        assert_eq!(find_slash_command("search").unwrap().name, "find");
        for removed in ["archive", "unarchive", "queue", "say"] {
            assert!(
                find_slash_command(removed).is_none(),
                "/{removed} should be pruned"
            );
        }
    }

    #[test]
    fn slash_palette_ranks_prefix_matches_and_aliases() {
        let mut app = app();
        app.insert_char('/');
        let all: Vec<&str> = app
            .slash_palette()
            .unwrap()
            .into_iter()
            .map(|command| command.name)
            .collect();
        assert_eq!(all.first().copied(), Some("help"));
        assert_eq!(all.last().copied(), Some("quit"));

        app.clear_composer();
        app.insert_str("/mod");
        let matches = app.slash_palette().unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].name, "model");

        app.clear_composer();
        app.insert_str("/resume");
        let matches = app.slash_palette().unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].name, "sessions");

        app.clear_composer();
        app.insert_str("/re");
        let names: Vec<&str> = app
            .slash_palette()
            .unwrap()
            .into_iter()
            .map(|command| command.name)
            .collect();
        assert_eq!(
            names,
            ["rename", "restore", "refresh", "restart", "sessions"]
        );

        app.clear_composer();
        app.insert_str("/delete");
        let matches = app.slash_palette().unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].name, "rm");

        app.clear_composer();
        app.insert_str("/managed");
        let matches = app.slash_palette().unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].name, "jobs");
    }

    #[test]
    fn slash_palette_filters_and_hides_after_arguments() {
        let mut app = app();
        assert!(app.slash_palette().is_none());
        app.insert_char('/');
        let all = app.slash_palette().unwrap();
        assert_eq!(all.len(), SLASH_COMMANDS.len());
        app.insert_str("mod");
        let matches = app.slash_palette().unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].name, "model");
        app.clear_composer();
        app.insert_str("/run bash echo hi");
        assert!(app.slash_palette().is_none());
    }

    #[test]
    fn streaming_does_not_steal_scroll_when_user_scrolled_up() {
        let mut app = app();
        app.view.max_scroll = 100;
        app.view.auto_scroll = true;
        app.apply_event(AgentEvent::TextDelta {
            delta: "first".into(),
        });
        assert!(app.view.auto_scroll);
        app.scroll_up(10);
        assert!(!app.view.auto_scroll);
        app.apply_event(AgentEvent::TextDelta {
            delta: " more".into(),
        });
        assert!(
            !app.view.auto_scroll,
            "streaming must preserve a scrolled-up view"
        );
        app.scroll_down(100);
        assert!(app.view.auto_scroll);
        app.scroll_up(1);
        app.follow_bottom();
        assert!(app.view.auto_scroll);
    }

    #[test]
    fn delete_word_back_removes_whitespace_and_word() {
        let mut app = app();
        app.insert_str("hello world  ");
        app.delete_word_back();
        assert_eq!(app.composer_text(), "hello ");
        app.delete_word_back();
        assert_eq!(app.composer_text(), "");
        app.insert_str("abc");
        app.clear_composer();
        assert_eq!(app.composer_text(), "");
    }

    #[test]
    fn stats_overlay_builds_from_metrics_and_filters() {
        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path());
        let dir = temp.path().join("session-1");
        std::fs::create_dir_all(&dir).unwrap();
        let mut record = crate::core::metrics::TurnMetrics {
            version: 1,
            model: "fake-model".into(),
            status: "completed".into(),
            duration_ms: 1200,
            steps: 2,
            tools_enabled: vec!["bash".into()],
            tool_calls: vec![crate::core::metrics::ToolCallMetric {
                tool: "bash".into(),
                action: "eval".into(),
                status: 0,
                duration_ms: 40,
                description: "test run".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        crate::core::metrics::append_turn_metrics(&dir, &mut record).unwrap();
        let other = Session::create(
            &home,
            temp.path(),
            Some("other"),
            Some("bash"),
            Some("other-model"),
        )
        .unwrap();
        let other_dir = other.dir.clone();
        drop(other);
        let mut other_record = crate::core::metrics::TurnMetrics {
            version: 1,
            model: "other-model".into(),
            status: "completed".into(),
            duration_ms: 800,
            ..Default::default()
        };
        crate::core::metrics::append_turn_metrics(&other_dir, &mut other_record).unwrap();
        let (tx, _rx) = channel();
        let mut app = App::new(
            home,
            Config::default(),
            Vec::new(),
            tx,
            PathBuf::from("/tmp"),
        );
        app.info = Some(ActiveInfo {
            session_id: "session-1".into(),
            title: "test".into(),
            name: None,
            role: None,
            cwd: PathBuf::from("/tmp"),
            tool: "auto".into(),
            model: None,
            effort: None,
            context_window_override: None,
            dir,
        });
        app.open_stats_overlay().unwrap();
        let overlay = app.stats_overlay.as_ref().unwrap();
        assert_eq!(overlay.items.len(), 3, "all sessions + two single sessions");
        assert_eq!(overlay.items[0].label, "all sessions");
        assert!(
            overlay.items[0].detail.contains("sessions 2"),
            "all-sessions scope aggregates every session"
        );
        assert_eq!(overlay.items[0].section, "Scope");
        assert!(
            overlay
                .items
                .iter()
                .all(|item| !item.label.to_lowercase().contains("turn")),
            "stats must not expose a turn-level list"
        );
        assert!(
            overlay
                .items
                .iter()
                .all(|item| !item.detail.to_lowercase().contains("turn")),
            "stats detail is session-level"
        );
        assert_eq!(overlay.selected_item().unwrap().badge, "current");
        let detail = &overlay.selected_item().unwrap().detail;
        assert!(detail.contains("fake-model"));
        assert!(detail.contains("bash:eval"));
        assert!(!detail.contains("test run"));
        assert!(overlay.item_stats.iter().all(Option::is_some));
        let overlay = app.stats_overlay.as_mut().unwrap();
        overlay.push_char('z');
        overlay.push_char('z');
        overlay.push_char('z');
        assert!(overlay.selected_item().is_none());
        overlay.backspace();
        overlay.backspace();
        overlay.backspace();
        assert_eq!(overlay.filtered.len(), 3);
    }

    #[test]
    fn clear_context_empties_transcript_and_view() {
        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path());
        let session = Session::create(&home, temp.path(), None, Some("bash"), None).unwrap();
        let runtime =
            CodeModeRuntime::new(temp.path(), &session.dir, std::collections::BTreeMap::new())
                .unwrap();
        let peer = session.open_peer(&home).unwrap();
        let (tx, _rx) = channel();
        let mut app = App::new(
            home,
            Config::default(),
            Vec::new(),
            tx,
            temp.path().to_path_buf(),
        );
        app.install_session(
            Handle {
                session,
                runtime,
                peer,
            },
            true,
        )
        .unwrap();
        app.items.push(Item::User {
            text: "hello".into(),
            images: Vec::new(),
        });
        app.view.auto_scroll = false;
        app.clear_context().unwrap();
        assert!(app.items.is_empty());
        assert!(app.view.auto_scroll);
        let mut handle = app.controller.take_handle().unwrap();
        let transcript = handle.session.store.load().unwrap();
        assert!(transcript.items.is_empty());
        // A provider rollback after /clear must also land on the empty baseline.
        let restored = handle.session.store.restore_last_good().unwrap();
        assert!(
            restored.items.is_empty(),
            "rollback must not resurrect cleared context"
        );
        let journal = std::fs::read_to_string(handle.session.dir.join("journal.jsonl")).unwrap();
        assert!(journal.contains("context_cleared"));
    }

    #[test]
    fn reasoning_defaults_collapsed_and_toggles() {
        let mut app = app();
        let text = (1..=6)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        app.apply_event(AgentEvent::TurnStarted { started_at_ms: 0 });
        app.apply_event(AgentEvent::ReasoningDelta { delta: text });
        let expanded = |app: &App| match app.items.last() {
            Some(Item::Turn(turn)) => match &turn.work[0] {
                WorkItem::Reasoning { expanded, .. } => *expanded,
                _ => panic!("expected reasoning work item"),
            },
            _ => panic!("expected turn item"),
        };
        assert!(!expanded(&app));
        app.toggle_reasoning();
        assert!(expanded(&app));
        app.toggle_reasoning_item(0, 0);
        assert!(!expanded(&app));
        app.toggle_reasoning();
        assert!(expanded(&app));
    }

    #[test]
    fn thinking_blocks_stay_collapsed_by_default_after_toggle_cells() {
        let mut app = app();
        app.apply_event(AgentEvent::TurnStarted { started_at_ms: 0 });
        app.apply_event(AgentEvent::ReasoningDelta {
            delta: "one\ntwo\nthree".into(),
        });
        app.toggle_cells();
        let expanded = |app: &App| match app.items.last() {
            Some(Item::Turn(turn)) => turn
                .work
                .iter()
                .find_map(|work| match work {
                    WorkItem::Reasoning { expanded, .. } => Some(*expanded),
                    _ => None,
                })
                .unwrap(),
            _ => panic!("expected turn item"),
        };
        assert!(!expanded(&app), "Ctrl+O must not expand thinking blocks");
        assert!(!app.expand_all_reasoning);
        app.apply_event(AgentEvent::TurnFinished {
            status: "completed".into(),
        });
        app.apply_event(AgentEvent::TurnStarted { started_at_ms: 1 });
        app.apply_event(AgentEvent::ReasoningDelta {
            delta: "new\nthinking\nlines".into(),
        });
        assert!(!expanded(&app), "new thinking blocks default to collapsed");
    }

    #[test]
    fn queue_management_moves_removes_and_reorders() {
        let mut app = app();
        let queued = |id: u64, text: &str| QueuedMessage {
            id,
            text: text.into(),
            images: Vec::new(),
        };
        app.followups = vec![queued(1, "one"), queued(2, "two"), queued(3, "three")];
        let target = app.move_followup(2, -2);
        assert_eq!(target, 0);
        assert_eq!(
            app.followups
                .iter()
                .map(|item| item.text.as_str())
                .collect::<Vec<_>>(),
            vec!["three", "one", "two"]
        );
        let target = app.move_followup(0, 1);
        assert_eq!(target, 1);
        assert_eq!(
            app.followups
                .iter()
                .map(|item| item.text.as_str())
                .collect::<Vec<_>>(),
            vec!["one", "three", "two"]
        );
        assert_eq!(
            app.remove_followup(1).map(|item| item.text).as_deref(),
            Some("three")
        );
        assert_eq!(
            app.followups
                .iter()
                .map(|item| item.text.as_str())
                .collect::<Vec<_>>(),
            vec!["one", "two"]
        );
        assert!(app.remove_followup(99).is_none());
    }

    #[test]
    fn queued_event_removes_followup_and_shows_inline() {
        let mut app = app();
        app.apply_event(AgentEvent::TurnStarted { started_at_ms: 1 });
        app.followups = vec![QueuedMessage {
            id: 7,
            text: "queued".into(),
            images: Vec::new(),
        }];
        app.apply_event(AgentEvent::Queued {
            id: Some(7),
            text: "queued".into(),
            images: Vec::new(),
        });
        assert!(app.followups.is_empty());
        assert_eq!(app.items.len(), 2, "queued message + fresh live turn");
        assert!(matches!(
            &app.items[0],
            Item::User { text, .. } if text == "queued"
        ));
        assert!(matches!(&app.items[1], Item::Turn(turn) if turn.running));
    }

    #[test]
    fn steer_finalizes_block_shows_message_and_starts_new_live_turn() {
        let mut app = app();
        app.apply_event(AgentEvent::TurnStarted { started_at_ms: 0 });
        app.apply_event(AgentEvent::ToolStarted {
            call_id: "c1".into(),
            tool: "bash".into(),
            action: "eval".into(),
            description: "first step".into(),
            code: "echo one".into(),
            editing: Vec::new(),
        });
        app.apply_event(AgentEvent::ToolFinished {
            call_id: "c1".into(),
            tool: "bash".into(),
            action: "eval".into(),
            status: 0,
            duration_ms: 5,
            output_path: String::new(),
            output_preview: "one".into(),
            bindings: Vec::new(),
            table: None,
            conflict: false,
            edits: Vec::new(),
        });
        app.apply_event(AgentEvent::TextDelta {
            delta: "partial answer".into(),
        });
        app.apply_event(AgentEvent::Steer {
            text: "actually do B".into(),
            images: Vec::new(),
        });
        assert_eq!(
            app.items.len(),
            3,
            "worked prefix + user steer + new live block"
        );
        let Some(Item::Turn(old)) = app.items.get(0) else {
            panic!("expected worked prefix");
        };
        assert!(!old.running);
        assert!(old.show_worked_header);
        assert!(
            old.collapsed,
            "finished prefix collapses like a normal Worked block"
        );
        assert_eq!(old.calls, 1);
        assert_eq!(old.final_text, "partial answer");
        assert!(matches!(
            app.items.get(1),
            Some(Item::User { text, .. }) if text == "actually do B"
        ));
        let Some(Item::Turn(live)) = app.items.get(2) else {
            panic!("expected fresh live turn");
        };
        assert!(live.running && live.work.is_empty() && live.pending_text.is_empty());

        app.toggle_turn(0);
        let Some(Item::Turn(old)) = app.items.get(0) else {
            panic!("expected worked prefix");
        };
        assert!(!old.collapsed, "clicking worked prefix expands it");
        app.toggle_turn(2);
        let Some(Item::Turn(live)) = app.items.get(2) else {
            panic!("expected fresh live turn");
        };
        assert!(
            live.live_expanded,
            "clicking the new block expands live details"
        );

        app.apply_event(AgentEvent::TextDelta {
            delta: "next".into(),
        });
        app.apply_event(AgentEvent::TurnFinished {
            status: "completed".into(),
        });
        let Some(Item::Turn(live)) = app.items.get(2) else {
            panic!("expected fresh live turn");
        };
        assert!(!live.running);
        assert_eq!(live.final_text, "next");
        assert!(live.pending_text.is_empty());
        let Some(Item::Turn(old)) = app.items.get(0) else {
            panic!("expected worked prefix");
        };
        assert_eq!(old.calls, 1);
        assert_eq!(old.final_text, "partial answer");
    }

    #[test]
    fn consecutive_steers_do_not_leave_empty_worked_blocks() {
        let mut app = app();
        app.apply_event(AgentEvent::TurnStarted { started_at_ms: 0 });
        app.apply_event(AgentEvent::Steer {
            text: "first".into(),
            images: Vec::new(),
        });
        app.apply_event(AgentEvent::Steer {
            text: "second".into(),
            images: Vec::new(),
        });
        assert_eq!(app.items.len(), 3);
        assert!(matches!(&app.items[0], Item::User { text, .. } if text == "first"));
        assert!(matches!(&app.items[1], Item::User { text, .. } if text == "second"));
        assert!(matches!(&app.items[2], Item::Turn(turn) if turn.running));
    }

    #[test]
    fn peer_message_collapses_worked_and_continues_below_it() {
        let mut app = app();
        app.apply_event(AgentEvent::TurnStarted { started_at_ms: 0 });
        app.apply_event(AgentEvent::TextDelta {
            delta: "partial".into(),
        });
        crate::model::event::push_peer_message(&mut *app, "scout".into(), "ping".into());
        let len = app.items.len();
        assert!(len >= 3, "worked prefix + peer message + fresh live turn");
        let Some(Item::Turn(old_turn)) = app.items.get(len - 3) else {
            panic!("expected worked prefix before peer message");
        };
        assert!(!old_turn.running && old_turn.collapsed && old_turn.show_worked_header);
        assert!(matches!(
            app.items.get(len - 2),
            Some(Item::PeerMessage { from, text }) if from == "scout" && text == "ping"
        ));
        let Some(Item::Turn(live)) = app.items.get(len - 1) else {
            panic!("expected fresh live block");
        };
        assert!(live.running);
    }

    #[test]
    fn image_attachments_are_prepared_limited_and_cleared_with_composer() {
        let mut app = app();
        let png = base64::engine::general_purpose::STANDARD
            .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=")
            .unwrap();
        app.insert_str("describe this");
        app.attach_image("shot.png".into(), &png).unwrap();
        assert_eq!(app.composer.attachments.len(), 1);
        let summary = app.composer.attachments[0].summary();
        assert_eq!(summary.name, "shot.png");
        assert_eq!(summary.mime, "image/png");
        assert_eq!(summary.bytes, png.len() as u64);
        assert_eq!((summary.width, summary.height), (1, 1));
        for index in 1..images::MAX_IMAGES {
            app.attach_image(format!("shot-{index}.png"), &png).unwrap();
        }
        assert!(
            app.attach_image("overflow.png".into(), &png)
                .unwrap_err()
                .contains("at most 8 images")
        );
        assert!(app.attach_image("bad.png".into(), b"not an image").is_err());
        let before = app.composer.attachments.len();
        app.backspace();
        assert_eq!(app.composer.attachments.len(), before - 1);
        assert!(
            app.composer
                .attachments
                .iter()
                .all(|image| image.name != "shot-7.png"),
            "deleting an image token removes its attachment"
        );
        assert!(!app.composer_text().contains("[Image"));
        app.clear_composer();
        assert!(app.composer.attachments.is_empty());
        assert_eq!(app.composer_text(), "");
    }

    #[test]
    fn composer_image_tokens_are_ordered_and_atomic() {
        let png = base64::engine::general_purpose::STANDARD
            .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=")
            .unwrap();
        let mut first = app();
        first.insert_str("a ");
        first.attach_image("one.png".into(), &png).unwrap();
        first.insert_str(" b");
        first.attach_image("two.png".into(), &png).unwrap();
        assert_eq!(first.composer.attachments.len(), 2);
        let images = first.take_composer_images();
        assert_eq!(
            images
                .iter()
                .map(|image| image.name.as_str())
                .collect::<Vec<_>>(),
            vec!["one.png", "two.png"],
            "images follow token order in the composer"
        );
        assert!(first.composer.attachments.is_empty());
        assert!(
            !first.composer_text().contains("[Image"),
            "composer_text excludes inline image tokens"
        );
        let mut second = app();
        second.insert_str("hi ");
        second.attach_image("one.png".into(), &png).unwrap();
        second.backspace();
        assert!(
            second.composer.attachments.is_empty(),
            "backspace removes a token atomically"
        );
        assert_eq!(second.composer_text(), "hi ");
    }

    #[test]
    fn large_pasted_text_becomes_an_atomic_text_block() {
        let mut large = app();
        let big = (0..12)
            .map(|index| format!("line {index}: {}", "x".repeat(80)))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(large.insert_pasted_text(&big));
        assert_eq!(large.composer.text_blocks.len(), 1);
        assert!(
            large
                .composer
                .pieces
                .iter()
                .any(|piece| matches!(piece, ComposerPiece::TextBlock(_)))
        );
        assert_eq!(large.composer_text(), big);
        large.backspace();
        assert!(large.composer.text_blocks.is_empty());
        assert_eq!(large.composer_text(), "");

        let mut small = app();
        assert!(!small.insert_pasted_text("short pasted text"));
        assert!(small.composer.text_blocks.is_empty());
        assert_eq!(small.composer_text(), "short pasted text");
    }

    #[test]
    fn attached_files_become_atomic_path_tokens() {
        let mut app = app();
        let path = std::path::PathBuf::from("/tmp/data.csv");
        app.attach_file(path.clone());
        assert_eq!(app.composer.files.len(), 1);
        assert!(
            app.composer
                .pieces
                .iter()
                .any(|piece| matches!(piece, ComposerPiece::File(_)))
        );
        assert_eq!(app.composer_text(), path.display().to_string());
        app.backspace();
        assert!(app.composer.files.is_empty());
        assert_eq!(app.composer_text(), "");
    }

    #[test]
    fn input_history_recalls_previous_entries_and_draft() {
        let mut app = app();
        app.record_history("first prompt");
        app.record_history("second prompt");
        app.record_history("second prompt");
        assert_eq!(app.composer.history.len(), 2);
        app.set_composer_text("draft");
        app.history_prev();
        assert_eq!(app.composer_text(), "second prompt");
        app.history_prev();
        assert_eq!(app.composer_text(), "first prompt");
        app.history_prev();
        assert_eq!(app.composer_text(), "first prompt");
        app.history_next();
        assert_eq!(app.composer_text(), "second prompt");
        app.history_next();
        assert_eq!(app.composer_text(), "draft");
    }

    #[test]
    fn search_state_steps_through_matches_with_wrap() {
        let mut app = app();
        app.search_open("needle");
        assert_eq!(app.search.as_ref().unwrap().query, "needle");
        app.search.as_mut().unwrap().matches = vec![2, 5, 9];
        app.search_step(1);
        assert_eq!(app.search.as_ref().unwrap().selected, 1);
        app.search_step(1);
        assert_eq!(app.search.as_ref().unwrap().selected, 2);
        app.search_step(1);
        assert_eq!(app.search.as_ref().unwrap().selected, 0);
        app.search_step(-1);
        assert_eq!(app.search.as_ref().unwrap().selected, 2);
        app.search_backspace();
        assert_eq!(app.search.as_ref().unwrap().query, "needl");
        assert_eq!(app.search.as_ref().unwrap().selected, 0);
    }

    fn cells_of_turn(turn: &TurnView) -> Vec<&CellView> {
        turn.work
            .iter()
            .filter_map(|work| match work {
                WorkItem::Activity(activity) => Some(activity.cells.iter()),
                _ => None,
            })
            .flatten()
            .collect()
    }

    #[test]
    fn failed_and_conflicting_cells_auto_expand() {
        let mut app = app();
        app.apply_event(AgentEvent::TurnStarted { started_at_ms: 0 });
        app.apply_event(AgentEvent::ToolStarted {
            call_id: "c1".into(),
            tool: "bash".into(),
            action: "eval".into(),
            description: "ok".into(),
            code: "true".into(),
            editing: Vec::new(),
        });
        app.apply_event(AgentEvent::ToolFinished {
            call_id: "c1".into(),
            tool: "bash".into(),
            action: "eval".into(),
            status: 0,
            duration_ms: 1,
            output_path: String::new(),
            output_preview: String::new(),
            bindings: Vec::new(),
            table: None,
            conflict: false,
            edits: Vec::new(),
        });
        app.apply_event(AgentEvent::ToolStarted {
            call_id: "c2".into(),
            tool: "bash".into(),
            action: "eval".into(),
            description: "bad".into(),
            code: "false".into(),
            editing: Vec::new(),
        });
        app.apply_event(AgentEvent::ToolFinished {
            call_id: "c2".into(),
            tool: "bash".into(),
            action: "eval".into(),
            status: 1,
            duration_ms: 1,
            output_path: String::new(),
            output_preview: "boom".into(),
            bindings: Vec::new(),
            table: None,
            conflict: false,
            edits: Vec::new(),
        });
        app.apply_event(AgentEvent::TurnFinished {
            status: "completed".into(),
        });
        let turn = match app.items.last() {
            Some(Item::Turn(turn)) => turn,
            other => panic!("expected turn, got {other:?}"),
        };
        let cells = cells_of_turn(turn);
        assert_eq!(cells.len(), 2);
        assert!(!cells[0].expanded);
        assert!(cells[1].expanded);
        assert!(!turn.collapsed, "failed turn must stay expanded");
        let activity = match &turn.work[0] {
            WorkItem::Activity(activity) => activity,
            _ => panic!("expected activity"),
        };
        assert!(activity.expanded);
    }

    #[test]
    fn conflict_guidance_is_hidden_from_the_transcript_ui() {
        let guidance = "[conflict] Changed on disk since you last saw them: src/tui/state/mod.rs. Re-read before editing.";
        assert_eq!(conflict_ui_output(guidance), "");
        let with_diff = format!("{guidance}\n@@ -1 +1 @@\n-old\n+new");
        assert_eq!(conflict_ui_output(&with_diff), "@@ -1 +1 @@\n-old\n+new");
        assert_eq!(
            conflict_ui_alert(guidance),
            "edit conflict: src/tui/state/mod.rs"
        );
        assert!(
            !conflict_ui_alert(
                "[peer conflict] Peer a also changed x.rs. Re-read the current file."
            )
            .contains("Re-read")
        );

        let mut app = app();
        app.apply_event(AgentEvent::TurnStarted { started_at_ms: 0 });
        app.apply_event(AgentEvent::ToolStarted {
            call_id: "c1".into(),
            tool: "javascript".into(),
            action: "eval".into(),
            description: "edit".into(),
            code: "edit()".into(),
            editing: vec!["src/tui/state/mod.rs".into()],
        });
        app.apply_event(AgentEvent::ToolFinished {
            call_id: "c1".into(),
            tool: "javascript".into(),
            action: "eval".into(),
            status: 1,
            duration_ms: 0,
            output_path: String::new(),
            output_preview: guidance.into(),
            bindings: Vec::new(),
            table: None,
            conflict: true,
            edits: Vec::new(),
        });
        app.apply_event(AgentEvent::TurnFinished {
            status: "completed".into(),
        });
        let turn = match app.items.last() {
            Some(Item::Turn(turn)) => turn,
            other => panic!("expected turn, got {other:?}"),
        };
        let cells = cells_of_turn(turn);
        assert!(cells[0].conflict);
        assert!(
            !cells[0].output.contains("Re-read") && !cells[0].output.contains("Changed on disk"),
            "conflict guidance must not be rendered in the tool cell: {:?}",
            cells[0].output
        );

        let before = app.items.len();
        app.apply_event(AgentEvent::PeerConflict {
            message: guidance.into(),
        });
        assert_eq!(
            app.items.len(),
            before,
            "conflict guidance must not become a transcript item"
        );
        assert!(
            app.controller
                .peer_alerts()
                .iter()
                .all(|alert| !alert.contains("Re-read before editing.")),
            "conflict alerts must not expose retry instructions"
        );
        assert!(
            app.controller
                .peer_alerts()
                .iter()
                .any(|alert| alert == "edit conflict: src/tui/state/mod.rs")
        );
    }

    #[test]
    fn running_turn_toggles_compact_live_view() {
        let mut app = app();
        app.apply_event(AgentEvent::TurnStarted { started_at_ms: 0 });
        app.apply_event(AgentEvent::ToolStarted {
            call_id: "c1".into(),
            tool: "bash".into(),
            action: "eval".into(),
            description: "work".into(),
            code: "echo hi".into(),
            editing: Vec::new(),
        });
        let live_expanded = |app: &App| match app.items.last() {
            Some(Item::Turn(turn)) => turn.live_expanded,
            _ => panic!("expected turn"),
        };
        assert!(!live_expanded(&app), "compact live view is the default");
        app.toggle_turn(0);
        assert!(live_expanded(&app), "click expands into the detailed style");
        app.toggle_turn(0);
        assert!(!live_expanded(&app));
        app.apply_event(AgentEvent::TurnFinished {
            status: "completed".into(),
        });
        app.toggle_turn(0);
        assert!(matches!(
            app.items.last(),
            Some(Item::Turn(turn)) if !turn.collapsed && !turn.live_expanded
        ));
    }

    #[test]
    fn activity_groups_commands_inspect_and_edits_and_toggles() {
        let mut app = app();
        app.apply_event(AgentEvent::TurnStarted { started_at_ms: 0 });
        let finish =
            |app: &mut App, id: &str, action: &str, editing: Vec<String>, edits: Vec<FileEdit>| {
                app.apply_event(AgentEvent::ToolStarted {
                    call_id: id.into(),
                    tool: "bash".into(),
                    action: action.into(),
                    description: String::new(),
                    code: format!("echo {id}"),
                    editing,
                });
                app.apply_event(AgentEvent::ToolFinished {
                    call_id: id.into(),
                    tool: "bash".into(),
                    action: action.into(),
                    status: 0,
                    duration_ms: 10,
                    output_path: String::new(),
                    output_preview: "ok".into(),
                    bindings: Vec::new(),
                    table: None,
                    conflict: false,
                    edits,
                });
            };
        finish(&mut app, "c0", "eval", Vec::new(), Vec::new());
        finish(&mut app, "c1", "eval", Vec::new(), Vec::new());
        finish(&mut app, "c2", "inspect", Vec::new(), Vec::new());
        finish(&mut app, "c3", "inspect", Vec::new(), Vec::new());
        finish(
            &mut app,
            "c4",
            "eval",
            vec!["src/a.rs".into()],
            vec![FileEdit {
                path: "src/a.rs".into(),
                status: "modified".into(),
                added: 2,
                removed: 1,
                diff: "@@ -1 +1 @@\n-old\n+new".into(),
            }],
        );
        let turn = match app.items.last() {
            Some(Item::Turn(turn)) => turn,
            _ => panic!("expected turn"),
        };
        let kinds: Vec<ActivityKind> = turn
            .work
            .iter()
            .filter_map(|work| match work {
                WorkItem::Activity(activity) => Some(activity.kind),
                _ => None,
            })
            .collect();
        assert_eq!(
            kinds,
            vec![
                ActivityKind::Commands,
                ActivityKind::Explore,
                ActivityKind::Edits
            ]
        );
        assert_eq!(turn.calls, 5);
        assert_eq!(turn.files.len(), 1);
        app.toggle_activity("c0");
        let turn = match app.items.last() {
            Some(Item::Turn(turn)) => turn,
            _ => panic!(),
        };
        match &turn.work[0] {
            WorkItem::Activity(activity) => assert!(!activity.expanded),
            _ => panic!(),
        }
        app.toggle_activity("c0");
        app.toggle_cell("c1");
        let turn = match app.items.last() {
            Some(Item::Turn(turn)) => turn,
            _ => panic!(),
        };
        let cells = cells_of_turn(turn);
        assert!(cells[1].expanded);
        app.toggle_cells();
        let turn = match app.items.last() {
            Some(Item::Turn(turn)) => turn,
            _ => panic!(),
        };
        match &turn.work[0] {
            WorkItem::Activity(activity) => assert!(!activity.expanded),
            _ => panic!(),
        }
        app.toggle_cells();
        let turn = match app.items.last() {
            Some(Item::Turn(turn)) => turn,
            _ => panic!(),
        };
        match &turn.work[0] {
            WorkItem::Activity(activity) => assert!(activity.expanded),
            _ => panic!(),
        }
    }

    #[test]
    fn streaming_delta_only_stamps_the_active_turn() {
        let mut app = app();
        app.items.push(Item::User {
            text: "earlier".into(),
            images: Vec::new(),
        });
        app.apply_event(AgentEvent::TurnStarted { started_at_ms: 0 });
        let active_index = app.items.len() - 1;
        let cold_stamp = app.items.stamp(0);
        let active_stamp = app.items.stamp(active_index);
        app.apply_event(AgentEvent::TextDelta {
            delta: "hello".into(),
        });
        assert_eq!(app.items.stamp(0), cold_stamp, "earlier items stay valid");
        assert_ne!(
            app.items.stamp(active_index),
            active_stamp,
            "active turn is re-rendered for the new text"
        );
        app.apply_event(AgentEvent::ReasoningDelta {
            delta: "thinking".into(),
        });
        assert_eq!(app.items.stamp(0), cold_stamp);
    }

    #[test]
    fn turn_finished_builds_edit_summary_and_turn_summary() {
        let mut app = app();
        app.apply_event(AgentEvent::TurnStarted { started_at_ms: 0 });
        app.apply_event(AgentEvent::TextDelta {
            delta: "plan".into(),
        });
        let edits_one = vec![FileEdit {
            path: "src/a.rs".into(),
            status: "modified".into(),
            added: 2,
            removed: 1,
            diff: "@@ -1 +1 @@\n-old\n+new".into(),
        }];
        app.apply_event(AgentEvent::ToolStarted {
            call_id: "c1".into(),
            tool: "bash".into(),
            action: "eval".into(),
            description: "edit a".into(),
            code: "echo".into(),
            editing: vec!["src/a.rs".into()],
        });
        app.apply_event(AgentEvent::ToolFinished {
            call_id: "c1".into(),
            tool: "bash".into(),
            action: "eval".into(),
            status: 0,
            duration_ms: 5,
            output_path: String::new(),
            output_preview: "ok".into(),
            bindings: Vec::new(),
            table: None,
            conflict: false,
            edits: edits_one,
        });
        app.apply_event(AgentEvent::ToolStarted {
            call_id: "c2".into(),
            tool: "bash".into(),
            action: "eval".into(),
            description: "edit a again".into(),
            code: "echo".into(),
            editing: vec!["src/a.rs".into()],
        });
        app.apply_event(AgentEvent::ToolFinished {
            call_id: "c2".into(),
            tool: "bash".into(),
            action: "eval".into(),
            status: 0,
            duration_ms: 5,
            output_path: String::new(),
            output_preview: "ok".into(),
            bindings: Vec::new(),
            table: None,
            conflict: false,
            edits: vec![FileEdit {
                path: "src/a.rs".into(),
                status: "modified".into(),
                added: 1,
                removed: 0,
                diff: "@@ -3 +3 @@\n+more".into(),
            }],
        });
        app.apply_event(AgentEvent::TextDelta {
            delta: "done".into(),
        });
        app.apply_event(AgentEvent::TextDelta {
            delta: " final".into(),
        });
        app.apply_event(AgentEvent::TurnFinished {
            status: "completed".into(),
        });
        let turn = match app.items.last().unwrap() {
            Item::Turn(turn) => turn,
            other => panic!("expected turn, got {other:?}"),
        };
        assert!(matches!(&turn.work[0], WorkItem::Narration(text) if text == "plan"));
        assert_eq!(turn.final_text, "done final");
        assert!(turn.collapsed);
        assert_eq!(turn.calls, 2);
        assert_eq!(turn.probes, 0);
        assert_eq!(turn.failures, 0);
        assert_eq!(turn.files.len(), 1);
        assert_eq!(turn.files[0].path, "src/a.rs");
        assert_eq!((turn.files[0].added, turn.files[0].removed), (3, 1));
        assert_eq!((turn.lines_added, turn.lines_removed), (3, 1));
        let edit_activity = turn
            .work
            .iter()
            .find_map(|work| match work {
                WorkItem::Activity(activity) if activity.kind == ActivityKind::Edits => {
                    Some(activity)
                }
                _ => None,
            })
            .expect("edit activity");
        assert_eq!(edit_activity.cells.len(), 2);
        assert_eq!(edit_activity.cells[0].editing, vec!["src/a.rs".to_string()]);
        assert_eq!(edit_activity.cells[0].edits.len(), 1);
        app.toggle_turn(0);
        assert!(matches!(app.items.last(), Some(Item::Turn(turn)) if !turn.collapsed));
        app.toggle_turn(0);
        assert!(matches!(app.items.last(), Some(Item::Turn(turn)) if turn.collapsed));
    }

    #[test]
    fn inspect_tool_finished_ignores_edits() {
        let mut app = app();
        app.apply_event(AgentEvent::TurnStarted { started_at_ms: 0 });
        app.apply_event(AgentEvent::ToolStarted {
            call_id: "c1".into(),
            tool: "bash".into(),
            action: "inspect".into(),
            description: "read repo".into(),
            code: "ls -la".into(),
            editing: Vec::new(),
        });
        app.apply_event(AgentEvent::ToolFinished {
            call_id: "c1".into(),
            tool: "bash".into(),
            action: "inspect".into(),
            status: 1,
            duration_ms: 39,
            output_path: String::new(),
            output_preview: "--- ls ---\n-rw-r--r-- file\n".into(),
            bindings: Vec::new(),
            table: None,
            conflict: false,
            edits: vec![FileEdit {
                path: "ls ---".into(),
                status: "modified".into(),
                added: 0,
                removed: 1,
                diff: "-rw-r--r-- file".into(),
            }],
        });
        let turn = match app.items.last().unwrap() {
            Item::Turn(turn) => turn,
            other => panic!("expected turn, got {other:?}"),
        };
        assert!(turn.files.is_empty());
        assert_eq!((turn.lines_added, turn.lines_removed), (0, 0));
        let cells = cells_of_turn(turn);
        assert_eq!(cells.len(), 1);
        assert!(cells[0].edits.is_empty());
    }

    #[test]
    fn history_restores_file_edits_from_sidecar() {
        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path());
        let session = Session::create(&home, temp.path(), None, Some("bash"), None).unwrap();
        let transcript = serde_json::json!({
            "version": 1,
            "items": [
                {"type":"message","role":"user","content":"edit a"},
                {
                    "type":"function_call",
                    "call_id":"c1",
                    "name":"bash",
                    "arguments":"{\"action\":\"eval\",\"description\":\"edit\",\"code\":\"echo\",\"editing\":[\"a.rs\"]}"
                },
                {"type":"function_call_output","call_id":"c1","output":"done"}
            ]
        });
        std::fs::write(
            session.dir.join("transcript.json"),
            serde_json::to_vec_pretty(&transcript).unwrap(),
        )
        .unwrap();
        let edit = FileEdit {
            path: "a.rs".into(),
            status: "modified".into(),
            added: 2,
            removed: 1,
            diff: "@@ -1 +1 @@\n-old\n+new".into(),
        };
        crate::core::edits::record_session_edits(&session.dir, "c1", std::slice::from_ref(&edit))
            .unwrap();
        let items = history_from_session(&session);
        let turn = items
            .iter()
            .find_map(|item| match item {
                Item::Turn(turn) => Some(turn),
                _ => None,
            })
            .expect("restored turn");
        let cell = cells_of_turn(turn)
            .into_iter()
            .next()
            .expect("restored cell");
        assert_eq!(cell.editing, vec!["a.rs".to_string()]);
        assert_eq!(cell.edits, vec![edit]);
        assert_eq!(turn.calls, 1);
        assert_eq!(turn.files.len(), 1);
        assert!(turn.collapsed);
    }

    #[test]
    fn history_restores_thinking_blocks_and_places_them_in_work_trace() {
        use crate::core::thinking::{ThinkingBlock, record_turn_thinking};
        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path());
        let session = Session::create(&home, temp.path(), None, Some("bash"), None).unwrap();
        let transcript = serde_json::json!({
            "version": 1,
            "items": [
                {"type":"message","role":"user","content":"do it"},
                {"type":"message","role":"assistant","content":[{"type":"output_text","text":"plan"}]},
                {"type":"function_call","call_id":"c1","name":"bash","arguments":"{\"action\":\"eval\",\"code\":\"echo\"}"},
                {"type":"function_call_output","call_id":"c1","output":"ok"},
                {"type":"message","role":"assistant","content":[{"type":"output_text","text":"done"}]}
            ]
        });
        std::fs::write(
            session.dir.join("transcript.json"),
            serde_json::to_vec_pretty(&transcript).unwrap(),
        )
        .unwrap();
        let record = crate::core::metrics::TurnMetrics {
            turn: 1,
            started_at_ms: 12345,
            duration_ms: 1000,
            status: "completed".into(),
            ..Default::default()
        };
        let mut record = record;
        crate::core::metrics::append_turn_metrics(&session.dir, &mut record).unwrap();
        record_turn_thinking(
            &session.dir,
            12345,
            &[ThinkingBlock {
                after_calls: 0,
                text: "deep thoughts".into(),
            }],
        )
        .unwrap();
        let items = history_from_session(&session);
        let turn = items
            .iter()
            .find_map(|item| match item {
                Item::Turn(turn) => Some(turn),
                _ => None,
            })
            .expect("restored turn");
        assert_eq!(turn.final_text, "done");
        assert!(
            matches!(&turn.work[0], WorkItem::Reasoning { text, .. } if text == "deep thoughts")
        );
        assert!(matches!(&turn.work[1], WorkItem::Narration(text) if text == "plan"));
        let cells = cells_of_turn(turn);
        assert_eq!(cells.len(), 1);
    }

    #[test]
    fn token_rate_is_zero_while_waiting_and_counts_only_in_flight_stream() {
        use std::time::Duration;

        let mut tracker = TokenRateTracker::default();
        let start = Instant::now();
        assert_eq!(tracker.tokens_per_sec(start), 0.0);

        tracker.begin_request(start);
        assert_eq!(
            tracker.tokens_per_sec(start + Duration::from_secs(2)),
            0.0,
            "waiting for the first token reports zero"
        );

        tracker.add_delta(&"a".repeat(40), start + Duration::from_secs(1));
        assert_eq!(tracker.live_tokens(), 10);
        let rate = tracker.tokens_per_sec(start + Duration::from_secs(3));
        assert!((rate - 10.0 / 3.0).abs() < 1e-9, "rate={rate}");

        tracker.add_delta("你好", start + Duration::from_secs(3));
        assert_eq!(tracker.live_tokens(), 12);

        tracker.end_request();
        assert_eq!(tracker.live_tokens(), 0);
        assert_eq!(
            tracker.tokens_per_sec(start + Duration::from_secs(10)),
            0.0,
            "running tools or waiting between requests reports zero"
        );

        let next = start + Duration::from_secs(20);
        tracker.begin_request(next);
        tracker.add_delta(&"b".repeat(8), next + Duration::from_secs(1));
        let rate = tracker.tokens_per_sec(next + Duration::from_secs(2));
        assert!((rate - 1.0).abs() < 1e-9, "rate={rate}");
    }

    #[test]
    fn new_turn_clears_stale_usage_and_live_rate() {
        let mut app = app();
        app.output_tokens = 512;
        app.input_tokens = 1000;
        app.cached_tokens = 800;
        app.apply_event(AgentEvent::TurnStarted { started_at_ms: 0 });
        assert_eq!(app.output_tokens, 0);
        assert_eq!(app.input_tokens, 0);
        assert_eq!(app.cached_tokens, 0);
        assert_eq!(app.live_output_tokens(), 0);

        app.apply_event(AgentEvent::TextDelta {
            delta: "abcdefgh".into(),
        });
        assert_eq!(app.live_output_tokens(), 2);
        app.apply_event(AgentEvent::UsageUpdated {
            usage: crate::core::usage::Usage {
                input_tokens: 5,
                output_tokens: 40,
                cached_tokens: 1,
            },
            context_tokens: 5,
            context_window: Some(100),
            cost_usd: None,
        });
        assert_eq!(app.output_tokens, 40);
        assert_eq!(app.live_output_tokens(), 40);
        assert_eq!(app.token_rate.live_tokens(), 0);
        assert_eq!(app.token_rate.tokens_per_sec(Instant::now()), 0.0);
    }

    #[test]
    fn slash_completion_keeps_args_space_only_when_needed() {
        let mut app = app();
        app.insert_str("/mod");
        let model = app
            .slash_palette()
            .unwrap()
            .into_iter()
            .find(|command| command.name == "model")
            .unwrap();
        app.complete_slash_command(model);
        assert_eq!(app.composer_text(), "/model");
        let run = SLASH_COMMANDS
            .iter()
            .find(|command| command.name == "run")
            .unwrap();
        app.complete_slash_command(run);
        assert_eq!(app.composer_text(), "/run ");
        assert!(app.slash_palette().is_none());
        let resume = super::find_slash_command("resume").unwrap();
        assert_eq!(resume.name, "sessions");
        assert!(!resume.takes_arg);
    }

    #[test]
    fn model_and_effort_selections_persist_as_defaults() {
        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path());
        let session = Session::create(&home, temp.path(), None, Some("bash"), None).unwrap();
        let runtime =
            CodeModeRuntime::new(temp.path(), &session.dir, std::collections::BTreeMap::new())
                .unwrap();
        let peer = session.open_peer(&home).unwrap();
        let (tx, _rx) = channel();
        let mut app = App::new(
            home.clone(),
            Config::default(),
            Vec::new(),
            tx,
            temp.path().to_path_buf(),
        );
        app.install_session(
            Handle {
                session,
                runtime,
                peer,
            },
            true,
        )
        .unwrap();
        app.apply_picker_value(PickerKind::Model, "provider/model-x")
            .unwrap();
        app.apply_picker_value(PickerKind::Effort, "high").unwrap();
        let saved = Config::load(&home).unwrap();
        assert_eq!(saved.default_model.as_deref(), Some("provider/model-x"));
        assert_eq!(saved.reasoning_effort.as_deref(), Some("high"));
        assert_eq!(app.current_model().as_deref(), Some("provider/model-x"));
        assert_eq!(app.current_effort().as_deref(), Some("high"));

        app.apply_picker_value(PickerKind::Effort, "").unwrap();
        let saved = Config::load(&home).unwrap();
        assert_eq!(saved.reasoning_effort, None);
    }
}

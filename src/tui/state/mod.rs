use crate::core::agent::{AgentEvent, TurnOutcome};
use crate::core::cancel::CancelToken;
use crate::core::code_mode::CodeModeRuntime;
use crate::core::context::{self, ContextFile};
use crate::core::edits::{
    FileEdit, edit_totals, merge_file_edits, parse_diff_edits, read_session_edits,
};
use crate::core::images::{self, ImageSummary, PreparedImage};
use crate::core::metrics::{StatsSummary, aggregate, format_duration, read_session_metrics};
use crate::core::provider::ModelInfo;
use crate::core::session::TranscriptStore;
use crate::core::steer::{SteerMessage, SteerQueue};
use crate::core::thinking::{ThinkingBlock, read_session_thinking};
use crate::host::{Config, Home, Session, SessionMeta};
use crate::peering::{MemberInfo, Message, PeerSession, peers_root, read_inbox, read_members_in};
use base64::Engine as _;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui_image::picker::Picker as ImagePicker;
use ratatui_image::protocol::StatefulProtocol as ImageProtocol;
use std::collections::BTreeSet;
use std::hash::{Hash, Hasher};
use std::ops::{Deref, DerefMut};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::Instant;

mod adapter;

use self::adapter::*;

pub struct Handle {
    pub session: Session,
    pub runtime: CodeModeRuntime,
    pub peer: Option<PeerSession>,
}

pub enum TuiMessage {
    Agent(AgentEvent),
    Done {
        handle: Box<Handle>,
        result: Result<TurnOutcome, String>,
    },
    UserCell {
        handle: Box<Handle>,
        cell: Box<CellView>,
    },
    UpdateAvailable {
        version: String,
    },
}

#[derive(Clone, Debug)]
pub struct CellView {
    pub call_id: String,
    pub tool: String,
    pub action: String,
    pub description: String,
    pub code: String,
    pub editing: Vec<String>,
    pub edits: Vec<FileEdit>,
    pub running: bool,
    pub status: i32,
    pub output: String,
    pub output_path: String,
    pub duration_ms: u64,
    pub bindings: Vec<crate::protocol::Binding>,
    pub table: Option<crate::protocol::TablePreview>,
    pub conflict: bool,
    pub expanded: bool,
    pub output_expanded: bool,
    pub expanded_diffs: BTreeSet<String>,
}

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
    pub spinner: &'static str,
}

pub struct SearchState {
    pub query: String,
    pub matches: Vec<usize>,
    pub selected: usize,
    pub pending_scroll: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayKind {
    Peers,
    Stats,
    Help,
}

#[derive(Clone, Debug, Default)]
pub struct OverlayItem {
    pub section: &'static str,
    pub label: String,
    pub detail: String,
    pub badge: String,
    pub summary: String,
    pub timestamp_ms: Option<u64>,
    pub peer_online: Option<bool>,
}

pub struct ListOverlay {
    pub kind: OverlayKind,
    pub query: String,
    pub items: Vec<OverlayItem>,
    pub filtered: Vec<usize>,
    pub selected: usize,
    pub stats: Option<StatsSummary>,
    pub item_stats: Vec<Option<StatsSummary>>,
    pub detail_scroll: usize,
}

impl ListOverlay {
    pub fn new(kind: OverlayKind, items: Vec<OverlayItem>) -> Self {
        let mut overlay = Self {
            kind,
            query: String::new(),
            items,
            filtered: Vec::new(),
            selected: 0,
            stats: None,
            item_stats: Vec::new(),
            detail_scroll: 0,
        };
        overlay.refilter();
        overlay
    }

    pub fn refilter(&mut self) {
        let needle = self.query.trim().to_lowercase();
        self.filtered = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                needle.is_empty()
                    || item.section.to_lowercase().contains(&needle)
                    || item.label.to_lowercase().contains(&needle)
                    || item.detail.to_lowercase().contains(&needle)
                    || item.badge.to_lowercase().contains(&needle)
                    || item.summary.to_lowercase().contains(&needle)
            })
            .map(|(index, _)| index)
            .collect();
        self.selected = if self.filtered.is_empty() {
            0
        } else if self.query.is_empty() {
            self.selected.min(self.filtered.len() - 1)
        } else {
            0
        };
        self.detail_scroll = 0;
    }

    pub fn push_char(&mut self, ch: char) {
        if self.query.chars().count() < 128 {
            self.query.push(ch);
            self.refilter();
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
        self.detail_scroll = 0;
    }

    pub fn select_first(&mut self) {
        self.selected = 0;
        self.detail_scroll = 0;
    }

    pub fn select_last(&mut self) {
        self.selected = self.filtered.len().saturating_sub(1);
        self.detail_scroll = 0;
    }

    pub fn selected_item(&self) -> Option<&OverlayItem> {
        self.filtered
            .get(self.selected)
            .and_then(|&index| self.items.get(index))
    }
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

    pub fn preview(&self) -> String {
        let first = self.text.lines().next().unwrap_or("").trim();
        let mut preview: String = first.chars().take(72).collect();
        if !self.images.is_empty() {
            let marker = format!(
                "[{} image{}]",
                self.images.len(),
                if self.images.len() == 1 { "" } else { "s" }
            );
            preview = if preview.is_empty() {
                marker
            } else {
                format!("{marker} {preview}")
            };
        }
        preview
    }

    pub fn detail(&self) -> String {
        if self.images.is_empty() {
            return self.text.clone();
        }
        let names = self
            .images
            .iter()
            .map(|image| image.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        format!("images: {names}\n{}", self.text)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityKind {
    Explore,
    Commands,
    Edits,
    Notebook,
}

#[derive(Clone, Debug)]
pub struct ActivityView {
    pub id: String,
    pub kind: ActivityKind,
    pub cells: Vec<CellView>,
    pub expanded: bool,
}

#[derive(Clone, Debug)]
pub enum WorkItem {
    Narration(String),
    Reasoning {
        text: String,
        expanded: bool,
    },
    Steer {
        text: String,
        images: Vec<ImageSummary>,
    },
    Activity(ActivityView),
}

#[derive(Clone, Debug)]
pub struct TurnView {
    pub started_at_ms: i64,
    pub duration_ms: u64,
    pub calls: usize,
    pub probes: usize,
    pub failures: usize,
    pub files: Vec<FileEdit>,
    pub lines_added: usize,
    pub lines_removed: usize,
    pub work: Vec<WorkItem>,
    pub pending_text: String,
    pub final_text: String,
    pub collapsed: bool,
    pub running: bool,
}

pub fn activity_kind(cell: &CellView) -> ActivityKind {
    if !cell.edits.is_empty() || !cell.editing.is_empty() {
        ActivityKind::Edits
    } else if matches!(cell.action.as_str(), "stack" | "pop" | "help") {
        ActivityKind::Notebook
    } else if cell.action == "inspect" {
        ActivityKind::Explore
    } else {
        ActivityKind::Commands
    }
}

pub fn push_cell_to_work(work: &mut Vec<WorkItem>, cell: CellView) {
    let kind = activity_kind(&cell);
    if let Some(WorkItem::Activity(activity)) = work.last_mut()
        && activity.kind == kind
    {
        activity.cells.push(cell);
        return;
    }
    let id = cell.call_id.clone();
    work.push(WorkItem::Activity(ActivityView {
        id,
        kind,
        cells: vec![cell],
        expanded: true,
    }));
}

impl TurnView {
    pub fn new(started_at_ms: i64, expand_reasoning: bool) -> Self {
        let _ = expand_reasoning;
        Self {
            started_at_ms,
            duration_ms: 0,
            calls: 0,
            probes: 0,
            failures: 0,
            files: Vec::new(),
            lines_added: 0,
            lines_removed: 0,
            work: Vec::new(),
            pending_text: String::new(),
            final_text: String::new(),
            collapsed: false,
            running: true,
        }
    }

    pub fn flush_narration(&mut self) {
        let text = std::mem::take(&mut self.pending_text);
        if !text.trim().is_empty() {
            self.work.push(WorkItem::Narration(text));
        }
    }

    pub fn push_cell(&mut self, cell: CellView) {
        push_cell_to_work(&mut self.work, cell);
    }

    pub fn cell_mut(&mut self, call_id: &str) -> Option<&mut CellView> {
        for item in self.work.iter_mut().rev() {
            if let WorkItem::Activity(activity) = item {
                if let Some(cell) = activity
                    .cells
                    .iter_mut()
                    .rev()
                    .find(|cell| cell.call_id == call_id)
                {
                    return Some(cell);
                }
            }
        }
        None
    }

    pub fn recompute_stats(&mut self) {
        let mut calls = 0usize;
        let mut probes = 0usize;
        let mut failures = 0usize;
        let mut edits: Vec<FileEdit> = Vec::new();
        for item in &self.work {
            if let WorkItem::Activity(activity) = item {
                for cell in &activity.cells {
                    calls += 1;
                    if cell.action == "inspect" {
                        probes += 1;
                    }
                    if !cell.running && (cell.status != 0 || cell.conflict) {
                        failures += 1;
                    }
                    edits.extend(cell.edits.iter().cloned());
                }
            }
        }
        self.files = merge_file_edits(edits.iter());
        let (added, removed) = edit_totals(&self.files);
        self.lines_added = added;
        self.lines_removed = removed;
        self.calls = calls;
        self.probes = probes;
        self.failures = failures;
    }

    pub fn finish(&mut self, status: &str, duration_ms: u64) {
        if self.final_text.is_empty() && !self.pending_text.trim().is_empty() {
            self.final_text = std::mem::take(&mut self.pending_text);
        }
        self.pending_text.clear();
        self.recompute_stats();
        self.duration_ms = duration_ms;
        self.running = false;
        let failed = self.failures > 0 || status == "error";
        self.collapsed = !failed && status == "completed";
    }
}

#[derive(Clone, Debug)]
pub enum Item {
    User {
        text: String,
        images: Vec<ImageSummary>,
    },
    Turn(TurnView),
    Cell(CellView),
    Notice(String),
    Error(String),
    PeerConflict(String),
    PeerMessage {
        from: String,
        text: String,
    },
    ContextEdited {
        accepted: bool,
        text: String,
    },
}

pub fn peer_message_label(message: &Message) -> String {
    if message.from_name.trim().is_empty() {
        message.from.chars().take(8).collect()
    } else {
        message.from_name.trim().to_string()
    }
}

#[derive(Clone, Debug)]
pub struct ActiveInfo {
    pub session_id: String,
    pub title: String,
    pub name: Option<String>,
    pub role: Option<String>,
    pub cwd: PathBuf,
    pub tool: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub context_window_override: Option<u64>,
    pub dir: PathBuf,
}

/// Live output-token throughput for the running turn.
///
/// Only the in-flight model request contributes to the rate: its clock starts
/// when the request starts (turn start or the last tool completion) and the
/// numerator counts tokens estimated from the streamed deltas. Waiting for the
/// first token, running tools, and other idle gaps therefore read 0 tok/s
/// instead of decaying a previous total over wall-clock time.
#[derive(Debug, Default)]
pub struct TokenRateTracker {
    request_started: Option<Instant>,
    request_ascii_bytes: u64,
    request_non_ascii_chars: u64,
}

impl TokenRateTracker {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn begin_request(&mut self, now: Instant) {
        self.request_started = Some(now);
        self.request_ascii_bytes = 0;
        self.request_non_ascii_chars = 0;
    }

    pub fn end_request(&mut self) {
        self.request_started = None;
        self.request_ascii_bytes = 0;
        self.request_non_ascii_chars = 0;
    }

    pub fn add_delta(&mut self, text: &str, now: Instant) {
        if self.request_started.is_none() {
            self.request_started = Some(now);
        }
        for character in text.chars() {
            if character.is_ascii() {
                self.request_ascii_bytes += 1;
            } else {
                self.request_non_ascii_chars += 1;
            }
        }
    }

    pub fn live_tokens(&self) -> u64 {
        self.request_ascii_bytes.div_ceil(4) + self.request_non_ascii_chars
    }

    pub fn tokens_per_sec(&self, now: Instant) -> f64 {
        let Some(started) = self.request_started else {
            return 0.0;
        };
        let live = self.live_tokens();
        if live == 0 {
            return 0.0;
        }
        let elapsed = now.saturating_duration_since(started).as_secs_f64();
        if elapsed <= 0.0 {
            return 0.0;
        }
        live as f64 / elapsed
    }
}

pub struct RunningState {
    pub cancel: CancelToken,
    pub steer: Option<SteerQueue>,
    pub queue: Option<SteerQueue>,
    pub started: Instant,
    pub _join: std::thread::JoinHandle<()>,
}

#[derive(Clone, Copy, Debug)]
pub struct SlashCommand {
    pub name: &'static str,
    pub usage: &'static str,
    pub description: &'static str,
    pub takes_arg: bool,
}

pub const SLASH_COMMANDS: &[SlashCommand] = &[
    SlashCommand {
        name: "help",
        usage: "/help",
        description: "show all commands and key bindings",
        takes_arg: false,
    },
    SlashCommand {
        name: "model",
        usage: "/model",
        description: "pick a magpie model (also F2)",
        takes_arg: false,
    },
    SlashCommand {
        name: "effort",
        usage: "/effort",
        description: "pick reasoning effort (also F3)",
        takes_arg: false,
    },
    SlashCommand {
        name: "tool",
        usage: "/tool",
        description: "pick code mode auto/bash/javascript/sql (also F4)",
        takes_arg: false,
    },
    SlashCommand {
        name: "window",
        usage: "/window <size|off>",
        description: "override context window for the model meter (e.g. 200k, 1m)",
        takes_arg: true,
    },
    SlashCommand {
        name: "run",
        usage: "/run <tool> <code>",
        description: "run a cell directly in the live notebook",
        takes_arg: true,
    },
    SlashCommand {
        name: "context",
        usage: "/context",
        description: "browse transcript items; Ctrl+D/Delete removes one",
        takes_arg: false,
    },
    SlashCommand {
        name: "drop",
        usage: "/drop [title]",
        description: "delete this session and start a new one",
        takes_arg: false,
    },
    SlashCommand {
        name: "clear",
        usage: "/clear",
        description: "clear transcript and start a fresh context",
        takes_arg: false,
    },
    SlashCommand {
        name: "restore",
        usage: "/restore",
        description: "restore transcript.json from last_good.json",
        takes_arg: false,
    },
    SlashCommand {
        name: "stats",
        usage: "/stats",
        description: "open the harness metrics overlay (/stats text prints)",
        takes_arg: false,
    },
    SlashCommand {
        name: "find",
        usage: "/find <text>",
        description: "search transcript; Ctrl+F also opens the search bar",
        takes_arg: true,
    },
    SlashCommand {
        name: "queue",
        usage: "/queue",
        description: "manage queued follow-up messages",
        takes_arg: false,
    },
    SlashCommand {
        name: "swarm",
        usage: "/swarm [on|off]",
        description: "pick shared-field/swarm mode (on/off)",
        takes_arg: false,
    },
    SlashCommand {
        name: "peers",
        usage: "/peers",
        description: "browse peers, messages and conflict alerts",
        takes_arg: false,
    },
    SlashCommand {
        name: "plan",
        usage: "/plan <text>",
        description: "publish your outbox plan to peers",
        takes_arg: true,
    },
    SlashCommand {
        name: "say",
        usage: "/say <id> <text>",
        description: "send a message to a peer session",
        takes_arg: true,
    },
    SlashCommand {
        name: "sessions",
        usage: "/sessions",
        description: "manage saved sessions (archive/delete/resume)",
        takes_arg: false,
    },
    SlashCommand {
        name: "new",
        usage: "/new [title]",
        description: "start a new session in this workspace",
        takes_arg: false,
    },
    SlashCommand {
        name: "resume",
        usage: "/resume [id|prefix]",
        description: "pick a non-archived session to resume (or /resume <id>)",
        takes_arg: false,
    },
    SlashCommand {
        name: "rename",
        usage: "/rename <title>",
        description: "rename the current session",
        takes_arg: true,
    },
    SlashCommand {
        name: "rm",
        usage: "/rm <id|prefix>",
        description: "delete a saved session",
        takes_arg: true,
    },
    SlashCommand {
        name: "archive",
        usage: "/archive [id]",
        description: "archive the current or a named session",
        takes_arg: true,
    },
    SlashCommand {
        name: "unarchive",
        usage: "/unarchive <id>",
        description: "show an archived session again",
        takes_arg: true,
    },
    SlashCommand {
        name: "refresh",
        usage: "/refresh",
        description: "refresh models, sessions, peers and context",
        takes_arg: false,
    },
    SlashCommand {
        name: "quit",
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
    Session,
    Sessions,
    Context,
    Queue,
    Swarm,
}

impl PickerKind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Model => "Select model",
            Self::Effort => "Select reasoning effort",
            Self::Tool => "Select code mode",
            Self::Session => "Resume session",
            Self::Sessions => "Sessions",
            Self::Context => "Context",
            Self::Queue => "Queued messages",
            Self::Swarm => "Shared field / swarm",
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
            Self::Queue => {
                " ↑↓ select · Enter edit · Alt+↑↓ reorder · Ctrl+Enter send next · Ctrl+D/Delete remove · Esc close"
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

/// `Vec<Item>` wrapper that bumps a render generation on mutable access so
/// cached renders can be reused without re-hashing every item each frame.
#[derive(Default)]
pub struct ItemList {
    items: Vec<Item>,
    version: u64,
}

impl ItemList {
    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn replace(&mut self, items: Vec<Item>) {
        self.items = items;
        self.version = self.version.wrapping_add(1);
    }
}

impl Deref for ItemList {
    type Target = Vec<Item>;

    fn deref(&self) -> &Self::Target {
        &self.items
    }
}

impl DerefMut for ItemList {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.version = self.version.wrapping_add(1);
        &mut self.items
    }
}

impl<'a> IntoIterator for &'a ItemList {
    type Item = &'a Item;
    type IntoIter = std::slice::Iter<'a, Item>;

    fn into_iter(self) -> Self::IntoIter {
        self.items.iter()
    }
}

impl<'a> IntoIterator for &'a mut ItemList {
    type Item = &'a mut Item;
    type IntoIter = std::slice::IterMut<'a, Item>;

    fn into_iter(self) -> Self::IntoIter {
        self.version = self.version.wrapping_add(1);
        self.items.iter_mut()
    }
}

impl IntoIterator for ItemList {
    type Item = Item;
    type IntoIter = std::vec::IntoIter<Item>;

    fn into_iter(self) -> Self::IntoIter {
        self.items.into_iter()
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
#[derive(Default)]
pub struct PointerState {
    pub range: Option<Selection>,
    pub drag_start: Option<(u16, u16)>,
    pub pending_click: Option<ClickAction>,
    pub hover: Option<(u16, u16)>,
}

pub struct App {
    pub home: Home,
    pub config: Config,
    pub extra_dirs: Vec<PathBuf>,
    pub tx: Sender<TuiMessage>,
    pub active: Option<Handle>,
    /// Whether this session currently participates in the shared field/swarm.
    pub swarm: bool,
    pub info: Option<ActiveInfo>,
    pub running: Option<RunningState>,
    pub items: ItemList,
    pub composer: Composer,
    pub view: ViewState,
    pub pointer: PointerState,
    pub transcript_images: Vec<(u64, Option<ImageProtocol>)>,
    pub followups: Vec<QueuedMessage>,
    pub next_queued_id: u64,
    pub update_available: Option<String>,
    pub models: Vec<ModelInfo>,
    pub model_error: Option<String>,
    pub peers: Vec<MemberInfo>,
    pub messages: Vec<Message>,
    pub peer_alerts: Vec<String>,
    /// Peer message ids that already auto-woke this TUI session.
    pub peer_wake_seen: BTreeSet<String>,
    /// Auto-woken turns started since the last user input.
    pub peer_wake_turns: u32,
    /// Peer message ids already shown as transcript items.
    pub peer_displayed: BTreeSet<String>,
    pub peers_overlay: Option<ListOverlay>,
    pub stats_overlay: Option<ListOverlay>,
    pub help_overlay: Option<ListOverlay>,
    pub search: Option<SearchState>,
    pub sessions: Vec<SessionMeta>,
    pub context_items: Vec<serde_json::Value>,
    pub context_error: Option<String>,
    pub notices: Vec<String>,
    pub last_notice_at: Option<Instant>,
    pub status: String,
    pub ticket: u64,
    pub tick: u64,
    pub should_quit: bool,
    pub cwd_for_new: PathBuf,
    pub available_tools: Vec<String>,
    pub context_tokens: u64,
    pub context_window: Option<u64>,
    pub output_tokens: u64,
    pub input_tokens: u64,
    pub cached_tokens: u64,
    pub token_rate: TokenRateTracker,
    pub cost_usd: Option<f64>,
    pub model_effort: Option<String>,
    pub last_peer_refresh: Instant,
    pub last_models_refresh: Option<Instant>,
    pub picker: Option<Picker>,
    pub pending_delete: Option<String>,
    pub ctrl_c_at: Option<Instant>,
    pub slash_selected: usize,
    pub expand_all_cells: bool,
    pub expand_all_reasoning: bool,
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
            active: None,
            swarm: true,
            info: None,
            running: None,
            items: ItemList::default(),
            composer: Composer::default(),
            view: ViewState::default(),
            pointer: PointerState::default(),
            transcript_images: Vec::new(),
            followups: Vec::new(),
            next_queued_id: 0,
            update_available: None,
            models: Vec::new(),
            model_error: None,
            peers: Vec::new(),
            messages: Vec::new(),
            peer_alerts: Vec::new(),
            peer_wake_seen: BTreeSet::new(),
            peer_wake_turns: 0,
            peer_displayed: BTreeSet::new(),
            peers_overlay: None,
            stats_overlay: None,
            help_overlay: None,
            search: None,
            sessions: Vec::new(),
            context_items: Vec::new(),
            context_error: None,
            notices: Vec::new(),
            last_notice_at: None,
            status: "idle".to_string(),
            ticket: 0,
            tick: 0,
            should_quit: false,
            cwd_for_new: cwd,
            available_tools: Vec::new(),
            context_tokens: 0,
            context_window: None,
            output_tokens: 0,
            input_tokens: 0,
            cached_tokens: 0,
            token_rate: TokenRateTracker::default(),
            cost_usd: None,
            model_effort: None,
            last_peer_refresh: Instant::now(),
            last_models_refresh: None,
            picker: None,
            pending_delete: None,
            ctrl_c_at: None,
            slash_selected: 0,
            expand_all_cells: false,
            expand_all_reasoning: false,
        }
    }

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

    pub fn attach_text_block(&mut self, text: String) -> u64 {
        self.composer.next_text_block = self.composer.next_text_block.wrapping_add(1).max(1);
        let id = self.composer.next_text_block;
        self.composer
            .text_blocks
            .push(ComposerTextBlock { id, text });
        self.insert_composer_token(ComposerPiece::TextBlock(id));
        id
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
            let piece = self.composer.pieces.remove(self.composer.cursor);
            self.remove_composer_piece(piece);
            self.slash_selected = 0;
            self.composer.history_index = None;
        }
    }

    pub fn delete(&mut self) {
        if self.composer.cursor < self.composer.pieces.len() {
            let piece = self.composer.pieces.remove(self.composer.cursor);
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
            self.composer.pieces.remove(self.composer.cursor);
        }
        while self.composer.cursor > 0 {
            match self.composer.pieces[self.composer.cursor - 1] {
                ComposerPiece::Char(ch) if !ch.is_whitespace() => {
                    self.composer.cursor -= 1;
                    self.composer.pieces.remove(self.composer.cursor);
                }
                ComposerPiece::Image(_) | ComposerPiece::TextBlock(_) | ComposerPiece::File(_) => {
                    self.composer.cursor -= 1;
                    let piece = self.composer.pieces.remove(self.composer.cursor);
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

    pub fn install_session(&mut self, handle: Handle, reload_history: bool) -> Result<(), String> {
        let meta = handle.session.meta.clone();
        let profile = crate::peering::read_profile(&handle.session.dir);
        self.info = Some(ActiveInfo {
            session_id: meta.id.clone(),
            title: meta.title.clone(),
            name: profile.name.or_else(|| meta.name.clone()),
            role: profile.role.or_else(|| meta.role.clone()),
            cwd: PathBuf::from(&meta.cwd),
            tool: meta.tool.clone(),
            model: meta.model.clone(),
            effort: meta.reasoning_effort.clone(),
            context_window_override: meta.context_window_override,
            dir: handle.session.dir.clone(),
        });
        self.cwd_for_new = PathBuf::from(&meta.cwd);
        if reload_history {
            self.items.replace(history_from_session(&handle.session));
            seed_history(&mut self.composer.history, &self.items);
            self.composer.history_index = None;
            self.composer.history_draft.clear();
            self.view.scroll = 0;
            self.view.auto_scroll = true;
            self.view.unseen_lines = 0;
            self.view.last_total_lines = 0;
            self.view.cache = RenderCache::default();
            self.peers_overlay = None;
            self.stats_overlay = None;
            self.help_overlay = None;
            self.search = None;
            self.pointer.range = None;
            self.context_tokens = 0;
            self.context_window = None;
            self.output_tokens = 0;
            self.input_tokens = 0;
            self.cached_tokens = 0;
            self.token_rate.reset();
            self.cost_usd = None;
        }
        self.available_tools = handle
            .runtime
            .manifests()
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        self.swarm = handle.peer.is_some();
        if reload_history {
            let seen = crate::peering::read_seen(&handle.session.dir);
            let inbox = crate::peering::read_inbox(
                self.home.root(),
                std::path::Path::new(&meta.cwd),
                &meta.id,
            );
            self.peer_displayed = inbox
                .into_iter()
                .filter(|message| seen.message_read.contains(&message.id))
                .map(|message| message.id)
                .collect();
        }
        self.active = Some(handle);
        self.refresh_context();
        if reload_history {
            self.restore_usage_from_active();
        }
        self.refresh_peers();
        self.refresh_sessions();
        Ok(())
    }

    fn restore_usage_from_active(&mut self) {
        let Some(dir) = self
            .active
            .as_ref()
            .map(|handle| handle.session.dir.clone())
        else {
            return;
        };
        let records = read_session_metrics(&dir);
        if let Some(last) = records.last() {
            self.context_tokens = last.context_tokens;
            self.context_window = last.context_window;
            self.output_tokens = last.usage.output_tokens;
            self.input_tokens = last.usage.input_tokens;
            self.cached_tokens = last.usage.cached_tokens;
            self.cost_usd = last.cost_usd;
        }
        if self.input_tokens == 0
            && let Some(record) = records
                .iter()
                .rev()
                .find(|record| record.usage.input_tokens > 0)
        {
            self.output_tokens = record.usage.output_tokens;
            self.input_tokens = record.usage.input_tokens;
            self.cached_tokens = record.usage.cached_tokens;
            self.cost_usd = record.cost_usd;
        }
        if self.context_tokens == 0 && !self.context_items.is_empty() {
            self.context_tokens = context::estimate_tokens(&self.context_items);
        }
        if self.context_window.is_none() {
            self.context_window = self
                .current_model_info()
                .and_then(|info| info.context_window);
        }
        if let Some(window) = self.context_window_override() {
            self.context_window = Some(window);
        }
    }

    pub fn sync_info_from_active(&mut self) {
        if let Some(handle) = &self.active {
            let meta = &handle.session.meta;
            let profile = crate::peering::read_profile(&handle.session.dir);
            self.info = Some(ActiveInfo {
                session_id: meta.id.clone(),
                title: meta.title.clone(),
                name: profile.name.or_else(|| meta.name.clone()),
                role: profile.role.or_else(|| meta.role.clone()),
                cwd: PathBuf::from(&meta.cwd),
                tool: meta.tool.clone(),
                model: meta.model.clone(),
                effort: meta.reasoning_effort.clone(),
                context_window_override: meta.context_window_override,
                dir: handle.session.dir.clone(),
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
        Some(
            SLASH_COMMANDS
                .iter()
                .filter(|command| {
                    needle.is_empty()
                        || command.name.to_lowercase().contains(&needle)
                        || command.usage.to_lowercase().contains(&needle)
                })
                .collect(),
        )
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
                if self.active.is_none() && self.running.is_none() {
                    return Err("No active session".to_string());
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
                let current = self
                    .info
                    .as_ref()
                    .map(|info| info.tool.clone())
                    .unwrap_or_else(|| "auto".to_string());
                self.picker = Some(Picker::new(PickerKind::Tool, items, Some(current)));
                Ok(())
            }
            PickerKind::Swarm => {
                let items = vec![
                    PickerItem {
                        value: "on".to_string(),
                        label: "on".to_string(),
                        detail: "join the workspace shared field (peers, messages, conflicts)"
                            .to_string(),
                    },
                    PickerItem {
                        value: "off".to_string(),
                        label: "off".to_string(),
                        detail: "stay local: no shared-field snapshot, peers or conflicts"
                            .to_string(),
                    },
                ];
                let current = if self.swarm_enabled() { "on" } else { "off" };
                self.picker = Some(Picker::new(
                    PickerKind::Swarm,
                    items,
                    Some(current.to_string()),
                ));
                Ok(())
            }
            PickerKind::Session => {
                self.refresh_sessions();
                let current_id = self.info.as_ref().map(|info| info.session_id.clone());
                let items: Vec<PickerItem> = self
                    .sessions
                    .iter()
                    .filter(|meta| !meta.archived && Some(&meta.id) != current_id.as_ref())
                    .map(|meta| session_picker_item(meta, &self.home))
                    .collect();
                if items.is_empty() {
                    return Err(
                        "No other saved sessions to resume (use /sessions to manage archived ones)"
                            .to_string(),
                    );
                }
                self.picker = Some(Picker::new(PickerKind::Session, items, None));
                Ok(())
            }
            PickerKind::Sessions => {
                self.refresh_sessions();
                let current_id = self.info.as_ref().map(|info| info.session_id.clone());
                let items =
                    session_manager_items(&self.sessions, current_id.as_deref(), &self.home);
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
            PickerKind::Queue => {
                if self.followups.is_empty() {
                    return Err("No queued messages".to_string());
                }
                let items = self
                    .followups
                    .iter()
                    .enumerate()
                    .map(|(index, queued)| PickerItem {
                        value: index.to_string(),
                        label: format!("#{} · {}", index + 1, queued.preview()),
                        detail: queued.detail(),
                    })
                    .collect();
                self.picker = Some(Picker::new(PickerKind::Queue, items, None));
                Ok(())
            }
        }
    }

    pub fn refresh_queue_picker(&mut self, query: String, prefer: usize) -> Result<(), String> {
        if self.followups.is_empty() {
            self.picker = None;
            return Err("No queued messages left".to_string());
        }
        let items = self
            .followups
            .iter()
            .enumerate()
            .map(|(index, queued)| PickerItem {
                value: index.to_string(),
                label: format!("#{} · {}", index + 1, queued.preview()),
                detail: queued.detail(),
            })
            .collect();
        let mut picker = Picker::new(PickerKind::Queue, items, None);
        picker.query = query;
        picker.refilter();
        if !picker.filtered.is_empty() {
            picker.selected = prefer.min(picker.filtered.len() - 1);
        }
        self.picker = Some(picker);
        Ok(())
    }

    pub fn remove_followup(&mut self, index: usize) -> Option<QueuedMessage> {
        if index < self.followups.len() {
            Some(self.followups.remove(index))
        } else {
            None
        }
    }

    pub fn remove_followup_by_id(&mut self, id: u64) -> Option<QueuedMessage> {
        let index = self.followups.iter().position(|queued| queued.id == id)?;
        Some(self.followups.remove(index))
    }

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
    }

    pub fn active_overlay_mut(&mut self) -> Option<&mut ListOverlay> {
        if self.peers_overlay.is_some() {
            self.peers_overlay.as_mut()
        } else if self.stats_overlay.is_some() {
            self.stats_overlay.as_mut()
        } else {
            self.help_overlay.as_mut()
        }
    }

    pub fn close_overlays(&mut self) {
        self.peers_overlay = None;
        self.stats_overlay = None;
        self.help_overlay = None;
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
        let now = crate::peering::now_ms();
        let self_id = self.info.as_ref().map(|info| info.session_id.clone());
        let mut items = Vec::new();
        let mut peers: Vec<&MemberInfo> = self
            .peers
            .iter()
            .filter(|member| Some(&member.session_id) != self_id.as_ref())
            .collect();
        peers.sort_by(|a, b| {
            let online = |member: &MemberInfo| !PeerSession::online(member, now);
            online(a)
                .cmp(&online(b))
                .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
                .then_with(|| a.session_id.cmp(&b.session_id))
        });
        for member in peers {
            let online = PeerSession::online(member, now);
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
        if let Some(info) = &self.info {
            let root = peers_root(self.home.root(), &info.cwd);
            let events = crate::peering::query_events(
                &root,
                &crate::peering::EventQuery {
                    since: None,
                    limit: 40,
                    kind: None,
                    from: None,
                },
            );
            for event in events.into_iter().rev() {
                let from = if event.from_name.trim().is_empty() {
                    event.from.chars().take(8).collect::<String>()
                } else {
                    format!(
                        "{} ({})",
                        event.from_name,
                        event.from.chars().take(8).collect::<String>()
                    )
                };
                let summary = crate::peering::summarize_event(&event);
                items.push(OverlayItem {
                    section: "Events",
                    label: format!("{from} · {summary}"),
                    detail: format!(
                        "id: {}\ntime_ms: {}\nfrom: {}\nkind: {}\nto: {}\nsummary: {}\ndata:\n{}",
                        event.id,
                        event.ts_ms,
                        from,
                        event.kind,
                        event.to.unwrap_or_default(),
                        summary,
                        serde_json::to_string_pretty(&event.data).unwrap_or_default()
                    ),
                    badge: event.kind.clone(),
                    summary: String::new(),
                    timestamp_ms: Some(event.ts_ms),
                    peer_online: None,
                });
            }
            let seen = crate::peering::read_seen(&info.dir);
            for message in self.messages.iter().rev().take(40) {
                let from = if message.from_name.trim().is_empty() {
                    message.from.chars().take(8).collect::<String>()
                } else {
                    format!(
                        "{} ({})",
                        message.from_name,
                        message.from.chars().take(8).collect::<String>()
                    )
                };
                let unread = !seen.message_read.contains(&message.id);
                items.push(OverlayItem {
                    section: "Messages",
                    label: format!("from {from}"),
                    detail: format!(
                        "id: {}\nfrom: {}\nto: {}\ntime_ms: {}\n\n{}",
                        message.id, from, message.to, message.timestamp_ms, message.text
                    ),
                    badge: if unread {
                        "✉ unread".into()
                    } else {
                        "✉".into()
                    },
                    summary: truncate_inline(&message.text, 80),
                    timestamp_ms: Some(message.timestamp_ms),
                    peer_online: None,
                });
            }
        }
        for (index, alert) in self.peer_alerts.iter().rev().enumerate() {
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

    pub fn open_stats_overlay(&mut self) -> Result<(), String> {
        let Some(info) = self.info.as_ref() else {
            return Err("No active session".to_string());
        };
        let (all_summary, scopes) =
            collect_stats_scopes(&self.home, &info.session_id, &info.title, &info.dir);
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
            turn.collapsed = !turn.collapsed;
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

    pub fn finish_active_turn(&mut self, status: &str) {
        let duration_ms = self
            .running
            .as_ref()
            .map(|running| running.started.elapsed().as_millis() as u64)
            .unwrap_or(0);
        if let Some(Item::Turn(turn)) = self
            .items
            .iter_mut()
            .rev()
            .find(|item| matches!(item, Item::Turn(turn) if turn.running))
        {
            turn.finish(status, duration_ms);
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
        let items = session_manager_items(&self.sessions, current_id.as_deref(), &self.home);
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
        if is_current {
            let handle = self
                .active
                .as_mut()
                .ok_or_else(|| "Wait for the current turn to finish".to_string())?;
            handle
                .session
                .set_archived(archived)
                .map_err(|error| format!("archive failed: {error}"))?;
        } else {
            let mut session = Session::open(&self.home, id)
                .map_err(|error| format!("cannot open session: {error}"))?;
            session
                .set_archived(archived)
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
                "Cannot delete the active session; switch with /new or /resume first".to_string(),
            );
        }
        let title = self
            .sessions
            .iter()
            .find(|meta| meta.id == id)
            .map(|meta| meta.title.clone())
            .unwrap_or_else(|| "session".to_string());
        Session::remove(&self.home, id).map_err(|error| format!("delete failed: {error}"))?;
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
                {
                    let handle = self.active.as_mut().ok_or_else(|| {
                        "Wait for the current turn to finish before changing model".to_string()
                    })?;
                    handle
                        .session
                        .set_model(Some(model))
                        .map_err(|error| format!("model change failed: {error}"))?;
                }
                let mut config = self.config.clone();
                config.default_model = Some(model.to_string());
                config.save(&self.home).map_err(|error| {
                    format!("model set for this session, but saving default failed: {error}")
                })?;
                self.config = config;
                self.sync_info_from_active();
                Ok(format!("model set to {model} (saved as default)"))
            }
            PickerKind::Effort => {
                let effort = if value.trim().is_empty() {
                    None
                } else {
                    Some(value.trim())
                };
                {
                    let handle = self.active.as_mut().ok_or_else(|| {
                        "Wait for the current turn to finish before changing effort".to_string()
                    })?;
                    handle
                        .session
                        .set_reasoning_effort(effort)
                        .map_err(|error| format!("effort change failed: {error}"))?;
                }
                let mut config = self.config.clone();
                config.reasoning_effort = effort.map(ToString::to_string);
                config.save(&self.home).map_err(|error| {
                    format!("effort set for this session, but saving default failed: {error}")
                })?;
                self.config = config;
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
                let handle = self.active.as_mut().ok_or_else(|| {
                    "Wait for the current turn to finish before changing tool".to_string()
                })?;
                handle
                    .session
                    .set_tool(value)
                    .map_err(|error| format!("tool change failed: {error}"))?;
                self.sync_info_from_active();
                Ok(format!("tool set to {value}"))
            }
            PickerKind::Swarm => {
                let enabled = match value.trim().to_ascii_lowercase().as_str() {
                    "on" | "enable" | "true" | "1" => true,
                    "off" | "disable" | "false" | "0" => false,
                    other => return Err(format!("Unknown swarm setting {other}")),
                };
                self.set_swarm(enabled)
            }
            PickerKind::Session | PickerKind::Sessions => {
                if self.active.is_none() {
                    return Err(
                        "Wait for the current turn to finish before switching sessions".to_string(),
                    );
                }
                if self
                    .info
                    .as_ref()
                    .is_some_and(|info| info.session_id == value)
                {
                    return Ok("Already in this session".to_string());
                }
                let mut session = Session::open(&self.home, value)
                    .map_err(|error| format!("cannot open session: {error}"))?;
                if session.meta.archived {
                    session
                        .set_archived(false)
                        .map_err(|error| format!("unarchive failed: {error}"))?;
                }
                let runtime = session
                    .runtime(&self.extra_dirs)
                    .map_err(|error| format!("cannot start runtime: {error}"))?;
                let peer = if session.meta.swarm {
                    Some(
                        session
                            .open_peer(&self.home)
                            .map_err(|error| format!("cannot join peers: {error}"))?,
                    )
                } else {
                    None
                };
                let title = session.meta.title.clone();
                self.install_session(
                    Handle {
                        session,
                        runtime,
                        peer,
                    },
                    true,
                )?;
                Ok(format!(
                    "resumed {title} ({})",
                    value.chars().take(8).collect::<String>()
                ))
            }
            PickerKind::Context | PickerKind::Queue => Ok(String::new()),
        }
    }

    pub fn refresh_models(&mut self) {
        match crate::host::provider::list_models(&self.config) {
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
                self.model_error = Some(error.clone());
                self.models.clear();
            }
        }
    }

    pub fn swarm_enabled(&self) -> bool {
        self.swarm
    }

    /// Newest unread peer message that has not yet auto-woken this session.
    /// Each message wakes at most once; failed/cancelled turns keep it unread
    /// for manual handling but do not loop forever.
    pub fn next_peer_wake(&mut self) -> Option<Message> {
        if self.running.is_some() || !self.swarm_enabled() {
            return None;
        }
        let budget = self.config.workers.auto_wake_max_turns;
        if budget == 0 || self.peer_wake_turns >= budget {
            return None;
        }
        let dir = self.info.as_ref()?.dir.clone();
        let seen = crate::peering::read_seen(&dir);
        let message = self
            .messages
            .iter()
            .rev()
            .find(|message| {
                !seen.message_read.contains(&message.id)
                    && !self.peer_wake_seen.contains(&message.id)
            })?
            .clone();
        self.peer_wake_seen.insert(message.id.clone());
        self.peer_wake_turns = self.peer_wake_turns.saturating_add(1);
        Some(message)
    }

    pub fn set_swarm(&mut self, enabled: bool) -> Result<String, String> {
        let Some(handle) = self.active.as_mut() else {
            return Err("No active session".to_string());
        };
        if enabled == handle.peer.is_some() {
            self.swarm = enabled;
            return Ok(if enabled {
                "swarm is already on".to_string()
            } else {
                "swarm is already off".to_string()
            });
        }
        if enabled {
            let peer = handle
                .session
                .open_peer(&self.home)
                .map_err(|error| format!("cannot join shared field: {error}"))?;
            handle
                .session
                .set_swarm(true)
                .map_err(|error| format!("cannot save session: {error}"))?;
            handle.peer = Some(peer);
        } else {
            handle
                .session
                .set_swarm(false)
                .map_err(|error| format!("cannot save session: {error}"))?;
            let peer = handle.peer.take();
            drop(peer);
        }
        self.swarm = enabled;
        self.refresh_peers();
        Ok(if enabled {
            "swarm on · joined workspace shared field".to_string()
        } else {
            "swarm off · no shared-field snapshot, peers or conflicts".to_string()
        })
    }

    pub fn refresh_peers(&mut self) {
        let Some(info) = &self.info else {
            self.peers.clear();
            self.messages.clear();
            return;
        };
        let cwd = info.cwd.clone();
        let session_id = info.session_id.clone();
        let root = peers_root(self.home.root(), &cwd);
        self.peers = read_members_in(&root);
        self.messages = read_inbox(self.home.root(), &cwd, &session_id);
        if self.swarm_enabled() {
            let new_messages: Vec<Message> = self
                .messages
                .iter()
                .filter(|message| !self.peer_displayed.contains(&message.id))
                .cloned()
                .collect();
            for message in new_messages {
                self.peer_displayed.insert(message.id.clone());
                self.items.push(Item::PeerMessage {
                    from: peer_message_label(&message),
                    text: message.text.clone(),
                });
                self.view.auto_scroll = true;
            }
        }
        self.last_peer_refresh = Instant::now();
    }

    pub fn refresh_sessions(&mut self) {
        self.sessions = Session::list(&self.home).unwrap_or_default();
    }

    pub fn refresh_context(&mut self) {
        let Some(info) = &self.info else {
            self.context_items.clear();
            return;
        };
        let path = info.dir.join("transcript.json");
        match std::fs::read(&path)
            .ok()
            .map(|bytes| ContextFile::parse(&bytes))
        {
            Some(Ok(context)) => {
                self.context_items = context.items;
                self.context_error = None;
            }
            Some(Err(error)) => {
                self.context_error = Some(error);
            }
            None => {
                self.context_items.clear();
                self.context_error = Some("transcript.json has not been written yet".to_string());
            }
        }
    }

    pub fn current_model(&self) -> Option<String> {
        self.info
            .as_ref()
            .and_then(|info| info.model.clone())
            .or_else(|| self.config.default_model.clone())
            .or_else(|| self.models.first().map(|model| model.id.clone()))
    }

    pub fn current_effort(&self) -> Option<String> {
        self.model_effort.clone().or_else(|| {
            self.info
                .as_ref()
                .and_then(|info| info.effort.clone())
                .or_else(|| self.config.reasoning_effort.clone())
        })
    }

    pub fn current_model_info(&self) -> Option<&ModelInfo> {
        let model = self.current_model()?;
        self.models.iter().find(|info| info.id == model)
    }

    pub fn context_window_override(&self) -> Option<u64> {
        self.info
            .as_ref()
            .and_then(|info| info.context_window_override)
    }

    pub fn set_context_window_override(&mut self, window: Option<u64>) -> Result<String, String> {
        let message = {
            let handle = self.active.as_mut().ok_or_else(|| {
                "Wait for the current turn to finish before changing the context window".to_string()
            })?;
            handle
                .session
                .set_context_window_override(window)
                .map_err(|error| format!("context window change failed: {error}"))?;
            handle.session.journal(serde_json::json!({
                "event": "context_window_override",
                "window": window,
            }));
            match window {
                Some(window) => format!(
                    "context window set to {} (manual; shown in the meter and footer)",
                    crate::tui::render::format_tokens(window)
                ),
                None => "context window override cleared; using the model window".to_string(),
            }
        };
        self.sync_info_from_active();
        self.context_window = window.or_else(|| {
            self.current_model_info()
                .and_then(|info| info.context_window)
        });
        Ok(message)
    }

    fn active_turn_mut(&mut self) -> Option<&mut TurnView> {
        self.items.iter_mut().rev().find_map(|item| match item {
            Item::Turn(turn) if turn.running => Some(turn),
            _ => None,
        })
    }

    fn ensure_turn_mut(&mut self) -> &mut TurnView {
        if !self
            .items
            .iter()
            .rev()
            .any(|item| matches!(item, Item::Turn(turn) if turn.running))
        {
            self.items.push(Item::Turn(TurnView::new(
                crate::peering::now_ms() as i64,
                self.expand_all_reasoning,
            )));
        }
        self.active_turn_mut().expect("active turn exists")
    }

    pub fn apply_event(&mut self, event: AgentEvent) {
        match event {
            AgentEvent::TurnStarted { started_at_ms } => {
                self.begin_turn_usage();
                self.token_rate.begin_request(Instant::now());
                self.status = "thinking".to_string();
                self.ticket = 0;
                self.items.push(Item::Turn(TurnView::new(
                    started_at_ms as i64,
                    self.expand_all_reasoning,
                )));
            }
            AgentEvent::UserMessage { .. } => {}
            AgentEvent::Steer { text, images } => {
                if let Some(turn) = self.active_turn_mut() {
                    turn.flush_narration();
                    turn.work.push(WorkItem::Steer { text, images });
                } else {
                    self.items.push(Item::User { text, images });
                }
            }
            AgentEvent::Queued { id, text, images } => {
                if let Some(id) = id {
                    self.remove_followup_by_id(id);
                    let query = self
                        .picker
                        .as_ref()
                        .filter(|picker| picker.kind == PickerKind::Queue)
                        .map(|picker| picker.query.clone());
                    if let Some(query) = query {
                        let prefer = self.followups.len().saturating_sub(1);
                        let _ = self.refresh_queue_picker(query, prefer);
                    }
                }
                if let Some(turn) = self.active_turn_mut() {
                    turn.flush_narration();
                    turn.work.push(WorkItem::Steer { text, images });
                } else {
                    self.items.push(Item::User { text, images });
                }
            }
            AgentEvent::TextDelta { delta } => {
                self.token_rate.add_delta(&delta, Instant::now());
                if let Some(turn) = self.active_turn_mut() {
                    turn.pending_text.push_str(&delta);
                }
            }
            AgentEvent::ReasoningDelta { delta } => {
                self.token_rate.add_delta(&delta, Instant::now());
                let expanded = self.expand_all_reasoning;
                if let Some(turn) = self.active_turn_mut() {
                    if let Some(WorkItem::Reasoning { text, .. }) = turn.work.last_mut() {
                        text.push_str(&delta);
                    } else {
                        turn.work.push(WorkItem::Reasoning {
                            text: delta,
                            expanded,
                        });
                    }
                }
            }
            AgentEvent::AssistantMessage { text } => {
                if let Some(turn) = self.active_turn_mut() {
                    if turn.pending_text.trim().is_empty() {
                        turn.pending_text = text;
                    } else if text.starts_with(turn.pending_text.as_str())
                        && text.len() > turn.pending_text.len()
                    {
                        turn.pending_text = text;
                    }
                }
            }
            AgentEvent::ToolStarted {
                call_id,
                tool,
                action,
                description,
                code,
                editing,
            } => {
                self.status = format!("{tool} {action}");
                self.ticket = 0;
                let expanded = self.expand_all_cells;
                let cell = CellView {
                    call_id,
                    tool,
                    action,
                    description,
                    code,
                    editing,
                    edits: Vec::new(),
                    running: true,
                    status: 0,
                    output: String::new(),
                    output_path: String::new(),
                    duration_ms: 0,
                    bindings: Vec::new(),
                    table: None,
                    conflict: false,
                    expanded,
                    output_expanded: false,
                    expanded_diffs: BTreeSet::new(),
                };
                let turn = self.ensure_turn_mut();
                turn.flush_narration();
                turn.push_cell(cell);
            }
            AgentEvent::ToolFinished {
                call_id,
                tool,
                action,
                status,
                duration_ms,
                output_path,
                output_preview,
                bindings,
                table,
                conflict,
                edits,
            } => {
                let failed = status != 0 || conflict;
                if let Some(turn) = self.active_turn_mut() {
                    for work in turn.work.iter_mut().rev() {
                        if let WorkItem::Activity(activity) = work
                            && let Some(cell) = activity
                                .cells
                                .iter_mut()
                                .rev()
                                .find(|cell| cell.call_id == call_id)
                        {
                            cell.running = false;
                            cell.status = status;
                            cell.duration_ms = duration_ms;
                            cell.output_path = output_path;
                            cell.output = conflict_ui_output(&output_preview);
                            cell.bindings = bindings;
                            cell.table = table;
                            cell.conflict = conflict;
                            cell.action = action;
                            cell.tool = tool;
                            cell.edits = edits;
                            if failed || !cell.edits.is_empty() {
                                cell.expanded = true;
                            }
                            if failed {
                                activity.expanded = true;
                            }
                            break;
                        }
                    }
                    turn.recompute_stats();
                }
                self.refresh_context();
                self.token_rate.begin_request(Instant::now());
                self.status = "thinking".to_string();
            }
            AgentEvent::UsageUpdated {
                usage,
                context_tokens,
                context_window,
                cost_usd,
            } => {
                self.token_rate.end_request();
                self.output_tokens = usage.output_tokens;
                self.input_tokens = usage.input_tokens;
                self.cached_tokens = usage.cached_tokens;
                self.context_tokens = context_tokens;
                self.context_window = context_window;
                self.cost_usd = cost_usd;
            }
            AgentEvent::ContextEdited {
                accepted,
                before_items,
                after_items,
                before_tokens,
                after_tokens,
                error,
            } => {
                let text = if accepted {
                    format!(
                        "transcript.json reloaded: {before_items}→{after_items} items, ~{before_tokens}→{after_tokens} tokens"
                    )
                } else {
                    format!(
                        "transcript edit rejected: {}",
                        error.unwrap_or_else(|| "invalid transcript".to_string())
                    )
                };
                self.items.push(Item::ContextEdited {
                    accepted,
                    text: text.clone(),
                });
                self.notice(text);
                self.refresh_context();
            }
            AgentEvent::PeerConflict { message } => {
                // Conflict guidance is model-facing tool output; keep it in the
                // transcript for the model, but do not show it in the UI.
                self.peer_alerts.push(conflict_ui_alert(&message));
                if self.peer_alerts.len() > 20 {
                    self.peer_alerts.remove(0);
                }
                self.refresh_peers();
            }
            AgentEvent::Notice { message } => {
                self.items.push(Item::Notice(message.clone()));
                self.notice(message);
            }
            AgentEvent::EffortChanged { effort } => {
                let label = effort.unwrap_or_else(|| "auto".to_string());
                self.model_effort = Some(label.clone());
                self.notice(format!(
                    "model changed reasoning effort to {label} for the next request"
                ));
            }
            AgentEvent::Error { message } => {
                self.items.push(Item::Error(message.clone()));
                self.notice(format!("error: {message}"));
            }
            AgentEvent::TurnFinished { status } => {
                self.token_rate.end_request();
                self.finish_active_turn(&status);
                self.status = status;
            }
        }
    }

    pub fn toggle_cells(&mut self) {
        let any_open = self.items.iter().any(|item| match item {
            Item::Cell(cell) => cell.expanded,
            Item::Turn(turn) => {
                (!turn.running && !turn.collapsed)
                    || turn.work.iter().any(|work| match work {
                        WorkItem::Reasoning { .. } => false,
                        WorkItem::Activity(activity) => {
                            activity.expanded || activity.cells.iter().any(|cell| cell.expanded)
                        }
                        WorkItem::Narration(_) | WorkItem::Steer { .. } => false,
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
                    if !turn.running {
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
                            WorkItem::Narration(_) | WorkItem::Steer { .. } => {}
                        }
                    }
                }
                _ => {}
            }
        }
    }

    pub fn drop_context_item(&mut self, index: usize) -> Result<(), String> {
        let Some(handle) = self.active.as_mut() else {
            return Err("Wait for the current turn to finish before editing context".to_string());
        };
        let mut transcript = handle.session.store.load()?;
        if index >= transcript.items.len() {
            return Err(format!("No transcript item at index {}", index + 1));
        }
        let removed = transcript.items.remove(index);
        transcript.validate()?;
        handle.session.store.save(&transcript)?;
        handle.session.journal(serde_json::json!({
            "event": "context_item_removed",
            "index": index,
            "type": removed.get("type").and_then(|value| value.as_str()),
        }));
        self.refresh_context();
        Ok(())
    }

    pub fn restore_context(&mut self) -> Result<(), String> {
        let Some(handle) = self.active.as_mut() else {
            return Err("Wait for the current turn to finish before restoring context".to_string());
        };
        handle.session.store.restore_last_good()?;
        let history = history_from_session(&handle.session);
        self.items.replace(history);
        self.refresh_context();
        Ok(())
    }

    pub fn clear_context(&mut self) -> Result<(), String> {
        let Some(handle) = self.active.as_mut() else {
            return Err("Wait for the current turn to finish before clearing context".to_string());
        };
        // Reset both transcript and last_good baseline so a later provider
        // rejection/rollback cannot resurrect the cleared context.
        handle.session.store.save(&ContextFile::empty())?;
        handle.session.store.clear_pending()?;
        handle
            .session
            .journal(serde_json::json!({ "event": "context_cleared" }));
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
        self.search = None;
        self.pointer.range = None;
        self.refresh_context();
        Ok(())
    }
}
pub(super) struct StatsScope {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) is_current: bool,
    pub(super) summary: StatsSummary,
}

/// Gather per-session metric scopes (current session first) and the aggregate
/// across every session that has recorded metrics.
pub(super) fn collect_stats_scopes(
    home: &Home,
    current_id: &str,
    current_title: &str,
    current_dir: &std::path::Path,
) -> (StatsSummary, Vec<StatsScope>) {
    let mut sessions: Vec<(String, String, std::path::PathBuf)> = Vec::new();
    let mut seen_current = false;
    for meta in Session::list(home).unwrap_or_default() {
        let dir = if meta.id == current_id {
            seen_current = true;
            current_dir.to_path_buf()
        } else {
            home.session_dir(&meta.id)
        };
        sessions.push((meta.id, meta.title, dir));
    }
    if !seen_current {
        sessions.insert(
            0,
            (
                current_id.to_string(),
                current_title.to_string(),
                current_dir.to_path_buf(),
            ),
        );
    }
    let mut all_records = Vec::new();
    let mut scopes: Vec<StatsScope> = Vec::new();
    for (id, title, dir) in sessions {
        let records = read_session_metrics(&dir);
        if records.is_empty() {
            continue;
        }
        all_records.extend(records.iter().cloned());
        scopes.push(StatsScope {
            is_current: id == current_id,
            summary: aggregate(&records),
            id,
            title,
        });
    }
    scopes.sort_by(|a, b| b.is_current.cmp(&a.is_current));
    (aggregate(&all_records), scopes)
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
    sessions: Option<&[StatsScope]>,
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
                peer: Some(peer),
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
        let mut handle = app.active.take().unwrap();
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
        let Some(Item::Turn(turn)) = app.items.last() else {
            panic!("expected turn item");
        };
        assert!(turn.work.iter().any(|item| matches!(
            item,
            WorkItem::Steer { text, .. } if text == "queued"
        )));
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
            app.peer_alerts
                .iter()
                .all(|alert| !alert.contains("Re-read before editing.")),
            "conflict alerts must not expose retry instructions"
        );
        assert!(
            app.peer_alerts
                .iter()
                .any(|alert| alert == "edit conflict: src/tui/state/mod.rs")
        );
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
        let resume = SLASH_COMMANDS
            .iter()
            .find(|command| command.name == "resume")
            .unwrap();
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
                peer: Some(peer),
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

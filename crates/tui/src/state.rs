use base64::Engine as _;
use dot_code_core::agent::{AgentEvent, TurnOutcome};
use dot_code_core::cancel::CancelToken;
use dot_code_core::code_mode::CodeModeRuntime;
use dot_code_core::context::{self, ContextFile};
use dot_code_core::edits::{
    FileEdit, edit_totals, merge_file_edits, parse_diff_edits, read_session_edits,
};
use dot_code_core::images::{self, ImageSummary, PreparedImage};
use dot_code_core::metrics::{aggregate, read_session_metrics};
use dot_code_core::provider::ModelInfo;
use dot_code_core::session::TranscriptStore;
use dot_code_core::thinking::{ThinkingBlock, read_session_thinking};
use dot_code_host::{Config, Home, Session, SessionMeta};
use dot_code_peering::{MemberInfo, Message, PeerSession, peers_root, read_inbox, read_members_in};
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui_image::picker::Picker as ImagePicker;
use ratatui_image::protocol::StatefulProtocol as ImageProtocol;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};
use std::ops::{Deref, DerefMut};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::Instant;

pub struct Handle {
    pub session: Session,
    pub runtime: CodeModeRuntime,
    pub peer: PeerSession,
}

pub enum TuiMessage {
    Agent(AgentEvent),
    Done {
        handle: Box<Handle>,
        result: Result<TurnOutcome, String>,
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
    pub bindings: Vec<dot_code_protocol::Binding>,
    pub table: Option<dot_code_protocol::TablePreview>,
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
    pub header: String,
    pub stats: Option<dot_code_core::metrics::StatsSummary>,
    pub sparkline: Vec<u64>,
    pub detail_scroll: usize,
}

impl ListOverlay {
    pub fn new(kind: OverlayKind, items: Vec<OverlayItem>, header: String) -> Self {
        let mut overlay = Self {
            kind,
            query: String::new(),
            items,
            filtered: Vec::new(),
            selected: 0,
            header,
            stats: None,
            sparkline: Vec::new(),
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
    pub text: String,
    pub images: Vec<ComposerImage>,
}

impl QueuedMessage {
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
    Reasoning { text: String, expanded: bool },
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
    ContextEdited {
        accepted: bool,
        text: String,
    },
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
    pub dir: PathBuf,
}

pub struct RunningState {
    pub cancel: CancelToken,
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
        usage: "/drop <n>",
        description: "remove transcript item n from transcript.json",
        takes_arg: true,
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
    Peers,
    Queue,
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
            Self::Peers => "Peers",
            Self::Queue => "Queued messages",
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
            Self::Peers => {
                " ↑↓ select · /say <id> <text> sends · /plan <text> publishes · Esc close"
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

pub struct App {
    pub home: Home,
    pub config: Config,
    pub extra_dirs: Vec<PathBuf>,
    pub tx: Sender<TuiMessage>,
    pub active: Option<Handle>,
    pub info: Option<ActiveInfo>,
    pub running: Option<RunningState>,
    pub items: ItemList,
    pub scroll: usize,
    pub max_scroll: usize,
    pub auto_scroll: bool,
    pub composer: Vec<ComposerPiece>,
    pub composer_cursor: usize,
    pub attachments: Vec<ComposerImage>,
    pub next_image_id: u64,
    pub transcript_images: Vec<(u64, Option<ImageProtocol>)>,
    pub composer_area: Rect,
    pub composer_hit_lines: Vec<ComposerHitLine>,
    pub image_picker: ImagePicker,
    pub followups: Vec<QueuedMessage>,
    pub models: Vec<ModelInfo>,
    pub model_error: Option<String>,
    pub peers: Vec<MemberInfo>,
    pub messages: Vec<Message>,
    pub peer_alerts: Vec<String>,
    pub peers_overlay: Option<ListOverlay>,
    pub stats_overlay: Option<ListOverlay>,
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
    pub cost_usd: Option<f64>,
    pub model_effort: Option<String>,
    pub last_peer_refresh: Instant,
    pub last_models_refresh: Option<Instant>,
    pub picker: Option<Picker>,
    pub pending_delete: Option<String>,
    pub ctrl_c_at: Option<Instant>,
    pub slash_selected: usize,
    pub input_history: Vec<String>,
    pub history_index: Option<usize>,
    pub history_draft: String,
    pub expand_all_cells: bool,
    pub expand_all_reasoning: bool,
    pub click_regions: Vec<ClickRegion>,
    pub drag_start: Option<(u16, u16)>,
    pub pending_click: Option<ClickAction>,
    pub selection: Option<Selection>,
    pub hover: Option<(u16, u16)>,
    pub screen_cells: Vec<Vec<String>>,
    pub render_cache: RenderCache,
    pub unseen_lines: usize,
    pub last_total_lines: usize,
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
            info: None,
            running: None,
            items: ItemList::default(),
            scroll: 0,
            max_scroll: 0,
            auto_scroll: true,
            composer: Vec::new(),
            composer_cursor: 0,
            attachments: Vec::new(),
            next_image_id: 0,
            transcript_images: Vec::new(),
            composer_area: Rect::default(),
            composer_hit_lines: Vec::new(),
            image_picker: ImagePicker::halfblocks(),
            followups: Vec::new(),
            models: Vec::new(),
            model_error: None,
            peers: Vec::new(),
            messages: Vec::new(),
            peer_alerts: Vec::new(),
            peers_overlay: None,
            stats_overlay: None,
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
            cost_usd: None,
            model_effort: None,
            last_peer_refresh: Instant::now(),
            last_models_refresh: None,
            picker: None,
            pending_delete: None,
            ctrl_c_at: None,
            slash_selected: 0,
            input_history: Vec::new(),
            history_index: None,
            history_draft: String::new(),
            expand_all_cells: false,
            expand_all_reasoning: false,
            click_regions: Vec::new(),
            drag_start: None,
            pending_click: None,
            selection: None,
            hover: None,
            screen_cells: Vec::new(),
            render_cache: RenderCache::default(),
            unseen_lines: 0,
            last_total_lines: 0,
        }
    }

    pub fn composer_text(&self) -> String {
        self.composer
            .iter()
            .filter_map(|piece| match piece {
                ComposerPiece::Char(ch) => Some(*ch),
                ComposerPiece::Image(_) => None,
            })
            .collect()
    }

    pub fn clear_composer(&mut self) {
        self.composer.clear();
        self.composer_cursor = 0;
        self.attachments.clear();
        self.slash_selected = 0;
        self.history_index = None;
    }

    pub fn attach_image(&mut self, name: String, data: &[u8]) -> Result<(), String> {
        if self.attachments.len() >= images::MAX_IMAGES {
            return Err(format!("at most {} images per message", images::MAX_IMAGES));
        }
        let prepared = images::prepare(data, images::MAX_OUTPUT_BYTES)?;
        self.next_image_id = self.next_image_id.wrapping_add(1).max(1);
        let id = self.next_image_id;
        self.attachments.push(ComposerImage { id, name, prepared });
        let at = self.composer_cursor.min(self.composer.len());
        let prev_needs_space = at > 0
            && !matches!(
                self.composer[at - 1],
                ComposerPiece::Char(ch) if ch.is_whitespace()
            );
        let next_needs_space = at < self.composer.len()
            && !matches!(
                self.composer[at],
                ComposerPiece::Char(ch) if ch.is_whitespace()
            );
        let mut inserted = Vec::new();
        if prev_needs_space {
            inserted.push(ComposerPiece::Char(' '));
        }
        inserted.push(ComposerPiece::Image(id));
        if next_needs_space {
            inserted.push(ComposerPiece::Char(' '));
        }
        let count = inserted.len();
        self.composer.splice(at..at, inserted);
        self.composer_cursor = at + count;
        self.slash_selected = 0;
        self.history_index = None;
        Ok(())
    }

    pub fn take_composer_images(&mut self) -> Vec<ComposerImage> {
        let ids: Vec<u64> = self
            .composer
            .iter()
            .filter_map(|piece| match piece {
                ComposerPiece::Image(id) => Some(*id),
                ComposerPiece::Char(_) => None,
            })
            .collect();
        let attachments = std::mem::take(&mut self.attachments);
        let mut by_id: std::collections::HashMap<u64, ComposerImage> = attachments
            .into_iter()
            .map(|image| (image.id, image))
            .collect();
        ids.into_iter().filter_map(|id| by_id.remove(&id)).collect()
    }

    pub fn set_composer_draft(&mut self, text: &str, images: Vec<ComposerImage>) {
        self.composer = text.chars().map(ComposerPiece::Char).collect();
        self.attachments = images;
        for image in &self.attachments {
            self.next_image_id = self.next_image_id.max(image.id);
            if self.composer.last().is_some_and(
                |piece| !matches!(piece, ComposerPiece::Char(ch) if ch.is_whitespace()),
            ) {
                self.composer.push(ComposerPiece::Char(' '));
            }
            self.composer.push(ComposerPiece::Image(image.id));
        }
        self.composer_cursor = self.composer.len();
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
                            Some(self.image_picker.new_resize_protocol(image))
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
        let area = self.composer_area;
        if column < area.x
            || column >= area.x + area.width
            || row < area.y
            || row >= area.y + area.height
        {
            return false;
        }
        let Some(line) = self
            .composer_hit_lines
            .iter()
            .min_by_key(|line| line.y.abs_diff(row))
        else {
            self.composer_cursor = self.composer.len();
            return true;
        };
        if let Some((_, cursor)) = line
            .boundaries
            .iter()
            .min_by_key(|(x, _)| (x.abs_diff(column), std::cmp::Reverse(*x)))
        {
            self.composer_cursor = (*cursor).min(self.composer.len());
        }
        self.slash_selected = 0;
        true
    }

    fn remove_composer_piece_image(&mut self, piece: ComposerPiece) {
        if let ComposerPiece::Image(id) = piece {
            self.attachments.retain(|image| image.id != id);
        }
    }

    pub fn insert_char(&mut self, ch: char) {
        let at = self.composer_cursor.min(self.composer.len());
        self.composer.insert(at, ComposerPiece::Char(ch));
        self.composer_cursor = at + 1;
        self.slash_selected = 0;
        self.history_index = None;
    }

    pub fn insert_str(&mut self, text: &str) {
        let at = self.composer_cursor.min(self.composer.len());
        let pieces: Vec<ComposerPiece> = text.chars().map(ComposerPiece::Char).collect();
        let count = pieces.len();
        self.composer.splice(at..at, pieces);
        self.composer_cursor = at + count;
        self.slash_selected = 0;
        self.history_index = None;
    }

    pub fn backspace(&mut self) {
        if self.composer_cursor > 0 && !self.composer.is_empty() {
            self.composer_cursor -= 1;
            let piece = self.composer.remove(self.composer_cursor);
            self.remove_composer_piece_image(piece);
            self.slash_selected = 0;
            self.history_index = None;
        }
    }

    pub fn delete(&mut self) {
        if self.composer_cursor < self.composer.len() {
            let piece = self.composer.remove(self.composer_cursor);
            self.remove_composer_piece_image(piece);
            self.slash_selected = 0;
            self.history_index = None;
        }
    }

    pub fn record_history(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        if self.input_history.last().map(String::as_str) != Some(text) {
            self.input_history.push(text.to_string());
            if self.input_history.len() > 100 {
                self.input_history.remove(0);
            }
        }
        self.history_index = None;
        self.history_draft.clear();
    }

    pub fn set_composer_text(&mut self, text: &str) {
        let images: Vec<ComposerPiece> = self
            .composer
            .iter()
            .filter(|piece| matches!(piece, ComposerPiece::Image(_)))
            .cloned()
            .collect();
        self.composer = text.chars().map(ComposerPiece::Char).collect();
        self.composer.extend(images);
        self.composer_cursor = self.composer.len();
        self.slash_selected = 0;
    }

    pub fn history_prev(&mut self) {
        if self.input_history.is_empty() {
            return;
        }
        if self.history_index.is_none() {
            self.history_draft = self.composer_text();
            self.history_index = Some(self.input_history.len());
        }
        let index = self.history_index.unwrap_or(0).saturating_sub(1);
        if let Some(text) = self.input_history.get(index).cloned() {
            self.history_index = Some(index);
            self.set_composer_text(&text);
        }
    }

    pub fn history_next(&mut self) {
        let Some(index) = self.history_index else {
            return;
        };
        if index + 1 < self.input_history.len() {
            let next = index + 1;
            if let Some(text) = self.input_history.get(next).cloned() {
                self.history_index = Some(next);
                self.set_composer_text(&text);
            }
        } else {
            let draft = self.history_draft.clone();
            self.history_index = None;
            self.set_composer_text(&draft);
        }
    }

    pub fn delete_word_back(&mut self) {
        while self.composer_cursor > 0
            && matches!(
                self.composer[self.composer_cursor - 1],
                ComposerPiece::Char(ch) if ch.is_whitespace()
            )
        {
            self.composer_cursor -= 1;
            self.composer.remove(self.composer_cursor);
        }
        while self.composer_cursor > 0 {
            match self.composer[self.composer_cursor - 1] {
                ComposerPiece::Char(ch) if !ch.is_whitespace() => {
                    self.composer_cursor -= 1;
                    self.composer.remove(self.composer_cursor);
                }
                ComposerPiece::Image(_) => {
                    self.composer_cursor -= 1;
                    let piece = self.composer.remove(self.composer_cursor);
                    self.remove_composer_piece_image(piece);
                    break;
                }
                ComposerPiece::Char(_) => break,
            }
        }
        self.slash_selected = 0;
        self.history_index = None;
    }

    pub fn scroll_up(&mut self, lines: usize) {
        if self.max_scroll == 0 {
            return;
        }
        self.scroll = self.scroll.saturating_sub(lines);
        self.auto_scroll = false;
    }

    pub fn scroll_down(&mut self, lines: usize) {
        if self.auto_scroll {
            return;
        }
        self.scroll = (self.scroll.saturating_add(lines)).min(self.max_scroll);
        if self.scroll >= self.max_scroll {
            self.auto_scroll = true;
            self.unseen_lines = 0;
        }
    }

    pub fn follow_bottom(&mut self) {
        self.auto_scroll = true;
        self.unseen_lines = 0;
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
        self.composer_cursor = self.composer_cursor.saturating_sub(1);
    }

    pub fn move_right(&mut self) {
        if self.composer_cursor < self.composer.len() {
            self.composer_cursor += 1;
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
        let profile = dot_code_peering::read_profile(&handle.session.dir);
        self.info = Some(ActiveInfo {
            session_id: meta.id.clone(),
            title: meta.title.clone(),
            name: profile.name.or_else(|| meta.name.clone()),
            role: profile.role.or_else(|| meta.role.clone()),
            cwd: PathBuf::from(&meta.cwd),
            tool: meta.tool.clone(),
            model: meta.model.clone(),
            effort: meta.reasoning_effort.clone(),
            dir: handle.session.dir.clone(),
        });
        self.cwd_for_new = PathBuf::from(&meta.cwd);
        if reload_history {
            self.items.replace(history_from_session(&handle.session));
            self.scroll = 0;
            self.auto_scroll = true;
            self.unseen_lines = 0;
            self.last_total_lines = 0;
            self.render_cache = RenderCache::default();
            self.peers_overlay = None;
            self.stats_overlay = None;
            self.search = None;
            self.selection = None;
            self.context_tokens = 0;
            self.context_window = None;
            self.output_tokens = 0;
            self.input_tokens = 0;
            self.cached_tokens = 0;
            self.cost_usd = None;
        }
        self.available_tools = handle
            .runtime
            .manifests()
            .keys()
            .cloned()
            .collect::<Vec<_>>();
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
    }

    pub fn sync_info_from_active(&mut self) {
        if let Some(handle) = &self.active {
            let meta = &handle.session.meta;
            let profile = dot_code_peering::read_profile(&handle.session.dir);
            self.info = Some(ActiveInfo {
                session_id: meta.id.clone(),
                title: meta.title.clone(),
                name: profile.name.or_else(|| meta.name.clone()),
                role: profile.role.or_else(|| meta.role.clone()),
                cwd: PathBuf::from(&meta.cwd),
                tool: meta.tool.clone(),
                model: meta.model.clone(),
                effort: meta.reasoning_effort.clone(),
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
        let images: Vec<ComposerPiece> = self
            .composer
            .iter()
            .filter(|piece| matches!(piece, ComposerPiece::Image(_)))
            .cloned()
            .collect();
        self.composer = format!("/{}", command.name)
            .chars()
            .map(ComposerPiece::Char)
            .collect();
        if command.takes_arg {
            self.composer.push(ComposerPiece::Char(' '));
        }
        self.composer.extend(images);
        self.composer_cursor = self.composer.len();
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
            PickerKind::Peers => {
                self.refresh_peers();
                let now = dot_code_peering::now_ms();
                let self_id = self.info.as_ref().map(|info| info.session_id.clone());
                let mut items = Vec::new();
                for member in &self.peers {
                    if Some(&member.session_id) == self_id.as_ref() {
                        continue;
                    }
                    let online = PeerSession::online(member, now);
                    let label = dot_code_peering::member_label(member);
                    let short = member.session_id.chars().take(8).collect::<String>();
                    let mut detail = String::new();
                    if !member.role.trim().is_empty() {
                        detail.push_str(&format!("role: {} · ", member.role));
                    }
                    if !member.plan.trim().is_empty() {
                        detail.push_str(&format!("plan: {} · ", member.plan.replace('\n', " ")));
                    }
                    if !member.last_edit_summary.trim().is_empty() {
                        detail.push_str(&format!("last edit: {} · ", member.last_edit_summary));
                    }
                    detail.push_str(&format!("gen {}", member.generation));
                    items.push(PickerItem {
                        value: member.session_id.clone(),
                        label: format!(
                            "{label} ({short}) · {}",
                            if online {
                                member.status.as_str()
                            } else {
                                "offline"
                            }
                        ),
                        detail,
                    });
                }
                if let Some(info) = &self.info {
                    let root = peers_root(self.home.root(), &info.cwd);
                    let events = dot_code_peering::query_events(
                        &root,
                        &dot_code_peering::EventQuery {
                            since: None,
                            limit: 8,
                            kind: None,
                            from: None,
                        },
                    );
                    for event in events.into_iter().rev() {
                        let from = if event.from_name.trim().is_empty() {
                            event.from.chars().take(8).collect::<String>()
                        } else {
                            event.from_name.clone()
                        };
                        items.push(PickerItem {
                            value: format!("event-{}", event.id),
                            label: format!("{} · {from}", event.kind),
                            detail: dot_code_peering::summarize_event(&event),
                        });
                    }
                }
                for message in self.messages.iter().rev().take(8) {
                    let short = if message.from_name.trim().is_empty() {
                        message.from.chars().take(8).collect::<String>()
                    } else {
                        format!(
                            "{} ({})",
                            message.from_name,
                            message.from.chars().take(8).collect::<String>()
                        )
                    };
                    items.push(PickerItem {
                        value: format!("msg-{}", message.id),
                        label: format!("message from {short}"),
                        detail: message.text.clone(),
                    });
                }
                for (index, alert) in self.peer_alerts.iter().rev().take(4).enumerate() {
                    items.push(PickerItem {
                        value: format!("alert-{index}"),
                        label: "conflict alert".to_string(),
                        detail: alert.clone(),
                    });
                }
                if items.is_empty() {
                    return Err(
                        "No peers, messages or conflict alerts in this workspace".to_string()
                    );
                }
                self.picker = Some(Picker::new(PickerKind::Peers, items, None));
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
        self.peers_overlay.as_ref().or(self.stats_overlay.as_ref())
    }

    pub fn active_overlay_mut(&mut self) -> Option<&mut ListOverlay> {
        if self.peers_overlay.is_some() {
            self.peers_overlay.as_mut()
        } else {
            self.stats_overlay.as_mut()
        }
    }

    pub fn close_overlays(&mut self) {
        self.peers_overlay = None;
        self.stats_overlay = None;
    }

    pub fn open_peers_overlay(&mut self) -> Result<(), String> {
        self.refresh_peers();
        let now = dot_code_peering::now_ms();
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
            let label_name = dot_code_peering::member_label(member);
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
            let events = dot_code_peering::query_events(
                &root,
                &dot_code_peering::EventQuery {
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
                let summary = dot_code_peering::summarize_event(&event);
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
            let seen = dot_code_peering::read_seen(&info.dir);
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
        self.peers_overlay = Some(ListOverlay::new(OverlayKind::Peers, items, String::new()));
        Ok(())
    }

    pub fn open_stats_overlay(&mut self) -> Result<(), String> {
        let Some(info) = self.info.as_ref() else {
            return Err("No active session".to_string());
        };
        let records = read_session_metrics(&info.dir);
        if records.is_empty() {
            return Err("No harness metrics recorded yet for this session".to_string());
        }
        let summary = aggregate(&records);
        let tool_bits = summary
            .by_tool
            .iter()
            .map(|(tool, stats)| format!("{tool} {}", stats.calls))
            .collect::<Vec<_>>()
            .join(" · ");
        let action_bits = summary
            .by_action_category
            .iter()
            .map(|(category, stats)| format!("{category} {}", stats.calls))
            .collect::<Vec<_>>()
            .join(" · ");
        let edits_bit = if summary.edited_files > 0 {
            format!(
                " · edited {} (+{} -{})",
                summary.edited_files, summary.lines_added, summary.lines_removed
            )
        } else {
            String::new()
        };
        let header = format!(
            "turns {} (ok {} · cancel {} · err {}) · total {:.1}s · requests {} · tools {} · in/out/cached {} / {} / {} · stale {} · posthoc {}{}\n{}\nactions: {}",
            summary.turns,
            summary.completed,
            summary.cancelled,
            summary.errors,
            summary.duration_ms as f64 / 1000.0,
            summary.model_requests,
            summary.tool_calls,
            summary.input_tokens,
            summary.output_tokens,
            summary.cached_tokens,
            summary.stale_conflicts,
            summary.posthoc_conflicts,
            edits_bit,
            if tool_bits.is_empty() {
                "tools: -".to_string()
            } else {
                format!("tools: {tool_bits}")
            },
            if action_bits.is_empty() {
                "-".to_string()
            } else {
                action_bits
            }
        );
        let mut items = Vec::new();
        for record in records.iter().rev() {
            let label = format!(
                "{} · {} steps · {:.2}s · {} calls",
                record.status,
                record.steps,
                record.duration_ms as f64 / 1000.0,
                record.tool_calls.len()
            );
            let mut detail = String::new();
            detail.push_str("session\n");
            detail.push_str(&format!("  id      {}\n", record.session_id));
            detail.push_str(&format!("  model   {}\n", record.model));
            detail.push_str(&format!(
                "  modes   {} ({})\n",
                record.tools_enabled.join(", "),
                if record.auto_tools { "auto" } else { "fixed" }
            ));
            detail.push_str(&format!(
                "  effort  {}\n",
                record.effort.as_deref().unwrap_or("auto")
            ));
            detail.push_str(&format!(
                "  time    {:.2}s · {} steps\n\n",
                record.duration_ms as f64 / 1000.0,
                record.steps
            ));

            detail.push_str("usage\n");
            detail.push_str(&format!(
                "  tokens  in {} · out {} · cached {}\n",
                compact_count(record.usage.input_tokens),
                compact_count(record.usage.output_tokens),
                compact_count(record.usage.cached_tokens)
            ));
            let cache_rate = if record.usage.input_tokens > 0 {
                record.usage.cached_tokens as f64 / record.usage.input_tokens as f64 * 100.0
            } else {
                0.0
            };
            let request_ms: u64 = record
                .requests
                .iter()
                .map(|request| request.duration_ms)
                .sum();
            let token_rate = if request_ms > 0 {
                record.usage.output_tokens as f64 / (request_ms as f64 / 1000.0)
            } else {
                0.0
            };
            detail.push_str(&format!(
                "  cache   {:.1}% · speed {:.1} tok/s\n",
                cache_rate, token_rate
            ));
            detail.push_str(&format!(
                "  cost    {}\n\n",
                record
                    .cost_usd
                    .map(|cost| format!("${cost:.4}"))
                    .unwrap_or_else(|| "n/a".to_string())
            ));

            detail.push_str("conflicts\n");
            detail.push_str(&format!(
                "  stale {} · posthoc {}\n",
                record.stale_conflicts, record.posthoc_conflicts
            ));
            detail.push_str(&format!(
                "  retries {} · provider errors {}\n",
                record.provider_retries, record.provider_errors
            ));
            detail.push_str(&format!(
                "  context reloads {} · rollbacks {} · effort changes {}\n\n",
                record.context_reloads, record.context_rollbacks, record.effort_changes
            ));
            if record.edited_files > 0 || record.lines_added > 0 || record.lines_removed > 0 {
                detail.push_str(&format!(
                    "edited files {} · +{} -{}\n\n",
                    record.edited_files, record.lines_added, record.lines_removed
                ));
            }

            detail.push_str(&format!("requests ({})\n", record.requests.len()));
            for request in &record.requests {
                let first = request
                    .first_delta_ms
                    .map(|ms| format!("{:.2}s", ms as f64 / 1000.0))
                    .unwrap_or_else(|| "-".to_string());
                let speed = if request.duration_ms > 0 {
                    request.output_tokens as f64 / (request.duration_ms as f64 / 1000.0)
                } else {
                    0.0
                };
                detail.push_str(&format!(
                    "  step {} · {:.2}s · {:.1} tok/s · first {}\n",
                    request.step,
                    request.duration_ms as f64 / 1000.0,
                    speed,
                    first
                ));
                detail.push_str(&format!(
                    "    calls {} · in {} · out {} · cached {}\n",
                    request.tool_calls,
                    compact_count(request.input_tokens),
                    compact_count(request.output_tokens),
                    compact_count(request.cached_tokens)
                ));
                detail.push_str(&format!(
                    "    text {}c · reasoning {}c\n",
                    request.text_chars, request.reasoning_chars
                ));
            }
            detail.push('\n');
            detail.push_str(&format!("tools ({})\n", record.tool_calls.len()));
            for call in &record.tool_calls {
                let ok = call.status == 0 && !call.conflict;
                detail.push_str(&format!("  {}:{}\n", call.tool, call.action));
                detail.push_str(&format!(
                    "    {} · {:.0}ms\n",
                    if ok { "ok" } else { "failed" },
                    call.duration_ms
                ));
                if !call.description.is_empty() {
                    detail.push_str(&format!("    desc {}\n", call.description));
                }
                detail.push_str(&format!(
                    "    code {}c/{}l · out {}c · edit {}\n",
                    call.code_chars, call.code_lines, call.output_chars, call.editing_count
                ));
                if call.files_edited > 0 || call.lines_added > 0 || call.lines_removed > 0 {
                    detail.push_str(&format!(
                        "    files {} · +{} -{}\n",
                        call.files_edited, call.lines_added, call.lines_removed
                    ));
                }
                let mut flags = Vec::new();
                if let Some(timeout) = call.timeout_s {
                    flags.push(format!("timeout {timeout}s"));
                }
                if call.conflict {
                    flags.push("stale-rejected".to_string());
                }
                if call.posthoc_conflict {
                    flags.push("posthoc".to_string());
                }
                if call.bindings_count > 0 {
                    flags.push(format!("bindings {}", call.bindings_count));
                }
                if call.has_table {
                    flags.push("table".to_string());
                }
                if !flags.is_empty() {
                    detail.push_str(&format!("    {}\n", flags.join(" · ")));
                }
            }
            items.push(OverlayItem {
                section: "Turns",
                label,
                detail,
                badge: format!("turn #{}", record.turn),
                summary: String::new(),
                timestamp_ms: Some(record.started_at_ms),
                peer_online: None,
            });
        }
        let durations: Vec<u64> = records.iter().map(|record| record.duration_ms).collect();
        let mut overlay = ListOverlay::new(OverlayKind::Stats, items, header);
        overlay.stats = Some(summary);
        overlay.sparkline = durations;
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
                let handle = self.active.as_mut().ok_or_else(|| {
                    "Wait for the current turn to finish before changing model".to_string()
                })?;
                handle
                    .session
                    .set_model(Some(value))
                    .map_err(|error| format!("model change failed: {error}"))?;
                self.sync_info_from_active();
                Ok(format!("model set to {value}"))
            }
            PickerKind::Effort => {
                let handle = self.active.as_mut().ok_or_else(|| {
                    "Wait for the current turn to finish before changing effort".to_string()
                })?;
                let effort = if value.trim().is_empty() {
                    None
                } else {
                    Some(value)
                };
                handle
                    .session
                    .set_reasoning_effort(effort)
                    .map_err(|error| format!("effort change failed: {error}"))?;
                self.model_effort = None;
                self.sync_info_from_active();
                Ok(if value.trim().is_empty() {
                    "effort reset to provider default".to_string()
                } else {
                    format!("effort set to {value}")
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
                let peer = session
                    .open_peer(&self.home)
                    .map_err(|error| format!("cannot join peers: {error}"))?;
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
            PickerKind::Context | PickerKind::Peers | PickerKind::Queue => Ok(String::new()),
        }
    }

    pub fn refresh_models(&mut self) {
        match dot_code_host::provider::list_models(&self.config) {
            Ok(models) => {
                self.models = models;
                self.model_error = None;
                self.last_models_refresh = Some(Instant::now());
                if self.context_window.is_none() {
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

    pub fn refresh_peers(&mut self) {
        let Some(info) = &self.info else {
            self.peers.clear();
            self.messages.clear();
            return;
        };
        let root = peers_root(self.home.root(), &info.cwd);
        self.peers = read_members_in(&root);
        self.messages = read_inbox(self.home.root(), &info.cwd, &info.session_id);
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
                dot_code_peering::now_ms() as i64,
                self.expand_all_reasoning,
            )));
        }
        self.active_turn_mut().expect("active turn exists")
    }

    pub fn apply_event(&mut self, event: AgentEvent) {
        match event {
            AgentEvent::TurnStarted { started_at_ms } => {
                self.status = "thinking".to_string();
                self.ticket = 0;
                self.items.push(Item::Turn(TurnView::new(
                    started_at_ms as i64,
                    self.expand_all_reasoning,
                )));
            }
            AgentEvent::UserMessage { .. } => {}
            AgentEvent::TextDelta { delta } => {
                if let Some(turn) = self.active_turn_mut() {
                    turn.pending_text.push_str(&delta);
                }
            }
            AgentEvent::ReasoningDelta { delta } => {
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
                            cell.output = output_preview;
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
                self.status = "thinking".to_string();
            }
            AgentEvent::UsageUpdated {
                usage,
                context_tokens,
                context_window,
                cost_usd,
            } => {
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
                self.peer_alerts.push(message.clone());
                if self.peer_alerts.len() > 20 {
                    self.peer_alerts.remove(0);
                }
                self.items.push(Item::PeerConflict(message));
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
                            WorkItem::Narration(_) => {}
                        }
                    }
                }
                _ => {}
            }
        }
    }

    pub fn latest_bindings(&self) -> BTreeMap<String, Vec<dot_code_protocol::Binding>> {
        let mut bindings: BTreeMap<String, Vec<dot_code_protocol::Binding>> = BTreeMap::new();
        for item in &self.items {
            match item {
                Item::Cell(cell) => {
                    if !cell.bindings.is_empty() {
                        bindings.insert(cell.tool.clone(), cell.bindings.clone());
                    }
                }
                Item::Turn(turn) => {
                    for work in &turn.work {
                        if let WorkItem::Activity(activity) = work {
                            for cell in &activity.cells {
                                if !cell.bindings.is_empty() {
                                    bindings.insert(cell.tool.clone(), cell.bindings.clone());
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        for name in &self.available_tools {
            bindings.entry(name.clone()).or_default();
        }
        bindings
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
        self.scroll = 0;
        self.max_scroll = 0;
        self.auto_scroll = true;
        self.unseen_lines = 0;
        self.last_total_lines = 0;
        self.render_cache = RenderCache::default();
        self.peers_overlay = None;
        self.stats_overlay = None;
        self.search = None;
        self.selection = None;
        self.refresh_context();
        Ok(())
    }
}

fn session_manager_items(
    sessions: &[SessionMeta],
    current_id: Option<&str>,
    home: &Home,
) -> Vec<PickerItem> {
    sessions
        .iter()
        .map(|meta| {
            let mut item = session_picker_item(meta, home);
            if meta.archived {
                item.label.push_str("  [archived]");
            }
            if current_id == Some(meta.id.as_str()) {
                item.label.push_str("  (current)");
            }
            item
        })
        .collect()
}

fn context_picker_items(context_items: &[serde_json::Value]) -> Vec<PickerItem> {
    context_items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let kind = item
                .get("type")
                .and_then(|value| value.as_str())
                .unwrap_or("?");
            let label = match kind {
                "message" => format!(
                    "#{} message[{}]",
                    index + 1,
                    item.get("role")
                        .and_then(|value| value.as_str())
                        .unwrap_or("?")
                ),
                "function_call" => format!(
                    "#{} call {}",
                    index + 1,
                    item.get("name")
                        .and_then(|value| value.as_str())
                        .unwrap_or("?")
                ),
                "function_call_output" => format!("#{} output", index + 1),
                other => format!("#{} {other}", index + 1),
            };
            let preview = if kind == "message" {
                context::item_text(item)
            } else if kind == "function_call" {
                item.get("arguments")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string()
            } else {
                item.get("output")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            let tokens = context::estimate_tokens(std::slice::from_ref(item));
            PickerItem {
                value: index.to_string(),
                label,
                detail: format!("{tokens} tok · {}", preview.replace('\n', " ⏎ ")),
            }
        })
        .collect()
}

fn session_picker_item(meta: &SessionMeta, home: &Home) -> PickerItem {
    let short = meta.id.chars().take(8).collect::<String>();
    let mut detail = format!("{short}");
    let profile = dot_code_peering::read_profile(&home.session_dir(&meta.id));
    let name = profile.name.or_else(|| meta.name.clone());
    let role = profile.role.or_else(|| meta.role.clone());
    if let Some(name) = name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        detail.push_str(&format!(" · name {name}"));
    }
    if let Some(role) = role
        .as_deref()
        .map(str::trim)
        .filter(|role| !role.is_empty())
    {
        detail.push_str(&format!(" · role {role}"));
    }
    detail.push_str(&format!(" · {}", meta.tool));
    if !meta.cwd.is_empty() {
        detail.push_str(&format!(" · {}", meta.cwd));
    }
    if let Some(model) = &meta.model {
        detail.push_str(&format!(" · {model}"));
    }
    if let Some(effort) = &meta.reasoning_effort {
        detail.push_str(&format!(" · effort {effort}"));
    }
    PickerItem {
        value: meta.id.clone(),
        label: meta.title.clone(),
        detail,
    }
}

fn compact_count(value: u64) -> String {
    if value < 1000 {
        return value.to_string();
    }
    if value < 1_000_000 {
        let scaled = value as f64 / 1000.0;
        if (scaled.fract() * 10.0).round() == 0.0 {
            format!("{scaled:.0}k")
        } else {
            format!("{scaled:.1}k")
        }
    } else {
        let scaled = value as f64 / 1_000_000.0;
        if (scaled.fract() * 10.0).round() == 0.0 {
            format!("{scaled:.0}M")
        } else {
            format!("{scaled:.1}M")
        }
    }
}

fn truncate_inline(text: &str, max_chars: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max_chars {
        line
    } else {
        let mut out: String = line.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

fn user_message_images(item: &serde_json::Value) -> Vec<ImageSummary> {
    let Some(parts) = item.get("content").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    let mut images = Vec::new();
    for part in parts {
        if part.get("type").and_then(serde_json::Value::as_str) != Some("input_image") {
            continue;
        }
        let index = images.len() + 1;
        let raw = part.get("image_url");
        let url = match raw {
            Some(serde_json::Value::String(url)) => Some(url.as_str()),
            Some(serde_json::Value::Object(source)) => {
                source.get("url").and_then(serde_json::Value::as_str)
            }
            _ => None,
        };
        let summary = match url.map(images::parse_image_url) {
            Some(Ok(images::ImageUrl::Data {
                mime, decoded_len, ..
            })) => ImageSummary {
                name: format!("image {index}"),
                mime: mime.to_string(),
                bytes: decoded_len as u64,
                original_bytes: 0,
                resized: false,
                width: 0,
                height: 0,
                data_url: url.map(str::to_string),
            },
            Some(Ok(images::ImageUrl::Remote(_))) => ImageSummary {
                name: format!("image {index}"),
                mime: "remote".to_string(),
                bytes: 0,
                original_bytes: 0,
                resized: false,
                width: 0,
                height: 0,
                data_url: None,
            },
            _ => ImageSummary {
                name: format!("image {index}"),
                mime: "unknown".to_string(),
                bytes: 0,
                original_bytes: 0,
                resized: false,
                width: 0,
                height: 0,
                data_url: None,
            },
        };
        images.push(summary);
    }
    images
}

enum ParsedEntry {
    User {
        text: String,
        images: Vec<ImageSummary>,
    },
    Assistant(String),
    Cell(CellView),
}

pub fn history_from_session(session: &Session) -> Vec<Item> {
    let text = match std::fs::read_to_string(session.dir.join("transcript.json")) {
        Ok(text) => text,
        Err(_) => return Vec::new(),
    };
    let Ok(context) = serde_json::from_str::<ContextFile>(&text) else {
        return Vec::new();
    };
    let edits_map = read_session_edits(&session.dir);
    let metrics = read_session_metrics(&session.dir);
    let thinking = read_session_thinking(&session.dir);
    let mut entries: Vec<ParsedEntry> = Vec::new();
    for item in &context.items {
        let kind = item
            .get("type")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        match kind {
            "message" => {
                let role = item
                    .get("role")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                let text = context::item_text(item);
                let images = user_message_images(item);
                if role == "user" && (!text.trim().is_empty() || !images.is_empty()) {
                    entries.push(ParsedEntry::User { text, images });
                } else if role == "assistant" && !text.trim().is_empty() {
                    if let Some(ParsedEntry::Assistant(existing)) = entries.last_mut() {
                        existing.push_str(&text);
                    } else {
                        entries.push(ParsedEntry::Assistant(text));
                    }
                }
            }
            "function_call" => {
                let call_id = item
                    .get("call_id")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string();
                let tool = item
                    .get("name")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string();
                let arguments = item
                    .get("arguments")
                    .and_then(|value| value.as_str())
                    .unwrap_or("{}");
                let parsed = serde_json::from_str::<serde_json::Value>(arguments).ok();
                let action = parsed
                    .as_ref()
                    .and_then(|value| value.get("action"))
                    .and_then(|value| value.as_str())
                    .unwrap_or("eval")
                    .to_string();
                let description = parsed
                    .as_ref()
                    .and_then(|value| value.get("description"))
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string();
                let code = parsed
                    .as_ref()
                    .and_then(|value| value.get("code"))
                    .and_then(|value| value.as_str())
                    .map(ToString::to_string)
                    .unwrap_or_else(|| arguments.to_string());
                let editing = parsed
                    .as_ref()
                    .and_then(|value| value.get("editing"))
                    .and_then(|value| value.as_array())
                    .map(|values| {
                        values
                            .iter()
                            .filter_map(|value| value.as_str().map(ToString::to_string))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                entries.push(ParsedEntry::Cell(CellView {
                    call_id,
                    tool,
                    action,
                    description,
                    code,
                    editing,
                    edits: Vec::new(),
                    running: false,
                    status: 0,
                    output: String::new(),
                    output_path: String::new(),
                    duration_ms: 0,
                    bindings: Vec::new(),
                    table: None,
                    conflict: false,
                    expanded: false,
                    output_expanded: false,
                    expanded_diffs: BTreeSet::new(),
                }));
            }
            "function_call_output" => {
                let call_id = item
                    .get("call_id")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                let output = item
                    .get("output")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string();
                let failed = output.starts_with("[exit status")
                    || output.starts_with("[conflict]")
                    || output.starts_with("[worker error]")
                    || output.starts_with("[invalid editing paths]");
                if let Some(ParsedEntry::Cell(cell)) = entries.iter_mut().rev().find(
                    |entry| matches!(entry, ParsedEntry::Cell(cell) if cell.call_id == call_id),
                ) {
                    cell.status = if failed { 1 } else { 0 };
                    cell.output = output;
                    cell.conflict = cell.output.starts_with("[conflict]");
                    cell.edits = edits_map
                        .get(call_id)
                        .cloned()
                        .unwrap_or_else(|| parse_diff_edits(&cell.output));
                    if failed || !cell.edits.is_empty() {
                        cell.expanded = true;
                    }
                }
            }
            _ => {}
        }
    }
    build_history_items(entries, &metrics, &thinking)
}

fn build_history_items(
    entries: Vec<ParsedEntry>,
    metrics: &[dot_code_core::metrics::TurnMetrics],
    thinking: &[dot_code_core::thinking::TurnThinking],
) -> Vec<Item> {
    let mut items = Vec::new();
    let mut metric_index = 0usize;
    let mut index = 0usize;
    while index < entries.len() {
        if let ParsedEntry::User { text, images } = &entries[index] {
            items.push(Item::User {
                text: text.clone(),
                images: images.clone(),
            });
            index += 1;
            continue;
        }
        let start = index;
        while index < entries.len() && !matches!(entries[index], ParsedEntry::User { .. }) {
            index += 1;
        }
        let segment = &entries[start..index];
        let mut work_end = segment.len();
        let mut final_text = String::new();
        if let Some(ParsedEntry::Assistant(text)) = segment.last() {
            final_text = text.clone();
            work_end = work_end.saturating_sub(1);
        }
        let metric = metrics.get(metric_index);
        metric_index += 1;
        let mut turn = TurnView::new(
            metric
                .map(|record| record.started_at_ms as i64)
                .unwrap_or(0),
            false,
        );
        let blocks: Vec<ThinkingBlock> = metric
            .and_then(|record| {
                thinking
                    .iter()
                    .find(|entry| entry.started_at_ms == record.started_at_ms)
            })
            .map(|entry| entry.blocks.clone())
            .unwrap_or_default();
        let mut block_index = 0usize;
        let mut cells_seen = 0usize;
        let push_blocks = |turn: &mut TurnView, cells_seen: usize, block_index: &mut usize| {
            while *block_index < blocks.len() && blocks[*block_index].after_calls <= cells_seen {
                turn.work.push(WorkItem::Reasoning {
                    text: blocks[*block_index].text.clone(),
                    expanded: false,
                });
                *block_index += 1;
            }
        };
        for entry in &segment[..work_end] {
            push_blocks(&mut turn, cells_seen, &mut block_index);
            match entry {
                ParsedEntry::Assistant(text) => {
                    if !text.trim().is_empty() {
                        turn.work.push(WorkItem::Narration(text.clone()));
                    }
                }
                ParsedEntry::Cell(cell) => {
                    turn.push_cell(cell.clone());
                    cells_seen += 1;
                }
                ParsedEntry::User { .. } => {}
            }
        }
        while block_index < blocks.len() {
            turn.work.push(WorkItem::Reasoning {
                text: blocks[block_index].text.clone(),
                expanded: false,
            });
            block_index += 1;
        }
        turn.final_text = final_text;
        turn.running = false;
        turn.duration_ms = metric.map(|record| record.duration_ms).unwrap_or(0);
        turn.recompute_stats();
        let status = metric
            .map(|record| record.status.as_str())
            .unwrap_or("completed");
        turn.collapsed = turn.failures == 0 && status == "completed";
        items.push(Item::Turn(turn));
    }
    items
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
        app.max_scroll = 100;
        app.auto_scroll = true;
        app.apply_event(AgentEvent::TextDelta {
            delta: "first".into(),
        });
        assert!(app.auto_scroll);
        app.scroll_up(10);
        assert!(!app.auto_scroll);
        app.apply_event(AgentEvent::TextDelta {
            delta: " more".into(),
        });
        assert!(
            !app.auto_scroll,
            "streaming must preserve a scrolled-up view"
        );
        app.scroll_down(100);
        assert!(app.auto_scroll);
        app.scroll_up(1);
        app.follow_bottom();
        assert!(app.auto_scroll);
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
        let mut record = dot_code_core::metrics::TurnMetrics {
            version: 1,
            model: "fake-model".into(),
            status: "completed".into(),
            duration_ms: 1200,
            steps: 2,
            tools_enabled: vec!["bash".into()],
            tool_calls: vec![dot_code_core::metrics::ToolCallMetric {
                tool: "bash".into(),
                action: "eval".into(),
                status: 0,
                duration_ms: 40,
                description: "test run".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        dot_code_core::metrics::append_turn_metrics(&dir, &mut record).unwrap();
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
            dir,
        });
        app.open_stats_overlay().unwrap();
        let overlay = app.stats_overlay.as_ref().unwrap();
        assert_eq!(overlay.items.len(), 1);
        assert!(overlay.header.contains("turns 1"));
        assert!(overlay.header.contains("bash 1"));
        assert!(overlay.header.contains("actions: work 1"));
        let detail = &overlay.selected_item().unwrap().detail;
        assert!(detail.contains("model   fake-model"));
        assert!(detail.contains("bash:eval"));
        assert!(detail.contains("test run"));
        let overlay = app.stats_overlay.as_mut().unwrap();
        overlay.push_char('z');
        overlay.push_char('z');
        overlay.push_char('z');
        assert!(overlay.selected_item().is_none());
        overlay.backspace();
        overlay.backspace();
        overlay.backspace();
        assert_eq!(overlay.filtered.len(), 1);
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
        app.auto_scroll = false;
        app.clear_context().unwrap();
        assert!(app.items.is_empty());
        assert!(app.auto_scroll);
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
        let queued = |text: &str| QueuedMessage {
            text: text.into(),
            images: Vec::new(),
        };
        app.followups = vec![queued("one"), queued("two"), queued("three")];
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
    fn image_attachments_are_prepared_limited_and_cleared_with_composer() {
        let mut app = app();
        let png = base64::engine::general_purpose::STANDARD
            .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=")
            .unwrap();
        app.insert_str("describe this");
        app.attach_image("shot.png".into(), &png).unwrap();
        assert_eq!(app.attachments.len(), 1);
        let summary = app.attachments[0].summary();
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
        let before = app.attachments.len();
        app.backspace();
        assert_eq!(app.attachments.len(), before - 1);
        assert!(
            app.attachments
                .iter()
                .all(|image| image.name != "shot-7.png"),
            "deleting an image token removes its attachment"
        );
        assert!(!app.composer_text().contains("[Image"));
        app.clear_composer();
        assert!(app.attachments.is_empty());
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
        assert_eq!(first.attachments.len(), 2);
        let images = first.take_composer_images();
        assert_eq!(
            images
                .iter()
                .map(|image| image.name.as_str())
                .collect::<Vec<_>>(),
            vec!["one.png", "two.png"],
            "images follow token order in the composer"
        );
        assert!(first.attachments.is_empty());
        assert!(
            !first.composer_text().contains("[Image"),
            "composer_text excludes inline image tokens"
        );
        let mut second = app();
        second.insert_str("hi ");
        second.attach_image("one.png".into(), &png).unwrap();
        second.backspace();
        assert!(
            second.attachments.is_empty(),
            "backspace removes a token atomically"
        );
        assert_eq!(second.composer_text(), "hi ");
    }

    #[test]
    fn input_history_recalls_previous_entries_and_draft() {
        let mut app = app();
        app.record_history("first prompt");
        app.record_history("second prompt");
        app.record_history("second prompt");
        assert_eq!(app.input_history.len(), 2);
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
        dot_code_core::edits::record_session_edits(&session.dir, "c1", std::slice::from_ref(&edit))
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
        use dot_code_core::thinking::{ThinkingBlock, record_turn_thinking};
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
        let record = dot_code_core::metrics::TurnMetrics {
            turn: 1,
            started_at_ms: 12345,
            duration_ms: 1000,
            status: "completed".into(),
            ..Default::default()
        };
        let mut record = record;
        dot_code_core::metrics::append_turn_metrics(&session.dir, &mut record).unwrap();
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
}

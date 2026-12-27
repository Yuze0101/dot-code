//! UI-agnostic view model shared by every frontend (TUI, desktop, ...).
//! Pure data plus small helpers; no terminal/ratatui/crossterm dependencies.
use crate::core::edits::{FileEdit, edit_totals, merge_file_edits};
use crate::core::images::ImageSummary;
use crate::core::metrics::StatsSummary;
use crate::peering::Message;
use std::collections::BTreeSet;
use std::path::PathBuf;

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


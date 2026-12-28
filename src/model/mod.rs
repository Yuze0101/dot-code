//! UI-agnostic view model shared by every frontend (TUI, desktop, ...).
//! Pure data plus small helpers; no terminal/ratatui/crossterm dependencies.
pub mod event;
pub mod history;
pub mod jobs;
use crate::core::edits::{FileEdit, edit_totals, merge_file_edits};
use crate::core::images::ImageSummary;
use crate::core::metrics::StatsSummary;
use crate::peering::Message;
use std::collections::BTreeSet;
use std::ops::{Deref, DerefMut};
use std::path::PathBuf;
use std::time::Instant;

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
    Jobs,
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
    /// While running, the compact 6-line live view is the default; clicking it
    /// flips this to show the detailed work items.
    pub live_expanded: bool,
    pub running: bool,
    /// Prefix blocks finalized by a mid-turn steer/queued message keep a
    /// "Worked for" header even when no tool call ran in that prefix.
    pub show_worked_header: bool,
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
            live_expanded: false,
            running: true,
            show_worked_header: false,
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
        self.live_expanded = false;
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

/// `Vec<Item>` wrapper that tracks a per-item render stamp. Targeted mutations
/// (push, get_mut, active-turn updates) stamp only the touched item so the
/// renderer can reuse every other cached item without re-hashing the whole
/// transcript each frame. Bulk/raw `&mut` access bumps a generation that
/// invalidates all stamps.
#[derive(Default)]
pub struct ItemList {
    items: Vec<Item>,
    stamps: Vec<u64>,
    next_stamp: u64,
    generation: u64,
}

impl ItemList {
    /// Bulk-mutation generation: changes whenever the list is mutated through
    /// raw `&mut` access instead of a targeted method.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Render stamp for one item. Equal stamps mean the item has not changed
    /// since its cached render was produced.
    pub fn stamp(&self, index: usize) -> u64 {
        self.stamps.get(index).copied().unwrap_or(0)
    }

    pub fn stamps(&self) -> &[u64] {
        &self.stamps
    }

    fn fresh_stamp(&mut self) -> u64 {
        self.next_stamp = self.next_stamp.wrapping_add(1).max(1);
        self.next_stamp
    }

    fn invalidate_all(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        let stamp = self.fresh_stamp();
        self.stamps.clear();
        self.stamps.resize(self.items.len(), stamp);
    }

    /// Bump one item's render stamp. No-op for out-of-range indexes.
    pub fn touch(&mut self, index: usize) {
        let stamp = self.fresh_stamp();
        if let Some(slot) = self.stamps.get_mut(index) {
            *slot = stamp;
        }
    }

    /// Push an item and stamp only that item.
    pub fn push(&mut self, item: Item) {
        let stamp = self.fresh_stamp();
        self.stamps.push(stamp);
        self.items.push(item);
    }

    pub fn replace(&mut self, items: Vec<Item>) {
        self.items = items;
        self.invalidate_all();
    }

    /// Clear all items and render stamps.
    pub fn clear(&mut self) {
        self.items.clear();
        self.stamps.clear();
        self.generation = self.generation.wrapping_add(1);
    }

    /// Mutable access to one item: stamps only that item.
    pub fn get_mut(&mut self, index: usize) -> Option<&mut Item> {
        self.touch(index);
        self.items.get_mut(index)
    }

    /// Remove one item (used when a cancelled turn is returned to the composer).
    pub fn remove(&mut self, index: usize) -> Option<Item> {
        if index >= self.items.len() {
            return None;
        }
        self.stamps.remove(index);
        self.generation = self.generation.wrapping_add(1);
        Some(self.items.remove(index))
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
        self.invalidate_all();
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
        self.invalidate_all();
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

#[cfg(test)]
mod item_list_stamp_tests {
    use super::*;

    fn user(text: &str) -> Item {
        Item::User {
            text: text.into(),
            images: Vec::new(),
        }
    }

    #[test]
    fn push_and_get_mut_stamp_only_the_touched_item() {
        let mut items = ItemList::default();
        items.push(user("one"));
        items.push(user("two"));
        let first = items.stamp(0);
        let second = items.stamp(1);
        assert_ne!(first, second);
        let generation = items.generation();

        items.get_mut(1).unwrap();
        assert_eq!(items.stamp(0), first, "untouched item keeps its stamp");
        assert_ne!(items.stamp(1), second, "touched item gets a new stamp");
        assert_eq!(items.generation(), generation);

        items.push(user("three"));
        assert_eq!(items.stamp(0), first);
        assert_eq!(items.stamps()[0], first);
    }

    #[test]
    fn raw_mutable_access_invalidates_every_item() {
        let mut items = ItemList::default();
        items.push(user("one"));
        items.push(user("two"));
        let first = items.stamp(0);
        let second = items.stamp(1);
        let generation = items.generation();

        items[0] = user("one");
        assert_ne!(items.generation(), generation);
        assert_ne!(items.stamp(0), first);
        assert_ne!(items.stamp(1), second);
        assert_eq!(items.stamp(0), items.stamp(1));
    }
}

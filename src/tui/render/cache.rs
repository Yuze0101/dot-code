//! Render helpers.

use super::*;

pub(super) fn hash_file_edits(edits: &[FileEdit], hasher: &mut DefaultHasher) {
    edits.len().hash(hasher);
    for edit in edits {
        edit.path.hash(hasher);
        edit.status.hash(hasher);
        edit.added.hash(hasher);
        edit.removed.hash(hasher);
        edit.diff.hash(hasher);
    }
}

pub(super) fn hash_cell(cell: &CellView, spinner: &str, hasher: &mut DefaultHasher) {
    cell.call_id.hash(hasher);
    cell.tool.hash(hasher);
    cell.action.hash(hasher);
    cell.description.hash(hasher);
    cell.code.hash(hasher);
    cell.editing.hash(hasher);
    hash_file_edits(&cell.edits, hasher);
    cell.running.hash(hasher);
    cell.status.hash(hasher);
    cell.output.hash(hasher);
    cell.output_path.hash(hasher);
    cell.duration_ms.hash(hasher);
    cell.conflict.hash(hasher);
    cell.expanded.hash(hasher);
    cell.output_expanded.hash(hasher);
    cell.expanded_diffs.len().hash(hasher);
    for path in &cell.expanded_diffs {
        path.hash(hasher);
    }
    if cell.running {
        spinner.hash(hasher);
    }
    cell.bindings.hash(hasher);
    if let Some(table) = &cell.table {
        table.columns.hash(hasher);
        table.rows.hash(hasher);
        table.total_rows.hash(hasher);
        table.total_columns.hash(hasher);
        table.cached_rows.hash(hasher);
    }
}

pub(super) fn hash_work(work: &[WorkItem], spinner: &str, hasher: &mut DefaultHasher) {
    work.len().hash(hasher);
    for item in work {
        match item {
            WorkItem::Narration(text) => {
                1u8.hash(hasher);
                text.hash(hasher);
            }
            WorkItem::Reasoning { text, expanded } => {
                2u8.hash(hasher);
                text.hash(hasher);
                expanded.hash(hasher);
            }
            WorkItem::Steer { text, images } => {
                4u8.hash(hasher);
                text.hash(hasher);
                images.len().hash(hasher);
                for image in images {
                    image.name.hash(hasher);
                    image.bytes.hash(hasher);
                    image.width.hash(hasher);
                    image.height.hash(hasher);
                }
            }
            WorkItem::Activity(activity) => {
                3u8.hash(hasher);
                activity.id.hash(hasher);
                (activity.kind as u8).hash(hasher);
                activity.expanded.hash(hasher);
                activity.cells.len().hash(hasher);
                for cell in &activity.cells {
                    hash_cell(cell, spinner, hasher);
                }
            }
        }
    }
}

pub(super) fn hash_turn(turn: &TurnView, spinner: &str, hasher: &mut DefaultHasher) {
    turn.started_at_ms.hash(hasher);
    turn.duration_ms.hash(hasher);
    turn.calls.hash(hasher);
    turn.probes.hash(hasher);
    turn.failures.hash(hasher);
    hash_file_edits(&turn.files, hasher);
    turn.lines_added.hash(hasher);
    turn.lines_removed.hash(hasher);
    turn.running.hash(hasher);
    turn.collapsed.hash(hasher);
    turn.live_expanded.hash(hasher);
    if turn.running {
        // The compact live view pulses with the shared spinner phase.
        spinner.hash(hasher);
    }
    turn.pending_text.hash(hasher);
    turn.final_text.hash(hasher);
    hash_work(&turn.work, spinner, hasher);
}

pub(super) fn item_key(item: &Item, spinner: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    match item {
        Item::User { text, images } => {
            1u8.hash(&mut hasher);
            text.hash(&mut hasher);
            for image in images {
                image_summary_key(image).hash(&mut hasher);
            }
        }
        Item::Turn(turn) => {
            2u8.hash(&mut hasher);
            hash_turn(turn, spinner, &mut hasher);
        }
        Item::Notice(text) => {
            4u8.hash(&mut hasher);
            text.hash(&mut hasher);
        }
        Item::Error(text) => {
            5u8.hash(&mut hasher);
            text.hash(&mut hasher);
        }
        Item::PeerConflict(text) => {
            6u8.hash(&mut hasher);
            text.hash(&mut hasher);
        }
        Item::PeerMessage { from, text } => {
            9u8.hash(&mut hasher);
            from.hash(&mut hasher);
            text.hash(&mut hasher);
        }
        Item::ContextEdited { accepted, text } => {
            7u8.hash(&mut hasher);
            accepted.hash(&mut hasher);
            text.hash(&mut hasher);
        }
        Item::Cell(cell) => {
            8u8.hash(&mut hasher);
            hash_cell(cell, spinner, &mut hasher);
        }
    }
    hasher.finish()
}

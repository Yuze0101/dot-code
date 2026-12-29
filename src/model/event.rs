//! UI-agnostic projection of AgentEvent into the transcript view model.
//!
//! Frontends implement EventSink (state hooks) and call apply_event; all
//! event semantics live here so TUI and desktop share the same reducer.
use crate::core::agent::AgentEvent;
use crate::core::usage::Usage;
use crate::model::{CellView, Item, ItemList, TokenRateTracker, TurnView, WorkItem};
use crate::present::{conflict_ui_alert, conflict_ui_output};
use std::collections::BTreeSet;
use std::time::Instant;

pub trait EventSink {
    fn items(&mut self) -> &mut ItemList;
    fn token_rate(&mut self) -> &mut TokenRateTracker;
    fn expand_all_reasoning(&self) -> bool;
    fn expand_all_cells(&self) -> bool;
    fn reset_turn_usage(&mut self);
    fn set_status(&mut self, status: String);
    fn set_ticket(&mut self, ticket: u64);
    fn set_usage(
        &mut self,
        usage: Usage,
        context_tokens: u64,
        context_window: Option<u64>,
        cost_usd: Option<f64>,
    );
    fn set_model_effort(&mut self, effort: Option<String>);
    fn push_notice(&mut self, message: String);
    fn on_queued(&mut self, id: Option<u64>);
    fn on_peer_conflict(&mut self, alert: String);
    fn on_context_edited(&mut self);
    fn finish_turn(&mut self, status: &str);
}

pub fn active_turn_index(items: &ItemList) -> Option<usize> {
    items
        .iter()
        .rposition(|item| matches!(item, Item::Turn(turn) if turn.running))
}

pub fn active_turn_mut(items: &mut ItemList) -> Option<&mut TurnView> {
    let index = active_turn_index(items)?;
    // Targeted `get_mut` stamps only the active turn, leaving every other
    // item's cached render valid.
    match items.get_mut(index)? {
        Item::Turn(turn) => Some(turn),
        _ => None,
    }
}

pub fn ensure_turn_mut(items: &mut ItemList, expand_reasoning: bool) -> &mut TurnView {
    if active_turn_index(items).is_none() {
        items.push(Item::Turn(TurnView::new(
            crate::peering::now_ms() as i64,
            expand_reasoning,
        )));
    }
    active_turn_mut(items).expect("active turn exists")
}

fn turn_is_empty(turn: &TurnView) -> bool {
    turn.work.is_empty()
        && turn.pending_text.trim().is_empty()
        && turn.final_text.trim().is_empty()
        && turn.calls == 0
        && turn.files.is_empty()
        && turn.failures == 0
}

/// A mid-turn user message (steer or queued follow-up) closes the current work
/// block as a finished "Worked for" turn and starts a fresh live block below
/// the visible user message.
fn split_turn_for_user_message<S: EventSink + ?Sized>(
    sink: &mut S,
    text: String,
    images: Vec<crate::core::images::ImageSummary>,
) {
    let expanded = sink.expand_all_reasoning();
    let now = crate::peering::now_ms() as i64;
    let items = sink.items();
    let Some(index) = active_turn_index(items) else {
        items.push(Item::User { text, images });
        return;
    };
    let empty = matches!(items.get(index), Some(Item::Turn(turn)) if turn_is_empty(turn));
    if empty {
        items.remove(index);
    } else if let Some(Item::Turn(turn)) = items.get_mut(index) {
        let elapsed = if turn.started_at_ms > 0 {
            now.saturating_sub(turn.started_at_ms) as u64
        } else {
            0
        };
        turn.finish("completed", elapsed);
        turn.show_worked_header = true;
    }
    items.push(Item::User { text, images });
    items.push(Item::Turn(TurnView::new(now, expanded)));
}

/// Insert a peer message into the transcript like a user message. When a turn
/// is in flight, close its current work block as a collapsed "Worked" header
/// (like a mid-turn steer) and open a fresh live block below so streaming
/// continues after the message instead of growing the block above it.
pub fn push_peer_message<S: EventSink + ?Sized>(sink: &mut S, from: String, text: String) {
    let expanded = sink.expand_all_reasoning();
    let now = crate::peering::now_ms() as i64;
    let items = sink.items();
    let Some(index) = active_turn_index(items) else {
        items.push(Item::PeerMessage { from, text });
        return;
    };
    let empty = matches!(items.get(index), Some(Item::Turn(turn)) if turn_is_empty(turn));
    if empty {
        items.remove(index);
    } else if let Some(Item::Turn(turn)) = items.get_mut(index) {
        let elapsed = if turn.started_at_ms > 0 {
            now.saturating_sub(turn.started_at_ms) as u64
        } else {
            0
        };
        turn.finish("completed", elapsed);
        turn.show_worked_header = true;
    }
    items.push(Item::PeerMessage { from, text });
    items.push(Item::Turn(TurnView::new(now, expanded)));
}

pub fn apply_event<S: EventSink + ?Sized>(sink: &mut S, event: AgentEvent) {
    match event {
        AgentEvent::TurnStarted { started_at_ms } => {
            sink.reset_turn_usage();
            sink.token_rate().begin_request(Instant::now());
            sink.set_status("thinking".to_string());
            sink.set_ticket(0);
            let expanded = sink.expand_all_reasoning();
            sink.items()
                .push(Item::Turn(TurnView::new(started_at_ms as i64, expanded)));
        }
        AgentEvent::UserMessage { .. } => {}
        AgentEvent::Steer { text, images } => {
            split_turn_for_user_message(sink, text, images);
        }
        AgentEvent::Queued { id, text, images } => {
            sink.on_queued(id);
            split_turn_for_user_message(sink, text, images);
        }
        AgentEvent::TextDelta { delta } => {
            sink.token_rate().add_delta(&delta, Instant::now());
            let items = sink.items();
            if let Some(turn) = active_turn_mut(items) {
                turn.pending_text.push_str(&delta);
            }
        }
        AgentEvent::ReasoningDelta { delta } => {
            sink.token_rate().add_delta(&delta, Instant::now());
            let expanded = sink.expand_all_reasoning();
            let items = sink.items();
            if let Some(turn) = active_turn_mut(items) {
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
            let items = sink.items();
            if let Some(turn) = active_turn_mut(items) {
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
            sink.set_status(format!("{tool} {action}"));
            sink.set_ticket(0);
            let expanded_cells = sink.expand_all_cells();
            let expanded_reasoning = sink.expand_all_reasoning();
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
                expanded: expanded_cells,
                output_expanded: false,
                expanded_diffs: BTreeSet::new(),
            };
            let turn = ensure_turn_mut(sink.items(), expanded_reasoning);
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
            {
                let items = sink.items();
                if let Some(turn) = active_turn_mut(items) {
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
                            // `inspect` is read-only by protocol: ignore edits
                            // even if an older/remote host sends them.
                            cell.edits = if cell.action == "inspect" {
                                Vec::new()
                            } else {
                                edits
                            };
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
            }
            sink.token_rate().begin_request(Instant::now());
            sink.set_status("thinking".to_string());
        }
        AgentEvent::UsageUpdated {
            usage,
            context_tokens,
            context_window,
            cost_usd,
        } => {
            sink.token_rate().end_request();
            sink.set_usage(usage, context_tokens, context_window, cost_usd);
        }
        AgentEvent::ContextEdited {
            accepted, error, ..
        } => {
            if !accepted {
                let text = format!(
                    "transcript edit rejected: {}",
                    error.unwrap_or_else(|| "invalid transcript".to_string())
                );
                sink.items().push(Item::ContextEdited {
                    accepted: false,
                    text: text.clone(),
                });
                sink.push_notice(text);
            }
            // Accepted external edits are adopted silently; only refresh
            // internal views without adding a transcript item or notice.
            sink.on_context_edited();
        }
        AgentEvent::PeerConflict { message } => {
            sink.on_peer_conflict(conflict_ui_alert(&message));
        }
        AgentEvent::Notice { message } => {
            sink.items().push(Item::Notice(message.clone()));
            sink.push_notice(message);
        }
        AgentEvent::EffortChanged { effort } => {
            let label = effort.unwrap_or_else(|| "auto".to_string());
            sink.set_model_effort(Some(label.clone()));
            sink.push_notice(format!(
                "model changed reasoning effort to {label} for the next request"
            ));
        }
        AgentEvent::Error { message } => {
            sink.items().push(Item::Error(message.clone()));
            sink.push_notice(format!("error: {message}"));
        }
        AgentEvent::TurnFinished { status } => {
            sink.token_rate().end_request();
            sink.finish_turn(&status);
            sink.set_status(status);
        }
    }
}

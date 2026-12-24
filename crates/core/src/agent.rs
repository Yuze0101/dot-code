//! Freehand-style agent loop: one model loop, code-mode tools, editable
//! transcript, meter, and optional optimistic peering.
use crate::cancel::CancelToken;
use crate::code_mode::{CellAction, CellArgs, CodeModeRuntime, Manifest, tool_specs};
use crate::config::Connection;
use crate::context::{self, ContextFile};
use crate::event::Usage;
use crate::pricing;
use crate::provider::{
    Provider, ProviderError, ProviderErrorKind, ProviderRequest, StreamEvent, ToolSpec,
    build_provider,
};
use crate::session::TranscriptStore;
use dot_code_peering::{
    ChangeRecord, PathChange, PeerSession, Watermark, diff_snapshots, hash_file, now_ms,
    snapshot_workspace,
};
use similar::TextDiff;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

const PROMPT_TEMPLATE: &str = include_str!("prompt.txt");
const GUIDANCE: &str = include_str!("guidance.txt");
const AUTO_PROMPT: &str = include_str!("auto.txt");
const DEFAULT_MAX_STEPS: usize = 128;
const MAX_MODEL_OUTPUT_CHARS: usize = 40_000;
const MAX_DIFF_SOURCE_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug)]
pub enum AgentEvent {
    TurnStarted,
    UserMessage {
        text: String,
    },
    TextDelta {
        delta: String,
    },
    ReasoningDelta {
        delta: String,
    },
    AssistantMessage {
        text: String,
    },
    ToolStarted {
        call_id: String,
        tool: String,
        action: String,
        description: String,
        code: String,
    },
    ToolFinished {
        call_id: String,
        tool: String,
        action: String,
        status: i32,
        duration_ms: u64,
        output_path: String,
        output_preview: String,
        bindings: Vec<dot_code_protocol::Binding>,
        table: Option<dot_code_protocol::TablePreview>,
        conflict: bool,
    },
    UsageUpdated {
        usage: Usage,
        context_tokens: u64,
        context_window: Option<u64>,
        cost_usd: Option<f64>,
    },
    ContextEdited {
        accepted: bool,
        before_items: usize,
        after_items: usize,
        before_tokens: u64,
        after_tokens: u64,
        error: Option<String>,
    },
    PeerConflict {
        message: String,
    },
    Notice {
        message: String,
    },
    EffortChanged {
        effort: Option<String>,
    },
    Error {
        message: String,
    },
    TurnFinished {
        status: String,
    },
}

#[derive(Clone, Debug)]
pub struct AgentConfig {
    pub connection: Connection,
    pub tools: Vec<String>,
    pub auto: bool,
    pub max_steps: usize,
}

impl AgentConfig {
    pub fn new(connection: Connection, tools: Vec<String>, auto: bool) -> Self {
        Self {
            connection,
            tools,
            auto,
            max_steps: DEFAULT_MAX_STEPS,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct TurnOutcome {
    pub final_text: String,
    pub usage: Usage,
    pub steps: usize,
    pub cancelled: bool,
}

pub struct Agent<'a> {
    store: &'a mut dyn TranscriptStore,
    runtime: &'a mut CodeModeRuntime,
    config: AgentConfig,
    provider: Box<dyn Provider>,
    base_effort: Option<String>,
    applied_effort: Option<String>,
}

impl<'a> Agent<'a> {
    pub fn new(
        store: &'a mut dyn TranscriptStore,
        runtime: &'a mut CodeModeRuntime,
        config: AgentConfig,
    ) -> Result<Self, String> {
        let provider_config = config.connection.provider_config();
        let provider = build_provider(&provider_config).map_err(|error| error.message)?;
        if config.tools.is_empty() {
            return Err("No code modes selected".to_string());
        }
        for tool in &config.tools {
            if runtime.manifest(tool).is_none() {
                return Err(format!("Unknown code mode {tool}"));
            }
        }
        let base_effort = config.connection.reasoning_effort.clone();
        let applied_effort = config.connection.effective_reasoning_effort();
        Ok(Self {
            store,
            runtime,
            config,
            provider,
            base_effort,
            applied_effort,
        })
    }

    fn manifests(&self) -> Vec<Manifest> {
        self.config
            .tools
            .iter()
            .filter_map(|name| self.runtime.manifest(name).cloned())
            .collect()
    }

    fn instructions(&mut self, peer_digest: &str, peering_enabled: bool) -> Result<String, String> {
        let manifests = self.manifests();
        let tool_section = if self.config.auto {
            let names = manifests
                .iter()
                .map(|manifest| format!("`{}`", manifest.name))
                .collect::<Vec<_>>()
                .join(", ");
            format!("Available providers: {names}.\n\n{AUTO_PROMPT}")
        } else if manifests.len() == 1 {
            self.runtime.help(&manifests[0].name)?
        } else {
            AUTO_PROMPT.to_string()
        };
        let transcript_path = self.store.path().display().to_string();
        let mut instructions = PROMPT_TEMPLATE
            .replace("{guidance}", GUIDANCE.trim())
            .replace("{tool}", tool_section.trim())
            .replace("{transcript_path}", &transcript_path);
        let workspace = self.runtime.workspace().display().to_string();
        instructions.push_str(&format!(
            "\n\n<environment>\nworking directory: {workspace}\nplatform: {}\n</environment>",
            std::env::consts::OS
        ));
        let model = &self.config.connection.model;
        let levels = self
            .config
            .connection
            .model_metadata
            .get(model)
            .and_then(|metadata| metadata.reasoning_efforts.clone())
            .unwrap_or_default();
        let levels_text = if levels.is_empty() {
            "auto".to_string()
        } else {
            format!("auto or one of {}", levels.join(", "))
        };
        let effort_path = self.runtime.session_dir().join("effort");
        instructions.push_str(&format!(
            "\n\nYou can change the reasoning effort used for your next model request by writing {levels_text} to {}. The file is re-read before every request; a user effort change clears it. Use your existing file tools; no extra tool is needed.",
            effort_path.display()
        ));
        if peering_enabled {
            let session_id = self
                .runtime
                .session_dir()
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            let outbox_path = self.runtime.session_dir().join("outbox.md");
            instructions.push_str(&format!(
                "\n\nPeering is active in this workspace. Your session ID is {session_id}. `$DOT_CODE_EXE` is available to Bash cells. To coordinate edits with peers using your existing code tool: message a peer with `\"$DOT_CODE_EXE\" peer say --session {session_id} --to <peer-id-prefix> \"short message\"` (the peer sees it on its next model request; reply when you receive messages, and agree who edits overlapping paths first); publish or update your plan by writing at most 1 KiB to {} (peers see it on their next request; delete/clear it to withdraw); declare every deliberately edited relative path in `editing` on eval calls. A stale overlapping write is rejected with `[conflict]` and a diff; simultaneous overlaps produce a `[peer conflict]` warning. After either, re-read the affected files and replan.",
                outbox_path.display()
            ));
        }
        if !peer_digest.trim().is_empty() {
            instructions.push_str("\n\n");
            instructions.push_str(peer_digest);
        }
        Ok(instructions)
    }

    /// Re-read the model-managed `$SESSION/effort` knob before each request.
    /// No new tool is introduced: the model writes this file with its code mode.
    fn apply_effort_knob(&mut self, emit: &mut dyn FnMut(AgentEvent)) -> Result<(), String> {
        let knob_path = self.runtime.session_dir().join("effort");
        let knob: Option<Option<String>> =
            std::fs::read_to_string(&knob_path).ok().and_then(|text| {
                let raw = text
                    .lines()
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                if raw.is_empty() || matches!(raw.as_str(), "auto" | "default" | "unset") {
                    Some(None)
                } else {
                    crate::provider::normalize_reasoning_effort(&raw).map(Some)
                }
            });
        let requested = match knob {
            Some(value) => value,
            None => self.base_effort.clone(),
        };
        let mut connection = self.config.connection.clone();
        connection.reasoning_effort = requested;
        let effective = connection.effective_reasoning_effort();
        if effective == self.applied_effort {
            return Ok(());
        }
        let provider =
            build_provider(&connection.provider_config()).map_err(|error| error.message)?;
        self.provider = provider;
        self.applied_effort = effective.clone();
        emit(AgentEvent::EffortChanged { effort: effective });
        Ok(())
    }

    pub fn run_turn(
        &mut self,
        user_text: &str,
        cancel: &CancelToken,
        mut peers: Option<&mut PeerSession>,
        emit: &mut dyn FnMut(AgentEvent),
    ) -> Result<TurnOutcome, String> {
        let started = Instant::now();
        let model = self.config.connection.model.clone();
        let tools: Vec<ToolSpec> = tool_specs(&self.manifests(), self.config.auto);
        let mut transcript = self.store.load()?;
        transcript.items.push(context::user_message(user_text));
        self.store.save_external(&transcript)?;
        emit(AgentEvent::TurnStarted);
        emit(AgentEvent::UserMessage {
            text: user_text.to_string(),
        });

        let mut total_usage = Usage::default();
        let mut rolled_back = false;
        let mut outcome = TurnOutcome::default();
        let peering_enabled = peers.is_some();

        for step in 1..=self.config.max_steps.max(1) {
            if cancel.is_cancelled() {
                self.runtime.finish_turn();
                outcome.cancelled = true;
                outcome.steps = step - 1;
                if let Some(session) = peers.as_deref_mut() {
                    let _ = session.set_status("idle");
                }
                emit(AgentEvent::TurnFinished {
                    status: "cancelled".to_string(),
                });
                return Ok(outcome);
            }
            // Adopt external edits to transcript.json before every request.
            match self.store.load() {
                Ok(reloaded) if reloaded != transcript => {
                    let before_items = transcript.items.len();
                    let before_tokens = context::estimate_tokens(&transcript.items);
                    transcript = reloaded;
                    let after_items = transcript.items.len();
                    let after_tokens = context::estimate_tokens(&transcript.items);
                    emit(AgentEvent::ContextEdited {
                        accepted: true,
                        before_items,
                        after_items,
                        before_tokens,
                        after_tokens,
                        error: None,
                    });
                }
                Ok(_) => {}
                Err(error) => {
                    let items = transcript.items.len();
                    let tokens = context::estimate_tokens(&transcript.items);
                    emit(AgentEvent::ContextEdited {
                        accepted: false,
                        before_items: items,
                        after_items: items,
                        before_tokens: tokens,
                        after_tokens: tokens,
                        error: Some(error),
                    });
                }
            }

            let (peer_digest, mut watermark) = match peers.as_deref_mut() {
                Some(session) => {
                    let capture = session.capture();
                    session.ack_capture(&capture);
                    let _ = session.set_status("thinking");
                    (capture.digest, Some(capture.watermark))
                }
                None => (String::new(), None),
            };
            let instructions = self.instructions(&peer_digest, peering_enabled)?;
            self.apply_effort_knob(emit)?;
            let request_items = transcript.items.clone();

            // Complete with bounded retries for pre-stream transient errors.
            let mut attempt = 0u32;
            let output = loop {
                attempt += 1;
                let mut on_event = |event: StreamEvent| match event {
                    StreamEvent::TextDelta(delta) => emit(AgentEvent::TextDelta { delta }),
                    StreamEvent::ReasoningDelta(delta) => {
                        emit(AgentEvent::ReasoningDelta { delta })
                    }
                };
                let result = self.provider.complete(
                    &ProviderRequest {
                        instructions: &instructions,
                        items: &request_items,
                        tools: &tools,
                        trace: None,
                        cancel,
                    },
                    &mut on_event,
                );
                match result {
                    Ok(output) => break Some(output),
                    Err(error) => {
                        if cancel.is_cancelled() || error.kind == ProviderErrorKind::Cancelled {
                            self.runtime.finish_turn();
                            outcome.cancelled = true;
                            outcome.steps = step - 1;
                            if let Some(session) = peers.as_deref_mut() {
                                let _ = session.set_status("idle");
                            }
                            emit(AgentEvent::TurnFinished {
                                status: "cancelled".to_string(),
                            });
                            return Ok(outcome);
                        }
                        if error.is_retryable() && !error.in_stream() && attempt < 3 {
                            emit(AgentEvent::Notice {
                                message: format!(
                                    "Provider error ({}), retrying ({attempt}/3)",
                                    error.message
                                ),
                            });
                            sleep_cancel(Duration::from_millis(500 * u64::from(attempt)), cancel);
                            continue;
                        }
                        // Invalid external edit / provider 400-422: roll back once.
                        if !rolled_back
                            && (error.status == Some(400)
                                || error.status == Some(422)
                                || error.is_unpaired_tool_error()
                                || error.kind == ProviderErrorKind::InvalidRequest)
                        {
                            if let Ok(restored) = self.store.restore_last_good() {
                                let before_items = transcript.items.len();
                                let before_tokens = context::estimate_tokens(&transcript.items);
                                transcript = restored;
                                // Keep the current user turn after restoring the accepted prefix.
                                let has_user = transcript
                                    .items
                                    .last()
                                    .is_some_and(|item| context::item_text(item) == user_text);
                                if !has_user {
                                    transcript.items.push(context::user_message(user_text));
                                }
                                let _ = self.store.save_external(&transcript);
                                rolled_back = true;
                                let after_items = transcript.items.len();
                                let after_tokens = context::estimate_tokens(&transcript.items);
                                emit(AgentEvent::ContextEdited {
                                    accepted: false,
                                    before_items,
                                    after_items,
                                    before_tokens,
                                    after_tokens,
                                    error: Some(format!(
                                        "Provider rejected the request; restored last valid transcript: {}",
                                        error.message
                                    )),
                                });
                                break None;
                            }
                        }
                        self.runtime.finish_turn();
                        if let Some(session) = peers.as_deref_mut() {
                            let _ = session.set_status("idle");
                        }
                        emit(AgentEvent::Error {
                            message: error.message.clone(),
                        });
                        emit(AgentEvent::TurnFinished {
                            status: "error".to_string(),
                        });
                        return Err(provider_error_text(&error));
                    }
                }
            };
            let Some(output) = output else {
                // The transcript was rolled back; rebuild the request from it.
                continue;
            };

            total_usage.add_assign(output.usage);
            let context_window = self
                .config
                .connection
                .model_metadata
                .get(&model)
                .and_then(|metadata| metadata.context_window)
                .or(self.config.connection.context_window);
            let cost_usd =
                pricing::price_for(&model).map(|price| pricing::estimate_cost(price, total_usage));
            // Append assistant items (text and/or tool calls) to the transcript.
            let calls = context::function_calls(&output.items);
            for item in &output.items {
                transcript.items.push(item.clone());
            }
            if !output.text.is_empty() {
                emit(AgentEvent::AssistantMessage {
                    text: output.text.clone(),
                });
            }
            if let Some(refusal) = &output.refused {
                emit(AgentEvent::Notice {
                    message: format!("Provider refusal: {refusal}"),
                });
            }
            if let Some(truncated) = &output.truncated {
                emit(AgentEvent::Notice {
                    message: format!("Provider response truncated: {truncated}"),
                });
            }
            emit(AgentEvent::UsageUpdated {
                usage: total_usage,
                context_tokens: context::estimate_tokens(&transcript.items),
                context_window,
                cost_usd,
            });

            if calls.is_empty() {
                outcome.final_text = output.text.clone();
                append_meter(
                    &mut transcript,
                    step,
                    total_usage,
                    cost_usd,
                    started.elapsed(),
                    context_window,
                );
                self.store.clear_pending()?;
                self.store.save(&transcript)?;
                self.runtime.finish_turn();
                if let Some(session) = peers.as_deref_mut() {
                    let _ = session.set_status("idle");
                }
                outcome.usage = total_usage;
                outcome.steps = step;
                emit(AgentEvent::TurnFinished {
                    status: "completed".to_string(),
                });
                return Ok(outcome);
            }

            // Checkpoint before running tools.
            self.store.write_pending(&transcript)?;
            if let Some(session) = peers.as_deref_mut() {
                let _ = session.set_status("running");
            }

            for (index, call) in calls.iter().enumerate() {
                if cancel.is_cancelled() {
                    for remaining in &calls[index..] {
                        transcript.items.push(context::function_call_output(
                            &remaining.call_id,
                            "[interrupted before this tool call finished]",
                        ));
                    }
                    self.store.clear_pending()?;
                    self.store.save(&transcript)?;
                    self.runtime.finish_turn();
                    if let Some(session) = peers.as_deref_mut() {
                        let _ = session.set_status("idle");
                    }
                    outcome.cancelled = true;
                    outcome.usage = total_usage;
                    outcome.steps = step;
                    emit(AgentEvent::TurnFinished {
                        status: "cancelled".to_string(),
                    });
                    return Ok(outcome);
                }
                let Some(manifest) = self.runtime.manifest(&call.name).cloned() else {
                    let message = format!(
                        "Unknown tool {}. Available: {}",
                        call.name,
                        self.config.tools.join(", ")
                    );
                    transcript
                        .items
                        .push(context::function_call_output(&call.call_id, &message));
                    emit(AgentEvent::ToolStarted {
                        call_id: call.call_id.clone(),
                        tool: call.name.clone(),
                        action: "unknown".to_string(),
                        description: String::new(),
                        code: String::new(),
                    });
                    emit(AgentEvent::ToolFinished {
                        call_id: call.call_id.clone(),
                        tool: call.name.clone(),
                        action: "unknown".to_string(),
                        status: 1,
                        duration_ms: 0,
                        output_path: String::new(),
                        output_preview: message.clone(),
                        bindings: Vec::new(),
                        table: None,
                        conflict: false,
                    });
                    continue;
                };
                let args = match CellArgs::parse(&call.arguments, &manifest) {
                    Ok(args) => args,
                    Err(error) => {
                        let message = format!("Invalid {} arguments: {error}", call.name);
                        transcript
                            .items
                            .push(context::function_call_output(&call.call_id, &message));
                        emit(AgentEvent::ToolStarted {
                            call_id: call.call_id.clone(),
                            tool: call.name.clone(),
                            action: "invalid".to_string(),
                            description: String::new(),
                            code: String::new(),
                        });
                        emit(AgentEvent::ToolFinished {
                            call_id: call.call_id.clone(),
                            tool: call.name.clone(),
                            action: "invalid".to_string(),
                            status: 1,
                            duration_ms: 0,
                            output_path: String::new(),
                            output_preview: message,
                            bindings: Vec::new(),
                            table: None,
                            conflict: false,
                        });
                        continue;
                    }
                };
                if args.action == CellAction::Help {
                    let started_tool = Instant::now();
                    let (status, text) = match self.runtime.help(&call.name) {
                        Ok(text) => (0, text),
                        Err(error) => (1, error),
                    };
                    emit(AgentEvent::ToolStarted {
                        call_id: call.call_id.clone(),
                        tool: call.name.clone(),
                        action: args.action.as_str().to_string(),
                        description: args.description.clone(),
                        code: args.code.clone(),
                    });
                    transcript
                        .items
                        .push(context::function_call_output(&call.call_id, &text));
                    emit(AgentEvent::ToolFinished {
                        call_id: call.call_id.clone(),
                        tool: call.name.clone(),
                        action: args.action.as_str().to_string(),
                        status,
                        duration_ms: started_tool.elapsed().as_millis() as u64,
                        output_path: String::new(),
                        output_preview: preview_text(&text, 2000),
                        bindings: Vec::new(),
                        table: None,
                        conflict: false,
                    });
                    continue;
                }

                emit(AgentEvent::ToolStarted {
                    call_id: call.call_id.clone(),
                    tool: call.name.clone(),
                    action: args.action.as_str().to_string(),
                    description: args.description.clone(),
                    code: args.code.clone(),
                });

                // Optimistic peering check before an editing call.
                if let (Some(session), Some(wm), true) = (
                    peers.as_deref(),
                    watermark.as_ref(),
                    args.action != CellAction::Inspect,
                ) {
                    if let Err(conflict) = session.check_edit(wm, &args.editing) {
                        emit(AgentEvent::PeerConflict {
                            message: conflict.message.clone(),
                        });
                        transcript.items.push(context::function_call_output(
                            &call.call_id,
                            &conflict.message,
                        ));
                        emit(AgentEvent::ToolFinished {
                            call_id: call.call_id.clone(),
                            tool: call.name.clone(),
                            action: args.action.as_str().to_string(),
                            status: 1,
                            duration_ms: 0,
                            output_path: String::new(),
                            output_preview: conflict.message,
                            bindings: Vec::new(),
                            table: None,
                            conflict: true,
                        });
                        continue;
                    }
                }

                let editable = args.action != CellAction::Inspect;
                // Only declared `editing` paths are pre-snapshotted/published.
                // This avoids attributing a peer's concurrent edit during a long
                // read/notify cell to this session.
                let track_edits = peers.is_some() && editable && !args.editing.is_empty();
                let before_snapshot = if track_edits {
                    snapshot_workspace(self.runtime.workspace())
                } else {
                    None
                };
                let before_contents = if track_edits {
                    read_declared_contents(self.runtime.workspace(), &args.editing)
                } else {
                    BTreeMap::new()
                };

                let mut outcome_cells = self.runtime.execute(&call.name, &args);
                let mut extra_notice = String::new();

                if let (Some(session), Some(wm), true) =
                    (peers.as_deref_mut(), watermark.as_mut(), track_edits)
                {
                    if let Some(warning) = publish_changes(
                        session,
                        wm,
                        &args,
                        &call.name,
                        &before_snapshot,
                        &before_contents,
                    ) {
                        extra_notice = warning;
                    }
                }

                let mut model_text = outcome_cells.model_output();
                if !extra_notice.is_empty() {
                    emit(AgentEvent::PeerConflict {
                        message: extra_notice.clone(),
                    });
                    model_text.push('\n');
                    model_text.push_str(&extra_notice);
                }
                let output_path = outcome_cells.output_path.display().to_string();
                if !output_path.is_empty() && model_text.chars().count() > MAX_MODEL_OUTPUT_CHARS {
                    let cut = match model_text.char_indices().nth(MAX_MODEL_OUTPUT_CHARS / 2) {
                        Some((index, _)) => index,
                        None => model_text.len(),
                    };
                    let start = model_text
                        .char_indices()
                        .rev()
                        .nth(MAX_MODEL_OUTPUT_CHARS - MAX_MODEL_OUTPUT_CHARS / 2 - 1)
                        .map(|(index, _)| index)
                        .unwrap_or(0);
                    model_text = format!(
                        "{}\n[{} chars omitted; full output: {}]\n{}",
                        &model_text[..cut],
                        model_text
                            .chars()
                            .count()
                            .saturating_sub(MAX_MODEL_OUTPUT_CHARS),
                        output_path,
                        &model_text[start..]
                    );
                }
                transcript
                    .items
                    .push(context::function_call_output(&call.call_id, &model_text));
                emit(AgentEvent::ToolFinished {
                    call_id: call.call_id.clone(),
                    tool: call.name.clone(),
                    action: args.action.as_str().to_string(),
                    status: outcome_cells.status,
                    duration_ms: outcome_cells.duration_ms,
                    output_path,
                    output_preview: preview_text(&outcome_cells.output, 4000),
                    bindings: outcome_cells.bindings,
                    table: outcome_cells.table,
                    conflict: false,
                });
                outcome_cells.output.clear();
            }

            append_meter(
                &mut transcript,
                step,
                total_usage,
                cost_usd,
                started.elapsed(),
                context_window,
            );
            self.store.clear_pending()?;
            self.store.save(&transcript)?;
            emit(AgentEvent::UsageUpdated {
                usage: total_usage,
                context_tokens: context::estimate_tokens(&transcript.items),
                context_window,
                cost_usd,
            });
            if let Some(session) = peers.as_deref_mut() {
                let _ = session.set_status("thinking");
            }
        }

        let message = format!(
            "Reached the {} step guard without a final reply",
            self.config.max_steps
        );
        self.runtime.finish_turn();
        if let Some(session) = peers.as_deref_mut() {
            let _ = session.set_status("idle");
        }
        emit(AgentEvent::Error {
            message: message.clone(),
        });
        Err(message)
    }
}

fn provider_error_text(error: &ProviderError) -> String {
    match error.status {
        Some(status) => format!("provider error {status}: {}", error.message),
        None => error.message.clone(),
    }
}

fn append_meter(
    transcript: &mut ContextFile,
    step: usize,
    usage: Usage,
    cost_usd: Option<f64>,
    elapsed: Duration,
    context_window: Option<u64>,
) {
    let tokens = context::estimate_tokens(&transcript.items);
    let window = context_window
        .map(|window| format!(" / {window}"))
        .unwrap_or_default();
    let cost = cost_usd
        .map(|cost| format!(" · ${cost:.4}"))
        .unwrap_or_default();
    let line = format!(
        "[harness] step {step} · context ~{tokens}{window} tokens · in {} out {} cached {}{cost} · {:.1}s",
        usage.input_tokens,
        usage.output_tokens,
        usage.cached_tokens,
        elapsed.as_secs_f64()
    );
    transcript.items.push(context::developer_message(&line));
}

fn sleep_cancel(duration: Duration, cancel: &CancelToken) {
    let end = Instant::now() + duration;
    while Instant::now() < end && !cancel.is_cancelled() {
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn preview_text(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let mut out: String = text.chars().take(max_chars).collect();
        out.push_str("\n[truncated]");
        out
    }
}

fn read_declared_contents(workspace: &Path, paths: &[String]) -> BTreeMap<String, String> {
    let mut contents = BTreeMap::new();
    for raw in paths {
        let Some(path) = normalize_edit_path(raw) else {
            continue;
        };
        if path == "." {
            continue;
        }
        let full = workspace.join(&path);
        let Ok(metadata) = std::fs::metadata(&full) else {
            continue;
        };
        if !metadata.is_file() || metadata.len() > MAX_DIFF_SOURCE_BYTES as u64 {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(&full) {
            contents.insert(path, text);
        }
    }
    contents
}

fn normalize_edit_path(raw: &str) -> Option<String> {
    let path = raw.trim().replace('\\', "/");
    if path.is_empty() || path.starts_with('/') || path.contains('\0') {
        return None;
    }
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return Some(".".to_string());
    }
    let mut parts = Vec::new();
    for component in Path::new(trimmed).components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
            _ => return None,
        }
    }
    if parts.is_empty() {
        Some(".".to_string())
    } else {
        Some(parts.join("/"))
    }
}

fn declared_path_matches(declared: &[String], changed: &str) -> bool {
    declared
        .iter()
        .any(|path| path == "." || changed == path || changed.starts_with(&format!("{path}/")))
}

fn unified_diff(path: &str, old: &str, new: &str) -> String {
    if old == new {
        return String::new();
    }
    TextDiff::from_lines(old, new)
        .unified_diff()
        .context_radius(3)
        .header(&format!("a/{path}"), &format!("b/{path}"))
        .to_string()
}

/// Publish changed paths after a tool call. Returns `Some(warning)` when an
/// after-the-fact peer overlap was detected.
fn publish_changes(
    session: &mut PeerSession,
    watermark: &mut Watermark,
    args: &CellArgs,
    tool: &str,
    before_snapshot: &Option<BTreeMap<String, dot_code_peering::FileStamp>>,
    before_contents: &BTreeMap<String, String>,
) -> Option<String> {
    let workspace = session.workspace().to_path_buf();
    let mut changed: Vec<dot_code_peering::PathChange> = Vec::new();
    let declared: Vec<String> = args
        .editing
        .iter()
        .filter_map(|raw| normalize_edit_path(raw))
        .collect();
    if let Some(before) = before_snapshot {
        if let Some(after) = snapshot_workspace(&workspace) {
            changed = diff_snapshots(before, &after)
                .into_iter()
                .filter(|change| declared_path_matches(&declared, &change.path))
                .collect();
        }
    }
    if changed.is_empty() && before_snapshot.is_none() {
        // Large workspace fallback: use declared editing paths only.
        for raw in &args.editing {
            if let Some(path) = normalize_edit_path(raw) {
                if path == "." {
                    continue;
                }
                let full = workspace.join(&path);
                let existed_before = before_contents.contains_key(&path);
                let exists_now = full.is_file();
                if existed_before && !exists_now {
                    changed.push(PathChange {
                        path,
                        status: "deleted".to_string(),
                        hash: None,
                    });
                } else if exists_now {
                    let current = std::fs::read_to_string(&full).unwrap_or_default();
                    if existed_before && before_contents.get(&path) == Some(&current) {
                        continue;
                    }
                    changed.push(PathChange {
                        path,
                        status: if existed_before { "modified" } else { "added" }.to_string(),
                        hash: None,
                    });
                }
            }
        }
    }
    if changed.is_empty() {
        return None;
    }
    let mut diff = String::new();
    for change in &mut changed {
        let full = workspace.join(&change.path);
        change.hash = hash_file(&full);
        if !before_snapshot
            .as_ref()
            .is_some_and(|_| before_contents.contains_key(&change.path) && full.is_file())
        {
            continue;
        }
        let old = before_contents
            .get(&change.path)
            .map(String::as_str)
            .unwrap_or("");
        let new = match std::fs::read_to_string(&full) {
            Ok(new) if new.len() <= MAX_DIFF_SOURCE_BYTES => new,
            _ => continue,
        };
        let piece = unified_diff(&change.path, old, &new);
        if diff.len() + piece.len() > 4000 {
            if diff.is_empty() {
                diff = piece.chars().take(4000).collect();
            }
            break;
        }
        diff.push_str(&piece);
    }
    let path_list = changed
        .iter()
        .map(|change| format!("{} ({})", change.path, change.status))
        .collect::<Vec<_>>();
    let summary = format!(
        "{} path{} changed: {}",
        changed.len(),
        if changed.len() == 1 { "" } else { "s" },
        path_list.join(", ")
    );
    let record = ChangeRecord {
        generation: 0,
        timestamp_ms: now_ms(),
        paths: changed,
        summary,
        diff,
        tool: tool.to_string(),
        description: args.description.clone(),
    };
    let warning = session.publish_change(watermark, record);
    // Refresh the watermark for every declared path so later calls in the same
    // model response do not conflict with our own first edit.
    let paths: Vec<String> = args
        .editing
        .iter()
        .filter_map(|raw| normalize_edit_path(raw))
        .collect();
    if !paths.is_empty() {
        session.refresh_watermark_paths(watermark, &paths);
    }
    warning
}

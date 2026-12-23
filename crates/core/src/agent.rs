use crate::bash::{bash_description, execute_bash, parse_bash_arguments, BashOptions};
use crate::cancel::CancelToken;
use crate::compaction;
use crate::context::{
    classify_item_tokens, developer_message, estimate_text_tokens, estimate_tokens, function_call,
    function_call_output, function_calls, image_count, remove_image_parts, repair_open_calls,
    replace_image_parts, user_message, user_message_with_images, ContextFile, ContextStore,
    ToolCall, INTERRUPTED_TOOL_OUTPUT, REJECTED_IMAGE_NOTE,
};
use crate::event::{
    ApprovalOutcome, ContextBreakdown, ContextDetails, ContextTokenSource, Event, QuestionOutcome,
    ReconnectPhase, ReconnectStage, ReconnectStatus, Usage,
};
use crate::images::ImageSummary;
use crate::interaction::{
    approval_is_allowed, build_approval_request, extract_question_request,
    question_response_message, ApprovalPolicy, UserInput,
};
use crate::pricing::{estimate_cost, Price};
use crate::progress::Reminder;
use crate::prompt::bash_tool_schema;
use crate::provider::{
    ErrorStage, Provider, ProviderError, ProviderErrorKind, ProviderOutput, ProviderRequest,
    StreamEvent, ToolSpec, TraceSink,
};
use crate::shellenv::ShellEnvironmentPolicy;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use thiserror::Error;

const MAX_EMPTY_REPLIES: u32 = 3;
const EMPTY_REPLY_DELAY: Duration = Duration::from_millis(250);
const BASH_TOOL_DESCRIPTION: &str = "Run a shell command with bash -lc.";

#[derive(Clone, Debug, Default)]
pub struct SteerInput {
    pub text: String,
    pub images: Vec<ImageSummary>,
}

pub struct AgentOptions {
    pub session_id: String,
    pub turn_number: u32,
    pub prior_usage: Usage,
    pub cwd: PathBuf,
    pub instructions: String,
    pub provider: Box<dyn Provider>,
    pub context: Box<dyn ContextStore>,
    pub outputs_dir: PathBuf,
    pub max_steps: u32,
    pub request_max_retries: u32,
    pub stream_max_retries: u32,
    pub context_window: Option<u64>,
    pub preview_bytes: usize,
    pub bash_default_timeout_s: u64,
    pub bash_max_timeout_s: u64,
    pub interactive: bool,
    pub progress_updates: bool,
    pub approval_policy: ApprovalPolicy,
    pub questions_enabled: bool,
    pub max_cost_usd: Option<f64>,
    pub shell_environment_policy: Option<ShellEnvironmentPolicy>,
    pub environment: Option<Vec<(String, String)>>,
    pub price: Option<Price>,
    pub trace: Option<Arc<dyn TraceSink>>,
    pub steer: Option<Arc<Mutex<Vec<SteerInput>>>>,
    pub retry_budget_s: Option<u64>,
    pub unbounded_connection_retries: bool,
}

pub struct Agent {
    options: AgentOptions,
    current: ContextFile,
    turn_user_message: Option<Value>,
    pending_notes: Vec<String>,
    last_context: Option<u64>,
    last_cache_read: u64,
    compaction_attempted: bool,
    compaction_original: Option<Vec<Value>>,
    session_approved: BTreeSet<String>,
}

#[derive(Clone, Debug)]
pub struct TurnOutcome {
    pub status: String,
    pub reply: String,
    pub steps: u32,
    pub usage: Usage,
    pub cost_usd: Option<f64>,
    pub elapsed_ms: u64,
    pub error: Option<String>,
}

#[derive(Debug, Error)]
pub enum AgentError {
    #[error("context error: {0}")]
    Context(String),
}

impl Agent {
    pub fn new(options: AgentOptions) -> Result<Self, AgentError> {
        let mut options = options;
        let current = options
            .context
            .reload()
            .map_err(|error| AgentError::Context(format!("failed to load context: {error}")))?;
        let turn_user_message = current
            .items
            .iter()
            .rev()
            .find(|item| {
                item.get("type").and_then(Value::as_str) == Some("message")
                    && item.get("role").and_then(Value::as_str) == Some("user")
            })
            .cloned();
        Ok(Self {
            options,
            current,
            turn_user_message,
            pending_notes: Vec::new(),
            last_context: None,
            last_cache_read: 0,
            compaction_attempted: false,
            compaction_original: None,
            session_approved: BTreeSet::new(),
        })
    }

    pub fn run_turn(
        &mut self,
        cancel: &CancelToken,
        emit: &mut dyn FnMut(Event),
        input: &mut dyn UserInput,
    ) -> Result<TurnOutcome, AgentError> {
        let started = Instant::now();
        let session_id = self.options.session_id.clone();
        emit(Event::TurnStarted {
            session_id: session_id.clone(),
            turn: self.options.turn_number,
        });
        let finish = |status: &str,
                      reply: String,
                      steps: u32,
                      usage: Usage,
                      cost_usd: Option<f64>,
                      emit: &mut dyn FnMut(Event)|
         -> TurnOutcome {
            let elapsed_ms = started.elapsed().as_millis() as u64;
            emit(Event::TurnFinished {
                session_id: session_id.clone(),
                status: status.to_string(),
                reply: reply.clone(),
                turns: steps,
                usage,
                cost_usd,
                elapsed_ms,
            });
            TurnOutcome {
                status: status.to_string(),
                reply,
                steps,
                usage,
                cost_usd,
                elapsed_ms,
                error: None,
            }
        };
        let mut usage = Usage::default();
        let mut total_usage = self.options.prior_usage;
        let mut steps = 0_u32;
        let mut empty_replies = 0_u32;
        let mut progress = self.options.progress_updates.then(|| Reminder::new(0.0));
        let tool = ToolSpec {
            name: "bash".to_string(),
            description: BASH_TOOL_DESCRIPTION.to_string(),
            parameters: bash_tool_schema(self.options.interactive),
        };
        loop {
            if cancel.is_cancelled() {
                return Ok(finish(
                    "cancelled",
                    String::new(),
                    steps,
                    usage,
                    self.cost(usage),
                    emit,
                ));
            }
            if steps >= self.options.max_steps {
                emit(Event::Note {
                    session_id: session_id.clone(),
                    message: format!("stopped after {} model calls", self.options.max_steps),
                    error: true,
                });
                return Ok(finish(
                    "max_turns",
                    String::new(),
                    steps,
                    usage,
                    self.cost(usage),
                    emit,
                ));
            }
            if let Some(reason) = self.budget_reason(total_usage) {
                return Ok(self.finish_max_cost(
                    &session_id,
                    reason,
                    steps,
                    usage,
                    started.elapsed(),
                    emit,
                ));
            }
            self.reload_context(&session_id, emit)?;
            self.flush_notes(&session_id, emit)?;
            let _ = self.drain_steer(&session_id, emit)?;
            steps += 1;
            let mut progress_noted = false;
            let output = loop {
                if cancel.is_cancelled() {
                    return Ok(finish(
                        "cancelled",
                        String::new(),
                        steps,
                        usage,
                        self.cost(usage),
                        emit,
                    ));
                }
                if self.over_window() {
                    let compaction = self.compact_context(&tool, cancel, emit)?;
                    if let Some(summary_usage) = compaction.usage {
                        usage.add_assign(summary_usage);
                        total_usage.add_assign(summary_usage);
                    }
                    if !compaction.applied || self.over_window() {
                        return self.finish_context_full(
                            &session_id,
                            steps,
                            usage,
                            started.elapsed(),
                            None,
                            emit,
                        );
                    }
                    if cancel.is_cancelled() {
                        return Ok(finish(
                            "cancelled",
                            String::new(),
                            steps,
                            usage,
                            self.cost(usage),
                            emit,
                        ));
                    }
                }
                if let Some(reason) = self.budget_reason(total_usage) {
                    return Ok(self.finish_max_cost(
                        &session_id,
                        reason,
                        steps,
                        usage,
                        started.elapsed(),
                        emit,
                    ));
                }
                if !progress_noted {
                    if let Some(reminder) = progress.as_mut() {
                        if let Some(note) = reminder.note(started.elapsed().as_secs_f64()) {
                            self.current.items.push(developer_message(note));
                            self.save_context(&session_id, emit)?;
                        }
                    }
                    progress_noted = true;
                }
                match self.call_provider(&tool, cancel, emit) {
                    ProviderOutcome::Output(output) => break output,
                    ProviderOutcome::Cancelled => {
                        return Ok(finish(
                            "cancelled",
                            String::new(),
                            steps,
                            usage,
                            self.cost(usage),
                            emit,
                        ));
                    }
                    ProviderOutcome::Overflow(detail) => {
                        if let Some(reason) = self.budget_reason(total_usage) {
                            return Ok(self.finish_max_cost(
                                &session_id,
                                reason,
                                steps,
                                usage,
                                started.elapsed(),
                                emit,
                            ));
                        }
                        let compaction = self.compact_context(&tool, cancel, emit)?;
                        if let Some(summary_usage) = compaction.usage {
                            usage.add_assign(summary_usage);
                            total_usage.add_assign(summary_usage);
                        }
                        if let Some(reason) = self.budget_reason(total_usage) {
                            return Ok(self.finish_max_cost(
                                &session_id,
                                reason,
                                steps,
                                usage,
                                started.elapsed(),
                                emit,
                            ));
                        }
                        if compaction.applied && !self.over_window() && !cancel.is_cancelled() {
                            continue;
                        }
                        return self.finish_context_full(
                            &session_id,
                            steps,
                            usage,
                            started.elapsed(),
                            Some(detail),
                            emit,
                        );
                    }
                    ProviderOutcome::Error(message) => {
                        emit(Event::Error {
                            session_id: session_id.clone(),
                            message: message.clone(),
                        });
                        let mut outcome =
                            finish("error", String::new(), steps, usage, self.cost(usage), emit);
                        outcome.error = Some(message);
                        return Ok(outcome);
                    }
                }
            };
            usage.add_assign(output.usage);
            total_usage.add_assign(output.usage);
            if output.usage.input_tokens > 0 {
                self.last_context = Some(output.usage.input_tokens);
            }
            self.last_cache_read = output.usage.cached_tokens;
            let cost_usd = self.cost(usage);
            if output.refused.is_some() {
                let removed = self.strip_refused_turn_images();
                if removed > 0 {
                    self.save_context(&session_id, emit)?;
                    emit(Event::Note {
                        session_id: session_id.clone(),
                        message: format!(
                            "removed {removed} attached image(s) from the refused turn"
                        ),
                        error: false,
                    });
                }
                let context_tokens = self.context_tokens();
                self.emit_usage(&session_id, usage, cost_usd, context_tokens, emit);
                emit(Event::Note {
                    session_id: session_id.clone(),
                    message: "refused by safety classifier".to_string(),
                    error: false,
                });
                return Ok(finish(
                    "refused",
                    "refused by safety classifier".to_string(),
                    steps,
                    usage,
                    cost_usd,
                    emit,
                ));
            }
            let calls = function_calls(&output.items);
            let truncated = output.truncated.clone();
            if output.text.trim().is_empty() && calls.is_empty() && truncated.is_none() {
                empty_replies += 1;
                let context_tokens = self.context_tokens();
                self.emit_usage(&session_id, usage, cost_usd, context_tokens, emit);
                if empty_replies < MAX_EMPTY_REPLIES {
                    emit(Event::Note {
                        session_id: session_id.clone(),
                        message: format!(
                            "model returned an empty reply; retrying ({empty_replies}/{})",
                            MAX_EMPTY_REPLIES - 1
                        ),
                        error: false,
                    });
                    if sleep_with_cancel(EMPTY_REPLY_DELAY, cancel) {
                        return Ok(finish(
                            "cancelled",
                            String::new(),
                            steps,
                            usage,
                            cost_usd,
                            emit,
                        ));
                    }
                    continue;
                }
                let message = format!(
                    "model returned no assistant text or tool calls in {MAX_EMPTY_REPLIES} responses"
                );
                emit(Event::Error {
                    session_id: session_id.clone(),
                    message: message.clone(),
                });
                let mut outcome = finish("error", String::new(), steps, usage, cost_usd, emit);
                outcome.error = Some(message);
                return Ok(outcome);
            }
            empty_replies = 0;
            if let Some(reminder) = progress.as_mut() {
                reminder.observe(&output.text, started.elapsed().as_secs_f64());
            }
            let question = if self.options.questions_enabled && calls.is_empty() {
                extract_question_request(&output.text, self.options.turn_number)
            } else {
                None
            };
            if let Some(question) = question {
                match question {
                    Ok((visible_text, request)) => {
                        if !visible_text.is_empty() {
                            emit(Event::AssistantMessage {
                                session_id: session_id.clone(),
                                text: visible_text,
                            });
                        }
                        self.current.items.extend(output.items);
                        self.save_context(&session_id, emit)?;
                        let context_tokens = self.context_tokens();
                        self.emit_usage(&session_id, usage, cost_usd, context_tokens, emit);
                        let response = input.ask(request, cancel, emit);
                        self.current
                            .items
                            .push(user_message(&question_response_message(&response)));
                        self.save_context(&session_id, emit)?;
                        if response.outcome == QuestionOutcome::Cancelled && cancel.is_cancelled() {
                            return Ok(finish(
                                "cancelled",
                                String::new(),
                                steps,
                                usage,
                                cost_usd,
                                emit,
                            ));
                        }
                        continue;
                    }
                    Err(error) => {
                        self.current.items.extend(output.items);
                        let message = format!(
                            "[harness] question request rejected: {error}; answer directly or correct the dot-code-question block."
                        );
                        self.current.items.push(developer_message(&message));
                        emit(Event::Note {
                            session_id: session_id.clone(),
                            message,
                            error: false,
                        });
                        self.save_context(&session_id, emit)?;
                        let context_tokens = self.context_tokens();
                        self.emit_usage(&session_id, usage, cost_usd, context_tokens, emit);
                        continue;
                    }
                }
            }
            if !output.text.is_empty() {
                emit(Event::AssistantMessage {
                    session_id: session_id.clone(),
                    text: output.text.clone(),
                });
            }
            self.current.items.extend(output.items);
            if let Some(detail) = truncated.as_deref() {
                let message = format!("[harness] the model response was truncated: {detail}");
                self.current.items.push(developer_message(&message));
                emit(Event::Note {
                    session_id: session_id.clone(),
                    message,
                    error: false,
                });
            }
            self.save_context(&session_id, emit)?;
            let context_tokens = self.context_tokens();
            self.emit_usage(&session_id, usage, cost_usd, context_tokens, emit);
            if calls.is_empty() {
                if truncated.is_some() {
                    continue;
                }
                if self.drain_steer(&session_id, emit)? {
                    continue;
                }
                return Ok(finish(
                    "completed",
                    output.text,
                    steps,
                    usage,
                    cost_usd,
                    emit,
                ));
            }
            for (index, call) in calls.into_iter().enumerate() {
                if cancel.is_cancelled() {
                    self.repair_unfinished_calls(&session_id, emit)?;
                    return Ok(finish(
                        "cancelled",
                        String::new(),
                        steps,
                        usage,
                        cost_usd,
                        emit,
                    ));
                }
                let fallback_description = if call.name == "bash" {
                    bash_description(&call.arguments)
                } else {
                    String::new()
                };
                let parsed = if call.name == "bash" {
                    parse_bash_arguments(&call.arguments, self.options.interactive)
                } else {
                    Err(format!("unknown tool {}", call.name))
                };
                let (command, timeout_s, description) = match parsed {
                    Ok(parsed) => (parsed.command, parsed.timeout_s, parsed.description),
                    Err(error) => {
                        emit(Event::ToolStarted {
                            session_id: session_id.clone(),
                            call_id: call.call_id.clone(),
                            command: call.arguments.clone(),
                            description: fallback_description.clone(),
                        });
                        let output = format!("tool call rejected: {error}");
                        emit(Event::ToolFinished {
                            session_id: session_id.clone(),
                            call_id: call.call_id.clone(),
                            description: fallback_description,
                            exit_code: None,
                            status: "rejected".to_string(),
                            duration_ms: 0,
                            output_path: String::new(),
                            output_preview: output.clone(),
                        });
                        self.ensure_call_present(&call);
                        self.current
                            .items
                            .push(function_call_output(&call.call_id, &output));
                        self.save_context(&session_id, emit)?;
                        continue;
                    }
                };
                if self.options.approval_policy.needs_approval(&command)
                    && !self.session_approved.contains(&command)
                {
                    let request = build_approval_request(
                        self.options.turn_number,
                        &call.call_id,
                        &command,
                        &description,
                    );
                    let resolution = input.approve(request, cancel, emit);
                    if resolution.outcome == ApprovalOutcome::Cancelled || cancel.is_cancelled() {
                        self.repair_unfinished_calls(&session_id, emit)?;
                        return Ok(finish(
                            "cancelled",
                            String::new(),
                            steps,
                            usage,
                            cost_usd,
                            emit,
                        ));
                    }
                    if !approval_is_allowed(&resolution) {
                        emit(Event::ToolStarted {
                            session_id: session_id.clone(),
                            call_id: call.call_id.clone(),
                            command: command.clone(),
                            description: description.clone(),
                        });
                        let note = resolution
                            .note
                            .as_deref()
                            .filter(|note| !note.trim().is_empty())
                            .map(|note| format!(": {note}"))
                            .unwrap_or_default();
                        let output = format!("tool call denied by user{note}");
                        emit(Event::ToolFinished {
                            session_id: session_id.clone(),
                            call_id: call.call_id.clone(),
                            description,
                            exit_code: None,
                            status: "denied".to_string(),
                            duration_ms: 0,
                            output_path: String::new(),
                            output_preview: output.clone(),
                        });
                        self.ensure_call_present(&call);
                        self.current
                            .items
                            .push(function_call_output(&call.call_id, &output));
                        self.save_context(&session_id, emit)?;
                        continue;
                    }
                    if matches!(
                        resolution.outcome,
                        ApprovalOutcome::AllowedSession | ApprovalOutcome::AllowedAlways
                    ) {
                        self.session_approved.insert(command.clone());
                    }
                }
                emit(Event::ToolStarted {
                    session_id: session_id.clone(),
                    call_id: call.call_id.clone(),
                    command: command.clone(),
                    description: description.clone(),
                });
                let output_path = self.output_path(steps, index, &call.call_id);
                let bash_options = BashOptions {
                    cwd: self.options.cwd.clone(),
                    output_path,
                    default_timeout: Duration::from_secs(self.options.bash_default_timeout_s),
                    max_timeout: Duration::from_secs(self.options.bash_max_timeout_s),
                    preview_bytes: self.options.preview_bytes,
                    session_id: session_id.clone(),
                    env_policy: self.options.shell_environment_policy.clone(),
                    environment: self.options.environment.clone(),
                };
                let result = execute_bash(&command, timeout_s, &bash_options, cancel);
                let bash = match result {
                    Ok(result) => result,
                    Err(error) => {
                        let output = format!("failed to run bash: {error}");
                        emit(Event::ToolFinished {
                            session_id: session_id.clone(),
                            call_id: call.call_id.clone(),
                            description: description.clone(),
                            exit_code: None,
                            status: "error".to_string(),
                            duration_ms: 0,
                            output_path: String::new(),
                            output_preview: output.clone(),
                        });
                        self.ensure_call_present(&call);
                        self.current
                            .items
                            .push(function_call_output(&call.call_id, &output));
                        self.save_context(&session_id, emit)?;
                        continue;
                    }
                };
                emit(Event::ToolFinished {
                    session_id: session_id.clone(),
                    call_id: call.call_id.clone(),
                    description,
                    exit_code: bash.exit_code,
                    status: bash_status(&bash).to_string(),
                    duration_ms: bash.duration_ms,
                    output_path: bash.output_path.display().to_string(),
                    output_preview: bash.preview_content.clone(),
                });
                self.reload_context(&session_id, emit)?;
                self.ensure_call_present(&call);
                self.current
                    .items
                    .push(function_call_output(&call.call_id, &bash.preview));
                self.save_context(&session_id, emit)?;
                if bash.cancelled || cancel.is_cancelled() {
                    self.repair_unfinished_calls(&session_id, emit)?;
                    return Ok(finish(
                        "cancelled",
                        String::new(),
                        steps,
                        usage,
                        cost_usd,
                        emit,
                    ));
                }
            }
            let note = status_message(
                self.options.turn_number,
                &total_usage,
                self.context_tokens(),
                self.options.context_window,
                self.cost(total_usage),
                started.elapsed(),
            );
            self.current.items.push(developer_message(&note));
            self.save_context(&session_id, emit)?;
        }
    }

    fn context_tokens(&self) -> u64 {
        self.last_context
            .unwrap_or_else(|| self.estimated_context_tokens())
    }

    fn context_token_source(&self) -> ContextTokenSource {
        if self.last_context.is_some() {
            ContextTokenSource::ProviderUsage
        } else {
            ContextTokenSource::Estimated
        }
    }

    fn context_breakdown(&self) -> (ContextBreakdown, u64) {
        let system_tokens = estimate_text_tokens(&self.options.instructions);
        let tool = serde_json::json!({
            "name": "bash",
            "description": BASH_TOOL_DESCRIPTION,
            "parameters": bash_tool_schema(self.options.interactive),
        });
        let tool_schema_tokens = serde_json::to_string(&tool)
            .map(|text| estimate_text_tokens(&text))
            .unwrap_or(0);
        let (tool_result_tokens, message_tokens, image_tokens) =
            classify_item_tokens(&self.current.items);
        let breakdown = ContextBreakdown {
            system_tokens,
            tool_schema_tokens,
            tool_result_tokens,
            message_tokens,
            image_tokens,
        };
        let estimated_tokens = system_tokens
            .saturating_add(tool_schema_tokens)
            .saturating_add(tool_result_tokens)
            .saturating_add(message_tokens)
            .saturating_add(image_tokens);
        (breakdown, estimated_tokens)
    }

    fn estimated_context_tokens(&self) -> u64 {
        self.context_breakdown().1
    }

    fn over_window(&self) -> bool {
        self.options
            .context_window
            .is_some_and(|window| estimate_tokens(&self.current.items) >= window.max(1))
    }

    fn context_full_message(&self, detail: Option<String>) -> String {
        let window = self
            .options
            .context_window
            .map(|window| format!(" of {window} tokens"))
            .unwrap_or_default();
        match detail.filter(|value| !value.trim().is_empty()) {
            Some(detail) => {
                format!("the context no longer fits the model's window{window}: {detail}")
            }
            None => format!("the context no longer fits the model's window{window}"),
        }
    }

    fn finish_context_full(
        &mut self,
        session_id: &str,
        steps: u32,
        usage: Usage,
        elapsed: Duration,
        detail: Option<String>,
        emit: &mut dyn FnMut(Event),
    ) -> Result<TurnOutcome, AgentError> {
        if let Some(original) = self.compaction_original.take() {
            self.current.items = original;
            self.save_context(session_id, emit)?;
        }
        let message = self.context_full_message(detail);
        emit(Event::Error {
            session_id: session_id.to_string(),
            message: message.clone(),
        });
        let cost_usd = self.cost(usage);
        let elapsed_ms = elapsed.as_millis() as u64;
        emit(Event::TurnFinished {
            session_id: session_id.to_string(),
            status: "context_full".to_string(),
            reply: String::new(),
            turns: steps,
            usage,
            cost_usd,
            elapsed_ms,
        });
        Ok(TurnOutcome {
            status: "context_full".to_string(),
            reply: String::new(),
            steps,
            usage,
            cost_usd,
            elapsed_ms,
            error: Some(message),
        })
    }

    fn finish_max_cost(
        &self,
        session_id: &str,
        reason: String,
        steps: u32,
        usage: Usage,
        elapsed: Duration,
        emit: &mut dyn FnMut(Event),
    ) -> TurnOutcome {
        emit(Event::Note {
            session_id: session_id.to_string(),
            message: reason.clone(),
            error: false,
        });
        let cost_usd = self.cost(usage);
        let elapsed_ms = elapsed.as_millis() as u64;
        emit(Event::TurnFinished {
            session_id: session_id.to_string(),
            status: "stopped_max_cost".to_string(),
            reply: reason.clone(),
            turns: steps,
            usage,
            cost_usd,
            elapsed_ms,
        });
        TurnOutcome {
            status: "stopped_max_cost".to_string(),
            reply: reason,
            steps,
            usage,
            cost_usd,
            elapsed_ms,
            error: None,
        }
    }

    fn reload_context(
        &mut self,
        session_id: &str,
        emit: &mut dyn FnMut(Event),
    ) -> Result<(), AgentError> {
        match self.options.context.reload() {
            Ok(new_context) => {
                if new_context != self.current {
                    let before_items = self.current.items.len();
                    let after_items = new_context.items.len();
                    let tokens_before = self.current.tokens_estimate();
                    let tokens_after = new_context.tokens_estimate();
                    self.current = new_context;
                    self.pending_notes.push(format!(
                        "[harness] loaded your edited context.json ({before_items} -> {after_items} items)."
                    ));
                    emit(Event::ContextEdited {
                        session_id: session_id.to_string(),
                        accepted: true,
                        before_items,
                        after_items,
                        tokens_before,
                        tokens_after,
                        error: None,
                    });
                }
            }
            Err(error) => {
                let items = self.current.items.len();
                let tokens = self.current.tokens_estimate();
                let detail: String = error
                    .strip_prefix("context edit rejected: ")
                    .unwrap_or(&error)
                    .chars()
                    .take(1000)
                    .collect();
                if !self
                    .pending_notes
                    .iter()
                    .any(|note| note.starts_with("[harness] context edit rejected"))
                {
                    self.pending_notes.push(format!(
                        "[harness] context edit rejected: {detail}; the previous context stays in use."
                    ));
                }
                emit(Event::ContextEdited {
                    session_id: session_id.to_string(),
                    accepted: false,
                    before_items: items,
                    after_items: items,
                    tokens_before: tokens,
                    tokens_after: tokens,
                    error: Some(error),
                });
                self.save_context(session_id, emit)?;
            }
        }
        Ok(())
    }

    fn flush_notes(
        &mut self,
        session_id: &str,
        emit: &mut dyn FnMut(Event),
    ) -> Result<(), AgentError> {
        if self.pending_notes.is_empty() {
            return Ok(());
        }
        let note = std::mem::take(&mut self.pending_notes).join("\n");
        self.current.items.push(developer_message(&note));
        self.save_context(session_id, emit)
    }

    fn drain_steer(
        &mut self,
        session_id: &str,
        emit: &mut dyn FnMut(Event),
    ) -> Result<bool, AgentError> {
        let Some(queue) = &self.options.steer else {
            return Ok(false);
        };
        let items: Vec<SteerInput> = {
            let mut queue = queue
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            std::mem::take(&mut *queue)
        };
        let items: Vec<SteerInput> = items
            .into_iter()
            .filter_map(|item| {
                let text = item.text.trim().to_string();
                if text.is_empty() && item.images.is_empty() {
                    return None;
                }
                let text = if text.is_empty() {
                    if item.images.len() == 1 {
                        "(see the image)".to_string()
                    } else {
                        "(see the images)".to_string()
                    }
                } else {
                    text
                };
                Some(SteerInput {
                    text,
                    images: item.images,
                })
            })
            .collect();
        if items.is_empty() {
            return Ok(false);
        }
        for item in items {
            let urls: Vec<String> = item
                .images
                .iter()
                .filter_map(|image| image.data_url.clone())
                .collect();
            self.current
                .items
                .push(user_message_with_images(&item.text, &urls));
            emit(Event::UserMessage {
                session_id: session_id.to_string(),
                text: item.text,
                images: item.images,
                turn: Some(self.options.turn_number),
            });
        }
        self.save_context(session_id, emit)?;
        Ok(true)
    }

    fn save_context(
        &mut self,
        session_id: &str,
        emit: &mut dyn FnMut(Event),
    ) -> Result<(), AgentError> {
        if let Err(error) = self.options.context.save(&self.current) {
            emit(Event::Error {
                session_id: session_id.to_string(),
                message: format!("failed to save context: {error}"),
            });
            return Err(AgentError::Context(error));
        }
        Ok(())
    }

    fn repair_unfinished_calls(
        &mut self,
        session_id: &str,
        emit: &mut dyn FnMut(Event),
    ) -> Result<usize, AgentError> {
        let repaired = repair_open_calls(&mut self.current.items, INTERRUPTED_TOOL_OUTPUT);
        if repaired == 0 {
            return Ok(0);
        }
        self.current.items.push(developer_message(&format!(
            "[harness] {repaired} tool call(s) had no result because the turn stopped before they returned; each got an interrupted result."
        )));
        emit(Event::Note {
            session_id: session_id.to_string(),
            message: format!("closed {repaired} unfinished tool call(s)"),
            error: false,
        });
        self.save_context(session_id, emit)?;
        Ok(repaired)
    }

    fn compact_context(
        &mut self,
        tool: &ToolSpec,
        cancel: &CancelToken,
        emit: &mut dyn FnMut(Event),
    ) -> Result<CompactionOutcome, AgentError> {
        if self.compaction_attempted {
            return Ok(CompactionOutcome::not_applied());
        }
        self.compaction_attempted = true;
        let session_id = self.options.session_id.clone();
        let original = self.current.items.clone();
        let before = estimate_tokens(&original);
        let keep_tokens = compaction::keep_recent_tokens(self.options.context_window);
        let Some(prepared) = compaction::prepare(&original, keep_tokens) else {
            emit(Event::Note {
                session_id,
                message: "[harness] context compaction failed: no earlier history to summarize"
                    .to_string(),
                error: false,
            });
            return Ok(CompactionOutcome::not_applied());
        };
        let previous = compaction::previous_summary(&prepared.history);
        let prompt = compaction::prompt(&prepared.history, previous.as_deref());
        let items = vec![user_message(&prompt)];
        let output = match self.complete_with_retries(
            compaction::SUMMARY_INSTRUCTIONS,
            &items,
            tool,
            cancel,
            emit,
            false,
        ) {
            Ok(output) => output,
            Err(error) => {
                if error.kind == ProviderErrorKind::Cancelled || cancel.is_cancelled() {
                    return Ok(CompactionOutcome::not_applied());
                }
                emit(Event::Note {
                    session_id,
                    message: format!("[harness] context compaction failed: {}", error.message),
                    error: false,
                });
                return Ok(CompactionOutcome::not_applied());
            }
        };
        let usage = Some(output.usage);
        let reason = if output.refused.is_some() {
            Some("the summary was refused by the safety classifier")
        } else if output.truncated.is_some() {
            Some("the summary was truncated")
        } else if !function_calls(&output.items).is_empty() {
            Some("the summary contained tool calls")
        } else if output.text.trim().is_empty() {
            Some("the summary was empty")
        } else {
            None
        };
        if let Some(reason) = reason {
            emit(Event::Note {
                session_id,
                message: format!("[harness] context compaction failed: {reason}"),
                error: false,
            });
            return Ok(CompactionOutcome {
                applied: false,
                usage,
            });
        }
        let summary = output.text.trim().to_string();
        let replacement =
            compaction::replacement(prepared.original_task.as_ref(), &summary, &prepared.kept);
        let after = estimate_tokens(&replacement);
        if after >= before {
            emit(Event::Note {
                session_id,
                message:
                    "[harness] context compaction failed: the summary would not reduce the context"
                        .to_string(),
                error: false,
            });
            return Ok(CompactionOutcome {
                applied: false,
                usage,
            });
        }
        self.current.items = replacement;
        if let Err(error) = self.save_context(&session_id, emit) {
            self.current.items = original;
            return Err(error);
        }
        self.compaction_original = Some(original);
        emit(Event::Note {
            session_id,
            message: format!(
                "[harness] compacted context from {before} to {after} estimated tokens; the original task and recent messages were kept."
            ),
            error: false,
        });
        Ok(CompactionOutcome {
            applied: true,
            usage,
        })
    }

    fn emit_usage(
        &self,
        session_id: &str,
        usage: Usage,
        cost_usd: Option<f64>,
        context_tokens: u64,
        emit: &mut dyn FnMut(Event),
    ) {
        emit(Event::UsageUpdated {
            session_id: session_id.to_string(),
            usage,
            cost_usd,
            context_tokens,
            context_window: self.options.context_window,
            context: Some(self.context_details(context_tokens)),
        });
    }

    fn context_details(&self, context_tokens: u64) -> ContextDetails {
        let (breakdown, estimated_tokens) = self.context_breakdown();
        ContextDetails {
            estimated_tokens,
            breakdown,
            free_tokens: self
                .options
                .context_window
                .map(|window| window.saturating_sub(context_tokens)),
            cache_read_tokens: self.last_cache_read,
            compaction_threshold_tokens: self.options.context_window,
            manual_compaction_available: false,
            tokens_source: self.context_token_source(),
        }
    }

    fn emit_reconnect(
        &self,
        session_id: &str,
        status: ReconnectStatus,
        emit: &mut dyn FnMut(Event),
    ) {
        emit(Event::ReconnectChanged {
            session_id: session_id.to_string(),
            status,
        });
    }

    fn complete_with_retries(
        &self,
        instructions: &str,
        items: &[Value],
        tool: &ToolSpec,
        cancel: &CancelToken,
        emit: &mut dyn FnMut(Event),
        stream_visible: bool,
    ) -> Result<ProviderOutput, ProviderError> {
        let session_id = &self.options.session_id;
        let retry_started = Instant::now();
        let mut stream_attempts = 0_u32;
        let mut reconnected = false;
        let mut disconnected_sent = false;
        let mut last_stage = ReconnectStage::Request;
        let mut last_attempt = 0_u32;
        let mut last_max = 0_u32;
        loop {
            if cancel.is_cancelled() {
                if reconnected {
                    self.emit_reconnect(
                        session_id,
                        ReconnectStatus {
                            phase: ReconnectPhase::Cancelled,
                            stage: last_stage,
                            attempt: last_attempt,
                            max_attempts: last_max,
                            delay_ms: 0,
                            message: "Reconnect cancelled.".to_string(),
                            resumes_turn: false,
                            can_retry_now: false,
                            can_cancel: false,
                        },
                        emit,
                    );
                }
                return Err(ProviderError::cancelled());
            }
            let mut request_attempts = 0_u32;
            let error = loop {
                if cancel.is_cancelled() {
                    if reconnected {
                        self.emit_reconnect(
                            session_id,
                            ReconnectStatus {
                                phase: ReconnectPhase::Cancelled,
                                stage: last_stage,
                                attempt: last_attempt,
                                max_attempts: last_max,
                                delay_ms: 0,
                                message: "Reconnect cancelled.".to_string(),
                                resumes_turn: false,
                                can_retry_now: false,
                                can_cancel: false,
                            },
                            emit,
                        );
                    }
                    return Err(ProviderError::cancelled());
                }
                let request = ProviderRequest {
                    instructions,
                    items,
                    tool: Some(tool),
                    trace: self.options.trace.as_deref(),
                    cancel,
                };
                let result = self.options.provider.complete(&request, &mut |event| {
                    if !stream_visible {
                        return;
                    }
                    match event {
                        StreamEvent::TextDelta(delta) => emit(Event::TextDelta {
                            session_id: session_id.clone(),
                            delta,
                        }),
                        StreamEvent::ReasoningDelta(delta) => emit(Event::ReasoningDelta {
                            session_id: session_id.clone(),
                            delta,
                        }),
                    }
                });
                match result {
                    Ok(output) => {
                        if reconnected {
                            self.emit_reconnect(
                                session_id,
                                ReconnectStatus {
                                    phase: ReconnectPhase::Recovered,
                                    stage: last_stage,
                                    attempt: last_attempt,
                                    max_attempts: last_max,
                                    delay_ms: 0,
                                    message: "Connection restored; the current turn continues."
                                        .to_string(),
                                    resumes_turn: true,
                                    can_retry_now: false,
                                    can_cancel: false,
                                },
                                emit,
                            );
                        }
                        return Ok(output);
                    }
                    Err(error)
                        if error.kind == ProviderErrorKind::Cancelled || cancel.is_cancelled() =>
                    {
                        if reconnected {
                            self.emit_reconnect(
                                session_id,
                                ReconnectStatus {
                                    phase: ReconnectPhase::Cancelled,
                                    stage: last_stage,
                                    attempt: last_attempt,
                                    max_attempts: last_max,
                                    delay_ms: 0,
                                    message: "Reconnect cancelled.".to_string(),
                                    resumes_turn: false,
                                    can_retry_now: false,
                                    can_cancel: false,
                                },
                                emit,
                            );
                        }
                        return Err(ProviderError::cancelled());
                    }
                    Err(error)
                        if error.stage == ErrorStage::Request
                            && error.is_retryable()
                            && !error.is_context_overflow()
                            && !error.is_unpaired_tool_error()
                            && request_attempts < self.options.request_max_retries
                            && self.retry_allowed(
                                retry_started,
                                request_attempts + 1,
                                error.retry_after,
                            ) =>
                    {
                        request_attempts += 1;
                        reconnected = true;
                        last_stage = ReconnectStage::Request;
                        last_attempt = request_attempts;
                        last_max = self.options.request_max_retries;
                        let delay = retry_delay(request_attempts, error.retry_after);
                        if !disconnected_sent {
                            self.emit_reconnect(
                                session_id,
                                ReconnectStatus {
                                    phase: ReconnectPhase::Disconnected,
                                    stage: last_stage,
                                    attempt: request_attempts,
                                    max_attempts: last_max,
                                    delay_ms: duration_millis(delay),
                                    message: error.message.clone(),
                                    resumes_turn: true,
                                    can_retry_now: false,
                                    can_cancel: true,
                                },
                                emit,
                            );
                            disconnected_sent = true;
                        }
                        self.emit_reconnect(
                            session_id,
                            ReconnectStatus {
                                phase: ReconnectPhase::Reconnecting,
                                stage: last_stage,
                                attempt: request_attempts,
                                max_attempts: last_max,
                                delay_ms: duration_millis(delay),
                                message: error.message.clone(),
                                resumes_turn: true,
                                can_retry_now: false,
                                can_cancel: true,
                            },
                            emit,
                        );
                        emit(Event::Note {
                            session_id: session_id.clone(),
                            message: format!(
                                "retrying model request ({}/{}): {}",
                                request_attempts, self.options.request_max_retries, error.message
                            ),
                            error: false,
                        });
                        if sleep_with_cancel(delay, cancel) {
                            self.emit_reconnect(
                                session_id,
                                ReconnectStatus {
                                    phase: ReconnectPhase::Cancelled,
                                    stage: last_stage,
                                    attempt: last_attempt,
                                    max_attempts: last_max,
                                    delay_ms: 0,
                                    message: "Reconnect cancelled.".to_string(),
                                    resumes_turn: false,
                                    can_retry_now: false,
                                    can_cancel: false,
                                },
                                emit,
                            );
                            return Err(ProviderError::cancelled());
                        }
                    }
                    Err(error) => break error,
                }
            };
            if error.stage == ErrorStage::Stream
                && error.is_retryable()
                && !error.is_context_overflow()
                && stream_attempts < self.options.stream_max_retries
                && self.retry_allowed(retry_started, stream_attempts + 1, error.retry_after)
            {
                stream_attempts += 1;
                reconnected = true;
                last_stage = ReconnectStage::Stream;
                last_attempt = stream_attempts;
                last_max = self.options.stream_max_retries;
                let delay = retry_delay(stream_attempts, error.retry_after);
                if !disconnected_sent {
                    self.emit_reconnect(
                        session_id,
                        ReconnectStatus {
                            phase: ReconnectPhase::Disconnected,
                            stage: last_stage,
                            attempt: stream_attempts,
                            max_attempts: last_max,
                            delay_ms: duration_millis(delay),
                            message: error.message.clone(),
                            resumes_turn: true,
                            can_retry_now: false,
                            can_cancel: true,
                        },
                        emit,
                    );
                    disconnected_sent = true;
                }
                self.emit_reconnect(
                    session_id,
                    ReconnectStatus {
                        phase: ReconnectPhase::Reconnecting,
                        stage: last_stage,
                        attempt: stream_attempts,
                        max_attempts: last_max,
                        delay_ms: duration_millis(delay),
                        message: error.message.clone(),
                        resumes_turn: true,
                        can_retry_now: false,
                        can_cancel: true,
                    },
                    emit,
                );
                emit(Event::Note {
                    session_id: session_id.clone(),
                    message: format!(
                        "reconnecting model stream ({}/{}): {}",
                        stream_attempts, self.options.stream_max_retries, error.message
                    ),
                    error: false,
                });
                if sleep_with_cancel(delay, cancel) {
                    self.emit_reconnect(
                        session_id,
                        ReconnectStatus {
                            phase: ReconnectPhase::Cancelled,
                            stage: last_stage,
                            attempt: last_attempt,
                            max_attempts: last_max,
                            delay_ms: 0,
                            message: "Reconnect cancelled.".to_string(),
                            resumes_turn: false,
                            can_retry_now: false,
                            can_cancel: false,
                        },
                        emit,
                    );
                    return Err(ProviderError::cancelled());
                }
                continue;
            }
            if reconnected {
                let (stage, attempt, max_attempts) =
                    if error.stage == ErrorStage::Stream && stream_attempts > 0 {
                        (
                            ReconnectStage::Stream,
                            stream_attempts,
                            self.options.stream_max_retries,
                        )
                    } else if request_attempts > 0 {
                        (
                            ReconnectStage::Request,
                            request_attempts,
                            self.options.request_max_retries,
                        )
                    } else {
                        (last_stage, last_attempt, last_max)
                    };
                self.emit_reconnect(
                    session_id,
                    ReconnectStatus {
                        phase: ReconnectPhase::Failed,
                        stage,
                        attempt,
                        max_attempts,
                        delay_ms: 0,
                        message: error.message.clone(),
                        resumes_turn: false,
                        can_retry_now: false,
                        can_cancel: false,
                    },
                    emit,
                );
            }
            return Err(error);
        }
    }

    fn call_provider(
        &mut self,
        tool: &ToolSpec,
        cancel: &CancelToken,
        emit: &mut dyn FnMut(Event),
    ) -> ProviderOutcome {
        let mut repaired_unpaired = false;
        loop {
            let result = self.complete_with_retries(
                &self.options.instructions,
                &self.current.items,
                tool,
                cancel,
                emit,
                true,
            );
            match result {
                Ok(output) => return ProviderOutcome::Output(output),
                Err(error)
                    if error.kind == ProviderErrorKind::Cancelled || cancel.is_cancelled() =>
                {
                    return ProviderOutcome::Cancelled;
                }
                Err(error) if error.is_context_overflow() => {
                    return ProviderOutcome::Overflow(error.message);
                }
                Err(error) if error.is_image_rejection() => {
                    let removed = replace_image_parts(&mut self.current.items, REJECTED_IMAGE_NOTE);
                    if removed == 0 {
                        return ProviderOutcome::Error(error.message);
                    }
                    let session_id = self.options.session_id.clone();
                    emit(Event::Note {
                        session_id: session_id.clone(),
                        message: format!(
                            "the API rejected an attached image; removed {removed} image(s) from the context"
                        ),
                        error: false,
                    });
                    if let Err(save_error) = self.save_context(&session_id, emit) {
                        return ProviderOutcome::Error(save_error.to_string());
                    }
                    continue;
                }
                Err(error) if error.is_unpaired_tool_error() && !repaired_unpaired => {
                    repaired_unpaired = true;
                    let session_id = self.options.session_id.clone();
                    match self.repair_unfinished_calls(&session_id, emit) {
                        Ok(repaired) if repaired > 0 => continue,
                        Ok(_) => return ProviderOutcome::Error(error.message),
                        Err(error) => return ProviderOutcome::Error(error.to_string()),
                    }
                }
                Err(error) => return ProviderOutcome::Error(error.message),
            }
        }
    }

    fn ensure_call_present(&mut self, call: &ToolCall) {
        let present = self.current.items.iter().any(|item| {
            item.get("type").and_then(serde_json::Value::as_str) == Some("function_call")
                && item.get("call_id").and_then(serde_json::Value::as_str)
                    == Some(call.call_id.as_str())
        });
        if !present {
            self.current
                .items
                .push(function_call(&call.call_id, &call.name, &call.arguments));
        }
    }

    fn retry_allowed(
        &self,
        started: Instant,
        next_attempt: u32,
        retry_after: Option<Duration>,
    ) -> bool {
        if self.options.unbounded_connection_retries {
            return true;
        }
        let Some(budget) = self.options.retry_budget_s else {
            return true;
        };
        let delay = retry_delay(next_attempt, retry_after);
        started.elapsed().saturating_add(delay) <= Duration::from_secs(budget)
    }

    fn strip_refused_turn_images(&mut self) -> usize {
        let Some(snapshot) = self.turn_user_message.as_ref() else {
            return 0;
        };
        if image_count(std::slice::from_ref(snapshot)) == 0 {
            return 0;
        }
        let Some(index) = self.current.items.iter().rposition(|item| {
            item.get("type").and_then(Value::as_str) == Some("message")
                && item.get("role").and_then(Value::as_str) == Some("user")
        }) else {
            return 0;
        };
        if self.current.items[index] != *snapshot {
            return 0;
        }
        remove_image_parts(&mut self.current.items[index])
    }

    fn cost(&self, usage: Usage) -> Option<f64> {
        self.options.price.map(|price| estimate_cost(price, usage))
    }

    fn budget_reason(&self, total_usage: Usage) -> Option<String> {
        let limit = self.options.max_cost_usd?;
        match self.cost(total_usage) {
            Some(cost) if cost >= limit => Some(format!("max_cost_usd={limit} reached")),
            Some(_) => None,
            None => Some(format!(
                "cannot enforce max_cost_usd={limit}: pricing is unknown for this model"
            )),
        }
    }

    fn output_path(&self, steps: u32, index: usize, call_id: &str) -> PathBuf {
        let safe: String = call_id
            .chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                    character
                } else {
                    '_'
                }
            })
            .take(40)
            .collect();
        let safe = if safe.is_empty() {
            "call".to_string()
        } else {
            safe
        };
        self.options
            .outputs_dir
            .join(format!("s{steps:04}-c{}-{safe}.log", index + 1))
    }
}

struct CompactionOutcome {
    applied: bool,
    usage: Option<Usage>,
}

impl CompactionOutcome {
    fn not_applied() -> Self {
        Self {
            applied: false,
            usage: None,
        }
    }
}

enum ProviderOutcome {
    Output(ProviderOutput),
    Cancelled,
    Overflow(String),
    Error(String),
}

fn bash_status(result: &crate::bash::BashResult) -> &'static str {
    if result.cancelled {
        "cancelled"
    } else if result.timed_out {
        "timeout"
    } else if result.exit_code == Some(0) {
        "ok"
    } else {
        "error"
    }
}

fn retry_delay(attempt: u32, retry_after: Option<Duration>) -> Duration {
    retry_after.unwrap_or_else(|| {
        let exponent = attempt.saturating_sub(1).min(5);
        Duration::from_millis(200_u64.saturating_mul(1_u64 << exponent))
    })
}

fn duration_millis(duration: Duration) -> u64 {
    duration.as_millis().min(u128::from(u64::MAX)) as u64
}

fn sleep_with_cancel(duration: Duration, cancel: &CancelToken) -> bool {
    let started = std::time::Instant::now();
    while started.elapsed() < duration {
        if cancel.is_cancelled() {
            return true;
        }
        thread::sleep(Duration::from_millis(25).min(duration.saturating_sub(started.elapsed())));
    }
    cancel.is_cancelled()
}

fn status_message(
    turn: u32,
    usage: &Usage,
    context_tokens: u64,
    context_window: Option<u64>,
    cost_usd: Option<f64>,
    elapsed: Duration,
) -> String {
    let cost = cost_usd
        .map(|value| format!(" | ${value:.2}"))
        .unwrap_or_else(|| " | cost unknown".to_string());
    let context = match context_window {
        Some(window) => format!("{context_tokens} / {window}"),
        None => context_tokens.to_string(),
    };
    format!(
        "[harness] turn {turn} | context {context} tokens | total in {} (cached {}) out {} | {:.1}s elapsed{cost}",
        usage.input_tokens,
        usage.cached_tokens,
        usage.output_tokens,
        elapsed.as_secs_f64()
    )
}

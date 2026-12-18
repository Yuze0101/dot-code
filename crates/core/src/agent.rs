use crate::bash::{execute_bash, parse_bash_arguments, BashOptions};
use crate::cancel::CancelToken;
use crate::context::{
    developer_message, estimate_tokens, function_call, function_call_output, function_calls,
    repair_open_calls, ContextFile, ContextStore, ToolCall, INTERRUPTED_TOOL_OUTPUT,
};
use crate::event::{Event, Usage};
use crate::pricing::{estimate_cost, Price};
use crate::prompt::bash_tool_schema;
use crate::provider::{
    Provider, ProviderErrorKind, ProviderRequest, StreamEvent, ToolSpec, TraceSink,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use thiserror::Error;

const MAX_EMPTY_REPLIES: u32 = 3;
const EMPTY_REPLY_DELAY: Duration = Duration::from_millis(250);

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
    pub max_retries: u32,
    pub preview_bytes: usize,
    pub bash_default_timeout_s: u64,
    pub bash_max_timeout_s: u64,
    pub price: Option<Price>,
    pub trace: Option<Arc<dyn TraceSink>>,
}

pub struct Agent {
    options: AgentOptions,
    current: ContextFile,
    pending_notes: Vec<String>,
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
        Ok(Self {
            options,
            current,
            pending_notes: Vec::new(),
        })
    }

    pub fn run_turn(
        &mut self,
        cancel: &CancelToken,
        emit: &mut dyn FnMut(Event),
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
        let tool = ToolSpec {
            name: "bash".to_string(),
            description: "Run a shell command with bash -lc.".to_string(),
            parameters: bash_tool_schema(),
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
            self.reload_context(&session_id, emit)?;
            self.repair_unfinished_calls(&session_id, emit)?;
            self.flush_notes(&session_id, emit)?;
            steps += 1;
            let output = match self.call_provider(&tool, cancel, emit) {
                ProviderOutcome::Output(output) => output,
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
            };
            usage.add_assign(output.usage);
            total_usage.add_assign(output.usage);
            let cost_usd = self.cost(usage);
            let calls = function_calls(&output.items);
            if output.text.trim().is_empty() && calls.is_empty() {
                empty_replies += 1;
                emit(Event::UsageUpdated {
                    session_id: session_id.clone(),
                    usage,
                    cost_usd,
                    context_tokens: estimate_tokens(&self.current.items),
                });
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
            if !output.text.is_empty() {
                emit(Event::AssistantMessage {
                    session_id: session_id.clone(),
                    text: output.text.clone(),
                });
            }
            self.current.items.extend(output.items);
            self.save_context(&session_id, emit)?;
            emit(Event::UsageUpdated {
                session_id: session_id.clone(),
                usage,
                cost_usd,
                context_tokens: estimate_tokens(&self.current.items),
            });
            if calls.is_empty() {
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
                let parsed = if call.name == "bash" {
                    parse_bash_arguments(&call.arguments)
                } else {
                    Err(format!("unknown tool {}", call.name))
                };
                let (command, timeout_s) = match parsed {
                    Ok(parsed) => parsed,
                    Err(error) => {
                        emit(Event::ToolStarted {
                            session_id: session_id.clone(),
                            call_id: call.call_id.clone(),
                            command: call.arguments.clone(),
                        });
                        let output = format!("tool call rejected: {error}");
                        emit(Event::ToolFinished {
                            session_id: session_id.clone(),
                            call_id: call.call_id.clone(),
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
                emit(Event::ToolStarted {
                    session_id: session_id.clone(),
                    call_id: call.call_id.clone(),
                    command: command.clone(),
                });
                let output_path = self.output_path(steps, index, &call.call_id);
                let bash_options = BashOptions {
                    cwd: self.options.cwd.clone(),
                    output_path,
                    default_timeout: Duration::from_secs(self.options.bash_default_timeout_s),
                    max_timeout: Duration::from_secs(self.options.bash_max_timeout_s),
                    preview_bytes: self.options.preview_bytes,
                };
                let result = execute_bash(&command, timeout_s, &bash_options, cancel);
                let bash = match result {
                    Ok(result) => result,
                    Err(error) => {
                        let output = format!("failed to run bash: {error}");
                        emit(Event::ToolFinished {
                            session_id: session_id.clone(),
                            call_id: call.call_id.clone(),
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
            let context_tokens = estimate_tokens(&self.current.items);
            let note = status_message(
                self.options.turn_number,
                &total_usage,
                context_tokens,
                self.cost(total_usage),
                started.elapsed(),
            );
            self.current.items.push(developer_message(&note));
            self.save_context(&session_id, emit)?;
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
                let detail: String = error.chars().take(1000).collect();
                self.pending_notes.push(format!(
                    "[harness] context edit rejected: {detail}; the previous context stays in use."
                ));
                emit(Event::ContextEdited {
                    session_id: session_id.to_string(),
                    accepted: false,
                    before_items: items,
                    after_items: items,
                    tokens_before: tokens,
                    tokens_after: tokens,
                    error: Some(error),
                });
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
    ) -> Result<(), AgentError> {
        let repaired = repair_open_calls(&mut self.current.items, INTERRUPTED_TOOL_OUTPUT);
        if repaired == 0 {
            return Ok(());
        }
        self.current.items.push(developer_message(&format!(
            "[harness] {repaired} tool call(s) had no result because the turn stopped before they returned; each got an interrupted result."
        )));
        emit(Event::Note {
            session_id: session_id.to_string(),
            message: format!("closed {repaired} unfinished tool call(s)"),
            error: false,
        });
        self.save_context(session_id, emit)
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

    fn cost(&self, usage: Usage) -> Option<f64> {
        self.options.price.map(|price| estimate_cost(price, usage))
    }

    fn call_provider(
        &self,
        tool: &ToolSpec,
        cancel: &CancelToken,
        emit: &mut dyn FnMut(Event),
    ) -> ProviderOutcome {
        let mut attempt = 0_u32;
        loop {
            if cancel.is_cancelled() {
                return ProviderOutcome::Cancelled;
            }
            let request = ProviderRequest {
                instructions: &self.options.instructions,
                items: &self.current.items,
                tool,
                trace: self.options.trace.as_deref(),
                cancel,
            };
            let session_id = &self.options.session_id;
            let result = self
                .options
                .provider
                .complete(&request, &mut |event| match event {
                    StreamEvent::TextDelta(delta) => emit(Event::TextDelta {
                        session_id: session_id.clone(),
                        delta,
                    }),
                    StreamEvent::ReasoningDelta(delta) => emit(Event::ReasoningDelta {
                        session_id: session_id.clone(),
                        delta,
                    }),
                });
            match result {
                Ok(output) => return ProviderOutcome::Output(output),
                Err(error)
                    if error.kind == ProviderErrorKind::Cancelled || cancel.is_cancelled() =>
                {
                    return ProviderOutcome::Cancelled;
                }
                Err(error) if error.is_retryable() && attempt < self.options.max_retries => {
                    attempt += 1;
                    let delay = error.retry_after.unwrap_or_else(|| {
                        Duration::from_millis(250_u64.saturating_mul(1_u64 << (attempt - 1).min(5)))
                    });
                    emit(Event::Note {
                        session_id: session_id.clone(),
                        message: format!("retrying model request: {}", error.message),
                        error: false,
                    });
                    if sleep_with_cancel(delay, cancel) {
                        return ProviderOutcome::Cancelled;
                    }
                }
                Err(error) => return ProviderOutcome::Error(error.message),
            }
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

enum ProviderOutcome {
    Output(crate::provider::ProviderOutput),
    Cancelled,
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
    cost_usd: Option<f64>,
    elapsed: Duration,
) -> String {
    let cost = cost_usd
        .map(|value| format!(" | ${value:.2}"))
        .unwrap_or_else(|| " | cost unknown".to_string());
    format!(
        "[harness] turn {turn} | context {context_tokens} tokens | total in {} (cached {}) out {} | {:.1}s elapsed{cost}",
        usage.input_tokens,
        usage.cached_tokens,
        usage.output_tokens,
        elapsed.as_secs_f64()
    )
}

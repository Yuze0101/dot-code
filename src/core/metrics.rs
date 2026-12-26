//! Local, opt-out-free harness telemetry: what the model used and how.
//!
//! One JSON line is appended to `$SESSION/metrics/turns.jsonl` per turn. The
//! record contains only metadata/aggregates (mode, action, durations, token
//! usage, conflicts, descriptions); it never stores full cell code or output.
use crate::core::edits::FileEdit;
use crate::core::usage::Usage;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const METRICS_VERSION: u32 = 1;
const MAX_DESCRIPTION_CHARS: usize = 160;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn truncate_description(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= MAX_DESCRIPTION_CHARS {
        line
    } else {
        let mut out: String = line.chars().take(MAX_DESCRIPTION_CHARS).collect();
        out.push('…');
        out
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RequestMetric {
    pub step: u32,
    pub attempt: u32,
    pub duration_ms: u64,
    #[serde(default)]
    pub first_delta_ms: Option<u64>,
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default)]
    pub cached_tokens: u64,
    #[serde(default)]
    pub tool_calls: usize,
    #[serde(default)]
    pub text_chars: usize,
    #[serde(default)]
    pub reasoning_chars: usize,
}

impl RequestMetric {
    /// Time spent streaming output after the first delta; falls back to the
    /// full request duration when the provider never reported a first delta.
    pub fn generation_ms(&self) -> u64 {
        match self.first_delta_ms {
            Some(first) if first < self.duration_ms => self.duration_ms - first,
            _ => self.duration_ms,
        }
    }

    /// Decode speed for this request, excluding time-to-first-token.
    pub fn output_tokens_per_sec(&self) -> f64 {
        let generation_ms = self.generation_ms();
        if generation_ms == 0 {
            return 0.0;
        }
        self.output_tokens as f64 / (generation_ms as f64 / 1000.0)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolCallMetric {
    pub tool: String,
    pub action: String,
    pub status: i32,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub conflict: bool,
    #[serde(default)]
    pub posthoc_conflict: bool,
    #[serde(default)]
    pub code_chars: usize,
    #[serde(default)]
    pub code_lines: usize,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub timeout_s: Option<u64>,
    #[serde(default)]
    pub editing_count: usize,
    #[serde(default)]
    pub files_edited: usize,
    #[serde(default)]
    pub lines_added: usize,
    #[serde(default)]
    pub lines_removed: usize,
    #[serde(default)]
    pub output_chars: usize,
    #[serde(default)]
    pub bindings_count: usize,
    #[serde(default)]
    pub has_table: bool,
}

impl ToolCallMetric {
    pub fn new(tool: &str, action: &str) -> Self {
        Self {
            tool: tool.to_string(),
            action: action.to_string(),
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TurnMetrics {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub turn: u32,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub started_at_ms: u64,
    #[serde(default)]
    pub finished_at_ms: u64,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub steps: u32,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub tools_enabled: Vec<String>,
    #[serde(default)]
    pub auto_tools: bool,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub usage: Usage,
    #[serde(default)]
    pub cost_usd: Option<f64>,
    #[serde(default)]
    pub context_tokens: u64,
    #[serde(default)]
    pub context_window: Option<u64>,
    #[serde(default)]
    pub requests: Vec<RequestMetric>,
    #[serde(default)]
    pub tool_calls: Vec<ToolCallMetric>,
    #[serde(default)]
    pub stale_conflicts: u32,
    #[serde(default)]
    pub posthoc_conflicts: u32,
    #[serde(default)]
    pub provider_retries: u32,
    #[serde(default)]
    pub provider_errors: u32,
    #[serde(default)]
    pub context_reloads: u32,
    #[serde(default)]
    pub context_rollbacks: u32,
    #[serde(default)]
    pub effort_changes: u32,
    #[serde(default)]
    pub edited_files: usize,
    #[serde(default)]
    pub lines_added: usize,
    #[serde(default)]
    pub lines_removed: usize,
}

pub struct TurnRecorder {
    metrics: TurnMetrics,
    session_dir: PathBuf,
    started: Instant,
    finished: bool,
    edited_paths: BTreeSet<String>,
    lines_added: usize,
    lines_removed: usize,
}

impl TurnRecorder {
    pub fn new(
        session_dir: &Path,
        model: &str,
        tools_enabled: &[String],
        auto_tools: bool,
        effort: Option<&str>,
    ) -> Self {
        let session_id = session_dir
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .to_string();
        let metrics = TurnMetrics {
            version: METRICS_VERSION,
            session_id,
            started_at_ms: now_ms(),
            model: model.to_string(),
            tools_enabled: tools_enabled.to_vec(),
            auto_tools,
            effort: effort.map(ToString::to_string),
            ..Default::default()
        };
        Self {
            metrics,
            session_dir: session_dir.to_path_buf(),
            started: Instant::now(),
            finished: false,
            edited_paths: BTreeSet::new(),
            lines_added: 0,
            lines_removed: 0,
        }
    }

    pub fn started_at_ms(&self) -> u64 {
        self.metrics.started_at_ms
    }

    pub fn record_request(
        &mut self,
        step: usize,
        attempt: u32,
        duration: Duration,
        first_delta: Option<Duration>,
        usage: Usage,
        tool_calls: usize,
        text_chars: usize,
        reasoning_chars: usize,
    ) {
        self.metrics.usage.add_assign(usage);
        self.metrics.requests.push(RequestMetric {
            step: step as u32,
            attempt,
            duration_ms: duration.as_millis() as u64,
            first_delta_ms: first_delta.map(|value| value.as_millis() as u64),
            input_tokens: usage.input_tokens,
            output_tokens: usage.output_tokens,
            cached_tokens: usage.cached_tokens,
            tool_calls,
            text_chars,
            reasoning_chars,
        });
    }

    pub fn record_tool(&mut self, metric: ToolCallMetric) {
        self.metrics.tool_calls.push(metric);
    }

    pub fn record_edits(&mut self, edits: &[FileEdit]) {
        for edit in edits {
            if !edit.path.is_empty() {
                self.edited_paths.insert(edit.path.clone());
            }
            self.lines_added += edit.added;
            self.lines_removed += edit.removed;
        }
    }

    pub fn stale_conflict(&mut self) {
        self.metrics.stale_conflicts += 1;
    }

    pub fn posthoc_conflict(&mut self) {
        self.metrics.posthoc_conflicts += 1;
    }

    pub fn provider_retry(&mut self) {
        self.metrics.provider_retries += 1;
    }

    pub fn provider_error(&mut self) {
        self.metrics.provider_errors += 1;
    }

    pub fn context_reload(&mut self) {
        self.metrics.context_reloads += 1;
    }

    pub fn context_rollback(&mut self) {
        self.metrics.context_rollbacks += 1;
    }

    pub fn effort_changed(&mut self, effort: Option<&str>) {
        self.metrics.effort_changes += 1;
        self.metrics.effort = effort.map(ToString::to_string);
    }

    pub fn set_context(
        &mut self,
        cost_usd: Option<f64>,
        context_tokens: u64,
        context_window: Option<u64>,
    ) {
        self.metrics.cost_usd = cost_usd;
        self.metrics.context_tokens = context_tokens;
        self.metrics.context_window = context_window;
    }

    pub fn finish(mut self, status: &str) {
        self.write(status);
        self.finished = true;
    }

    fn write(&mut self, status: &str) {
        self.metrics.status = status.to_string();
        self.metrics.steps = self.metrics.requests.len() as u32;
        self.metrics.finished_at_ms = now_ms();
        self.metrics.duration_ms = self.started.elapsed().as_millis() as u64;
        self.metrics.edited_files = self.edited_paths.len();
        self.metrics.lines_added = self.lines_added;
        self.metrics.lines_removed = self.lines_removed;
        let _ = append_turn_metrics(&self.session_dir, &mut self.metrics);
    }
}

impl Drop for TurnRecorder {
    fn drop(&mut self) {
        if !self.finished {
            self.write("incomplete");
            self.finished = true;
        }
    }
}

pub fn make_tool_metric(
    tool: &str,
    action: &str,
    status: i32,
    duration_ms: u64,
    description: &str,
    code: &str,
    timeout_s: Option<u64>,
    editing_count: usize,
) -> ToolCallMetric {
    ToolCallMetric {
        tool: tool.to_string(),
        action: action.to_string(),
        status,
        duration_ms,
        conflict: false,
        posthoc_conflict: false,
        code_chars: code.chars().count(),
        code_lines: if code.is_empty() {
            0
        } else {
            code.lines().count()
        },
        description: truncate_description(description),
        timeout_s,
        editing_count,
        files_edited: 0,
        lines_added: 0,
        lines_removed: 0,
        output_chars: 0,
        bindings_count: 0,
        has_table: false,
    }
}

pub fn metrics_path(session_dir: &Path) -> PathBuf {
    session_dir.join("metrics").join("turns.jsonl")
}

pub fn append_turn_metrics(session_dir: &Path, metrics: &mut TurnMetrics) -> Result<()> {
    if metrics.version == 0 {
        metrics.version = METRICS_VERSION;
    }
    if metrics.session_id.is_empty() {
        metrics.session_id = session_dir
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .to_string();
    }
    if metrics.turn == 0 {
        metrics.turn = read_session_metrics(session_dir).len() as u32 + 1;
    }
    let path = metrics_path(session_dir);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let line = serde_json::to_string(metrics)?;
    let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
    writeln!(file, "{line}")?;
    Ok(())
}

pub fn read_session_metrics(session_dir: &Path) -> Vec<TurnMetrics> {
    let Ok(text) = fs::read_to_string(metrics_path(session_dir)) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| serde_json::from_str::<TurnMetrics>(line).ok())
        .collect()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ModelStats {
    pub turns: usize,
    pub requests: usize,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_tokens: u64,
    pub cost_usd: f64,
    pub duration_ms: u64,
    pub model_request_ms: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolStats {
    pub calls: usize,
    pub ok: usize,
    pub failed: usize,
    pub conflicts: usize,
    pub posthoc_conflicts: usize,
    pub duration_ms: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ActionStats {
    pub calls: usize,
    pub ok: usize,
    pub failed: usize,
    pub conflicts: usize,
    pub posthoc_conflicts: usize,
    pub duration_ms: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct StatsSummary {
    pub turns: usize,
    pub completed: usize,
    pub cancelled: usize,
    pub errors: usize,
    pub other_statuses: usize,
    pub duration_ms: u64,
    pub avg_turn_ms: f64,
    pub model_request_ms: u64,
    pub avg_request_ms: f64,
    pub avg_first_delta_ms: Option<f64>,
    pub tool_time_ms: u64,
    pub model_requests: usize,
    pub tool_calls: usize,
    pub stale_conflicts: u64,
    pub posthoc_conflicts: u64,
    pub provider_retries: u64,
    pub provider_errors: u64,
    pub context_reloads: u64,
    pub context_rollbacks: u64,
    pub effort_changes: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_tokens: u64,
    pub cost_usd: f64,
    #[serde(default)]
    pub priced_turns: usize,
    #[serde(default)]
    pub cache_hit_rate: f64,
    #[serde(default)]
    pub output_tokens_per_sec: f64,
    #[serde(default)]
    pub edited_files: usize,
    #[serde(default)]
    pub lines_added: usize,
    #[serde(default)]
    pub lines_removed: usize,
    pub by_model: BTreeMap<String, ModelStats>,
    pub by_tool: BTreeMap<String, ToolStats>,
    pub by_tool_action: BTreeMap<String, ActionStats>,
    pub by_action_category: BTreeMap<String, ActionStats>,
    pub by_tool_selection: BTreeMap<String, usize>,
}

/// Group protocol actions into TUI/stat categories.
pub fn action_category(action: &str) -> &'static str {
    match action {
        "eval" => "work",
        "inspect" => "probe",
        "stack" | "pop" => "notebook",
        "help" => "help",
        _ => "error",
    }
}

pub fn aggregate(records: &[TurnMetrics]) -> StatsSummary {
    let mut summary = StatsSummary::default();
    let mut first_delta_sum = 0u64;
    let mut first_delta_count = 0usize;
    let mut generation_ms = 0u64;
    for record in records {
        summary.turns += 1;
        match record.status.as_str() {
            "completed" => summary.completed += 1,
            "cancelled" => summary.cancelled += 1,
            "error" => summary.errors += 1,
            _ => summary.other_statuses += 1,
        }
        summary.duration_ms += record.duration_ms;
        summary.stale_conflicts += u64::from(record.stale_conflicts);
        summary.posthoc_conflicts += u64::from(record.posthoc_conflicts);
        summary.provider_retries += u64::from(record.provider_retries);
        summary.provider_errors += u64::from(record.provider_errors);
        summary.context_reloads += u64::from(record.context_reloads);
        summary.context_rollbacks += u64::from(record.context_rollbacks);
        summary.effort_changes += u64::from(record.effort_changes);
        summary.input_tokens += record.usage.input_tokens;
        summary.output_tokens += record.usage.output_tokens;
        summary.cached_tokens += record.usage.cached_tokens;
        summary.cost_usd += record.cost_usd.unwrap_or(0.0);
        if record.cost_usd.is_some() {
            summary.priced_turns += 1;
        }
        summary.edited_files += record.edited_files;
        summary.lines_added += record.lines_added;
        summary.lines_removed += record.lines_removed;

        let selection = if record.auto_tools {
            format!("auto:{}", record.tools_enabled.join(","))
        } else {
            record.tools_enabled.join(",")
        };
        *summary.by_tool_selection.entry(selection).or_default() += 1;

        let request_ms: u64 = record
            .requests
            .iter()
            .map(|request| request.duration_ms)
            .sum();
        summary.model_requests += record.requests.len();
        summary.model_request_ms += request_ms;
        for request in &record.requests {
            generation_ms += request.generation_ms();
            if let Some(first) = request.first_delta_ms {
                first_delta_sum += first;
                first_delta_count += 1;
            }
        }

        let model = summary.by_model.entry(record.model.clone()).or_default();
        model.turns += 1;
        model.requests += record.requests.len();
        model.input_tokens += record.usage.input_tokens;
        model.output_tokens += record.usage.output_tokens;
        model.cached_tokens += record.usage.cached_tokens;
        model.cost_usd += record.cost_usd.unwrap_or(0.0);
        model.duration_ms += record.duration_ms;
        model.model_request_ms += request_ms;

        for call in &record.tool_calls {
            summary.tool_calls += 1;
            summary.tool_time_ms += call.duration_ms;
            let ok = call.status == 0 && !call.conflict;
            let tool = summary.by_tool.entry(call.tool.clone()).or_default();
            tool.calls += 1;
            if ok {
                tool.ok += 1;
            } else {
                tool.failed += 1;
            }
            if call.conflict {
                tool.conflicts += 1;
            }
            if call.posthoc_conflict {
                tool.posthoc_conflicts += 1;
            }
            tool.duration_ms += call.duration_ms;

            let action = summary
                .by_tool_action
                .entry(format!("{}:{}", call.tool, call.action))
                .or_default();
            action.calls += 1;
            if ok {
                action.ok += 1;
            } else {
                action.failed += 1;
            }
            if call.conflict {
                action.conflicts += 1;
            }
            if call.posthoc_conflict {
                action.posthoc_conflicts += 1;
            }
            action.duration_ms += call.duration_ms;

            let category = summary
                .by_action_category
                .entry(action_category(&call.action).to_string())
                .or_default();
            category.calls += 1;
            if ok {
                category.ok += 1;
            } else {
                category.failed += 1;
            }
            if call.conflict {
                category.conflicts += 1;
            }
            if call.posthoc_conflict {
                category.posthoc_conflicts += 1;
            }
            category.duration_ms += call.duration_ms;
        }
    }
    if summary.turns > 0 {
        summary.avg_turn_ms = summary.duration_ms as f64 / summary.turns as f64;
    }
    if summary.model_requests > 0 {
        summary.avg_request_ms = summary.model_request_ms as f64 / summary.model_requests as f64;
    }
    if first_delta_count > 0 {
        summary.avg_first_delta_ms = Some(first_delta_sum as f64 / first_delta_count as f64);
    }
    if summary.input_tokens > 0 {
        summary.cache_hit_rate = summary.cached_tokens as f64 / summary.input_tokens as f64;
    }
    if generation_ms > 0 {
        summary.output_tokens_per_sec =
            summary.output_tokens as f64 / (generation_ms as f64 / 1000.0);
    }
    summary
}

pub fn format_duration(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms}ms")
    } else if ms < 60_000 {
        format!("{:.1}s", ms as f64 / 1000.0)
    } else {
        format!("{}m{:.0}s", ms / 60_000, (ms % 60_000) as f64 / 1000.0)
    }
}

fn braille_cell(bits: u8) -> char {
    char::from_u32(0x2800 + u32::from(bits)).unwrap_or(' ')
}

const BRAILLE_LEFT_COLUMN: u8 = 0x47;
const BRAILLE_RIGHT_COLUMN: u8 = 0xB8;
const BRAILLE_BOTTOM_ROWS: [u8; 5] = [0x00, 0xC0, 0xE4, 0xF6, 0xFF];

/// Braille dot-matrix progress bar: two full-height dot columns per cell.
pub fn progress_bar(ratio: f64, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let ratio = ratio.clamp(0.0, 1.0);
    let mut dots = (ratio * (width * 2) as f64).round() as usize;
    let mut out = String::with_capacity(width);
    for _ in 0..width {
        let mut bits = 0u8;
        if dots > 0 {
            bits |= BRAILLE_LEFT_COLUMN;
            dots -= 1;
        }
        if dots > 0 {
            bits |= BRAILLE_RIGHT_COLUMN;
            dots -= 1;
        }
        out.push(braille_cell(bits));
    }
    out
}

/// Braille dot-matrix sparkline for a short numeric series (e.g. recent turn durations).
pub fn sparkline(values: &[u64], max_width: usize) -> String {
    if values.is_empty() || max_width == 0 {
        return String::new();
    }
    let data: Vec<u64> = if values.len() <= max_width {
        values.to_vec()
    } else {
        (0..max_width)
            .map(|index| {
                let start = index * values.len() / max_width;
                let end = ((index + 1) * values.len() / max_width).max(start + 1);
                values[start..end.min(values.len())]
                    .iter()
                    .copied()
                    .max()
                    .unwrap_or(0)
            })
            .collect()
    };
    let max = data.iter().copied().max().unwrap_or(0).max(1) as f64;
    let mut out = String::with_capacity(data.len());
    for value in data {
        let level = ((value as f64 / max) * 4.0).round() as usize;
        out.push(braille_cell(BRAILLE_BOTTOM_ROWS[level.min(4)]));
    }
    out
}

/// One horizontal bar row for category/tool distributions.
pub fn category_bar(label: &str, value: usize, max: usize, width: usize) -> String {
    let ratio = if max == 0 {
        0.0
    } else {
        value as f64 / max as f64
    };
    format!("{label:<10} {} {value}", progress_bar(ratio, width))
}

/// Non-TUI visual summary shared by the CLI stats command.
pub fn format_visual_summary(summary: &StatsSummary, turn_durations: &[u64]) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "turns {} · ok {} · cancel {} · errors {} · time {} (avg {})\n",
        summary.turns,
        summary.completed,
        summary.cancelled,
        summary.errors,
        format_duration(summary.duration_ms),
        format_duration(summary.avg_turn_ms.round() as u64)
    ));
    out.push_str(&format!(
        "requests {} · avg {}{} · retries {} · provider errors {}\n",
        summary.model_requests,
        format_duration(summary.avg_request_ms.round() as u64),
        summary
            .avg_first_delta_ms
            .map(|first| format!(" · first delta {}", format_duration(first.round() as u64)))
            .unwrap_or_default(),
        summary.provider_retries,
        summary.provider_errors
    ));
    out.push_str(&format!(
        "tokens in {} · out {} · cached {} ({:.1}%) · {:.1} tok/s · cost {}\n",
        summary.input_tokens,
        summary.output_tokens,
        summary.cached_tokens,
        summary.cache_hit_rate * 100.0,
        summary.output_tokens_per_sec,
        if summary.priced_turns > 0 {
            format!("${:.4}", summary.cost_usd)
        } else {
            "n/a".to_string()
        }
    ));
    out.push_str(&format!(
        "conflicts stale {} · posthoc {} · context reloads {} · rollbacks {} · effort changes {}\n",
        summary.stale_conflicts,
        summary.posthoc_conflicts,
        summary.context_reloads,
        summary.context_rollbacks,
        summary.effort_changes
    ));
    if summary.edited_files > 0 {
        out.push_str(&format!(
            "edited files {} · +{} -{}\n",
            summary.edited_files, summary.lines_added, summary.lines_removed
        ));
    }
    if !turn_durations.is_empty() {
        out.push_str(&format!("turn time  {}\n", sparkline(turn_durations, 24)));
    }
    if !summary.by_action_category.is_empty() {
        out.push_str("action categories:\n");
        let max = summary
            .by_action_category
            .values()
            .map(|stats| stats.calls)
            .max()
            .unwrap_or(0);
        for (category, stats) in &summary.by_action_category {
            out.push_str(&format!(
                "  {}\n",
                category_bar(category, stats.calls, max, 16)
            ));
        }
    }
    if !summary.by_tool.is_empty() {
        out.push_str("tools:\n");
        let max = summary
            .by_tool
            .values()
            .map(|stats| stats.calls)
            .max()
            .unwrap_or(0);
        for (tool, stats) in &summary.by_tool {
            out.push_str(&format!(
                "  {:<10} {} · ok {} · fail {} · conflict {}\n",
                tool,
                category_bar("", stats.calls, max, 16).trim_start(),
                stats.ok,
                stats.failed,
                stats.conflicts
            ));
        }
    }
    if !summary.by_model.is_empty() {
        out.push_str("models:\n");
        for (model, stats) in &summary.by_model {
            out.push_str(&format!(
                "  {model} · {} turns · {} req · in {} out {} · {}\n",
                stats.turns,
                stats.requests,
                stats.input_tokens,
                stats.output_tokens,
                format_duration(stats.duration_ms)
            ));
        }
    }
    out
}

pub fn format_summary(summary: &StatsSummary) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "turns: {} · completed {} · cancelled {} · errors {}",
        summary.turns, summary.completed, summary.cancelled, summary.errors
    ));
    if summary.other_statuses > 0 {
        out.push_str(&format!(" · incomplete {}", summary.other_statuses));
    }
    out.push('\n');
    out.push_str(&format!(
        "time: total {} · avg {} · model {} · tools {}\n",
        format_duration(summary.duration_ms),
        format_duration(summary.avg_turn_ms.round() as u64),
        format_duration(summary.model_request_ms),
        format_duration(summary.tool_time_ms)
    ));
    out.push_str(&format!(
        "requests: {} · avg {}",
        summary.model_requests,
        format_duration(summary.avg_request_ms.round() as u64)
    ));
    if let Some(first) = summary.avg_first_delta_ms {
        out.push_str(&format!(
            " · avg first delta {}",
            format_duration(first.round() as u64)
        ));
    }
    out.push_str(&format!(
        " · retries {} · errors {}\n",
        summary.provider_retries, summary.provider_errors
    ));
    out.push_str(&format!(
        "tokens: in {} · out {} · cached {} ({:.1}%) · {:.1} tok/s · cost {}\n",
        summary.input_tokens,
        summary.output_tokens,
        summary.cached_tokens,
        summary.cache_hit_rate * 100.0,
        summary.output_tokens_per_sec,
        if summary.priced_turns > 0 {
            format!("${:.4}", summary.cost_usd)
        } else {
            "n/a".to_string()
        }
    ));
    out.push_str(&format!(
        "conflicts: stale {} · posthoc {} · context reloads {} · rollbacks {} · effort changes {}\n",
        summary.stale_conflicts,
        summary.posthoc_conflicts,
        summary.context_reloads,
        summary.context_rollbacks,
        summary.effort_changes
    ));
    if summary.edited_files > 0 {
        out.push_str(&format!(
            "edited files: {} · +{} -{}\n",
            summary.edited_files, summary.lines_added, summary.lines_removed
        ));
    }
    if !summary.by_tool_selection.is_empty() {
        out.push_str("tool selection:\n");
        for (selection, turns) in &summary.by_tool_selection {
            out.push_str(&format!("  {selection}: {turns} turn(s)\n"));
        }
    }
    if !summary.by_model.is_empty() {
        out.push_str("models:\n");
        for (model, stats) in &summary.by_model {
            out.push_str(&format!(
                "  {model}: {} turns · {} requests · in {} out {} cached {} · {}\n",
                stats.turns,
                stats.requests,
                stats.input_tokens,
                stats.output_tokens,
                stats.cached_tokens,
                format_duration(stats.duration_ms)
            ));
        }
    }
    if !summary.by_action_category.is_empty() {
        let categories = summary
            .by_action_category
            .iter()
            .map(|(category, stats)| format!("{category} {}", stats.calls))
            .collect::<Vec<_>>()
            .join(" · ");
        out.push_str(&format!("action categories: {categories}\n"));
    }
    if !summary.by_tool.is_empty() {
        out.push_str("tools:\n");
        for (tool, stats) in &summary.by_tool {
            out.push_str(&format!(
                "  {tool}: {} calls · {} ok · {} failed · {} conflict · avg {} · total {}\n",
                stats.calls,
                stats.ok,
                stats.failed,
                stats.conflicts,
                format_duration(if stats.calls > 0 {
                    stats.duration_ms / stats.calls as u64
                } else {
                    0
                }),
                format_duration(stats.duration_ms)
            ));
        }
    }
    if !summary.by_tool_action.is_empty() {
        out.push_str("actions:\n");
        for (key, stats) in &summary.by_tool_action {
            out.push_str(&format!(
                "  {key}: {} calls · {} ok · {} failed · {} conflict · posthoc {} · avg {}\n",
                stats.calls,
                stats.ok,
                stats.failed,
                stats.conflicts,
                stats.posthoc_conflicts,
                format_duration(if stats.calls > 0 {
                    stats.duration_ms / stats.calls as u64
                } else {
                    0
                })
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_session() -> (tempfile::TempDir, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("session-1");
        fs::create_dir_all(&dir).unwrap();
        (temp, dir)
    }

    #[test]
    fn append_read_and_tolerate_bad_lines() {
        let (_temp, dir) = temp_session();
        let mut first = TurnMetrics {
            version: 1,
            model: "fake-model".into(),
            status: "completed".into(),
            duration_ms: 100,
            usage: Usage {
                input_tokens: 10,
                output_tokens: 5,
                cached_tokens: 2,
            },
            ..Default::default()
        };
        first.requests.push(RequestMetric {
            step: 1,
            attempt: 1,
            duration_ms: 60,
            first_delta_ms: Some(20),
            input_tokens: 10,
            output_tokens: 5,
            cached_tokens: 2,
            tool_calls: 1,
            text_chars: 4,
            reasoning_chars: 0,
        });
        append_turn_metrics(&dir, &mut first).unwrap();
        assert_eq!(first.turn, 1);
        assert_eq!(first.session_id, "session-1");

        let path = metrics_path(&dir);
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        writeln!(file, "{{bad json").unwrap();

        let mut second = TurnMetrics {
            version: 1,
            model: "fake-model".into(),
            status: "error".into(),
            ..Default::default()
        };
        append_turn_metrics(&dir, &mut second).unwrap();
        assert_eq!(second.turn, 2);

        let records = read_session_metrics(&dir);
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].requests.len(), 1);
        assert_eq!(records[1].status, "error");
    }

    #[test]
    fn aggregate_groups_models_tools_actions_and_selection() {
        let records = vec![
            TurnMetrics {
                status: "completed".into(),
                duration_ms: 300,
                model: "m1".into(),
                tools_enabled: vec!["bash".into()],
                auto_tools: false,
                usage: Usage {
                    input_tokens: 100,
                    output_tokens: 20,
                    cached_tokens: 10,
                },
                requests: vec![RequestMetric {
                    duration_ms: 120,
                    first_delta_ms: Some(30),
                    ..Default::default()
                }],
                tool_calls: vec![ToolCallMetric {
                    tool: "bash".into(),
                    action: "eval".into(),
                    status: 0,
                    duration_ms: 40,
                    ..Default::default()
                }],
                ..Default::default()
            },
            TurnMetrics {
                status: "error".into(),
                duration_ms: 500,
                model: "m1".into(),
                tools_enabled: vec!["bash".into(), "javascript".into(), "sql".into()],
                auto_tools: true,
                stale_conflicts: 1,
                posthoc_conflicts: 1,
                provider_retries: 2,
                provider_errors: 1,
                context_reloads: 1,
                context_rollbacks: 1,
                effort_changes: 1,
                requests: vec![
                    RequestMetric {
                        duration_ms: 200,
                        first_delta_ms: Some(50),
                        ..Default::default()
                    },
                    RequestMetric {
                        duration_ms: 100,
                        first_delta_ms: None,
                        ..Default::default()
                    },
                ],
                tool_calls: vec![
                    ToolCallMetric {
                        tool: "bash".into(),
                        action: "inspect".into(),
                        status: 0,
                        duration_ms: 10,
                        ..Default::default()
                    },
                    ToolCallMetric {
                        tool: "javascript".into(),
                        action: "eval".into(),
                        status: 1,
                        duration_ms: 20,
                        conflict: true,
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
        ];
        let summary = aggregate(&records);
        assert_eq!(summary.turns, 2);
        assert_eq!(summary.completed, 1);
        assert_eq!(summary.errors, 1);
        assert_eq!(summary.duration_ms, 800);
        assert_eq!(summary.avg_turn_ms, 400.0);
        assert_eq!(summary.model_requests, 3);
        assert_eq!(summary.model_request_ms, 420);
        assert_eq!(summary.avg_request_ms, 140.0);
        assert_eq!(summary.avg_first_delta_ms, Some(40.0));
        assert_eq!(summary.tool_calls, 3);
        assert_eq!(summary.tool_time_ms, 70);
        assert_eq!(summary.stale_conflicts, 1);
        assert_eq!(summary.posthoc_conflicts, 1);
        assert_eq!(summary.provider_retries, 2);
        assert_eq!(summary.provider_errors, 1);
        assert_eq!(summary.context_reloads, 1);
        assert_eq!(summary.context_rollbacks, 1);
        assert_eq!(summary.effort_changes, 1);
        assert_eq!(summary.input_tokens, 100);
        assert!((summary.cache_hit_rate - 0.10).abs() < 1e-9);
        assert!(summary.output_tokens_per_sec > 0.0);
        assert_eq!(summary.by_model["m1"].turns, 2);
        assert_eq!(summary.by_model["m1"].requests, 3);
        assert_eq!(summary.by_tool["bash"].calls, 2);
        assert_eq!(summary.by_tool["bash"].ok, 2);
        assert_eq!(summary.by_tool["javascript"].calls, 1);
        assert_eq!(summary.by_tool["javascript"].failed, 1);
        assert_eq!(summary.by_tool["javascript"].conflicts, 1);
        assert_eq!(summary.by_tool_action["bash:eval"].calls, 1);
        assert_eq!(summary.by_tool_action["bash:inspect"].calls, 1);
        assert_eq!(summary.by_tool_action["javascript:eval"].failed, 1);
        assert_eq!(summary.by_action_category["work"].calls, 2);
        assert_eq!(summary.by_action_category["work"].failed, 1);
        assert_eq!(summary.by_action_category["probe"].calls, 1);
        assert_eq!(action_category("pop"), "notebook");
        assert_eq!(action_category("weird"), "error");
        assert_eq!(summary.by_tool_selection["bash"], 1);
        assert_eq!(summary.by_tool_selection["auto:bash,javascript,sql"], 1);
        let text = format_summary(&summary);
        assert!(text.contains("turns: 2"));
        assert!(text.contains("bash: 2 calls"));
        assert!(text.contains("action categories:"));
        assert!(text.contains("work 2"));
        assert!(text.contains("probe 1"));
        assert!(text.contains("auto:bash,javascript,sql"));
    }

    #[test]
    fn visual_helpers_render_braille_and_summary() {
        assert_eq!(progress_bar(0.5, 4), "⣿⣿⠀⠀");
        assert_eq!(progress_bar(2.0, 3), "⣿⣿⣿");
        assert_eq!(progress_bar(0.0, 2), "⠀⠀");
        assert_eq!(progress_bar(0.125, 4), "\u{2847}\u{2800}\u{2800}\u{2800}");
        let spark = sparkline(&[0, 1, 2, 10, 5], 10);
        assert_eq!(spark, "⠀⠀⣀⣿⣤");
        assert!(
            spark
                .chars()
                .all(|ch| ('\u{2800}'..='\u{28ff}').contains(&ch))
        );
        let summary = StatsSummary {
            turns: 1,
            completed: 1,
            input_tokens: 10,
            by_action_category: BTreeMap::from([(
                "work".to_string(),
                ActionStats {
                    calls: 2,
                    ..Default::default()
                },
            )]),
            ..Default::default()
        };
        let text = format_visual_summary(&summary, &[100, 200]);
        assert!(text.contains("turns 1"));
        assert!(text.contains("action categories:"));
        assert!(text.contains("⣿"));
    }

    #[test]
    fn aggregate_records_edited_files_and_lines() {
        let records = vec![TurnMetrics {
            status: "completed".into(),
            edited_files: 2,
            lines_added: 5,
            lines_removed: 1,
            tool_calls: vec![ToolCallMetric {
                tool: "bash".into(),
                action: "eval".into(),
                status: 0,
                files_edited: 2,
                lines_added: 5,
                lines_removed: 1,
                ..Default::default()
            }],
            ..Default::default()
        }];
        let summary = aggregate(&records);
        assert_eq!(summary.edited_files, 2);
        assert_eq!((summary.lines_added, summary.lines_removed), (5, 1));
        assert!(format_summary(&summary).contains("edited files: 2 · +5 -1"));
        assert!(format_visual_summary(&summary, &[]).contains("edited files 2 · +5 -1"));
    }

    #[test]
    fn decode_speed_excludes_time_to_first_token() {
        let request = RequestMetric {
            duration_ms: 1_000,
            first_delta_ms: Some(400),
            output_tokens: 60,
            ..Default::default()
        };
        assert_eq!(request.generation_ms(), 600);
        assert!((request.output_tokens_per_sec() - 100.0).abs() < 1e-9);

        let non_streaming = RequestMetric {
            duration_ms: 500,
            first_delta_ms: None,
            output_tokens: 25,
            ..Default::default()
        };
        assert_eq!(non_streaming.generation_ms(), 500);
        assert!((non_streaming.output_tokens_per_sec() - 50.0).abs() < 1e-9);

        let single_chunk = RequestMetric {
            duration_ms: 200,
            first_delta_ms: Some(200),
            output_tokens: 10,
            ..Default::default()
        };
        assert_eq!(single_chunk.generation_ms(), 200);
        assert!((single_chunk.output_tokens_per_sec() - 50.0).abs() < 1e-9);

        let records = vec![TurnMetrics {
            status: "completed".into(),
            usage: Usage {
                output_tokens: 90,
                ..Default::default()
            },
            requests: vec![
                RequestMetric {
                    duration_ms: 1_000,
                    first_delta_ms: Some(400),
                    output_tokens: 60,
                    ..Default::default()
                },
                RequestMetric {
                    duration_ms: 700,
                    first_delta_ms: Some(500),
                    output_tokens: 30,
                    ..Default::default()
                },
            ],
            ..Default::default()
        }];
        let summary = aggregate(&records);
        assert_eq!(summary.model_request_ms, 1_700);
        // 90 tokens over 600ms + 200ms of streaming, not 1.7s of wall time.
        assert!(
            (summary.output_tokens_per_sec - 112.5).abs() < 1e-9,
            "speed={}",
            summary.output_tokens_per_sec
        );
    }

    #[test]
    fn recorder_finishes_on_drop_with_usage_and_tool_metrics() {
        let (_temp, dir) = temp_session();
        {
            let mut recorder =
                TurnRecorder::new(&dir, "fake-model", &["bash".into()], false, Some("high"));
            recorder.record_request(
                1,
                1,
                Duration::from_millis(25),
                Some(Duration::from_millis(5)),
                Usage {
                    input_tokens: 7,
                    output_tokens: 3,
                    cached_tokens: 0,
                },
                1,
                4,
                0,
            );
            recorder.set_context(None, 12, Some(1000));
            let mut metric = make_tool_metric(
                "bash",
                "eval",
                0,
                9,
                "  do  a thing ",
                "echo hi\n",
                Some(5),
                1,
            );
            metric.output_chars = 3;
            recorder.record_tool(metric);
            // dropped without finish -> recorded as incomplete, never lost
        }
        let records = read_session_metrics(&dir);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].status, "incomplete");
        assert_eq!(records[0].usage.input_tokens, 7);
        assert_eq!(records[0].tool_calls.len(), 1);
        assert_eq!(records[0].tool_calls[0].description, "do a thing");
        assert_eq!(records[0].tool_calls[0].code_lines, 1);
        assert_eq!(records[0].requests[0].first_delta_ms, Some(5));
    }
}

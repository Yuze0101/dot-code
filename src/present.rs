//! Pure presentation helpers shared by frontends (no I/O, no terminal deps).
//!
//! Formatting lives here instead of `core` so engine modules only contain
//! telemetry data and aggregation logic.
use crate::core::metrics::StatsSummary;
use crate::peering::Message;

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

/// Compact token count used by meters and stats cards.
pub fn format_tokens(tokens: u64) -> String {
    if tokens < 1000 {
        return tokens.to_string();
    }
    if tokens < 1_000_000 {
        let value = tokens as f64 / 1000.0;
        if (value.fract() * 10.0).round() == 0.0 {
            format!("{value:.0}k")
        } else {
            format!("{value:.1}k")
        }
    } else {
        let value = tokens as f64 / 1_000_000.0;
        if (value.fract() * 10.0).round() == 0.0 {
            format!("{value:.0}M")
        } else {
            format!("{value:.1}M")
        }
    }
}

/// Compact large counts (k/M) for stats summaries.
pub fn compact_count(value: u64) -> String {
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

/// Collapse whitespace and truncate to `max_chars`, appending an ellipsis.
pub fn truncate_inline(text: &str, max_chars: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max_chars {
        line
    } else {
        let mut out: String = line.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

/// Display label for a peer message sender.
pub fn peer_message_label(message: &Message) -> String {
    if message.from_name.trim().is_empty() {
        message.from.chars().take(8).collect()
    } else {
        message.from_name.trim().to_string()
    }
}

/// Conflict tool output carries model-directed guidance ("Re-read before
/// editing."). Keep only the diff tail (if any) for display; the full
/// message stays in transcript.json for the model.
pub fn conflict_ui_output(output: &str) -> String {
    if !output.starts_with("[conflict]") {
        return output.to_string();
    }
    output
        .lines()
        .skip(1)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

/// Compact conflict text for diagnostics such as peer alerts, without the
/// model-directed retry guidance.
pub fn conflict_ui_alert(message: &str) -> String {
    let first = message.lines().next().unwrap_or("");
    let mut paths: Vec<&str> = Vec::new();
    if let Some(rest) = first.strip_prefix("[conflict] ") {
        if let Some(rest) = rest.strip_prefix("Changed on disk since you last saw them: ")
            && let Some((list, _)) = rest.split_once(". Re-read before editing.")
        {
            paths.extend(list.split(", "));
        }
        if let Some(rest) = rest.split("A peer changed ").nth(1)
            && let Some((list, _)) = rest.split_once(". Re-read before editing.")
        {
            paths.extend(list.split(", "));
        }
    }
    if !paths.is_empty() {
        return format!("edit conflict: {}", paths.join(", "));
    }
    first
        .replace("[conflict]", "")
        .replace("[peer conflict]", "")
        .replace("Re-read before editing.", "")
        .replace("Re-read the current file.", "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::metrics::ActionStats;
    use std::collections::BTreeMap;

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
    fn summary_text_formats_edited_files_and_tokens() {
        let summary = StatsSummary {
            turns: 2,
            completed: 1,
            errors: 1,
            edited_files: 2,
            lines_added: 5,
            lines_removed: 1,
            ..Default::default()
        };
        assert!(format_summary(&summary).contains("edited files: 2 · +5 -1"));
        assert!(format_visual_summary(&summary, &[]).contains("edited files 2 · +5 -1"));
        assert_eq!(format_tokens(1_500), "1.5k");
        assert_eq!(compact_count(1_250_000), "1.2M");
    }
}

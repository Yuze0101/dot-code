use crate::config::Config;
use crate::host::Host;
use crate::session_store::{find_session, list_sessions, read_events, SessionMeta, StoredEvent};
use dot_code_core::event::Event;
use dot_code_core::pricing::price_for;
use serde::Serialize;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSummary {
    pub available: bool,
    pub reason: Option<String>,
    pub session_id: Option<String>,
    pub model: Option<String>,
    pub user_turns: u32,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_tokens: u64,
    pub cache_hit_percent: Option<f64>,
    pub cost_usd: Option<f64>,
    pub context_tokens: u64,
    pub context_window: Option<u64>,
    pub last_elapsed_ms: u64,
    pub max_cost_usd: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageLimitStatus {
    pub available: bool,
    pub reason: Option<String>,
    pub state: String,
    pub source: Option<String>,
    pub model_label: Option<String>,
    pub cost_usd: Option<f64>,
    pub limit_usd: Option<f64>,
    pub remaining_usd: Option<f64>,
    pub remaining_label: Option<String>,
    pub remaining_percent: Option<f64>,
    pub reset_at: Option<String>,
    pub remaining_seconds: Option<u64>,
    pub auto_resume_supported: bool,
    pub auto_resume_reason: Option<String>,
    pub can_switch_model: bool,
    pub switch_model_reason: Option<String>,
    pub extra_time_supported: bool,
    pub message: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnStats {
    pub available: bool,
    pub reason: Option<String>,
    pub state: String,
    pub elapsed_ms: Option<u64>,
    pub steps: Option<u32>,
    pub failed_steps: Option<u32>,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cache_hit_percent: Option<f64>,
    pub cost_usd: Option<f64>,
    pub tests_passed: Option<u32>,
    pub tests_failed: Option<u32>,
    pub tool_calls: Option<u32>,
    pub has_data: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecapStatus {
    pub available: bool,
    pub reason: Option<String>,
    pub eligible: bool,
    pub state: String,
    pub ago_label: String,
    pub summary: String,
    pub detail: Option<String>,
    pub notification_wake: bool,
    pub regenerating: bool,
    pub user_turns: u32,
    pub required_turns: u32,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageHistoryItem {
    pub id: String,
    pub title: String,
    pub updated_at: String,
    pub connection: String,
    pub provider: String,
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_tokens: u64,
    pub cost_usd: Option<f64>,
    pub cost_known: bool,
    pub user_turns: u32,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageHistoryTotals {
    pub sessions: usize,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_tokens: u64,
    pub cost_usd: Option<f64>,
    pub cost_known: bool,
    pub user_turns: u32,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageHistory {
    pub items: Vec<UsageHistoryItem>,
    pub totals: UsageHistoryTotals,
}

impl Host {
    pub fn usage_history(&self) -> UsageHistory {
        let sessions = list_sessions(&self.home).unwrap_or_default();
        let mut items = Vec::with_capacity(sessions.len());
        let mut totals = UsageHistoryTotals::default();
        let mut known_cost = 0.0_f64;
        let mut any_cost = false;
        for meta in sessions {
            let cost_known = meta.cost_usd.is_some() || price_for(&meta.model).is_some();
            if let Some(cost) = meta.cost_usd {
                known_cost += cost;
                any_cost = true;
            }
            totals.input_tokens += meta.usage.input_tokens;
            totals.output_tokens += meta.usage.output_tokens;
            totals.cached_tokens += meta.usage.cached_tokens;
            totals.user_turns += meta.user_turns;
            totals.sessions += 1;
            items.push(UsageHistoryItem {
                id: meta.id,
                title: meta.title,
                updated_at: meta.updated_at,
                connection: meta.connection.unwrap_or_default(),
                provider: meta.provider.as_str().to_string(),
                model: meta.model,
                input_tokens: meta.usage.input_tokens,
                output_tokens: meta.usage.output_tokens,
                cached_tokens: meta.usage.cached_tokens,
                cost_usd: meta.cost_usd,
                cost_known,
                user_turns: meta.user_turns,
            });
        }
        totals.cost_usd = any_cost.then_some(known_cost);
        totals.cost_known = !items.is_empty() && items.iter().all(|item| item.cost_known);
        UsageHistory { items, totals }
    }

    pub fn usage_summary(&self, id: Option<&str>) -> UsageSummary {
        let max_cost_usd = Config::load(&self.home)
            .ok()
            .and_then(|config| config.max_cost_usd);
        let Some(id) = id else {
            return UsageSummary {
                reason: Some("No active session.".to_string()),
                max_cost_usd,
                ..UsageSummary::default()
            };
        };
        let (meta, dir) = match find_session(&self.home, id) {
            Ok(found) => found,
            Err(error) => {
                return UsageSummary {
                    reason: Some(error.to_string()),
                    max_cost_usd,
                    ..UsageSummary::default()
                };
            }
        };
        let events = read_events(&dir).unwrap_or_default();
        let (context_tokens, context_window) = context_from_events(&meta, &events);
        UsageSummary {
            available: true,
            reason: None,
            session_id: Some(meta.id.clone()),
            model: (!meta.model.is_empty()).then(|| meta.model.clone()),
            user_turns: meta.user_turns,
            input_tokens: meta.usage.input_tokens,
            output_tokens: meta.usage.output_tokens,
            cached_tokens: meta.usage.cached_tokens,
            cache_hit_percent: cache_hit_percent(meta.usage.input_tokens, meta.usage.cached_tokens),
            cost_usd: meta.cost_usd,
            context_tokens,
            context_window,
            last_elapsed_ms: meta.last_elapsed_ms,
            max_cost_usd,
        }
    }

    pub fn usage_limit(&self, id: Option<&str>) -> UsageLimitStatus {
        let summary = self.usage_summary(id);
        let config = Config::load(&self.home).ok();
        let limit_usd = config.as_ref().and_then(|config| config.max_cost_usd);
        let model_label = summary.model.clone();
        if let Some(limit_usd) = limit_usd {
            let used = summary.cost_usd.unwrap_or(0.0);
            let remaining = (limit_usd - used).max(0.0);
            let remaining_percent = if limit_usd > 0.0 {
                Some((remaining / limit_usd * 100.0).clamp(0.0, 100.0))
            } else {
                None
            };
            let state = if remaining <= 0.0 {
                "exhausted"
            } else if remaining_percent.unwrap_or(100.0) < 20.0 {
                "near"
            } else {
                "available"
            };
            return UsageLimitStatus {
                available: true,
                reason: None,
                state: state.to_string(),
                source: Some("local_cost_cap".to_string()),
                model_label,
                cost_usd: summary.cost_usd,
                limit_usd: Some(limit_usd),
                remaining_usd: Some(remaining),
                remaining_label: Some(format!("${remaining:.2}")),
                remaining_percent,
                reset_at: None,
                remaining_seconds: None,
                auto_resume_supported: false,
                auto_resume_reason: Some(
                    "The local cost cap does not reset automatically.".to_string(),
                ),
                can_switch_model: true,
                switch_model_reason: None,
                extra_time_supported: false,
                message: Some(format!("Local cost cap ${limit_usd:.2}; spent ${used:.2}.")),
            };
        }
        UsageLimitStatus {
            available: false,
            reason: Some(
                "Provider quota and reset times are unavailable; no local cost cap is configured."
                    .to_string(),
            ),
            state: "unsupported".to_string(),
            source: None,
            model_label,
            cost_usd: summary.cost_usd,
            limit_usd: None,
            remaining_usd: None,
            remaining_label: None,
            remaining_percent: None,
            reset_at: None,
            remaining_seconds: None,
            auto_resume_supported: false,
            auto_resume_reason: Some(
                "Automatic resume requires a provider reset time, which this host does not expose."
                    .to_string(),
            ),
            can_switch_model: true,
            switch_model_reason: None,
            extra_time_supported: false,
            message: Some(
                "Provider quota and reset times are unavailable on this host.".to_string(),
            ),
        }
    }

    pub fn turn_stats(&self, id: Option<&str>) -> TurnStats {
        let Some(id) = id else {
            return TurnStats {
                reason: Some("No active session.".to_string()),
                ..TurnStats::default()
            };
        };
        let (meta, dir) = match find_session(&self.home, id) {
            Ok(found) => found,
            Err(error) => {
                return TurnStats {
                    reason: Some(error.to_string()),
                    ..TurnStats::default()
                };
            }
        };
        let events = read_events(&dir).unwrap_or_default();
        let Some(start) = events
            .iter()
            .rposition(|stored| matches!(stored.event, Event::TurnStarted { .. }))
        else {
            return TurnStats {
                reason: Some("No turn has been recorded in this session.".to_string()),
                ..TurnStats::default()
            };
        };
        let turn_events = &events[start..];
        let tool_calls = turn_events
            .iter()
            .filter(|stored| matches!(stored.event, Event::ToolStarted { .. }))
            .count() as u32;
        let failed_steps = turn_events
            .iter()
            .filter(|stored| match &stored.event {
                Event::ToolFinished {
                    exit_code, status, ..
                } => {
                    matches!(status.as_str(), "error" | "timeout" | "rejected" | "denied")
                        || exit_code.is_some_and(|code| code != 0)
                }
                _ => false,
            })
            .count() as u32;
        let finished = turn_events
            .iter()
            .rev()
            .find_map(|stored| match &stored.event {
                Event::TurnFinished {
                    status,
                    turns,
                    usage,
                    cost_usd,
                    elapsed_ms,
                    ..
                } => Some((status, *turns, *usage, *cost_usd, *elapsed_ms)),
                _ => None,
            });
        if let Some((status, steps, usage, cost_usd, elapsed_ms)) = finished {
            let state = match status.as_str() {
                "cancelled" => "cancelled",
                "error" | "failed" | "context_full" | "stopped_max_cost" => "failed",
                _ => "done",
            };
            return TurnStats {
                available: true,
                reason: None,
                state: state.to_string(),
                elapsed_ms: Some(elapsed_ms),
                steps: Some(steps),
                failed_steps: Some(failed_steps),
                input_tokens: Some(usage.input_tokens),
                output_tokens: Some(usage.output_tokens),
                cache_hit_percent: cache_hit_percent(usage.input_tokens, usage.cached_tokens),
                cost_usd,
                tests_passed: None,
                tests_failed: None,
                tool_calls: Some(tool_calls),
                has_data: true,
            };
        }
        let running = meta.status == "running";
        let mut last_usage = None;
        for stored in turn_events {
            if let Event::UsageUpdated { usage, .. } = &stored.event {
                last_usage = Some(*usage);
            }
        }
        TurnStats {
            available: true,
            reason: (!running).then(|| "The last turn did not finish.".to_string()),
            state: if running { "running" } else { "failed" }.to_string(),
            elapsed_ms: None,
            steps: None,
            failed_steps: Some(failed_steps),
            input_tokens: last_usage.map(|usage| usage.input_tokens),
            output_tokens: last_usage.map(|usage| usage.output_tokens),
            cache_hit_percent: last_usage
                .and_then(|usage| cache_hit_percent(usage.input_tokens, usage.cached_tokens)),
            cost_usd: None,
            tests_passed: None,
            tests_failed: None,
            tool_calls: Some(tool_calls),
            has_data: true,
        }
    }

    pub fn recap_status(&self, id: Option<&str>) -> RecapStatus {
        let Some(id) = id else {
            return RecapStatus {
                reason: Some("No active session.".to_string()),
                state: "unavailable".to_string(),
                required_turns: 3,
                ..RecapStatus::default()
            };
        };
        let user_turns = find_session(&self.home, id)
            .map(|(meta, _)| meta.user_turns)
            .unwrap_or(0);
        RecapStatus {
            available: false,
            reason: Some("Session recaps are not generated by this host.".to_string()),
            eligible: user_turns >= 3,
            state: "unavailable".to_string(),
            ago_label: String::new(),
            summary: String::new(),
            detail: None,
            notification_wake: false,
            regenerating: false,
            user_turns,
            required_turns: 3,
        }
    }
}

fn context_from_events(meta: &SessionMeta, events: &[StoredEvent]) -> (u64, Option<u64>) {
    let mut context_tokens = meta.usage.input_tokens + meta.usage.output_tokens;
    let mut context_window = meta.context_window;
    for stored in events {
        if let Event::UsageUpdated {
            context_tokens: tokens,
            context_window: window,
            ..
        } = &stored.event
        {
            context_tokens = *tokens;
            if window.is_some() {
                context_window = *window;
            }
        }
    }
    (context_tokens, context_window)
}

fn cache_hit_percent(input_tokens: u64, cached_tokens: u64) -> Option<f64> {
    (input_tokens > 0)
        .then(|| (cached_tokens as f64 / input_tokens as f64 * 100.0).clamp(0.0, 100.0))
}

#[cfg(test)]
mod tests {
    use crate::host::Host;
    use crate::session_store::{new_session_dir, save_session, EventLog, SessionMeta};
    use dot_code_core::event::{Event, Usage};

    #[test]
    fn turn_stats_and_usage_come_from_recorded_events() {
        let home = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let (id, dir) = new_session_dir(&host.home).unwrap();
        let mut meta = SessionMeta::new(id.clone(), "/work".to_string());
        meta.model = "gpt-test".to_string();
        meta.user_turns = 4;
        meta.cost_usd = Some(4.5);
        save_session(&dir, &meta).unwrap();
        let mut log = EventLog::open(&dir).unwrap();
        log.append(Event::TurnStarted {
            session_id: id.clone(),
            turn: 1,
        });
        log.append(Event::ToolStarted {
            session_id: id.clone(),
            call_id: "c1".to_string(),
            command: "false".to_string(),
            description: "Fail".to_string(),
        });
        log.append(Event::ToolFinished {
            session_id: id.clone(),
            call_id: "c1".to_string(),
            description: "Fail".to_string(),
            exit_code: Some(1),
            status: "error".to_string(),
            duration_ms: 5,
            output_path: String::new(),
            output_preview: String::new(),
        });
        log.append(Event::TurnFinished {
            session_id: id.clone(),
            status: "completed".to_string(),
            reply: "done".to_string(),
            turns: 2,
            usage: Usage {
                input_tokens: 100,
                output_tokens: 20,
                cached_tokens: 25,
            },
            cost_usd: Some(1.5),
            elapsed_ms: 1200,
        });
        let stats = host.turn_stats(Some(&id));
        assert!(stats.available);
        assert_eq!(stats.state, "done");
        assert_eq!(stats.steps, Some(2));
        assert_eq!(stats.failed_steps, Some(1));
        assert_eq!(stats.tool_calls, Some(1));
        assert_eq!(stats.cache_hit_percent, Some(25.0));
        let usage = host.usage_summary(Some(&id));
        assert!(usage.available);
        assert_eq!(usage.user_turns, 4);
        assert_eq!(usage.cost_usd, Some(4.5));
        let limit = host.usage_limit(Some(&id));
        assert!(!limit.available);
        assert_eq!(limit.state, "unsupported");
        let recap = host.recap_status(Some(&id));
        assert!(!recap.available);
        assert!(recap.eligible);
    }
}

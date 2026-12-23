use crate::auth::AuthStore;
use crate::catalog::preset;
use crate::config::{preset_connection, Config, Connection};
use crate::error::HostError;
use crate::host::Host;
use crate::session_store::{find_session, read_events, SessionMeta};
use dot_code_core::cancel::CancelToken;
use dot_code_core::context::{assistant_message, user_message};
use dot_code_core::event::Event;
use dot_code_core::provider::{build_provider, ProviderRequest, ToolSpec};
use serde_json::json;

const MAX_ITEMS: usize = 8;
const MAX_CHARS_PER_ITEM: usize = 2_000;
const MAX_TOTAL_CHARS: usize = 12_000;
const MAX_SUGGESTION_CHARS: usize = 160;
const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

impl Host {
    pub fn suggest_next(&self, session_id: &str, turn: u32) -> Result<String, HostError> {
        self.suggest_next_with_cancel(session_id, turn, &CancelToken::new())
    }

    pub fn suggest_next_with_cancel(
        &self,
        session_id: &str,
        turn: u32,
        cancel: &CancelToken,
    ) -> Result<String, HostError> {
        if turn == 0 {
            return Err(HostError::message("turn must be at least 1"));
        }
        let (meta, dir) = find_session(&self.home, session_id)?;
        let events = read_events(&dir)?;
        let texts = conversation_texts(&events, turn)?;
        let config = Config::load(&self.home)?;
        let mut connection = suggestion_connection(&config, &meta)?;
        connection.reasoning_effort = self.clamp_reasoning_effort(
            meta.connection.as_deref(),
            &connection.model,
            connection.reasoning_effort.as_deref(),
        );
        let mut auth = AuthStore::load(&self.home)?;
        let provider_config = self.provider_config(&connection, &mut auth)?;
        let provider = build_provider(&provider_config).map_err(|error| {
            HostError::message(format!("failed to configure provider: {}", error.message))
        })?;
        let mut items = Vec::with_capacity(texts.len() + 1);
        for (is_user, text) in texts {
            if is_user {
                items.push(user_message(&text));
            } else {
                items.push(assistant_message(&text));
            }
        }
        items.push(user_message(
            "Suggest the single most likely next message the user would send now. Reply with only that message on one line.",
        ));
        let tool = ToolSpec {
            name: "unused".to_string(),
            description: "No tools are used for this reply.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        };
        let instructions = "You predict the user's next message in this conversation. Reply with only the suggested message text on one line, without quotes, markdown, or commentary.";
        let timed_out = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let timer_cancel = cancel.clone();
        let timer_flag = std::sync::Arc::clone(&timed_out);
        let timer = std::thread::spawn(move || {
            std::thread::sleep(TIMEOUT);
            if !timer_flag.load(std::sync::atomic::Ordering::SeqCst) {
                timer_cancel.cancel();
            }
        });
        let request = ProviderRequest {
            instructions,
            items: &items,
            tool: &tool,
            trace: None,
            cancel,
        };
        let result = provider.complete(&request, &mut |_| {});
        timed_out.store(true, std::sync::atomic::Ordering::SeqCst);
        drop(timer);
        let output = result.map_err(|error| {
            let message = if cancel.is_cancelled() {
                "suggestion cancelled".to_string()
            } else {
                format!("failed to suggest a next message: {}", error.message)
            };
            HostError::message(message)
        })?;
        let suggestion = clean_suggestion(&output.text)?;
        Ok(suggestion)
    }
}

fn suggestion_connection(config: &Config, meta: &SessionMeta) -> Result<Connection, HostError> {
    let mut connection = if let Some(name) = meta.connection.as_deref() {
        if let Some(connection) = config.connections.get(name) {
            connection.clone()
        } else if let Some(profile) = preset(name) {
            preset_connection(
                profile,
                (!meta.model.is_empty()).then_some(meta.model.as_str()),
            )
        } else {
            Connection::new(
                meta.provider,
                if meta.api_base.is_empty() {
                    meta.provider.default_api_base().to_string()
                } else {
                    meta.api_base.clone()
                },
                meta.model.clone(),
            )
        }
    } else if let Some((_, connection)) = config.select_default() {
        connection
    } else {
        Connection::new(
            meta.provider,
            if meta.api_base.is_empty() {
                meta.provider.default_api_base().to_string()
            } else {
                meta.api_base.clone()
            },
            meta.model.clone(),
        )
    };
    if !meta.api_base.is_empty() {
        connection.api_base = meta.api_base.clone();
    }
    if !meta.model.is_empty() {
        connection.model = meta.model.clone();
    }
    connection.provider = meta.provider;
    connection.api_key_env = meta.api_key_env.clone();
    connection.reasoning_effort = meta.reasoning_effort.clone();
    if connection.api_base.trim().is_empty() {
        connection.api_base = connection.provider.default_api_base().to_string();
    }
    if connection.model.trim().is_empty() {
        return Err(HostError::message("no model selected for this session"));
    }
    Ok(connection)
}

fn conversation_texts(
    events: &[crate::session_store::StoredEvent],
    turn: u32,
) -> Result<Vec<(bool, String)>, HostError> {
    let mut all: Vec<(bool, String)> = Vec::new();
    let mut seen_user_turns = 0_u32;
    let mut found_turn = false;
    for stored in events {
        let (effective_turn, is_user) = match &stored.event {
            Event::UserMessage {
                turn: Some(value), ..
            } => (Some(*value), true),
            Event::UserMessage { turn: None, .. } => {
                seen_user_turns += 1;
                (Some(seen_user_turns), true)
            }
            Event::TurnStarted { turn, .. } => (Some(*turn), false),
            Event::CheckpointCreated { checkpoint, .. } => (Some(checkpoint.turn), false),
            Event::RewindApplied { turn, .. } => (Some(*turn), false),
            _ => (None, false),
        };
        if let Some(value) = effective_turn {
            if value > turn {
                break;
            }
            if value == turn {
                found_turn = true;
            }
            if is_user && value > seen_user_turns {
                seen_user_turns = value;
            }
        }
        match &stored.event {
            Event::UserMessage { text, .. } => all.push((true, text.clone())),
            Event::AssistantMessage { text, .. } => all.push((false, text.clone())),
            _ => {}
        }
    }
    if !found_turn {
        return Err(HostError::message(format!(
            "turn {turn} not found in session"
        )));
    }
    let mut selected: Vec<(bool, String)> = Vec::new();
    let mut total = 0_usize;
    for (is_user, text) in all.iter().rev() {
        if selected.len() >= MAX_ITEMS || total >= MAX_TOTAL_CHARS {
            break;
        }
        let trimmed = text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let budget = MAX_CHARS_PER_ITEM.min(MAX_TOTAL_CHARS.saturating_sub(total));
        if budget == 0 {
            break;
        }
        let clipped: String = trimmed.chars().take(budget).collect();
        total += clipped.chars().count();
        selected.push((*is_user, clipped));
    }
    selected.reverse();
    if selected.is_empty() {
        return Err(HostError::message(format!(
            "turn {turn} has no conversation text to suggest from"
        )));
    }
    Ok(selected)
}

fn clean_suggestion(text: &str) -> Result<String, HostError> {
    let single = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let collapsed = single.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed
        .trim_matches(|character| character == '"' || character == '`')
        .trim();
    let suggestion: String = trimmed.chars().take(MAX_SUGGESTION_CHARS).collect();
    let suggestion = suggestion.trim().to_string();
    if suggestion.is_empty() {
        return Err(HostError::message("the model returned an empty suggestion"));
    }
    Ok(suggestion)
}

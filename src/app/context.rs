//! Transcript context read/edit use cases.
use crate::core::context::ContextFile;
use crate::core::session::TranscriptStore;
use crate::host::Session;
use serde_json::Value;
use std::path::Path;

pub fn read_items(session_dir: &Path) -> Result<Vec<Value>, String> {
    let path = session_dir.join("transcript.json");
    let bytes =
        std::fs::read(&path).map_err(|_| "transcript.json has not been written yet".to_string())?;
    Ok(ContextFile::parse(&bytes)?.items)
}

pub fn estimate_tokens(items: &[Value]) -> u64 {
    crate::core::context::estimate_tokens(items)
}

pub fn item_text(item: &Value) -> String {
    crate::core::context::item_text(item)
}

pub fn drop_item(session: &mut Session, index: usize) -> Result<(), String> {
    let mut transcript = session.store.load()?;
    if index >= transcript.items.len() {
        return Err(format!("No transcript item at index {}", index + 1));
    }
    let removed = transcript.items.remove(index);
    transcript.validate()?;
    session.store.save(&transcript)?;
    session.journal(serde_json::json!({
        "event": "context_item_removed",
        "index": index,
        "type": removed.get("type").and_then(|value| value.as_str()),
    }));
    Ok(())
}

pub fn restore(session: &mut Session) -> Result<(), String> {
    session.store.restore_last_good()?;
    Ok(())
}

pub fn clear(session: &mut Session) -> Result<(), String> {
    session.store.save(&ContextFile::empty())?;
    session.store.clear_pending()?;
    session.journal(serde_json::json!({ "event": "context_cleared" }));
    Ok(())
}

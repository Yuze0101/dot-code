//! Direct user-cell execution (`/run <tool> <code>`) outside any UI toolkit.
use crate::core::cancel::CancelToken;
use crate::core::code_mode::{CellAction, CellArgs};
use crate::runtime::{Handle, UserCellResult};

pub fn supports_tool(handle: &Handle, tool: &str) -> bool {
    handle.runtime.manifest(tool).is_some()
}

/// Execute a user-requested cell through the live runtime and journal it.
pub fn execute_user_cell(
    handle: &mut Handle,
    tool: &str,
    code: &str,
    call_id: &str,
    cancel: &CancelToken,
) -> UserCellResult {
    let args = CellArgs {
        action: CellAction::Eval,
        code: code.to_string(),
        description: "user cell".to_string(),
        editing: Vec::new(),
        timeout_s: None,
    };
    let outcome = handle.runtime.execute(tool, &args, cancel);
    handle.session.journal(serde_json::json!({
        "event": "user_cell",
        "tool": tool,
        "status": outcome.status,
        "duration_ms": outcome.duration_ms,
    }));
    let output = if outcome.output.chars().count() > 4000 {
        let mut preview: String = outcome.output.chars().take(4000).collect();
        preview.push_str("\n[truncated]");
        preview
    } else {
        outcome.output.clone()
    };
    UserCellResult {
        call_id: call_id.to_string(),
        tool: tool.to_string(),
        code: code.to_string(),
        status: outcome.status,
        output,
        output_path: outcome.output_path.display().to_string(),
        duration_ms: outcome.duration_ms,
        bindings: outcome.bindings,
        table: outcome.table,
    }
}

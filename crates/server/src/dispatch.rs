use crate::core::Core;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

fn arg<T: DeserializeOwned>(params: &Value, index: usize) -> Result<T, String> {
    let array = params
        .as_array()
        .ok_or_else(|| "params must be a JSON array".to_string())?;
    let value = array.get(index).cloned().unwrap_or(Value::Null);
    serde_json::from_value(value).map_err(|error| format!("invalid argument {index}: {error}"))
}

pub(crate) fn dispatch_core(
    core: &mut Core,
    method: &str,
    params: &Value,
) -> Result<Value, String> {
    match method {
        "refresh" => Ok(json!(core.refresh())),
        "set_query" => Ok(json!(core.set_query(arg::<String>(params, 0)?))),
        "cancel" => Ok(json!(match arg::<Option<String>>(params, 0)? {
            Some(id) if !id.trim().is_empty() => core.cancel_session(id),
            _ => core.cancel(),
        })),
        "cancel_session" => Ok(json!(core.cancel_session(arg::<String>(params, 0)?))),
        "rename_session" => Ok(json!(
            core.rename_session(arg::<String>(params, 0)?, arg::<String>(params, 1)?)
        )),
        "delete_session" => Ok(json!(core.delete_session(arg::<String>(params, 0)?))),
        "load_output" => Ok(json!(core.load_output(
            arg::<String>(params, 0)?,
            arg::<u64>(params, 1)?,
            arg::<u32>(params, 2)?
        ))),
        "open_output" => Ok(json!(core.open_output(arg::<String>(params, 0)?))),
        "load_patch" => Ok(json!(core.load_patch(
            arg::<String>(params, 0)?,
            arg::<u32>(params, 1)?,
            arg::<u64>(params, 2)?,
            arg::<u32>(params, 3)?
        ))),
        "open_patch" => Ok(json!(
            core.open_patch(arg::<String>(params, 0)?, arg::<u32>(params, 1)?)
        )),
        "load_context" => Ok(json!(core.load_context(
            arg::<String>(params, 0)?,
            arg::<u64>(params, 1)?,
            arg::<u32>(params, 2)?
        ))),
        "resolve_approval" => Ok(json!(core.resolve_approval(
            arg::<String>(params, 0)?,
            arg::<String>(params, 1)?,
            arg::<String>(params, 2)?,
            arg::<Option<String>>(params, 3)?
        ))),
        "resolve_question" => Ok(json!(
            core.resolve_question(arg::<String>(params, 0)?, arg::<String>(params, 1)?)
        )),
        "preview_revert" => Ok(json!(
            core.preview_revert(arg::<String>(params, 0)?, arg::<u32>(params, 1)?)
        )),
        "revert_step" => Ok(json!(
            core.revert_step(arg::<String>(params, 0)?, arg::<u32>(params, 1)?)
        )),
        "preview_rewind_to_checkpoint" => Ok(json!(
            core.preview_rewind_to_checkpoint(arg::<String>(params, 0)?, arg::<String>(params, 1)?)
        )),
        "rewind_to_checkpoint" => Ok(json!(core.rewind_to_checkpoint(
            arg::<String>(params, 0)?,
            arg::<String>(params, 1)?,
            arg::<bool>(params, 2)?
        ))),
        "rewind_to_turn" => Ok(json!(core.rewind_to_turn(
            arg::<String>(params, 0)?,
            arg::<u32>(params, 1)?,
            arg::<bool>(params, 2)?
        ))),
        "set_approval_policy" => Ok(json!(core.set_approval_policy(arg::<String>(params, 0)?))),
        "git_action" => Ok(json!(
            core.git_action(arg::<String>(params, 0)?, arg::<String>(params, 1)?)
        )),
        "git_files" => Ok(json!(core.git_files(arg::<String>(params, 0)?))),
        "git_diff" => Ok(json!(core.git_diff(
            arg::<String>(params, 0)?,
            arg::<String>(params, 1)?,
            arg::<bool>(params, 2)?
        ))),
        "stage_paths" => Ok(json!(
            core.stage_paths(arg::<String>(params, 0)?, arg::<Vec<String>>(params, 1)?)
        )),
        "discard_paths" => Ok(json!(core.discard_paths(
            arg::<String>(params, 0)?,
            arg::<Vec<String>>(params, 1)?,
            arg::<bool>(params, 2)?
        ))),
        "git_log" => Ok(json!(
            core.git_log(arg::<String>(params, 0)?, arg::<u32>(params, 1)?)
        )),
        "git_commit" => Ok(json!(core.git_commit(
            arg::<String>(params, 0)?,
            arg::<String>(params, 1)?,
            arg::<u64>(params, 2)?,
            arg::<u32>(params, 3)?
        ))),
        "git_branches" => Ok(json!(core.git_branches(arg::<String>(params, 0)?))),
        "git_branch_action" => Ok(json!(core.git_branch_action(
            arg::<String>(params, 0)?,
            arg::<String>(params, 1)?,
            arg::<String>(params, 2)?
        ))),
        "git_remotes" => Ok(json!(core.git_remotes(arg::<String>(params, 0)?))),
        "git_remote_action" => Ok(json!(core.git_remote_action(
            arg::<String>(params, 0)?,
            arg::<String>(params, 1)?,
            arg::<String>(params, 2)?,
            arg::<Option<String>>(params, 3)?
        ))),
        "commit" => Ok(json!(
            core.commit(arg::<String>(params, 0)?, arg::<String>(params, 1)?)
        )),
        "unstage" => Ok(json!(
            core.unstage(arg::<String>(params, 0)?, arg::<Vec<String>>(params, 1)?)
        )),
        "undo_commit" => Ok(json!(core.undo_commit(arg::<String>(params, 0)?))),
        "create_worktree" => Ok(json!(core.create_worktree(
            arg::<String>(params, 0)?,
            arg::<String>(params, 1)?,
            arg::<Option<String>>(params, 2)?
        ))),
        "merge_worktree" => Ok(json!(
            core.merge_worktree(arg::<String>(params, 0)?, arg::<String>(params, 1)?)
        )),
        "remove_worktree" => Ok(json!(
            core.remove_worktree(arg::<String>(params, 0)?, arg::<String>(params, 1)?)
        )),
        "create_pr" => Ok(json!(core.create_pr(
            arg::<String>(params, 0)?,
            arg::<String>(params, 1)?,
            arg::<String>(params, 2)?
        ))),
        "load_review" => Ok(json!(core.load_review(arg::<String>(params, 0)?))),
        "set_tool_permission" => Ok(json!(
            core.set_tool_permission(arg::<String>(params, 0)?, arg::<String>(params, 1)?)
        )),
        "mark_message_read" => Ok(json!(core.mark_message_read(arg::<String>(params, 0)?))),
        "recover_from_backup" => Ok(json!(core.recover_from_backup())),
        "reset_config" => Ok(json!(core.reset_config())),
        "export_diagnostics" => Ok(json!(core.export_diagnostics())),
        "open_data_dir" => Ok(json!(core.open_data_dir())),
        "set_highlights_hidden" => Ok(json!(
            core.set_highlights_hidden(arg::<String>(params, 0)?, arg::<bool>(params, 1)?)
        )),
        "select" => Ok(json!(core.select(arg::<String>(params, 0)?))),
        "set_all_sessions" => Ok(json!(core.set_all_sessions(arg::<bool>(params, 0)?))),
        "set_archived_view" => Ok(json!(core.set_archived_view(arg::<bool>(params, 0)?))),
        "new_chat" => Ok(json!(core.new_chat(arg::<String>(params, 0)?))),
        "add_project" => Ok(json!(core.add_project(arg::<String>(params, 0)?))),
        "select_project" => Ok(json!(core.select_project(arg::<String>(params, 0)?))),
        "forget_project" => Ok(json!(core.forget_project(arg::<String>(params, 0)?))),
        "inspect_image" => Ok(json!(core.inspect_image(arg::<String>(params, 0)?))),
        "archive_session" => Ok(json!(core.archive_session(arg::<String>(params, 0)?))),
        "restore_session" => Ok(json!(core.restore_session(arg::<String>(params, 0)?))),
        "set_session_pinned" => Ok(json!(
            core.set_session_pinned(arg::<String>(params, 0)?, arg::<bool>(params, 1)?)
        )),
        "search_sessions" => Ok(json!(core.search_sessions(arg::<String>(params, 0)?))),
        "browse_files" => Ok(json!(
            core.browse_files(arg::<String>(params, 0)?, arg::<String>(params, 1)?)
        )),
        "read_file" => Ok(json!(
            core.read_file(arg::<String>(params, 0)?, arg::<String>(params, 1)?)
        )),
        "inspect_attachment" => Ok(json!(core.inspect_attachment(arg::<String>(params, 0)?))),
        "file_action" => Ok(json!(core.file_action(
            arg::<String>(params, 0)?,
            arg::<String>(params, 1)?,
            arg::<String>(params, 2)?,
            arg::<Option<String>>(params, 3)?,
            arg::<Option<u32>>(params, 4)?
        ))),
        "save_file_as" => Ok(json!(core.save_file_as(
            arg::<String>(params, 0)?,
            arg::<String>(params, 1)?,
            arg::<String>(params, 2)?
        ))),
        "export_session" => Ok(json!(core.export_session(
            arg::<String>(params, 0)?,
            arg::<String>(params, 1)?,
            arg::<Option<String>>(params, 2)?
        ))),
        "promote_workspace" => Ok(json!(core.promote_workspace(
            arg::<String>(params, 0)?,
            arg::<String>(params, 1)?,
            arg::<bool>(params, 2)?
        ))),
        "list_trash" => Ok(json!(core.list_trash())),
        "restore_trash" => Ok(json!(core.restore_trash(arg::<String>(params, 0)?))),
        "purge_trash" => Ok(json!(core.purge_trash(arg::<String>(params, 0)?))),
        "workspace_inventory" => Ok(json!(core.workspace_inventory())),
        "remove_workspace" => Ok(json!(
            core.remove_workspace(arg::<String>(params, 0)?, arg::<String>(params, 1)?)
        )),
        "transfer_workspace" => Ok(json!(core.transfer_workspace(
            arg::<String>(params, 0)?,
            arg::<String>(params, 1)?,
            arg::<String>(params, 2)?,
            arg::<bool>(params, 3)?
        ))),
        "get_settings" => Ok(json!(core.get_settings())),
        "set_progress_updates" => Ok(json!(core.set_progress_updates(arg::<bool>(params, 0)?))),
        "set_max_cost_usd" => Ok(json!(core.set_max_cost_usd(arg::<Option<f64>>(params, 0)?))),
        "set_reasoning_effort" => Ok(json!(
            core.set_reasoning_effort(arg::<Option<String>>(params, 0)?)
        )),
        "inspect_dir" => Ok(json!(core.inspect_dir(arg::<String>(params, 0)?))),
        "trust_project" => Ok(json!(core.trust_project(arg::<String>(params, 0)?))),
        "load_models" => Ok(json!(core.load_models(arg::<String>(params, 0)?))),
        "load_connection_models" => Ok(json!(
            core.load_connection_models(arg::<String>(params, 0)?)
        )),
        "probe_models" => Ok(json!(
            core.probe_models(arg::<String>(params, 0)?, arg::<String>(params, 1)?)
        )),
        "save_api_key" => Ok(json!(
            core.save_api_key(arg::<String>(params, 0)?, arg::<String>(params, 1)?)
        )),
        "set_default_connection" => Ok(json!(
            core.set_default_connection(arg::<String>(params, 0)?)
        )),
        "save_custom_connection" => Ok(json!(core.save_custom_connection(
            arg::<String>(params, 0)?,
            arg::<String>(params, 1)?,
            arg::<String>(params, 2)?
        ))),
        "sign_out" => Ok(json!(core.sign_out(arg::<String>(params, 0)?))),
        "select_model" => Ok(json!(
            core.select_model(arg::<String>(params, 0)?, arg::<String>(params, 1)?)
        )),
        "apply_model_effort" => Ok(json!(core.apply_model_effort(
            arg::<String>(params, 0)?,
            arg::<String>(params, 1)?,
            arg::<Option<String>>(params, 2)?,
            arg::<bool>(params, 3)?
        ))),
        "set_default_model" => Ok(json!(
            core.set_default_model(arg::<String>(params, 0)?, arg::<String>(params, 1)?)
        )),
        "start_oauth" => Ok(json!(core.start_oauth(arg::<bool>(params, 0)?))),
        "retry" => Ok(json!(core.retry())),
        "shutdown" => Ok(json!(core.shutdown())),
        "send" => Ok(json!(
            core.send(arg::<String>(params, 0)?, arg::<Vec<String>>(params, 1)?)
        )),
        "create_session" => Ok(json!(core.create_session(arg::<String>(params, 0)?))),
        "rewind_to_checkpoint_mode" => Ok(json!(core.rewind_to_checkpoint_mode(
            arg::<String>(params, 0)?,
            arg::<String>(params, 1)?,
            arg::<bool>(params, 2)?,
            arg::<bool>(params, 3)?
        ))),
        "rewind_to_turn_mode" => Ok(json!(core.rewind_to_turn_mode(
            arg::<String>(params, 0)?,
            arg::<u32>(params, 1)?,
            arg::<bool>(params, 2)?,
            arg::<bool>(params, 3)?
        ))),
        "put_back_rewind" => Ok(json!(core.put_back_rewind(arg::<String>(params, 0)?))),
        "revert_files" => Ok(json!(
            core.revert_files(arg::<String>(params, 0)?, arg::<Vec<String>>(params, 1)?)
        )),
        "branch_session" => Ok(json!(core.branch_session(
            arg::<String>(params, 0)?,
            arg::<u32>(params, 1)?,
            arg::<Option<String>>(params, 2)?
        ))),
        "search_files" => Ok(json!(
            core.search_files(arg::<String>(params, 0)?, arg::<String>(params, 1)?)
        )),
        "run_shell" => Ok(json!(core.run_shell(
            arg::<String>(params, 0)?,
            arg::<String>(params, 1)?,
            arg::<bool>(params, 2)?
        ))),
        "steer" => Ok(json!(
            core.steer(arg::<String>(params, 0)?, arg::<Vec<String>>(params, 1)?)
        )),
        "request_suggestion" => Ok(json!(
            core.request_suggestion(arg::<String>(params, 0)?, arg::<u32>(params, 1)?)
        )),
        "cancel_suggestion" => Ok(json!(
            core.cancel_suggestion(arg::<String>(params, 0)?, arg::<u32>(params, 1)?)
        )),
        "save_skill" => Ok(json!(core.save_skill(
            arg::<String>(params, 0)?,
            arg::<String>(params, 1)?,
            arg::<bool>(params, 2)?
        ))),
        "remove_skill" => Ok(json!(core.remove_skill(arg::<String>(params, 0)?))),
        "usage_history" => Ok(json!(core.usage_history())),
        "save_connection" => Ok(json!(core.save_connection(
            arg::<String>(params, 0)?,
            arg::<String>(params, 1)?,
            arg::<Option<String>>(params, 2)?,
            arg::<bool>(params, 3)?,
            arg::<bool>(params, 4)?
        ))),
        "delete_connection" => Ok(json!(
            core.delete_connection(arg::<String>(params, 0)?, arg::<bool>(params, 1)?)
        )),
        "set_connection_models" => Ok(json!(
            core.set_connection_models(arg::<String>(params, 0)?, arg::<Vec<String>>(params, 1)?)
        )),
        "set_advanced" => Ok(json!(core.set_advanced(arg::<String>(params, 0)?))),
        "set_session_progress_updates" => Ok(json!(core.set_session_progress_updates(
            arg::<String>(params, 0)?,
            arg::<Option<bool>>(params, 1)?
        ))),
        "get_mcp_servers" => Ok(json!(core.get_mcp_servers())),
        "add_mcp_server" => Ok(json!(core.add_mcp_server(
            arg::<String>(params, 0)?,
            arg::<String>(params, 1)?,
            arg::<String>(params, 2)?,
            arg::<bool>(params, 3)?
        ))),
        "remove_mcp_server" => Ok(json!(core.remove_mcp_server(arg::<String>(params, 0)?))),
        "check_mcp_server" => Ok(json!(core.check_mcp_server(arg::<String>(params, 0)?))),
        "get_project_scripts" => Ok(json!(core.get_project_scripts(arg::<String>(params, 0)?))),
        "save_project_scripts" => Ok(json!(
            core.save_project_scripts(arg::<String>(params, 0)?, arg::<String>(params, 1)?)
        )),
        "get_commands" => Ok(json!(core.get_commands(arg::<String>(params, 0)?))),
        "session_cwd" => Ok(json!(core.session_cwd(arg::<String>(params, 0)?))),
        _ => Err(format!("unknown method: {method}")),
    }
}

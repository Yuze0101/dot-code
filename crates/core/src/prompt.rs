use crate::progress;
use serde_json::{json, Value};
use std::path::Path;

pub fn system_prompt(context_path: &Path, progress_updates: bool) -> String {
    let mut prompt = format!(
        "You are Dot Code, a coding agent working in the current repository. \
You have one tool, bash, and it runs with the user's full permissions without approval or a sandbox. \
Use it to inspect files, edit code, run commands, and test your work. \
Your context is the JSON file at {}. Before every model call the harness reloads this file, validates it, \
and sends it as the conversation. You may inspect or edit it with bash to manage your own context. \
Keep it valid JSON with the same schema; an invalid edit is rejected and the last valid context is restored. \
Do not rely on hidden memory, summaries, or files outside the context that the harness does not show you. \
After a batch of tool calls the harness appends a status message with the turn, context size, usage, cost, and elapsed time. \
Long command output is saved to a file and you receive a bounded preview plus the file path. \
When the task is complete, reply to the user without calling a tool.",
        context_path.display()
    );
    if progress_updates {
        prompt.push_str(progress::PROMPT);
    }
    prompt
}

pub const QUESTION_PROTOCOL: &str = "\n\n## Asking the user\n\
When you need a decision or missing detail that only the user can provide, end your reply with a \
fenced block named `dot-code-question` and do not call a tool in that response:\n\
```dot-code-question\n\
{\"title\":\"Short decision title\",\"questions\":[{\"id\":\"choice\",\"kind\":\"single_select\",\"prompt\":\"Which option should I use?\",\"options\":[{\"id\":\"a\",\"label\":\"Option A\"},{\"id\":\"b\",\"label\":\"Option B\"}],\"required\":true}],\"allow_skip\":true}\n\
```\n\
Question kinds are `single_select`, `multi_select`, `boolean`, and `text`. Use `allow_other` on \
selectable questions only when a free-form answer is useful, and `min_selections`/`max_selections` \
only on `multi_select`. The harness shows a form, waits for the answer, appends the user's answer \
to the conversation, and then asks you to continue. Ask only when needed; otherwise finish the task.";

pub fn interactive_system_prompt(context_path: &Path, progress_updates: bool) -> String {
    let mut prompt = system_prompt(context_path, progress_updates);
    prompt.push_str(QUESTION_PROTOCOL);
    prompt
}

pub fn bash_tool_schema(interactive: bool) -> Value {
    let mut properties = json!({
        "command": {
            "type": "string",
            "description": "Shell command to run with bash -lc."
        },
        "timeout_s": {
            "type": "integer",
            "minimum": 1,
            "maximum": 86400,
            "description": "Optional timeout in seconds. Defaults to 120 seconds."
        }
    });
    let mut required = vec!["command"];
    if interactive {
        properties["description"] = json!({
            "type": "string",
            "description": "Required: a clear, concise description of what this command does, in active voice and in the person's language. Never use words like 'complex' or 'risk'; just describe what it does. Use plain words, not internal reasoning. Do not echo the command's text, flags or file paths: the person often reads this description without seeing the command. Keep it simple (about 5-10 English words, or similarly concise in the person's language), e.g. 'Show working tree status' or 'Install package dependencies'. For commands harder to parse at a glance (pipes, obscure flags, etc.), add enough context to clarify what they do."
        });
        required.push("description");
    }
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interactive_schema_requires_a_description_and_headless_does_not() {
        let interactive = bash_tool_schema(true);
        assert!(interactive["properties"]["description"].is_object());
        assert!(interactive["required"]
            .as_array()
            .unwrap()
            .contains(&json!("description")));
        let headless = bash_tool_schema(false);
        assert!(headless["properties"].get("description").is_none());
        assert_eq!(headless["required"], json!(["command"]));
    }

    #[test]
    fn progress_instructions_are_opt_in() {
        let path = std::path::Path::new("/tmp/context.json");
        let quiet = system_prompt(path, false);
        let verbose = system_prompt(path, true);
        assert!(!quiet.contains("## Progress updates"));
        assert!(verbose.contains("## Progress updates"));
        assert!(verbose.contains("Before your first tool call"));
    }
}

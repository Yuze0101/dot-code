import { t } from "nsh/i18n";

function localizePolicy(value: string): string {
  switch (value) {
    case "allow_all":
      return t("host.policy.allow_all");
    case "dangerous":
      return t("host.policy.dangerous");
    case "ask":
      return t("host.policy.ask");
    default:
      return value;
  }
}

function localizeApprovalOutcome(value: string): string {
  switch (value) {
    case "allowed_once":
      return t("components.approval_card.outcome.allowed_once");
    case "allowed_session":
      return t("components.approval_card.outcome.allowed_session");
    case "allowed_always":
      return t("components.approval_card.outcome.allowed_always");
    case "denied":
      return t("components.approval_card.outcome.denied");
    case "expired":
      return t("components.approval_card.outcome.expired");
    case "cancelled":
      return t("components.approval_card.outcome.cancelled");
    default:
      return value;
  }
}

function localizeQuestionOutcome(value: string): string {
  switch (value) {
    case "answered":
      return t("host.question_outcome.answered");
    case "skipped":
      return t("host.question_outcome.skipped");
    case "cancelled":
      return t("host.question_outcome.cancelled");
    default:
      return value;
  }
}

function localizePermissionEffect(value: string): string {
  switch (value) {
    case "allow":
      return t("components.tool_permissions_table.effect_allow");
    case "ask":
      return t("components.tool_permissions_table.effect_ask");
    case "deny":
      return t("components.tool_permissions_table.effect_deny");
    default:
      return value;
  }
}

function localizeSettingLabel(value: string): string {
  switch (value) {
    case "bash timeout":
      return t("host.settings.label.bash_timeout");
    case "request retries":
      return t("host.settings.label.request_retries");
    case "stream retries":
      return t("host.settings.label.stream_retries");
    case "stream idle timeout":
      return t("host.settings.label.stream_idle_timeout");
    case "retry budget":
      return t("host.settings.label.retry_budget");
    default:
      return value;
  }
}

function localizeFileActionVerb(value: string): string {
  switch (value) {
    case "open":
      return t("host.workspace_files.verb_open");
    case "reveal":
      return t("host.workspace_files.verb_reveal");
    case "open in browser":
      return t("host.workspace_files.verb_open_browser");
    default:
      return value;
  }
}

function localizeRepoPathLabel(value: string): string {
  switch (value) {
    case "Diff":
      return t("host.git.label_diff");
    case "Stage":
      return t("host.git.label_stage");
    case "Discard":
      return t("host.git.label_discard");
    default:
      return value;
  }
}

function localizeRefKind(value: string): string {
  switch (value) {
    case "branch":
      return t("host.git.kind_branch");
    case "remote":
      return t("host.git.kind_remote");
    default:
      return value;
  }
}

function localizeRollbackProblem(value: string): string {
  if (value.startsWith("files: ")) {
    return t("host.rewind.problem_files", { detail: value.slice(7) });
  }
  if (value.startsWith("context: ")) {
    return t("host.rewind.problem_context", { detail: value.slice(9) });
  }
  if (value.startsWith("session: ")) {
    return t("host.rewind.problem_session", { detail: value.slice(9) });
  }
  return value;
}

function localizeRollbackProblems(value: string): string {
  return value
    .split("; ")
    .map((part) => localizeRollbackProblem(part))
    .join("; ");
}

export function localizeCredential(value: string): string {
  let match = /^missing (.+)$/.exec(value);
  if (match) {
    return t("host.credential.missing", { env: match[1] });
  }
  match = /^environment (.+)$/.exec(value);
  if (match) {
    return t("host.credential.environment", { env: match[1] });
  }
  match = /^saved (.+)$/.exec(value);
  if (match) {
    return t("host.credential.saved", { env: match[1] });
  }
  match = /^oauth \((.+), missing\)$/.exec(value);
  if (match) {
    return t("host.credential.oauth_missing", { service: match[1] });
  }
  match = /^oauth \((.+)\)$/.exec(value);
  if (match) {
    return t("host.credential.oauth", { account: match[1] });
  }
  if (value === "Magpie gateway") {
    return t("host.credential.magpie_gateway");
  }
  if (value === "Magpie gateway not running") {
    return t("host.credential.magpie_gateway_not_running");
  }
  if (value === "local endpoint") {
    return t("host.credential.local_endpoint");
  }
  if (value === "no key") {
    return t("host.credential.no_key");
  }
  return value;
}

export function localizeGuidance(value: string | null | undefined): string | null {
  if (value === null || value === undefined || value.length === 0) {
    return null;
  }
  let match = /^Missing (\S+)\. Export \S+ in your shell or save an API key for (.+)\.$/.exec(value);
  if (match) {
    return t("host.guidance.missing_key", { env: match[1], service: match[2] });
  }
  match = /^Sign in with ChatGPT to connect (.+)\.$/.exec(value);
  if (match) {
    return t("host.guidance.oauth_sign_in", { service: match[1] });
  }
  match = /^OAuth session for (.+) expired; sign in again or the next request will refresh it\.$/.exec(value);
  if (match) {
    return t("host.guidance.oauth_expired", { service: match[1] });
  }
  match = /^No API key is configured for (.+)\. Run `dot-code login \S+ --api-key \.\.\.` or add a key here\.$/.exec(value);
  if (match) {
    return t("host.guidance.no_key", { service: match[1] });
  }
  match = /^Magpie is not running on this computer\.$/.exec(value);
  if (match) {
    return t("host.guidance.magpie_not_running");
  }
  return value;
}

type MessageRule = {
  pattern: RegExp;
  render: (match: RegExpExecArray) => string;
};

const RULES: MessageRule[] = [
  {
    pattern: /^([^:\n]+): image is too large; limit (\d+) MB$/,
    render: (m) =>
      t("host.errors.attachment_image_too_large", { name: m[1], limit: m[2] }),
  },
  {
    pattern: /^([^:\n]+): not a supported PNG, JPEG, GIF, or WEBP image$/,
    render: (m) => t("host.errors.attachment_unsupported_format", { name: m[1] }),
  },
  {
    pattern: /^([^:\n]+): image output budget is too small$/,
    render: (m) => t("host.errors.attachment_output_budget", { name: m[1] }),
  },
  {
    pattern: /^([^:\n]+): image has too many pixels; limit (\d+) MP$/,
    render: (m) =>
      t("host.errors.attachment_too_many_pixels", { name: m[1], limit: m[2] }),
  },
  {
    pattern: /^([^:\n]+): image is too large after resizing$/,
    render: (m) =>
      t("host.errors.attachment_too_large_after_resize", { name: m[1] }),
  },
  {
    pattern: /^([^:\n]+): not a supported image$/,
    render: (m) => t("host.errors.attachment_not_supported", { name: m[1] }),
  },
  {
    pattern: /^([^:\n]+): could not read this image$/,
    render: (m) => t("host.errors.attachment_read_failed", { name: m[1] }),
  },
  {
    pattern: /^([^:\n]+): could not encode this image$/,
    render: (m) => t("host.errors.attachment_encode_failed", { name: m[1] }),
  },
  {
    pattern: /^(.+) is too large; limit (\d+) KB$/,
    render: (m) =>
      t("host.errors.attachment_text_too_large", { name: m[1], limit: m[2] }),
  },
  {
    pattern: /^Attachments exceed the 80 MB limit\.[\s\S]*$/,
    render: () => t("host.errors.attachments_store_limit"),
  },
  {
    pattern: /^Saved drafts exceed 96 MB\.[\s\S]*$/,
    render: () => t("host.errors.drafts_total_limit"),
  },
  {
    pattern: /^Draft is too large \(48 MB per draft\)\.[\s\S]*$/,
    render: () => t("host.errors.draft_value_limit"),
  },
  {
    pattern: /^Draft attachments must be a JSON array$/,
    render: () => t("host.errors.draft_invalid"),
  },
  {
    pattern: /^Allow this command\?$/,
    render: () => t("host.approval.title.command"),
  },
  {
    pattern: /^standard command$/,
    render: () => t("host.approval.risk.low"),
  },
  {
    pattern: /^writes or changes files$/,
    render: () => t("host.approval.risk.medium"),
  },
  {
    pattern: /^destructive · review carefully$/,
    render: () => t("host.approval.risk.high"),
  },
  {
    pattern: /^critical · irreversible$/,
    render: () => t("host.approval.risk.critical"),
  },
  {
    pattern: /^Allow once$/,
    render: () => t("host.approval.option.allow_once"),
  },
  {
    pattern: /^Allow for session$/,
    render: () => t("host.approval.option.allow_session"),
  },
  {
    pattern: /^Allow always$/,
    render: () => t("host.approval.option.allow_always"),
  },
  {
    pattern: /^Deny$/,
    render: () => t("host.approval.option.deny"),
  },
  {
    pattern: /^The agent wants to run this Bash command\.$/,
    render: () => t("host.approval.body.command"),
  },
  {
    pattern: /^Reason for denial$/,
    render: () => t("host.approval.note.label"),
  },
  {
    pattern: /^Optional note for the agent$/,
    render: () => t("host.approval.note.placeholder"),
  },
  {
    pattern: /^session is busy: (.+)$/,
    render: (m) => t("host.errors.session_busy", { id: m[1] }),
  },
  {
    pattern: /^session not found: (.+)$/,
    render: (m) => t("host.errors.session_not_found", { id: m[1] }),
  },
  {
    pattern: /^ambiguous session id: (.+)$/,
    render: (m) => t("host.errors.ambiguous_session", { id: m[1] }),
  },
  {
    pattern: /^approval request or option is no longer available$/,
    render: () => t("host.errors.approval_unavailable"),
  },
  {
    pattern: /^unsupported approval action: (.+)$/,
    render: (m) => t("host.errors.unsupported_approval_action", { action: m[1] }),
  },
  {
    pattern: /^invalid question response: (.+)$/,
    render: (m) => t("host.errors.invalid_question_response", { error: m[1] }),
  },
  {
    pattern: /^unsupported question outcome: (.+)$/,
    render: (m) => t("host.errors.unsupported_question_outcome", { outcome: m[1] }),
  },
  {
    pattern: /^project directory is required$/,
    render: () => t("host.errors.project_directory_required"),
  },
  {
    pattern: /^working directory is required$/,
    render: () => t("host.errors.working_directory_required"),
  },
  {
    pattern: /^working directory not found: (.+)$/,
    render: (m) => t("host.errors.working_directory_not_found", { path: m[1] }),
  },
  {
    pattern: /^cannot switch models while a run is active$/,
    render: () => t("host.errors.model_switch_running"),
  },
  {
    pattern: /^select a session before choosing a model$/,
    render: () => t("host.errors.select_session_for_model"),
  },
  {
    pattern: /^add or select a project before starting a chat$/,
    render: () => t("host.errors.select_project_before_chat"),
  },
  {
    pattern: /^host runs are unavailable in the browser$/,
    render: () => t("host.errors.runs_unavailable_browser"),
  },
  {
    pattern: /^API key is empty$/,
    render: () => t("host.errors.api_key_empty"),
  },
  {
    pattern: /^connection name is required$/,
    render: () => t("host.errors.connection_name_required"),
  },
  {
    pattern: /^connection name may contain only letters, digits, '-' and '_'$/,
    render: () => t("host.errors.connection_name_chars"),
  },
  {
    pattern: /^(.+) is reserved for a built-in profile$/,
    render: (m) => t("host.errors.connection_reserved", { name: m[1] }),
  },
  {
    pattern: /^base URL is required$/,
    render: () => t("host.errors.base_url_required"),
  },
  {
    pattern: /^base URL must be a valid http:\/\/ or https:\/\/ URL$/,
    render: () => t("host.errors.base_url_invalid"),
  },
  {
    pattern: /^API key environment variable is required$/,
    render: () => t("host.errors.api_key_env_required"),
  },
  {
    pattern: /^API key environment variable may contain only ASCII letters, digits, and '_' and cannot start with a digit$/,
    render: () => t("host.errors.api_key_env_chars"),
  },
  {
    pattern: /^connection (.+) already exists$/,
    render: (m) => t("host.errors.connection_exists", { name: m[1] }),
  },
  {
    pattern: /^model is empty$/,
    render: () => t("host.errors.model_empty"),
  },
  {
    pattern: /^reasoning effort (.+) is not supported by model (.+); supported: (.+)$/,
    render: (m) =>
      t("host.errors.reasoning_effort_unsupported", {
        effort: m[1],
        model: m[2],
        available: m[3],
      }),
  },
  {
    pattern: /^(.+) uses OAuth; sign in instead of saving an API key$/,
    render: (m) => t("host.errors.oauth_connection", { service: m[1] }),
  },
  {
    pattern: /^unknown connection or profile: (.+)$/,
    render: (m) => t("host.errors.unknown_connection_profile", { name: m[1] }),
  },
  {
    pattern: /^unknown connection:? (.+)$/,
    render: (m) => t("host.errors.unknown_connection", { name: m[1] }),
  },
  {
    pattern: /^no default connection; run `dot-code login`$/,
    render: () => t("host.errors.no_default_connection"),
  },
  {
    pattern: /^failed to configure provider: ([\s\S]+)$/,
    render: (m) => t("host.errors.configure_provider_failed", { error: m[1] }),
  },
  {
    pattern: /^invalid connection draft JSON: ([\s\S]+)$/,
    render: (m) => t("host.errors.invalid_connection_draft", { error: m[1] }),
  },
  {
    pattern: /^failed to list models: ([\s\S]+)$/,
    render: (m) => t("host.errors.list_models_failed", { error: m[1] }),
  },
  {
    pattern: /^specify a service to log out$/,
    render: () => t("host.errors.specify_service_logout"),
  },
  {
    pattern: /^custom connections require --provider, --api-base, and --model$/,
    render: () => t("host.errors.custom_connection_fields"),
  },
  {
    pattern: /^invalid session id$/,
    render: () => t("host.errors.invalid_session_id"),
  },
  {
    pattern: /^session title cannot be empty$/,
    render: () => t("host.errors.session_title_empty"),
  },
  {
    pattern: /^session path is not a directory$/,
    render: () => t("host.errors.session_not_directory"),
  },
  {
    pattern: /^could not allocate a unique session id$/,
    render: () => t("host.errors.session_id_alloc"),
  },
  {
    pattern: /^no earlier session in ([\s\S]+)$/,
    render: (m) => t("host.errors.no_earlier_session", { path: m[1] }),
  },
  {
    pattern: /^step 0 has no recorded changes$/,
    render: () => t("host.errors.step_zero_no_changes"),
  },
  {
    pattern: /^step (\d+) has no recorded changes$/,
    render: (m) => t("host.errors.step_no_changes", { step: m[1] }),
  },
  {
    pattern: /^invalid patch path$/,
    render: () => t("host.errors.invalid_patch_path"),
  },
  {
    pattern: /^the step patch is empty or invalid$/,
    render: () => t("host.errors.step_patch_invalid"),
  },
  {
    pattern: /^a patch section has no file path$/,
    render: () => t("host.errors.patch_section_no_path"),
  },
  {
    pattern: /^a session can contain at most (\d+) images \(existing (\d+), attached (\d+)\)$/,
    render: (m) =>
      t("host.errors.max_images_session", {
        limit: m[1],
        existing: m[2],
        attached: m[3],
      }),
  },
  {
    pattern: /^at most (\d+) images can be attached to a session$/,
    render: (m) => t("host.errors.max_images_attach", { limit: m[1] }),
  },
  {
    pattern: /^task is empty$/,
    render: () => t("host.errors.task_empty"),
  },
  {
    pattern: /^no credential for (.+); run `dot-code login` or export (.+)$/,
    render: (m) => t("host.errors.no_credential", { env: m[1] }),
  },
  {
    pattern: /^no connection configured; run `dot-code login` or pass --provider, --api-base, and --model$/,
    render: () => t("host.errors.no_connection_configured"),
  },
  {
    pattern: /^no model selected; pass --model$/,
    render: () => t("host.errors.no_model_selected"),
  },
  {
    pattern: /^failed to load context: ([\s\S]+)$/,
    render: (m) => t("host.errors.load_context_failed", { error: m[1] }),
  },
  {
    pattern: /^failed to save context: ([\s\S]+)$/,
    render: (m) => t("host.errors.save_context_failed", { error: m[1] }),
  },
  {
    pattern: /^failed to write the session event log: ([\s\S]+)$/,
    render: (m) => t("host.errors.write_event_log_failed", { error: m[1] }),
  },
  {
    pattern: /^the session directory is not a git repository$/,
    render: () => t("host.errors.session_not_git_repo"),
  },
  {
    pattern: /^no sessions found$/,
    render: () => t("host.errors.no_sessions_found"),
  },
  {
    pattern: /^failed to open output file: ([\s\S]+)$/,
    render: (m) => t("host.errors.open_output_failed", { error: m[1] }),
  },
  {
    pattern: /^failed to open output file$/,
    render: () => t("host.errors.open_output_failed_plain"),
  },
  {
    pattern: /^failed to open patch file: ([\s\S]+)$/,
    render: (m) => t("host.errors.open_patch_failed", { error: m[1] }),
  },
  {
    pattern: /^failed to open patch file$/,
    render: () => t("host.errors.open_patch_failed_plain"),
  },
  {
    pattern: /^session directory is unavailable: ([\s\S]+)$/,
    render: (m) => t("host.errors.session_dir_unavailable", { error: m[1] }),
  },
  {
    pattern: /^context file is unavailable: ([\s\S]+)$/,
    render: (m) => t("host.errors.context_file_unavailable", { error: m[1] }),
  },
  {
    pattern: /^output file is unavailable: ([\s\S]+)$/,
    render: (m) => t("host.errors.output_file_unavailable", { error: m[1] }),
  },
  {
    pattern: /^invalid context file path$/,
    render: () => t("host.errors.invalid_context_path"),
  },
  {
    pattern: /^invalid session output path$/,
    render: () => t("host.errors.invalid_output_path"),
  },
  {
    pattern: /^output path is outside the session store$/,
    render: () => t("host.errors.output_outside_store"),
  },
  {
    pattern: /^session output is not a file$/,
    render: () => t("host.errors.output_not_file"),
  },
  {
    pattern: /^could not read image ([\s\S]+): ([\s\S]+)$/,
    render: (m) => t("host.errors.read_image_failed", { path: m[1], error: m[2] }),
  },
  {
    pattern: /^(.+) is not a regular file$/,
    render: (m) => t("host.errors.not_regular_file", { path: m[1] }),
  },
  {
    pattern: /^(.+) is too large; limit (\d+) MB$/,
    render: (m) => t("host.errors.image_too_large", { name: m[1], limit: m[2] }),
  },
  {
    pattern: /^approval request belongs to another session$/,
    render: () => t("host.errors.approval_other_session"),
  },
  {
    pattern: /^request is not an approval$/,
    render: () => t("host.errors.request_not_approval"),
  },
  {
    pattern: /^approval request (.+) is already resolved$/,
    render: (m) => t("host.errors.approval_already_resolved", { id: m[1] }),
  },
  {
    pattern: /^unknown approval request: (.+)$/,
    render: (m) => t("host.errors.unknown_approval", { id: m[1] }),
  },
  {
    pattern: /^duplicate approval request: (.+)$/,
    render: (m) => t("host.errors.duplicate_approval", { id: m[1] }),
  },
  {
    pattern: /^question request belongs to another session$/,
    render: () => t("host.errors.question_other_session"),
  },
  {
    pattern: /^request is not a question$/,
    render: () => t("host.errors.request_not_question"),
  },
  {
    pattern: /^question request (.+) is already resolved$/,
    render: (m) => t("host.errors.question_already_resolved", { id: m[1] }),
  },
  {
    pattern: /^unknown question request: (.+)$/,
    render: (m) => t("host.errors.unknown_question", { id: m[1] }),
  },
  {
    pattern: /^duplicate question request: (.+)$/,
    render: (m) => t("host.errors.duplicate_question", { id: m[1] }),
  },
  {
    pattern: /^the active run did not finish recording the decision$/,
    render: () => t("host.errors.run_did_not_record"),
  },
  {
    pattern: /^plan (.+) revision (\d+) must be greater than revision (\d+)$/,
    render: (m) =>
      t("host.errors.plan_revision", {
        id: m[1],
        rev: m[2],
        previous: m[3],
      }),
  },
  {
    pattern: /^ChatGPT sign-in was not completed: ([\s\S]+)$/,
    render: (m) => t("host.errors.oauth_not_completed", { error: m[1] }),
  },
  {
    pattern: /^callback did not contain an authorization code$/,
    render: () => t("host.errors.oauth_no_code"),
  },
  {
    pattern: /^OAuth registration did not return a client ID$/,
    render: () => t("host.errors.oauth_no_client_id"),
  },
  {
    pattern: /^not signed in; run `dot-code login chatgpt`$/,
    render: () => t("host.errors.oauth_not_signed_in"),
  },
  {
    pattern: /^OAuth token request failed: ([\s\S]+)$/,
    render: (m) => t("host.errors.oauth_token_request", { error: m[1] }),
  },
  {
    pattern: /^OAuth token response failed: ([\s\S]+)$/,
    render: (m) => t("host.errors.oauth_token_response", { error: m[1] }),
  },
  {
    pattern: /^invalid OAuth token response: ([\s\S]+)$/,
    render: (m) => t("host.errors.oauth_invalid_token_response", { error: m[1] }),
  },
  {
    pattern: /^OAuth response is missing access_token$/,
    render: () => t("host.errors.oauth_missing_access_token"),
  },
  {
    pattern: /^OAuth response is missing refresh_token$/,
    render: () => t("host.errors.oauth_missing_refresh_token"),
  },
  {
    pattern: /^OAuth ID token nonce mismatch$/,
    render: () => t("host.errors.oauth_nonce_mismatch"),
  },
  {
    pattern: /^timed out waiting for the OAuth callback$/,
    render: () => t("host.errors.oauth_timeout"),
  },
  {
    pattern: /^OAuth callback state did not match$/,
    render: () => t("host.errors.oauth_state_mismatch"),
  },
  {
    pattern: /^invalid OAuth callback URL: ([\s\S]+)$/,
    render: (m) => t("host.errors.oauth_invalid_callback_url", { error: m[1] }),
  },
  {
    pattern: /^Saved API key for (.+) \((.+)\)\.$/,
    render: (m) => t("host.messages.api_key_saved", { service: m[1], env: m[2] }),
  },
  {
    pattern: /^Default connection set to (.+)\.$/,
    render: (m) => t("host.messages.default_connection_set", { connection: m[1] }),
  },
  {
    pattern: /^Added custom connection (.+) \(openai-chat, (.+)\)\.$/,
    render: (m) => t("host.messages.custom_connection_added", { name: m[1], env: m[2] }),
  },
  {
    pattern: /^Default model set to (.+) for new sessions on (.+)\.$/,
    render: (m) =>
      t("host.messages.default_model_set", { model: m[1], connection: m[2] }),
  },
  {
    pattern: /^Model set to (.+) for this session on (.+)\.$/,
    render: (m) =>
      t("host.messages.session_model_set", { model: m[1], connection: m[2] }),
  },
  {
    pattern: /^Approval policy set to (.+)\.$/,
    render: (m) =>
      t("host.messages.approval_policy_set", { policy: localizePolicy(m[1]) }),
  },
  {
    pattern: /^Starting ChatGPT sign-in\.\.\.$/,
    render: () => t("host.messages.starting_sign_in"),
  },
  {
    pattern: /^No saved credentials found for (.+)\.$/,
    render: (m) => t("host.messages.no_saved_credentials", { service: m[1] }),
  },
  {
    pattern: /^Removed saved credentials for (.+)\.$/,
    render: (m) => t("host.messages.removed_credentials", { service: m[1] }),
  },
  {
    pattern: /^Saved credentials for (.+); new sessions use it\.$/,
    render: (m) => t("host.messages.saved_credentials", { service: m[1] }),
  },
  {
    pattern: /^Saved connection (.+); current default remains (.+)\.$/,
    render: (m) => t("host.messages.saved_connection", { service: m[1], default: m[2] }),
  },
  {
    pattern: /^Signed in as (.+); new sessions use ChatGPT\.$/,
    render: (m) => t("host.messages.signed_in_use", { account: m[1] }),
  },
  {
    pattern: /^Signed in as (.+); current default connection was unchanged\.$/,
    render: (m) => t("host.messages.signed_in_unchanged", { account: m[1] }),
  },
  {
    pattern: /^the context no longer fits the model's window(?: of (\d+) tokens)?(?:: ([\s\S]+))?$/,
    render: (m) => {
      if (m[1] && m[2]) {
        return t("host.errors.context_full_tokens_detail", {
          tokens: m[1],
          detail: m[2],
        });
      }
      if (m[1]) {
        return t("host.errors.context_full_tokens", { tokens: m[1] });
      }
      if (m[2]) {
        return t("host.errors.context_full_detail", { detail: m[2] });
      }
      return t("host.errors.context_full");
    },
  },
  {
    pattern: /^\[harness\] question request rejected: ([\s\S]+); answer directly or correct the dot-code-question block\.$/,
    render: (m) => t("host.events.question_rejected", { error: m[1] }),
  },
  {
    pattern: /^\[harness\] the model response was truncated: ([\s\S]+)$/,
    render: (m) => t("host.events.response_truncated", { detail: m[1] }),
  },
  {
    pattern: /^\[harness\] loaded your edited context\.json \((\d+) -> (\d+) items\)\.$/,
    render: (m) => t("host.events.context_loaded", { before: m[1], after: m[2] }),
  },
  {
    pattern: /^\[harness\] context edit rejected: ([\s\S]+); the previous context stays in use\.$/,
    render: (m) =>
      t("host.events.context_edit_rejected", { detail: m[1] }),
  },
  {
    pattern: /^\[harness\] context compaction failed: no earlier history to summarize$/,
    render: () => t("host.events.compaction.no_history"),
  },
  {
    pattern: /^\[harness\] context compaction failed: ([\s\S]+)$/,
    render: (m) =>
      t("host.events.compaction_failed", {
        error: localizeHostMessage(m[1]),
      }),
  },
  {
    pattern: /^the summary was refused by the safety classifier$/,
    render: () => t("host.events.compaction.summary_refused"),
  },
  {
    pattern: /^the summary was truncated$/,
    render: () => t("host.events.compaction.summary_truncated"),
  },
  {
    pattern: /^the summary contained tool calls$/,
    render: () => t("host.events.compaction.summary_tool_calls"),
  },
  {
    pattern: /^the summary was empty$/,
    render: () => t("host.events.compaction.summary_empty"),
  },
  {
    pattern: /^the summary would not reduce the context$/,
    render: () => t("host.events.compaction.summary_no_reduce"),
  },
  {
    pattern: /^\[harness\] compacted context from (\d+) to (\d+) estimated tokens; the original task and recent messages were kept\.$/,
    render: (m) => t("host.events.context_compacted", { before: m[1], after: m[2] }),
  },
  {
    pattern: /^retrying model request \((\d+)\/(\d+)\): ([\s\S]+)$/,
    render: (m) =>
      t("host.events.retrying_request", {
        attempt: m[1],
        max: m[2],
        error: m[3],
      }),
  },
  {
    pattern: /^reconnecting model stream \((\d+)\/(\d+)\): ([\s\S]+)$/,
    render: (m) =>
      t("host.events.reconnecting_stream", {
        attempt: m[1],
        max: m[2],
        error: m[3],
      }),
  },
  {
    pattern: /^closed (\d+) unfinished tool call\(s\)$/,
    render: (m) => t("host.events.closed_unfinished_tools", { count: m[1] }),
  },
  {
    pattern: /^stopped after (\d+) model calls$/,
    render: (m) => t("host.events.stopped_max_calls", { count: m[1] }),
  },
  {
    pattern: /^refused by safety classifier$/,
    render: () => t("host.events.refused_safety"),
  },
  {
    pattern: /^model returned an empty reply; retrying \((\d+)\/(\d+)\)$/,
    render: (m) =>
      t("host.events.empty_reply_retry", { attempt: m[1], max: m[2] }),
  },
  {
    pattern: /^removed (\d+) attached image\(s\) from the refused turn$/,
    render: (m) => t("host.events.removed_refused_images", { count: m[1] }),
  },
  {
    pattern: /^the API rejected an attached image; removed (\d+) image\(s\) from the context$/,
    render: (m) => t("host.events.image_rejected", { count: m[1] }),
  },
  {
    pattern: /^approval could not be requested: ([\s\S]+)$/,
    render: (m) =>
      t("host.events.approval_request_failed", { error: m[1] }),
  },
  {
    pattern: /^question could not be requested: ([\s\S]+)$/,
    render: (m) =>
      t("host.events.question_request_failed", { error: m[1] }),
  },
  {
    pattern: /^Reconnect cancelled\.$/,
    render: () => t("host.reconnect.cancelled"),
  },
  {
    pattern: /^Connection restored; the current turn continues\.$/,
    render: () => t("host.reconnect.restored"),
  },
  {
    pattern: /^Open this URL to sign in with ChatGPT:\n([\s\S]+)$/,
    render: (m) => t("host.oauth.open_url", { url: m[1] }),
  },
  {
    pattern: /^Turn cancelled$/,
    render: () => t("host.events.turn_cancelled"),
  },
  {
    pattern: /^reverted step (\d+)$/,
    render: (m) => t("host.events.reverted_step", { step: m[1] }),
  },
  {
    pattern: /^approval (allowed_once|allowed_session|allowed_always|denied|expired|cancelled) · ([\s\S]+)$/,
    render: (m) =>
      t("host.events.approval_note", {
        outcome: localizeApprovalOutcome(m[1]),
        title: localizeHostMessage(m[2]),
      }),
  },
  {
    pattern: /^question (answered|skipped|cancelled) · ([\s\S]+)$/,
    render: (m) =>
      t("host.events.question_note", {
        outcome: localizeQuestionOutcome(m[1]),
        title: localizeHostMessage(m[2]),
      }),
  },
  { pattern: /^New chat$/, render: () => t("host.session.default_title") },
  { pattern: /^Image attachment$/, render: () => t("host.session.image_title") },
  { pattern: /^Image attachments$/, render: () => t("host.session.images_title") },
  { pattern: /^\(see the image\)$/, render: () => t("host.session.image_prompt") },
  { pattern: /^\(see the images\)$/, render: () => t("host.session.images_prompt") },
  {
    pattern: /^([\s\S]+) \(fork\)$/,
    render: (m) => t("host.session.fork_title", { title: m[1] }),
  },
  {
    pattern: /^([\s\S]+) \(branch\)$/,
    render: (m) => t("host.session.branch_title", { title: m[1] }),
  },
  { pattern: /^Conversations$/, render: () => t("host.search.conversations") },
  { pattern: /^you ran this$/, render: () => t("host.events.shell.ran") },
  {
    pattern: /^you ran this · cancelled$/,
    render: () => t("host.events.shell.cancelled"),
  },
  {
    pattern: /^you ran this · timed out$/,
    render: () => t("host.events.shell.timed_out"),
  },
  {
    pattern: /^you ran this · exit (\d+)$/,
    render: (m) => t("host.events.shell.exit", { code: m[1] }),
  },
  {
    pattern: /^\[harness\] ([\s\S]+); the last valid context was restored\.$/,
    render: (m) => t("host.events.context_restored", { error: m[1] }),
  },
  {
    pattern: /^\[harness\] (\d+) tool call\(s\) had no result because the turn stopped before they returned; each got an interrupted result\.$/,
    render: (m) =>
      t("host.events.interrupted_tools_context", { count: m[1] }),
  },
  {
    pattern: /^reverted ([\s\S]+)$/,
    render: (m) => t("host.events.reverted_files", { paths: m[1] }),
  },
  {
    pattern: /^Saved connection ([\s\S]+) and made it the default\.$/,
    render: (m) =>
      t("host.messages.saved_connection_default", { name: m[1] }),
  },
  {
    pattern: /^Saved connection ([\s\S]+)\.$/,
    render: (m) => t("host.messages.saved_connection_only", { name: m[1] }),
  },
  {
    pattern: /^Deleted connection ([\s\S]+)\.$/,
    render: (m) => t("host.messages.deleted_connection", { name: m[1] }),
  },
  {
    pattern: /^Updated models for ([\s\S]+)\.$/,
    render: (m) => t("host.messages.updated_models", { name: m[1] }),
  },
  { pattern: /^service name is required$/, render: () => t("host.errors.service_name_required") },
  {
    pattern: /^service name may contain only letters, digits, '-' and '_'$/,
    render: () => t("host.errors.service_name_chars"),
  },
  { pattern: /^model is required$/, render: () => t("host.errors.model_required") },
  { pattern: /^model name is invalid$/, render: () => t("host.errors.model_name_invalid") },
  { pattern: /^connection headers are invalid$/, render: () => t("host.errors.connection_headers_invalid") },
  {
    pattern: /^cannot save and remove an API key at the same time$/,
    render: () => t("host.errors.cannot_save_and_remove_key"),
  },
  {
    pattern: /^confirm deletion to remove a saved connection$/,
    render: () => t("host.errors.confirm_delete_connection"),
  },
  {
    pattern: /^cannot delete the default connection ([\s\S]+); select another default first$/,
    render: (m) =>
      t("host.errors.cannot_delete_default_connection", { name: m[1] }),
  },
  {
    pattern: /^([\s\S]+) is a built-in profile that is not saved; there is nothing to delete$/,
    render: (m) => t("host.errors.builtin_profile_unsaved", { name: m[1] }),
  },
  {
    pattern: /^model name is too long; limit 1000 characters$/,
    render: () => t("host.errors.model_name_too_long"),
  },
  {
    pattern: /^model name contains invalid characters$/,
    render: () => t("host.errors.model_name_invalid_chars"),
  },
  { pattern: /^too many models; limit 1000$/, render: () => t("host.errors.too_many_models") },
  {
    pattern: /^models list is too large; limit 100000 bytes$/,
    render: () => t("host.errors.models_list_too_large"),
  },
  {
    pattern: /^Magpie gateway is not running or not detected\.$/,
    render: () => t("host.errors.magpie_gateway_not_running"),
  },
  {
    pattern: /^Magpie gateway exposes no models$/,
    render: () => t("host.errors.magpie_gateway_no_models"),
  },
  {
    pattern: /^Bash is disabled by the tool permission policy\.$/,
    render: () => t("host.errors.bash_disabled_by_policy"),
  },
  {
    pattern: /^Approval request is no longer pending\.$/,
    render: () => t("host.errors.approval_not_pending"),
  },
  {
    pattern: /^Approval is unavailable in this run\.$/,
    render: () => t("host.errors.approval_unavailable_in_run"),
  },
  {
    pattern: /^Current directory is not a Git repository\.$/,
    render: () => t("host.git.current_not_repo"),
  },
  { pattern: /^git command failed$/, render: () => t("host.git.command_failed") },
  {
    pattern: /^failed to run git: ([\s\S]+)$/,
    render: (m) => t("host.git.run_failed", { error: m[1] }),
  },
  {
    pattern: /^failed to run git (diff|log|branch|remote|status)\.$/,
    render: (m) => t("host.git.run_subcommand_failed", { command: m[1] }),
  },
  { pattern: /^git apply failed$/, render: () => t("host.git.apply_failed") },
  {
    pattern: /^patch path is not valid UTF-8$/,
    render: () => t("host.git.patch_path_not_utf8"),
  },
  {
    pattern: /^No git remote is configured\.$/,
    render: () => t("host.git.no_remote_configured"),
  },
  {
    pattern: /^Detached HEAD cannot be pulled\.$/,
    render: () => t("host.git.detached_pull"),
  },
  {
    pattern: /^Detached HEAD cannot be pushed\.$/,
    render: () => t("host.git.detached_push"),
  },
  {
    pattern: /^Branch ([\s\S]+) has no upstream tracking branch\.$/,
    render: (m) => t("host.git.branch_no_upstream_param", { branch: m[1] }),
  },
  {
    pattern: /^Current branch has no upstream tracking branch\.$/,
    render: () => t("host.git.current_branch_no_upstream"),
  },
  {
    pattern: /^Current branch has diverged from upstream; fast-forward pull is unavailable\.$/,
    render: () => t("host.git.current_branch_diverged"),
  },
  {
    pattern: /^Fetched from ([\s\S]+)\.$/,
    render: (m) => t("host.messages.git_fetched", { remote: m[1] }),
  },
  {
    pattern: /^Pulled ([\s\S]+) with fast-forward only\.$/,
    render: (m) => t("host.messages.git_pulled", { branch: m[1] }),
  },
  {
    pattern: /^Pushed ([\s\S]+) to ([\s\S]+)\.$/,
    render: (m) => t("host.messages.git_pushed", { branch: m[1], remote: m[2] }),
  },
  {
    pattern: /^There are no changes to stash\.$/,
    render: () => t("host.git.no_changes_to_stash"),
  },
  {
    pattern: /^Stashed current changes\.$/,
    render: () => t("host.messages.git_stashed"),
  },
  {
    pattern: /^There is no stash to pop\.$/,
    render: () => t("host.git.no_stash_to_pop"),
  },
  {
    pattern: /^Popped the most recent stash\.$/,
    render: () => t("host.messages.git_stash_popped"),
  },
  {
    pattern: /^Discarding changes needs confirmation\.$/,
    render: () => t("host.git.discarding_needs_confirmation"),
  },
  {
    pattern: /^Cannot discard ([\s\S]+?): ([\s\S]+)$/,
    render: (m) =>
      t("host.git.cannot_discard", { path: m[1], error: m[2] }),
  },
  {
    pattern: /^Cannot discard directory ([\s\S]+)\.$/,
    render: (m) => t("host.git.cannot_discard_dir", { path: m[1] }),
  },
  {
    pattern: /^Discarded (\d+) path\(s\)\.$/,
    render: (m) => t("host.messages.git_discarded", { count: m[1] }),
  },
  {
    pattern: /^Staged (\d+) path\(s\)\.$/,
    render: (m) => t("host.messages.git_staged", { count: m[1] }),
  },
  {
    pattern: /^Unstaged (\d+) path\(s\)\.$/,
    render: (m) => t("host.messages.git_unstaged", { count: m[1] }),
  },
  {
    pattern: /^Switched to branch ([\s\S]+)\.$/,
    render: (m) => t("host.messages.git_switched_branch", { branch: m[1] }),
  },
  {
    pattern: /^Created and switched to branch ([\s\S]+)\.$/,
    render: (m) => t("host.messages.git_created_branch", { branch: m[1] }),
  },
  {
    pattern: /^Deleted branch ([\s\S]+)\.$/,
    render: (m) => t("host.messages.git_deleted_branch", { branch: m[1] }),
  },
  {
    pattern: /^Merged ([\s\S]+) into the current branch\.$/,
    render: (m) => t("host.messages.git_merged_branch", { branch: m[1] }),
  },
  {
    pattern: /^Added remote ([\s\S]+)\.$/,
    render: (m) => t("host.messages.git_added_remote", { name: m[1] }),
  },
  {
    pattern: /^Removed remote ([\s\S]+)\.$/,
    render: (m) => t("host.messages.git_removed_remote", { name: m[1] }),
  },
  {
    pattern: /^Commit message cannot be empty\.$/,
    render: () => t("host.git.commit_message_empty"),
  },
  {
    pattern: /^Resolve conflicts before committing\.$/,
    render: () => t("host.git.resolve_conflicts_before_commit"),
  },
  {
    pattern: /^No staged changes to commit\.$/,
    render: () => t("host.git.no_staged_changes_commit"),
  },
  {
    pattern: /^There are no staged changes to commit\.$/,
    render: () => t("host.git.no_staged_changes_to_commit"),
  },
  {
    pattern: /^There are no staged changes to unstage\.$/,
    render: () => t("host.git.no_staged_changes_unstage"),
  },
  {
    pattern: /^Commit completed but HEAD is missing\.$/,
    render: () => t("host.git.commit_head_missing"),
  },
  {
    pattern: /^Unstage path must be relative to the working directory: ([\s\S]+)$/,
    render: (m) => t("host.git.unstage_path_relative", { path: m[1] }),
  },
  {
    pattern: /^Unstage path is outside the repository: ([\s\S]+)$/,
    render: (m) => t("host.git.unstage_path_outside", { path: m[1] }),
  },
  {
    pattern: /^Undid commit ([\s\S]+); its changes remain staged\.$/,
    render: (m) => t("host.messages.git_undid_commit", { short: m[1] }),
  },
  {
    pattern: /^The last commit cannot be undone\.$/,
    render: () => t("host.git.last_commit_cannot_undo"),
  },
  {
    pattern: /^There is no commit to undo\.$/,
    render: () => t("host.git.no_commit_to_undo"),
  },
  {
    pattern: /^The initial commit cannot be undone with a soft reset\.$/,
    render: () => t("host.git.initial_commit_no_undo"),
  },
  {
    pattern: /^Merge commits cannot be undone with a soft reset\.$/,
    render: () => t("host.git.merge_commit_no_undo"),
  },
  {
    pattern: /^Undo is only available for 10 minutes after committing\.$/,
    render: () => t("host.git.undo_window"),
  },
  {
    pattern: /^The last commit is already on the upstream branch; undoing it would rewrite published history\.$/,
    render: () => t("host.git.last_commit_upstream"),
  },
  {
    pattern: /^unknown git action ([\s\S]+); expected fetch, pull, push, stash, or stash-pop$/,
    render: (m) => t("host.git.unknown_action", { action: m[1] }),
  },
  {
    pattern: /^unknown branch action ([\s\S]+); expected switch, create, delete, or merge$/,
    render: (m) => t("host.git.unknown_branch_action", { action: m[1] }),
  },
  {
    pattern: /^unknown remote action ([\s\S]+); expected add or remove$/,
    render: (m) => t("host.git.unknown_remote_action", { action: m[1] }),
  },
  {
    pattern: /^Remote URL is required\.$/,
    render: () => t("host.git.remote_url_required"),
  },
  {
    pattern: /^(branch|remote) name cannot be empty\.$/,
    render: (m) =>
      t("host.git.ref_name_empty", { kind: localizeRefKind(m[1]) }),
  },
  {
    pattern: /^Invalid (branch|remote) name: ([\s\S]+)$/,
    render: (m) =>
      t("host.git.ref_name_invalid", {
        kind: localizeRefKind(m[1]),
        value: m[2],
      }),
  },
  {
    pattern: /^(Diff|Stage|Discard) path cannot be empty\.$/,
    render: (m) =>
      t("host.git.path_empty", { label: localizeRepoPathLabel(m[1]) }),
  },
  {
    pattern: /^(Diff|Stage|Discard) path must be relative to the working directory: ([\s\S]+)$/,
    render: (m) =>
      t("host.git.path_relative", {
        label: localizeRepoPathLabel(m[1]),
        raw: m[2],
      }),
  },
  {
    pattern: /^(Diff|Stage|Discard) path is outside the repository: ([\s\S]+)$/,
    render: (m) =>
      t("host.git.path_outside", {
        label: localizeRepoPathLabel(m[1]),
        raw: m[2],
      }),
  },
  {
    pattern: /^No paths were provided\.$/,
    render: () => t("host.git.no_paths_provided"),
  },
  {
    pattern: /^Cannot run git actions while a session is running\.$/,
    render: () => t("host.git.busy_run_actions"),
  },
  {
    pattern: /^Cannot read git files while a session is running\.$/,
    render: () => t("host.git.busy_read_files"),
  },
  {
    pattern: /^Cannot read a git diff while a session is running\.$/,
    render: () => t("host.git.busy_read_diff"),
  },
  {
    pattern: /^Cannot stage paths while a session is running\.$/,
    render: () => t("host.git.busy_stage_paths"),
  },
  {
    pattern: /^Cannot discard changes while a session is running\.$/,
    render: () => t("host.git.busy_discard"),
  },
  {
    pattern: /^Cannot read git log while a session is running\.$/,
    render: () => t("host.git.busy_read_log"),
  },
  {
    pattern: /^Cannot read git branches while a session is running\.$/,
    render: () => t("host.git.busy_read_branches"),
  },
  {
    pattern: /^Cannot run branch actions while a session is running\.$/,
    render: () => t("host.git.busy_branch_actions"),
  },
  {
    pattern: /^Cannot read git remotes while a session is running\.$/,
    render: () => t("host.git.busy_read_remotes"),
  },
  {
    pattern: /^Cannot run remote actions while a session is running\.$/,
    render: () => t("host.git.busy_remote_actions"),
  },
  {
    pattern: /^Cannot commit while a session is running\.$/,
    render: () => t("host.git.busy_commit"),
  },
  {
    pattern: /^Cannot unstage while a session is running\.$/,
    render: () => t("host.git.busy_unstage"),
  },
  {
    pattern: /^Cannot undo a commit while a session is running\.$/,
    render: () => t("host.git.busy_undo_commit"),
  },
  {
    pattern: /^Cannot create a worktree while a session is running\.$/,
    render: () => t("host.git.busy_create_worktree"),
  },
  {
    pattern: /^Cannot merge a worktree while a session is running\.$/,
    render: () => t("host.git.busy_merge_worktree"),
  },
  {
    pattern: /^Cannot remove a worktree while a session is running\.$/,
    render: () => t("host.git.busy_remove_worktree"),
  },
  {
    pattern: /^Committed ([^:\s]+): ([\s\S]+)$/,
    render: (m) =>
      t("host.messages.committed", { hash: m[1], subject: m[2] }),
  },
  {
    pattern: /^Could not run git worktree list\.$/,
    render: () => t("host.worktrees.list_failed"),
  },
  {
    pattern: /^Could not read worktree status\.$/,
    render: () => t("host.worktrees.read_status_failed"),
  },
  {
    pattern: /^The main worktree cannot be merged into itself\.$/,
    render: () => t("host.worktrees.main_cannot_merge_self"),
  },
  {
    pattern: /^Bare worktrees cannot be merged\.$/,
    render: () => t("host.worktrees.bare_cannot_merge"),
  },
  {
    pattern: /^Detached HEAD worktrees have no branch to merge\.$/,
    render: () => t("host.worktrees.detached_no_branch"),
  },
  {
    pattern: /^Worktree has uncommitted changes; commit or stash them first\.$/,
    render: () => t("host.worktrees.dirty_commit_stash"),
  },
  {
    pattern: /^Worktree status is unavailable\.$/,
    render: () => t("host.worktrees.status_unavailable"),
  },
  {
    pattern: /^Worktree has running sessions; stop them before merging\.$/,
    render: () => t("host.worktrees.running_sessions_merge"),
  },
  {
    pattern: /^The main worktree has uncommitted changes\.$/,
    render: () => t("host.worktrees.main_dirty"),
  },
  {
    pattern: /^The worktree branch is already checked out in the main worktree\.$/,
    render: () => t("host.worktrees.branch_checked_out_main"),
  },
  {
    pattern: /^The main worktree cannot be removed\.$/,
    render: () => t("host.worktrees.main_cannot_remove"),
  },
  {
    pattern: /^The current worktree cannot be removed\.$/,
    render: () => t("host.worktrees.current_cannot_remove"),
  },
  {
    pattern: /^The worktree is locked\.$/,
    render: () => t("host.worktrees.locked"),
  },
  {
    pattern: /^Worktree has running sessions; stop them before removing\.$/,
    render: () => t("host.worktrees.running_sessions_remove"),
  },
  {
    pattern: /^Worktree has uncommitted changes\.$/,
    render: () => t("host.worktrees.dirty"),
  },
  {
    pattern: /^Worktree cannot be merged\.$/,
    render: () => t("host.worktrees.cannot_merge"),
  },
  {
    pattern: /^Worktree cannot be removed\.$/,
    render: () => t("host.worktrees.cannot_remove"),
  },
  {
    pattern: /^Worktrees are unavailable\.$/,
    render: () => t("host.worktrees.unavailable"),
  },
  {
    pattern: /^A valid branch name is required\.$/,
    render: () => t("host.worktrees.valid_branch_required"),
  },
  {
    pattern: /^Worktree path must be outside the current repository\.$/,
    render: () => t("host.worktrees.path_outside_repository"),
  },
  {
    pattern: /^Worktree path already exists: ([\s\S]+)$/,
    render: (m) => t("host.worktrees.path_exists", { path: m[1] }),
  },
  {
    pattern: /^Worktree was created but was not listed\.$/,
    render: () => t("host.worktrees.created_not_listed"),
  },
  { pattern: /^Worktree not found\.$/, render: () => t("host.worktrees.not_found") },
  {
    pattern: /^Main worktree not found\.$/,
    render: () => t("host.worktrees.main_not_found"),
  },
  {
    pattern: /^Worktree branch is unavailable\.$/,
    render: () => t("host.worktrees.branch_unavailable"),
  },
  {
    pattern: /^Repository root is unavailable\.$/,
    render: () => t("host.worktrees.repository_root_unavailable"),
  },
  {
    pattern: /^Repository root has no parent directory\.$/,
    render: () => t("host.worktrees.repository_root_no_parent"),
  },
  {
    pattern: /^Merged ([\s\S]+) into the main worktree\.$/,
    render: (m) =>
      t("host.messages.worktree_merged_main", { branch: m[1] }),
  },
  {
    pattern: /^Merged ([\s\S]+) into ([\s\S]+)\.$/,
    render: (m) =>
      t("host.messages.worktree_merged", {
        branch: m[1],
        target: m[2],
      }),
  },
  {
    pattern: /^Removed stale worktree record ([\s\S]+)\.$/,
    render: (m) =>
      t("host.messages.worktree_removed_stale", { path: m[1] }),
  },
  {
    pattern: /^Removed worktree ([\s\S]+)\.$/,
    render: (m) => t("host.messages.worktree_removed", { path: m[1] }),
  },
  {
    pattern: /^Created worktree at ([\s\S]+)$/,
    render: (m) => t("host.messages.created_worktree", { path: m[1] }),
  },
  {
    pattern: /^failed to run git merge: ([\s\S]+)$/,
    render: (m) => t("host.worktrees.run_merge_failed", { error: m[1] }),
  },
  {
    pattern: /^([\s\S]+); resolve any conflicts in ([\s\S]+)$/,
    render: (m) =>
      t("host.worktrees.merge_conflicts", { error: m[1], path: m[2] }),
  },
  {
    pattern: /^No git remote is configured; PR status is unavailable\.$/,
    render: () => t("host.review.no_remote"),
  },
  {
    pattern: /^GitHub CLI \(gh\) is not installed; PR status is unavailable\.$/,
    render: () => t("host.review.gh_missing"),
  },
  {
    pattern: /^Could not run GitHub CLI \(gh\): ([\s\S]+)$/,
    render: (m) => t("host.review.gh_run_failed", { error: m[1] }),
  },
  {
    pattern: /^No pull request is associated with the current branch\.$/,
    render: () => t("host.review.no_pull_request"),
  },
  {
    pattern: /^PR status is unavailable: gh pr view failed$/,
    render: () => t("host.review.unavailable_gh_failed"),
  },
  {
    pattern: /^PR status is unavailable: ([\s\S]+)$/,
    render: (m) => t("host.review.unavailable", { reason: m[1] }),
  },
  {
    pattern: /^PR status has not been loaded\.$/,
    render: () => t("host.review.not_loaded"),
  },
  {
    pattern: /^Loading PR status\.\.\.$/,
    render: () => t("host.review.loading"),
  },
  { pattern: /^gh pr view failed$/, render: () => t("host.review.gh_failed") },
  {
    pattern: /^failed to open data directory: ([\s\S]+)$/,
    render: (m) => t("host.recovery.open_data_dir_failed", { error: m[1] }),
  },
  {
    pattern: /^failed to open data directory$/,
    render: () => t("host.recovery.open_data_dir_failed_plain"),
  },
  {
    pattern: /^Host data directory is not readable: ([\s\S]+)$/,
    render: (m) => t("host.recovery.data_dir_unreadable_reason", { path: m[1] }),
  },
  {
    pattern: /^Host data directory is unavailable$/,
    render: () => t("host.recovery.data_dir_unavailable"),
  },
  {
    pattern: /^Configuration file is damaged$/,
    render: () => t("host.recovery.config_damaged"),
  },
  {
    pattern: /^config\.json could not be parsed; a valid backup is available to restore\.$/,
    render: () => t("host.recovery.config_parse_backup_available"),
  },
  {
    pattern: /^config\.json could not be parsed and no valid backup is available\.$/,
    render: () => t("host.recovery.config_parse_no_backup"),
  },
  {
    pattern: /^Session context needs recovery$/,
    render: () => t("host.recovery.context_needs_recovery"),
  },
  {
    pattern: /^Interrupted sessions detected$/,
    render: () => t("host.recovery.interrupted_detected"),
  },
  {
    pattern: /^No valid config\.json backup is available\.$/,
    render: () => t("host.recovery.no_valid_config_backup"),
  },
  {
    pattern: /^Session metadata could not be scanned\.$/,
    render: () => t("host.recovery.session_metadata_unreadable"),
  },
  {
    pattern: /^Interrupted session history is preserved on disk; no earlier snapshot is stored\.$/,
    render: () => t("host.recovery.interrupted_history_preserved"),
  },
  {
    pattern: /^The damaged context has no valid last-good copy\.$/,
    render: () => t("host.recovery.damaged_context_no_fallback"),
  },
  {
    pattern: /^The damaged session context has no valid last-good copy\.$/,
    render: () => t("host.recovery.damaged_context_no_last_good"),
  },
  {
    pattern: /^No recovery is needed; a config backup is available\.$/,
    render: () => t("host.recovery.no_recovery_backup_available"),
  },
  {
    pattern: /^No backup has been recorded yet\.$/,
    render: () => t("host.recovery.no_backup_recorded"),
  },
  {
    pattern: /^No valid backup is available to restore\.$/,
    render: () => t("host.recovery.no_valid_backup"),
  },
  {
    pattern: /^Restored (\d+) file\(s\) from backup: ([\s\S]+); damaged config kept at ([\s\S]+)$/,
    render: (m) =>
      t("host.messages.restored_from_backup_with_copy", {
        count: m[1],
        files: m[2],
        path: m[3],
      }),
  },
  {
    pattern: /^Restored (\d+) file\(s\) from backup: ([\s\S]+)$/,
    render: (m) =>
      t("host.messages.restored_from_backup", {
        count: m[1],
        files: m[2],
      }),
  },
  {
    pattern: /^Reset config\.json to defaults\.$/,
    render: () => t("host.messages.reset_config_defaults"),
  },
  {
    pattern: /^Reset config\.json to defaults; previous configuration kept at ([\s\S]+)\.$/,
    render: (m) =>
      t("host.messages.reset_config_defaults_with_backup", { path: m[1] }),
  },
  {
    pattern: /^No recovery is needed\.$/,
    render: () => t("host.messages.no_recovery_needed"),
  },
  {
    pattern: /^Removed workspace ([\s\S]+)\.$/,
    render: (m) => t("host.messages.removed_workspace", { id: m[1] }),
  },
  {
    pattern: /^Select a workspace\.$/,
    render: () => t("host.messages.select_workspace"),
  },
  {
    pattern: /^That workspace no longer exists\.$/,
    render: () => t("host.messages.workspace_missing"),
  },
  {
    pattern: /^Type the workspace ID to confirm removal\.$/,
    render: () => t("host.messages.workspace_confirm_id"),
  },
  {
    pattern: /^This workspace is still owned by sessions \(including Trash\)\. Restore or remove them first\.$/,
    render: () => t("host.messages.workspace_referenced"),
  },
  {
    pattern: /^The destination already contains ([\s\S]+); nothing was overwritten\.$/,
    render: (m) =>
      t("host.messages.workspace_destination_conflict", { path: m[1] }),
  },
  {
    pattern: /^This workspace is shared with another conversation or Trash entry\. Copy it instead, so the other conversation keeps its files\.$/,
    render: () => t("host.messages.workspace_shared"),
  },
  {
    pattern: /^No conversation owns this workspace; copy or clean it up instead\.$/,
    render: () => t("host.messages.workspace_unowned"),
  },
  {
    pattern: /^Confirm moving the files; the old conversation stays in place\.$/,
    render: () => t("host.messages.workspace_move_confirm"),
  },
  {
    pattern: /^Choose a destination outside the workspace\.$/,
    render: () => t("host.messages.workspace_destination_inside"),
  },
  {
    pattern: /^Choose a project folder outside Dot Code's workspaces\.$/,
    render: () => t("host.messages.workspace_destination_workspaces"),
  },
  {
    pattern: /^The destination is not a project folder\.$/,
    render: () => t("host.messages.workspace_destination_not_folder"),
  },
  {
    pattern: /^The destination's parent folder does not exist\.$/,
    render: () => t("host.messages.workspace_destination_parent"),
  },
  {
    pattern: /^Choose an absolute destination path\.$/,
    render: () => t("host.messages.workspace_destination_absolute"),
  },
  {
    pattern: /^Choose a destination folder\.$/,
    render: () => t("host.messages.workspace_destination_required"),
  },
  {
    pattern: /^Choose copy or move\.$/,
    render: () => t("host.messages.workspace_mode"),
  },
  {
    pattern: /^could not read file: ([\s\S]+)$/,
    render: (m) => t("host.recovery.read_file_failed", { error: m[1] }),
  },
  {
    pattern: /^(\d+) session\(s\) stopped before their turn finished\. Their files and event history are preserved\.$/,
    render: (m) =>
      t("host.recovery.interrupted_sessions_detail", { count: m[1] }),
  },
  {
    pattern: /^([\s\S]+) stopped before the turn finished$/,
    render: (m) => t("host.recovery.session_stopped", { title: m[1] }),
  },
  {
    pattern: /^Backup$/,
    render: () => t("host.recovery.summary_backup"),
  },
  {
    pattern: /^Interrupted sessions$/,
    render: () => t("host.recovery.summary_interrupted_sessions"),
  },
  {
    pattern: /^Context fallbacks$/,
    render: () => t("host.recovery.summary_context_fallbacks"),
  },
  {
    pattern: /^(\d+) session context file\(s\) are damaged; (\d+) last-good copy\/copies are available\.$/,
    render: (m) =>
      t("host.recovery.context_damaged_with_fallbacks", {
        damaged: m[1],
        fallbacks: m[2],
      }),
  },
  {
    pattern: /^(\d+) session context file\(s\) are damaged and no last-good copy is available\.$/,
    render: (m) =>
      t("host.recovery.context_damaged_no_fallbacks", { damaged: m[1] }),
  },
  {
    pattern: /^Archived sessions are read-only\.$/,
    render: () => t("host.rewind.archived_read_only"),
  },
  {
    pattern: /^This session has no pre-turn context snapshot\.$/,
    render: () => t("host.rewind.no_context_snapshot"),
  },
  {
    pattern: /^Conflicting files need explicit overwrite confirmation\.$/,
    render: () => t("host.rewind.conflicting_files_need_confirmation"),
  },
  {
    pattern: /^This session is not in a Git repository\.$/,
    render: () => t("host.rewind.not_git_repository"),
  },
  {
    pattern: /^checkpoint not found: ([\s\S]+)$/,
    render: (m) => t("host.rewind.checkpoint_not_found", { id: m[1] }),
  },
  {
    pattern: /^This checkpoint has already been reverted\.$/,
    render: () => t("host.rewind.checkpoint_already_reverted"),
  },
  {
    pattern: /^This turn has already been reverted\.$/,
    render: () => t("host.rewind.turn_already_reverted"),
  },
  {
    pattern: /^turn (\d+) has no checkpoint$/,
    render: (m) => t("host.rewind.turn_no_checkpoint", { turn: m[1] }),
  },
  {
    pattern: /^turn (\d+) matches more than one checkpoint$/,
    render: (m) => t("host.rewind.turn_ambiguous", { turn: m[1] }),
  },
  {
    pattern: /^the recorded patch for step (\d+) is unavailable: ([\s\S]+)$/,
    render: (m) =>
      t("host.rewind.step_patch_unavailable", {
        step: m[1],
        error: m[2],
      }),
  },
  {
    pattern: /^the recorded patch for step (\d+) is empty or invalid$/,
    render: (m) => t("host.rewind.step_patch_empty", { step: m[1] }),
  },
  {
    pattern: /^a recorded patch for step (\d+) has no file path$/,
    render: (m) => t("host.rewind.step_patch_no_path", { step: m[1] }),
  },
  {
    pattern: /^the recorded patch for step (\d+) contains an unsafe path$/,
    render: (m) => t("host.rewind.step_patch_unsafe_path", { step: m[1] }),
  },
  {
    pattern: /^The context snapshot path is invalid\.$/,
    render: () => t("host.rewind.context_snapshot_path_invalid"),
  },
  {
    pattern: /^The context snapshot is unavailable: ([\s\S]+)$/,
    render: (m) =>
      t("host.rewind.context_snapshot_unavailable_detail", { error: m[1] }),
  },
  {
    pattern: /^The context snapshot is unavailable\.$/,
    render: () => t("host.rewind.context_snapshot_unavailable"),
  },
  {
    pattern: /^The context snapshot is unreadable: ([\s\S]+)$/,
    render: (m) =>
      t("host.rewind.context_snapshot_unreadable", { error: m[1] }),
  },
  {
    pattern: /^The context snapshot is invalid: ([\s\S]+)$/,
    render: (m) => t("host.rewind.context_snapshot_invalid", { error: m[1] }),
  },
  {
    pattern: /^The session directory is unavailable: ([\s\S]+)$/,
    render: (m) => t("host.rewind.session_directory_unavailable", { error: m[1] }),
  },
  {
    pattern: /^Failed to restore the context: ([\s\S]+)$/,
    render: (m) => t("host.rewind.restore_context_failed", { error: m[1] }),
  },
  {
    pattern: /^Failed to write the session event log: ([\s\S]+)$/,
    render: (m) => t("host.rewind.write_event_log_failed", { error: m[1] }),
  },
  {
    pattern: /^The rewind failed \(([\s\S]+)\) and rollback was incomplete \(([\s\S]+)\)\.$/,
    render: (m) =>
      t("host.rewind.rollback_incomplete", {
        error: localizeHostMessage(m[1]),
        problems: localizeRollbackProblems(m[2]),
      }),
  },
  {
    pattern: /^reverting failed \(([\s\S]+)\) and rollback was incomplete \(([\s\S]+)\)\.$/,
    render: (m) =>
      t("host.rewind.reverting_rollback_incomplete", {
        error: localizeHostMessage(m[1]),
        problems: localizeRollbackProblems(m[2]),
      }),
  },
  {
    pattern: /^The turn's edits will be removed from this file\.$/,
    render: () => t("host.rewind.detail_turn_edits_removed"),
  },
  {
    pattern: /^The file was created by the reverted turn and will be deleted\.$/,
    render: () => t("host.rewind.detail_created_by_turn_deleted"),
  },
  {
    pattern: /^This file already matches the state before the reverted turn; it stays untouched\.$/,
    render: () => t("host.rewind.detail_matches_before_turn"),
  },
  {
    pattern: /^Binary changes cannot be applied automatically; review the file first\.$/,
    render: () => t("host.rewind.detail_binary_manual_review"),
  },
  {
    pattern: /^Changes made after the checkpoint overlap the reverted range; confirm before applying\.$/,
    render: () => t("host.rewind.detail_after_checkpoint_overlap"),
  },
  {
    pattern: /^Binary patches cannot be applied automatically; review the file first\.$/,
    render: () => t("host.rewind.detail_binary_step"),
  },
  {
    pattern: /^The file was created by this step and will be deleted\.$/,
    render: () => t("host.rewind.detail_created_by_step_deleted"),
  },
  {
    pattern: /^The deleted file will be restored from the step patch\.$/,
    render: () => t("host.rewind.detail_deleted_file_restored"),
  },
  {
    pattern: /^The step's edits will be removed from this file\.$/,
    render: () => t("host.rewind.detail_step_edits_removed"),
  },
  {
    pattern: /^This file already matches the state before the step; it stays untouched\.$/,
    render: () => t("host.rewind.detail_matches_before_step"),
  },
  {
    pattern: /^Changes made after this step overlap the reverted range; confirm before applying\.$/,
    render: () => t("host.rewind.detail_after_step_overlap"),
  },
  {
    pattern: /^Every file already matches the pre-step state\.$/,
    render: () => t("host.rewind.detail_every_file_matches"),
  },
  {
    pattern: /^Refusing to rewind a symlink: ([\s\S]+)$/,
    render: (m) => t("host.rewind.symlink_refused", { path: m[1] }),
  },
  {
    pattern: /^Path is not a regular file: ([\s\S]+)$/,
    render: (m) => t("host.rewind.path_not_regular_file", { path: m[1] }),
  },
  {
    pattern: /^Stored baseline is a symlink: ([\s\S]+)$/,
    render: (m) => t("host.rewind.baseline_symlink", { path: m[1] }),
  },
  {
    pattern: /^Stored baseline is not a regular file: ([\s\S]+)$/,
    render: (m) => t("host.rewind.baseline_not_regular_file", { path: m[1] }),
  },
  {
    pattern: /^Failed to reverse ([\s\S]+?): ([\s\S]+)$/,
    render: (m) =>
      t("host.rewind.reverse_failed", { path: m[1], error: m[2] }),
  },
  {
    pattern: /^The recorded patch for ([\s\S]+) no longer applies\.$/,
    render: (m) => t("host.rewind.patch_no_longer_applies", { path: m[1] }),
  },
  {
    pattern: /^Binary changes cannot be applied automatically: ([\s\S]+)$/,
    render: (m) =>
      t("host.rewind.binary_changes_cannot_apply", { path: m[1] }),
  },
  {
    pattern: /^Cannot reconstruct the conflicting file ([\s\S]+?): ([\s\S]+)$/,
    render: (m) =>
      t("host.rewind.cannot_reconstruct_conflict", {
        path: m[1],
        error: m[2],
      }),
  },
  {
    pattern: /^Cannot safely reconstruct the conflicting file ([\s\S]+): its recorded changes span more than one turn, and the stored baseline only covers the latest turn\.$/,
    render: (m) =>
      t("host.rewind.unsafe_multi_turn_conflict", { path: m[1] }),
  },
  {
    pattern: /^Cannot safely reconstruct the conflicting file ([\s\S]+): the stored baseline predates a rewind and no longer matches the working tree\.$/,
    render: (m) =>
      t("host.rewind.unsafe_baseline_invalidated_conflict", { path: m[1] }),
  },
  {
    pattern: /^Cannot safely reconstruct the conflicting file ([\s\S]+): later turns refreshed the stored baseline after the turn that changed this file\.$/,
    render: (m) => t("host.rewind.unsafe_stale_baseline_conflict", { path: m[1] }),
  },
  {
    pattern: /^failed to overwrite ([\s\S]+?): ([\s\S]+)$/,
    render: (m) =>
      t("host.rewind.failed_overwrite_path", { path: m[1], error: m[2] }),
  },
  {
    pattern: /^failed to remove ([\s\S]+?): ([\s\S]+)$/,
    render: (m) =>
      t("host.rewind.failed_remove_path", { path: m[1], error: m[2] }),
  },
  {
    pattern: /^failed to restore ([\s\S]+?): ([\s\S]+)$/,
    render: (m) =>
      t("host.rewind.failed_restore_path", { path: m[1], error: m[2] }),
  },
  {
    pattern: /^failed to back up a working tree file: ([\s\S]+)$/,
    render: (m) => t("host.rewind.failed_back_up_worktree_file", { error: m[1] }),
  },
  {
    pattern: /^failed to copy a file for the simulation: ([\s\S]+)$/,
    render: (m) => t("host.rewind.failed_copy_simulation_file", { error: m[1] }),
  },
  {
    pattern: /^failed to create a temporary directory: ([\s\S]+)$/,
    render: (m) => t("host.rewind.failed_create_temp_dir", { error: m[1] }),
  },
  {
    pattern: /^failed to inspect a working tree file: ([\s\S]+)$/,
    render: (m) => t("host.rewind.failed_inspect_worktree_file", { error: m[1] }),
  },
  {
    pattern: /^failed to inspect the stored baseline: ([\s\S]+)$/,
    render: (m) => t("host.rewind.failed_inspect_baseline", { error: m[1] }),
  },
  {
    pattern: /^failed to prepare the backup directory: ([\s\S]+)$/,
    render: (m) => t("host.rewind.failed_prepare_backup_dir", { error: m[1] }),
  },
  {
    pattern: /^failed to prepare the overwrite directory: ([\s\S]+)$/,
    render: (m) => t("host.rewind.failed_prepare_overwrite_dir", { error: m[1] }),
  },
  {
    pattern: /^failed to prepare the patch directory: ([\s\S]+)$/,
    render: (m) => t("host.rewind.failed_prepare_patch_dir", { error: m[1] }),
  },
  {
    pattern: /^failed to prepare the rewind backup: ([\s\S]+)$/,
    render: (m) => t("host.rewind.failed_prepare_rewind_backup", { error: m[1] }),
  },
  {
    pattern: /^failed to prepare the simulation directory: ([\s\S]+)$/,
    render: (m) => t("host.rewind.failed_prepare_simulation_dir", { error: m[1] }),
  },
  {
    pattern: /^failed to prepare the working tree directory: ([\s\S]+)$/,
    render: (m) => t("host.rewind.failed_prepare_worktree_dir", { error: m[1] }),
  },
  {
    pattern: /^failed to read the current context: ([\s\S]+)$/,
    render: (m) => t("host.rewind.failed_read_current_context", { error: m[1] }),
  },
  {
    pattern: /^failed to replace the previous rewind backup: ([\s\S]+)$/,
    render: (m) => t("host.rewind.failed_replace_rewind_backup", { error: m[1] }),
  },
  {
    pattern: /^failed to store the rewind backup: ([\s\S]+)$/,
    render: (m) => t("host.rewind.failed_store_rewind_backup", { error: m[1] }),
  },
  {
    pattern: /^failed to write the rewind backup manifest: ([\s\S]+)$/,
    render: (m) => t("host.rewind.failed_write_backup_manifest", { error: m[1] }),
  },
  {
    pattern: /^failed to persist the rewind backup: ([\s\S]+)$/,
    render: (m) => t("host.rewind.failed_persist_rewind_backup", { error: m[1] }),
  },
  {
    pattern: /^failed to stage the stored baseline: ([\s\S]+)$/,
    render: (m) => t("host.rewind.failed_stage_baseline", { error: m[1] }),
  },
  {
    pattern: /^failed to read the rewind backup: ([\s\S]+)$/,
    render: (m) => t("host.rewind.failed_read_rewind_backup", { error: m[1] }),
  },
  {
    pattern: /^failed to write a temporary patch: ([\s\S]+)$/,
    render: (m) => t("host.rewind.failed_write_temp_patch", { error: m[1] }),
  },
  {
    pattern: /^failed to clear the rewind backup: ([\s\S]+)$/,
    render: (m) => t("host.rewind.failed_clear_rewind_backup", { error: m[1] }),
  },
  {
    pattern: /^no rewound files to put back$/,
    render: () => t("host.rewind.no_rewound_files"),
  },
  {
    pattern: /^invalid rewind backup: ([\s\S]+)$/,
    render: (m) => t("host.rewind.invalid_backup", { error: m[1] }),
  },
  {
    pattern: /^No overwritten files to restore\.$/,
    render: () => t("host.messages.no_overwritten_files"),
  },
  {
    pattern: /^rewind backup is unavailable: ([\s\S]+)$/,
    render: (m) => t("host.rewind.backup_unavailable", { error: m[1] }),
  },
  {
    pattern: /^rewind backup contains an unsafe path$/,
    render: () => t("host.rewind.backup_unsafe_path"),
  },
  {
    pattern: /^rewind backup for ([\s\S]+) is incomplete: ([\s\S]+)$/,
    render: (m) =>
      t("host.rewind.backup_incomplete", { path: m[1], error: m[2] }),
  },
  {
    pattern: /^Restored (\d+) file\(s\) from the rewind\.$/,
    render: (m) =>
      t("host.messages.restored_rewind_files", { count: m[1] }),
  },
  {
    pattern: /^no files specified$/,
    render: () => t("host.rewind.no_files_specified"),
  },
  {
    pattern: /^file path is empty$/,
    render: () => t("host.rewind.file_path_empty"),
  },
  {
    pattern: /^this session has no pending file changes$/,
    render: () => t("host.rewind.no_pending_file_changes"),
  },
  {
    pattern: /^no pending changes for ([\s\S]+)$/,
    render: (m) => t("host.rewind.no_pending_changes_for", { path: m[1] }),
  },
  {
    pattern: /^cannot revert ([\s\S]+): it has conflicting changes that need manual review$/,
    render: (m) =>
      t("host.rewind.cannot_revert_conflicts", { path: m[1] }),
  },
  {
    pattern: /^cannot revert ([\s\S]+): it already matches its saved state$/,
    render: (m) =>
      t("host.rewind.cannot_revert_matches_saved", { path: m[1] }),
  },
  {
    pattern: /^MCP server name is required$/,
    render: () => t("host.mcp.name_required"),
  },
  {
    pattern: /^MCP server name is invalid$/,
    render: () => t("host.mcp.name_invalid"),
  },
  {
    pattern: /^MCP server target is required$/,
    render: () => t("host.mcp.target_required"),
  },
  {
    pattern: /^MCP server URL must be a valid http:\/\/ or https:\/\/ URL$/,
    render: () => t("host.mcp.url_invalid"),
  },
  {
    pattern: /^MCP server command is invalid$/,
    render: () => t("host.mcp.command_invalid"),
  },
  {
    pattern: /^invalid environment variable name: ([\s\S]+)$/,
    render: (m) => t("host.mcp.env_name_invalid", { key: m[1] }),
  },
  {
    pattern: /^environment variable values cannot contain NUL bytes$/,
    render: () => t("host.mcp.env_value_nul"),
  },
  {
    pattern: /^MCP server ([\s\S]+) already exists$/,
    render: (m) => t("host.mcp.already_exists", { name: m[1] }),
  },
  {
    pattern: /^Added MCP server ([\s\S]+)\.$/,
    render: (m) => t("host.messages.mcp_server_added", { name: m[1] }),
  },
  {
    pattern: /^unknown MCP server ([\s\S]+)$/,
    render: (m) => t("host.mcp.unknown_server", { name: m[1] }),
  },
  {
    pattern: /^Removed MCP server ([\s\S]+)\.$/,
    render: (m) => t("host.messages.mcp_server_removed", { name: m[1] }),
  },
  {
    pattern: /^failed to write to MCP server: ([\s\S]+)$/,
    render: (m) => t("host.mcp.write_failed", { error: m[1] }),
  },
  {
    pattern: /^MCP server timed out after (\d+)s: ([\s\S]+)$/,
    render: (m) =>
      t("host.mcp.timed_out_detail", { seconds: m[1], detail: m[2] }),
  },
  {
    pattern: /^MCP server timed out after (\d+)s$/,
    render: (m) => t("host.mcp.timed_out", { seconds: m[1] }),
  },
  {
    pattern: /^MCP server exited before responding: ([\s\S]+)$/,
    render: (m) =>
      t("host.mcp.exited_before_responding_detail", { detail: m[1] }),
  },
  {
    pattern: /^MCP server exited before responding$/,
    render: () => t("host.mcp.exited_before_responding"),
  },
  {
    pattern: /^MCP server sent invalid JSON: ([\s\S]+)$/,
    render: (m) => t("host.mcp.invalid_json", { error: m[1] }),
  },
  {
    pattern: /^MCP server output error: ([\s\S]+)$/,
    render: (m) => t("host.mcp.output_error", { error: m[1] }),
  },
  {
    pattern: /^MCP error: unknown error$/,
    render: () => t("host.mcp.rpc_error_unknown"),
  },
  {
    pattern: /^MCP error: ([\s\S]+)$/,
    render: (m) => t("host.mcp.rpc_error", { message: m[1] }),
  },
  {
    pattern: /^failed to start MCP server ([\s\S]+?): ([\s\S]+)$/,
    render: (m) =>
      t("host.mcp.start_failed", { name: m[1], error: m[2] }),
  },
  {
    pattern: /^failed to open MCP server stdin$/,
    render: () => t("host.mcp.open_stdin_failed"),
  },
  {
    pattern: /^failed to open MCP server stdout$/,
    render: () => t("host.mcp.open_stdout_failed"),
  },
  {
    pattern: /^failed to open MCP server stderr$/,
    render: () => t("host.mcp.open_stderr_failed"),
  },
  {
    pattern: /^curl is not available to check HTTP MCP servers$/,
    render: () => t("host.mcp.curl_missing"),
  },
  {
    pattern: /^failed to run curl: ([\s\S]+)$/,
    render: (m) => t("host.mcp.curl_failed", { error: m[1] }),
  },
  {
    pattern: /^HTTP MCP server is unreachable \(curl exit (-?\d+)\)$/,
    render: (m) => t("host.mcp.unreachable_exit", { code: m[1] }),
  },
  {
    pattern: /^HTTP MCP server is unreachable: ([\s\S]+)$/,
    render: (m) => t("host.mcp.unreachable_detail", { detail: m[1] }),
  },
  {
    pattern: /^HTTP MCP server is unreachable$/,
    render: () => t("host.mcp.unreachable"),
  },
  {
    pattern: /^HTTP MCP server returned an invalid response$/,
    render: () => t("host.mcp.invalid_response"),
  },
  {
    pattern: /^HTTP MCP server returned an unsupported response$/,
    render: () => t("host.mcp.unsupported_response"),
  },
  {
    pattern: /^HTTP MCP server returned status (\d+): ([\s\S]+)$/,
    render: (m) =>
      t("host.mcp.status_detail", { status: m[1], detail: m[2] }),
  },
  {
    pattern: /^HTTP MCP server returned status (\d+)$/,
    render: (m) => t("host.mcp.status", { status: m[1] }),
  },
  {
    pattern: /^invalid JSON from HTTP MCP server: ([\s\S]+)$/,
    render: (m) => t("host.mcp.invalid_http_json", { error: m[1] }),
  },
  {
    pattern: /^Connected to ([\s\S]+) \((\d+) tools\)\.$/,
    render: (m) =>
      t("host.messages.mcp_connected", { name: m[1], count: m[2] }),
  },
  {
    pattern: /^invalid environment pairs JSON: ([\s\S]+)$/,
    render: (m) => t("host.mcp.env_pairs_json", { error: m[1] }),
  },
  {
    pattern: /^environment pair name must be a string$/,
    render: () => t("host.mcp.env_pair_name_string"),
  },
  {
    pattern: /^environment pair value must be a string$/,
    render: () => t("host.mcp.env_pair_value_string"),
  },
  {
    pattern: /^environment pair must be NAME=VALUE: ([\s\S]+)$/,
    render: (m) => t("host.mcp.env_pair_format", { value: m[1] }),
  },
  {
    pattern: /^environment pair name is required$/,
    render: () => t("host.mcp.env_pair_name_required"),
  },
  {
    pattern: /^environment pair value is required$/,
    render: () => t("host.mcp.env_pair_value_required"),
  },
  {
    pattern: /^environment pairs must be \[name, value\] entries$/,
    render: () => t("host.mcp.env_pairs_entries"),
  },
  {
    pattern: /^environment value for ([\s\S]+) must be a string$/,
    render: (m) => t("host.mcp.env_pair_named_value_string", { name: m[1] }),
  },
  {
    pattern: /^environment pairs must be a JSON array or object$/,
    render: () => t("host.mcp.env_pairs_container"),
  },
  {
    pattern: /^Permission for ([\s\S]+) set to (allow|ask|deny)\.$/,
    render: (m) =>
      t("host.messages.permission_set", {
        tool: m[1],
        effect: localizePermissionEffect(m[2]),
      }),
  },
  {
    pattern: /^Tool permissions are unavailable: ([\s\S]+)$/,
    render: (m) => t("host.permissions.unavailable", { error: m[1] }),
  },
  {
    pattern: /^unknown permission effect ([\s\S]+); expected allow, ask, or deny$/,
    render: (m) => t("host.permissions.unknown_effect", { other: m[1] }),
  },
  {
    pattern: /^unknown tool domain: ([\s\S]+)$/,
    render: (m) => t("host.permissions.unknown_tool", { tool: m[1] }),
  },
  { pattern: /^Read files$/, render: () => t("host.permissions.label_read") },
  { pattern: /^Edit files$/, render: () => t("host.permissions.label_edit") },
  { pattern: /^Network access$/, render: () => t("host.permissions.label_network") },
  { pattern: /^MCP tools$/, render: () => t("host.permissions.label_mcp") },
  {
    pattern: /^Reads run inside Bash and follow the Bash permission\.$/,
    render: () => t("host.permissions.locked_read"),
  },
  {
    pattern: /^Writes run inside Bash and follow the Bash permission\.$/,
    render: () => t("host.permissions.locked_edit"),
  },
  {
    pattern: /^Network commands run inside Bash and follow the Bash permission\.$/,
    render: () => t("host.permissions.locked_network"),
  },
  {
    pattern: /^MCP tools are not supported by this host\.$/,
    render: () => t("host.permissions.locked_mcp"),
  },
  {
    pattern: /^maximum cost must be a non-negative number$/,
    render: () => t("host.errors.max_cost_negative"),
  },
  {
    pattern: /^advanced settings must be a JSON object$/,
    render: () => t("host.errors.advanced_settings_object"),
  },
  {
    pattern: /^invalid shell environment policy: empty JSON string$/,
    render: () => t("host.settings.invalid_env_policy_empty"),
  },
  {
    pattern: /^invalid shell environment policy: ([\s\S]+)$/,
    render: (m) =>
      t("host.settings.invalid_env_policy", { error: m[1] }),
  },
  {
    pattern: /^shell environment inherit must be all, core, or none$/,
    render: () => t("host.settings.invalid_env_inherit"),
  },
  {
    pattern: /^shell environment exclude patterns cannot be empty$/,
    render: () => t("host.settings.empty_exclude_patterns"),
  },
  {
    pattern: /^shell environment include patterns cannot be empty$/,
    render: () => t("host.settings.empty_include_patterns"),
  },
  {
    pattern: /^invalid shell environment variable name: ([\s\S]+)$/,
    render: (m) =>
      t("host.settings.invalid_env_variable", { key: m[1] }),
  },
  {
    pattern: /^unbounded connection retries must be true or false$/,
    render: () => t("host.settings.unbounded_retries_boolean"),
  },
  {
    pattern: /^no default connection configured$/,
    render: () => t("host.settings.no_default_connection"),
  },
  {
    pattern: /^(bash timeout|request retries|stream retries|stream idle timeout|retry budget) must be a whole number$/,
    render: (m) =>
      t("host.settings.must_be_whole", {
        label: localizeSettingLabel(m[1]),
      }),
  },
  {
    pattern: /^(bash timeout|request retries|stream retries|stream idle timeout|retry budget) must be between (\d+) and (\d+)$/,
    render: (m) =>
      t("host.settings.must_be_between", {
        label: localizeSettingLabel(m[1]),
        min: m[2],
        max: m[3],
      }),
  },
  {
    pattern: /^(bash timeout|request retries|stream retries|stream idle timeout|retry budget) is out of range$/,
    render: (m) =>
      t("host.settings.out_of_range", {
        label: localizeSettingLabel(m[1]),
      }),
  },
  {
    pattern: /^folder is unavailable: ([\s\S]+?): ([\s\S]+)$/,
    render: (m) =>
      t("host.workspace_files.folder_unavailable", {
        path: m[1],
        error: m[2],
      }),
  },
  {
    pattern: /^folder path is not a directory$/,
    render: () => t("host.workspace_files.folder_path_not_dir"),
  },
  {
    pattern: /^folder is not browsable$/,
    render: () => t("host.workspace_files.folder_not_browsable"),
  },
  {
    pattern: /^Only No project workspaces can be moved to a project\.$/,
    render: () => t("host.workspace_files.promote_projectless_only"),
  },
  {
    pattern: /^Choose a destination outside the source\.$/,
    render: () => t("host.workspace_files.promote_outside_source"),
  },
  {
    pattern: /^This workspace is shared with another conversation or Trash entry\. Copy it instead, so the other conversation keeps its files\.$/,
    render: () => t("host.workspace_files.promote_shared_workspace"),
  },
  {
    pattern: /^This is a linked worktree\. Manage its location in Git instead\.$/,
    render: () => t("host.workspace_files.promote_linked_worktree"),
  },
  {
    pattern: /^Stop the current turn before changing workspace files\.$/,
    render: () => t("host.workspace_files.promote_stop_turn"),
  },
  {
    pattern: /^failed to move the workspace to ([\s\S]+)$/,
    render: (m) =>
      t("host.workspace_files.promote_move_failed", { path: m[1] }),
  },
  {
    pattern: /^Open in browser is available for HTML pages\.$/,
    render: () => t("host.workspace_files.browser_html_only"),
  },
  {
    pattern: /^This is a binary file or not UTF-8 text\.$/,
    render: () => t("host.workspace_files.invalid_text"),
  },
  {
    pattern: /^This file is too large to preview \(limit 2 MB\)\. Save a copy or open it with an app instead\.$/,
    render: () => t("host.workspace_files.file_too_large_preview"),
  },
  {
    pattern: /^Choose an absolute destination path\.$/,
    render: () => t("host.workspace_files.destination_absolute"),
  },
  {
    pattern: /^The destination already exists\. Choose a new name; nothing was overwritten\.$/,
    render: () => t("host.workspace_files.destination_exists"),
  },
  {
    pattern: /^The destination's parent folder does not exist\.$/,
    render: () => t("host.workspace_files.destination_parent_missing"),
  },
  {
    pattern: /^Choose a destination other than the file itself\.$/,
    render: () => t("host.workspace_files.destination_same"),
  },
  {
    pattern: /^failed to save a copy to ([\s\S]+?): ([\s\S]+)$/,
    render: (m) =>
      t("host.workspace_files.save_failed", { path: m[1], error: m[2] }),
  },
  {
    pattern: /^failed to save a copy to ([\s\S]+)$/,
    render: (m) =>
      t("host.workspace_files.save_failed_plain", { path: m[1] }),
  },
  {
    pattern: /^Saved a copy to ([\s\S]+)$/,
    render: (m) => t("host.messages.file_saved", { path: m[1] }),
  },
  {
    pattern: /^([\s\S]+) is not a directory$/,
    render: (m) =>
      t("host.workspace_files.not_directory", { path: m[1] }),
  },
  {
    pattern: /^path must be relative to the root$/,
    render: () => t("host.workspace_files.path_relative_required"),
  },
  {
    pattern: /^path not found: ([\s\S]+)$/,
    render: (m) => t("host.workspace_files.path_not_found", { error: m[1] }),
  },
  {
    pattern: /^path escapes the root$/,
    render: () => t("host.workspace_files.path_escapes"),
  },
  {
    pattern: /^could not read folder ([\s\S]+?): ([\s\S]+)$/,
    render: (m) =>
      t("host.workspace_files.read_folder_failed", {
        path: m[1],
        error: m[2],
      }),
  },
  {
    pattern: /^path is not a file$/,
    render: () => t("host.workspace_files.path_not_file"),
  },
  {
    pattern: /^([\s\S]+) is not a file$/,
    render: (m) => t("host.workspace_files.not_file", { path: m[1] }),
  },
  {
    pattern: /^attachment is unavailable: ([\s\S]+)$/,
    render: (m) =>
      t("host.workspace_files.attachment_unavailable", { error: m[1] }),
  },
  {
    pattern: /^choose an editor first$/,
    render: () => t("host.workspace_files.editor_required"),
  },
  {
    pattern: /^unsupported editor: ([\s\S]+)$/,
    render: (m) => t("host.workspace_files.unsupported_editor", { editor: m[1] }),
  },
  {
    pattern: /^unsupported file action: ([\s\S]+)$/,
    render: (m) =>
      t("host.workspace_files.unsupported_action", { action: m[1] }),
  },
  {
    pattern: /^could not launch ([\s\S]+?): ([\s\S]+)$/,
    render: (m) =>
      t("host.workspace_files.launch_failed", {
        binary: m[1],
        error: m[2],
      }),
  },
  {
    pattern: /^failed to (open in browser|open|reveal) ([\s\S]+?): ([\s\S]+)$/,
    render: (m) =>
      t("host.workspace_files.action_failed", {
        verb: localizeFileActionVerb(m[1]),
        path: m[2],
        error: m[3],
      }),
  },
  {
    pattern: /^failed to (open in browser|open|reveal) ([\s\S]+)$/,
    render: (m) =>
      t("host.workspace_files.action_failed_plain", {
        verb: localizeFileActionVerb(m[1]),
        path: m[2],
      }),
  },
  {
    pattern: /^Revealed ([\s\S]+)$/,
    render: (m) => t("host.messages.file_revealed", { path: m[1] }),
  },
  {
    pattern: /^Opened ([\s\S]+) in browser$/,
    render: (m) => t("host.messages.file_opened_browser", { path: m[1] }),
  },
  {
    pattern: /^Opened ([\s\S]+) in ([\s\S]+)$/,
    render: (m) =>
      t("host.messages.file_opened_editor", {
        path: m[1],
        binary: m[2],
      }),
  },
  {
    pattern: /^Opened ([\s\S]+)$/,
    render: (m) => t("host.messages.file_opened", { path: m[1] }),
  },
  {
    pattern: /^skill name may contain only letters, digits, and '-'$/,
    render: () => t("host.errors.skill_name_chars"),
  },
  {
    pattern: /^skill content is too large; limit 1 MB$/,
    render: () => t("host.errors.skill_content_too_large"),
  },
  { pattern: /^already exists$/, render: () => t("host.errors.skill_already_exists") },
  {
    pattern: /^Saved skill ([\s\S]+)\.$/,
    render: (m) => t("host.messages.saved_skill", { name: m[1] }),
  },
  {
    pattern: /^skill path is required$/,
    render: () => t("host.errors.skill_path_required"),
  },
  {
    pattern: /^skills directory is unavailable: ([\s\S]+)$/,
    render: (m) =>
      t("host.errors.skills_dir_unavailable", { error: m[1] }),
  },
  {
    pattern: /^skill not found: ([\s\S]+)$/,
    render: (m) => t("host.errors.skill_not_found", { error: m[1] }),
  },
  {
    pattern: /^skill path is outside the user skills directory$/,
    render: () => t("host.errors.skill_path_outside"),
  },
  {
    pattern: /^invalid skill path$/,
    render: () => t("host.errors.invalid_skill_path"),
  },
  {
    pattern: /^path is not a skill file$/,
    render: () => t("host.errors.not_skill_file"),
  },
  {
    pattern: /^Removed skill ([\s\S]+)\.$/,
    render: (m) => t("host.messages.removed_skill", { slug: m[1] }),
  },
  {
    pattern: /^workspace directories cannot be added as projects$/,
    render: () => t("host.errors.workspace_directories_not_projects"),
  },
  {
    pattern: /^invalid package\.json: ([\s\S]+)$/,
    render: (m) => t("host.errors.invalid_package_json", { error: m[1] }),
  },
  {
    pattern: /^too many project scripts; limit 30$/,
    render: () => t("host.errors.too_many_project_scripts"),
  },
  {
    pattern: /^script name is required$/,
    render: () => t("host.errors.script_name_required"),
  },
  {
    pattern: /^script name is invalid$/,
    render: () => t("host.errors.script_name_invalid"),
  },
  {
    pattern: /^script command is required for ([\s\S]+)$/,
    render: (m) =>
      t("host.errors.script_command_required", { name: m[1] }),
  },
  {
    pattern: /^script command is invalid for ([\s\S]+)$/,
    render: (m) =>
      t("host.errors.script_command_invalid", { name: m[1] }),
  },
  {
    pattern: /^invalid connection JSON: ([\s\S]+)$/,
    render: (m) =>
      t("host.errors.invalid_connection_json", { error: m[1] }),
  },
  {
    pattern: /^invalid advanced settings JSON: ([\s\S]+)$/,
    render: (m) =>
      t("host.errors.invalid_advanced_settings_json", { error: m[1] }),
  },
  {
    pattern: /^invalid project scripts JSON: ([\s\S]+)$/,
    render: (m) =>
      t("host.errors.invalid_project_scripts_json", { error: m[1] }),
  },
  {
    pattern: /^project scripts must be an array or an object with items$/,
    render: () => t("host.errors.project_scripts_array_or_object"),
  },
  {
    pattern: /^project scripts must be an array$/,
    render: () => t("host.errors.project_scripts_array"),
  },
  {
    pattern: /^invalid project script: ([\s\S]+)$/,
    render: (m) =>
      t("host.errors.invalid_project_script", { error: m[1] }),
  },
  { pattern: /^invalid trash id$/, render: () => t("host.errors.invalid_trash_id") },
  {
    pattern: /^trash entry is unreadable: ([\s\S]+)$/,
    render: (m) => t("host.errors.trash_entry_unreadable", { id: m[1] }),
  },
  {
    pattern: /^multiple trash entries match session ([\s\S]+)$/,
    render: (m) => t("host.errors.trash_multiple_matches", { id: m[1] }),
  },
  {
    pattern: /^a session with id ([\s\S]+) already exists; purge or rename it before restoring$/,
    render: (m) =>
      t("host.errors.trash_restore_conflict", { id: m[1] }),
  },
  { pattern: /^invalid trash entry$/, render: () => t("host.errors.invalid_trash_entry") },
  {
    pattern: /^cannot read last valid context: ([\s\S]+)$/,
    render: (m) =>
      t("host.errors.read_last_valid_context_failed", { error: m[1] }),
  },
  {
    pattern: /^cannot read an entry in ([\s\S]+?): ([\s\S]+)$/,
    render: (m) =>
      t("host.errors.read_entry_failed", { path: m[1], error: m[2] }),
  },
  {
    pattern: /^cannot read ([\s\S]+?): ([\s\S]+)$/,
    render: (m) =>
      t("host.errors.read_path_failed", { path: m[1], error: m[2] }),
  },
  {
    pattern: /^cannot inspect ([\s\S]+?): ([\s\S]+)$/,
    render: (m) =>
      t("host.errors.inspect_path_failed", { path: m[1], error: m[2] }),
  },
  {
    pattern: /^cannot copy ([\s\S]+?) to ([\s\S]+?): ([\s\S]+)$/,
    render: (m) =>
      t("host.errors.copy_path_failed", {
        path: m[1],
        target: m[2],
        error: m[3],
      }),
  },
  {
    pattern: /^context edit rejected: ([\s\S]+); restored last valid context$/,
    render: (m) =>
      t("host.errors.context_edit_rejected_restored", { error: m[1] }),
  },
  {
    pattern: /^context edit rejected: ([\s\S]+); no valid fallback: ([\s\S]+)$/,
    render: (m) =>
      t("host.errors.context_edit_rejected_no_fallback", {
        error: m[1],
        fallback: m[2],
      }),
  },
  {
    pattern: /^turn must be at least 1$/,
    render: () => t("host.errors.turn_min"),
  },
  {
    pattern: /^turn (\d+) not found in session ([\s\S]+)$/,
    render: (m) =>
      t("host.errors.turn_not_found_in_session", {
        turn: m[1],
        id: m[2],
      }),
  },
  {
    pattern: /^turn (\d+) not found in session$/,
    render: (m) => t("host.errors.turn_not_found", { turn: m[1] }),
  },
  {
    pattern: /^turn (\d+) has no conversation text to suggest from$/,
    render: (m) =>
      t("host.errors.turn_no_conversation_text", { turn: m[1] }),
  },
  {
    pattern: /^the session context is unavailable$/,
    render: () => t("host.errors.session_context_unavailable"),
  },
  {
    pattern: /^failed to copy session outputs: ([\s\S]+)$/,
    render: (m) =>
      t("host.errors.copy_session_outputs_failed", { error: m[1] }),
  },
  {
    pattern: /^failed to copy session changes: ([\s\S]+)$/,
    render: (m) =>
      t("host.errors.copy_session_changes_failed", { error: m[1] }),
  },
  {
    pattern: /^failed to copy checkpoint context ([\s\S]+?): ([\s\S]+)$/,
    render: (m) =>
      t("host.errors.copy_checkpoint_context_failed", {
        path: m[1],
        error: m[2],
      }),
  },
  {
    pattern: /^failed to write branch context: ([\s\S]+)$/,
    render: (m) =>
      t("host.errors.write_branch_context_failed", { error: m[1] }),
  },
  {
    pattern: /^working directory is unavailable: ([\s\S]+)$/,
    render: (m) =>
      t("host.errors.working_directory_unavailable", { path: m[1] }),
  },
  {
    pattern: /^shell command is empty$/,
    render: () => t("host.errors.shell_command_empty"),
  },
  {
    pattern: /^session is running; wait for the current turn to finish before sharing this command$/,
    render: () => t("host.errors.shell_session_running"),
  },
  {
    pattern: /^failed to run shell command: ([\s\S]+)$/,
    render: (m) => t("host.errors.shell_command_failed", { error: m[1] }),
  },
  {
    pattern: /^Wait for the current turn to finish before sharing this shell command\.$/,
    render: () => t("host.errors.shell_wait_before_share"),
  },
  {
    pattern: /^no model selected for this session$/,
    render: () => t("host.errors.no_model_for_session"),
  },
  {
    pattern: /^failed to suggest a next message: ([\s\S]+)$/,
    render: (m) => t("host.errors.suggestion_failed", { error: m[1] }),
  },
  {
    pattern: /^the model returned an empty suggestion$/,
    render: () => t("host.errors.suggestion_empty"),
  },
  {
    pattern: /^Advanced settings saved\.$/,
    render: () => t("host.messages.advanced_settings_saved"),
  },
  {
    pattern: /^Reasoning effort set to ([\s\S]+?) for new sessions on ([\s\S]+)\.$/,
    render: (m) =>
      t("host.messages.reasoning_effort_set_new", {
        value: m[1],
        name: m[2],
      }),
  },
  {
    pattern: /^Reasoning effort cleared for new sessions on ([\s\S]+)\.$/,
    render: (m) =>
      t("host.messages.reasoning_effort_cleared_new", { name: m[1] }),
  },
  {
    pattern: /^Progress updates enabled\.$/,
    render: () => t("host.messages.progress_updates_enabled"),
  },
  {
    pattern: /^Progress updates disabled\.$/,
    render: () => t("host.messages.progress_updates_disabled"),
  },
  {
    pattern: /^cannot change reasoning effort while a run is active$/,
    render: () => t("host.errors.reasoning_effort_running"),
  },
  {
    pattern: /^Reasoning effort set to ([\s\S]+?) for this session\.$/,
    render: (m) =>
      t("host.messages.reasoning_effort_set_session", { value: m[1] }),
  },
  {
    pattern: /^Reasoning effort cleared for this session\.$/,
    render: () => t("host.messages.reasoning_effort_cleared_session"),
  },
  {
    pattern: /^Progress updates enabled for this session\.$/,
    render: () => t("host.messages.progress_updates_enabled_session"),
  },
  {
    pattern: /^Progress updates disabled for this session\.$/,
    render: () => t("host.messages.progress_updates_disabled_session"),
  },
  {
    pattern: /^Session progress update override cleared\.$/,
    render: () => t("host.messages.progress_updates_override_cleared"),
  },
  {
    pattern: /^Exported diagnostics to ([\s\S]+)$/,
    render: (m) => t("host.messages.diagnostics_exported", { path: m[1] }),
  },
  {
    pattern: /^Close this conversation's integrated terminals before deleting it\.$/,
    render: () => t("host.terminal.close_before_delete"),
  },
  {
    pattern: /^the editor action is only available for the working folder$/,
    render: () => t("host.errors.editor_only_working_folder"),
  },
  {
    pattern: /^unsupported export format: ([\s\S]+)$/,
    render: (m) => t("host.errors.unsupported_export_format", { format: m[1] }),
  },
  {
    pattern: /^could not write ([\s\S]+?): ([\s\S]+)$/,
    render: (m) =>
      t("host.errors.could_not_write", { path: m[1], error: m[2] }),
  },
  {
    pattern: /^destination has no file name$/,
    render: () => t("host.errors.destination_no_filename"),
  },
  {
    pattern: /^Select a project before using this action\.$/,
    render: () => t("host.errors.select_project_before_action"),
  },
  {
    pattern: /^select a project or session before browsing files$/,
    render: () => t("host.errors.select_project_or_session_browse"),
  },
  {
    pattern: /^select a session before browsing session files$/,
    render: () => t("host.errors.select_session_browse"),
  },
  {
    pattern: /^unknown file root: ([\s\S]+)$/,
    render: (m) => t("host.errors.unknown_file_root", { root: m[1] }),
  },
  {
    pattern: /^Session not found\.$/,
    render: () => t("host.errors.session_not_found_plain"),
  },
  {
    pattern: /^Terminal working directory does not exist\.$/,
    render: () => t("host.errors.terminal_working_dir_missing"),
  },
  {
    pattern: /^No project is selected\.$/,
    render: () => t("host.errors.no_project_selected"),
  },
  {
    pattern: /^Reverted (\d+) file\(s\)\.$/,
    render: (m) => t("host.messages.reverted_files", { count: m[1] }),
  },
  {
    pattern: /^No active session\.$/,
    render: () => t("host.usage.no_active_session"),
  },
  {
    pattern: /^No turn has been recorded in this session\.$/,
    render: () => t("host.usage.no_turn_recorded"),
  },
  {
    pattern: /^The last turn did not finish\.$/,
    render: () => t("host.usage.last_turn_unfinished"),
  },
  {
    pattern: /^Session recaps are not generated by this host\.$/,
    render: () => t("host.usage.recap_unavailable"),
  },
  {
    pattern: /^The local cost cap does not reset automatically\.$/,
    render: () => t("host.usage.local_cost_cap_no_reset"),
  },
  {
    pattern: /^Local cost cap \$(\d+(?:\.\d+)?); spent \$(\d+(?:\.\d+)?)\.$/,
    render: (m) =>
      t("host.usage.local_cost_cap", { limit: m[1], used: m[2] }),
  },
  {
    pattern: /^Provider quota and reset times are unavailable; no local cost cap is configured\.$/,
    render: () => t("host.usage.quota_unavailable_no_cap"),
  },
  {
    pattern: /^Provider quota and reset times are unavailable on this host\.$/,
    render: () => t("host.usage.quota_unavailable"),
  },
  {
    pattern: /^Automatic resume requires a provider reset time, which this host does not expose\.$/,
    render: () => t("host.usage.auto_resume_requires_reset"),
  },
  {
    pattern: /^No release highlights are installed for this host\.$/,
    render: () => t("host.highlights.not_installed"),
  },
  {
    pattern: /^Release highlights could not be read: ([\s\S]+)$/,
    render: (m) => t("host.highlights.read_failed", { error: m[1] }),
  },
  {
    pattern: /^Release highlights are invalid JSON: ([\s\S]+)$/,
    render: (m) => t("host.highlights.invalid_json", { error: m[1] }),
  },
  {
    pattern: /^No release highlights are published for v([\s\S]+)\.$/,
    render: (m) => t("host.highlights.not_published", { version: m[1] }),
  },
  {
    pattern: /^Release version is required\.$/,
    render: () => t("host.highlights.version_required"),
  },
  {
    pattern: /^Cross-session read state is unavailable: ([\s\S]+)$/,
    render: (m) =>
      t("host.inbox.read_state_unavailable", { error: m[1] }),
  },
  {
    pattern: /^Session list is unavailable: ([\s\S]+)$/,
    render: (m) => t("host.inbox.session_list_unavailable", { error: m[1] }),
  },
  {
    pattern: /^The session stopped before the turn finished\.$/,
    render: () => t("host.inbox.session_stopped"),
  },
  {
    pattern: /^Approval needed: ([\s\S]+)$/,
    render: (m) =>
      t("host.inbox.approval_needed", {
        title: localizeHostMessage(m[1]),
      }),
  },
  {
    pattern: /^Question: ([\s\S]+)$/,
    render: (m) => t("host.inbox.question", { title: m[1] }),
  },
  {
    pattern: /^Session$/,
    render: () => t("host.inbox.sender_session"),
  },
  {
    pattern: /^Integrated terminals currently require macOS or Linux\.$/,
    render: () => t("host.terminal.platform"),
  },
  {
    pattern: /^Terminal has exited\.$/,
    render: () => t("host.terminal.exited"),
  },
  {
    pattern: /^Terminal input is blocked; try again\.$/,
    render: () => t("host.terminal.input_blocked"),
  },
  {
    pattern: /^Terminal is no longer available\.$/,
    render: () => t("host.terminal.no_longer_available"),
  },
  {
    pattern: /^Failed to configure terminal: ([\s\S]+)$/,
    render: (m) => t("host.terminal.configure_failed", { error: m[1] }),
  },
  {
    pattern: /^Failed to create terminal: ([\s\S]+)$/,
    render: (m) => t("host.terminal.create_failed", { error: m[1] }),
  },
  {
    pattern: /^Failed to start terminal: ([\s\S]+)$/,
    render: (m) => t("host.terminal.start_failed", { error: m[1] }),
  },
  {
    pattern: /^Failed to start terminal reader: ([\s\S]+)$/,
    render: (m) => t("host.terminal.reader_failed", { error: m[1] }),
  },
  {
    pattern: /^Too many integrated terminals are open\.$/,
    render: () => t("host.terminal.too_many"),
  },
  {
    pattern: /^Terminal command is too long\.$/,
    render: () => t("host.terminal.command_too_long"),
  },
  {
    pattern: /^Terminal not found\.$/,
    render: () => t("host.terminal.not_found"),
  },
  {
    pattern: /^Terminal input exceeds 65536 bytes\.$/,
    render: () => t("host.terminal.input_too_large"),
  },
  {
    pattern: /^failed to run git$/,
    render: () => t("host.git.run_failed_plain"),
  },
  {
    pattern: /^--fork requires -c or --resume$/,
    render: () => t("host.errors.fork_requires_selection"),
  },
  {
    pattern: /^unknown provider ([\s\S]+); use openai-responses, anthropic, or openai-chat$/,
    render: (m) => t("host.errors.unknown_provider", { provider: m[1] }),
  },
  {
    pattern: /^unknown approval policy ([\s\S]+); expected allow_all, dangerous, or ask$/,
    render: (m) => t("host.errors.unknown_approval_policy", { policy: m[1] }),
  },
  {
    pattern: /^Moved session ([\s\S]+) to trash$/,
    render: (m) => t("host.messages.moved_session_to_trash", { id: m[1] }),
  },
  {
    pattern: /^invalid request: ([\s\S]+)$/,
    render: (m) => t("host.errors.invalid_request", { error: m[1] }),
  },
  {
    pattern: /^invalid argument (\d+): ([\s\S]+)$/,
    render: (m) =>
      t("host.errors.invalid_argument", { index: m[1], error: m[2] }),
  },
  {
    pattern: /^unknown preference: ([\s\S]+)$/,
    render: (m) => t("host.errors.unknown_preference", { key: m[1] }),
  },
  {
    pattern: /^unknown method: ([\s\S]+)$/,
    render: (m) => t("host.errors.unknown_method", { method: m[1] }),
  },
  {
    pattern: /^server already running$/,
    render: () => t("host.errors.server_already_running"),
  },
  {
    pattern: /^timed out waiting for the dot-code server$/,
    render: () => t("host.errors.server_start_timeout"),
  },
  {
    pattern: /^server closed the connection$/,
    render: () => t("host.errors.server_connection_closed"),
  },
  {
    pattern: /^server request failed$/,
    render: () => t("host.errors.server_request_failed"),
  },
  {
    pattern: /^server closed the subscription$/,
    render: () => t("host.errors.server_subscription_closed"),
  },
  {
    pattern: /^cannot create ([\s\S]+?): ([\s\S]+)$/,
    render: (m) =>
      t("host.errors.cannot_create_path", { path: m[1], error: m[2] }),
  },
  {
    pattern: /^cannot open server lock: ([\s\S]+)$/,
    render: (m) => t("host.errors.cannot_open_server_lock", { error: m[1] }),
  },
  {
    pattern: /^cannot bind ([\s\S]+?): ([\s\S]+)$/,
    render: (m) => t("host.errors.cannot_bind_socket", { socket: m[1], error: m[2] }),
  },
  {
    pattern: /^cannot secure ([\s\S]+?): ([\s\S]+)$/,
    render: (m) => t("host.errors.cannot_secure_socket", { socket: m[1], error: m[2] }),
  },
  {
    pattern: /^cannot start dot-code server: ([\s\S]+)$/,
    render: (m) => t("host.errors.cannot_start_server", { error: m[1] }),
  },
];

export function localizeHostMessage(
  value: string | null | undefined,
  fallback?: string,
): string {
  if (value === null || value === undefined || value.length === 0) {
    return fallback ?? "";
  }
  for (const rule of RULES) {
    const match = rule.pattern.exec(value);
    if (match) {
      return rule.render(match);
    }
  }
  const credential = localizeCredential(value);
  if (credential !== value) {
    return credential;
  }
  return (
    localizeGuidance(value) ??
    fallback ??
    value
  );
}

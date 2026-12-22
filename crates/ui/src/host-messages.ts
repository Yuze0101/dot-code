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
  return value;
}

type MessageRule = {
  pattern: RegExp;
  render: (match: RegExpExecArray) => string;
};

const RULES: MessageRule[] = [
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
    pattern: /^(.+) uses OAuth; sign in instead of saving an API key$/,
    render: (m) => t("host.errors.oauth_connection", { service: m[1] }),
  },
  {
    pattern: /^unknown connection or profile: (.+)$/,
    render: (m) => t("host.errors.unknown_connection_profile", { name: m[1] }),
  },
  {
    pattern: /^unknown connection (.+)$/,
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

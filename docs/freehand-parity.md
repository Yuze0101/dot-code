# FreeHand behavioral parity

Reference: `microsoft/FreeHand` `main` (`v0.1.6`, commit `e4bfb39`),
`src/freehand/runtime/agent.py`, `compaction.py`, `progress.py`, and
`providers.py`.

Dot Code keeps its own native architecture: one Bash tool, one canonical
Responses-format context file managed by the model, transparent per-session
storage, and no FreeHand file, environment, or CLI compatibility.

## P0 — done

### 1. Refusal and incomplete handling — done

- Incomplete responses (`response.incomplete`, Anthropic
  `stop_reason=max_tokens` or `model_context_window_exceeded`, Chat
  `finish_reason=length`) keep their partial content and append a harness
  truncation note. The model continues with another call instead of ending
  the turn as complete.
- Refusals (Responses refusal parts, Anthropic `stop_reason=refusal`, Chat
  refusal/content filter) discard the whole turn without writing it to the
  context, are not retried, emit a visible `refused by safety classifier`
  note, and finish with status `refused` and that reply.
- Tests: `incomplete_response_keeps_partial_text_and_appends_truncation_note`,
  `anthropic_and_chat_length_stops_save_partial_and_note_truncation`,
  `refusal_discards_the_turn_and_finishes_with_refused_status`,
  `anthropic_refusal_stop_reason_discards_the_turn` in
  `crates/host/tests/flow.rs`.

### 2. Retry and stream-break alignment — done

- Request retries and stream retries are separate budgets. Defaults are 4
  request retries and 5 stream retries, configurable on a connection.
- The read timeout is an idle timeout (default 300 seconds). Data resets it;
  a silent stream reconnects after the idle timeout, while a stream that only
  sends keepalives, comments, or blank lines is allowed four idle cycles
  before the harness disconnects and reconnects.
- Network/stream breaks, premature EOF, retryable HTTP statuses (5xx, 429,
  408, 409, 425), and retryable stream failures reconnect. Backoff respects
  `Retry-After` (seconds or fractional seconds) and JSON retry-after fields;
  otherwise it uses exponential backoff.
- HTTP 400, context overflow, and rejected edits are not retried. HTTP 400
  unpaired-tool errors use the repair-once path in item 4.
- Tests: `stream_resumes_after_idle_gap_without_reconnecting`,
  `keepalive_only_stream_reconnects`, `stream_break_and_idle_timeout_reconnect`,
  `retry_after_controls_request_backoff_and_400_is_not_retried`,
  `request_and_stream_retry_budgets_are_separate` in
  `crates/host/tests/flow.rs`.

### 3. Context window and compaction fallback — done

- The model catalog and `ModelInfo` expose `context_window`; built-in models
  have catalog values and `/models` responses may supply
  `context_window`/`context_length`/`max_context_window`. A connection can
  override it with `context_window`.
- The agent records the provider's `input_tokens` as its last context size.
  Harness status notes show `context X / Y tokens` when the window is known,
  and `UsageUpdated` carries the window to the UI (`CTX X / Y`).
- On overflow, either from the pre-request estimate or an API context-overflow
  error, one last-resort summary replacement keeps the original task, a
  summary, and recent complete messages. If summarization fails or still does
  not fit, the original history is restored and the turn ends with an
  explicit `context_full` error; no turn or history is silently dropped.
- This fallback runs only at overflow. Normal turns remain fully
  model-managed and do not receive automatic summaries or hidden memory.
- Tests: `context_window_catalog_and_status_line_use_provider_input_tokens`,
  `over_window_session_compacts_with_summary_and_continues`,
  `overflow_400_compacts_and_continues`,
  `failed_summary_returns_context_full_and_preserves_original_context` in
  `crates/host/tests/flow.rs`; catalog and compaction unit tests in
  `crates/host/src/catalog.rs` and `crates/core/src/compaction.rs`; UI coverage
  in `crates/ui/App.test.tsx` and `crates/ui/ext/dot-code-native/src/model.rs`.

### 4. Transcript edit rejection and 400 unpaired fix — done

- When context reload validation fails, the harness keeps the in-memory
  last-good context, writes it back to `context.json` and the last-good copy
  before the next model call, and records a single rejection note.
- When an API 400 matches unpaired tool calls (the FreeHand `UNPAIRED`
  patterns), the harness calls `repair_open_calls` once, adds interrupted
  tool results and a note, saves, and retries once. A second unpaired error is
  returned instead of looping.
- Tests: `corrupt_context_reports_one_rejection_note_and_restores_last_good`,
  `unpaired_tool_error_repairs_and_retries_once` in
  `crates/host/tests/flow.rs`.

## P1 — done

### 5. Bash tool descriptions — done

- Interactive runs (`RunOptions::interactive`, used by the NSH app) add a
  required `description` string to the bash schema; headless CLI runs omit it.
  The schema asks for a concise, active-voice description of what the command
  does without echoing the command, flags, or paths.
- A missing or blank description is rejected before execution and returned to
  the model as a tool call rejection naming the missing argument.
- `Event::ToolStarted` and `Event::ToolFinished` carry `description` (serde
  default for older logs). The UI tool card renders the description as its
  first line and shows the raw command subdued.
- Tests: `interactive_bash_calls_require_and_report_description` in
  `crates/host/tests/flow.rs`; schema and prompt unit tests in
  `crates/core/src/prompt.rs`; UI and TUI coverage in
  `crates/ui/App.test.tsx` and `crates/ui/.e2e/Acceptance.test.tsx`.

### 6. Progress updates and silence reminders — done

- Interactive runs default `progress_updates` to true; host config can
  override it. The system prompt gains the progress section: state one sentence
  before the first tool call, then give short updates at findings, direction
  changes, and blockers.
- Before the next model call, the harness appends a reminder after five
  consecutive responses without visible assistant text or 60 seconds without
  visible text. Reminders re-arm from the reminder and stop at three per
  uninterrupted silence streak. Tool output and reasoning do not count as
  visible updates; assistant text resets the budget.
- Tests: `progress_reminders_follow_silent_tool_calls_and_stop_at_three` and
  `progress_updates_are_off_by_default_in_headless_runs` and
  `progress_updates_can_be_disabled_for_interactive_runs` in
  `crates/host/tests/flow.rs`; reminder timing and reset unit tests in
  `crates/core/src/progress.rs`.

### 7. max_cost_usd budget — done

- Top-level `max_cost_usd` in host config. Before every model request,
  including compaction's summary request, the agent checks accumulated session
  cost and ends the turn with `status=stopped_max_cost`, a visible note, and no
  new request once the limit is reached.
- Unknown model pricing cannot enforce a budget: with `max_cost_usd` set and
  no price for the model, the turn stops with `stopped_max_cost` and explains
  that pricing is unknown.
- Tests: `max_cost_usd_stops_before_model_calls_once_reached` and
  `max_cost_usd_requires_known_pricing` in `crates/host/tests/flow.rs`.

### 8. Shell environment — done

- Bash subprocesses always receive `DOT_CODE_SESSION` with the session id.
  Host config accepts `shell_environment_policy` with `inherit`
  (`all`/`core`/`none`), `ignore_default_excludes`, `exclude`, `include_only`
  (alias `include`), and `set`, using case-insensitive `*`/`?` globs in
  FreeHand's order.
- By default variables matching `*KEY*`, `*SECRET*`, or `*TOKEN*` are removed
  from the child environment; `ignore_default_excludes: true` restores them.
- Tests: filtering unit tests in `crates/core/src/shellenv.rs`,
  `bash_receives_session_id_and_applies_shell_environment_policy` in
  `crates/host/tests/flow.rs`, and
  `bash_environment_defaults_exclude_secrets_and_honor_policy` in
  `crates/cli/tests/cli.rs`.

## P2

### 1. Image attachments — done

Reference: `microsoft/FreeHand` `main` (`v0.1.6`, commit `e4bfb39`),
`src/freehand/attachments.py`, `runtime/imagefiles.py`,
`runtime/providers.py`, `runtime/agent.py`, and the web/TUI attachment
flows.

- Canonical context supports Responses `input_image` content parts in user
  messages (base64 `data:image/{png,jpeg,gif,webp};base64,...` or `http(s)`
  URLs). Validation recognizes these blocks, preserves last-good recovery
  when an edit is invalid, excludes base64 bytes from the token estimate
  (counting each image as roughly 1,500 tokens), and enforces at most 8
  images and 20 MB per image per session.
- Local preparation reads at most 20 MB, sniffs PNG/JPEG/GIF/WEBP by
  signature, keeps fitting images byte-for-byte, transposes EXIF
  orientation when decoding, rejects images above 40 MP, limits the long
  edge to 4096 px, and re-encodes JPEG (quality 90) or PNG in a bounded
  loop to the 4 MB default output budget. Inputs come from desktop file
  selection or path entry; TUI uses path entry.
- Responses passes canonical `input_image` parts through (normalizing
  object-form `image_url` to a string with `detail`). Anthropic Messages
  translates them to `image` blocks with base64 sources (or URL sources for
  remote URLs). OpenAI-compatible Chat Completions translates them to
  `image_url` content parts with the detail hint preserved.
- Safety refusals follow P0: the turn is discarded and the turn's attached
  images are stripped from the user message in context without leaving
  them behind. An API rejection of invalid image data (HTTP 400/422 or a
  stream error identifying the image) replaces all image parts with a
  harness note and continues the turn once without the images.
- User message events record attachment metadata (`name`, `mime`, `bytes`,
  `original_bytes`, `resized`) so the transcript shows attached image
  status after reload without embedding image bytes in the event log.
- Tests: `image_blocks_round_trip_through_context_validation`,
  `invalid_image_blocks_are_rejected`, `contexts_accept_at_most_eight_images`,
  `image_placeholders_are_stripped_or_replaced`,
  `token_estimate_counts_images_without_base64_bytes`,
  `fitting_images_are_not_reencoded`,
  `oversized_images_are_resized_and_reencoded_within_budget`,
  `invalid_and_oversized_inputs_are_rejected`,
  `data_urls_are_checked_for_mime_size_and_payload`,
  `responses_keep_canonical_image_parts_and_normalize_object_urls`,
  `canonical_images_become_anthropic_image_blocks`,
  `canonical_images_become_chat_image_url_parts` in `crates/core`;
  `providers_translate_attached_images`,
  `image_only_turn_uses_a_placeholder_prompt_and_title`,
  `oversized_excess_and_invalid_images_are_rejected`,
  `a_session_accepts_at_most_eight_images_across_turns`,
  `refusal_strips_the_turns_attached_images`,
  `rejected_image_parts_are_stripped_and_the_turn_continues`,
  `invalid_image_context_edits_restore_the_last_good_context` in
  `crates/host/tests/flow.rs`; `attached_images_are_inspected_and_sent_through_the_host`
  in `crates/ui/ext/dot-code-native/src/lib.rs`; UI coverage in
  `crates/ui/App.test.tsx`; end-to-end coverage in the e2e acceptance flow.
- Dependency: `image = "0.25.10"` with default features disabled and only
  `png`, `jpeg`, `gif`, and `webp` enabled, added to `dot-code-core` for
  local decode/resize/encode because the workspace had no image codec and
  resizing must work without external tools or services. This matches the
  image version `nsh-core` already builds against and raises the workspace
  declared MSRV to Rust 1.88.

### Other P2 items

MCP/hooks/ACP/Copilot/steering and status-line turn semantics remain out of
scope for follow-up work. FreeHand file, environment variable, and CLI
compatibility remain intentionally unsupported by the repository invariants.

## Consumer and UI changes

- `Event::UsageUpdated` now has an optional `context_window` field.
- `ModelInfo` now has an optional `context_window` field.
- `SessionMeta` and the UI snapshot expose optional `context_window`; the
  status bar renders `CTX X / Y` when known.
- Connection configuration accepts optional `context_window`,
  `request_max_retries`, `stream_max_retries`, and
  `stream_idle_timeout_ms` (`stream_timeout_s` remains the seconds fallback).
- Turn statuses now include `refused` and `context_full`; CLI exit codes stay
  non-zero for non-completed turns.
- `RunOptions` now has `interactive`; the NSH app sets it to true and the CLI
  sets it to false. Consumers driving the host directly choose per run.
- `Event::ToolStarted` and `Event::ToolFinished` now have a `description`
  field (empty for headless/legacy events); the UI event model and tool card
  expose it.
- Host config accepts `max_cost_usd`, `progress_updates`, and
  `shell_environment_policy`.
- Turn statuses now also include `stopped_max_cost`.
- `RunOptions` now carries `images`; `Host::inspect_image` prepares and
  validates one local image for preview. `Event::UserMessage` now has an
  optional `images` metadata list (`ImageSummary`).
- The `Workbench` client exposes `inspectImage`, `chooseImages`, and
  `send(text, images)`. The composer lists pending images with remove
  actions, adds them via the desktop file picker or path entry (TUI uses
  path entry), and the transcript displays attached-image status.

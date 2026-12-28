# Architecture

Dot Code is a small Rust harness around a stateless model. Its core loop sends the working
transcript and code-mode tools, executes the model's tool calls, appends results, and appends a
one-line meter. Nothing else about how the model approaches a task is hard-coded.

## Module map

Everything is one publishable crate, `dot-code-cli` (library `dot_code`):

```text
src/protocol               wire types and framing (protocol v1), schemars Action, capabilities
src/workers/bash           stateless fresh-shell worker with syntax diagnostics, `rg` fallback and managed-job bridge
src/workers/javascript     persistent V8 + oxc notebook (bindings, stack/pop, jobs, diagnostics)
src/workers/sql            persistent DuckDB notebook (Arrow preview, table cache)
src/core                   agent loop, transcript type, provider clients, code-mode runtime, metrics
src/host                   home/config, session metadata + lock, magpie discovery, mode choice
src/peering                immutable workspace event field, member projections, digest, optimistic conflict checks
src/app                    UI-agnostic application services: sessions/settings, context edits, history loading,
                           jobs tracking/overlay data, peer snapshots, stats aggregation, user cells, model catalog;
                           SessionController (per-session handle/turn/jobs/peers state machine), protocol types,
                           SessionEventBus (ordered cursor/replay/fan-out), SessionHost (daemon-side registry + pump)
src/model                  UI-agnostic view-model types (Item/TurnView/CellView/overlays/ActiveInfo) and pure
                           history/event projection (no disk I/O, no host/session dependency)
src/present                shared pure formatting helpers (durations, token counts, stats text, conflict labels)
src/runtime                UI-agnostic worker runtime: Handle, WorkerEvent, PeerInbox, turn spawning
src/acp.rs                 ACP v1 JSON-RPC server over stdio
src/tui                    Ratatui/Crossterm Claude-style TUI
src/server                 local daemon transport: JSON-RPC framing, Unix socket daemon + client
src/cli                    `dot-code` command implementation and `rg` fallback
src/bin                    `dot-code` and `dot-code-{bash,javascript,sql}` binaries
crates/xtask               private staging/release bundle helper (publish = false)
```

Module direction: `protocol` ← workers; `core` → protocol, peering; `host` → core; `app` →
core/host/peering/runtime; `model` → core/app/present; `runtime` → core/host/peering (no model);
`acp`, `tui`, `cli` → host/core/peering/app/model/runtime/present. No UI code lives in the engine;
the TUI and ACP server both call the same `Session::run_turn` → `Agent::run_turn` path.

Boundary rules enforced by `tests/architecture.rs`:
- `core`, `host`, `peering`, `app`, `model`, `runtime`, `present` never reference terminal
  libraries or `crate::tui`; `core`/`host`/`peering` never reference `app`/`model`/`present`.
- `app` owns session/config/context/history/jobs/peers/stats/model-catalog use cases and disk
  access. TUI production code calls `app` services instead of `Session::*`, `Config::*` or
  `std::fs::*` directly.
- `model` is pure view data + `AgentEvent` projection (no I/O, no `host`/`runtime` dependency);
  `present` is pure formatting.
- The TUI is behind the default Cargo feature `tui`. Building `--no-default-features` compiles
  the shared engine/application layers without Ratatui/Crossterm/markdown/syntax dependencies,
  so other frontends (desktop, ACP clients, CLI tools) can link them without terminal UI code.

### Frontend boundary

- `src/app` owns UI-agnostic application services and filesystem use cases: session
  open/create/archive/delete and settings, deferred settings applied when a turn returns,
  context drop/restore/clear, session history artifact loading, job tracking/overlay data,
  peer snapshots, stats aggregation, model catalog retrieval, and user-cell execution.
  Frontends consume these services; they do not manipulate `Session`, config files, or
  session directories directly.
- `src/model` holds pure view-model data (`Item`, `TurnView`, `CellView`, overlay models,
  `ActiveInfo`) and the `AgentEvent` -> view-model reducer (`model::event`). History
  reconstruction (`model::history`) is a pure projection over `app::history::SessionHistory`.
  No terminal, disk, or host dependencies; shared by TUI and future desktop frontends.
- `src/present` holds shared pure formatting (durations, token counts, stats text, conflict
  labels); presentation never lives in `core`.
- `src/app::controller` (`SessionController`) is the only owner of a live `Handle` and active
  turn task. It exposes UI-agnostic methods for starting/cancelling turns, user cells, deferred
  settings, queued follow-ups/steer, context edits, jobs and peer state. Frontends keep only
  local interaction state and call the controller instead of spawning turn threads or holding a
  handle directly.
- `src/app::{protocol,bus,host}` are the transport-agnostic server foundation:
  serializable `SessionEvent`/`EventEnvelope`/`SessionSnapshot`/`AttachRequest|Response` types,
  `SessionEventBus` with per-session ordered cursors, bounded replay and multi-subscriber
  fan-out, and `SessionHost` which owns hosted controllers and pumps worker events into the bus.
  See `docs/SERVER-READINESS.md`.
- `src/server` is the local daemon transport: newline-delimited JSON-RPC 2.0 over
  `$DOT_CODE_HOME/run/dot-code.sock` (`daemon::serve` + blocking `client::Client`), with a
  single-instance lock, stale-socket cleanup, auto-spawn and single-writer leases. `dot-code
  daemon` starts it.
- `src/runtime` holds the UI-agnostic `Handle` (session + code-mode runtime + optional peer),
  `WorkerEvent` channel messages (including the structured `UserCellResult`), `PeerInbox`
  polling/auto-wake/budget state and `spawn_turn` thread orchestration.
- `src/tui` is a terminal adapter: it owns TUI-local interaction state (composer, scroll,
  pointer, folds, render caches) and rendering, calls `app` services for use cases, maps
  `WorkerEvent`/`AgentEvent` into the view model, and formats overlays/notices. It is compiled
  only with the `tui` Cargo feature (enabled by default).

## Provider layer

`src/core/src/provider` adapts the previous Dot Code implementation:

- `responses.rs`: OpenAI Responses API SSE (`/responses`) — default through magpie.
- `chat.rs`: OpenAI-compatible Chat Completions SSE (`/chat/completions`).
- `anthropic.rs`: Anthropic Messages SSE (`/messages`).
- `http.rs`: ureq-based SSE reader with cancellation, idle-timeout grace, keepalive handling,
  HTTP status error parsing, retry-after, and context-overflow/unpaired-tool detection.
- `provider/mod.rs`: canonical `ProviderRequest { instructions, items, wire_context, tools, trace, cancel }`,
  `ProviderOutput { items, text, usage, truncated, refused }`, model metadata extraction and
  reasoning-effort normalization/clamping.
- `src/core/src/magpie.rs`: discovers the local gateway in this order:
  `MAGPIE_GATEWAY`, `MAGPIE_ADDR`, `~/.config/magpie/gateway.json` (and macOS path),
  `http://127.0.0.1:3425/v1`, probing `GET /v1/models`. A connection defaults to Responses with
  magpie's metadata (context window, supported reasoning levels). No API keys or provider login
  are managed in-app.

The agent loop streams deltas through an event callback, retries pre-stream transient errors up
to 3 attempts, and rolls back once on 400/422/unpaired-tool errors.

## Agent loop (`src/core/src/agent.rs`)

`Agent::run_turn(user_text, cancel, peers, emit)`:

1. Load the transcript, append the user message, persist with `save_external` (does not overwrite
   `last_good.json` yet).
2. Before every model request: reload external edits to `transcript.json` (valid → adopt and emit
   `ContextEdited`; invalid → keep memory + report), optionally capture a peer digest + watermark,
   then build wire-only instructions: Freehand prompt + guidance + mode instructions/Auto guide +
   `<environment>` + `<effort knob path/levels>` + `<peers>`. `apply_effort_knob()` re-reads
   `$SESSION/effort` (written with the model's existing code-mode tools; `auto`/`default`/`unset`
   or a level), clamps against the model metadata, rebuilds the provider when it changes, and
   emits `EffortChanged`. Missing file falls back to the user/session effort; a user effort change
   clears the file.
   The meter/usage window is `session.meta.context_window_override` when set (via
   `/window <size|off>`), otherwise model metadata/connection config.
3. Call the provider with the selected tools. Append `output.items` to the transcript
   (`message`, `function_call`, `reasoning` items are carried verbatim).
4. If there are no tool calls: append the `[harness] step …` meter developer message, save
   (`transcript.json` + `last_good.json`), clear `pending.json`, cancel remaining managed jobs,
   and return.
   Throughout the turn a `metrics::TurnRecorder` collects request timings, token usage, tool
   call/action stats, conflicts and context events; it appends one JSONL record to
   `$SESSION/metrics/turns.jsonl` on every exit path (Drop writes `incomplete` if needed).
5. Otherwise write `pending.json` and execute tool calls in order (a leftover checkpoint from a
   crashed process is discarded and journaled as `pending_discarded` on the next load, never
   replayed). For each call:
   - parse/validate `CellArgs` against the mode manifest;
   - `help` is host-side (prompt probe cache);
   - for editing calls, run the optimistic peering check; conflicts become tool output without
     execution;
   - baseline only the declared `editing` files (no full-workspace scan per cell), execute the
     cell, publish changed declared paths + diff/hash + summary as an edit event, and append any
     after-the-fact overlap warning;
   - append `function_call_output` with bounded head/tail output (full file path noted), and
     emit tool started/finished events.
6. Append the meter, save the transcript, and loop.

`finish_turn` cancels managed jobs at every exit path (complete, cancel, error, step guard).

SELF rollback: `FileTranscriptStore` keeps `last_good.json` from the last `save` (provider
accepted + tool results) and `save_external` for adopting user edits/current user message. On
provider rejection the loop restores `last_good.json`, re-appends the current user message if
missing, writes it via `save_external`, and restarts the request (one rollback per turn).

## Code modes

### Manifest and tool schema

`code_mode::manifest::Manifest` parses `plugin.toml` with `deny_unknown_fields`, validates
protocol/name/capability invariants, resolves `command` relative to the manifest directory (never
searching PATH or the workspace), and expands `{plugin}` args. Discovery scans explicit dirs,
`DOT_CODE_CODE_MODES_DIR`, `<exe>/code_modes` and
`<prefix>/lib/dot-code/code_modes`; earlier dirs win on duplicates; malformed manifests become
warnings.

`code_mode::tool_specs` builds the per-mode JSON schema (`action` enum from capabilities + help,
`code`, `description`, `editing`, `timeout_s`) and uses `auto_description` in Auto mode. `help`
probes the worker's `Prompt` exchange once and caches instructions (+ jobs text).

### Worker runtime (`code_mode::worker` + `CodeModeRuntime`)

- `WorkerProcess` spawns the worker with piped stdin/stdout/stderr (stderr drained to a bounded
  tail), sets `DOT_CODE_EXE` and per-session `DOT_CODE_SESSION_ID`, `DOT_CODE_SESSION_DIR`,
  `DOT_CODE_WORKSPACE`, `DOT_CODE_SESSION_TMP` (`$SESSION/tmp`), puts the worker in its own Unix
  process group, and reads frames on a reader thread so timeouts can kill the whole group.
  Drop/`kill` always kills the process group.
- Handshake: `Initialize {protocol: 1, check_only}` → `Ready`; name/protocol/capabilities must
  match the manifest. Fatal `Error` frames become cell failures (no replay).
- `execute` sends `Execute {action, code, description, output, table_path?, env: []}` and drains
  output from the supplied file (bounded read, ANSI-cleaned via `protocol::clean`). While waiting
  for `Completed`, worker `Job` requests are served by a session-level `JobSupervisor` thread
  (`src/core/code_mode/jobs.rs`) via `JobHandle` (up to 8 running jobs, output file per job,
  process group kill on cancel/timeout; `Spawned/Finished/Collected/Pending/Jobs/Tail/Cancelled/Error`
  replies; `Spawn{.., lifetime}`, `Await{.., timeout_ms?}`, `List`, `Tail`).
- Managed jobs have a lifetime: `turn` (default, cancelled by `finish_turn`) or `session`
  (suspended after turn end, owned by the session until cancelled, timed out or session close).
  Each job writes `$SESSION/jobs/jNNNN.json` (atomic record) and `$SESSION/jobs/jNNNN.out` output
  plus `$SESSION/jobs/events.jsonl` (started/exited/timed_out/cancelled/lost). On session open
  running records are reconciled by PID/start-time (alive → adopted as foreign, dead → lost).
  `seen.json` tracks which events the model has seen; a bounded wire-only `<jobs>` block (running
  jobs + unacknowledged terminal events, 1000 chars / 8 lines) is appended to `wire_context` and
  acknowledged only after a successful provider response. JS helpers: `spawn(..., lifetime)`,
  `wait(id, timeout_ms)`, `jobs()`, `tail(id, lines)`. Bash helpers: `job spawn [--session]
  [--timeout SECS] [--] PROGRAM [ARGS...]`, `job wait|poll|tail|list|cancel`, exposed by an
  injected `job` shell function and a `--job-client` subcommand of `dot-code-bash`; the worker
  runs a per-cell loopback relay (token-guarded) that turns client requests into `Worker::Job`
  frames while the host serves `JobResult` replies, so disposable non-persistent Bash workers
  can use managed jobs too.
- `CodeModeRuntime` owns per-session live workers (persistent modes only) and a `JobHandle`.
  `eval`/`stack`/`pop` reuse the live worker; `inspect` and non-persistent modes always use a
  disposable worker. Worker errors/timeouts remove the live worker for that mode.
- `outputs/cNNNN-<mode>.txt` holds full cell output; `jobs/jNNNN.out` holds job output;
  `<table cache>` NDJSON path is passed when the manifest declares `table_cache` and it is a live
  eval.

### Workers

- **Bash**: fresh shell per call (no persistent state); `check` runs `bash --noprofile --norc -n
  -s` with `LC_ALL=C`; executes `-lc` on Unix / `-c` on Windows with the `rg` fallback prelude
  prepended. Shell order: `DOT_CODE_BASH`, `DOT_CODE_NIU`, bundled `shell/niu(.exe)`, then
  discovered Bash/Git Bash (WSL stubs rejected). Linux worker reaps background children with
  `waitpid(WNOHANG)` between calls; the host kills the process group on cleanup. During execute
  it starts a loopback relay with a random token, exports `DOT_CODE_BASH_JOB_{ADDR,TOKEN,CLIENT}`
  and prepends `jobs.bash`, which defines `job` as `dot-code-bash --job-client ...` (one request
  per invocation; default timeout 120s, `--session` opts into a suspended session job).
- **Images**: `images::prepare` validates PNG/JPEG/GIF/WEBP, resizes/re-encodes to the 4 MB output budget (20 MB input, 40 MP limit); TUI `ComposerImage` attachments (native clipboard via `wl-paste`/`xclip`/`pngpaste`/PowerShell, or pasted image file paths) flow through `Session::run_turn` / `Agent::run_turn` as canonical `input_image` data URLs (`user_message_with_images`), are summarized in `AgentEvent::UserMessage`/`ImageSummary` (width/height/bytes), validated by `context::validate` (8 per message, 64 per transcript), and rendered as chips in the composer and user card; providers transcode to Responses `input_image`, Chat `image_url`, Anthropic base64 image blocks.
- **JavaScript**: embedded V8 (v8 158.1.0) + `oxc` 0.163 cell parsing and prelude helpers;
  `history` keeps lexical binding layers for stack/pop without replay; failed cells roll back new
  bindings; memory/timeout errors reset the worker; managed jobs supported; output bound 4 MiB.
- **SQL**: in-memory DuckDB pinned to 4 threads / 512 MB / no temp directory; streamed Arrow
  formatter with 50-row/64-col/64 KiB preview and optional NDJSON table cache; catalog/bindings
  refresh only when needed. Stock `duckdb-rs` executes the last statement only (the `duckdb_batch`
  cfg is not set under Cargo).

## Sessions and storage (`src/host`, `src/core/src/session.rs`)

- `Home`: `$DOT_CODE_HOME` or `~/.dot-code`; `sessions/` and `config.json`.
- `Config`: `default_model`, `tool` ("auto" or mode), `auto_providers`, `reasoning_effort`,
  `gateway`.
- `SessionMeta`: id, title (`title_auto` marks an auto-named session until the first turn
  summarizes one via a short one-shot provider request, falling back to the prompt text), cwd,
  optional peer `name`/`role`, timestamps, tool, model, effort,
  turns, calls, archived.
- `Session::create/open` takes an exclusive `fs2` lock on `sessions/<id>/.lock` (only to protect
  one session's transcript, not for peer coordination), writes/reads `meta.json`, and owns a
  `FileTranscriptStore`.
- Atomic writes use temp file + flush/sync + rename. `FileTranscriptStore` maintains
  `transcript.json`, `last_good.json`, `pending.json`, and `journal.jsonl`.

## Lock-free peering (`src/peering`)

Stateless file protocol built around one shared workspace event field; no
daemon/broker/shared memory/reservations/locks. Modules: `events` (immutable
bucket storage/queries), `model` (data types + event summaries), `member`
(profile/seen/member projections, presence, plans, identity), `messages`
(persistent inbox/broadcast), `digest` (fixed-budget wire snapshot), `conflict`
(watermark checks, declared-path baselines, edit publication) and `lib`
(`PeerSession` lifecycle/state facade).

```text
$DOT_CODE_HOME/peers/<sha256(canonical workspace)[..16]/
  events/<YYYYMMDD-HH>/<ns>-<uuid>.json   immutable Event {id, ts_ms, from, from_name, kind, to?, data}
  members/<session-id>.json                MemberInfo {name, role, pid, status, plan, generation,
                                           updated_at, last_edit_summary, changes[<=32]}
$SESSION/outbox.md                         plan source of truth (<=1 KiB)
$SESSION/peer/seen.json                    SeenState {digest_cursor, message_read, published_plan}
$SESSION/peer/profile.json                 Profile {name?, role?}
```

- **Event field** (`events.rs`): events are created once via temp file + atomic rename inside
  hourly buckets. IDs are `{nanosecond_ts:020}-{uuid}`, so lexicographic order is chronological
  even within one millisecond. Kinds: `join`, `leave`, `plan` (`{text}`), `edit`
  (`EditData {paths, summary, diff<=4 KiB, tool, description}`), `message` (`to: id | "*"`,
  `{text}`), `note`. `query_events` reads only the relevant buckets (from the cursor's bucket when
  `--since` is given, newest-first for recent queries), filters by kind/from, skips corrupt files,
  and treats `limit: 0` as unlimited. `cleanup_events` deletes buckets older than 7 days.
- **Member projection**: only the owner atomically writes its member file through `PeerSession`
  (`write_state` reads the outbox plan, refreshes profile name/role, updates timestamp). A
  background heartbeat thread refreshes `updated_at` (and plan) every 5 s. `online` is true when
  status != offline and either the timestamp is within 90 s or the PID is alive (Unix); offline
  records older than 24 h are removed on open. Readers ignore malformed JSON.
- **Identity / plans**: `open_with_identity` seeds name/role from session metadata, overridden by
  `peer/profile.json`. `peer label` / `set_label` writes the owner profile and updates the member
  snapshot; `peer plan` / `update_plan` / `PeerSession::write_plan` write `outbox.md`, publish a
  `plan` event when the text changes (an empty first plan does not emit noise), and update seen
  state. `$SESSION/outbox.md` remains the single source of truth.
- **Messages**: `send_message` / `PeerSession::send_message` resolve `<name|id|all>` (unique
  name, exact ID, unique ID prefix; ambiguity errors list candidates) and append a `message`
  event. `read_inbox` filters events addressed to the session or `"*"` and never deletes them;
  `seen.message_read` records read IDs; CLI `peer inbox` marks displayed unread messages read.
- **Digest v2**: `capture()` publishes pending plan changes, records the request event cursor,
  reads members/inbox/events after `digest_cursor`, and builds a `<peers>` block with a hard
  4000-char cap. Priority order: unread messages (max 5), online peers sorted by recent activity
  (max 8: name, role, status, truncated plan), non-message events after the cursor (max 8),
  explicit omission counts and `peer list/log/inbox` hints. It does not do fuzzy relevance
  ranking. `ack_capture` advances `digest_cursor` only past events that fit in the digest and
  marks only digest-shown messages read, so omitted items remain discoverable.
- **Watermark / check_edit**: `Watermark { snapshot, request_cursor, captured_at_ms }`. The
  snapshot is a bounded metadata walk (2000 files; `None` for larger repos → external detection
  is best effort). `check_edit` validates/normalizes paths (reject absolute/`..`), compares
  declared path stamps to the snapshot, and scans `edit` events published after
  `request_cursor` by other sessions for overlapping paths; returns `[conflict]` with the first
  peer diff (<=4 KiB). Stale calls do not run.
- **publish_change**: bumps generation/last-edit summary under the member lock, writes the member,
  appends an immutable `edit` event, updates the watermark snapshot for changed paths, and scans
  other sessions' `edit` events after `request_cursor` for overlaps → `[peer conflict]` warning
  (deduplicated). There is no full-workspace snapshot in the per-cell path.
- **Stress**: 50 concurrent sessions × 3 rounds of capture/edit/broadcast plus 24-peer digest
  budget tests run in `tests/swarm.rs`; query limits, TTL cleanup and fixed digest
  budget keep resource growth bounded. Same design applies from 1 to ~50–100 local sessions.
- **Honest tradeoffs**: no lock means same-instant passes can overwrite last-wins; the after-the-
  fact warning notifies both sides. External/undeclared writes are only detected within the small
  repo snapshot. Non-file resources (build cache, ports, DB, git index) are not coordinated.

## Harness metrics (`src/core/src/metrics.rs`)

Observability is automatic and local, with no model-facing tool or prompt change:

- `TurnRecorder::new` captures session/model/tools-enabled/auto/effort and timings. Calls to
  `record_request`, `record_tool`, conflict/retry/context/effort hooks build a `TurnMetrics`.
- `TurnMetrics` (versioned JSON) stores per-turn: status, steps, duration, usage/cost/context,
  exposed code modes and selection kind, per-request timings (duration, first-delta latency,
  tool-call count, text/reasoning chars, tokens), per-tool-call metrics (tool, action, status,
  duration, conflict/posthoc, code chars/lines, truncated description, timeout, editing count,
  output chars, bindings/table flags), and counters (stale/posthoc conflicts, provider
  retries/errors, context reloads/rollbacks, effort changes). Full code and output are never
  stored here; they remain in `transcript.json` / `outputs/`.
- `append_turn_metrics` writes `$SESSION/metrics/turns.jsonl` (temp-free append; assigns turn
  ordinal, tolerant reader skips malformed lines). `finish(status)` writes on every agent-loop
  exit; a dropped recorder writes an `incomplete` record so data is not lost on panic/early
  errors.
- `aggregate(&[TurnMetrics]) -> StatsSummary` groups totals by model, tool, tool:action and
  tool selection, with averages for turn/request/first-delta and token/cost sums.
  `format_summary` renders the human view used by `dot-code stats [--session] [--cwd] [--json]`.

## Frontends

### TUI (`src/tui`)

Module map:

| module | responsibility |
|---|---|
| `lib.rs` | `run`, event loop, key/mouse/paste input, turn-worker dispatch (`start_turn`), `TuiOptions` |
| `commands.rs` | slash-command dispatcher (canonical names + aliases), per-command handlers, table-generated `/help`, nearest-command suggestions for unknown slash input |
| `state/mod.rs` | `App` (session/transcript/peering/metrics state, 47 fields) with `Composer`, `ViewState`, `PointerState` sub-structs; item, overlay and picker models; state mutations |
| `state/adapter.rs` | domain → view-model rows: `history_from_session`, session/context picker rows |
| `render/mod.rs` | `draw` entry, shared styles and text helpers, header, hover highlight, screen capture for selection copy |
| `render/transcript.rs` | items, turns, activities, diff blocks, cells, transcript images |
| `render/composer.rs` | composer layout/cursor, info and hint lines, slash palette |
| `render/overlays.rs` | pickers, list overlays, `/stats` KPI cards and charts |
| `render/cache.rs` | per-item render-cache hash keys |
| `welcome.rs` | 3D braille `dot code` wordmark (extruded voxels, yaw swing, dithered shading) |
| `widgets.rs` | code highlighting, diff styling, JSON/table lines |
| `markdown.rs` | markdown → ratatui lines |
| `clipboard.rs` | selection copy (OS clipboard / OSC 52) |

Data flow: `lib.rs` owns the loop; input becomes `commands::handle_command` (slash commands) or
`state` mutations / mouse handlers. `App` is the single mutable state; `render::draw(&mut Frame,
&mut App)` runs per frame and writes **only** `app.view.*` (scroll, render cache, click regions,
composer layout) — everything else is read-only from the view. Turns run on a worker thread that
owns `Handle { session, runtime, peer }`; `AgentEvent`s and the final `Done` return over the
`TuiMessage` mpsc channel (single ownership, no locks). All modules except `run`/`TuiOptions` are
private to the crate.

Startup order: the event loop paints the first frame (welcome), then runs the terminal graphics
capability query (`ratatui-image` sends kitty / DA / cell-size / `ESC[5n` at once and stops
reading at the `ESC[5n` reply), then `drain_terminal_replies` discards tty bytes that arrive in
the following 250 ms — otherwise late replies (e.g. kitty `ESC_Gi=31;OK ESC\\`) stay queued and
the event loop parses them as typed keys.

Ratatui 0.30 + Crossterm 0.29; `App` holds `tabs: Vec<SessionTab>` and derefs to the active tab
(`SessionTab` owns the per-session `Handle { Session, CodeModeRuntime, PeerSession }`, running turn,
transcript/composer/view/overlays/jobs/peer state). `/sessions` (`/sessions <id|prefix>`, alias
`/resume`; no arg opens the session manager) and `/new` open or
switch tabs without `require_idle`; a background tab's turn keeps running, `WorkerEvent::Agent`
carries its `session_id` so events and `Done`/`UserCell` handles route back to that tab, and the
active tab can start its own turn concurrently (each tab has its own runtime/workers/jobs/peer
session). The `/sessions` picker annotates open sessions with live status (`tab N ● running /
✓ new / open`) and switches to the selected one; switching clears unseen markers and never drops
a Handle. Peer wake and jobs/peer polling run per tab. On submit the handle moves to a worker thread running `Session::run_turn`; events
return through an mpsc channel while the UI stays responsive, supports cancel (`CancelToken`), and
streams follow-ups mid-turn through a shared queue (delivered before the next tool call/step),
rendered Codex-style above the composer with actual message previews and `Shift+←`/`Alt+↑`
recall/edit; steers use a separate queue whose pending flag interrupts in-flight provider/tool
calls via a linked cancel token (SSE lines are read on a worker thread so the agent checks
cancellation every 50 ms); a mid-turn `Steer`/`Queued` event finalizes the active `TurnView`
(finished, `show_worked_header`, collapsed unless failed), pushes the visible `Item::User`, and
starts a fresh running `TurnView` below it (an empty running turn is dropped instead of leaving an
empty Worked block); leftover messages start the next turn after `Done` restores the handle. Periodic polling refreshes peers/sessions;
models are loaded from magpie at startup/F5/`/model refresh` (failure is non-fatal and shown).
Layout bands: a 2-line plain header (`>_ dot-code (v…)`, full cwd followed by
`permissions: unrestricted`), transcript, a one-row gap, a background-free thinking status row while a turn runs, a background-free
jobs strip (1–3 rows between the thinking row and the composer when managed jobs exist — running
jobs with lifetime/elapsed plus short-lived finished toasts; clickable to open `/jobs`
preselected),
pending follow-ups, a full-width dark composer slab (`3 + attachment lines`),
a one-line info footer and a one-line contextual hint/notice footer. The transcript renders each turn as
`Item::Turn(TurnView)` after `Item::User`: running turns default to a compact live block
(pulsing circle + `Working for <duration> · <task description> · editing N files +A -R` with
green/red diff stats plus work counters, followed by only the latest instruction wrapped to at most
five dim rows; edits keep their diff colors; then the latest two wrapped thinking lines in the
expanded reasoning style, continuously updated; in this collapsed mode the streaming/final model
body is shown on the bottom thinking status row before `↓ tokens · tok/s` rather than in the
transcript, while expanded mode renders it below the work trace; clicking any row toggles
`live_expanded` and shows the detailed work trace directly, which ends in a clickable `− collapse`
row), completed turns
auto-collapse work to `▸ Worked for … · calls · N files changed +A -R · HH:MM` with final Markdown below
(failures/conflicts stay expanded; `ToggleTurn` click or `Ctrl+O`; steered prefixes set
`show_worked_header` so even a zero-call prefix keeps the Worked header). `TurnView` holds `WorkItem`s:
dim `Narration` (assistant text streamed before a tool), `Reasoning` (two-line wrapped summary +
`+N lines`/`− collapse` row; clicking any line toggles the block, `Ctrl+R` toggles all), and
`Activity` blocks grouped by semantic
kind — `Explore` (`inspect` probes), `Commands` (non-edit eval), `Edits` (declared/parsed edits;
merged per-file diff blocks with dark tinted backgrounds, line numbers and `+/-` emphasis) and
`Notebook` (`stack`/`pop`/`help`). Expanded activities show indented compact cell rows
(click a cell for code/output/tables); failed/conflict cells auto-expand. `finish_active_turn`
recomputes calls/probes/failures/files/lines and collapses on `TurnFinished`; `history_from_session`
rebuilds the same `User`/`Turn`/activity structure from transcript + `edits.json` + metrics
(duration/clock) plus `thinking.json` reasoning blocks keyed by turn started_at_ms, so resumed
sessions keep collapsible turns and their thinking blocks without sending reasoning back to the
provider. A shared visual kit
(`state::widgets` + metrics helpers) provides Braille dot-matrix bars and sparklines, borderless
dotted overlays and aligned tables; the empty-session welcome uses a 3D braille
`dot code` wordmark (`welcome.rs`: 5×7 glyphs at 2× → 86×14 dot grid extruded 4 layers,
yaw swing `0.42·sin(tick·0.05)`, perspective projection `CAMERA 230 / FOCAL 200`, solid
lightcyan-bold front faces and Bayer-dithered cyan side faces, packed 2×4 dots per braille cell
into 4 rows) redrawn at 20 fps while the transcript is empty. User messages and
composer share the full-width dark slab (`❯` prompt, 2-column horizontal padding; user messages
also 1-line top/bottom padding, no side margins); attachments render as tokens inside the slab
(`[ImageN]` for images, `[FileN]` for pasted non-image file paths (expanded to the path on
submit), and pasted large text at >=600 chars or >=8 lines becomes an atomic `[BlockN]` token
that expands to its full text on submit). Running status and `↓ Back to bottom` are compact overlays on the transcript's bottom row;
there is no permanent scrollbar/info strip/header badge. The info footer shows `model · effort ·
tool · project · branch · session` (branch read from the repo's `.git/HEAD`, including
worktrees and detached heads) plus context warning at >=70% (a manual `/window` override adds `· manual`
and warning color), conflict and queued markers; hint footer is
contextual or shows transient notices. Overlays: `/peers` (sectioned Peers/Events/Messages/Alerts
with filter/detail), `/jobs` (managed jobs: Running/Finished sections, filter, output tail detail with a
scrollbar when it overflows (`Ctrl+↑↓` scrolls), `Delete` cancels the selected running job,
refreshed every 500ms while open), `/stats` (KPI cards + charts + recent turns; `/stats text` plain summary),
session/model/effort/tool/context pickers, the slash palette (curated order, prefix/alias
ranking, hidden aliases), and live `Ctrl+F`/`/find` search; overlays/pickers/palette render as full-width bottom
sheets using the composer slab background. Mouse drag selection copies text (wide-glyph-aware,
native clipboard or OSC 52); clicks toggle turn/activity/reasoning/cell folds and overlay rows.
Transcript rendering is cached per item/width (`RenderCache` keyed by full `TurnView` state);
streaming re-renders only the changing item. PTY smoke checks exercised rendering, pickers,
slash palette, session archive/delete, a streamed JS turn, `/run bash` and help.

### ACP (`src/acp.rs`)

One reader thread + dispatch loop over an mpsc channel; idle sessions live in a map, a
`session/prompt` moves the session into a turn thread and streams `session/update` notifications
via a mutex-guarded stdout writer; `session/cancel` cancels the matching token from the dispatch
loop; `session/close` cancels and drops the session after the turn returns. Supported methods and
update shapes are documented in `README.md`; `session/list` paginates 50 entries; config options
expose magpie models and effort levels; no MCP bridge/images/replay.

### CLI (`src/cli`)

Clap subcommands: `tui` (default, `--name/--role`), `exec` (text or `--json` event lines,
`--name/--role`, session resume/create, `ctrlc` cancellation), `sessions`
(list/show/rename/rm/export/archive/unarchive), `stats` (aggregate harness metrics by model,
code mode, action, time/tokens), `peer` (`help`, `whoami`, `list`, `show`, `log`,
`inbox`, `say`, `label`, `plan`; `--session` defaults from `DOT_CODE_SESSION_ID`, `--cwd` from
`DOT_CODE_WORKSPACE`), `acp`, `code-mode` (list/check), and internal `rg` fallback (uses `ignore`
+ `regex` + globs for common `rg` flags).

## Packaging (`crates/xtask`)

`stage` copies worker `plugin.toml`s into `<target>/<profile>/code_modes/<id>.toml`; `bundle`
assembles a self-contained directory with the main binary, three worker binaries, manifests,
licenses/notices, and optional `shell/niu(.exe)` from `DOT_CODE_NIU` or PATH. Worker manifests
resolve `../dot-code-<id>` relative to `code_modes/`, so everything beside the main binary works
from any directory.

## Known limitations (v1)

- Peering is cooperative: it cannot stop undeclared writes or external tools. Declared stale
  overlapping writes are rejected with a diff; same-instant races are last-wins with an
  after-the-fact notice; external/undeclared changes in large repos are best-effort only.
  Non-file shared resources (build caches, ports, DBs, git index) are left to agents.
- No private snapshots / cross-peer undo; use Git.
- Provider support is magpie-only (no in-app OAuth/key management); Responses is the default
  API shape, Chat and Anthropic clients are ported and available through the same `Connection`.
- Code-mode v1 is Bash, JavaScript (no TypeScript), SQL; OCaml/Starlark/C++ are intentionally out.
- TUI renders one active session at a time (multiple sessions open as tabs in one process; each
  tab's Handle/runtime/workers run independently, one writer per session `.lock`). The app layer
  now has a UI-agnostic session controller, wire protocol, ordered event bus, `SessionHost` and
  a local Unix socket daemon/client (`src/server`), but TUI/ACP/CLI are still in-process
  frontends: moving them onto `server::client::Client` is the next step before desktop/remote
  clients share live sessions.
- ACP has no MCP bridge, image prompts, or historical replay; Windows/macOS CI jobs are defined
  but only Linux has been exercised locally in this environment.

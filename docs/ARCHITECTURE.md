# Architecture

Dot Code is a small Rust harness around a stateless model. Its core loop sends the working
transcript and code-mode tools, executes the model's tool calls, appends results, and appends a
one-line meter. Nothing else about how the model approaches a task is hard-coded.

## Crate map

```text
crates/protocol            wire types and framing (protocol v1), schemars Action, capabilities
crates/workers/bash        stateless fresh-shell worker with syntax diagnostics and `rg` fallback
crates/workers/javascript  persistent V8 + oxc notebook (bindings, stack/pop, jobs, diagnostics)
crates/workers/sql         persistent DuckDB notebook (Arrow preview, table cache)
crates/core                agent loop, transcript type, provider clients, code-mode runtime, metrics
crates/host                home/config, session metadata + lock, magpie discovery, mode choice
crates/peering             immutable workspace event field, member projections, digest, optimistic conflict checks
crates/acp                 ACP v1 JSON-RPC server over stdio
crates/tui                 Ratatui/Crossterm Claude-style TUI
crates/cli                 `dot-code` main binary and `rg` fallback
crates/xtask               staging/release bundle helper
```

Dependency direction: `protocol` ← workers; `core` → protocol, peering; `host` → core; `acp`,
`tui`, `cli` → host/core/peering. No UI code lives in the engine; the TUI and ACP server both
call the same `Session::run_turn` → `Agent::run_turn` path.

## Provider layer

`crates/core/src/provider` adapts the previous Dot Code implementation:

- `responses.rs`: OpenAI Responses API SSE (`/responses`) — default through magpie.
- `chat.rs`: OpenAI-compatible Chat Completions SSE (`/chat/completions`).
- `anthropic.rs`: Anthropic Messages SSE (`/messages`).
- `http.rs`: ureq-based SSE reader with cancellation, idle-timeout grace, keepalive handling,
  HTTP status error parsing, retry-after, and context-overflow/unpaired-tool detection.
- `provider/mod.rs`: canonical `ProviderRequest { instructions, items, wire_context, tools, trace, cancel }`,
  `ProviderOutput { items, text, usage, truncated, refused }`, model metadata extraction and
  reasoning-effort normalization/clamping.
- `crates/core/src/magpie.rs`: discovers the local gateway in this order:
  `MAGPIE_GATEWAY`, `MAGPIE_ADDR`, `~/.config/magpie/gateway.json` (and macOS path),
  `http://127.0.0.1:3425/v1`, probing `GET /v1/models`. A connection defaults to Responses with
  magpie's metadata (context window, supported reasoning levels). No API keys or provider login
  are managed in-app.

The agent loop streams deltas through an event callback, retries pre-stream transient errors up
to 3 attempts, and rolls back once on 400/422/unpaired-tool errors.

## Agent loop (`crates/core/src/agent.rs`)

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
  for `Completed`, worker `Job` requests are served by `JobManager` (up to 8 jobs, output file
  per job, process group kill on cancel/timeout, `Spawned/Finished/Collected/Cancelled/Error`
  replies).
- `CodeModeRuntime` owns per-session live workers (persistent modes only) and a `JobManager`.
  `eval`/`stack`/`pop` reuse the live worker; `inspect` and non-persistent modes always use a
  disposable worker. Worker errors/timeouts remove the live worker for that mode.
- `outputs/cNNNN-<mode>.txt` holds full cell output; `outputs/jobs/job-N.out` holds job output;
  `<table cache>` NDJSON path is passed when the manifest declares `table_cache` and it is a live
  eval.

### Workers

- **Bash**: fresh shell per call (no persistent state); `check` runs `bash --noprofile --norc -n
  -s` with `LC_ALL=C`; executes `-lc` on Unix / `-c` on Windows with the `rg` fallback prelude
  prepended. Shell order: `DOT_CODE_BASH`, `DOT_CODE_NIU`, bundled `shell/niu(.exe)`, then
  discovered Bash/Git Bash (WSL stubs rejected). Linux worker reaps background children with
  `waitpid(WNOHANG)` between calls; the host kills the process group on cleanup.
- **Images**: `images::prepare` validates PNG/JPEG/GIF/WEBP, resizes/re-encodes to the 4 MB output budget (20 MB input, 40 MP limit); TUI `ComposerImage` attachments (native clipboard via `wl-paste`/`xclip`/`pngpaste`/PowerShell, or pasted image file paths) flow through `Session::run_turn` / `Agent::run_turn` as canonical `input_image` data URLs (`user_message_with_images`), are summarized in `AgentEvent::UserMessage`/`ImageSummary` (width/height/bytes), validated by `context::validate` (8 per message, 64 per transcript), and rendered as chips in the composer and user card; providers transcode to Responses `input_image`, Chat `image_url`, Anthropic base64 image blocks.
- **JavaScript**: embedded V8 (v8 158.1.0) + `oxc` 0.163 cell parsing and prelude helpers;
  `history` keeps lexical binding layers for stack/pop without replay; failed cells roll back new
  bindings; memory/timeout errors reset the worker; managed jobs supported; output bound 4 MiB.
- **SQL**: in-memory DuckDB pinned to 4 threads / 512 MB / no temp directory; streamed Arrow
  formatter with 50-row/64-col/64 KiB preview and optional NDJSON table cache; catalog/bindings
  refresh only when needed. Stock `duckdb-rs` executes the last statement only (the `duckdb_batch`
  cfg is not set under Cargo).

## Sessions and storage (`crates/host`, `crates/core/src/session.rs`)

- `Home`: `$DOT_CODE_HOME` or `~/.dot-code`; `sessions/` and `config.json`.
- `Config`: `default_model`, `tool` ("auto" or mode), `auto_providers`, `reasoning_effort`,
  `gateway`.
- `SessionMeta`: id, title, cwd, optional peer `name`/`role`, timestamps, tool, model, effort,
  turns, calls, archived.
- `Session::create/open` takes an exclusive `fs2` lock on `sessions/<id>/.lock` (only to protect
  one session's transcript, not for peer coordination), writes/reads `meta.json`, and owns a
  `FileTranscriptStore`.
- Atomic writes use temp file + flush/sync + rename. `FileTranscriptStore` maintains
  `transcript.json`, `last_good.json`, `pending.json`, and `journal.jsonl`.

## Lock-free peering (`crates/peering`)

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
  budget tests run in `crates/peering/tests/swarm.rs`; query limits, TTL cleanup and fixed digest
  budget keep resource growth bounded. Same design applies from 1 to ~50–100 local sessions.
- **Honest tradeoffs**: no lock means same-instant passes can overwrite last-wins; the after-the-
  fact warning notifies both sides. External/undeclared writes are only detected within the small
  repo snapshot. Non-file resources (build cache, ports, DB, git index) are not coordinated.

## Harness metrics (`crates/core/src/metrics.rs`)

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

### TUI (`crates/tui`)

Ratatui 0.30 + Crossterm 0.29; `App` owns an idle `Handle { Session, CodeModeRuntime,
PeerSession }`. On submit the handle moves to a worker thread running `Session::run_turn`; events
return through an mpsc channel while the UI stays responsive, supports cancel (`CancelToken`), and
queues follow-ups until `Done` restores the handle. Periodic polling refreshes peers/sessions;
models are loaded from magpie at startup/F5/`/model refresh` (failure is non-fatal and shown).
Visual language follows the terminal theme (default foreground + bold/dim/reverse, restrained
ANSI semantic colors); the header is compact (badge/title/name left, status+spinner+elapsed
right) and id/cwd/model details sit in the info strip; transcript items use Unicode-minimal markers and subtle action categories (`eval` work glyphs, dim `◇` inspect probes, `≡`/`↩` stack/pop, `?` help; non-work actions collapse to a single-line preview); thinking collapses to at most two wrapped display lines plus a clickable `+N lines` row
(expanded ends with a clickable `− collapse` row; `Ctrl+R` toggles all reasoning); consecutive successful tool calls collapse into a `CellGroup` of
up to `TOOL_GROUP_SIZE` (5) calls showing one summary header (`bash ×N`, first non-empty batch
description, summed duration, failure/conflict counts); clicking a group header toggles it and
expanded groups render indented cells whose headers remain individually clickable; failed or
conflicting calls auto-expand their group; failed/conflict cells auto-expand; empty sessions show a welcome
panel with workspace/model summary, key hints and recent sessions; overlays share thin dim
borders and reversed selection; notices are transient footer status (4 s) while errors/events
stay in the transcript. A shared visual component kit (`state::widgets` + metrics helpers) provides shade-density bars
(`░▒▓█`), block sparklines (`▁▂▃▄▅▆▇█`), borderless dotted-rule panels, semantic badges and
aligned tables. Dot-matrix Braille marks are brand-only (dot wordmark, header badge, breathing
status spinner); all other visualizations use ordinary blocks/line glyphs. The header
carries the dot badge plus title/name/cwd/id, skipping segments that duplicate the brand or
each other (non-running status at right); while running, a status
line appears above the info strip with a Claude-style active verb + elapsed/token count and a
slow character shimmer wave. User messages are shaded prompt blocks (`❯` prefix, background). the single-line info strip shows only core
metrics (model/mode, context bar+percent, peers count/conflict). Tool cells render diff colors,
JSON pretty/token highlighting, box-drawn tables, lightweight JS/SQL/Bash/JSON syntax coloring,
per-file edit stats from declared `editing` paths (or a unified-diff fallback) and output-size
header badges; expanded cells list edited files with diff previews. Turn end inserts a
collapsible `✎ Edited N files (+A -R)` summary card and a dim turn summary line (duration,
edited files/lines, calls, probes, failures). Core collects declared edit baselines/diffs into
`edits.json` in the session directory so history restore can rebuild cell edit details, and
`/stats` + CLI stats aggregate edited-file counts and line totals. `/stats` is a KPI-card + action/tool bar-chart + sparkline
dashboard with a filterable recent-turn list/detail; `/peers` uses compact cards with status/
unread/conflict badges, relative-time timeline prefixes and detail pane. CLI `stats` shares the
same visual helpers (`format_visual_summary`) unless `--json` is requested. Panels are borderless (dotted `┄` title/separators and `┊` vertical separators, no outer box);
composer uses a dotted top rule and `❯` prompt with a line-range hint when wrapped; collapsed
cells are one dim line, body text stays bright, collapsible content is dim. The welcome screen
animates only while empty (dot wave). The TUI enables mouse capture: cell/reasoning headers are clickable to toggle expansion, wheel scrolls
the transcript or moves overlay selection, picker rows select and apply on second click, and
overlay rows select. Transcript items are rendered through a width-keyed cache in `App`
(`RenderCache`: per-item fingerprint incl. spinner/expanded state, rendered lines and cell
header offsets); only changed items re-render, and only the visible line window is cloned/highlighted.
The layout has no side tab panel: header, transcript (user/assistant/reasoning/cells with
expandable code/output/tables; assistant Markdown rendered by `markdown.rs` using
`pulldown-cmark` into styled Ratatui lines with wrapping, headings, emphasis, inline/block code,
lists, quotes, links, rules and task markers), a two-line near-composer info strip (model/effort/mode/compact
context/cost on line 1; live bindings summary, cell count, peer presence/plan and conflict marker on
line 2), composer and footer. Header/info/footer lines are width-fitted with styled-span
truncation; running header shows a spinner and elapsed seconds; footer shows temporary notices
(6 s), queue/scroll state, and adaptive key hints. Streaming events keep the user's scroll
position; `Ctrl+End` follows the bottom again and `Down` at the bottom re-enables auto-scroll.
Composer supports `Ctrl+U` clear, `Ctrl+W` delete-word, `Alt/Ctrl+↑/↓` input history, and a
`lines a-b/n` title for wrapped input. Transcript scroll has a right-side scrollbar, position
in footer, and clickable `↓ N new lines` marker. Cells auto-expand on failure/conflict (success
stays collapsed); `Ctrl+O` toggles all and mouse click toggles one. Overlays: `/peers` is a
sectioned Peers/Events/Messages/Alerts viewer with live filter and detail pane; `/stats` is a
metrics overlay with aggregate header + recent turns (`/stats text` prints plain summary);
`/queue` manages follow-ups (edit/reorder/send-next/delete). `Ctrl+F` or `/find` opens a live
transcript search bar with highlight and match navigation. Session/resume pickers and header
show peer name/role when present. Secondary content moved into centered filterable overlays:
`/model` `/effort` `/tool` (F2/F3/F4), `/resume` (non-archived sessions), `/sessions` (all
sessions; Enter resume, Ctrl+A archive/unarchive, Ctrl+D/Delete twice delete), `/context`
(view items; Ctrl+D/Delete removes, `/restore` restores `last_good.json`), and `/peers` (online peers by name/role +
plan/last edit, recent workspace events, persistent messages, alerts). SESSION metadata has `archived: bool`; archived sessions are
hidden from `/resume` and can be managed/unarchived from `/sessions` or the CLI.
Slash commands handle session CRUD, archive/delete, model/effort/tool changes, `/run` user cells,
peer `/plan` and `/say`. Typing `/` opens a live slash-command palette above the composer
(usage + description, substring filter on name/usage, ↑/↓ wrapping selection, Tab completion with
a trailing space for argument-taking commands, Enter run, Esc clear); the palette hides once
whitespace introduces arguments. PTY smoke checks exercised rendering, pickers, slash palette,
session archive/delete, a streamed JS turn, `/run bash` and help.

### ACP (`crates/acp`)

One reader thread + dispatch loop over an mpsc channel; idle sessions live in a map, a
`session/prompt` moves the session into a turn thread and streams `session/update` notifications
via a mutex-guarded stdout writer; `session/cancel` cancels the matching token from the dispatch
loop; `session/close` cancels and drops the session after the turn returns. Supported methods and
update shapes are documented in `README.md`; `session/list` paginates 50 entries; config options
expose magpie models and effort levels; no MCP bridge/images/replay.

### CLI (`crates/cli`)

Clap subcommands: `tui` (default, `--name/--role`), `exec` (text or `--json` event lines,
`--peer`, `--name/--role`, session resume/create, `ctrlc` cancellation), `sessions`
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
- TUI client is single active session per process (multi-session concurrency = multiple processes
  + peering).
- ACP has no MCP bridge, image prompts, or historical replay; Windows/macOS CI jobs are defined
  but only Linux has been exercised locally in this environment.

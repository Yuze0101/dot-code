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
crates/core                agent loop, transcript type, provider clients, code-mode runtime
crates/host                home/config, session metadata + lock, magpie discovery, mode choice
crates/peering             file-based lock-free peer state, snapshots, diffs, messages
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
- `provider/mod.rs`: canonical `ProviderRequest { instructions, items, tools, trace, cancel }`,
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
5. Otherwise write `pending.json` and execute tool calls in order. For each call:
   - parse/validate `CellArgs` against the mode manifest;
   - `help` is host-side (prompt probe cache);
   - for editing calls, run the optimistic peering check; conflicts become tool output without
     execution;
   - snapshot workspace metadata and declared-file contents (when peering), execute the cell,
     publish changed paths + diff/hash + summary, and append any after-the-fact overlap warning;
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
  tail), sets `DOT_CODE_EXE`, puts the worker in its own Unix process group, and reads frames on
  a reader thread so timeouts can kill the whole group. Drop/`kill` always kills the process
  group.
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
- `SessionMeta`: id, title, cwd, timestamps, tool, model, effort, turns, calls.
- `Session::create/open` takes an exclusive `fs2` lock on `sessions/<id>/.lock` (only to protect
  one session's transcript, not for peer coordination), writes/reads `meta.json`, and owns a
  `FileTranscriptStore`.
- Atomic writes use temp file + flush/sync + rename. `FileTranscriptStore` maintains
  `transcript.json`, `last_good.json`, `pending.json`, and `journal.jsonl`.

## Lock-free peering (`crates/peering`)

Stateless file protocol; no daemon/broker/shared memory/locks.

```text
$DOT_CODE_HOME/peers/<sha256(canonical workspace)[..16]/
  members/<session-id>.json     MemberInfo: pid, status, plan, generation, updated_at, changes[<=32]
  messages/<to>/<ts>-<uuid>.json Message {id, from, to, text, timestamp_ms}
$SESSION/outbox.md              published plan (<=1 KiB)
$SESSION/peer/delivered.json    delivered message IDs
```

- Only the owner writes its `members/<id>.json` (atomic rename). Readers ignore malformed files.
- Presence TTL is 30 s; offline/stale members stay readable for change checks and display;
  records older than 24 h are cleaned up on open.
- `PeerSession::capture()` refreshes own state, reads other members + inbox, builds a bounded
  untrusted `<peers>` digest (plans, recent changes, unread messages, overlap warnings), takes a
  `Watermark { workspace metadata snapshot, peer generations, timestamp }`, and returns message
  IDs to acknowledge.
- `check_edit(watermark, editing_paths)` normalizes/validates paths (reject absolute and `..`),
  compares current metadata to the watermark snapshot (external/local stale detection), and scans
  peer members whose generation advanced since the captured generation for overlapping changed
  paths (or expired history). On conflict it returns the peer diff (≤4 KiB) when available.
- `publish_change(watermark, record)` bumps generation, prepends a record, updates the watermark
  snapshot for changed paths, and checks peers whose generation advanced since the watermark for
  path overlap → returns an after-the-fact warning.
- Workspace snapshots walk files ignoring `.git`, `target`, `node_modules`, etc. with a 50k-file
  cap; beyond the cap, change publication falls back to declared `editing` paths only.
- Known accepted tradeoff: without a lock, two sessions can pass `check_edit` in the same
  instant; the after-the-fact overlap warning covers both sides and the agent re-reads.

## Frontends

### TUI (`crates/tui`)

Ratatui 0.30 + Crossterm 0.29; `App` owns an idle `Handle { Session, CodeModeRuntime,
PeerSession }`. On submit the handle moves to a worker thread running `Session::run_turn`; events
return through an mpsc channel while the UI stays responsive, supports cancel (`CancelToken`), and
queues follow-ups until `Done` restores the handle. Periodic polling refreshes peers/sessions;
models are loaded from magpie at startup/F5/`/model refresh` (failure is non-fatal and shown).
The layout has no side tab panel: header, transcript (user/assistant/reasoning/cells with
expandable code/output/tables; assistant Markdown rendered by `markdown.rs` using
`pulldown-cmark` into styled Ratatui lines with wrapping, headings, emphasis, inline/block code,
lists, quotes, links, rules and task markers), a two-line near-composer info strip (model/effort/mode/context/
cost on line 1; live bindings summary, cell count, peer presence/plan and conflict marker on
line 2), composer and footer. Secondary content moved into centered filterable overlays:
`/model` `/effort` `/tool` (F2/F3/F4), `/resume` (non-archived sessions), `/sessions` (all
sessions; Enter resume, Ctrl+A archive/unarchive, Ctrl+D/Delete twice delete), `/context`
(view items; Ctrl+D/Delete removes, `/restore` restores `last_good.json`), and `/peers` (members,
plans, edits, messages, alerts). SESSION metadata has `archived: bool`; archived sessions are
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

Clap subcommands: `tui` (default), `exec` (text or `--json` event lines, `--peer`, session
resume/create, `ctrlc` cancellation), `sessions` (list/show/rename/rm/export), `peer`
(list/say), `acp`, `code-mode` (list/check), and internal `rg` fallback (uses `ignore` +
`regex` + globs for common `rg` flags).

## Packaging (`crates/xtask`)

`stage` copies worker `plugin.toml`s into `<target>/<profile>/code_modes/<id>.toml`; `bundle`
assembles a self-contained directory with the main binary, three worker binaries, manifests,
licenses/notices, and optional `shell/niu(.exe)` from `DOT_CODE_NIU` or PATH. Worker manifests
resolve `../dot-code-<id>` relative to `code_modes/`, so everything beside the main binary works
from any directory.

## Known limitations (v1)

- Peering is cooperative: it cannot stop undeclared writes or external tools, and there is a
  small same-instant optimistic race accepted by design.
- No private snapshots / cross-peer undo; use Git.
- Provider support is magpie-only (no in-app OAuth/key management); Responses is the default
  API shape, Chat and Anthropic clients are ported and available through the same `Connection`.
- Code-mode v1 is Bash, JavaScript (no TypeScript), SQL; OCaml/Starlark/C++ are intentionally out.
- TUI client is single active session per process (multi-session concurrency = multiple processes
  + peering).
- ACP has no MCP bridge, image prompts, or historical replay; Windows/macOS CI jobs are defined
  but only Linux has been exercised locally in this environment.

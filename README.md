# Dot Code

Dot Code is a token-efficient coding agent harness built around the ideas of Microsoft
[Freehand](https://arxiv.org/abs/2612.02442) and
[Freehands](https://github.com/zachgrayio/freehands):

- the model works through pluggable **code modes** (Bash, JavaScript, SQL) instead of a pile
  of single-purpose JSON tools,
- **self-managed context**: `transcript.json` is editable on disk and is the source of truth,
- a small **meter** appended to context after each step,
- **lock-free peering** for several sessions sharing one checkout without Git worktrees,
- a Claude-Code-style terminal UI, headless `exec`, and an **ACP v1** stdio server.

The rewrite targets Linux, macOS and Windows with Cargo only. See `GOAL.md` for the locked v1
scope and anti-drift rules.

## Quick start

Requirements: Rust stable and Cargo, plus a running local magpie gateway for real model calls. Dot Code itself does not manage
provider logins or API keys: it talks to magpie at `http://127.0.0.1:3425/v1` by default.

```sh
# build everything, including the three code-mode workers
cargo build --workspace

# stage worker manifests beside the debug binaries for local development
cargo run -p dot-code-xtask -- stage --profile debug

# verify code-mode handshakes
target/debug/dot-code code-mode check
target/debug/dot-code code-mode list

# TUI (default command)
target/debug/dot-code
# or: target/debug/dot-code tui [--session ID] [--cwd PATH] [--tool auto] [--model ID]

# one headless turn
target/debug/dot-code exec "Inspect this repository and summarize the architecture"
target/debug/dot-code exec --tool javascript "Parse data.json and print the largest entries"

# sessions and peers
target/debug/dot-code sessions list
target/debug/dot-code stats [--session ID] [--cwd PATH] [--json]
target/debug/dot-code sessions show <id>
target/debug/dot-code sessions export <id>
target/debug/dot-code peer list [--all] [--json]
target/debug/dot-code peer show <name|id>
target/debug/dot-code peer log [--since <event-id>] [--limit N]
target/debug/dot-code peer inbox [--all]
target/debug/dot-code peer say --to <name|id|all> "please keep off src/parser.rs"
target/debug/dot-code peer label --session <id> --name parser --role "refactor parser"
target/debug/dot-code peer help

# give sessions readable identities visible to peers
target/debug/dot-code exec --peer --name parser --role "refactor parser" "fix the parser"
```

`DOT_CODE_HOME` overrides the data directory (default `~/.dot-code`). `MAGPIE_GATEWAY`,
`MAGPIE_ADDR`, or `config.json`'s `gateway` override the gateway URL. `DOT_CODE_CODE_MODES_DIR`
adds extra directories containing `*.toml` manifests or `<id>/plugin.toml` bundles.

## Code modes

| Mode | Runtime | Notes |
|---|---|---|
| `bash` | system Bash, plus bundled **niubash** (`niu`) when present | fresh shell per call; syntax diagnostics; `rg` fallback via `dot-code rg` |
| `javascript` | embedded **V8** + `oxc` | persistent notebook, `bindings`, `stack`/`pop`, `diagnostics`, managed jobs; JavaScript only (no TypeScript) |
| `sql` | embedded **DuckDB** | persistent in-memory database, 512 MB cap, no disk spill, table previews/table cache; no `pop` |

Workers are separate executables speaking **protocol v1** (4-byte big-endian length + UTF-8 JSON
over stdin/stdout, program output in a separate file). A worker is described by
`plugin.toml` (`name`, `protocol`, `command`, `capabilities`, `editor`, …). The host starts
workers as their own process group on Unix and kills the whole group on timeout/reset/exit. Code
runs as your user without a sandbox or confirmation prompt.

Each tool call is `{action, code, description, editing, timeout_s}`:
`eval` (live state/edits), `inspect` (read-only disposable worker), `stack`/`pop` (notebook
history where supported), and `help` (host-side full instructions). In Auto mode the model gets
one tool per discovered code mode plus the short selection guide; a single mode exposes just
that tool and includes its instructions up front.

On Windows, `niubash` is the preferred shell when bundled under `<bundle>/shell/niu.exe` (the
packager copies it if `DOT_CODE_NIU` or `PATH` provides it). Set `DOT_CODE_NIU` or
`DOT_CODE_BASH` to override; otherwise the worker falls back to Git Bash (WSL stubs are
rejected).

## Self-managed context (SELF)

Each session lives in `$DOT_CODE_HOME/sessions/<uuid>/`:

```text
meta.json          session metadata (cwd, title, tool, model, effort)
transcript.json    editable model working transcript — the source of truth
last_good.json     last provider-accepted/valid transcript for rollback
pending.json       crash checkpoint; discarded and journaled on next load if left over
journal.jsonl      append-only audit events
outputs/           full cell output files and job logs
outbox.md          plan source of truth for peers
metrics/turns.jsonl per-turn harness telemetry (JSONL; see below)
peer/seen.json     digest cursor + read message IDs (owner-written)
peer/profile.json  optional peer name/role set by `peer label`
tmp/               private session temporary directory (DOT_CODE_SESSION_TMP)
effort             optional model-managed reasoning effort knob (auto/low/medium/high/...)
.lock              per-session exclusive lock (not a peering lock)
```

Reasoning effort `auto` in the TUI means "omit the reasoning field and use the provider/model
default" — it is not a meta-tool. Without adding any new tool, the model can change its own effort
for the next request using its existing code-mode file helpers: the prompt tells it the
`$SESSION/effort` file path and supported levels; it writes `auto` or a level there, and the agent
re-reads the file before every model request and rebuilds the provider config if it changed.
A user `/effort` / ACP effort change removes that file and takes precedence.

The harness writes the transcript after each step. If you edit `transcript.json` externally,
the next request reloads it, validates it, and uses your version. An invalid edit is reported
and ignored; if the provider rejects a request with 400/422 or an unpaired-tool error, the
harness restores `last_good.json`, keeps the current user turn, and retries once. Harness
instructions, the working directory environment, the token meter and the peer digest are added
only on the wire — never written into `transcript.json` except the short `[harness] step …` meter
line the prompt describes.

## Harness metrics

`crates/core/src/metrics.rs` records one JSON line per model turn in
`$SESSION/metrics/turns.jsonl`. It is written automatically by `exec`, `tui`, and `acp` (no
model tool and no extra prompt), and stores metadata/aggregates only; full cell code and outputs
stay out of the metrics file:

- turn: session, status (`completed`/`cancelled`/`error`/`incomplete`), duration, steps, cost,
  context tokens, model, exposed code modes, auto/fixed tool selection, effective effort
- requests: per-request step/attempt, duration, first-delta latency, tokens, returned tool call
  count, text/reasoning character counts
- tool calls: code mode (`bash`/`javascript`/`sql`), action (`eval`/`inspect`/`stack`/`pop`/
  `help`/`invalid`/`unknown`), status, duration, conflict/post-hoc flag, code chars/lines,
  truncated description, requested timeout, editing path count, output chars, bindings count
  and table flag
- events: stale/post-hoc conflicts, provider retries/errors, context reloads/rollbacks, effort
  changes, token usage

`dot-code stats [--session ID] [--cwd PATH] [--json]` shares the same visual components by
default (bars, sparkline, KPI summary), with `--json` for machine output. Use it to aggregate
across sessions and see
which models, code modes, actions, durations and token patterns the model actually prefers. A
recorder dropped mid-turn (panic/early error) still appends an `incomplete` record.

## Lock-free peering (swarm environment)

Several sessions in the same checkout share one **workspace event field** under
`$DOT_CODE_HOME/peers/<workspace-hash>/`, with no daemon, no reservations, no waits, no shared
memory and no new model tools. The same design is meant to span 1 to about 50–100 concurrent
local sessions:

```text
events/<YYYYMMDD-HH>/<ns>-<uuid>.json   immutable events: join/leave/plan/edit/message/note
members/<session-id>.json               owner-written status projection (heartbeat + PID check)
$SESSION/outbox.md                      plan source of truth (<=1 KiB)
$SESSION/peer/seen.json                 digest cursor, read messages, published plan
$SESSION/peer/profile.json              optional name/role
```

- **Immutable event field**: one file per event, written with temp file + atomic rename; no
  cross-process append lock. IDs sort by nanosecond timestamp. Hourly buckets avoid huge
  directories; buckets older than 7 days are removed opportunistically on open/capture.
- **Member snapshots**: each session atomically rewrites its own member record (name, role, pid,
  status, outbox plan, generation, last edit summary, recent change ring). A background heartbeat
  refreshes `updated_at` every 5 s; same-machine presence also checks PID liveness, so a slow
  model thinking for minutes is not reported offline. Offline records are cleaned after 24 h and
  deleting a saved session (`sessions rm`, TUI delete) removes its member record immediately.
- **Identity**: `SessionMeta` has optional `name`/`role` (`exec`/`tui`/`acp` accept
  `--name`/`--role`; `peer label` updates the owner profile). `peer list/show/say` resolve a full
  session ID, unique ID prefix, or exact name; duplicate names return candidate IDs instead of
  guessing.
- **Plans and history**: `$SESSION/outbox.md` remains the single source of truth; changes publish
  a `plan` event. Editing cells publish an `edit` event with declared paths, hashes, summary, and
  a bounded unified diff (<=4 KiB). Messages and broadcasts are `message` events with
  `to: <session-id> | "*"`, stored persistently until TTL cleanup rather than deleted on ack;
  `$SESSION/peer/seen.json` tracks read message IDs and the digest cursor.
- **Fixed-budget digest**: before each model request the host builds a wire-only `<peers>`
  snapshot capped at 4000 characters: own identity, online peer count, up to 8 recently active
  peers (name/role/status/truncated plan), up to 5 unread messages, up to 8 new non-message
  events since the digest cursor, explicit omission counts, and query hints. There is no fuzzy
  relevance ranking; conflicts are authoritative in tool results, not in the digest.
- **Optimistic stale-write rejection**: before an editing call with `editing: [...]` the host
  checks (1) declared path fingerprints against the bounded small-repo metadata snapshot captured
  before the model request and (2) `edit` events from other sessions published after the request
  event cursor whose paths overlap. Stale calls do not run; the model receives `[conflict]` with
  the peer diff and can re-read/replan.
- **After-the-fact overlap notice**: because there is no lock, two sessions can pass the check
  at the same instant. Publishing then detects overlapping peer edit events and returns/appends a
  `[peer conflict]` warning so both agents re-read.
- **Scale**: the per-cell hot path has no full-workspace scan; publishing compares only declared
  `editing` paths against their baseline. The request snapshot is bounded to 2000 files; larger
  or external/undeclared changes degrade to best-effort detection. Event queries scan only the
  relevant hour buckets and limits; member reads are O(N) small JSON files.
- **Agent perception without new tools**: workers inherit `DOT_CODE_EXE`,
  `DOT_CODE_SESSION_ID`, `DOT_CODE_SESSION_DIR`, `DOT_CODE_WORKSPACE` and a private
  `DOT_CODE_SESSION_TMP` directory. The wire-only prompt tells the model it may be alone or one
  of several concurrent sessions (including identical agents on the same task or role) that can
  change files while it works, explains the capabilities and points to
  `$DOT_CODE_EXE peer help`:
  `peer whoami`, `peer list [--all] [--json]`, `peer show <name|id>`,
  `peer log [--since ID] [--limit N] [--kind K] [--from ID]`,
  `peer inbox [--all] [--unread]`, `peer say --to <name|id|all> "..."`,
  `peer label --name ... --role ...`, and `peer plan "..."`. Agents call these with their
  existing Bash/JS tools; no `peer_*` model tool is added. There is no required coordination
  workflow: planning, messaging, waiting or just editing is the model's choice.
- **Shared non-file resources**: build caches, ports, databases and git index are shared outside
  file peering. The environment provides per-session paths/`DOT_CODE_SESSION_TMP` and says so in
  the prompt; coordinating them is left to agents.
- **Honest guarantees**: declared overlapping writes that become stale are rejected before
  execution with a diff; same-instant races may still write last-wins but produce an
  after-the-fact notice; external, undeclared, or large-workspace changes are best-effort only.
  No private snapshots or cross-peer undo are kept; use Git for history. Invalid paths
  (absolute, `..`, etc.) are rejected. Separate `DOT_CODE_HOME` directories do not discover each
  other.

## TUI

`dot-code` opens a full-screen Ratatui TUI with a restrained, border-light visual language
that follows the terminal theme: dot-matrix marks are reserved for brand identity (dot-matrix
crisp lit-dot `DOT CODE` wordmark on the welcome screen, `⠿ dot-code` header badge and breathing
dot spinner);
data uses shade-density bars (`░▒▓█`) and block sparklines (`▁▂▃▄▅▆▇█`); overlays are borderless
with dotted `┄/┊` rules instead of boxes. The first line of the chrome is: colors are mostly
the terminal default foreground with restrained ANSI semantic colors (green success, red error,
yellow warning/conflict, cyan accent) and bold/dim/reverse for hierarchy. A compact header has
the brand badge plus title/name/cwd/id only when they add distinct information (a default title
matching the workspace basename or the `dot-code` brand is omitted); while a turn runs, a status line appears at the bottom
above the info strip (dot spinner + Claude-style active verb + elapsed/token count, with a slow
Codex-style brightness shimmer on the active verb);
workspace basename and short id appear in the header; a compact single-line info strip above the
composer shows only core metrics: model + code mode, context progress bar/percentage (token
details only when wide), and online/total peers plus a conflict marker. Full metrics live in
`/stats` and the stats CLI. Transcript cell output is visualised: diff lines are colored (+ green/- red, @@ accent), JSON
outputs are pretty-printed and token-colored, SQL/table previews use box-drawn aligned columns,
and cell headers show file edit stats (`✎ path (+A -R)` / `✎ N files (+A -R)`, with
`+N/-M` fallback) and output size; expanded code uses lightweight
syntax coloring for JavaScript/SQL/Bash/JSON. Transcript cells distinguish actions subtly: `eval` uses normal success/error glyphs, `inspect` uses a dim `◇` probe marker, `stack`/`pop` use dim `≡`/`↩` one-liners, and `help` uses dim `?`; probe/notebook/help cells show only a one-line preview when collapsed and expand on click/`Ctrl+O`. `/stats` and `dot-code stats` also group action categories (`work`, `probe`, `notebook`, `help`, `error`). The transcript uses Unicode-minimal icons; collapsed thinking shows at most two wrapped display
lines followed by a dim clickable `+N lines ▸` row (expanded thinking ends with a clickable
`− collapse ▴` row; `Ctrl+R` toggles all reasoning), and failed/conflict cells auto-expand. Consecutive successful tool calls auto-collapse into a group of up to 5
(`✓ bash ×5 · <batch description> · total ms · ▸`); clicking the group header expands
its calls, and per-call descriptions are optional while the first call of each batch carries
the batch description. Declared `editing` paths (with a unified-diff fallback from cell output)
are collected per call as per-file status/added/removed/diff; expanded cells show each file and
its diff preview, group headers aggregate unique files, and turn end adds a collapsible
`✎ Edited N files (+A -R)` card (expand for per-file stats and diff preview) plus a dim turn
summary (`· Took ... · edited N files +A -R · M calls · P probes · F failed`). Edits persist in
the session `edits.json` sidecar so resumed sessions restore them; `/stats` and `dot-code stats`
include edited-file totals. The empty session shows a designed welcome panel (session/workspace/model summary,
shortcuts, recent sessions). Overlays share thin dim borders, heading titles, reversed selection
bars and detail separators. Success notices are transient footer status (4 s, overwritten by the
next notice); errors and important events stay in the transcript. Collapsed tool cells render
as a single dim line (header only); expand with click or `Ctrl+O`; groups of consecutive calls
collapse into one summary line and expand to indented cells. User messages render as a softly shaded card (`Indexed 236`) with 1-column side margins, 2-column horizontal padding, 1-line top/bottom padding and a cyan `❯`; successful expandable
content (code/output/table) is dim; normal user/assistant body text stays at default brightness;
errors keep semantic red/yellow. The system guidance asks the model to send a brief one/two
sentence message explaining what it is about to do before its first tool call or extended
reasoning, so long runs stay oriented. The welcome screen shows an animated dot wave under the dot-matrix
wordmark while empty and stops redrawing once a conversation starts. Assistant replies are rendered
as Markdown: headings, bold/italic/strikethrough, inline code, fenced code blocks with a gutter,
bullet/ordered lists with task markers, block quotes, links and horizontal rules (tables stay as
readable pipe text). There is no side tab panel; the info strip keeps the essentials visible:

- line 1: model, effort, code mode, compact context tokens/window, short session id and cost
- line 2: conflict marker when needed, cwd, live bindings summary per notebook, cell count and
  peer presence/plan summary

Typing `/` in the composer opens the live **slash command palette** with usage and descriptions
for every command; type to filter, `↑/↓` select (wrapping), `Tab` completes the command name,
`Enter` runs it (argument-taking commands are completed with a trailing space), and `Esc` clears
the input. The palette stays open while the command name has no whitespace.

Mouse support is enabled: **drag to select text and it is copied automatically on release**
(highlighted while selected; `Esc` clears selection). Copy uses the native clipboard helper
(`wl-copy`, `xclip`/`xsel`, `pbcopy`, `clip.exe`) with an OSC 52 terminal fallback for SSH or
multiplexers. A plain click still works: click a cell header (or a collapsed cell-group header) to expand/collapse it,
wheel scrolls the transcript (or moves selection inside pickers and overlays), click picker
rows to select and click again to apply, and click rows in `/peers` or `/stats` to select them.
`Shift+drag` remains available for terminal-native selection. Failed/conflicting cells auto-expand; successful cells stay collapsed
(click header or `Ctrl+O` toggles all). A right-side scrollbar, `scrolled x/y` footer hint and a
clickable `↓ N new lines` marker make off-bottom reading clear.

Interactive overlays (also reachable from the slash palette):

- `/model`, `/effort`, `/tool` (F2/F3/F4): centered filterable pickers with `↑/↓`, `PgUp/PgDn`,
  type-to-filter, `Enter` apply, `Esc` cancel. Current item is marked `*`.
- `/resume` (picker) or `/resume <id|prefix>`: resume a non-archived saved session.
- `/sessions`: session manager picker showing all sessions with `[archived]`/`(current)` markers.
  `Enter` resumes selected, `Ctrl+A` archives/unarchives selected, `Ctrl+D` or `Delete` twice
  deletes selected (active session cannot be deleted).
- `/context`: browse `transcript.json` items; `Ctrl+D` or `Delete` removes the selected item
  (undo with `/restore` from `last_good.json`).
- `/peers`: sectioned swarm observer (Peers / Events / Messages / Alerts) with live filter,
  selected-item detail pane (full plan, event data, message body, conflict text) and mouse/keyboard
  selection.
- `/stats`: harness metrics overlay with aggregate header (turns, time, requests, tokens,
  conflicts, tool counts) and recent turns; each turn shows model, steps, requests, tool:action
  usage, durations, tokens and conflicts. `/stats text` prints the plain summary instead.
- `/queue`: manage queued follow-up messages — `Enter` edits the selected item back into the
  composer, `Alt+↑/↓` reorders, `Ctrl+Enter` moves it to the front (sent next), `Delete`/`Ctrl+D`
  removes.
- Search: `Ctrl+F` or `/find <text>` opens a live search bar in the footer; matches are
  highlighted in the transcript, `↑/↓` or `Enter` jumps across them, `Esc` closes.

Archive/delete can also be done directly: `/archive [id|prefix]` (no id archives current session),
`/unarchive <id|prefix>`, `/rm [id|prefix]` (no id opens the sessions manager), and headless CLI
`sessions archive <id>`, `sessions unarchive <id>`, `sessions rm <id> --yes`.

Image input: `Ctrl+V` reads an image from the OS clipboard (Wayland `wl-paste`, X11 `xclip`,
macOS `pngpaste`, Windows PowerShell) and attaches it to the composer; pasting or dragging an
image file path (including `file://` URIs) also attaches it. Attachments show as `◆ name W×H size`
chips above the input, accept up to 8 images per message (input limit 20 MB, prepared/resized
within 4 MB), send as canonical `input_image` blocks across Responses/Chat/Anthropic, stay in
`transcript.json` as data URLs, and can be removed with `Backspace` on an empty composer or
`Esc`/`Ctrl+C` clearing the input. Image-only messages are allowed.

Keys: `Enter` send, `Ctrl+J` or `Alt+Enter` newline, `Esc` cancel turn / clear input,
`Ctrl+C` cancel or quit, `Ctrl+Q` quit, `Up/Down/PageUp/PageDown` scroll (streaming no longer
snaps you back while scrolled up), `Ctrl+End` follow the bottom again, `Home/End` move the
composer cursor, `Ctrl+V` paste image/text, `Ctrl+U` clear the line, `Ctrl+W` delete the previous word, `Ctrl+O`
expand/collapse cells, `Ctrl+R` expand/collapse reasoning (or click a reasoning block), `Alt/Ctrl+↑/↓` composer input history, `Ctrl+F` transcript search, `F2`
model picker, `F3` effort picker, `F4` code mode picker, `F5` refresh. Inside a picker: type to
filter, `↑/↓` or `PgUp/PgDn` select, `Enter` apply, `Esc` cancel, `Backspace` edit the filter.
The composer title shows `lines a-b/n` for wrapped/multiline input. The header shows session
name when set, plus a right-aligned running status/spinner/timer; header, info strip and footer
are width-clipped. Footer notices are temporary priority text (6 s). The info strip shows
compact context counts (e.g. `~3.8k/1M`) and keeps the conflict marker visible. Transcript
rendering is cached per item/width, so streaming only re-renders the changing item and long
sessions scroll without re-wrapping every Markdown/cell block. Session/resume pickers display
peer name and role when present.

Commands: `/help`, `/new [title]`, `/sessions`, `/resume [id|prefix]`, `/rename <title>`,
`/rm [id|prefix]`, `/archive [id|prefix]`, `/unarchive <id|prefix>`, `/model` (or `/model refresh`,
`/model <id>`), `/effort` (or `/effort <level>`), `/tool` (or `/tool <auto|mode>`),
`/run <tool> <code>`, `/context`, `/clear`, `/drop <n>`, `/restore`, `/stats [text]`, `/find <text>`,
`/queue`, `/peers`, `/plan <text>`, `/say <id> <text>`, `/refresh`, `/quit`. `/stats` prints the
current session's harness metrics summary (model, code modes, actions, durations, tokens) into the
transcript when given `text`, or opens the stats overlay by default.

## ACP v1

`dot-code acp [--tool auto] [--model ID] [--effort LEVEL]` serves Agent Client Protocol v1 over
newline-delimited JSON-RPC on stdin/stdout. Example editor registration:

```json
{
  "agent_servers": {
    "Dot Code": { "command": "/path/to/dot-code", "args": ["acp"], "env": {} }
  }
}
```

Supported methods: `initialize`, `auth/status`, `session/new`, `session/load`,
`session/resume`, `session/list`, `session/set_title`, `session/set_config_option`
(`model`, `effort`), `session/prompt`, `session/cancel`, `session/close`, `session/delete`.
Updates stream `agent_message_chunk`, `agent_thought_chunk`, `tool_call`, `tool_call_update`
(with output and path locations), and `usage_update`. Not in v1: MCP server bridge, image
prompt parts, replaying historical updates on `session/load`.

## Repository layout

```text
crates/protocol            code-mode v1 wire types, framing, manifest metadata
crates/workers/{bash,javascript,sql}   worker executables
crates/core                agent loop, SELF transcript, provider clients, code-mode host, metrics
crates/host                sessions, config, magpie discovery, mode selection
crates/peering             event field, members, messages, digest, optimistic conflicts (modular)
crates/acp                 ACP v1 stdio server
crates/tui                 Claude-style Ratatui TUI
crates/cli                 `dot-code` binary (exec / tui / sessions / peer / acp / code-mode / rg)
crates/xtask               staging and release bundle helper
docs/ARCHITECTURE.md       detailed design
GOAL.md                    locked v1 scope and milestone tracker
```

## Development and tests

```sh
cargo fmt --all -- --check
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets   # optional
```

The end-to-end tests in `crates/cli/tests` start an in-process fake magpie server and drive the
real `dot-code` binary and real worker executables (no network or real credentials). Build the
workspace first so worker binaries exist. They cover Bash/JavaScript/SQL turns, SELF external
edits and provider-rejection rollback, two-process peering stale rejection + replan, the peer
environment CLI/worker env path, harness metrics + `stats` CLI, and the ACP lifecycle. Peering tests include 50-thread stress
and fixed-digest-budget checks. Windows uses Git Bash or bundled niubash for the Bash worker.

Release packaging:

```sh
cargo build --release --workspace
DOT_CODE_NIU=/path/to/niu cargo run -p dot-code-xtask -- bundle --profile release --out dist/dot-code
```

The bundle contains `dot-code`, `dot-code-{bash,javascript,sql}`, `code_modes/*.toml`,
`shell/niu` (when provided), `LICENSE`, `THIRD_PARTY_NOTICES.md`, and `licenses/`.

## License

MIT. See `LICENSE`, `licenses/` and `THIRD_PARTY_NOTICES.md`.

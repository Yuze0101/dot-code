# Dot Code

Dot Code is a token-efficient coding agent harness: the model works through pluggable **code
modes** (Bash, JavaScript, SQL) instead of a pile of single-purpose JSON tools, keeps its
context in an editable `transcript.json` (SELF), peers with other sessions over plain files,
and ships a Claude-Code-style TUI, headless `exec` and an **ACP v1** server.

Linux and macOS; Rust only. Windows builds are temporarily disabled while the DuckDB/V8 MSVC
link conflict is resolved.

## Install

```sh
# crates.io (installs dot-code and its three worker binaries in one package)
cargo install dot-code-cli

# npm / bun (postinstall downloads the prebuilt bundle for your platform)
npm install -g dot-code-cli
bun add -g dot-code-cli

# or grab dot-code-<triple>.tar.gz|zip from the GitHub release and run the bundled dot-code
```

The whole harness ships as one crates.io crate, `dot-code-cli` (library `dot_code`, binaries
`dot-code`, `dot-code-bash`, `dot-code-javascript` and `dot-code-sql`). `dot-code` finds its
workers beside itself (`code_modes/*.toml` next to the binary, or `DOT_CODE_CODE_MODES_DIR`)
and falls back to manifests embedded in the binary, so `cargo install dot-code-cli` works without
a staged `code_modes/` directory. Run `dot-code` with no arguments for the TUI.

It talks to a local magpie gateway at `http://127.0.0.1:3425/v1` by default
(`MAGPIE_GATEWAY`, `MAGPIE_ADDR` or `config.json` `gateway` override it); no provider logins
or API keys are managed in-app.

## Quick start

```sh
dot-code                       # TUI (new session; add --session <id|prefix> to resume)
dot-code exec "Inspect this repository and summarize the architecture"
dot-code exec --tool javascript "Parse data.json and print the largest entries"
dot-code code-mode check       # verify the three worker handshakes
dot-code sessions list
dot-code stats [--json]
dot-code peer list
dot-code acp                   # ACP v1 stdio server
```

`DOT_CODE_HOME` overrides the data directory (default `~/.dot-code`).

## Code modes

| Mode | Runtime | Notes |
|---|---|---|
| `bash` | system Bash, plus bundled **niubash** (`niu`) when present | fresh shell per call; syntax diagnostics; `rg` fallback via `dot-code rg`; managed jobs via the `job` helper |
| `javascript` | embedded **V8** + `oxc` | persistent notebook, bindings, `stack`/`pop`, diagnostics, managed jobs; no TypeScript |
| `sql` | embedded **DuckDB** | persistent in-memory database, 512 MB cap, no disk spill, table previews; no `pop` |

Each call is `{action, code, description, editing, timeout_s}` with actions `eval`, `inspect`
(read-only disposable worker), `stack`/`pop` and `help`. Auto mode exposes one tool per
discovered mode plus a short selection guide. Workers are separate executables speaking
protocol v1 over stdin/stdout; code runs as your user without a sandbox or approval prompt.

## Self-managed context (SELF)

Each session is a directory under `$DOT_CODE_HOME/sessions/<uuid>/`:

```text
transcript.json   editable working transcript — the source of truth
last_good.json    last provider-accepted transcript (rollback)
pending.json      crash checkpoint
journal.jsonl     append-only audit events
outputs/          full cell outputs
jobs/             managed job records, events and job logs
outbox.md         plan source of truth for peers
metrics/          per-turn harness telemetry (turns.jsonl)
edits.json        declared-edit summaries/diffs for TUI history
thinking.json     reasoning blocks for TUI restore (never sent back)
effort            model-managed reasoning effort knob (auto/low/medium/high/…)
```

The transcript is reloaded before every model request: edit `transcript.json` on disk and the
next step adopts it. `dot-code` rolls back to `last_good.json` when a provider rejects the
context, and appends a small meter line after each step. `/window <size|off>` overrides the
context window shown to the meter (supports `k`/`m`, e.g. `200k`, `1m`); the footer marks a
manual window with `· manual`.

## Peering (several sessions, one checkout)

Sessions share a workspace through immutable event files — no locks, no worktrees:

```sh
dot-code peer list [--all] [--json]
dot-code peer show <name|id>
dot-code peer log [--since <event-id>] [--limit N]
dot-code peer inbox [--all]
dot-code peer say --to <name|id|all> "please keep off src/parser.rs"
dot-code peer label --session <id> --name parser --role "refactor parser"
dot-code peer plan --session <id> "scope: parser only"
```

Concurrent edits to the same file are rejected before writing (with a diff) and the other
session is notified; after-the-fact overlaps are reported too. Worker cells get
`DOT_CODE_SESSION_ID`, `DOT_CODE_SESSION_DIR`, `DOT_CODE_WORKSPACE`, `DOT_CODE_SESSION_TMP`.

## TUI

`dot-code` (or `dot-code tui [--session ID] [--cwd PATH] [--tool auto] [--model ID]`) opens the
Claude-Code-style TUI. Open sessions are kept as tabs in one process: `/sessions` (aliases
`/resume` and `/ls`; `/sessions <id|prefix>` switches/resumes directly) or `/new` switch/open tabs
without interrupting a running turn in another tab (run turns concurrently; each tab keeps its own
transcript, composer draft, worker runtime, jobs and peer session). `/sessions` annotates open
sessions with live status (`tab N ● running / ✓ new / open`) and switches to the selected one.

TUI features: collapsible turns/activities/diffs, streaming Markdown, a composer slab,
the `/` command palette, overlays (`/model` F2, `/effort` F3, `/tool` F4, `/context`,
`/peers`, `/jobs`, `/stats`, `/sessions`, `/help`), mouse selection auto-copy,
inline images and a Braille `dot code` welcome wordmark. While a turn runs it defaults to a
compact live block: breathing circle + `Working for …`, task description (running instruction
description), colored file-change counts and work counters; below it only the latest instruction
is shown wrapped to at most five dim rows (edits keep diff colors), followed by the latest two
wrapped lines of thinking (same style/color as the expanded reasoning block, continuously updated).
In collapsed mode the streaming/final model body is shown on the bottom thinking status row before
the token count instead of in the transcript body; expanded mode renders it below the detailed
work trace. Click any row to expand the detailed work trace; the expanded running view ends with a
clickable `− collapse` row (Ctrl+O also toggles it). When finished it collapses to `▸ Worked for … · calls ·
N files changed +A -R` with the final answer below.

Above the composer, a running turn shows a background-free thinking row without elapsed time
(in collapsed mode it carries the current model body before `↓ tokens · tok/s`; the collapsed
thinking preview lives in the compact transcript block), and whenever managed jobs exist a
background-free jobs strip sits
between that row and the composer: `● j0004 · session · pnpm dev · 32s` rows (click to open
`/jobs` preselected, `Delete` cancels running jobs there); finished jobs fade as short-lived
toasts in the strip, and an idle session also gets a 4s footer notice. `/jobs` detail tails show
a scrollbar when they overflow.

Typing while a turn is running queues a follow-up: it is shown above the composer (with the
actual queued text and shortcuts), then injected before the next tool call (skipping tool calls
that have not started yet) and before the next model step, so the running turn sees it without
waiting to finish. Press `Shift+←` or `Alt+↑` to pull the last queued message back into the
composer and edit/withdraw it (Codex-style). To **steer** instead, press `Alt+Enter` (works in
ordinary terminals; `Ctrl+Enter` also works where the kitty keyboard disambiguation protocol is
supported): with queued follow-ups it sends the next one immediately, and with draft text it sends
the draft. If a terminal maps Ctrl+Enter to plain Enter, pressing Enter on an empty composer with
queued messages also steers the next one. Steers interrupt the in-flight model response or tool call at
once, append the message to `transcript.json` as a user message, and continue the turn (or start
the next turn if the current one already ended). Mid-turn user messages (steers and queued
follow-ups delivered before the next step) finalize the unfinished live block as a collapsed
`▸ Worked for …` block, show the user message in the transcript, and start a fresh compact
`● Working for …` block below it; both blocks keep the usual click/`Ctrl+O` expand-collapse
behavior. `↑/↓` on an empty composer recalls input
history. Attached images render as a wrapping thumbnail strip above the composer input box (no
inline `[ImageN]` tokens); sent messages show thumbnails without `[1]` captions.

On TUI startup dot-code checks GitHub releases in the background (cached for 24h, failures
cached for 1h) and shows an `↑ vX update` indicator plus a one-time notice when a newer version
is available. Disable it with `"check_updates": false` in `~/.dot-code/config.json` or
`DOT_CODE_NO_UPDATE_CHECK=1`.

Slash commands: `/help` (`/?`), `/sessions [id|prefix]` (aliases `/resume`, `/ls`; no arg opens the
session manager, Ctrl+A toggles archive/unarchive), `/new [title]`, `/rename <title>`,
`/rm [id|prefix]` (alias `/delete`), `/drop [title]`, `/model [id]`, `/effort [level]`,
`/tool [mode]`, `/window <size|off>`, `/run <tool> <code>`, `/context`, `/clear`, `/restore`,
`/stats [text]`, `/find <text>` (alias `/search`), `/peers`, `/swarm <task>`, `/jobs`,
`/refresh` (alias `/reload`), `/quit` (aliases `/exit`, `/q`).
`/help` is generated from the command table; the palette ranks name/alias prefix matches first,
accepts aliases, and an unknown slash command suggests the nearest command instead of reaching the model.

Swarm/shared-field mode is always on: every session joins the worktree field in the same
checkout. `/swarm <task>` submits a task with swarm guidance; the model assesses difficulty and
decides whether to split it across sub-workers (`field spawn`) in the same worktree.

## ACP v1

`dot-code acp [--tool auto] [--model ID] [--effort LEVEL]` serves Agent Client Protocol v1 over
newline-delimited JSON-RPC on stdin/stdout:

```json
{
  "agent_servers": {
    "Dot Code": { "command": "/path/to/dot-code", "args": ["acp"], "env": {} }
  }
}
```

Methods: `initialize`, `auth/status`, `session/new|load|resume|list|set_title|set_config_option|prompt|cancel|close|delete`.
Updates stream `agent_message_chunk`, `agent_thought_chunk`, `tool_call`,
`tool_call_update` and `usage_update`.

## Repository layout

```text
src/lib.rs                  single `dot-code-cli` crate and its public modules
src/protocol/               code-mode v1 wire types, framing, manifest metadata
src/workers/{bash,javascript,sql}/  worker implementations, embedded manifests and prompts
src/core/                   agent loop, SELF transcript, providers, code-mode host, metrics
src/host/                   sessions, config, magpie discovery
src/peering/                event field, members, messages, digest, conflicts
src/app/                    UI-agnostic application services (sessions, context, history, jobs, peers, stats)
src/model/                  shared view-model data + AgentEvent reducer (no I/O)
src/present.rs              shared pure formatting helpers (durations, summaries, tokens)
src/runtime/                UI-agnostic worker/turn orchestration
src/acp.rs                  ACP v1 stdio server
src/tui/                    Ratatui TUI (state / render / commands / welcome; `tui` Cargo feature)
src/cli/                    `dot-code` command implementation
src/bin/                    `dot-code` and `dot-code-{bash,javascript,sql}` binaries
crates/xtask/               private staging and release bundle helper
npm/                        npm wrapper package (`dot-code-cli`)
tests/                      peering, ACP, JavaScript protocol and CLI e2e tests
docs/ARCHITECTURE.md        detailed design
docs/PIXEL-UI-NOTES.md      pixel/dither UI technique notes
```

## Development and tests

```sh
cargo fmt --all -- --check
cargo build --workspace
cargo test --workspace
cargo check --lib --no-default-features   # shared engine/app layers without terminal UI deps
```

End-to-end tests in `tests/` start an in-process fake magpie server and drive the real
`dot-code` binary and workers (no network or credentials): Bash/JS/SQL turns, SELF external
edit + provider-rejection rollback, two-process peering stale reject, harness metrics, ACP.

Release bundle:

```sh
cargo build --release --workspace
DOT_CODE_NIU=/path/to/niu cargo run -p dot-code-xtask -- bundle --profile release --out dist/dot-code
```

`xtask bundle` outputs `dot-code`, `dot-code-{bash,javascript,sql}`, `code_modes/*.toml`,
`shell/niu` (when provided), `LICENSE`, `THIRD_PARTY_NOTICES.md`, `licenses/`.

## License

MIT. See `LICENSE`, `licenses/` and `THIRD_PARTY_NOTICES.md`.

Release process (version bump, tag, bundles, npm publish, secrets, runner labels):
[docs/RELEASING.md](docs/RELEASING.md).

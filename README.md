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
target/debug/dot-code sessions show <id>
target/debug/dot-code sessions export <id>
target/debug/dot-code peer list
target/debug/dot-code peer say --to <session-id> "please keep off src/parser.rs"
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
pending.json       checkpoint written before running tool calls
journal.jsonl      append-only audit events
outputs/           full cell output files and job logs
outbox.md          optional shared plan for peers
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

## Lock-free peering

Several sessions in the same checkout coordinate through plain files under
`$DOT_CODE_HOME/peers/<workspace-hash>/`, with no daemon, no reservations, no waits and no
shared memory:

- **Presence and plans**: each session atomically rewrites its own member record (status,
  `outbox.md` plan, recent change summaries, generation) and periodically refreshes it. Peer
  digests are injected as untrusted wire-only context.
- **Verified changes**: after an editing cell the host compares workspace metadata snapshots
  (or declared paths for large workspaces), hashes changed files, builds a bounded unified diff
  for declared paths, bumps the session generation, and publishes a change record.
- **Optimistic stale-write rejection**: before an editing call with `editing: [...]` the host
  checks (1) current file fingerprints against the snapshot captured before the model request
  and (2) peer generations/changes newer than that watermark. Stale calls do not run; the model
  receives `[conflict]` with a diff and can re-read/replan.
- **After-the-fact overlap notice**: because there is no lock, two sessions can pass the check
  at the same instant. Publishing then detects overlapping peer changes and returns/append a
  `[peer conflict]` warning to both sides so the agent re-reads.
- **Peer messages**: `dot-code peer say` (or `/say` in the TUI) writes a bounded message file to
  the recipient's inbox; delivery is tracked and shown once in the peer digest.
- **Agent negotiation without new tools**: when peering is active the prompt gives the model its
  session ID, the `$SESSION/outbox.md` path and the exact `$DOT_CODE_EXE peer say --session ...`
  command. Agents use their normal Bash/JS file/command helpers to publish plans, message peers
  and reply, then declare `editing` paths; peering supplies the conflict rejection / overlap
  warnings. Negotiation is cooperative and asynchronous (messages arrive on the peer's next model
  request); there are no locks, waits, reservations or automatic merge resolution.

No private snapshots or cross-peer undo are kept; use Git for history. Invalid paths (absolute,
`..`, etc.) are rejected. Separate `DOT_CODE_HOME` directories do not discover each other.

## TUI

`dot-code` opens a full-screen Ratatui TUI styled after Claude Code: a header, streaming
transcript of notebook cells, a two-line info strip directly above the composer, the composer,
and a footer. Assistant replies are rendered as Markdown: headings, bold/italic/strikethrough,
inline code, fenced code blocks with a gutter, bullet/ordered lists with task markers, block
quotes, links and horizontal rules (tables stay as readable pipe text). There is no side tab
panel; the info strip keeps the essentials visible:

- line 1: current model, reasoning effort, code mode, context tokens/window and cost
- line 2: live bindings summary per notebook, cell count, peer presence/plan summary and a
  conflict marker when needed

Typing `/` in the composer opens the live **slash command palette** with usage and descriptions
for every command; type to filter, `↑/↓` select (wrapping), `Tab` completes the command name,
`Enter` runs it (argument-taking commands are completed with a trailing space), and `Esc` clears
the input. The palette stays open while the command name has no whitespace.

Interactive overlays (also reachable from the slash palette):

- `/model`, `/effort`, `/tool` (F2/F3/F4): centered filterable pickers with `↑/↓`, `PgUp/PgDn`,
  type-to-filter, `Enter` apply, `Esc` cancel. Current item is marked `*`.
- `/resume` (picker) or `/resume <id|prefix>`: resume a non-archived saved session.
- `/sessions`: session manager picker showing all sessions with `[archived]`/`(current)` markers.
  `Enter` resumes selected, `Ctrl+A` archives/unarchives selected, `Ctrl+D` or `Delete` twice
  deletes selected (active session cannot be deleted).
- `/context`: browse `transcript.json` items; `Ctrl+D` or `Delete` removes the selected item
  (undo with `/restore` from `last_good.json`).
- `/peers`: browse peers, recent edits/plans, inbox messages and conflict alerts.

Archive/delete can also be done directly: `/archive [id|prefix]` (no id archives current session),
`/unarchive <id|prefix>`, `/rm [id|prefix]` (no id opens the sessions manager), and headless CLI
`sessions archive <id>`, `sessions unarchive <id>`, `sessions rm <id> --yes`.

Keys: `Enter` send, `Ctrl+J` or `Alt+Enter` newline, `Esc` cancel turn / clear input,
`Ctrl+C` cancel or quit, `Ctrl+Q` quit, `Up/Down/PageUp/PageDown` scroll, `Home/End` move the
composer cursor, `Ctrl+O` expand/collapse cells, `F2` model picker, `F3` effort picker,
`F4` code mode picker, `F5` refresh. Inside a picker: type to filter, `↑/↓` or `PgUp/PgDn`
select, `Enter` apply, `Esc` cancel, `Backspace` edit the filter.

Commands: `/help`, `/new [title]`, `/sessions`, `/resume [id|prefix]`, `/rename <title>`,
`/rm [id|prefix]`, `/archive [id|prefix]`, `/unarchive <id|prefix>`, `/model` (or `/model refresh`,
`/model <id>`), `/effort` (or `/effort <level>`), `/tool` (or `/tool <auto|mode>`),
`/run <tool> <code>`, `/context`, `/drop <n>`, `/restore`, `/peers`, `/plan <text>`,
`/say <id> <text>`, `/refresh`, `/quit`.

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
crates/core                agent loop, SELF transcript, provider clients, code-mode host
crates/host                sessions, config, magpie discovery, mode selection
crates/peering             lock-free file peering, snapshots/diffs, messages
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
edits and provider-rejection rollback, two-process peering stale rejection + replan, and the ACP
lifecycle. Windows uses Git Bash or bundled niubash for the Bash worker.

Release packaging:

```sh
cargo build --release --workspace
DOT_CODE_NIU=/path/to/niu cargo run -p dot-code-xtask -- bundle --profile release --out dist/dot-code
```

The bundle contains `dot-code`, `dot-code-{bash,javascript,sql}`, `code_modes/*.toml`,
`shell/niu` (when provided), `LICENSE`, `THIRD_PARTY_NOTICES.md`, and `licenses/`.

## License

MIT. See `LICENSE`, `licenses/` and `THIRD_PARTY_NOTICES.md`.

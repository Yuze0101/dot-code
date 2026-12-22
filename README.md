# Dot Code

Dot Code is a coding agent built around one shell tool, a model-managed
context file, a headless host, and a Native Shell (NSH) application that runs
the same component tree on desktop and in the terminal.

The project is inspired by Microsoft FreeHand and the FreeHand-Rust port, but
its implementation, data model, CLI, and UI stack are independent.

## Workspace

- `crates/core`: agent loop, model providers, Bash execution, context
  validation, events, pricing, and prompts.
- `crates/host`: transparent session storage, configuration, credentials,
  model catalog, trace files, and the headless host API.
- `crates/cli`: the `dot-code` headless command line client.
- `crates/ui`: the NSH application. `App.tsx` mounts the structured workspace
  shell in `src/workspace.tsx`; `ext/dot-code-native` is the Rust `nshm` crate
  exposing the host-backed `Workbench`, including integrated PTY terminals.
- `scripts/e2e`: the repeatable local acceptance fixture for desktop and TUI.

## Development

```sh
cargo build --workspace
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo run -p dot-code-cli -- --help

nsh run crates/ui
nsh run crates/ui --target tui
nsh check crates/ui
nsh test crates/ui
nsh test crates/ui --target tui
```

Default tests use temporary directories and local fake model servers. They do
not require network access or real credentials.

## UI structure

The shared desktop/TUI shell mirrors FreeHand's workbench structure on top of
`nsh-glyph` primitives:

- Left sidebar: new conversation, search, activity inbox, projects and
  sessions with pin, rename, archive, export and delete actions.
- Main header: project/session title, find bar, session menu, workspace menu
  and side-panel toggle.
- Transcript: turn cards, streaming Markdown replies, collapsible work,
  lazy tool output and diffs, change chips and per-message checkpoint rewind.
- Composer: model/effort picker, branch/worktree menu, attachment menu,
  queueing while running, cancellation and retry.
- Right side panel: Changes, Files, Git, Preview, Activity and Context views.
- Terminal dock: integrated PTY terminals owned by the active conversation.
- Settings window and command palette: connection/key management, appearance,
  approval policy, progress/cost settings, skills, usage, workspaces, trash and
  about pages; keyboard shortcuts and app-wide search.

## Model reasoning effort

Reasoning levels belong to the model. Provider catalogs pass through their
reported `reasoning_efforts`; otherwise the host fills them by model family
(OpenAI and Anthropic families plus a generic low/medium/high default for
unrecognized models; known non-reasoning families expose none). The model and
effort pickers show AUTO (omit an explicit effort) plus only the levels the
current model supports.

Per-session effort overrides the connection default, and new sessions inherit
the connection default. Switching models keeps an explicit session effort when
the new model supports it, otherwise clamps it to the nearest supported level
(or clears it when the model has no reasoning levels). Explicit effort changes
are validated against the model's supported levels, and saved values that are
not supported are clamped or omitted before a provider request rather than
sent silently.

## Local end-to-end acceptance

`scripts/e2e/run.sh` runs the desktop and TUI acceptance flows in one command
against a local fake Responses server and an isolated `DOT_CODE_HOME` under
`/tmp/dot-code-ui-e2e`. It needs `nsh`, a Rust toolchain (`cargo` and `rustc`),
`python3`, and `git` on `PATH`, requires no network access or real credentials,
and is not part of the default `cargo test` or `nsh test` runs. The desktop
flow uses the native headless desktop target (`--target macos` on macOS,
`--target linux` on Linux), so it does not need a visible display.

```sh
./scripts/e2e/run.sh
./scripts/e2e/run.sh --captures /tmp/dot-code-captures
```

The command covers:

1. Adding a project by path, trusting it, and starting the first message.
2. Streaming a reply that calls Bash to edit `notes.txt` and produce large
   output.
3. Expanding the turn's work, tool diff and output, and loading the full
   output in chunks.
4. Sending a long-running command, cancelling it, and retrying the turn.
5. Attaching a local image and sending it to the model.

The temporary project, fake server, isolated host data, and screenshots are
removed when the command exits. Pass `--captures <dir>` to copy the desktop
PNG captures and TUI cell JSON captures to `<dir>`.

When `nsh` drives stock Cargo, point `CARGO_TARGET_DIR` at a larger disk
outside the repository so build artifacts do not accumulate in the workspace:

```sh
CARGO_TARGET_DIR=/path/to/large-disk/dot-code-target ./scripts/e2e/run.sh
```

## Data

Dot Code stores data under `~/.dot-code` by default. Set `DOT_CODE_HOME` to
use a different directory. Each session owns a directory containing metadata,
the model-editable context file, its last valid copy, an append-only event
log, complete Bash output files, and one patch per Bash call that changed
files (`changes/`).

Change tracking compares the git working tree after each Bash call with its
state when the run started, so edits that predate a run are not attributed
to it. Outside a git repository no file changes are reported.

User messages may attach PNG, JPEG, GIF, or WEBP images. A session accepts at
most 8 images, each up to 20 MB; larger images are resized locally to the
model's 4 MB output budget before they are stored in `context.json`. In the
desktop and TUI composer, attach images or files from the attach menu, or pass
`--image PATH` (repeatable) to the CLI.

Project `AGENTS.md` files and `.dot-code/skills` are loaded only after the
repository is trusted with `dot-code trust [PATH]`. Use `dot-code untrust
[PATH]` to remove that decision. User instructions live in
`$DOT_CODE_HOME/AGENTS.md`, and user skills live in `$DOT_CODE_HOME/skills`.

Approvals are off by default (`allow_all`). The settings window can switch the
host approval policy to `dangerous` or `ask`; pending approvals and questions
open a waiting gate in the composer.

`dot-code sessions rename ID TITLE` renames a session, and
`dot-code sessions rm ID --yes` moves it to `$DOT_CODE_HOME/trash`.

## License

MIT

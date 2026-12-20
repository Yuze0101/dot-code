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
- `crates/ui`: the NSH application. `App.tsx` mounts the shared TSX component
  tree in `src/workspace.tsx`; `ext/dot-code-native` is the Rust `nshm` crate
  exposing the host-backed `Workbench`.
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
nsh run crates/ui/Showcase.tsx
nsh run crates/ui/Showcase.tsx --target tui
nsh check crates/ui
nsh test crates/ui
nsh test crates/ui --target tui
```

Default tests use temporary directories and local fake model servers. They do
not require network access or real credentials.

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

1. Adding a project directory, checking its git branch, and trusting it.
2. Starting a new chat in that project and writing the first message before a
   session is created.
3. Sending a prompt that streams text, calls Bash to edit `notes.txt`, and
   produces large Bash output.
4. Opening the change summary and diff for the Bash call.
5. Loading the complete output in chunks until the end.
6. Sending a second prompt that starts a long-running command, cancelling it,
   and checking the cancelled divider and retry action.
7. Retrying the cancelled turn and reaching completion.

The temporary project, fake server, isolated host data, and screenshots are
removed when the command exits. Pass `--captures <dir>` to copy the desktop
PNG captures and 120×40 TUI cell JSON captures to `<dir>`.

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
desktop and TUI composer, attach images with the file picker (desktop) or a
local path, or pass `--image PATH` (repeatable) to the CLI.

Project `AGENTS.md` files and `.dot-code/skills` are loaded only after the
repository is trusted with `dot-code trust [PATH]`. Use `dot-code untrust
[PATH]` to remove that decision. User instructions live in
`$DOT_CODE_HOME/AGENTS.md`, and user skills live in `$DOT_CODE_HOME/skills`.

The UI-facing event contract for approvals, questions, tasks and plans,
context usage, reconnect state, and checkpoints is documented in
`docs/host-events.md`.

The Dot Code UI design baseline (v1.1) is documented in `docs/ui-design.md`:
matte tokens and theme values, the five-column workbench, the seven-state
session machine including `WAITING`, the 13 P0 project components plus
`QuestionCard`, explicit degradation rules for unavailable capabilities, and
the gallery/showcase acceptance policy.

## UI components and showcase

P0 project components live in `crates/ui/src/components/` and import only
`nsh`, `nsh-glyph`, and local helpers:

- `ProjectPicker`, `TrustPrompt`, `ModelEffortPicker`, `PlanCard`,
  `PlanHandoff`, `ApprovalCard`, `ThinkingBlock`, `ContextMeter`,
  `CheckpointActions`, `UndoPreviewDialog`, `ActivityInbox`, `ProviderCard`,
  `OAuthDeviceFlow`, and `QuestionCard`.

The shared workspace wires the run-loop surfaces: pending approvals and
questions become a `WAITING` gate, reasoning becomes `ThinkingBlock`, context
details feed the status-bar `ContextMeter`, reconnect status is shown without
a fake retry action, plans render read-only from snapshot data, and checkpoint
discard opens a dry-run `UndoPreviewDialog` before the whole-step
`revert_step` call.

Approvals are off by default (`allow_all`). The model settings dialog can
switch the host approval policy to `dangerous` or `ask`, and `WAITING` appears
only after the run loop emits a real request and waits for its answer.
Unavailable capabilities stay visible and disabled with a reason:
`manual_compaction_available=false` disables COMPACT NOW, and
`can_retry_now=false` avoids promising a manual reconnect retry.

The primary UI acceptance surface is the showcase page:

```sh
nsh run crates/ui/Showcase.tsx
nsh run crates/ui/Showcase.tsx --target tui
```

It renders state matrices for all 13 project components plus `QuestionCard`
and the library `ReconnectBar`, with theme/color-scheme switching. The P0
components depend on the Dot Code UI baseline in nsh-glyph; until that
version is published, the dependency is linked to a local nsh-glyph checkout
for review (the machine-specific path is not committed).

`dot-code sessions rename ID TITLE` renames a session, and
`dot-code sessions rm ID --yes` moves it to `$DOT_CODE_HOME/trash`.

## License

MIT

# dot-code desktop

NSH (TSX + Rust native module) desktop UI for dot-code, styled with nsh-tone.
The layout follows a Codex-style workbench:

- **Sidebar** (`src/Sidebar.tsx`): sessions grouped by workspace, search, new
  session, daemon status.
- **Top bar** (`src/TopBar.tsx`): session title/workspace, running indicator,
  model/effort/context badges, command palette, light/dark toggle, inspector
  toggle.
- **Thread** (`src/Thread.tsx`): `ToneChatThread` with streamed markdown,
  reasoning panels, inline tool-call cards (terminal/sql/generic), notices and
  error alerts.
- **Composer** (`src/Composer.tsx`): `TonePromptComposer` with model switcher,
  reasoning toggle, context ring, slash commands (`/new`, `/clear`, `/stop`)
  and queue-while-running.
- **Inspector** (`src/Inspector.tsx`): Changes (live diffs in `ToneDiffViewer`),
  Jobs (background jobs), Session info.
- **Command palette** (`src/Palette.tsx`): `ToneCommandDialog` for sessions,
  models and actions; shortcuts `mod+k`, `mod+n`, `mod+b`, `mod+shift+l`.
- **State/events** (`src/state.ts`): daemon connection, event reducer, history
  replay (messages + function_call/function_call_output items).

```text
App.tsx                     window + shell assembly
src/                        TSX modules (state, sidebar, thread, composer, inspector, palette)
ext/dot-code-native/        Rust side: JSON-RPC client for the local dot-code daemon
theme/tone.theme.json       nsh-tone theme tokens (light/dark, canvases, accents)
nsh.json                    dependencies (nsh-tone path, dot-code-native), theme, tailwind
```

## Run

```sh
# dot-code is not on PATH in dev; point the native module at the built CLI so
# the desktop can auto-spawn the daemon (or run `dot-code daemon` yourself).
DOT_CODE_DAEMON_BIN=/home/nevermore/Code/dot-code/target/debug/dot-code nsh run

nsh check     # TSX type check + cargo check/build of ext/dot-code-native
nsh test      # headless smoke tests (needs DOT_CODE_DAEMON_BIN + a DOT_CODE_HOME)
```

Use a separate home while developing: `DOT_CODE_HOME=/tmp/dot-code-desktop-dev`.

## Dependencies and fonts

- `nsh-tone` is installed from crates.io (`^0.1.3`), so a fresh clone builds
  without any local checkout. That package ships Latin fonts; CJK text falls
  back to system fonts via `nsh-tone/fonts/system` (imported in `App.tsx`).
- For the bundled CJK families (MiSans / HarmonyOS Sans / OPPO Sans), point the
  dependency at a local nsh-tone checkout and switch the import:
  `nsh add --path /path/to/nsh-tone/packages/tone` and
  `import "nsh-tone/fonts/misans";` (adds ~18 MB to the bundle).
- `nsh.lock` pins the resolved `nsh-tone` checksum; keep it committed.

## How it works

- `ext/dot-code-native` implements a minimal JSON-RPC 2.0 client for
  `$DOT_CODE_HOME/run/dot-code.sock` (same wire contract as
  `src/app/protocol.rs` / `src/server/client.rs`): `connect`, `listSessions`,
  `openOrCreate`, `attach`, `submit`, `queueMessage`, `cancelTurn`,
  `listModels`, `setModel`, `setEffort`, `clearContext`, `events`, plus a raw
  `request` escape hatch.
- Two connections are kept: one for requests (holds the session writer lease)
  and one for live session events (attached read-only from the attach cursor).
- History items are mapped from `transcript.json` shape: `message` items become
  user/assistant rows, `function_call` / `function_call_output` pairs become
  tool rows. Live `AgentEvent` deltas update the same rows.
- Protocol constants live in `src/app/protocol.rs`; keep this client in sync
  when `HostRequest` / `HostResponse` / `SessionEvent` change.

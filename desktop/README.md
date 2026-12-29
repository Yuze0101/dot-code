# dot-code desktop

Native NSH desktop client for dot-code, built with `nsh-tone`. It shares live
sessions with the TUI through the local daemon.

The layout is a clean Codex-style workbench: a minimal window bar with real
platform window controls, a quiet sidebar with a "New thread" action over a
flat thread list, a centered conversation column with inline tool cards and a
standard composer, and a resizable Changes pane supplied by `ToneSplitPane`.
Surfaces use the standard `nsh-tone` theme tokens (no glass layers); all
widgets come from `nsh-tone`.

## Run

```sh
nsh dev        # hot reload in the native host
nsh run        # plain run
```

The Rust transport auto-spawns `dot-code daemon` when needed and also finds
the repo's `target/debug/dot-code` in development. Override with
`DOT_CODE_DAEMON_BIN`. Use a separate home while developing:
`DOT_CODE_HOME=/tmp/dot-code-desktop-dev`.

## Verify

```sh
nsh check

DOT_CODE_HOME=/tmp/dot-code-desktop-test \
DOT_CODE_DAEMON_BIN=/home/nevermore/Code/dot-code/target/debug/dot-code \
nsh test
```

`nsh test` runs the headless app tests and the pure model tests. Always pass an
isolated `DOT_CODE_HOME` so tests never touch `~/.dot-code`.

## Layout

```text
App.tsx                       Window (hidden title bar, sidebar backdrop) + composition
src/model/types.ts            domain + wire types
src/model/protocol.ts         JSON parsing and normalization helpers
src/model/reducer.ts          pure snapshot/event -> SessionState reducer
src/model/sessions.ts         flat session ordering (running first, then newest)
src/store/daemon.ts           typed adapter over the Rust transport
src/store/session.ts          connection, sessions, event pump, actions
src/store/ui.ts               local UI signals (input, panel, diff selection)
src/ui/Chrome.tsx             ToneDesktopTitlebar with real window controls
src/ui/Sidebar.tsx            flat sunken session list + daemon status
src/ui/Conversation.tsx       session header + thread + composer column
src/ui/Workspace.tsx          ToneSplitPane (conversation | changes)
src/ui/Thread.tsx             conversation rows and empty/error states
src/ui/Composer.tsx           TonePromptComposer column
src/ui/Workbench.tsx          Changes pane (list + diff)
src/ui/theme.ts               typed Token accessors
src/ui/layout.ts              widths and resize limits
ext/dot-code-native/          Rust JSON-RPC daemon client (two sockets)
theme/tone.theme.json         nsh-tone theme tokens
```

See `ARCHITECTURE.md` for layer contracts and `PLAN.md` for what is deferred.

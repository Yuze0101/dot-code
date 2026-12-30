# dot-code desktop

Native NSH desktop client for dot-code, built with `nsh-tone`. It shares live
sessions with the TUI through the local daemon.

The layout is a clean Codex-style workbench: a minimal window bar with real
platform window controls, a quiet sidebar with search + a "New thread" action
over a flat thread list, a centered conversation column with inline tool cards
and a standard composer, and a collapsible inspector pane supplied by
`ToneSplitPane` (Changes review and Context usage). Surfaces use the standard
`nsh-tone` theme tokens (no glass layers); all widgets come from `nsh-tone`.

## Features

- Connect / auto-spawn the local daemon, flat thread list with search and
  archived toggle, live event stream (text, reasoning, inline tool cards,
  queued messages, peer alerts, running jobs), and a sidebar spinner on every
  running thread (not only the active one).
- Thread actions: inline rename, archive / unarchive, delete, clear / restore
  context; model and reasoning-effort pickers in the composer footer backed by
  the daemon model catalog (with provider names); context usage meter and cost.
  Model and effort picked on an unsaved draft thread are remembered as settings,
  so the next new thread starts with them (dropped once the catalog no longer
  offers them). Settings > Models edits the same remembered defaults and
  applies them to the open draft right away; an effort a model does not offer
  is never remembered for it.
- Settings > Appearance exposes the full `nsh-tone` UI surface: color theme,
  canvas, accent color, font size (12–20), font weight, interface density,
  reply density, corner radius and interface motion. Choices persist locally
  and apply immediately; custom workspace cards and the composer follow the
  radius axis.
- Projects persisted by the daemon (`projects.json`): add a folder (path input
  or folder picker), see threads grouped under its project with empty projects
  kept visible, rename or remove the project without touching its folder or
  threads, and start a new thread directly in a project from the sidebar or its
  context menu.
- Command palette (`Cmd/Ctrl+K`) for thread, view, project, model and effort commands.
- Resizable Changes inspector with reviewable diffs, and a Context inspector
  with usage statistics.
- Reconnect with exponential backoff, optimistic submit with rollback, and
  frame-coalesced streaming updates.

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
App.tsx                       Window (hidden title bar, sidebar backdrop) + composition + keymap
src/model/types.ts            domain + wire types
src/model/protocol.ts         JSON parsing and normalization helpers
src/model/reducer.ts          pure snapshot/event -> SessionState reducer
src/model/sessions.ts         session ordering, search and filtering
src/model/diff.ts             pure unified-diff parser
src/model/models.ts           model/effort/formatting helpers
src/store/daemon.ts           typed adapter over the Rust transport
src/store/catalog.ts          model catalog + usage statistics
src/store/session.ts          connection, sessions, event pump, actions
src/store/ui.ts               local UI signals (input, panel, palette, filters)
src/ui/theme.ts               typed token accessors
src/ui/layout.ts              widths and resize limits
src/ui/Chrome.tsx             ToneDesktopTitlebar with real window controls
src/ui/Sidebar.tsx            search, flat sunken thread list + daemon status
src/ui/Conversation.tsx       header (rename, status, thread menu), jobs strip, thread, composer
src/ui/Thread.tsx             conversation rows and empty/error states
src/ui/Composer.tsx           TonePromptComposer with model/effort/context controls
src/ui/Workbench.tsx          Changes + Context inspector tabs
src/ui/Workspace.tsx          ToneSplitPane (conversation | inspector)
src/ui/Palette.tsx            ToneCommandDialog command palette
ext/dot-code-native/          Rust JSON-RPC daemon client (two sockets)
theme/tone.theme.json         nsh-tone theme tokens
```

See `ARCHITECTURE.md` for layer contracts and `PLAN.md` for what is deferred.

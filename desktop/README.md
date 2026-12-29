# dot-code desktop

Clean NSH (TSX + Rust native module) desktop client for dot-code, built with
`nsh-tone`. The layout follows a Codex-style workbench: compact sidebar, a
760pt centered conversation column with an inline composer, and a right-hand
inspector for changes, jobs and session details.

## Run

```sh
# The native client auto-spawns the daemon when needed; DOT_CODE_DAEMON_BIN
# can point at a specific build (the client also finds the repo's
# target/debug/dot-code in development).
nsh run desktop
nsh dev          # hot reload
```

Use a separate home while developing: `DOT_CODE_HOME=/tmp/dot-code-desktop-dev`.

## Verify

```sh
nsh check
DOT_CODE_HOME=/tmp/dot-code-desktop-test \
DOT_CODE_DAEMON_BIN=/home/nevermore/Code/dot-code/target/debug/dot-code \
nsh test
```

`nsh test` runs the headless app tests plus the pure reducer tests.

## Layout

```text
App.tsx                       Window + ToneAppShell composition
src/model/types.ts            domain + wire types
src/model/protocol.ts         JSON parsing and normalization helpers
src/model/reducer.ts          pure snapshot/event -> SessionState reducer
src/store/daemon.ts           typed adapter over the Rust transport
src/store/session.ts          connection, sessions, event pump, actions
src/store/ui.ts               local UI signals (input, palette, inspector)
src/ui/                       presentational components
src/tokens.ts                 typed Tone token accessors
ext/dot-code-native/          Rust JSON-RPC daemon client
theme/tone.theme.json         nsh-tone theme tokens
```

See `ARCHITECTURE.md` for the layer contracts, connection model and session
switch/race rules. `PLAN.md` tracks the remaining polish steps.

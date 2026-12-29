# Desktop architecture

The desktop app is a native NSH UI over the same local daemon the TUI uses.
It is split into four layers so transport, domain state and rendering stay
independently testable:

```text
ext/dot-code-native/       transport    Rust JSON-RPC client (two sockets)
src/model/                 domain       wire types, parsers, pure reducer
src/store/                 state        signals, orchestration, event pump
src/ui/                    presentation components (reads store, calls actions)
App.tsx                    composition  Window + ToneAppShell + shortcuts
```

## 1. Transport (`ext/dot-code-native`)

`Daemon` owns two blocking Unix-socket connections:

- **requests** — host commands only. It never calls `attach`, so the daemon
  never registers it as an event subscriber.
- **events** — read-only subscription to the active session (`writer: false`).
  Switching sessions detaches the previous session first. Replayed events are
  placed before live notifications that arrived during `attach`.

The crate returns JSON strings and does not encode view logic. Connection
setup creates the home directory, connects or auto-spawns `dot-code daemon`,
and resolves with the home path. `events(timeoutMs)` waits once then drains up
to 200 queued events so a streaming burst arrives as a bounded batch.

## 2. Domain (`src/model`)

- `types.ts` — `SessionMeta`, `SessionState`, `UiRow`, `ToolRow`, `EditFile`,
  `WireJob`, `EventEnvelope`, snapshot/attach shapes.
- `protocol.ts` — JSON parsing, content flattening, edit/table normalization,
  compact number formatting. Nothing here imports `nsh`.
- `reducer.ts` — pure functions:
  - `stateFromSnapshot(snapshot, cursor)` rebuilds rows from transcript items
    (`message`, `function_call`, `function_call_output`), flattens reviewable
    edits and seeds context usage from the latest metric.
  - `reduceEnvelope(state, envelope)` folds one live event into state, ignores
    duplicated `seq`, adopts an optimistic user row when the wire echo arrives,
    streams assistant/reasoning deltas, tracks tool lifecycle and merges edits.
  - `applySnapshotMeta(state, snapshot)` updates metadata after command
    responses without rebuilding the live transcript.

Rules live in the reducer: components never parse wire shapes or decide how
events mutate the thread.

## 3. Store (`src/store`)

- `daemon.ts` — typed adapter over the Rust class; parses JSON at the boundary.
- `ui.ts` — UI-only signals (composer input, search query, inspector/palette
  visibility, selected edit file).
- `session.ts` — connection/session orchestration:
  - `bootstrap()` connects, lists sessions, loads models, opens or creates the
    first session.
  - `openSession()` increments a generation counter before attaching; stale
    attach responses and pumps exit without touching newer state.
  - `pumpEvents()` reads batches off the event connection, filters by active
    session, folds them through the reducer and commits one signal update per
    batch. On a transport error it enters `recoverConnection()`: exponential
    backoff (250ms..4s), reconnect/auto-spawn, session list refresh, reattach
    with a fresh snapshot, then resume the pump. A generation token cancels
    stale recovery loops after a manual session switch.
  - `submit()` optimistically appends the user row, sends `submit_turn` or
    `queue_message`, and rolls the row back while restoring input on failure.

## 4. UI (`src/ui`)

Components only read store signals and call store actions. Surfaces, cards,
inputs, badges, toolbars, avatars, descriptions, empty states and overlays come
from `nsh-tone`; custom `View`/`Text` is limited to layout (flex, gap, max
width) and theme classes/tokens, never hand-rolled borders, cards or colors. The shell is
`ToneAppShell` (sidebar 264pt, inspector 320pt, full-width unpadded main column)
with a 760pt centered reading column for `Thread` and `Composer`. Styling comes
from `nsh-tone` components and theme tokens (`src/tokens.ts`); there are no
hard-coded colors in components.

## Protocol references

Keep transport changes in sync with:

- `src/app/host.rs` — `HostRequest` / `HostResponse` variants.
- `src/app/protocol.rs` — `AttachRequest`, `SessionSnapshot`, `SessionEvent`.
- `src/core/agent.rs` — `AgentEvent` externally tagged JSON variants.
- `src/server/rpc.rs` / `src/server/daemon.rs` — JSON-RPC framing and
  subscriber/attachment semantics.

## Performance design

The hot path is a live turn: many small `TextDelta`/`ReasoningDelta` events
plus occasional tool lifecycle events, while a long thread is on screen.

Transport:
- Request and event connections are separate, so a blocking event read never
  delays a submit/model/attach command.
- Event drain waits for the first event with a bounded timeout, then drains up
  to 200 already-published events using a zero-timeout `poll` fast path (no
  per-event 1ms wakeup). The native request/event writers frame one line into
  one `write_all`.
- The daemon forwarding loop polls at 10ms, so subscribers see events at up to
  100Hz instead of being capped at 40Hz.

Domain/store:
- `reduceEnvelopes` folds a whole batch in one pass. Contiguous streaming
  deltas are accumulated into one string and applied once, so the row array is
  copied once per frame instead of once per token. Duplicate `seq` values are
  dropped in the same pass.
- The pump coalesces events into a 16ms frame window (and caps a frame at 1000
  events) before committing a state signal, bounding UI renders at ~60fps even
  with very small token deltas.
- History is bounded to the latest 200 rows for rendering (a notice marks the
  hidden prefix); tool code/output, diffs and file counts are clipped at
  parse time (`payloadLimits`).

Reactivity/rendering:
- `src/model/reducer.ts` keeps row objects immutable; `Thread.tsx` renders rows
  through NSH's virtualized, recycling `List` and reads each row through the
  list item accessor, so only cells near the viewport render/measure.
- `store/session.ts` exposes fine-grained `computed` selectors
  (`sessionRows`, `sessionEdits`, `sessionJobs`, `sessionTitle`,
  `sessionRunning`, `sessionModel`, …). Sidebar, top bar, inspector and composer
  subscribe only to fields they render; a text delta does not re-render them.
- The thread uses NSH's native virtualized, recycling `List` with
  `initialScrollAtEnd`, `maintainVisibleContentPosition` and
  `alignment="bottom"`. Only rows near the viewport are mounted and measured;
  resizing the window re-lays out only the visible rows instead of the whole
  history. Each row is a 760pt-max centered column.

Regression guards:
- `src/model/reducer.test.ts` verifies batch vs sequential equivalence and
  folds a 2000-delta frame in ~3ms in the test runtime.
- `tests/daemon.rs` covers shared live sessions, leases and event forwarding.

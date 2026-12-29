# Desktop architecture

The desktop app is a native NSH (TSX + Rust native module) client over the
same local daemon the TUI uses. Layers stay independently testable:

```text
ext/dot-code-native/       transport    Rust JSON-RPC client (two sockets)
src/model/                 domain       wire types, parsers, pure reducer, ordering
src/store/                 state        signals, orchestration, event pump
src/ui/                    presentation components (reads store, calls actions)
App.tsx                    composition  Window + sidebar + ToneSplitPane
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
and resolves with the home path. `events(timeoutMs)` waits once then drains
up to 200 queued events so a streaming burst arrives as a bounded batch.

## 2. Domain (`src/model`)

- `types.ts` — `SessionMeta`, `SessionState`, `Row`, `ToolRow`, `EditFile`,
  `EventEnvelope`, snapshot/attach shapes.
- `protocol.ts` — JSON parsing, content flattening, edit/table normalization,
  payload clipping. Nothing here imports `nsh`.
- `reducer.ts` — pure functions:
  - `stateFromSnapshot(snapshot, cursor)` rebuilds rows from transcript items
    (`message`, `function_call`, `function_call_output`), flattens reviewable
    edits, and caps rendered history.
  - `reduceEnvelope(state, envelope)` folds one live event into state, ignores
    duplicated `seq`, adopts an optimistic user row when the wire echo arrives,
    streams assistant/reasoning deltas, and tracks tool lifecycle and edits.
  - `reduceEnvelopes(state, envelopes)` batches a frame, accumulating
    contiguous text/reasoning deltas into one row update.
  - `addOptimisticUser` / `removeRow` support optimistic submit and rollback.
- `sessions.ts` — `sortSessions(list, activeId, busy)` returns the flat session
  list with attention order (running first, then most recently updated) and
  hides archived sessions.

Rules live in the reducer: components never parse wire shapes or decide how
events mutate the thread.

## 3. Store (`src/store`)

- `daemon.ts` — typed adapter over the Rust class; parses JSON at the boundary.
- `ui.ts` — UI-only signals (composer input, changes panel open/width,
  selected diff file) and `setPanelOpen`, which runs
  `LayoutAnimation.configureNext` before flipping `panelOpen`.
- `session.ts` — connection/session orchestration:
  - `bootstrap()` connects, lists sessions, and opens the first unarchived
    session or creates one.
  - `openSession()` increments a generation counter before attaching; stale
    attach responses and pumps exit without touching newer state.
  - `pumpEvents()` reads batches off the event connection, filters by active
    session, coalesces a frame (16ms window), folds through the reducer and
    commits one signal update per batch. On a transport error it enters
    `recoverConnection()`: exponential backoff (250ms..4s), reconnect /
    auto-spawn, session list refresh, reattach with a fresh snapshot, then
    resume the pump. A generation token cancels stale loops after a manual
    session switch.
  - `submit()` optimistically appends the user row, sends `submit_turn` or
    `queue_message`, and rolls the row back while restoring input on failure.
  - Exposes fine-grained `computed` selectors (`sessionRows`, `sessionEdits`,
    `sessionTitle`, `sessionRunning`, `sessionBusy`, …) so streaming deltas do
    not re-render the sidebar, chrome or workbench.

## 4. UI (`src/ui`)

The shell is a clean Codex-style workbench: a minimal window bar, a quiet
sidebar on the left, and a `ToneSplitPane` on the right holding the
conversation and a resizable Changes pane. All widgets come from `nsh-tone`;
there are no hand-drawn decorations or glass layers.

- **Chrome** — `ToneDesktopTitlebar` with real platform window controls:
  `platform="macos"` + `nativeTrafficLights` on macOS, `platform="windows"`
  wired to `WindowRef` (`minimize`, `setMode`, `close`) elsewhere, plus theme
  and Changes toggles.
- **Sidebar** — a quiet flat column (`recessed`/`subtle` surface token +
  hairline end rule): a full-width `ToneButton` "New thread" action,
  `ToneSidebarNav` with one unlabeled group (flat attention order from
  `src/model/sessions.ts`; no project hierarchy), and a footer with
  `ToneBadge dot` daemon status and refresh.
- **Conversation** — compact bordered header (`session-title`, workspace,
  running `ToneBadge dot`), the virtualized `List` thread (760pt max column,
  bottom alignment, follow-to-bottom while streaming), suggestion
  `ToneButton`s in the empty state, and `TonePromptComposer` in a 760pt
  column.
- **Workspace / Changes** — `ToneSplitPane` (root border/radius removed,
  panes transparent; second pane on the subtle surface) between the
  conversation and `WorkbenchContent`. The split supplies the draggable
  divider, grip, collapse button, restore pill and keyboard stepping. Its
  controlled ratio is derived from the `panelWidth` px signal (clamped
  260..560pt) and the window width; dragging writes back through
  `onRatioChange`. Open/close is controlled by `panelOpen`; `setPanelOpen`
  runs `LayoutAnimation.configureNext` (240ms bezier) before flipping the
  signal so NSH animates the pane resize. Shows Changes: changed-file list
  (`ToneHoverHighlight`) and a selectable diff (`ToneCodeBlock`).

Surfaces, cards, inputs, badges, chat messages, tool cards, markdown,
reasoning panels, empty/status states, split pane and overlays come from
`nsh-tone`. Custom `View`/`Text` is limited to layout and typed token
accessors in `src/ui/theme.ts`; there are no hard-coded colors.

## Protocol references

Keep transport changes in sync with:

- `src/app/host.rs` — `HostRequest` / `HostResponse` variants.
- `src/app/protocol.rs` — `AttachRequest`, `SessionSnapshot`, `SessionEvent`.
- `src/core/agent.rs` — `AgentEvent` externally tagged JSON variants.
- `src/server/rpc.rs` / `src/server/daemon.rs` — JSON-RPC framing and
  subscriber/attachment semantics.

## Performance design

- One `List` frame per frame commit; a 16ms event window coalesces streaming
  deltas into a single reducer pass and single signal write.
- Derived arrays passed to reactive components are `computed` (session list
  items, changed-file items, selected diff) so resize/commit does not re-parse.
- Workbench keeps a pixel width derived from the split ratio; heavy diff
  blocks only mount for the selected file.
- Request and event connections are separate, so a blocking event read never
  delays a submit/attach command.

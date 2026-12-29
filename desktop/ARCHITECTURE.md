# Desktop architecture

The desktop app is a native NSH (TSX + Rust native module) client over the
same local daemon the TUI uses. Layers stay independently testable:

```text
ext/dot-code-native/       transport    Rust JSON-RPC client (two sockets)
src/model/                 domain       wire types, parsers, pure reducer, diff, ordering
src/store/                 state        signals, orchestration, event pump, catalog
src/ui/                    presentation components (reads store, calls actions)
App.tsx                    composition  Window + chrome + sidebar + workspace + palette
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
  `ModelInfo`, `StatsSummary`, `WireJob`, snapshot/attach shapes.
- `protocol.ts` — JSON parsing, content flattening, edit/table normalization,
  payload clipping, stats/model parsing. Nothing here imports `nsh`.
- `reducer.ts` — pure functions:
  - `stateFromSnapshot(snapshot, cursor)` rebuilds rows from transcript items
    (`message`, `reasoning`, `function_call`, `function_call_output`),
    flattens reviewable edits, restores model/effort/tool/jobs/peer metadata
    and caps rendered history.
  - `reduceEnvelope(state, envelope)` folds one live event into state, ignores
    duplicated `seq`, adopts an optimistic user row when the wire echo arrives,
    streams assistant/reasoning deltas, and tracks tool lifecycle, edits,
    usage/context updates, effort changes, jobs, peer messages and user cells.
  - `reduceEnvelopes(state, envelopes)` batches a frame, accumulating
    contiguous text/reasoning deltas into one row update.
  - `addOptimisticUser` / `removeRow` / `addNotice` support optimistic submit,
    rollback and local feedback.
- `sessions.ts` — `sortSessions` (running first, then newest, archived hidden),
  `filterSessions` (query + opt-in archived rows) and display helpers.
- `diff.ts` — pure unified-diff parser for reviewable hunks.
- `models.ts` — model labels, effort levels from the catalog, compact number /
  duration / cost formatting and context percentage.

Rules live in the reducer: components never parse wire shapes or decide how
events mutate the thread.

## 3. Store (`src/store`)

- `daemon.ts` — typed adapter over the Rust class; parses JSON at the boundary
  and exposes sessions, attach, submit/queue/cancel, models, model/effort/tool
  settings, rename, archive/remove, clear/restore context, stats, cancel job.
- `catalog.ts` — model catalog and per-session stats signals with guarded
  async loads.
- `ui.ts` — UI-only signals (composer input, inspector open/width/tab, active
  diff file, palette open, sidebar query, archived toggle). `setPanelOpen`
  runs `LayoutAnimation.configureNext` before flipping `panelOpen`.
- `settings.ts` — persisted preferences: light/dark/system, delete
  confirmation, remembered draft picks and every `nsh-tone` UI axis (canvas,
  accent, font size 12–20, font weight, density, corner radius, interface
  motion) plus Markdown reply density. Canvas/accent and the axes publish
  through `ToneThemeController`; App also mirrors the scoped axes into
  `ToneThemeScope`. Custom workspace/sidebar cards and the composer read
  `useToneMetrics()` so they follow the radius axis.
- `session.ts` — connection/session orchestration:
  - `bootstrap()` connects, loads models, lists sessions, and opens the first
    unarchived session or creates one.
  - `openSession()` increments a generation counter before attaching; stale
    attach responses and pumps exit without touching newer state.
  - `pumpEvents()` reads batches off the event connection, filters by active
    session, coalesces a frame (16ms window), folds through the reducer and
    commits one signal update per batch. On a transport error it enters
    `recoverConnection()`: exponential backoff (250ms..4s), reconnect /
    auto-spawn, model + session refresh, reattach with a fresh snapshot, then
    resume the pump. A generation token cancels stale loops after a manual
    session switch.
  - `submit()` optimistically appends the user row, sends `submit_turn` or
    `queue_message`, and rolls the row back while restoring input on failure.
  - Thread actions: `renameSession`, `archiveSession`, `removeSession`,
    `setActiveModel`, `setActiveEffort`, `setActiveTool`, `clearActiveContext`,
    `restoreActiveContext`, `cancelJob`.
  - Exposes fine-grained `computed` selectors (`sessionRows`, `sessionEdits`,
    `sessionTitle`, `sessionRunning`, `sessionBusy`, `sessionContextPercent`,
    …) so streaming deltas do not re-render the sidebar, chrome or workbench.

## 4. UI (`src/ui`)

The shell is a clean Codex-style workbench: a minimal window bar, a quiet
sidebar on the left, and a `ToneSplitPane` on the right holding the
conversation and a collapsible inspector. All widgets come from `nsh-tone`;
there are no hand-drawn decorations or glass layers.

- **Chrome** — `ToneDesktopTitlebar` with real platform window controls:
  `platform="macos"` + `nativeTrafficLights` on macOS, `platform="windows"`
  wired to `WindowRef` (`minimize`, `setMode`, `close`) elsewhere, plus
  palette, theme and inspector toggles.
- **Sidebar** — a quiet flat column (`recessed`/`subtle` surface token +
  hairline end rule): a full-width `ToneButton` "New thread" action, a search
  `ToneInput`, `ToneSidebarNav` with a flat attention-ordered list (plus an
  Archived group when enabled), and a footer with `ToneBadge dot` daemon
  status, archived toggle and refresh.
- **Conversation** — compact bordered header with inline-editable session
  title (`ToneInlineEdit`), workspace line, running badge, model switcher,
  effort menu, context `ToneTokenMeter` and thread actions menu. Below it: a
  running-jobs strip, peer alerts, the virtualized `List` thread (760pt max
  column, bottom alignment, follow-to-bottom while streaming), suggestion
  `ToneButton`s in the empty state, and `TonePromptComposer` in a 760pt
  column with model/context controls.
- **Workspace / Workbench** — `ToneSplitPane` (root border/radius removed,
  panes transparent) between the conversation and `WorkbenchContent`. The
  split supplies the draggable divider, hover-revealed grip handle, keyboard
  stepping and screen-reader adjustable semantics; its own collapse arrows and
  restore pill are hidden (`showCollapseButtons={false}`, `showRestore={false}`,
  `showHandleOnHover`) because `panelOpen` drives show/hide from outside
  (`collapsed={panelOpen() ? null : "second"}`). The controlled ratio is
  derived from the `panelWidth` px signal (clamped 260..560pt) and the window
  width; dragging writes back through `onRatioChange`, and `stackBelow={0}`
  keeps the split horizontal. `setPanelOpen` runs
  `LayoutAnimation.configureNext` (240ms bezier) before flipping the signal so
  NSH animates the pane resize. The inspector has Changes (changed file list +
  selectable diff) and Context (usage, tokens, cost, thread info, clear/restore
  actions) tabs.
- **Palette** — `ToneCommandDialog` bound to `Cmd/Ctrl+K`: new thread, view
  toggles, archive, delete, clear context, refresh, model and effort selection.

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
  items, changed-file items, selected diff, model options) so resize/commit
  does not re-parse.
- Workbench keeps a pixel width derived from the split ratio (`panelWidth` /
  `onRatioChange`); heavy diff blocks only mount for the selected file.
- Request and event connections are separate, so a blocking event read never
  delays a submit/attach command.

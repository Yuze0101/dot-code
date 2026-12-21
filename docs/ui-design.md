# Dot Code UI design baseline (v1.1)

Status: dot-code UI source of truth, mirrored from the nsh-glyph
`docs/DESIGN.md` v1.1 baseline and the v0.4 interaction prototype. Where this
document and older UI drafts disagree, this document wins for Dot Code
surfaces and for the nsh-glyph components they consume.

Scope: Dot Code on desktop and TUI. Mobile is a later target. Shared
nsh-glyph components keep their own library contract; Dot Code owns the
project components and workflow wiring described here.

## 1. Non-negotiable principles

| # | Principle | Review test |
| --- | --- | --- |
| P1 | **Matte instrument.** Square corners, no shadows, glass or glow; three surface steps (`background` → `card` → `secondary`); 1px lines only where they divide real structure. | A rounded card or soft shadow fails review. |
| P2 | **One signal orange.** `primary` is the single signal hue for active work, focus and primary action, the current session, the user-message edge, and success or warning state indication. | Orange used as decoration or ordinary text fails review. |
| P3 | **Dot matrix is for readings.** Doto and `DotDigits` are limited to numerals and English display headings at 15px or larger. | Doto in body copy, buttons or menus fails review. |
| P4 | **Machine voice.** Use `>` prompts, `[OK]`, `[ERR]`, `[~]`, `[i]`, `:: SECTION`, and dividers such as `─ TURN CANCELLED ─` for status and grouping. | Decorative ASCII art in the workspace fails review. |
| P5 | **Glyph is the only source of visual truth.** Color, corners, spacing, icons and dot type come from nsh-glyph theme tokens and components. | Bare hex values or product-side `if terminal` branches fail review. |
| P6 | **TUI targets modern Ghostty.** True color and the `ascii-light`, `ascii-dark` and `monochrome` themes are all first-class. | A missing TUI dark theme or a skipped color role fails review. |
| P7 | **Keyboard first.** Every action has a key path. Inside a text field, intercept only Enter, Ctrl+Enter, Shift+Enter, Esc and Up when empty. | A pointer-only action fails review. |
| P8 | **Readable by default.** Meta text is at least 11px; new component body copy is 13px; Chinese text uses 1.7 line height and falls back to Noto Sans SC. Contrast is measured, not assumed. | A 12px component-body fallback or unreadable contrast fails review. |
| P9 | **Hard cuts only.** No CSS transitions or interpolation; at most one looping indicator per region; reduced motion renders a static resting frame; blink is 540ms and matrix frames advance at 90ms. | Hover fade or tweened indicator fails review. |
| P10 | **Narrow screens collapse; they do not get a second skeleton.** At 768–1200px the inspection pane becomes an overlay. Below 768px the left and right panes become mutually exclusive full-height drawers. | A separate mobile information architecture fails review. |

The 13px component-body rule in P8 supersedes the earlier broad 14px target
for nsh-glyph components. Larger product prose may still use 14px.

## 2. Token contract

The light (`paper`) and dark (`carbon`) values come from nsh-glyph's ascii
theme. The monochrome theme maps the same roles to a black-and-white palette.
Components name theme tokens, never literal colors.

| Theme token (design alias) | Light | Dark | Job |
| --- | --- | --- | --- |
| `background` (`bg`) | `#f1f0ec` | `#0c0c0d` | Paper or carbon canvas |
| `card` | `#fafaf8` | `#141416` | Raised panel or card surface |
| `secondary` (`recessed`) | `#e6e5e0` | `#1e1e22` | Wells and selected backgrounds |
| `foreground` (`ink`) | `#161615` | `#f1f0ec` | Primary text and neutral information |
| `muted-foreground` | `#696863` | `#8e8e93` | Secondary text and metadata |
| `border` (`line`) | `#d4d3cd` | `#2a2a2f` | 1px structural dividers |
| `input` (`line-strong`) | `#c2c1ba` | `#38383f` | Text-entry and selection control borders |
| `primary` (`signal`) | `#d95d16` | `#ff7a1a` | The single signal orange |
| `ring` | `#d95d16` | `#ff7a1a` | Focus ring |
| `accent-foreground` (`signal-ink`) | `#9e3f08` | `#ff9f5a` | Readable orange text role |
| `primary-foreground` (`on-signal`) | `#ffffff` | `#120900` | Text placed on a primary fill |
| `destructive` (`danger`) | `#c82323` | `#ff453a` | Failure and dangerous actions |

### Semantic mapping

| Semantic role | Visual mapping | Required non-color cue |
| --- | --- | --- |
| running / active | `primary` | State dot, live label or progress mark |
| focus / primary action | `primary` | Focus ring or explicit action label |
| success | `primary` | `[OK]` plus a status word |
| warning | `primary` | `[~]` plus a status word |
| info | `foreground` | `[i]` plus a status word |
| danger / error | `destructive` | `[!]` or `[ERR]` plus a status word |

Success and warning intentionally share the one signal orange. Symbols and
words keep the states distinct in grayscale.

## 3. Type and density

- New nsh-glyph component body copy is **13px**. Do not fall back to 12px:
  the fallback face clips the crossbar of an uppercase `T`.
- Meta text, eyebrows, shortcuts and timestamps have an **11px** floor.
- Chinese text uses **1.7** line height and Noto Sans SC before the system
  sans fallback.
- Use bundled Doto or `DotDigits` only for dot-matrix numerals and English
  display headings at 15px or larger. JetBrains Mono carries data and labels.
  Body copy, buttons and menus never use the dot face.
- Square corners, 1px keycap and input hairlines, and flat surfaces are the
  default. Density comes from spacing and surface stepping, not extra boxes.

## 4. Ownership: thin library, thick project

Every component gap passes three questions in order:

1. **Data:** Do the props contain product nouns such as `model`, `session`,
   `checkpoint`, `approval` or `riskFlag`? If yes, it is a project component.
2. **State:** Does it own product state, or only present state and local
   interaction such as open, focus, selection and scrolling? Presentation and
   local interaction belong in the library.
3. **Noun test:** Would the component still make sense in a notes app, mail
   client or database tool? If yes, it belongs in nsh-glyph.

Boundary guardrails:

- Library props never contain Dot Code business nouns.
- Project components import library components; they never flow back into
  the library. `ApprovalCard` → `DecisionCard` is the approved example.
- Typography, dialect and keyboard behavior belong to the library. A project
  component decides when something appears, which data it receives and what
  an action does; it does not write platform branches or literal colors.
- A library component keeps its meaning in both GUI and TUI dialects.
  Project flow behavior is verified in flow tests and the showcase rather
  than claiming visual coverage from the library.

### P0 project components

All project components live under `crates/ui/src/components/` and are
re-exported from `crates/ui/src/components/index.ts`. They import `nsh`,
`nsh-glyph` and the local `shared.ts` helpers only.

| Component | Library base | Responsibility |
| --- | --- | --- |
| `ProjectPicker` | `Input`, `ListPicker`, `Badge`, `NoticeBanner` | Recent projects, path inspection with debounce, missing/non-git/untrusted states, select and add actions. |
| `TrustPrompt` | `NoticeBanner`, `Badge`, `Button` | Pending/submitting/trusted/revoked project trust; states explicitly that trust does not sandbox Bash. |
| `ModelEffortPicker` | `Popover`, `ListPicker`, `ToggleGroup` | Session model chip, offline/loading/switching states, disabled model reasons, reasoning-effort choices, explicit set-default. |
| `PlanCard` | `Checklist`, `Badge`, `Button` | Plan goal, numbered steps, revision marks (`[new]`/`[rev]`), file estimate, collapse; confirm/revise only when callbacks are supplied. |
| `PlanHandoff` | `Badge`, `Button`, `Textarea` | Inline plan handoff replacing the composer: awaiting, editing, started, cancelled. Never a modal. |
| `ApprovalCard` | `DecisionCard` | Maps an approval request to a decision: tool variants, risk tone, safe default, option filtering, note round-trip. |
| `ThinkingBlock` | `Collapsible`, `ElapsedTimer` | Collapsed/expanded reasoning, live elapsed time, tail window, interrupted and paused states. |
| `ContextMeter` | `Popover`, `AsciiMeter`, `StatusLine`, `Button` | Context readout, breakdown, cache hit, free tokens, threshold, explicit disabled compaction. |
| `CheckpointActions` | `DecisionCard`, `NoticeBanner` | Pending/kept/discarded/editing/expired checkpoint handoff with inline revise note. |
| `CheckpointTimeline` | `Button`, `Badge`, `DiffView`, `NoticeBanner` | Turn checkpoint history with host-derived current/reverted state, selection preview, inline safe rewind and overwrite confirmation entry. |
| `UndoPreviewDialog` | `AlertDialog`, `Badge`, `NoticeBanner`, `Spinner` | Dry-run per-file undo preview, overwrite-risk second confirmation, no-safe-file and error states. |
| `ActivityInbox` | `Tabs`, `Badge`, `Spinner`, `Button` | Running/unread/failed/idle background session groups for each session's latest message (up to 50), expandable body preview, open/mark-read and optional host-supplied stop/error actions, plus read-only state. |
| `ProviderCard` | `Card`, `Badge`, `Button`, `Spinner` | Connection list with protocol, state, model count, default marker, error reason and unavailable add. |
| `OAuthDeviceFlow` | `Dialog`, `CodeText`, `NoticeBanner`, `ShimmerLabel` | Device authorization: URL, code, open-browser/manual fallback, countdown, success, expiry, denial and restart. |
| `QuestionCard` | `QuestionForm` | Maps host prompts and typed answers to the library form; inline Other text, validation, skip/cancel, resolved summary. |

`QuestionCard` is the extra project wrapper required by the P0 spec: the
library `QuestionForm` owns the stepper, radio/checkbox marks and answer
array, while `QuestionCard` owns the host protocol mapping, required/min/max
validation, the Other free-text field and the resolved response summary.

## 5. Five-column workbench

Each region answers one question, and an object lives in only one region.
References are chips or links, never duplicated content.

| Region | Question | Content and behavior |
| --- | --- | --- |
| ① RAIL navigation | Which thing am I working on? | New conversation, search, pinned items, project → session tree with branch/state dots, and activity row. Left side; collapsible and resizable; activity stays at the bottom. |
| ② STAGE | How is this task progressing? | One chronological stream: user messages, work turns, output, answers, cancel/error dividers and empty state. Center; the only main scroll focus. |
| ③ PANEL inspection | What changed, and can I accept it? | Changes (files, viewed state, diffs, undo turn), Files and Git sections. Right side; collapsible/resizable; count appears only when there are changes. |
| ④ DOCK composer | What do I say next? | Composer, queue chips above the input, send/stop/retry, branch and model chips, and only the key hints useful in the current state. Anchored to the bottom. |
| ⑤ TERMINAL | How do I run something myself? | Independent PTY and tabs, pulled up from the stage with Ctrl+J. Output is never fed back into the model automatically. Collapsed by default. |

Settings, model/connection dialogs, session and project details, and
confirmation dialogs are global modal layers, not a sixth region. The status
bar contains read-only title, context, cost and state; a model reading can
open the shared model dialog.

### Regional discipline

- **A1 — one home per object.** Diffs live only in inspection. A stage tool
  step keeps a one-line summary and a “view” entry that opens the right pane.
  The inspection pane never contains transcript prose.
- **A2 — dialogs are global layers.** Closing a dialog returns to the region
  that opened it.
- **A3 — readings in the status bar, actions in the composer.** Do not turn a
  readout into an unrelated action button.
- **A4 — orange marks what is happening now.** Only the running-state dot may
  pulse; every other state is static.
- **A5 — narrow layouts collapse the same skeleton.** At 768–1200px the right
  pane overlays and the left pane yields. Below 768px the left and right panes
  become mutually exclusive full-height drawers.

P0 status: rail, stage, dock and status bar are present in the shared tree.
The dedicated inspection pane, terminal drawer and resizable columns remain
follow-up work; transcript diffs are inline for now and undo is reached from
the checkpoint timeline and the step-level checkpoint handoff.

`CheckpointTimeline` consumes the snapshot's checkpoint rows directly:
selection requests `previewRewindToCheckpoint`, safe rewinds confirm inline, and
overwrite conflicts open `UndoPreviewDialog` before
`rewindToCheckpoint(overwrite_confirmed=true)`. Reverted markers and the
current checkpoint come from the host snapshot, never local inference, and the
legacy `CheckpointActions` strip stays hidden when no active checkpoint
remains. The selected checkpoint concatenates every recorded step patch,
loaded in chunks through `loadPatch`, for its inline diff preview.

Each user message in the transcript carries a `RewindButton` resolved from
`EventRow.turn`. The button is disabled with the host/provider reason when a
checkpoint is missing, duplicated, reverted, running, archived, or lacks a
context snapshot. Its preview reuses `UndoPreviewDialog`; confirming runs the
same checkpoint rewind path as the timeline and puts the original message back
into the composer without sending it. Failed restores leave the existing
draft untouched and show the error.

## 6. Conversation and visual revisions

- **Single-column transcript.** User messages align right in a bubble with a
  maximum width of 72%, a quiet surface and a very light border. Assistant
  work turns and answers align left, including steps, output, answer and
  feedback icons. The older two-column “left user / right work” layout is
  obsolete.
- **Remove outer frames.** The status bar, navigation rail, queue, checklist
  and approval/question areas do not get outer cards or nested frames.
  Structural 1px dividers and the composer outline/focus ring are the
  exceptions. Hierarchy comes from surface value and whitespace.
- **Icons before words.** Use Pixelarticons 24×24 through `PixelIcon` wherever
  an icon is unambiguous: search, model, branch, terminal, file, viewed, undo,
  retry, settings and jump-to-bottom. Every icon has an accessible label.
  Text is reserved for necessary key hints and status words.
- **Readings and controls replace prose.** Context and cost use dot-matrix
  readouts; state uses a dot plus a short word; selection uses `[✓]` / `[ ]`;
  queue actions use `↑` retrieve and `×`; progress uses `1/3`.
- **No persistent jump-to-bottom control.** It appears only after the user
  has left the bottom of the transcript.

The existing P0 workspace keeps the shared component tree, single scroll
focus and status readings. The user bubble's 72% width and the dedicated
inspection pane are tracked as follow-ups where the current P0 layout still
uses the earlier left-edge user message and inline diff blocks.

## 7. State machine and main flow

At most one state is active for a session. The status bar, rail state dot and
composer action all derive from that same state.

| State | Meaning | UI |
| --- | --- | --- |
| `DRAFT` | A project is selected but the session has not started. | Composer is enabled; no running state. |
| `RUNNING` | The model or tools are working. | Orange live dot, CANCEL available, work turn visible. |
| `WAITING` | A run is blocked on an approval or question from the user. | Neutral `WAITING`; the composer yields to a project gate such as `DecisionCard` or `QuestionForm`; Enter must not accidentally submit a new task. |
| `CANCELLING` | Stop was requested and the host is confirming it. | Action reads `CANCELLING` and is disabled until acknowledged. |
| `IDLE` | The previous turn has ended. | A new message can be written and inspection remains available. |
| `ERROR` | The turn ended with an error. | Error color, RETRY available, expandable error details. |
| `PAUSED` | A background session is running while the user is elsewhere. | Rail dot and activity count show background work; returning restores `RUNNING`. |

```
DRAFT —send→ RUNNING
RUNNING —approval/question request→ WAITING
WAITING —allow/deny/answer→ RUNNING
WAITING —cancel/expire→ IDLE or ERROR
RUNNING —Esc/CANCEL→ CANCELLING → IDLE
RUNNING —Enter during work→ RUNNING (append to current turn)
RUNNING —Ctrl+Enter→ queue chip → sent when this turn ends
RUNNING —nonzero exit/stream loss→ ERROR
ERROR —RETRY or new message→ RUNNING
RUNNING —leave session→ PAUSED → RUNNING on return
```

Constraints:

- Only one `RUNNING` session is allowed per project. Dots and counts describe
  sessions that changed while away; the open session is not counted as an
  activity inbox item.
- `WAITING` is shown only after the run loop really emits an approval or
  question event and waits for its result. Do not expose a convincing but
  unwired approval surface.
- Unavailable actions stay visible, disabled, and explain why. Examples
  include unavailable manual compaction, retry and partial-turn revert.
- The cross-session inbox shows each session's latest message (up to 50) and
  excludes the open session. Hosts without a background-session cancel API
  must not offer STOP for those inbox entries.

The primary path is: select a project and open a draft; send a task; watch the
work turn while using correction, queue and cancel; inspect the changes and
mark files viewed; then commit from Git or leave the session archived. A
session title is generated from the first message after it is sent and
remains editable. Archiving or deleting a session never touches project files.

### P0 run-loop boundary

- Approval default is **off** (`allow_all`). The host config and the model
  settings dialog expose `allow_all`, `dangerous` and `ask`. An approval is
  emitted only when the policy requests it and the command is not already
  approved for the session, and the run waits on the host broker until it is
  resolved.
- Questions use the existing assistant text protocol: a fenced
  `dot-code-question` JSON block in a response with no tool calls. The harness
  strips the block from visible text, emits `question_requested`, waits for
  the answer, appends the typed response as a user message and continues.
  This preserves the one-Bash-tool and model-managed-context invariants; it
  does not add a second model tool.
- The native snapshot exposes `approvalPolicy`, `reasoningEffort`,
  `approvals`, `questions`, `tasks`, `plans`, `contextDetails`,
  `checkpoints` and `reconnect`. The workspace renders a pending gate only
  from those records.
- `preview_revert` is a dry-run per-file classification (`restore`, `delete`,
  `preserve`, `overwrite`) over the recorded step patch. Confirming the
  preview still uses the whole-step `revert_step` semantics.

## 8. Keyboard contract

| Key | Idle | Working |
| --- | --- | --- |
| Enter | Send | Append a correction to the current turn |
| Ctrl+Enter | Queue the next turn | Queue the next turn; it sends automatically when the current turn ends and can be retrieved |
| Esc | Return focus to the composer without closing dialogs | Stop/cancel the run → `CANCELLING` |
| Shift+Enter | New line | New line |
| Up when input is empty | Retrieve the newest queued message, otherwise the previous sent message | Same |

Until the host supports in-stream correction, Enter during work uses the queue
path and the queue chip states that the message will be sent after this turn.
When the host is ready, Enter switches to correction without shipping two
different interfaces.

Navigation shortcuts:

- `Ctrl+K` command/search palette; `/` filters the rail when input is not
  focused; `Ctrl+N` new conversation.
- `Ctrl+1–9` switches projects; `Ctrl+Shift+[` / `]` moves between sessions;
  `Ctrl+Alt+A` jumps to the next session needing attention.
- `Ctrl+B` toggles the rail; `Ctrl+Shift+E` opens inspection on Changes;
  `Ctrl+J` toggles the terminal drawer and ``Ctrl+` `` opens a terminal tab.
- `Ctrl+,` opens settings; `Ctrl+/` opens the full key list; `End` returns to
  the bottom; `Ctrl+I` opens session information.

Interaction rules: **K1**, typing in an input never loses ordinary keys.
**K2**, only queued work that can be retrieved is shown as queued. **K3**, the
dock shows only hints useful in the current state.

## 9. Component baseline

### Owner-confirmed component rules

| Area | v1.1 rule |
| --- | --- |
| `Kbd` | A thin flat cap: **1px border**, **18px height**, square corners and no shadow. |
| Body text | New component body copy is **13px**. A 12px fallback is rejected because it clips the uppercase `T` crossbar. |
| Reduced motion | An L1 static frame is accepted as the resting-frame artifact. Determinism comes first; motion is covered by the gallery Motion page and motion tests. |
| `Resizable` | The collapsed rail shows only `▸` and exposes `Expand Files` as its accessible label. |
| Semantic colors | Success and warning share `primary`; `[OK]` and `[~]` plus words distinguish them. Info uses foreground ink; danger uses destructive red. |
| Settings alignment | `Switch` uses a 32×18 rectangular track with a square thumb. `ToggleGroup` uses ink-filled active segments and exposes disabled reasons. `Input` and `ListPicker` keep hairlines, square corners and explicit disabled reasons. |

### P0 agent-surface behavior

- `QueueList`: waiting rows show `○`; retrieve is `↑` and remove is `×`; the
  footer states that queued work sends after the current turn. Retrieving
  keeps order.
- `Checklist`: `[x]`, `[~]` and `[ ]` prefixes; `3/7` progress; blocked items
  show a reason and danger tone; more than five items collapse and a completed
  list collapses automatically.
- `DecisionCard`: state dot, title and tone; body or preview; two to four
  options with the primary action last; optional note; 1–9 key hints. Initial
  focus rests on the safe option. Danger uses both `!` and words.
- `QuestionForm`: radio uses `( )` / `(•)`, multi-select uses `[ ]` / `[x]`;
  supports yes/no, text, multiple steps and Other; skip and cancel are
  explicit; submit always returns an answers array.
- `NoticeBanner`: every tone combines a symbol and color: `[!]`, `[~]`, `[i]`
  and `[OK]`. It remains readable without color and wraps actions on narrow
  widths.
- `ReconnectBar`: maps disconnected, reconnecting, recovered, failed and
  cancelled truthfully. When retry is unavailable, it is disabled with a
  reason.
- `ReviewFileList`, `Composer`, `Command`, `ToolCall`, `Tree`, `ToggleGroup`
  and `DiffView` keep the state, keyboard and TUI mappings in nsh-glyph's
  `docs/TUI.md`.

### Explicit degradation

Dot Code does not render controls that promise capabilities the host does not
provide:

- `manual_compaction_available=false`: `ContextMeter` keeps COMPACT NOW
  visible, disabled, and explains that overflow fallback remains but manual
  compaction is not exposed. Clearing old tool output is also disabled with
  its reason.
- `can_retry_now=false`: the workspace shows the reconnect phase, attempt
  budget and message, and states that manual retry is unavailable until the
  host exposes a wake-up control. `can_cancel=true` still uses the existing
  turn cancel token.
- `revert_step` is whole-step; per-file preview never writes to disk and
  overwrite risk requires an explicit second confirmation. A re-apply
  (“put back”) action is not exposed yet because no host API exists for it.
- Plan confirm/start and activity mark-read/stop host commands are not
  exposed yet. The components support those callbacks, the showcase drives
  them locally, and the workspace does not present unwired actions as
  working.
- Approval remains off by default.

### TUI expectations

TUI may fold content, open a picker or present a compact list, but it must not
lose an action or a meaning. Every component remains keyboard-operable and
readable, and every color role resolves in ascii-light, ascii-dark and
monochrome. TUI dark support is required, not optional.

## 10. Showcase and acceptance

The primary UI acceptance surface is the P0 + P1 + P2 showcase page in `crates/ui`:

```sh
nsh run crates/ui/Showcase.tsx
nsh run crates/ui/Showcase.tsx --target tui
nsh check crates/ui/Showcase.tsx
```

The showcase renders the state matrices for all 13 P0 project components plus
`QuestionCard`, the 21 P1 project components, the 9 P2 project components
(`HighlightsDialog`, `RecoveryCard`, `IncomingMessageRow`, `ReviewHeader`,
`SessionForkDialog`, `WorktreeBadge`, `GitActionMenu`, `CommitBox`,
`ToolPermissionsTable`) and `SettingsWindow`, with real theme tokens,
light/dark/system switching, ASCII / Amber / Monochrome themes, and live local
interactions for the states that need them. It also shows the library
`ReconnectBar` next to the explicit host-degradation note. P2 uses
`nsh-glyph` 0.5.0 from crates.io; no local path dependency is committed.

Review checklist:

1. Every component state is visible in the page.
2. No literal colors, rounded corners or product-side platform branches.
3. No fake controls: unavailable actions are disabled with a reason.
4. State is never conveyed by color alone.
5. Every interactive example is keyboard-reachable and the TUI target
   preserves the same meaning.
6. Approval is off by default; `WAITING` only appears with a real request.

Keep CI small. The required gate is:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace`
- `nsh check crates/ui`
- `nsh check crates/ui/Showcase.tsx`
- existing `nsh test crates/ui` smoke coverage

Do not add a snapshot matrix for every component or a large new UI test suite.
Visual acceptance is performed by the design owner against the showcase and
the shared gallery; component pages live at `/c/<name>` and the agent family
at `/components/chat` in the nsh-glyph gallery, with the full agent
composition under `/blocks/ai-agent`.

## 11. Settings window baseline (P1 reference)

Settings is a global layer opened by `Ctrl+,` or the command palette. Its
168px left navigation lists eight pages: General, Appearance, Models, Context,
Shortcuts, Tools, Data and About. The right side shows the page title and
purpose, then grouped rows with name and description on the left and controls
on the right; changes apply immediately with no Save button, unavailable
controls stay disabled with a reason, narrow layouts wrap the navigation
horizontally, and Shortcuts filters rows live.

Dot Code's `SettingsWindow` composes `SettingsList`, `ThemeSwatches`,
`Switch`, `ToggleGroup`, `Input`, `ListPicker`, `Kbd`, `KeyValueList` and
`NoticeBanner` from `nsh-glyph` 0.5.0. The workspace wires its pages to real
host state and callbacks for theme/scheme, approval policy, connections,
models, defaults, credentials, OAuth, session visibility, archive/restore and
project actions; capabilities the host does not expose render disabled with
the reason. The model/connection dialog remains available for full credential
management and from the status bar.

## 12. Open issues

- `QuestionForm` does not yet expose a disabled-option prop or a built-in
  Other free-text field; `QuestionCard` filters disabled choices (showing
  their reasons beside the form) and supplies its own Other input.
- `ReconnectBar` has no explicit retry-unavailable prop; the workspace uses a
  truthful status alert when `can_retry_now=false` instead of rendering a
  button that cannot wake the host.
- The dedicated inspection pane, terminal drawer, queue chips and in-stream
  correction remain follow-up work; diffs stay inline in P0.
- Plan transitions and background-activity actions need host commands before
  they can be wired into the workspace.

## 13. References

- nsh-glyph design contract: `docs/DESIGN.md` and `docs/TUI.md` in the
  nsh-glyph repository.
- Host event and interaction contract: `docs/host-events.md`.
- FreeHand behavior parity history: `docs/freehand-parity.md`.

# Rewind protocol plan for checkpoints

Status: Wave 4a host, core, native, and `CheckpointTimeline` UI contract
implemented. Wave 4b per-message `RewindButton` wiring and timeline patch
previews are implemented.

Base: `origin/main` at `3c4eb4f`.

## 0. Implementation status (Waves 4a-4b)

- Core: `Checkpoint` carries `title` and `context_path` with serde defaults,
  `UserMessage` carries `turn: Option<u32>`, and durable `Event::RewindApplied`
  is recorded with the target, reverted ids, restored token estimate, and
  overwrite flag.
- Host: `Host::preview_rewind_to_checkpoint`, `Host::rewind_to_checkpoint`, and
  `Host::rewind_to_turn` are implemented in `crates/host/src/rewind.rs`. The
  pre-turn snapshot is captured after context reload/repair on existing
  sessions (or as an empty `ContextFile` on fresh sessions) and before the
  user message is appended. Turn numbers are computed before the user message
  event and `user_turns` increments for every started turn, including failed
  turns with recorded steps.
- Native: `UiCheckpoint` adds `title`, `contextAvailable`, `reverted`, and
  `current`; `UiEvent` adds `turn`; `SessionData.apply` replays
  `RewindApplied` by marking checkpoints reverted, updating `contextTokens`,
  and truncating active events at the target turn's user message. The three
  rewind commands return the `{ok: ...}` envelope with `code` and optional
  `details` on errors.
- UI timeline: `CheckpointTimeline` previews and confirms checkpoints through
  `previewRewindToCheckpoint` / `rewindToCheckpoint`, including overwrite
  confirmation. The selected checkpoint loads every step patch with
  `loadPatch` in chunks until EOF, concatenates them for `DiffView`, and
  clears host-scoped patch state when the active session changes.
- UI transcript: user events map `EventRow.turn` to one current-session
  checkpoint. `RewindButton` is disabled with an explicit reason for missing
  or ambiguous turns, reverted checkpoints, running sessions, archived
  read-only sessions, and missing context snapshots. Preview and confirm use
  the same checkpoint rewind path as the timeline, and the original message
  returns to the composer only after a successful result.
- Remaining: non-Git conversation rewind, snapshot garbage collection, and
  patch paging that does not keep the selected checkpoint preview in memory.

## 1. Current baseline and gaps

### What exists today

- Core checkpoint data is defined in `crates/core/src/event/checkpoint.rs:4-30`
  and emitted as `Event::CheckpointCreated` (`crates/core/src/event/mod.rs:153-156`).
  Each checkpoint carries `id`, `turn`, `created_at`, `turn_status`, the
  recorded change `steps`, per-step `files`, and `file_count`.
- The host creates one checkpoint at the end of a Git-backed turn in
  `crates/host/src/host.rs:459-535`. A turn with no file changes still records
  a checkpoint with no steps; repositories without change tracking do not emit
  `CheckpointCreated` (`crates/host/tests/flow.rs:1759-1790`).
- Step-level revert already exists:
  - `Host::revert_step` reverse-applies one recorded step patch and appends a
    `Note` (`crates/host/src/sessions.rs:399-418`).
  - `Host::preview_revert` classifies one step patch as `restore`, `delete`,
    `preserve`, or `overwrite` without writing
    (`crates/host/src/sessions.rs:420-431`, `crates/host/src/revert.rs:25-110`).
- The native bridge replays `CheckpointCreated` into `UiCheckpoint`
  (`crates/ui/ext/dot-code-native/src/model.rs:265-267`,
  `crates/ui/ext/dot-code-native/src/view.rs:378-440`) and exposes
  `preview_revert` / `revert_step` through `Workbench`
  (`crates/ui/ext/dot-code-native/src/lib.rs:396-419`).
- The snapshot already carries `checkpoints` (`Snapshot.checkpoints` in
  `crates/ui/src/workspace-types.ts:640`) and the UI parses it in
  `crates/ui/src/workspace-state.ts:333`.
- `CheckpointActions` + `UndoPreviewDialog` are wired for the latest
  checkpoint/step path in `crates/ui/src/workspace.tsx:709-786, 2459-2490,
  2738-2753`. They only undo a single recorded step, not a turn suffix.

### What the two components need but the host does not expose

| Gap | Component evidence |
| --- | --- |
| Per-checkpoint display title and clock time | `CheckpointTimelineItem` requires `title` and `time` (`crates/ui/src/components/CheckpointTimeline.tsx:10-20`). `Checkpoint` has no title; `created_at` is an RFC3339 timestamp and needs formatting at the UI boundary. |
| Per-checkpoint `current` / `reverted` state | `CheckpointTimeline` marks `current` and `reverted` items and computes the revert chain from them (`CheckpointTimeline.tsx:43-89, 150-203`). No event or snapshot field currently computes this state. |
| Target/checkpoint-level preview and confirmation | `CheckpointTimeline` supports select, request, confirm, cancel, loading, and preview error (`CheckpointTimeline.tsx:22-34, 240-323`). Only single-step `preview_revert` / `revert_step` exist. |
| Chain-aware, turn-level revert | A turn may have multiple change steps (`host.rs:475-501`); reversing a checkpoint must reverse all active steps from that checkpoint through the current head, in reverse chronological order. No API does this. |
| Conversation/context rewind | `RewindButton` puts the original message back into the composer and shows whole-step undo (`RewindButton.tsx:77-81, 111-181`). The host has no context snapshot or transcript/context restore protocol. |
| Mapping user messages to turns/checkpoints | `Event::UserMessage` has no turn field (`crates/core/src/event/mod.rs:59-63`). `Event::TurnStarted` carries `turn` (`crates/core/src/event/mod.rs:67-70`), and `UiEvent` currently has no turn field. |

## 2. Data model

### 2.1 Prop-by-prop mapping

#### `CheckpointTimelineItem` / `CheckpointTimelineProps`

`CheckpointTimelineItem` is declared at
`crates/ui/src/components/CheckpointTimeline.tsx:10-20`.

| UI field | Required | Source in proposed protocol |
| --- | --- | --- |
| `id` | yes | `Checkpoint.id` |
| `turn` | yes | `Checkpoint.turn` |
| `title` | yes | New `Checkpoint.title` (or fallback from matching turn's user message; see 2.2) |
| `time` | yes | Format `Checkpoint.created_at` in the workspace as local `HH:MM:SS` (showcase convention); fallback to the raw string if parsing fails. `created_at` is currently stamped when the turn ends (`host.rs:524`); keep that as checkpoint time or switch to the `TurnStarted` timestamp if start time is wanted |
| `fileCount` | yes | `Checkpoint.file_count` |
| `files` | optional | `Checkpoint.files`, aggregated per path if the UI wants one row per file (`path`, summed `added`, summed `removed`) |
| `patch` | optional | Forward diff of the selected checkpoint: concatenate its `steps` patches in step order, loaded with the existing chunked `load_patch(session_id, step, offset, limit)` or a new `load_checkpoint_patch` helper |
| `current` | optional | Derived: true for the last checkpoint in event order whose `reverted` is false |
| `reverted` | optional | Derived from `CheckpointCreated` plus `RewindApplied` events (see 2.2) |

`CheckpointTimelineProps` (`CheckpointTimeline.tsx:22-34`) map as follows:

- `checkpoints`: derived from `Snapshot.checkpoints` as above.
- `selectedId` / `onSelect`: workspace-level selection signal, defaulting to
  the `current` checkpoint; selection triggers a preview for the selected
  checkpoint.
- `previewRevertAvailable`: `true` when the host/native preview command is
  present; per-item failures are shown through `previewError`.
- `previewLoading` / `previewError`: request state for the selected checkpoint
  preview.
- `confirmingId` / `onRequestRevert` / `onRevert` / `onCancelRevert`:
  workspace signals and the `rewind_to_checkpoint` command. When
  `confirmingId` is passed as a controlled prop, the workspace owns it and must
  set/clear it on request, confirm, and cancel.
- `hideWhenEmpty`: render the timeline only when the session is Git-backed or
  when at least one checkpoint exists.

#### `RewindButtonProps`

`RewindButtonProps` is declared at
`crates/ui/src/components/RewindButton.tsx:16-35`.

| UI prop | Source / behavior |
| --- | --- |
| `messageText` | Full `EventRow.text` of the user message being annotated |
| `canRewind` | `true` when the event has a resolved turn/checkpoint, the checkpoint is not reverted, the session is not running, and the session is not read-only |
| `reason` | Explicit disabled explanation (no checkpoint, non-Git session, reverted turn, running, archived, missing context snapshot) |
| `readonly` | `state().activeArchived` (or a future read-only session flag) |
| `open` / `onOpenChange` | Workspace-controlled dialog state when the preview needs host data |
| `preview` | `RewindPreview` mapped to `UndoPreviewView` |
| `loading` / `error` / `confirming` | Request state for `preview_rewind_to_checkpoint` and `rewind_to_turn` |
| `previewAvailable` | `true` when `preview_rewind_to_checkpoint` is available; `false` falls back to the component's whole-step confirmation |
| `onOpenPreview` | Fetch the preview for the turn's checkpoint |
| `onConfirmRestore(preview, overwriteConfirmed)` | Call `rewind_to_turn(session_id, turn, overwriteConfirmed)` (or `rewind_to_checkpoint` with the resolved id) |
| `onReturnToComposer(text)` | Put the original message into the composer after a successful rewind; focus the composer |
| `onCancelTurn` | Optional; only meaningful for an in-flight turn. Omit for completed turns or map to the existing `cancel` command for a running turn |

### 2.2 Proposed checkpoint schema extensions

The canonical checkpoint remains an append-only `checkpoint_created` event.
Extend `Checkpoint` additively with serde defaults so existing session logs
still deserialize:

```rust
pub struct Checkpoint {
    pub id: String,
    pub turn: u32,
    #[serde(default)]
    pub title: String,
    pub created_at: String,
    pub turn_status: String,
    pub steps: Vec<CheckpointStep>,
    pub files: Vec<CheckpointFile>,
    pub file_count: u32,
    #[serde(default)]
    pub context_path: Option<String>,
}
```

- `title`: derived at checkpoint creation from the turn's `title_source` / task
  first line (`clean_title`, `crates/host/src/session_store.rs:99-111`). It is
  a display title, not the full prompt.
- `context_path`: session-relative path to the pre-turn canonical context
  snapshot. Wave 4a writes `checkpoints/<checkpoint-id>/context.before.json`
  and stores that relative path. `Option` because old checkpoints never
  captured one.
- Snapshot timing: on a fresh session the snapshot is the empty `ContextFile`
  written before initialization; on an existing session it is written after
  `reload_or_restore` and `repair_open_calls` and before the new user message
  is pushed. Snapshots therefore never include the turn they precede.
- Retention boundary: Wave 4a keeps snapshots for the active prefix and adds
  no garbage collection. Reverted-prefix snapshots remain on disk until a
  future explicit cleanup policy exists. Large base64 images are duplicated
  per snapshot until then.

New durable event for a successful rewind:

```json
{
  "type": "rewind_applied",
  "session_id": "session-1",
  "checkpoint_id": "checkpoint-...",
  "turn": 2,
  "reverted_checkpoint_ids": ["checkpoint-...", "checkpoint-..."],
  "restored_context": true,
  "restored_context_tokens": 1820,
  "overwrite_confirmed": false
}
```

- `reverted_checkpoint_ids` contains every checkpoint from the target onward
  (all ids at/after the target in creation order), so replay is idempotent even
  if some were already reverted.
- `restored_context_tokens` lets the native model update `contextTokens` after
  replay; otherwise the last pre-rewind `UsageUpdated` event leaves a stale
  context count. The host computes it from the restored `ContextFile`.
- The event is appended; `events.jsonl` and checkpoint events are never
  rewritten or deleted. This keeps an audit trail in the transparent
  per-session directory.

### 2.3 Current / reverted / turn-chain semantics

**Source of truth:** the host derives checkpoint state from the event log on
every read and command:

1. Walk `CheckpointCreated` events in append order to build the checkpoint list.
2. Walk `RewindApplied` events and mark every listed id `reverted = true`.
3. `current` is the last checkpoint in append order with `reverted = false`,
   or none when all checkpoints are reverted.

The native model applies the same rules while replaying events. The UI never
invents `current`/`reverted`; those flags arrive in the snapshot and update
when a command refreshes from the host. This replaces the showcase's local
`checkpoints.set(..., reverted: ...)` simulation
(`crates/ui/src/showcase-p1.tsx:1496-1517`).

**Turn ↔ checkpoint relationship:** in the normal path each host turn produces
exactly one checkpoint with `turn = meta.user_turns + 1`. The host computes
that number before appending the user message and writes it to the durable
`UserMessage.turn` field; native replay uses that field directly instead of
waiting for `TurnStarted` to backfill the preceding user message. Older
`UserMessage` events without `turn` deserialize to `None`. To make the
relationship explicit:

- `rewind_to_turn` resolves an active checkpoint whose `turn` matches. Treat
  `rewind_to_checkpoint` as the canonical key; `rewind_to_turn` is a resolver
  plus the same engine.
- Enforce unique turn numbers: every started turn increments `user_turns` on
  both `Ok` and `Err`, including failed turns that recorded change steps.
  Usage, cost, and status semantics on `Err` are unchanged. `rewind_to_turn`
  still rejects corrupt duplicate matches with `ambiguous_turn`;
  `rewind_to_checkpoint` does not depend on turn uniqueness.
- Keep `meta.user_turns` monotonic across rewinds (do not decrement it) so a new
  turn after a rewind gets a fresh number. Reverted turn numbers remain
  historical and cannot be reused; `rewind_to_turn` on one returns
  `already_reverted`.

**User message text for `RewindButton`:** do not duplicate the full prompt in
`Checkpoint`; the UI already renders the user event's `text`. The native
`UiEvent.turn` annotation is sufficient to find the checkpoint and pass the
event's full text to `RewindButton`. Old checkpoints without `title` can either
fall back to an empty/`第 N 轮` title in workspace mapping or derive a title
from the matching user event when that event is still present in the active
transcript.

### 2.4 Proposed host DTOs

Add `crates/host/src/rewind.rs` (or extend `revert.rs`) with serializable
structs using `#[serde(rename_all = "camelCase")]`:

```rust
pub struct RewindPreview {
    pub session_id: String,
    pub checkpoint_id: String,
    pub turn: u32,
    pub checkpoint_ids: Vec<String>, // all suffix checkpoints to mark reverted, target first
    pub step_ids: Vec<u32>,          // steps included in the preview, reverse-apply order
    pub files: Vec<RevertFilePreview>,
    pub can_rewind: bool,
    pub overwrite_count: usize,
    pub reason: Option<String>,
    pub context_available: bool,
}

pub struct RewindOutcome {
    pub session_id: String,
    pub checkpoint_id: String,
    pub turn: u32,
    pub reverted_checkpoint_ids: Vec<String>,
    pub restored_context: bool,
    pub overwrite_applied: bool,
}
```

`RevertFilePreview` from `crates/host/src/revert.rs:8-16` can be reused as the
per-file shape, giving the UI `path`, `status`, `added`, `removed`, `binary`,
and `detail`. `RewindPreview.can_rewind` is broader than the existing
file-only `can_revert`: it may be true for a context-only rewind with zero
file changes (and false when the context snapshot is missing).

## 3. Commands and semantics

### 3.1 Host API

```rust
impl Host {
    pub fn preview_rewind_to_checkpoint(
        &self,
        session_id: &str,
        checkpoint_id: &str,
    ) -> Result<RewindPreview, HostError>;

    pub fn rewind_to_checkpoint(
        &self,
        session_id: &str,
        checkpoint_id: &str,
        overwrite_confirmed: bool,
    ) -> Result<RewindOutcome, HostError>;

    pub fn rewind_to_turn(
        &self,
        session_id: &str,
        turn: u32,
        overwrite_confirmed: bool,
    ) -> Result<RewindOutcome, HostError>;
}
```

`overwrite_confirmed` is required rather than inferred from a previous preview.
A preview is advisory and does not reserve files; without an explicit flag a
conflicting rewind must fail with `conflict` and write nothing. If the owner
prefers the literal two-argument command names from the brief, keep the
explicit flag in an additional command name rather than silently overwriting.

### 3.2 Why `preview_rewind_to_checkpoint` is needed

Yes. `preview_revert(session_id, step)` cannot answer this for a checkpoint:

- A checkpoint may contain multiple steps (`host.rs:475-501`); later steps and
  later turns can touch the same files, so per-step previews against the live
  tree are not a reliable chain preview.
- `CheckpointTimeline` needs preview loading/error/availability state and
  overwrite information before showing its confirm block
  (`CheckpointTimeline.tsx:240-323`).
- `RewindButton` reuses `UndoPreviewDialog`, which expects per-file status,
  `canRevert`, `overwriteCount`, and `reason`
  (`crates/ui/src/components/UndoPreviewDialog.tsx:19-35`).

The preview must simulate the full reverse-application sequence (target
checkpoint's steps through the latest active checkpoint, latest step first) in
a temporary copy/index/worktree without touching the project. It should
aggregate per path and report `overwrite` when a path cannot be safely
reversed; binary patches remain `overwrite` as in the existing preview.

The preview DTO need not carry megabytes of patch text. For `CheckpointTimeline`'s
diff pane, the workspace can compose the selected checkpoint's forward patches
from existing `load_patch` calls (one per step, bounded to the first chunk), or
the host can add a chunked `load_checkpoint_patch(session_id, checkpoint_id,
offset, limit)` if concatenating steps in the UI becomes awkward.

### 3.3 What a rewind does

For `rewind_to_checkpoint(session_id, target, overwrite_confirmed)`:

1. Resolve the session, acquire its `SessionLock`, and reject a concurrently
   running session with `session_busy`.
2. Rebuild checkpoint state from `events.jsonl`. Reject an unknown target with
   `checkpoint_not_found`, a reverted target with `already_reverted`, and a
   missing patch/context snapshot with `expired` / `context_unavailable`.
3. Determine the affected checkpoints: the target and every checkpoint after
   it in creation order (only active ones contribute patches; listing all ids
   is fine because a reverse-apply sequence skips preserve/reverted changes).
4. Build the reverse-apply sequence: checkpoints latest-to-target, steps
   latest-to-earliest. Preflight the whole sequence with the same dry-run logic
   as preview. If `overwrite_count > 0` and `overwrite_confirmed` is false,
   return `conflict` with the conflicting paths and write nothing.
5. Apply the reverse patches to the working tree. Wave 4a splits each step
   patch into per-file sections, backs up every touched file, and replays the
   sections against the working tree in reverse chain order. With
   `overwrite_confirmed: true`, a conflicting file is reconstructed by
   replaying its reverse chain on the tracker's stored post-turn baseline in
   `changes/base`, or on an absent file when the chain created or deleted it.
   If an apply fails partway, restore the backups and surface `apply_failed`
   (or `rollback_failed` when restoration is incomplete); never mark the
   rewind applied on failure.
6. Restore the canonical context from `target.context_path` (validate/parse
   before writing) and save through `DiskContextStore` so both `context.json`
   and `context.last-good.json` are updated (`session_store.rs:330-390`). If
   the snapshot is missing, refuse the rewind by default rather than leaving
   the model conversation out of sync.
7. Append `Event::RewindApplied` with the target, reverted ids, restored
   context token estimate, and overwrite flag; verify `EventLog::write_error`
   before reporting success. Update `meta.updated_at`, set `meta.status` to
   `"idle"`, and save `session.json`. Do not decrement `meta.user_turns` or
   roll back billing usage/cost.
8. Keep all patch files and old events. New turns continue with the next
   monotonic turn number and a fresh checkpoint.

Preview is read-only and does not acquire the session lock, but it reports
`session_busy` when `SessionLock::is_locked` sees an active run. Rewind
commands acquire the lock and recompute the chain and conflicts before
writing. Context validation happens before any working-tree write. Rollback
restores touched files, both context files, and session metadata when an
apply or event-log write fails.

`RewindApplied` replay in native/UI should trim the **active transcript view**
from the target turn's first event onward, while retaining the checkpoint list
(with reverted badges) and the append-only event log for audit. If product
wants ghosted transcript history instead, the alternative is to keep the
events and mark turns `reverted`; that requires additional transcript UI not
present today.

### 3.4 Error taxonomy

Existing native commands return `{ "ok": false, "error": "..." }`. New rewind
commands should add a stable `code` (and optional `details` such as conflicting
paths) while keeping `error` human-readable:

| Code | When | UI handling |
| --- | --- | --- |
| `session_not_found` / `ambiguous_session` | Existing session lookup failures | Show action error |
| `session_busy` | `SessionLock::acquire` fails because a run is active | Disable rewind while running; show busy reason |
| `checkpoint_not_found` | Target id is unknown in this session | Refresh snapshot, show stale/removed reason |
| `turn_not_found` / `ambiguous_turn` | `rewind_to_turn` cannot resolve a unique checkpoint | Disable that button / refresh |
| `already_reverted` | Target was already marked reverted | Show "已撤销"; no confirm action |
| `expired` | Context snapshot or a referenced patch file is missing/unreadable | Show unavailable reason; do not partially revert |
| `context_unavailable` | Old session has no pre-turn context snapshot | Disable conversation rewind; keep step-level undo if desired |
| `not_git_repository` | No change tracking/checkpoint support | Hide timeline; disable `RewindButton` with reason |
| `conflict` | Preview has `overwriteCount > 0` and `overwrite_confirmed` is false | Open `UndoPreviewDialog`/second confirmation; retry with overwrite flag |
| `read_only_session` / `permission_denied` | Archived read-only policy or filesystem permission failure | Show read-only reason; no partial write |
| `apply_failed` / `rollback_failed` | Patch execution failed | Show error; warn if rollback needs manual inspection |

### 3.5 Relationship to `revert_step` / `preview_revert`

Keep the step APIs for step-scoped behavior, but do not make them the
checkpoint rewind path:

- `revert_step` / `preview_revert` remain single-step, work on any recorded
  step, and append only the existing `Note` (`reverted step N`). They do not
  modify context, transcript, or checkpoint `reverted` flags.
- `rewind_to_checkpoint` / `rewind_to_turn` are suffix, turn-level operations:
  they reverse every active step in the suffix, restore context, and emit
  `RewindApplied`.
- Do not infer `reverted` from existing `reverted step N` notes; otherwise a
  partial step undo would falsely mark a whole turn reverted. Also avoid
  letting a subsequent rewind try to reverse already step-reverted files;
  preview must classify those as `preserve` or reject with a clear conflict.
- `CheckpointActions` currently takes the latest checkpoint's last step and
  calls `revert_step` (`workspace.tsx:766-773`). Once `rewind_to_checkpoint`
  exists, migrate that handoff (or keep it explicitly labeled step undo) so the
  two UI paths do not disagree about whether the checkpoint is reverted.

## 4. Host → native → UI mapping

### 4.1 Host/core changes

- `crates/core/src/event/checkpoint.rs`: add `title` and optional
  `context_path` with serde defaults.
- `crates/core/src/event/mod.rs`: add `Event::RewindApplied` (durable; not a
  delta) and update event schema tests around
  `crates/core/src/event/mod.rs:381-455`.
- `crates/host/src/host.rs`: compute checkpoint title from the turn's task,
  create the pre-turn context snapshot before appending the user message
  (`host.rs:344-385, 402-410`), and pass the snapshot path/title into
  `Checkpoint` (`host.rs:511-535`). Also fix unique turn numbering for
  error-with-steps checkpoints (`host.rs:511-545`).
- `crates/host/src/rewind.rs` (new) or `revert.rs`: chain-aware dry-run,
  reverse-apply, context restore, and DTOs. Reuse `changes::patch_file`,
  `changes::apply_check`/`apply_reverse`, and `revert::preview` helpers where
  possible.
- `crates/host/src/sessions.rs`: expose the three public host methods
  (`preview_rewind_to_checkpoint`, `rewind_to_checkpoint`, `rewind_to_turn`)
  alongside `revert_step` / `preview_revert` (`sessions.rs:399-431`).
- `crates/host/src/lib.rs`: re-export `RewindPreview`, `RewindOutcome` (and the
  new event variant via the existing `Event` export).
- Update `docs/host-events.md:418-560` and `docs/ui-design.md:254-260, 340-343`
  with the new event and commands in the implementation PR.

### 4.2 Native changes

- `crates/ui/ext/dot-code-native/src/view.rs`:
  - Extend `UiCheckpoint` (`view.rs:378-440`) with `title`, `reverted`,
    `current`, and `contextAvailable`.
  - Add `turn: Option<u32>` to `UiEvent` (`model.rs:799-819`), serialized as
    `turn`; `null` for events outside a turn.
- `crates/ui/ext/dot-code-native/src/model.rs`:
  - `SessionData.checkpoints` stores title and reverted state; compute
    `current` when building the snapshot (`model.rs:610-640, 735-762`).
  - Handle `Event::RewindApplied` in `SessionData.apply`
    (`model.rs:46-50, 265-286`): mark listed ids reverted, update
    `context_tokens` from `restored_context_tokens`, and trim active
    `self.events` from the target turn's first event onward.
  - Copy `UserMessage.turn` directly to `UiEvent.turn`; do not wait for
    `TurnStarted` to backfill an earlier user message. `from_events` replay
    and live `apply_stored` both pass through the same `SessionData.apply`.
- `crates/ui/ext/dot-code-native/src/lib.rs`:
  ```rust
  pub fn preview_rewind_to_checkpoint(
      &self,
      session_id: String,
      checkpoint_id: String,
  ) -> String;
  pub fn rewind_to_checkpoint(
      &mut self,
      session_id: String,
      checkpoint_id: String,
      overwrite_confirmed: bool,
  ) -> String;
  pub fn rewind_to_turn(
      &mut self,
      session_id: String,
      turn: u32,
      overwrite_confirmed: bool,
  ) -> String;
  ```
  Follow the existing JSON envelope (`{ok:true, preview}` / `{ok:true, result}`
  vs `{ok:false, error, code, details?}`). On rewind success call
  `self.refresh()` like `revert_step` does (`lib.rs:407-419`) so the snapshot
  cache and revision
  update. `preview_rewind_to_checkpoint` is read-only and must not call
  `refresh` or write files.
- `Snapshot` serialization: existing `checkpoints` and `events` arrays gain the
  camelCase fields above (`createdAt`, `turnStatus`, `fileCount`,
  `contextAvailable`, `reverted`, `current`, `turn`); no new top-level snapshot
  key is required.

### 4.3 TypeScript snapshot/state parsing

- `crates/ui/src/workspace-types.ts`:
  - Extend `CheckpointRow` (`workspace-types.ts:285-293`) with `title: string`,
    `reverted: boolean`, `current: boolean`, `contextAvailable?: boolean`.
  - Extend `EventRow` (`workspace-types.ts:28-46`) with
    `turn?: number | null`.
  - Add `RewindPreviewRow` / `RewindResultRow` types mirroring the DTOs.
  - Add to `WorkbenchClient` (`workspace-types.ts:689-735`):
    `previewRewindToCheckpoint(sessionId, checkpointId): string`,
    `rewindToCheckpoint(sessionId, checkpointId, overwriteConfirmed): string`,
    `rewindToTurn(sessionId, turn, overwriteConfirmed): string`.
- `crates/ui/src/workspace-state.ts`:
  - Normalize `checkpoints` in `parseSnapshot` (`workspace-state.ts:333`) so
    old fixtures/snapshots without new fields default to
    `title: cp.title ?? ""`, `reverted: cp.reverted ?? false`,
    `current: cp.current ?? false`, `contextAvailable: cp.contextAvailable ?? false`.
  - Normalize `events` (`workspace-state.ts:342-348`) with `turn: event.turn ?? null`.
  - Keep `EMPTY_SNAPSHOT` (`workspace-state.ts:77`) compatible; add defaults
    only if a top-level rewind capability field is introduced.

### 4.4 `workspace.tsx` / transcript wiring points

Approximate locations in `crates/ui/src/workspace.tsx` (no code in this wave):

- **State** near `workspace.tsx:234-242`: add controlled selection
  (`selectedCheckpointId`), `rewindPreview`, `rewindLoading`, `rewindError`,
  `rewindConfirmingId`, and a per-turn rewind state. Key transient state by
  `sessionId + checkpointId` (the existing `checkpointResolution` only stores
  an id and can be stale across session switches).
- **Derived helpers** near `workspace.tsx:257-260, 540-548`: add
  `timelineItems()` mapping `state().checkpoints` to
  `CheckpointTimelineItem` (`time` from `createdAt`, `current`/`reverted` from
  snapshot, `patch` from selected checkpoint's step patches), plus
  `checkpointForTurn(turn)` and `canRewindTurn(turn)`.
- **Preview/revert handlers** near `workspace.tsx:709-786`: add
  `selectCheckpoint(id)`, `requestRewindCheckpoint(id)` (calls preview, opens
  `UndoPreviewDialog` if `overwriteCount > 0` or preview is unavailable, else
  sets inline `confirmingId`), `confirmRewindCheckpoint(id, overwrite)`
  (calls native command, clears state, refreshes, focuses composer), and
  `cancelRewind`. Reuse `openUndoPreview`/`confirmUndo` only as patterns; do
  not overload the single-step `undoStep` state with a checkpoint target.
- **Timeline placement** near `workspace.tsx:2454-2500`: render
  `<CheckpointTimeline ... />` from `timelineItems()`, with select/preview/
  request/confirm/cancel callbacks and `previewRevertAvailable={() => true}`.
  Gate the existing latest-checkpoint `CheckpointActions` strip
  (`workspace.tsx:2459-2490`) on `!latestCheckpoint().reverted` so a reverted
  checkpoint does not retain an active-looking handoff.
- **UndoPreviewDialog** at `workspace.tsx:2738-2753`: either reuse it with
  `preview` mapped to `UndoPreviewView` and extend the dialog/review type with
  an optional rewind target label (the current dialog title hardcodes `Undo
  step N?`, `UndoPreviewDialog.tsx:129-137`), or add a small wrapper for
  checkpoint/turn rewinds.
- **Transcript / RewindButton**:
  - Thread a `rewind` context or callbacks from `WorkspaceView` through
    `Transcript` into `EventView` (`crates/ui/src/workspace-parts.tsx:990-1215`).
  - In the user-message branch (`workspace-parts.tsx:889-912`), render
    `RewindButton` with the event's full text and the resolved turn/checkpoint
    state. Only user messages with a mapped checkpoint should get an enabled
    button; non-Git/old/reverted/running turns receive a disabled button with
    an explicit `reason`.
  - For `onOpenPreview`, call `previewRewindToCheckpoint` with the event's
    checkpoint id and store the mapped `UndoPreviewView`.
  - `RewindButton.finishRestore` calls `onConfirmRestore` and then
    `onReturnToComposer` synchronously (`RewindButton.tsx:77-81`). Since the
    native command is synchronous, set a per-request success flag in
    `onConfirmRestore` and have `onReturnToComposer` move the text into `draft`
    and focus the composer only when that flag is true; otherwise show the
    error without returning the message to the composer.
  - `onCancelTurn` is optional; omit it for completed turns. For an in-flight
    turn, disable rewind (`canRewind=false`, reason) or wire it only to the
    existing `cancel` command, not to `rewind_to_turn`.

**Wave 4b implementation note:** `WorkspaceView` resolves each user event's
turn to a unique checkpoint, passes a `TranscriptRewindContext` through
`Transcript` to `EventView`, and keys transient preview state by active
session and checkpoint. The per-message confirm path calls the shared
`rewindToCheckpoint` executor using the resolved checkpoint id. The composer
restore keyed to that request is set only after an `ok` result with a rewind
payload; failures surface in the action error and leave the draft untouched.

## 5. Compatibility, risks, and mitigations

1. **Old sessions without checkpoint state.**
   - Old `CheckpointCreated` events deserialize with `title = ""`,
     `context_path = None`; `reverted`/`current` default to false. Show
     `第 N 轮`/fallback title and disable conversation rewind with
     `context_unavailable` unless a context snapshot exists. Never mark a
     checkpoint reverted when only files were restored.
2. **Old fixtures / snapshots.**
   - `parseSnapshot` must default the new nested fields; `workspace-types.ts`
     consumers must use optional chaining/fallbacks where old fixtures bypass
     the parser. Add a fixture test with a pre-rewind snapshot shape.
3. **Duplicate turn numbers on error paths.**
   - `host.rs:511-545` can emit an error checkpoint without incrementing
     `user_turns`. Fix turn allocation or reject duplicate `rewind_to_turn`
     targets; checkpoint ids remain the safe primary key.
4. **Context rebuild is not derivable from the event log.**
   - `context.json` is model-editable, may contain compaction summaries,
     developer notes, tool calls/outputs, and base64 images; events do not
     capture arbitrary context edits. A pre-turn snapshot is therefore
     required for faithful rewind. Using `context.last-good.json` is not enough
     because it only stores the latest context.
5. **Transcript replay.**
   - Keep `events.jsonl` append-only, but make the active transcript a derived
     view cut at `RewindApplied` (trim from the target turn's first event).
     Replay and live paths must use the same `SessionData.apply` logic so a
     restart does not resurrect reverted turns. Update `context_tokens` from
     `restored_context_tokens`; keep billing usage/cost historical.
6. **Undo-chain consistency.**
   - `revert_step` does not update checkpoints; do not derive `reverted` from
     its `Note` events. `CheckpointActions` should be migrated or clearly
     labeled as step-scoped. Previously reverted/preserved files must be
     skipped or classified `preserve`, not reverse-applied twice.
7. **Multi-step / multi-turn patch ordering and atomicity.**
   - Reverse steps latest-to-earliest and checkpoints latest-to-target.
     Existing `preview_revert` checks one section against the live tree; a
     suffix preview/apply needs a chain-aware simulation and preflight. A
     mid-chain failure can leave a partial working tree; roll back applied
     patches in forward order and report `apply_failed`.
8. **Binary, deleted, untracked, and committed files.**
   - Binary patches and overlapping later edits are `overwrite`; require the
     explicit overwrite flag. Rewind restores working-tree content only; it
     never rewrites commits or index history. Committed changes that are still
     present in the working tree may still be reversed as working-tree edits;
     document this boundary.
9. **Storage and tamper surface.**
   - Per-turn context snapshots duplicate large `context.json` payloads,
     including base64 images. Budget retention/GC (for example keep snapshots
     for active prefixes, prune only with an explicit policy) or deduplicate
     large payloads before shipping. Wave 4a keeps the active prefix and adds
     no GC; reverted snapshots stay until an explicit cleanup policy exists.
     Bash has full filesystem access, so
     snapshots/patches can be deleted or edited; always validate/parse before
     applying and return `expired` rather than trusting them.
10. **Concurrency and preview races.**
    - `SessionLock` makes a run and rewind mutually exclusive
      (`session_store.rs:392-408`), but preview is lock-free/advisory. Recompute
    checks and conflicts inside `rewind_to_checkpoint` under the lock; return
    `conflict`/`session_busy` if the tree changed after preview.
11. **Non-Git sessions.**
    - Checkpoint tracking only starts when `ChangeTracker::start` returns
      `Some` (`host.rs:459-460`). Wave 1 should keep rewind Git-only and show
      the explicit `not_git_repository` reason rather than pretending context
      rewind is available.
12. **Event-log forward compatibility.**
    - `read_events` silently skips lines that fail to deserialize
      (`crates/host/src/session_store.rs:492-505`). Older binaries reading a
      log containing the new `rewind_applied` variant would drop those lines.
      Keep host and native/UI upgrades paired, or add a benign unknown-event
      handling path before relying on the new variant in mixed-version
      environments.

## 6. Minimal test set

All tests stay offline and use temp directories / existing fake model servers.

### Host (`crates/host/tests/flow.rs` or a focused `rewind` test module)

1. `checkpoint_records_turn_title_and_pre_turn_context_snapshot` — one turn
   with a title and a change; assert the new fields and snapshot file.
2. `rewind_to_checkpoint_restores_files_and_context` — two or three turns,
   including the same file edited across turns; rewind to turn 2; assert
   working tree matches pre-turn-2 state, `context.json` / `context.last-good`
   equal the snapshot, and the user message from turn 2 is no longer active.
3. `rewind_marks_target_and_later_checkpoints_reverted` — assert
   `RewindApplied`, reverted ids, no `current` when all are reverted, and that
   a new turn appends a fresh `current` checkpoint with a higher turn number.
4. `preview_rewind_is_dry_run_and_requires_overwrite_confirmation` — modify a
   file after the checkpoint; preview reports `overwrite`; rewind with
   `overwrite_confirmed = false` fails with `conflict` and writes nothing;
   retry with `true` succeeds.
5. `rewind_reverses_multiple_steps_in_reverse_order` — one turn with two
   edits to the same file (or a delete after add); assert exact final content
   and reverse step ordering.
6. `rewind_rejects_unknown_reverted_busy_and_expired_targets` — stale id,
   already reverted turn, missing patch/context snapshot, and active run
   (`session_busy`) produce the expected codes/errors without writes.
7. `old_checkpoint_event_without_new_fields_still_deserializes` — serde
   compatibility and a safe `context_unavailable` decision.

### Native (`crates/ui/ext/dot-code-native/src/model.rs` / `lib.rs` tests)

8. `snapshot_replays_rewind_and_trims_active_transcript` — replay user/turn/
   checkpoint/rewind/new-turn events; assert `checkpoints[i].reverted/current`,
   `contextTokens`, `events` trimming, and `UiEvent.turn`.
9. `rewind_command_returns_preview_and_refreshes_snapshot` — exercise the
   native JSON envelopes (`ok`, `code`, `preview`/`result`) and refresh after
   success (local fake server or seeded host).

### UI (`crates/ui` tests)

10. `parse_snapshot_defaults_old_checkpoint_and_event_rows` — missing fields
    parse to safe defaults and do not crash rendering.
11. Component/workspace test for `CheckpointTimeline` selecting/previewing a
    checkpoint and requiring overwrite confirmation, plus `RewindButton`
    returning the original text to the composer only after a successful rewind.

Keep the existing `revert_step`, `preview_revert`, and checkpoint flow tests
green; they remain the step-level contract.

## 7. Work estimate and recommended split

Estimates assume one engineer familiar with this repository and do not include
visual redesign.

### Wave 4a — CheckpointTimeline + `rewind_to_checkpoint` (recommended first)

1. Core/host protocol: checkpoint title + context snapshot, `RewindApplied`,
   `RewindPreview`/`RewindOutcome`, unique turn numbering, host rewind engine
   (chain preview, reverse apply, context restore, errors). **~2-3 dev-days.**
2. Native bridge: snapshot fields/replay, transcript trimming, commands and
   refresh. **~1 dev-day.**
3. UI wiring for `CheckpointTimeline`: types/parser, timeline mapping,
   preview/confirm/overwrite dialog path, placement. **~1-1.5 dev-days.**
4. Tests and fixture updates (host/native/UI), plus `docs/host-events.md` /
   `docs/ui-design.md` updates. **~1-1.5 dev-days.**

Subtotal: **~5-7 dev-days** (plus ~1 day buffer for snapshot storage and
multi-step patch edge cases).

### Wave 4b — `RewindButton` per message + `rewind_to_turn`

1. Add `UiEvent.turn` / `EventRow.turn` and turn-to-checkpoint resolution
   (partly in 4a if convenient), `rewind_to_turn` wrapper.
2. Wire `RewindButton` into the user-message branch of `EventView`, map
   `RewindPreview` to `UndoPreviewView`, make `UndoPreviewDialog` accept a
   rewind target label, and ensure composer restore happens only on success.
3. Tests for turn resolution, stale/ambiguous turns, disabled reasons, and
   composer text restoration.

Subtotal: **~1.5-3 dev-days** after 4a.

### Deferred / follow-up

- Non-Git session rewind (decouple context rewind from `ChangeTracker`).
- Chunked `load_checkpoint_patch` / large diff paging in the timeline.
- Re-apply ("put back") API; docs already mark this unavailable
  (`docs/ui-design.md:340-343`).
- Context snapshot retention/GC and large-image deduplication.
- Migrating `CheckpointActions` and step-level undo into one status model, and
  any ghosted-transcript presentation of reverted turns.

### Decisions for the owner before implementation

1. First-turn rewind policy: allow rewinding turn 1 to an empty conversation
   (the protocol supports it when a checkpoint/snapshot exists), or keep the
   component's disabled example "首轮之前不可回退".
2. Old sessions without context snapshots: refuse rewind with
   `context_unavailable` (recommended) or offer a files-only degraded action.
3. Turn numbering after rewind: monotonic (recommended; avoids collisions and
   preserves timeline history) vs. contiguous renumbering.
4. Overwrite API shape: explicit `overwrite_confirmed` parameter (recommended)
   vs. separate confirmed command.
5. Whether reverted transcript events should be trimmed from active view
   (recommended for context accuracy) or rendered as ghosted history.

## 8. Evidence index

- Checkpoint schema: `crates/core/src/event/checkpoint.rs:4-30`
- `Event::CheckpointCreated` and `TurnStarted`/`UserMessage`:
  `crates/core/src/event/mod.rs:59-70, 153-156`
- Checkpoint creation and turn numbering: `crates/host/src/host.rs:402-410,
  459-545`
- Context loading/saving and pre-turn message append:
  `crates/host/src/host.rs:344-385`,
  `crates/host/src/session_store.rs:325-390`
- Step revert/preview: `crates/host/src/sessions.rs:399-431`,
  `crates/host/src/revert.rs:8-110`, `crates/host/src/changes.rs:275-310`
- Native checkpoint/view/event generation:
  `crates/ui/ext/dot-code-native/src/view.rs:378-440`,
  `crates/ui/ext/dot-code-native/src/model.rs:46-50, 265-286, 610-640, 735-762,
  799-819`
- Native commands: `crates/ui/ext/dot-code-native/src/lib.rs:396-419`
- Component contracts: `crates/ui/src/components/CheckpointTimeline.tsx:10-34`,
  `crates/ui/src/components/RewindButton.tsx:16-35`,
  `crates/ui/src/components/UndoPreviewDialog.tsx:19-46`
- UI state/types: `crates/ui/src/workspace-types.ts:28-46, 270-293, 640, 689-735`,
  `crates/ui/src/workspace-state.ts:77, 333-348`
- Existing workspace wiring: `crates/ui/src/workspace.tsx:234-242, 257-260,
  709-786, 2459-2490, 2738-2753`,
  `crates/ui/src/workspace-parts.tsx:889-912`
- Existing docs: `docs/host-events.md:418-560`,
  `docs/ui-design.md:254-260, 340-343`

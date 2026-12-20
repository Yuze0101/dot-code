# Host event contract

This document defines the data contract between `dot-code-host` and the NSH
project components. Events are serialized with a `type` discriminator in
`snake_case`. Nested object fields are also `snake_case`.

Durable events are appended to the session's `events.jsonl`. Streaming text and
transient reconnect state are delivered to live consumers but are not written
to that file. The contract extends the existing event stream; it does not add a
model tool, change the model-managed context format, or change Bash execution
permissions.

The P0 UI work wires this data plane to the run loop and to the NSH app:
interactive runs pause on approvals and questions, the host broker waits for
the answer, and `dot-code-native` exposes the resulting state in its snapshot.

## Event summary

| Event | Durable | Producer |
| --- | --- | --- |
| `approval_requested` | yes | `Host::request_approval` |
| `approval_resolved` | yes | `Host::resolve_approval` |
| `question_requested` | yes | `Host::request_question` |
| `question_resolved` | yes | `Host::resolve_question` |
| `tasks_updated` | yes | `Host::update_tasks` |
| `plan_updated` | yes | `Host::update_plan` |
| `usage_updated` | yes | agent loop after each provider response |
| `reconnect_changed` | no | agent provider retry loop |
| `checkpoint_created` | yes | host after a turn in a Git repository |
| `rewind_applied` | yes | `Host::rewind_to_checkpoint` / `Host::rewind_to_turn` |

Every event carries `session_id`. `approval_requested`,
`question_requested`, `tasks_updated`, and `plan_updated` accept an `id` on
their payload so later events can be correlated. Host write methods validate
the payload, reject duplicate request/resolution identifiers, and reject
non-increasing plan revisions.

## Approvals

`approval_requested` contains a complete, display-ready request:

```json
{
  "type": "approval_requested",
  "session_id": "session-1",
  "request": {
    "id": "approval-1",
    "kind": "command",
    "title": "Allow this command?",
    "body": "The command removes the build directory.",
    "tool": "bash",
    "command": "rm -rf build",
    "paths": ["build"],
    "preview": "$ rm -rf build",
    "risk": "high",
    "risk_label": "destructive",
    "default_option_id": "deny",
    "options": [
      {
        "id": "once",
        "label": "Allow once",
        "action": "allow_once",
        "disabled": false,
        "reason": null
      },
      {
        "id": "deny",
        "label": "Deny",
        "action": "deny",
        "disabled": false,
        "reason": null
      }
    ],
    "note": {
      "label": "Reason for denial",
      "placeholder": "Optional note",
      "required": false
    },
    "expires_at": "2026-12-20T12:00:00Z"
  }
}
```

`kind` is one of `command`, `file_write`, `external_read`, `network`, `mcp`, or
`other`. `risk` is one of `low`, `medium`, `high`, or `critical`. Option
actions are `allow_once`, `allow_session`, `allow_always`, or `deny`.

Validation requires at least one enabled allow option, one enabled deny
option, unique option identifiers, and reasons for disabled options.
`default_option_id`, when present, must point to an enabled `deny` or
`allow_once` option. Critical requests cannot contain `allow_session` or
`allow_always`, even as disabled choices.

Resolution records either a selected option or an expiry/cancellation:

```json
{
  "type": "approval_resolved",
  "session_id": "session-1",
  "resolution": {
    "request_id": "approval-1",
    "outcome": "denied",
    "option_id": "deny",
    "note": "Keep the build directory."
  }
}
```

Outcomes are `allowed_once`, `allowed_session`, `allowed_always`, `denied`,
`expired`, and `cancelled`. A selected option must be enabled and must match
the recorded outcome. The host API is:

```rust
host.request_approval(session_id, ApprovalRequest)?;
host.resolve_approval(session_id, ApprovalResolution)?;
```

`ApprovalCard` maps `kind`, `risk`, `risk_label`, `preview`, `command`,
`paths`, `body`, `options`, `default_option_id`, `note`, and `expires_at` to
`DecisionCard`. It derives pending/decided/expired state by joining the two
events on the request identifier. The project component chooses labels,
keyboard shortcuts, transport, and any permission-rule behavior.

In the run loop, approvals are governed by `ApprovalPolicy`:

- `allow_all` (the default, approvals off) never asks.
- `dangerous` asks for commands classified as high risk by
  `command_risk(command)`.
- `ask` asks before every Bash command not already approved for the session.

The host emits `approval_requested`, waits through `InteractionBroker`, and
only then emits `approval_resolved`. `allowed_session` and `allowed_always`
remember the exact command for the rest of that run. A denied approval emits
`tool_started`/`tool_finished` with `status: "denied"`, records the refusal
and note in the tool output, and lets the model continue. Cancellation or
expiry resolves the pending request before the turn ends.

## Questions

`question_requested` carries one or more prompts:

```json
{
  "type": "question_requested",
  "session_id": "session-1",
  "request": {
    "id": "question-1",
    "title": "Clarify the implementation",
    "description": null,
    "questions": [
      {
        "id": "scope",
        "kind": "multi_select",
        "prompt": "Which targets should change?",
        "description": null,
        "required": true,
        "options": [
          {
            "id": "api",
            "label": "API",
            "description": "Public interface",
            "disabled": false,
            "disabled_reason": null
          },
          {
            "id": "ui",
            "label": "UI",
            "description": null,
            "disabled": false,
            "disabled_reason": null
          }
        ],
        "allow_other": true,
        "other_label": "Other",
        "min_selections": 1,
        "max_selections": 3,
        "placeholder": null
      }
    ],
    "allow_skip": true,
    "submit_label": "Apply",
    "expires_at": null
  }
}
```

Question kinds are `single_select`, `multi_select`, `boolean`, and `text`.
Selectable questions require options; Boolean and text questions do not.
`allow_other` adds one selectable choice to the minimum and maximum bounds.

`question_resolved` contains an outcome and typed answers:

```json
{
  "type": "question_resolved",
  "session_id": "session-1",
  "response": {
    "request_id": "question-1",
    "outcome": "answered",
    "answers": [
      {
        "question_id": "scope",
        "selected": ["api"],
        "text": null,
        "boolean": null,
        "other": "CLI",
        "skipped": false
      }
    ]
  }
}
```

Outcomes are `answered`, `skipped`, and `cancelled`. An answered response must
satisfy every required prompt, cannot select disabled options, and must match
the prompt's answer type. Skipping the whole request is rejected when
`allow_skip` is false. Individual optional prompts use `skipped: true`.
The host API is:

```rust
host.request_question(session_id, QuestionRequest)?;
host.resolve_question(session_id, QuestionResponse)?;
```

`QuestionCard` passes `questions`, `allow_skip`, and labels to
`QuestionForm`, derives progress from the question order, and maps each answer
back to the arrays above. It owns the instruction sent to the model after a
skip or cancellation.

Interactive model runs are told about the `dot-code-question` fence in their
system prompt. When a response has no tool calls and ends with:

````text
```dot-code-question
{"title":"Short decision title","questions":[...]}
```
````

the harness strips the fence from visible assistant text, validates the
request, emits `question_requested`, and waits for `question_resolved` through
the same broker. A malformed fence becomes a visible harness note instead of a
crash. The typed response is appended to the model context as a user message
and the turn continues. Because the protocol rides on the assistant's normal
text response, Dot Code keeps exactly one native `bash` tool and a
model-managed context file.

## Tasks and plans

`tasks_updated` carries a reusable checklist:

```json
{
  "type": "tasks_updated",
  "session_id": "session-1",
  "tasks": {
    "id": "tasks-1",
    "title": "Implementation",
    "items": [
      {
        "id": "step-1",
        "title": "Update parser",
        "detail": null,
        "status": "in_progress",
        "blocked_reason": null,
        "call_id": "call-1",
        "output_path": "/session/outputs/0001.log"
      }
    ]
  }
}
```

Task statuses are `pending`, `in_progress`, `completed`, and `blocked`.
Blocked items require `blocked_reason`. `call_id` and `output_path` let a task
jump to its recorded tool output.

`plan_updated` embeds the same task list and adds the plan-specific data:

```json
{
  "type": "plan_updated",
  "session_id": "session-1",
  "plan": {
    "id": "plan-1",
    "goal": "Add word_count",
    "summary": "Keep the public API small.",
    "status": "awaiting_confirmation",
    "tasks": {
      "id": "tasks-1",
      "title": "Implementation",
      "items": []
    },
    "files": [
      {
        "path": "src/lib.rs",
        "action": "modify",
        "added": 14,
        "removed": 2,
        "binary": false
      }
    ],
    "revision": {
      "number": 1,
      "added_item_ids": [],
      "changed_item_ids": [],
      "removed_item_ids": []
    }
  }
}
```

Plan statuses are `draft`, `awaiting_confirmation`, `confirmed`, `executing`,
`completed`, and `cancelled`. File actions are `create`, `modify`, and
`delete`. Revision numbers start at 1 and must increase for each update to the
same plan. Added and changed identifiers must exist in `plan.tasks`; removed
identifiers must not. This gives `PlanCard` the step diff and `PlanHandoff` the
current handoff state. `TaskChecklist` consumes the same `tasks.items` array.
The host API is:

```rust
host.update_tasks(session_id, TaskList)?;
host.update_plan(session_id, Plan)?;
```

## Context usage

`usage_updated` keeps its existing fields and adds optional `context`:

```json
{
  "type": "usage_updated",
  "session_id": "session-1",
  "usage": {
    "input_tokens": 1240,
    "output_tokens": 86,
    "cached_tokens": 612
  },
  "cost_usd": 0.18,
  "context_tokens": 32400,
  "context_window": 128000,
  "context": {
    "estimated_tokens": 31120,
    "breakdown": {
      "system_tokens": 3100,
      "tool_schema_tokens": 420,
      "tool_result_tokens": 18700,
      "message_tokens": 8900
    },
    "free_tokens": 95600,
    "cache_read_tokens": 23328,
    "compaction_threshold_tokens": 128000,
    "manual_compaction_available": false
  }
}
```

`context_tokens` is the provider's latest `input_tokens`, so it is the value
used for the meter and percentage. `context.breakdown` and
`context.estimated_tokens` are local estimates split by category: serialized
text and JSON use four bytes per token, while attached images use the fixed
per-image estimate from the context implementation instead of their base64
size. They are not presented as an exact tokenizer result.
`free_tokens` is `context_window - context_tokens` and saturates at zero.
`cache_read_tokens` is the latest request's provider cache count, so the
project computes cache hit as `cache_read_tokens / context_tokens`.

Dot Code currently compacts only as an overflow fallback, so
`compaction_threshold_tokens` equals the provider window. There is no manual
compact host command in this change, so `manual_compaction_available` is
`false` and `ContextMeter` renders the action disabled.

The native snapshot exposes the latest `context` object as `contextDetails`.
`ContextMeter` uses it for the breakdown, cache-hit, free-token and threshold
readings, and keeps COMPACT NOW disabled with the reason when
`manual_compaction_available` is false. Unknown windows show the used total
without guessing a limit.

## Reconnect status

`reconnect_changed` carries a transient state machine payload:

```json
{
  "type": "reconnect_changed",
  "session_id": "session-1",
  "status": {
    "phase": "reconnecting",
    "stage": "stream",
    "attempt": 2,
    "max_attempts": 5,
    "delay_ms": 400,
    "message": "stream ended unexpectedly",
    "resumes_turn": true,
    "can_retry_now": false,
    "can_cancel": true
  }
}
```

Phases are `disconnected`, `reconnecting`, `recovered`, `failed`, and
`cancelled`. Stages are `request` and `stream`. Request and stream budgets are
reported separately, matching the existing provider retry configuration.
The existing informational `note` events remain for compatibility with
headless clients.

`can_cancel` is true while a retry delay is active because cancellation uses
the existing turn cancel token. `can_retry_now` is false because the host does
not expose a wake-up control for an in-flight backoff. The contract requires
that retry stay disabled with a reason rather than promise a wake-up that
cannot happen. A recovered event says the current turn continues. A failed
event is followed by the normal durable error event.

The native snapshot exposes the latest status as `reconnect`. While
`can_retry_now` is false, the shared workspace does not render a retry action:
it shows the phase, attempt budget and message in an inline alert and keeps
cancel available only when `can_cancel` is true. This is the explicit
degradation required for unavailable capabilities.

## Checkpoints

In a Git repository, the host records one `checkpoint_created` event per user
turn. A turn with no file changes still records a checkpoint with no steps.
Repositories without change tracking do not emit the event.

```json
{
  "type": "checkpoint_created",
  "session_id": "session-1",
  "checkpoint": {
    "id": "checkpoint-6e7c6bc6b4994c9885b1a1ec78294c59",
    "turn": 2,
    "title": "Fix parser edge cases",
    "created_at": "2026-12-20T12:41:08Z",
    "turn_status": "completed",
    "steps": [
      {
        "step": 3,
        "call_id": "call-3",
        "patch_path": "/session/changes/0003.patch"
      }
    ],
    "files": [
      {
        "step": 3,
        "path": "src/lib.rs",
        "status": "modified",
        "added": 14,
        "removed": 2,
        "binary": false
      }
    ],
    "file_count": 1,
    "context_path": "checkpoints/checkpoint-6e7c6bc6b4994c9885b1a1ec78294c59/context.before.json"
  }
}
```

`steps` is in chronological order. `files` keeps one entry per changed path
per step; `file_count` counts unique paths across the whole turn. File
statuses are `added`, `modified`, and `deleted`. Existing `changes` events
remain available per Bash call, and the patch files referenced by `steps` are
read through the existing chunked patch APIs.

`title` is the cleaned first line of the turn's task, and `context_path` is
the session-relative path to the canonical context snapshot captured before
the turn's user message is appended. The host writes the snapshot after
reloading and repairing the context (or from an empty `ContextFile` on a fresh
session) so the snapshot never contains the turn's own user message. Old
checkpoint events without `title` or `context_path` deserialize with an empty
title and no snapshot; they cannot be rewound.

`Event::UserMessage` carries `turn: Option<u32>` (serde default `null` for old
logs). The host computes the monotonic turn number before appending the user
message so native replay can map user messages to checkpoints without waiting
for `turn_started`. `user_turns` increments for every started turn, including
turns that fail after recording change steps, so a retry never reuses a turn
number.

Active prefix snapshots are retained without garbage collection in Wave 4a.
Any future cleanup must keep the snapshots for active checkpoints and use an
explicit retention policy before pruning reverted prefixes; large base64
images are duplicated per snapshot until that policy exists.

`CheckpointActions` and `UndoPreviewDialog` use `id`, `turn`, `created_at`,
`turn_status`, `steps`, and `files` to render the handoff and preview. The host
records the snapshot data; permission and confirmation rules remain project
behavior.

Undo keeps the existing whole-step `revert_step` semantics, with a dry-run
per-file preview available first:

```rust
host.preview_revert(session_id, step)? -> RevertPreview
host.revert_step(session_id, step)?;
```

`preview_revert` reads the recorded step patch, splits it into per-file
sections, and runs `git apply --reverse --check` (with a forward check as the
fallback) in a temporary directory. It writes nothing to the project. The
response is:

```json
{
  "sessionId": "session-1",
  "step": 3,
  "files": [
    {
      "path": "src/lib.rs",
      "status": "restore",
      "added": 14,
      "removed": 2,
      "binary": false,
      "detail": "The step's edits will be removed from this file."
    },
    {
      "path": "scratch.txt",
      "status": "delete",
      "added": 9,
      "removed": 0,
      "binary": false,
      "detail": "The file was created by this step and will be deleted."
    },
    {
      "path": "config.json",
      "status": "overwrite",
      "added": 3,
      "removed": 1,
      "binary": false,
      "detail": "Changes made after this step overlap the reverted range; confirm before applying."
    }
  ],
  "can_revert": true,
  "overwrite_count": 1,
  "reason": "Conflicting files need explicit overwrite confirmation."
}
```

File statuses are `restore`, `delete`, `preserve` and `overwrite`. Binary
patches and overlapping later edits are classified as `overwrite`; the dialog
requires a second confirmation before calling `revert_step`. When no file is
safe to revert, `can_revert` is false and `reason` explains why.

### Checkpoint rewind

Checkpoint-level rewind reverses the target checkpoint and every active
checkpoint after it, latest checkpoint first and latest step first, then
restores the target's pre-turn context. Step-level `revert_step` /
`preview_revert` remain single-step operations and never mark a checkpoint
reverted.

```rust
host.preview_rewind_to_checkpoint(session_id, checkpoint_id)? -> RewindPreview
host.rewind_to_checkpoint(session_id, checkpoint_id, overwrite_confirmed: bool)? -> RewindOutcome
host.rewind_to_turn(session_id, turn, overwrite_confirmed: bool)? -> RewindOutcome
```

`preview_rewind_to_checkpoint` is a read-only dry-run: it locks nothing,
reports `session_busy` when the session lock is held, and simulates the full
reverse-apply chain in a temporary directory without writing the session or
project. `rewind_to_checkpoint` and `rewind_to_turn` acquire the `SessionLock`
and recompute conflicts under it. The preview DTO is:

```json
{
  "sessionId": "session-1",
  "checkpointId": "checkpoint-6e7c6bc6b4994c9885b1a1ec78294c59",
  "turn": 2,
  "checkpointIds": ["checkpoint-6e7c6bc6b4994c9885b1a1ec78294c59"],
  "stepIds": [3],
  "files": [
    {
      "path": "src/lib.rs",
      "status": "restore",
      "added": 14,
      "removed": 2,
      "binary": false,
      "detail": "The turn's edits will be removed from this file."
    }
  ],
  "canRewind": true,
  "overwriteCount": 0,
  "reason": null,
  "contextAvailable": true
}
```

`checkpointIds` lists the target and later checkpoints in creation order;
`stepIds` lists the steps in reverse-apply order. Files are aggregated per
path across the reverted suffix. `status` is `restore`, `delete`, `preserve`,
or `overwrite`. Binary patches and files changed after the checkpoint are
`overwrite`; without `overwrite_confirmed: true` the rewind returns
`conflict` with `details.paths` and writes nothing. With confirmation the host
reconstructs conflicting files from the recorded chain and the tracker's
stored baseline, backing up every touched file first.

On success the host restores the context snapshot by parsing and validating
it and saving through `DiskContextStore::save` (updating both `context.json`
and `context.last-good.json`), appends:

```json
{
  "type": "rewind_applied",
  "session_id": "session-1",
  "checkpoint_id": "checkpoint-6e7c6bc6b4994c9885b1a1ec78294c59",
  "turn": 2,
  "reverted_checkpoint_ids": ["checkpoint-6e7c6bc6b4994c9885b1a1ec78294c59"],
  "restored_context": true,
  "restored_context_tokens": 1820,
  "overwrite_confirmed": false
}
```

and marks the session `idle` with an updated timestamp. It does not decrement
`user_turns` or roll back billing, usage, or cost. The `RewindOutcome` DTO
carries `sessionId`, `checkpointId`, `turn`, `revertedCheckpointIds`,
`restoredContext`, and `overwriteApplied`. Checkpoint state is derived from
`checkpoint_created` and `rewind_applied` events: every recorded id is
reverted, and the current checkpoint is the last non-reverted one.

Opening a conflicting file writes the reconstructed pre-turn state over the
working tree (or removes a file the chain created); rollback restores backups
when any step fails. Failure codes are stable: `session_not_found`,
`ambiguous_session`, `session_busy`, `checkpoint_not_found`, `turn_not_found`,
`ambiguous_turn`, `already_reverted`, `expired`, `context_unavailable`,
`not_git_repository`, `conflict`, `read_only_session`, `permission_denied`,
`apply_failed`, and `rollback_failed`. Old sessions without a context snapshot
are rejected with `context_unavailable`; there is no files-only fallback.
Rewinds restore working-tree content only and never rewrite commits or index
history.

## Run loop, broker, and native bridge

Interactive runs in the host use a host-owned `UserInput` implementation:

1. The run loop emits `approval_requested` or `question_requested` and
   registers the request with `InteractionBroker`.
2. The broker stores the pending request and blocks the run thread on a
   condition variable.
3. The UI calls `resolve_approval` or `resolve_question` with the session and
   request identifiers. The broker records the decision and returns once the
   run loop has emitted the matching `approval_resolved` or
   `question_resolved`.
4. A cancelled turn cancels pending broker requests with outcome `cancelled`.

`Host::run` applies the configured `approval_policy` only to interactive runs;
headless runs stay `allow_all`. While a request is pending for the active
session, the native snapshot reports `status: "waiting"` and the UI withholds
the composer's send action.

The `dot-code-native` snapshot now adds:

- `approvalPolicy` and `reasoningEffort`
- `approvals` and `questions` (request + resolution/response)
- `tasks` and `plans` (including plan revision identifiers)
- `contextDetails`
- `checkpoints`
- `reconnect`

Checkpoint rows serialize `id`, `turn`, `title`, `createdAt`, `turnStatus`,
`steps`, `files`, `fileCount`, `contextAvailable`, `reverted`, and `current`;
event rows carry `turn` (`null` outside user messages and old logs). Replay
marks checkpoints listed in `rewindApplied`, updates `contextTokens` from
`restoredContextTokens`, and trims the active transcript from the target
turn's user message onward while keeping reverted checkpoints in the list.

`Workbench` exposes the matching calls:

```ts
resolveApproval(sessionId, requestId, optionId, note): string
resolveQuestion(sessionId, responseJson): string
previewRevert(sessionId, step): string
revertStep(sessionId, step): string
previewRewindToCheckpoint(sessionId, checkpointId): string
rewindToCheckpoint(sessionId, checkpointId, overwriteConfirmed): string
rewindToTurn(sessionId, turn, overwriteConfirmed): string
setApprovalPolicy(policy): string
```

The rewind commands follow the existing `{ok: ...}` envelope: preview returns
`{ "ok": true, "preview": RewindPreview }`, rewind returns
`{ "ok": true, "result": RewindOutcome }` after refreshing the snapshot, and
errors carry `error`, `code`, and optional `details`. Preview never refreshes
the snapshot.
`ApprovalCard`, `QuestionCard`, `PlanCard`, `CheckpointActions`,
`UndoPreviewDialog`, `ContextMeter`, and `ThinkingBlock` consume those
snapshots directly. `ProjectPicker`, `TrustPrompt`, `ModelEffortPicker`,
`ActivityInbox`, `ProviderCard`, and `OAuthDeviceFlow` are project components
for the existing project, model and connection surfaces; the P0 showcase
exercises their full state matrices.

## Scope boundary

The run loop, broker and native bridge now turn approvals and questions into
real waiting states. Dot Code still deliberately does not add a second model
tool, a permission-rules engine, a question tool, a manual compaction command,
a plan-transition command, a background-activity action API, or a wake-up
control for retry backoff. Those gaps are surfaced as disabled controls with
reasons instead of fake buttons.

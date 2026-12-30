import { expect, test } from "nsh/test";
import { reduceEnvelope, stateFromSnapshot } from "./reducer";
import { groupThreadBlocks } from "./worked";
import type {
  EventEnvelope,
  Row,
  SessionSnapshot,
  ToolRow,
} from "./types";

function toolRow(
  id: string,
  callId: string,
  overrides: Partial<ToolRow> = {},
): ToolRow {
  return {
    kind: "tool",
    id,
    callId,
    tool: "bash",
    action: "eval",
    description: "run a command",
    code: "ls",
    status: "success",
    edits: [],
    ...overrides,
  };
}

test("worked grouping aggregates calls, failures, edits and keeps final answer", () => {
  const rows: Row[] = [
    { kind: "user", id: "u1", text: "change files" },
    toolRow("t1", "c1", {
      edits: [
        {
          path: "a.ts",
          status: "modified",
          added: 2,
          removed: 1,
          diff: "@@ -1 +1 @@\n-old\n+new",
        },
      ],
    }),
    { kind: "assistant", id: "a1", text: "Editing a.ts" },
    { kind: "reasoning", id: "r1", text: "Need to check b.ts" },
    toolRow("t2", "c2", {
      status: "error",
      edits: [
        {
          path: "b.ts",
          status: "modified",
          added: 1,
          removed: 0,
          diff: "@@ -0,0 +1 @@\n+new",
        },
      ],
    }),
    { kind: "assistant", id: "a2", text: "All done." },
  ];
  const blocks = groupThreadBlocks(
    rows,
    {
      u1: {
        startedAtMs: 1_000,
        durationMs: 2_500,
        status: "completed",
      },
    },
    { running: false, now: 9_999 },
  );
  expect(blocks.length).toBe(2);
  expect(blocks[0].kind).toBe("row");
  const turn = blocks[1];
  expect(turn.kind).toBe("worked");
  if (turn.kind !== "worked") return;
  expect(turn.id).toBe("turn-u1");
  expect(turn.calls).toBe(2);
  expect(turn.failures).toBe(1);
  expect(turn.files).toBe(2);
  expect(turn.added).toBe(3);
  expect(turn.removed).toBe(1);
  expect(turn.failed).toBe(true);
  expect(turn.collapsed).toBe(false);
  expect(turn.showWorkedHeader).toBe(true);
  expect(turn.durationMs).toBe(2_500);
  expect(turn.final?.text).toBe("All done.");
  expect(turn.work.map((item) => item.kind)).toEqual([
    "activity",
    "narration",
    "reasoning",
    "activity",
  ]);
});

test("successful turns collapse and failed turns stay expanded", () => {
  const rows: Row[] = [
    { kind: "user", id: "u1", text: "one" },
    toolRow("t1", "c1"),
    { kind: "assistant", id: "a1", text: "Done." },
    { kind: "user", id: "u2", text: "two" },
    toolRow("t2", "c2", { status: "error" }),
    { kind: "assistant", id: "a2", text: "Failed." },
  ];
  const blocks = groupThreadBlocks(
    rows,
    {
      u1: { durationMs: 1_200, status: "completed" },
      u2: { durationMs: 800, status: "error" },
    },
    { running: false },
  );
  const turns = blocks.filter((block) => block.kind === "worked");
  expect(turns.length).toBe(2);
  if (turns[0].kind !== "worked" || turns[1].kind !== "worked") return;
  expect(turns[0].collapsed).toBe(true);
  expect(turns[0].failed).toBe(false);
  expect(turns[1].collapsed).toBe(false);
  expect(turns[1].failed).toBe(true);
});

test("running turns stay expanded and report elapsed time", () => {
  const rows: Row[] = [
    { kind: "user", id: "u1", text: "run" },
    toolRow("t1", "c1", { status: "success" }),
    { kind: "assistant", id: "a1", text: "Working on it", streaming: true },
  ];
  const blocks = groupThreadBlocks(
    rows,
    { u1: { startedAtMs: 1_000, status: "running" } },
    { running: true, now: 4_500 },
  );
  const turn = blocks[1];
  expect(turn.kind).toBe("worked");
  if (turn.kind !== "worked") return;
  expect(turn.running).toBe(true);
  expect(turn.collapsed).toBe(false);
  expect(turn.durationMs).toBe(3_500);
  // While running the last assistant text is still displayed below the block,
  // and is not treated as a final answer only after completion.
  expect(turn.final?.streaming).toBe(true);
});

test("history metrics and thinking blocks restore Worked turns with diffs", () => {
  const snapshot: SessionSnapshot = {
    session_id: "s1",
    title: "History",
    cwd: "/repo",
    running: false,
    history: {
      transcript_items: [
        {
          type: "message",
          role: "user",
          content: [{ type: "input_text", text: "read the readme" }],
        },
        {
          type: "function_call",
          call_id: "call-1",
          name: "bash",
          arguments: JSON.stringify({
            action: "eval",
            description: "List files",
            code: "ls",
          }),
        },
        {
          type: "function_call_output",
          call_id: "call-1",
          output: "README.md",
        },
        {
          type: "message",
          role: "assistant",
          content: [{ type: "output_text", text: "I found README.md." }],
        },
      ],
      edits: {
        "call-1": [
          {
            path: "README.md",
            status: "modified",
            added: 2,
            removed: 1,
            diff: "@@ -1 +1 @@\n-old\n+new",
          },
        ],
      },
      metrics: [
        {
          started_at_ms: 100,
          duration_ms: 2_500,
          status: "completed",
        },
      ],
      thinking: [
        {
          started_at_ms: 100,
          blocks: [
            { after_calls: 0, text: "Plan the read" },
            { after_calls: 1, text: "Check the output" },
          ],
        },
      ],
    },
  };
  const state = stateFromSnapshot(snapshot, 0);
  expect(state.rows.some((row) => row.kind === "reasoning")).toBe(true);
  const tool = state.rows.find((row) => row.kind === "tool");
  expect(tool && tool.kind === "tool" ? tool.edits.length : 0).toBe(1);
  const meta = Object.values(state.turnMeta)[0];
  expect(meta?.durationMs).toBe(2_500);
  expect(meta?.status).toBe("completed");
  const blocks = groupThreadBlocks(state.rows, state.turnMeta, { running: false });
  const turn = blocks.find((block) => block.kind === "worked");
  expect(turn && turn.kind === "worked").toBe(true);
  if (!turn || turn.kind !== "worked") return;
  expect(turn.calls).toBe(1);
  expect(turn.files).toBe(1);
  expect(turn.added).toBe(2);
  expect(turn.removed).toBe(1);
  expect(turn.durationMs).toBe(2_500);
  expect(turn.collapsed).toBe(true);
  expect(turn.final?.text).toBe("I found README.md.");
  expect(turn.work.filter((item) => item.kind === "reasoning").length).toBe(2);
});

function envelope(
  seq: number,
  timestampMs: number,
  event: Record<string, any>,
): EventEnvelope {
  return { seq, session_id: "s1", timestamp_ms: timestampMs, event };
}

test("steer finalizes the current Worked turn and opens a fresh one", () => {
  const empty: SessionSnapshot = {
    session_id: "s1",
    title: "Live",
    cwd: "/repo",
    running: false,
    history: { transcript_items: [], edits: {} },
  };
  let state = stateFromSnapshot(empty, 0);
  state = reduceEnvelope(
    state,
    envelope(1, 1_000, {
      type: "agent",
      event: { TurnStarted: { started_at_ms: 1_000 } },
    }),
  );
  state = reduceEnvelope(
    state,
    envelope(2, 1_010, {
      type: "agent",
      event: { UserMessage: { text: "first", images: [] } },
    }),
  );
  const firstAnchor = state.currentTurnKey!;
  state = reduceEnvelope(
    state,
    envelope(3, 1_100, {
      type: "agent",
      event: {
        ToolStarted: {
          call_id: "c1",
          tool: "bash",
          action: "eval",
          description: "List files",
          code: "ls",
          editing: [],
        },
      },
    }),
  );
  state = reduceEnvelope(
    state,
    envelope(4, 1_300, {
      type: "agent",
      event: {
        ToolFinished: {
          call_id: "c1",
          tool: "bash",
          action: "eval",
          status: 0,
          duration_ms: 20,
          output_preview: "ok",
          edits: [],
        },
      },
    }),
  );
  state = reduceEnvelope(
    state,
    envelope(5, 5_000, {
      type: "agent",
      event: { Steer: { text: "second", images: [] } },
    }),
  );
  const secondAnchor = state.currentTurnKey!;
  expect(secondAnchor).not.toBe(firstAnchor);
  expect(state.turnMeta[firstAnchor].status).toBe("completed");
  expect(state.turnMeta[firstAnchor].durationMs).toBe(4_000);
  expect(state.turnMeta[firstAnchor].showWorkedHeader).toBe(true);
  expect(state.turnMeta[secondAnchor].status).toBe("running");
  expect(state.turnMeta[secondAnchor].startedAtMs).toBe(5_000);

  state = reduceEnvelope(
    state,
    envelope(6, 7_000, {
      type: "agent",
      event: { TurnFinished: { status: "completed" } },
    }),
  );
  expect(state.turnMeta[secondAnchor].durationMs).toBe(2_000);
  expect(state.turnMeta[secondAnchor].status).toBe("completed");
});

test("unchanged turns and work items are reused across streaming updates", () => {
  const tool = toolRow("t1", "c1");
  const firstRows: Row[] = [
    { kind: "user", id: "u1", text: "first" },
    { kind: "reasoning", id: "r1", text: "plan" },
    tool,
    { kind: "assistant", id: "a1", text: "done" },
  ];
  const firstMeta = {
    u1: { durationMs: 1_000, status: "completed" },
  };
  const first = groupThreadBlocks(firstRows, firstMeta, { running: false });
  const firstTurn = first.find((block) => block.kind === "worked");
  expect(firstTurn).toBeTruthy();
  if (!firstTurn || firstTurn.kind !== "worked") return;
  expect(firstTurn.id).toBe("turn-u1");

  // A new running turn streams in after the completed one.
  const secondRows: Row[] = [
    ...firstRows,
    { kind: "user", id: "u2", text: "second" },
    { kind: "reasoning", id: "r2", text: "thinking", streaming: true },
  ];
  const secondMeta = {
    ...firstMeta,
    u2: { startedAtMs: 2_000, status: "running" },
  };
  const second = groupThreadBlocks(secondRows, secondMeta, {
    running: true,
    now: 3_000,
    previous: first,
  });
  const secondWorked = second.filter((block) => block.kind === "worked");
  expect(secondWorked.length).toBe(2);
  // The completed turn keeps its object identity (no downstream invalidation).
  expect(secondWorked[0]).toBe(firstTurn);

  // A delta inside the running turn only replaces the changed reasoning item.
  const updatedRows: Row[] = firstRows
    .slice()
    .concat([
      { kind: "user", id: "u2", text: "second" },
      { kind: "reasoning", id: "r2", text: "thinking more", streaming: true },
    ]);
  const third = groupThreadBlocks(updatedRows, secondMeta, {
    running: true,
    now: 3_100,
    previous: second,
  });
  const thirdWorked = third.filter((block) => block.kind === "worked");
  expect(thirdWorked[0]).toBe(firstTurn);
  if (thirdWorked[1].kind !== "worked" || secondWorked[1].kind !== "worked") return;
  expect(thirdWorked[1]).not.toBe(secondWorked[1]);
  expect(thirdWorked[1].id).toBe(secondWorked[1].id);
});

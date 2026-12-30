import { expect, test } from "nsh/test";
import {
  addOptimisticUser,
  reduceEnvelope,
  reduceEnvelopes,
  stateFromSnapshot,
} from "./reducer";
import type { EventEnvelope, SessionSnapshot } from "./types";

function snapshot(overrides: Partial<SessionSnapshot> = {}): SessionSnapshot {
  return {
    session_id: "s1",
    title: "Demo",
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
        "README.md": [
          {
            path: "README.md",
            status: "modified",
            added: 2,
            removed: 1,
            diff: "@@ -1 +1 @@\n-old\n+new",
          },
        ],
      },
    },
    ...overrides,
  };
}

function envelope(seq: number, event: Record<string, any>): EventEnvelope {
  return { seq, session_id: "s1", timestamp_ms: seq, event };
}

test("snapshot maps history rows, tools and edits", () => {
  const state = stateFromSnapshot(snapshot(), 7);
  expect(state.sessionId).toBe("s1");
  expect(state.rows.length).toBe(3);
  expect(state.rows[0].kind).toBe("user");
  const tool = state.rows[1];
  expect(tool.kind).toBe("tool");
  if (tool.kind === "tool") {
    expect(tool.callId).toBe("call-1");
    expect(tool.code).toBe("ls");
    expect(tool.outputPreview).toBe("README.md");
  }
  expect(state.edits.length).toBe(1);
  expect(state.edits[0].path).toBe("README.md");
  expect(state.lastSeq).toBe(7);
});

test("history parses peer messages from peer prompt turns into peer rows", () => {
  const base = snapshot();
  base.history = {
    transcript_items: [
      {
        type: "message",
        role: "user",
        content: [{ type: "input_text", text: "[peer message from scout]\nhello peer" }],
      },
    ],
    edits: {},
  };
  const state = stateFromSnapshot(base, 1);
  expect(state.rows.length).toBe(1);
  const row = state.rows[0];
  expect(row.kind).toBe("peer");
  if (row.kind === "peer") {
    expect(row.from).toBe("scout");
    expect(row.text).toBe("hello peer");
  }
});

test("live events stream text, adopt optimistic users and dedupe seq", () => {
  let state = stateFromSnapshot(snapshot(), 0);
  const optimistic = addOptimisticUser(state, "next question");
  state = optimistic.state;
  // The wire echo adopts the optimistic row instead of duplicating it.
  state = reduceEnvelope(
    state,
    envelope(1, {
      type: "agent",
      event: { UserMessage: { text: "next question", images: [] } },
    }),
  );
  expect(state.rows.filter((row) => row.kind === "user").length).toBe(2);
  const adopted = state.rows[state.rows.length - 1];
  expect(adopted.kind).toBe("user");
  if (adopted.kind === "user") expect(adopted.local).toBe(false);

  state = reduceEnvelope(
    state,
    envelope(2, { type: "agent", event: { TurnStarted: { started_at_ms: 1 } } }),
  );
  state = reduceEnvelope(
    state,
    envelope(3, { type: "agent", event: { TextDelta: { delta: "Hello " } } }),
  );
  state = reduceEnvelope(
    state,
    envelope(4, { type: "agent", event: { TextDelta: { delta: "world" } } }),
  );
  const streaming = state.rows[state.rows.length - 1];
  expect(streaming.kind).toBe("assistant");
  if (streaming.kind === "assistant") {
    expect(streaming.text).toBe("Hello world");
    expect(streaming.streaming).toBe(true);
  }
  expect(state.streaming).toBe(true);

  // A duplicate seq must not change the state.
  const duplicate = reduceEnvelope(
    state,
    envelope(4, { type: "agent", event: { TextDelta: { delta: " again" } } }),
  );
  expect(duplicate).toBe(state);

  state = reduceEnvelope(
    state,
    envelope(5, { type: "agent", event: { TurnFinished: { status: "completed" } } }),
  );
  expect(state.streaming).toBe(false);
  expect(state.running).toBe(false);
});

test("tool lifecycle updates rows and merges reviewable edits", () => {
  let state = stateFromSnapshot(snapshot(), 0);
  state = reduceEnvelope(
    state,
    envelope(1, {
      type: "agent",
      event: {
        ToolStarted: {
          call_id: "call-2",
          tool: "javascript",
          action: "eval",
          description: "Patch a file",
          code: "edit()",
          editing: ["src/a.ts"],
        },
      },
    }),
  );
  const started = state.rows[state.rows.length - 1];
  expect(started.kind).toBe("tool");
  if (started.kind === "tool") expect(started.status).toBe("running");

  state = reduceEnvelope(
    state,
    envelope(2, {
      type: "agent",
      event: {
        ToolFinished: {
          call_id: "call-2",
          tool: "javascript",
          action: "eval",
          status: 0,
          duration_ms: 12,
          output_path: "",
          output_preview: "patched",
          bindings: [],
          table: null,
          conflict: false,
          edits: [
            {
              path: "src/a.ts",
              status: "modified",
              added: 1,
              removed: 0,
              diff: "@@ -0,0 +1 @@\n+const a = 1;",
            },
          ],
        },
      },
    }),
  );
  const finished = state.rows[state.rows.length - 1];
  expect(finished.kind).toBe("tool");
  if (finished.kind === "tool") {
    expect(finished.status).toBe("success");
    expect(finished.outputPreview).toBe("patched");
  }
  expect(state.edits.some((edit) => edit.path === "src/a.ts")).toBe(true);
});

test("batch reducer matches sequential reduction and dedupes a stream", () => {
  const events: EventEnvelope[] = [];
  let seq = 1;
  events.push(
    envelope(seq++, { type: "agent", event: { UserMessage: { text: "go", images: [] } } }),
  );
  events.push(
    envelope(seq++, { type: "agent", event: { TurnStarted: { started_at_ms: 1 } } }),
  );
  for (let i = 0; i < 200; i += 1) {
    events.push(envelope(seq++, { type: "agent", event: { TextDelta: { delta: "x" } } }));
  }
  events.push(envelope(seq - 1, { type: "agent", event: { TextDelta: { delta: "dup" } } }));
  events.push(
    envelope(seq++, { type: "agent", event: { ReasoningDelta: { delta: "think" } } }),
  );
  events.push(
    envelope(seq++, { type: "agent", event: { TurnFinished: { status: "completed" } } }),
  );

  let sequential = stateFromSnapshot(snapshot(), 0);
  for (const item of events) sequential = reduceEnvelope(sequential, item);
  const batched = reduceEnvelopes(stateFromSnapshot(snapshot(), 0), events);

  expect(batched).toEqual(sequential);
  const last = batched.rows[batched.rows.length - 1];
  expect(last.kind).toBe("reasoning");
  if (last.kind === "reasoning") {
    expect(last.text).toBe("think");
    expect(last.streaming).toBe(false);
  }
  const assistant = batched.rows[batched.rows.length - 2];
  expect(assistant.kind).toBe("assistant");
  if (assistant.kind === "assistant") expect(assistant.text.length).toBe(200);
});

test("a 2000-delta streaming frame folds in one bounded pass", () => {
  const events: EventEnvelope[] = [];
  for (let i = 0; i < 2000; i += 1) {
    events.push(envelope(i + 1, { type: "agent", event: { TextDelta: { delta: "x" } } }));
  }
  const started = Date.now();
  const next = reduceEnvelopes(stateFromSnapshot(snapshot(), 0), events);
  const elapsed = Date.now() - started;
  expect(elapsed).toBeLessThan(1000);
  const last = next.rows[next.rows.length - 1];
  expect(last.kind).toBe("assistant");
  if (last.kind === "assistant") expect(last.text.length).toBe(2000);
});

test("usage, effort, jobs, peers and user cells fold into session state", () => {
  let state = stateFromSnapshot(snapshot(), 0);
  state = reduceEnvelope(
    state,
    envelope(1, {
      type: "agent",
      event: {
        UsageUpdated: {
          usage: { input_tokens: 120, output_tokens: 40, cached_tokens: 20 },
          context_tokens: 900,
          context_window: 8000,
          cost_usd: 0.0123,
        },
      },
    }),
  );
  expect(state.contextTokens).toBe(900);
  expect(state.contextWindow).toBe(8000);
  expect(state.costUsd).toBe(0.0123);
  expect(state.inputTokens).toBe(120);

  state = reduceEnvelope(
    state,
    envelope(2, { type: "agent", event: { EffortChanged: { effort: "high" } } }),
  );
  expect(state.effort).toBe("high");

  state = reduceEnvelope(
    state,
    envelope(3, {
      type: "jobs_changed",
      running: [{ id: 7, command: "sleep 5", state: "running" }],
    }),
  );
  expect(state.jobs.length).toBe(1);
  expect(state.jobs[0].command).toBe("sleep 5");

  state = reduceEnvelope(
    state,
    envelope(4, {
      type: "peers_changed",
      members: [],
      messages: [{ id: "m1", from: "p1", from_name: "Planner", to: "me", text: "ping" }],
    }),
  );
  expect(state.peerAlerts[0]).toBe("Planner: ping");
  // Peer inbox messages are tracked for alerts/dedupe without appending a
  // duplicate row at the bottom; the chronological peer wake turn comes from
  // transcript.json as a UserMessage below.
  // Repeating the same message does not duplicate the row.
  const beforeLen = state.rows.length;
  state = reduceEnvelope(
    state,
    envelope(5, {
      type: "peers_changed",
      members: [],
      messages: [{ id: "m1", from: "p1", from_name: "Planner", to: "me", text: "ping" }],
    }),
  );
  expect(state.rows.length).toBe(beforeLen);

  state = reduceEnvelope(
    state,
    envelope(6, {
      type: "user_cell",
      cell: {
        call_id: "cell-1",
        tool: "javascript",
        code: "1 + 1",
        status: 0,
        output: "2",
        duration_ms: 5,
      },
    }),
  );
  const cell = state.rows[state.rows.length - 1];
  expect(cell.kind).toBe("tool");
  if (cell.kind === "tool") {
    expect(cell.action).toBe("run");
    expect(cell.code).toBe("1 + 1");
    expect(cell.outputPreview).toBe("2");
  }

  state = reduceEnvelope(
    state,
    envelope(7, {
      type: "agent",
      event: {
        ContextEdited: {
          accepted: true,
          before_items: 4,
          after_items: 2,
          before_tokens: 300,
          after_tokens: 150,
        },
      },
    }),
  );
  const notice = state.rows[state.rows.length - 1];
  expect(notice.kind).toBe("notice");
  if (notice.kind === "notice") expect(notice.message).toContain("4 → 2");
});

test("peer wake turns already in the transcript are shown as peer rows in place", () => {
  let state = stateFromSnapshot(
    snapshot({
      history: {
        transcript_items: [
          {
            type: "message",
            role: "user",
            timestamp_ms: 1000,
            content: [{ type: "input_text", text: "hello" }],
          },
          {
            type: "message",
            role: "assistant",
            timestamp_ms: 2000,
            content: [{ type: "output_text", text: "answer" }],
          },
          {
            type: "message",
            role: "user",
            timestamp_ms: 3000,
            content: [{ type: "input_text", text: "[peer message from Scout]\nping" }],
          },
          {
            type: "message",
            role: "assistant",
            timestamp_ms: 4000,
            content: [{ type: "output_text", text: "pong" }],
          },
        ],
      },
    }),
    0,
  );
  expect(state.rows.map((row) => row.kind)).toEqual(["user", "assistant", "peer", "assistant"]);
  state = reduceEnvelope(
    state,
    envelope(1, {
      type: "peers_changed",
      members: [],
      messages: [
        {
          id: "m-ping",
          from: "p1",
          from_name: "Scout",
          to: "me",
          text: "ping",
          timestamp_ms: 3000,
        },
      ],
    }),
  );
  expect(state.rows.length).toBe(4);
  expect(state.rows.map((row) => row.kind)).toEqual(["user", "assistant", "peer", "assistant"]);
  const peer = state.rows[2];
  if (peer.kind === "peer") {
    expect(peer.from).toBe("Scout");
    expect(peer.text).toBe("ping");
  }
});

test("peer wake turns from the transcript stay in chronological order without duplicates", () => {
  const state = stateFromSnapshot(
    snapshot({
      history: {
        transcript_items: [
          {
            type: "message",
            role: "user",
            timestamp_ms: 1000,
            content: [{ type: "input_text", text: "first user" }],
          },
          {
            type: "message",
            role: "assistant",
            timestamp_ms: 2000,
            content: [{ type: "output_text", text: "first answer" }],
          },
          {
            type: "message",
            role: "user",
            timestamp_ms: 3000,
            content: [{ type: "input_text", text: "[peer message from Scout]\nmiddle peer" }],
          },
          {
            type: "message",
            role: "assistant",
            timestamp_ms: 4000,
            content: [{ type: "output_text", text: "middle answer" }],
          },
          {
            type: "message",
            role: "user",
            timestamp_ms: 5000,
            content: [{ type: "input_text", text: "last user" }],
          },
          {
            type: "message",
            role: "assistant",
            timestamp_ms: 6000,
            content: [{ type: "output_text", text: "last answer" }],
          },
        ],
      },
    }),
    0,
  );
  expect(state.rows.map((row) => row.kind)).toEqual([
    "user",
    "assistant",
    "peer",
    "assistant",
    "user",
    "assistant",
  ]);
  const peer = state.rows[2];
  if (peer.kind === "peer") {
    expect(peer.from).toBe("Scout");
    expect(peer.text).toBe("middle peer");
  }
  // A peers_changed inbox projection does not append a second peer row.
  const updated = reduceEnvelope(
    state,
    envelope(1, {
      type: "peers_changed",
      members: [],
      messages: [
        {
          id: "m-middle",
          from: "p1",
          from_name: "Scout",
          to: "me",
          text: "middle peer",
          timestamp_ms: 3000,
        },
      ],
    }),
  );
  expect(updated.rows.length).toBe(state.rows.length);
  expect(updated.rows.map((row) => row.kind)).toEqual(state.rows.map((row) => row.kind));
});

test("history rows keep stable ids and snapshot refreshes adopt live ids", () => {
  let state = stateFromSnapshot(snapshot(), 0);
  const baseUser = state.rows.find((row) => row.kind === "user")!;
  const baseTool = state.rows.find((row) => row.kind === "tool")!;
  expect(baseTool.id).toBe("tool-call-1");
  // A fresh projection of the same transcript yields identical ids.
  const fresh = stateFromSnapshot(snapshot(), 0);
  expect(fresh.rows.map((row) => row.id)).toEqual(state.rows.map((row) => row.id));

  const optimistic = addOptimisticUser(state, "next question");
  const localId = optimistic.id;
  state = optimistic.state;
  state = reduceEnvelope(
    state,
    envelope(1, { type: "agent", event: { UserMessage: { text: "next question", images: [] } } }),
  );
  state = reduceEnvelope(
    state,
    envelope(2, { type: "agent", event: { TurnStarted: { started_at_ms: 10 } } }),
  );
  state = reduceEnvelope(
    state,
    envelope(3, {
      type: "agent",
      event: {
        ToolStarted: {
          call_id: "live-1",
          tool: "bash",
          action: "eval",
          description: "live tool",
          code: "ls",
          editing: [],
        },
      },
    }),
  );
  expect(state.rows.find((row) => row.kind === "tool" && row.callId === "live-1")!.id).toBe(
    "tool-live-1",
  );

  const extended = snapshot();
  extended.running = true;
  extended.history = {
    transcript_items: [
      ...(snapshot().history?.transcript_items ?? []),
      {
        type: "message",
        role: "user",
        content: [{ type: "input_text", text: "next question" }],
      },
      {
        type: "function_call",
        call_id: "live-1",
        name: "bash",
        arguments: JSON.stringify({
          action: "eval",
          description: "live tool",
          code: "ls",
        }),
      },
    ],
    edits: {},
  };
  const refreshed = stateFromSnapshot(extended, 4, state);
  expect(
    refreshed.rows.find((row) => row.kind === "user" && row.text === "next question")!.id,
  ).toBe(localId);
  expect(refreshed.rows.find((row) => row.kind === "tool" && row.callId === "live-1")!.id).toBe(
    "tool-live-1",
  );
  expect(refreshed.rows.find((row) => row.kind === "tool" && row.callId === "call-1")!.id).toBe(
    baseTool.id,
  );
  expect(refreshed.rows.find((row) => row.kind === "user")!.id).toBe(baseUser.id);
  // The local counter never resets on snapshot refresh.
  const next = addOptimisticUser(refreshed, "third");
  expect(next.id).not.toBe(localId);
});

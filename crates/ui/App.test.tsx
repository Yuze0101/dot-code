import { expect, open, test } from "nsh/test";
import type { EventRow, SessionRow, Snapshot } from "./src/workspace";

function event(kind: EventRow["kind"], values: Partial<EventRow>): EventRow {
  return {
    kind,
    text: "",
    streaming: false,
    callId: "",
    command: "",
    status: "",
    running: false,
    exitCode: null,
    durationMs: 0,
    outputPath: "",
    outputPreview: "",
    files: [],
    error: false,
    ...values,
  };
}

function session(id: string, title: string, running = false): SessionRow {
  return {
    id,
    title,
    model: "test-model",
    status: running ? "running" : "idle",
    updatedAt: "2026-12-19T10:00:00Z",
    running,
  };
}

function snapshot(values: Partial<Snapshot>): Snapshot {
  return {
    revision: 1,
    loading: false,
    error: null,
    busy: false,
    running: false,
    sessions: [],
    activeId: null,
    title: "NO SESSION",
    model: "test-model",
    contextTokens: 0,
    costUsd: null,
    events: [],
    ...values,
  };
}

function openHarness(fixture: {
  snapshot: Snapshot;
  eventsBySession?: Record<string, EventRow[]>;
}) {
  return open("./tests/Harness.tsx", {
    width: 1280,
    height: 800,
    host: {
      params: {
        fixture: JSON.stringify(fixture),
      },
    },
  });
}

const sessions = [
  session("20261219-100000-aaaa1111", "Fix login"),
  session("20261219-090000-bbbb2222", "Session B"),
];
const toolEvents = [
  event("user", { text: "Run the checks" }),
  event("assistant", { text: "I will run the test suite." }),
  event("tool", {
    callId: "call-1",
    command: "cargo test",
    status: "ok",
    exitCode: 0,
    durationMs: 1240,
    outputPath: "/tmp/dot-code/session/outputs/bash-001.txt",
    outputPreview: Array.from({ length: 25 }, (_, index) => `line ${index + 1}`).join("\n"),
    files: [{ path: "src/app.ts", status: "modified", added: 12, removed: 4, binary: false }],
  }),
];

test("shell shows real session, transcript, and composer structure", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      activeId: sessions[0].id,
      title: "Fix login",
      model: "gpt-test",
      contextTokens: 3400,
      costUsd: 0.0123,
      events: toolEvents,
    }),
  });

  await app.waitFor("id:status-bar");
  expect(app.shows("id:status-bar")).toBe(true);
  expect(app.shows("id:session-rail")).toBe(true);
  expect(app.shows("id:transcript")).toBe(true);
  expect(app.shows("id:composer")).toBe(true);
  expect(app.texts()).toContain("DOT CODE");
  expect(app.texts()).toContain("Fix login");
  expect(app.texts()).toContain("gpt-test");
  expect(app.texts()).toContain("CTX 3.4K");
  expect(app.texts()).toContain("$0.0123");
  expect(app.texts()).toContain("YOU");
  expect(app.texts()).toContain("ASSISTANT");
  expect(app.texts()).toContain("BASH");
  expect(app.texts()).toContain("src/app.ts");
  expect(app.texts()).toContain("+12 -4");
  expect(app.texts()).toContain("/tmp/dot-code/session/outputs/bash-001.txt");
  expect(app.texts()).toContain("SEND");
});

test("selecting a session and sending a message updates the shared workspace", async () => {
  const secondEvents = [event("assistant", { text: "Session B selected" })];
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      activeId: sessions[0].id,
      title: "Fix login",
      events: toolEvents,
    }),
    eventsBySession: {
      [sessions[0].id]: toolEvents,
      [sessions[1].id]: secondEvents,
    },
  });

  await app.press("Session B");
  await app.waitFor("Session B selected");
  expect(app.texts()).toContain("Session B selected");

  await app.type("Describe the next coding task...", "ship the slice");
  await app.press("SEND");
  await app.waitFor("ECHO ship the slice");
  expect(app.texts()).toContain("ship the slice");
  expect(app.texts()).toContain("ECHO ship the slice");
  expect(app.value("Describe the next coding task...")).toBe("");
});

test("tool output expands in a bounded block with file changes and full path", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      activeId: sessions[0].id,
      title: "Fix login",
      events: toolEvents,
    }),
  });

  const collapsed = app.texts().join("\n");
  expect(collapsed).toContain("line 1");
  expect(collapsed).not.toContain("line 20");
  expect(collapsed).toContain("... PREVIEW TRUNCATED");
  expect(collapsed).toContain("/tmp/dot-code/session/outputs/bash-001.txt");

  await app.press("EXPAND");
  await app.waitFor("COLLAPSE");
  const expanded = app.texts().join("\n");
  expect(expanded).toContain("line 20");
  expect(expanded).toContain("COLLAPSE");
  expect(expanded).toContain("/tmp/dot-code/session/outputs/bash-001.txt");
});

test("loading, empty, and host error states are explicit", async () => {
  const empty = await openHarness({ snapshot: snapshot({}) });
  await empty.waitFor("Start a session");
  expect(empty.texts()).toContain("Start a session");
  expect(empty.texts()).toContain("Create a session, then describe the task for Dot Code.");

  const loading = await openHarness({
    snapshot: snapshot({
      loading: true,
      running: true,
      busy: true,
      sessions: [session("20261219-110000-cccc3333", "Starting", true)],
      activeId: "20261219-110000-cccc3333",
      title: "Starting",
    }),
  });
  await loading.waitFor("WAITING FOR HOST EVENTS");
  expect(loading.texts()).toContain("WAITING FOR HOST EVENTS");

  const failed = await openHarness({
    snapshot: snapshot({
      error: "no connection configured; run dot-code login",
    }),
  });
  await failed.waitFor("HOST ERROR");
  expect(failed.texts()).toContain("HOST ERROR");
  expect(failed.texts()).toContain("no connection configured; run dot-code login");
  expect(failed.texts()).toContain("RETRY");
});

test("tui: shared shell stays navigable and sendable", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      activeId: sessions[0].id,
      title: "Fix login",
      events: [event("assistant", { text: "Terminal session ready" })],
    }),
  });
  if (!app.shows("id:terminal-shell")) {
    return;
  }

  expect(app.texts()).toContain("DOT CODE");
  expect(app.texts()).toContain("SESSIONS");
  expect(app.texts()).toContain("TRANSCRIPT");
  expect(app.texts()).toContain("Terminal session ready");

  await app.press("New session");
  await app.waitFor("New chat");
  expect(app.texts()).toContain("New chat");
});

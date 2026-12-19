import { expect, open, test } from "nsh/test";
import type { EventRow, SessionRow, Snapshot } from "./src/workspace";

type App = Awaited<ReturnType<typeof open>>;

interface StreamChunk {
  afterPolls: number;
  text: string;
}

interface Fixture {
  snapshot: Snapshot;
  eventsBySession?: Record<string, EventRow[]>;
  outputs?: Record<string, string>;
  outputChunkSize?: number;
  holdRun?: boolean;
  stream?: StreamChunk[];
}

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

function session(
  id: string,
  title: string,
  running = false,
  model = "test-model",
  status?: string,
): SessionRow {
  return {
    id,
    title,
    model,
    status: status ?? (running ? "running" : "idle"),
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
    cancelling: false,
    sessions: [],
    totalSessions: 0,
    query: "",
    activeId: null,
    title: "NO SESSION",
    model: "test-model",
    status: "idle",
    contextTokens: 0,
    costUsd: null,
    events: [],
    ...values,
  };
}

function openHarness(fixture: Fixture) {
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

interface TuiPicture {
  rows: { symbol: string }[][];
}

async function tuiRows(app: App): Promise<string[]> {
  const bytes = await app.screenshot();
  const picture = JSON.parse(new TextDecoder().decode(new Uint8Array(bytes))) as TuiPicture;
  return picture.rows.map((row) => row.map((cell) => cell.symbol).join(""));
}

function containsText(app: App, needle: string): boolean {
  return app.texts().some((text) => text.includes(needle));
}

const sessions = [
  session("20261219-100000-aaaa1111", "Fix login"),
  session("20261219-090000-bbbb2222", "Session B"),
];

const outputPath = "/tmp/dot-code/session/outputs/bash-001.txt";

const longPreview = [
  "    indented preview",
  "flat preview",
  "  second indented",
  ...Array.from({ length: 22 }, (_, index) => `line ${index + 4}`),
].join("\n");

const fullOutput = [
  "    indented preview",
  "flat preview",
  "  second indented",
  ...Array.from({ length: 80 }, (_, index) => `FULL OUTPUT LINE ${index + 4}`),
  "FULL OUTPUT END",
].join("\n");

const toolEvents = [
  event("user", { text: "Run the checks" }),
  event("assistant", { text: "I will run the test suite." }),
  event("tool", {
    callId: "call-1",
    command: "cargo test",
    status: "ok",
    exitCode: 0,
    durationMs: 1240,
    outputPath,
    outputPreview: longPreview,
    files: [{ path: "src/app.ts", status: "modified", added: 12, removed: 4, binary: false }],
  }),
];

test("shell shows real session, transcript, and composer structure", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: "Fix login",
      model: "gpt-test",
      contextTokens: 3400,
      costUsd: 0.0123,
      events: toolEvents,
    }),
    outputs: { [outputPath]: fullOutput },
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
  expect(app.texts()).toContain(outputPath);
  expect(app.texts()).toContain("SEND");
});

test("selecting a session and sending a message updates the shared workspace", async () => {
  const secondEvents = [event("assistant", { text: "Session B selected" })];
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: "Fix login",
      events: toolEvents,
    }),
    eventsBySession: {
      [sessions[0].id]: toolEvents,
      [sessions[1].id]: secondEvents,
    },
    outputs: { [outputPath]: fullOutput },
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

test("tool output expands lazily in chunks and opens the full output file", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: "Fix login",
      events: toolEvents,
    }),
    outputs: { [outputPath]: fullOutput },
    outputChunkSize: 180,
  });

  const collapsed = app.texts().join("\n");
  expect(collapsed).toContain("line 4");
  expect(collapsed).not.toContain("line 20");
  expect(collapsed).not.toContain("FULL OUTPUT END");
  expect(collapsed).toContain("... PREVIEW TRUNCATED");
  expect(collapsed).toContain(outputPath);

  await app.press("label:Expand output");
  await app.waitFor("label:Load more output");
  const firstChunk = app.texts().join("\n");
  expect(firstChunk).toContain("FULL OUTPUT LINE 4");
  expect(firstChunk).not.toContain("FULL OUTPUT END");

  for (let index = 0; index < 20 && app.shows("label:Load more output"); index += 1) {
    await app.press("label:Load more output");
  }
  await app.waitUntil(() => containsText(app, "FULL OUTPUT END"));
  expect(app.shows("label:Load more output")).toBe(false);
  expect(app.texts()).toContain("COLLAPSE");

  await app.press("label:Open output file");
  await app.waitFor("OPENED OUTPUT FILE");
  expect(app.texts()).toContain(outputPath);
});

test("output previews preserve leading indentation", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: "Fix login",
      events: toolEvents,
    }),
    outputs: { [outputPath]: fullOutput },
  });

  if (app.shows("id:terminal-shell")) {
    const rows = await tuiRows(app);
    const indented = rows.find((row) => row.includes("indented preview"));
    const flat = rows.find((row) => row.includes("flat preview"));
    expect(indented).toBeDefined();
    expect(flat).toBeDefined();
    expect(indented!.indexOf("indented preview")).toBeGreaterThanOrEqual(
      flat!.indexOf("flat preview") + 4,
    );
    return;
  }

  const lines = app.texts().join("\n").split("\n");
  const indented = lines.find((line) => line.includes("indented preview"));
  expect(indented).toBeDefined();
  expect(indented!.startsWith("    indented preview")).toBe(true);
});

test("long session titles ellipsize inside the rail with right padding", async () => {
  const longTitle =
    "This is an extremely long session title that must ellipsize inside the rail with padding";
  const longSessions = [session("long-session", longTitle)];
  const app = await openHarness({
    snapshot: snapshot({
      sessions: longSessions,
      totalSessions: 1,
      activeId: "long-session",
      title: longTitle,
    }),
  });
  await app.waitFor("id:session-rail");
  const rail = app.layout("id:session-rail");
  const title = app.layout("id:session-title-long-session");
  expect(rail).not.toBeNull();
  expect(title).not.toBeNull();
  expect(title!.width).toBeGreaterThan(0);
  expect(title!.x + title!.width).toBeLessThanOrEqual(rail!.x + rail!.width - 12);
  expect(title!.clipped).toBe(false);

  if (app.shows("id:terminal-shell")) {
    const rows = await tuiRows(app);
    expect(rows.some((row) => row.includes("This is") && row.includes("…"))).toBe(true);
  }
});

test("status bar model, context, and cost columns keep fixed geometry", async () => {
  const modelSessions = [
    session("short-model", "First", false, "short"),
    session(
      "long-model",
      "Second",
      false,
      "a-very-long-model-name-that-would-otherwise-change-column-width",
    ),
  ];
  const app = await openHarness({
    snapshot: snapshot({
      sessions: modelSessions,
      totalSessions: 2,
      activeId: "short-model",
      title: "First",
      model: "short",
      contextTokens: 12,
      costUsd: 0.1,
    }),
  });
  await app.waitFor("id:status-bar");
  const before = {
    model: app.layout("id:status-model"),
    context: app.layout("id:status-context"),
    cost: app.layout("id:status-cost"),
  };
  await app.press("id:session-row-long-model");
  await app.waitUntil(() => containsText(app, "a-very-long-model-name"));
  const after = {
    model: app.layout("id:status-model"),
    context: app.layout("id:status-context"),
    cost: app.layout("id:status-cost"),
  };
  for (const key of ["model", "context", "cost"] as const) {
    expect(before[key]).not.toBeNull();
    expect(after[key]).not.toBeNull();
    expect(after[key]!.x).toBe(before[key]!.x);
    expect(after[key]!.width).toBe(before[key]!.width);
  }
});

test("enter sends and shift+enter inserts a newline", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: 2,
      activeId: sessions[0].id,
      title: "Fix login",
    }),
  });

  await app.type("id:composer-input", "first line");
  await app.keyboard.press("shift+enter");
  await app.type("id:composer-input", "second line");
  expect(app.value("id:composer-input")).toBe("first line\nsecond line");
  expect(app.texts()).not.toContain("ECHO first line");

  await app.keyboard.press("enter");
  await app.waitUntil(() => app.value("id:composer-input") === "");
  expect(app.texts().join("\n")).toContain("ECHO first line\nsecond line");
});

test("running turns show cancel and finish as cancelled instead of error", async () => {
  const running = session("running-session", "Working", true);
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [running],
      totalSessions: 1,
      activeId: running.id,
      title: running.title,
      running: true,
      busy: true,
      status: "running",
      events: [
        event("user", { text: "Start a long task" }),
        event("assistant", { text: "Working on it", streaming: true }),
      ],
    }),
  });

  await app.waitFor("label:Cancel run");
  expect(app.texts()).toContain("CANCEL");
  await app.press("label:Cancel run");
  await app.waitUntil(() => app.texts().includes("CANCELLED"));
  expect(app.shows("label:Cancel run")).toBe(false);
  expect(app.texts()).not.toContain("HOST ERROR");
  expect(app.texts()).not.toContain("ERR");
});

test("escape cancels an active run", async () => {
  const running = session("running-session", "Working", true);
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [running],
      totalSessions: 1,
      activeId: running.id,
      title: running.title,
      running: true,
      busy: true,
      status: "running",
    }),
  });

  await app.waitFor("label:Cancel run");
  await app.type("id:composer-input", "still typing");
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.texts().includes("CANCELLED"));
  expect(app.shows("label:Cancel run")).toBe(false);
  expect(app.texts()).not.toContain("HOST ERROR");
});

test("cancelling a run shows progress and disables cancel", async () => {
  const running = session("running-session", "Working", true, "test-model", "running");
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [running],
      totalSessions: 1,
      activeId: running.id,
      title: running.title,
      running: true,
      busy: true,
      cancelling: true,
      status: "cancelling",
    }),
  });

  await app.waitFor("CANCELLING");
  expect(app.texts()).not.toContain("CANCEL");
  expect(app.enabled("label:Cancel run")).toBe(false);
});

test("streaming follows the end, pauses when scrolled up, and resumes at the bottom", async () => {
  const history: EventRow[] = [];
  for (let index = 1; index <= 14; index += 1) {
    history.push(
      event("user", { text: `Question ${index}\n${"context ".repeat(10)}` }),
      event("assistant", { text: `Answer ${index}\n${"details ".repeat(12)}` }),
    );
  }
  history.push(event("assistant", { text: "STREAM START\n", streaming: true }));
  const streamSession = session("stream-session", "Streaming", true);
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [streamSession],
      totalSessions: 1,
      activeId: streamSession.id,
      title: streamSession.title,
      running: true,
      busy: true,
      status: "running",
      events: history,
    }),
    stream: [
      { afterPolls: 2, text: "STREAM FIRST\n" },
      { afterPolls: 8, text: "STREAM SECOND\n" },
      { afterPolls: 24, text: "STREAM THIRD\n" },
      { afterPolls: 48, text: "STREAM FOURTH\n" },
    ],
  });

  const lastEventVisible = () => {
    const list = app.layout("id:transcript-list");
    const row = app.layout("id:last-event");
    if (!list || !row || row.clipped) {
      return false;
    }
    return row.y + row.height > list.y && row.y < list.y + list.height;
  };

  await app.waitUntil(() => containsText(app, "STREAM FIRST"));
  expect(app.texts()).toContain("FOLLOWING");
  expect(lastEventVisible()).toBe(true);

  await app.waitUntil(() => containsText(app, "STREAM SECOND"));
  expect(app.texts()).toContain("FOLLOWING");
  expect(lastEventVisible()).toBe(true);

  await app.scroll("label:Conversation", -400);
  await app.waitFor("PAUSED");
  await app.waitFor("label:Scroll to latest");
  expect(lastEventVisible()).toBe(false);

  await app.waitUntil(() => containsText(app, "COMPLETED"));
  expect(app.texts()).toContain("PAUSED");
  expect(app.shows("label:Scroll to latest")).toBe(true);
  expect(lastEventVisible()).toBe(false);

  await app.press("label:Scroll to latest");
  await app.waitFor("FOLLOWING");
  await app.waitFor("label:Scroll to latest", { state: "gone" });
  await app.waitUntil(() => containsText(app, "STREAM FOURTH"));
  expect(lastEventVisible()).toBe(true);

  await app.scroll("label:Conversation", -400);
  await app.waitFor("PAUSED");
  await app.scroll("label:Conversation", 800);
  await app.waitFor("FOLLOWING");
  expect(lastEventVisible()).toBe(true);
});

test("session search filters the rail and clears back to all sessions", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: 2,
      activeId: sessions[0].id,
      title: "Fix login",
    }),
  });

  await app.type("id:session-filter", "Session B");
  await app.waitUntil(
    () =>
      app.shows(`id:session-row-${sessions[1].id}`) &&
      !app.shows(`id:session-row-${sessions[0].id}`),
  );
  await app.clear("id:session-filter");
  await app.waitUntil(() => app.shows(`id:session-row-${sessions[0].id}`));
  await app.type("id:session-filter", "nothing-matches");
  await app.waitUntil(() => containsText(app, "NO MATCHES"));
  expect(app.shows(`id:session-row-${sessions[0].id}`)).toBe(false);
});

test("sessions can be renamed from the rail", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: 2,
      activeId: sessions[0].id,
      title: "Fix login",
    }),
  });

  await app.press("label:Rename session");
  await app.waitFor("text:Rename session");
  await app.clear("id:rename-input");
  await app.type("id:rename-input", "Renamed login session");
  await app.press("label:Save session title");
  await app.waitUntil(
    () => app.texts().some((text) => text.includes("Renamed login session")),
  );
  expect(app.shows("id:rename-input")).toBe(false);
});

test("session deletion asks once and removes the session after confirmation", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: 2,
      activeId: sessions[0].id,
      title: "Fix login",
    }),
  });

  await app.press("label:Delete session");
  await app.waitFor("text:Delete session?");
  expect(app.shows(`id:session-row-${sessions[0].id}`)).toBe(true);
  await app.press("label:Cancel delete");
  await app.waitFor("text:Delete session?", { state: "gone" });
  expect(app.shows(`id:session-row-${sessions[0].id}`)).toBe(true);

  await app.press("label:Delete session");
  await app.waitFor("text:Delete session?");
  await app.press("label:Confirm delete session");
  await app.waitFor(`id:session-row-${sessions[0].id}`, { state: "gone" });
  expect(app.shows(`id:session-row-${sessions[1].id}`)).toBe(true);
  expect(app.texts()).not.toContain("Delete session?");
});

test("loading, empty, and host error states are explicit", async () => {
  const empty = await openHarness({ snapshot: snapshot({}) });
  await empty.waitFor("Start a session");
  expect(empty.texts()).toContain("Start a session");
  expect(empty.texts()).toContain("Create a session, then describe the task for Dot Code.");

  const loadingSession = session("20261219-110000-cccc3333", "Starting", true);
  const loading = await openHarness({
    snapshot: snapshot({
      loading: true,
      running: true,
      busy: true,
      status: "running",
      sessions: [loadingSession],
      totalSessions: 1,
      activeId: loadingSession.id,
      title: loadingSession.title,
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
      totalSessions: 2,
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

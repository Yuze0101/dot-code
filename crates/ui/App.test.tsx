import { expect, open, test } from "nsh/test";
import type {
  CheckpointRow,
  EventRow,
  ModelInfo,
  PreparedImage,
  ProfileInfo,
  ProjectRow,
  SessionRow,
  Snapshot,
} from "./src/workspace";
import { EMPTY_SNAPSHOT, parseSnapshot } from "./src/workspace-state";

type App = Awaited<ReturnType<typeof open>>;

interface StreamChunk {
  afterPolls: number;
  text: string;
}

interface RewindFixture {
  preview?: Record<string, unknown>;
  previewError?: string;
  previewCode?: string;
  previewDetails?: { paths?: string[] };
  resultError?: string;
  resultCode?: string;
  resultDetails?: { paths?: string[] };
  requireOverwrite?: boolean;
}

interface Fixture {
  snapshot: Snapshot;
  eventsBySession?: Record<string, EventRow[]>;
  outputs?: Record<string, string>;
  outputChunkSize?: number;
  patches?: Record<string, string>;
  patchChunkSize?: number;
  contexts?: Record<string, string>;
  contextChunkSize?: number;
  contextFailures?: number;
  holdRun?: boolean;
  stream?: StreamChunk[];
  directories?: Record<
    string,
    { exists?: boolean; trusted?: boolean; root?: string; branch?: string }
  >;
  modelCatalog?: Record<string, ModelInfo[] | { error: string }>;
  actionErrors?: Partial<
    Record<
      "trustProject" | "selectProject" | "forgetProject" | "renameSession" | "deleteSession",
      string
    >
  >;
  newSessionEvents?: EventRow[];
  oauthStartError?: string;
  testUnmount?: boolean;
  pickedFolder?: string;
  pickedImages?: string[];
  images?: Record<string, Partial<PreparedImage> & { error?: string }>;
  reverts?: Record<string, unknown>;
  rewinds?: Record<string, RewindFixture>;
  reviewOnLoad?: Snapshot["review"];
}

function event(kind: EventRow["kind"], values: Partial<EventRow>): EventRow {
  return {
    kind,
    text: "",
    images: [],
    streaming: false,
    callId: "",
    command: "",
    description: "",
    status: "",
    running: false,
    exitCode: null,
    durationMs: 0,
    outputPath: "",
    outputPreview: "",
    step: 0,
    patchPath: "",
    files: [],
    error: false,
    ...values,
  };
}

function checkpoint(
  id: string,
  turn: number,
  values: Partial<CheckpointRow> = {},
): CheckpointRow {
  return {
    id,
    turn,
    title: `Turn ${turn}`,
    createdAt: "2026-12-20T09:00:00Z",
    turnStatus: "completed",
    steps: [],
    files: [],
    fileCount: 0,
    contextAvailable: true,
    reverted: false,
    current: false,
    ...values,
  };
}

function session(
  id: string,
  title: string,
  running = false,
  model = "test-model",
  status?: string,
  values: Partial<SessionRow> = {},
): SessionRow {
  return {
    id,
    title,
    model,
    status: status ?? (running ? "running" : "idle"),
    updatedAt: "2026-12-19T10:00:00Z",
    running,
    cwd: "/work/current",
    branch: "",
    archived: false,
    ...values,
  };
}

function profile(
  name: string,
  label: string,
  values: Partial<ProfileInfo> = {},
): ProfileInfo {
  const env = `${name.toUpperCase().replace(/[^A-Z0-9]/g, "_")}_API_KEY`;
  return {
    name,
    label,
    builtIn: true,
    saved: false,
    default: false,
    provider: "openai-responses",
    apiBase: "https://api.example.test/v1",
    model: `${name}-model`,
    defaultModel: `${name}-model`,
    apiKeyEnv: env,
    credential: `missing ${env}`,
    credentialKind: "missing",
    credentialReady: false,
    oauth: false,
    oauthAccount: null,
    oauthExpiresAt: null,
    guidance: `Missing ${env}. Export ${env} in your shell or save an API key for ${name}.`,
    ...values,
  };
}

function snapshot(values: Partial<Snapshot>): Snapshot {
  const cwd = values.cwd ?? values.currentProject?.cwd ?? values.sessions?.[0]?.cwd ?? "";
  const currentProject: ProjectRow = values.currentProject ?? {
    cwd,
    name: cwd.split("/").filter(Boolean).pop() ?? cwd,
    root: values.projectRoot ?? cwd,
    branch: values.sessions?.[0]?.branch ?? "",
    trusted: values.trusted ?? false,
    exists: cwd.length > 0,
    sessions: [],
  };
  return {
    ...EMPTY_SNAPSHOT,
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
    activeArchived: false,
    connection: "",
    cwd: "",
    projectRoot: "",
    trusted: false,
    recentDirs: [],
    currentProject,
    projects: [],
    allSessions: false,
    archivedView: false,
    profiles: [],
    models: {
      connection: "",
      loading: false,
      models: [],
      error: null,
    },
    oauth: {
      pending: false,
      url: null,
      message: null,
      error: null,
    },
    retryText: null,
    title: "NO SESSION",
    model: "test-model",
    status: "idle",
    contextTokens: 0,
    contextWindow: null,
    costUsd: null,
    approvalPolicy: "allow_all",
    reasoningEffort: null,
    approvals: [],
    questions: [],
    tasks: null,
    plans: [],
    contextDetails: null,
    checkpoints: [],
    reconnect: null,
    events: [],
    ...values,
    projectCatalog: values.projectCatalog ?? values.projects ?? [],
  };
}

function openHarness(
  fixture: Fixture,
  size: { width: number; height: number } = { width: 1280, height: 800 },
) {
  return open("./tests/Harness.tsx", {
    width: size.width,
    height: size.height,
    platform: "macos",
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

async function tuiTextUnderlined(app: App, text: string): Promise<boolean> {
  const bytes = await app.screenshot();
  const picture = JSON.parse(new TextDecoder().decode(new Uint8Array(bytes))) as {
    rows: { symbol: string; modifiers: string[] }[][];
  };
  for (const row of picture.rows) {
    const start = row.map((cell) => cell.symbol).join("").indexOf(text);
    if (start >= 0) {
      return row
        .slice(start, start + text.length)
        .every((cell) => cell.modifiers.includes("underlined"));
    }
  }
  return false;
}

function containsText(app: App, needle: string): boolean {
  return app.texts().some((text) => text.includes(needle));
}

interface AccessibilityNode {
  role?: string | null;
  label?: string | null;
  name?: string;
  checked?: string | null;
  children: AccessibilityNode[];
}

function findAccessibilityNode(
  node: AccessibilityNode | null,
  prefix: string,
): AccessibilityNode | null {
  if (!node) {
    return null;
  }
  let best: AccessibilityNode | null = null;
  const visit = (current: AccessibilityNode) => {
    if (
      current.label?.startsWith(prefix) ||
      current.name?.startsWith(prefix)
    ) {
      const rank =
        current.role === "menuitem"
          ? 0
          : current.role === "menu"
            ? 2
            : 1;
      const bestRank = best
        ? best.role === "menuitem"
          ? 0
          : best.role === "menu"
            ? 2
            : 1
        : Number.POSITIVE_INFINITY;
      if (
        rank < bestRank ||
        (rank === bestRank &&
          (current.name?.length ?? Number.POSITIVE_INFINITY) <
            (best?.name?.length ?? Number.POSITIVE_INFINITY))
      ) {
        best = current;
      }
    }
    for (const child of current.children) {
      visit(child);
    }
  };
  visit(node);
  return best;
}

function accessibilitySelector(node: AccessibilityNode): string {
  if (node.role && node.name) {
    return `role:${node.role}[${node.name}]`;
  }
  if (node.label) {
    return `label:${node.label}`;
  }
  return node.name ?? "";
}

const sessions = [
  session("20261219-100000-aaaa1111", "Fix login"),
  session("20261219-090000-bbbb2222", "Session B"),
];

const outputPath = "/tmp/dot-code/session/outputs/bash-001.txt";

const longPreview = [
  ...Array.from({ length: 19 }, (_, index) => `head line ${index + 1}`),
  "    indented preview",
  "flat preview",
  "  second indented",
  "line 20",
  "line 21",
  "line 22",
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
    step: 1,
    patchPath: "/tmp/dot-code/session/changes/0001.patch",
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
  expect(app.shows("label:Message Dot Code")).toBe(true);
  expect(app.shows("id:composer-input")).toBe(true);
  expect(app.shows("id:shortcut-hints")).toBe(true);
  const composer = app.layout("id:composer");
  const hints = app.layout("id:shortcut-hints");
  expect(composer).not.toBeNull();
  expect(hints).not.toBeNull();
  expect(hints!.y).toBeGreaterThanOrEqual(composer!.y);
  expect(hints!.y + hints!.height).toBeLessThanOrEqual(composer!.y + composer!.height + 1);
  expect(app.texts()).toContain("DOT CODE");
  expect(app.texts()).toContain("Fix login");
  expect(app.texts()).toContain("gpt-test");
  expect(app.texts()).toContain("CTX 3.4K");
  expect(app.texts()).toContain("$0.0123");
  expect(app.texts()).toContain("YOU");
  expect(app.texts()).toContain("ASSISTANT");
  expect(app.texts()).toContain("bash");
  expect(app.texts()).toContain("src/app.ts");
  expect(app.texts()).toContain("+12 -4");
  expect(app.texts()).toContain(outputPath);
  expect(app.texts()).toContain("SEND");
});

test("status bar shows the context window when the catalog knows it", async () => {
  const windowed = session("windowed-session", "Windowed");
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [windowed],
      activeId: windowed.id,
      title: windowed.title,
      contextTokens: 3400,
      contextWindow: 128000,
    }),
  });
  await app.waitFor("id:status-bar");
  expect(app.texts()).toContain("CTX 3.4K / 128.0K");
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

  await app.type("id:composer-input", "ship the slice");
  await app.press("SEND");
  await app.waitFor("ECHO ship the slice");
  expect(app.texts()).toContain("ship the slice");
  expect(app.texts()).toContain("ECHO ship the slice");
  expect(app.value("id:composer-input")).toBe("");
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
  expect(collapsed).toContain("line 20");
  expect(collapsed).not.toContain("head line");
  expect(collapsed).not.toContain("FULL OUTPUT END");
  expect(collapsed).toContain("… 19 earlier lines");
  expect(collapsed).toContain(outputPath);

  await app.press("label:Show full output");
  await app.waitFor("label:Load more output");
  await app.waitUntil(() => containsText(app, "180 B /"));
  const firstChunk = app.texts().join("\n");
  expect(firstChunk).toContain("FULL OUTPUT LINE 4");
  expect(firstChunk).not.toContain("FULL OUTPUT END");

  for (let index = 0; index < 20 && app.shows("label:Load more output"); index += 1) {
    await app.press("label:Load more output");
  }
  await app.waitUntil(() => containsText(app, "FULL OUTPUT END"));
  expect(app.shows("label:Load more output")).toBe(false);
  expect(app.texts()).toContain("Collapse output");

  await app.press("label:Open file");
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

  await app.waitFor("label:CANCEL");
  expect(app.texts()).toContain("CANCEL");
  const composer = app.layout("id:composer");
  const cancel = app.layout("label:CANCEL");
  expect(composer).not.toBeNull();
  expect(cancel).not.toBeNull();
  expect(cancel!.y).toBeGreaterThanOrEqual(composer!.y);
  expect(cancel!.y + cancel!.height).toBeLessThanOrEqual(composer!.y + composer!.height + 1);
  if (app.shows("id:terminal-shell")) {
    const rows = await tuiRows(app);
    expect(rows.some((row) => row.includes("■") && row.includes("RUNNING"))).toBe(true);
  }
  await app.press("label:CANCEL");
  await app.waitUntil(() => app.texts().includes("CANCELLED"));
  expect(app.shows("label:CANCEL")).toBe(false);
  expect(app.texts()).not.toContain("HOST ERROR");
  expect(app.texts()).not.toContain("ERR");
  await app.type("id:composer-input", "after cancel");
  expect(app.value("id:composer-input")).toBe("after cancel");
  expect(app.enabled("role:button[SEND]")).toBe(true);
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

  await app.waitFor("label:CANCEL");
  await app.type("id:composer-input", "still typing");
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.texts().includes("CANCELLED"));
  expect(app.value("id:composer-input")).toBe("still typing");
  expect(app.shows("label:CANCEL")).toBe(false);
  expect(app.texts()).not.toContain("HOST ERROR");
});

test("cancelling a run keeps the composer editable and disables cancel", async () => {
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
  expect(app.accessibility("role:button[CANCELLING]")?.disabled).toBe(true);
  expect(containsText(app, "Cancelling. Stop is unavailable.")).toBe(true);
  expect(app.enabled("id:composer-input")).toBe(true);
  await app.type("id:composer-input", "draft while cancelling");
  expect(app.value("id:composer-input")).toBe("draft while cancelling");
  await app.keyboard.press("enter");
  expect(app.value("id:composer-input")).toBe("draft while cancelling");
  expect(app.texts().join("\n")).not.toContain("ECHO draft while cancelling");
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
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.value("id:session-filter") === "");
  await app.waitFor(`id:session-row-${sessions[0].id}`);
  await app.keyboard.press("q");
  await app.waitUntil(() => app.value("id:composer-input") === "q");
});

test("projects group sessions, scope search, and toggle to all sessions", async () => {
  const alpha = session("session-alpha", "Alpha work", false, "test-model", "idle", {
    cwd: "/work/alpha",
    branch: "feature/alpha",
  });
  const beta = session("session-beta", "Beta work", false, "test-model", "idle", {
    cwd: "/work/beta",
    branch: "release/beta",
  });
  const alphaProject: ProjectRow = {
    cwd: "/work/alpha",
    name: "alpha",
    root: "/work/alpha",
    branch: "feature/alpha",
    trusted: true,
    exists: true,
    sessions: [alpha],
  };
  const betaProject: ProjectRow = {
    cwd: "/work/beta",
    name: "beta",
    root: "/work/beta",
    branch: "release/beta",
    trusted: true,
    exists: true,
    sessions: [beta],
  };
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [alpha, beta],
      totalSessions: 2,
      activeId: alpha.id,
      title: alpha.title,
      cwd: alpha.cwd,
      projectRoot: alpha.cwd,
      trusted: true,
      recentDirs: [alpha.cwd, beta.cwd],
      currentProject: alphaProject,
      projects: [alphaProject, betaProject],
    }),
  });

  await app.waitFor("id:project-name-0");
  expect(app.texts()).toContain("alpha");
  expect(containsText(app, "BRANCH feature/alpha")).toBe(true);
  expect(app.shows(`id:session-row-${alpha.id}`)).toBe(true);
  expect(app.shows(`id:session-row-${beta.id}`)).toBe(false);
  expect(containsText(app, "BRANCH release/beta")).toBe(false);

  await app.press("label:Show all sessions");
  await app.waitUntil(() => app.shows(`id:session-row-${beta.id}`));
  expect(containsText(app, "BRANCH release/beta")).toBe(true);
  expect(app.shows(`id:session-branch-${beta.id}`)).toBe(true);
  expect(app.shows(`id:session-row-${alpha.id}`)).toBe(true);

  await app.type("id:session-filter", "release/beta");
  await app.waitUntil(() => !app.shows(`id:session-row-${alpha.id}`));
  expect(app.shows(`id:session-row-${beta.id}`)).toBe(true);
  await app.clear("id:session-filter");

  await app.press("Beta work");
  await app.waitUntil(() => containsText(app, "SESSION "));
  expect(containsText(app, "beta · /work/beta")).toBe(true);
  await app.press("label:Show all sessions");
  await app.waitUntil(() => !app.shows(`id:session-row-${alpha.id}`));
  expect(app.shows(`id:session-row-${beta.id}`)).toBe(true);

  await app.type("id:session-filter", "Alpha");
  await app.waitUntil(() => containsText(app, "NO MATCHES"));
  expect(app.shows(`id:session-row-${beta.id}`)).toBe(false);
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

test("archived sessions hide by default, appear in the archive view, and restore", async () => {
  const archivedSession = session("archived-session", "Archivable chat");
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [archivedSession],
      totalSessions: 1,
      activeId: archivedSession.id,
      title: archivedSession.title,
      cwd: archivedSession.cwd,
      trusted: true,
    }),
  });

  await app.waitFor(`id:session-row-${archivedSession.id}`);
  await app.press("label:Archive session");
  await app.waitFor(`id:session-row-${archivedSession.id}`, { state: "gone" });
  expect(app.texts()).toContain("NO ACTIVE SESSION");
  expect(app.texts()).toContain("NO SESSIONS");

  await app.press("label:Show archived sessions");
  await app.waitFor(`id:session-row-${archivedSession.id}`);
  expect(app.texts()).toContain("ARCHIVED");
  await app.press("Archivable chat");
  await app.waitFor("label:Restore session");
  expect(app.texts().filter((text) => text === "ARCHIVED").length).toBeGreaterThanOrEqual(2);

  await app.press("label:Restore session");
  await app.waitUntil(() => app.shows("label:Archive session"));
  expect(app.shows(`id:session-row-${archivedSession.id}`)).toBe(true);
  expect(app.shows("label:Restore session")).toBe(false);
});

test("loading, empty, and host error states are explicit", async () => {
  const empty = await openHarness({ snapshot: snapshot({}) });
  await empty.waitFor("id:home-start");
  expect(empty.texts()).toContain("没有打开的项目");
  expect(empty.texts()).toContain("选择一个文件夹开始新对话。");
  expect(empty.shows("label:打开文件夹")).toBe(true);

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
  expect(loading.accessibility("role:progressbar[Loading]")?.label).toBe("Loading");
  expect(loading.texts()).not.toContain("Loading");
  expect(loading.shows("id:home-start")).toBe(true);
  expect(containsText(loading, "尚未授予信任")).toBe(true);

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

test("model panel lists profiles, credentials, OAuth, and switches models", async () => {
  const profiles = [
    profile("local", "Local", {
      builtIn: false,
      saved: true,
      default: true,
      provider: "openai-responses",
      apiBase: "http://127.0.0.1:9000/v1",
      model: "local-a",
      defaultModel: null,
      credential: "saved DOT_CODE_LOCAL_API_KEY",
      credentialKind: "saved",
      credentialReady: true,
      guidance: null,
    }),
    profile("openai", "OpenAI", {
      model: "gpt-6.1-sol",
      defaultModel: "gpt-6.1-sol",
      guidance:
        "Missing OPENAI_API_KEY. Export OPENAI_API_KEY in your shell or save an API key for openai.",
    }),
    profile("chatgpt", "ChatGPT", {
      builtIn: false,
      saved: true,
      oauth: true,
      oauthAccount: "dev@example.com",
      oauthExpiresAt: 1_800_000_000,
      credential: "oauth (dev@example.com)",
      credentialKind: "oauth",
      credentialReady: true,
      apiKeyEnv: null,
      apiBase: "https://api.openai.com/v1",
      model: "gpt-chat",
      guidance: null,
    }),
  ];
  const modelCatalog: Record<string, ModelInfo[] | { error: string }> = {
    local: [
      { id: "local-a", display_name: "Local A" },
      { id: "local-b", display_name: "Local B" },
    ],
    openai: {
      error: "no credential for OPENAI_API_KEY; run dot-code login or export OPENAI_API_KEY",
    },
  };
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: "Fix login",
      model: "local-a",
      connection: "local",
      cwd: "/work/current",
      projectRoot: "/work/current",
      trusted: true,
      profiles,
    }),
    modelCatalog,
  });

  await app.press("id:status-model");
  await app.waitFor("Model and connections");
  expect(app.texts()).toContain("CHATGPT OAUTH");
  expect(containsText(app, "Signed in as dev@example.com")).toBe(true);
  expect(app.texts()).toContain("MISSING");
  expect(containsText(app, "saved DOT_CODE_LOCAL_API_KEY")).toBe(true);
  await app.waitUntil(() => containsText(app, "local-b"));
  expect(containsText(app, "Local B")).toBe(true);

  await app.press("label:Select connection OpenAI");
  await app.waitFor("CREDENTIAL REQUIRED");
  expect(containsText(app, "Missing OPENAI_API_KEY")).toBe(true);
  await app.waitUntil(() => containsText(app, "no credential for OPENAI_API_KEY"));
  expect(containsText(app, "no credential for OPENAI_API_KEY")).toBe(true);

  await app.type("id:api-key-input", "sk-offline-secret");
  await app.press("label:Save API key");
  await app.waitUntil(() => containsText(app, "Saved API key for openai"));
  await app.waitUntil(() => containsText(app, "saved OPENAI_API_KEY"));
  expect(app.texts().join("\n")).not.toContain("sk-offline-secret");
  expect(app.value("id:api-key-input")).toBe("");

  await app.press("label:Select connection Local");
  await app.waitUntil(() => containsText(app, "local-b"));
  await app.press("label:Select model local-b");
  await app.waitUntil(() => containsText(app, "Model set to local-b for this session on local."));
  expect(containsText(app, "local-b")).toBe(true);
});

test("model switch failures are reported instead of silently ignored", async () => {
  const running = session("running-session", "Working", true);
  const profiles = [
    profile("local", "Local", {
      builtIn: false,
      saved: true,
      default: true,
      model: "local-a",
      defaultModel: null,
      credential: "saved DOT_CODE_LOCAL_API_KEY",
      credentialKind: "saved",
      credentialReady: true,
      guidance: null,
    }),
  ];
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [running],
      totalSessions: 1,
      activeId: running.id,
      title: running.title,
      model: "local-a",
      connection: "local",
      cwd: "/work/current",
      trusted: true,
      running: true,
      busy: true,
      status: "running",
      profiles,
    }),
    modelCatalog: { local: [{ id: "local-a" }, { id: "local-b" }] },
  });

  await app.press("id:status-model");
  await app.waitFor("Model and connections");
  await app.waitUntil(() => containsText(app, "local-b"));
  await app.press("label:Select model local-b");
  await app.waitUntil(() => containsText(app, "cannot switch models while a run is active"));
  expect(containsText(app, "ACTION FAILED")).toBe(true);
});

test("oauth sign-in starts from the model panel and failures are explicit", async () => {
  const profiles = [
    profile("local", "Local", {
      builtIn: false,
      saved: true,
      default: true,
      model: "local-a",
      defaultModel: null,
      credential: "saved DOT_CODE_LOCAL_API_KEY",
      credentialKind: "saved",
      credentialReady: true,
      guidance: null,
    }),
  ];
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: "Fix login",
      model: "local-a",
      connection: "local",
      cwd: "/work/current",
      trusted: true,
      profiles,
    }),
    modelCatalog: { local: [{ id: "local-a" }] },
  });
  await app.press("id:status-model");
  await app.waitFor("CHATGPT OAUTH");
  expect(containsText(app, "READY")).toBe(true);
  await app.press("label:Sign in with ChatGPT");
  await app.waitFor("label:Authorization URL");
  expect(app.texts().join("\n")).toContain("https://auth.example.test");
  expect(app.accessibility("role:progressbar[Signing in with ChatGPT]")?.label).toBe(
    "Signing in with ChatGPT",
  );
  expect(app.enabled("label:Sign in with ChatGPT")).toBe(false);
  if (app.shows("id:terminal-shell")) {
    expect(containsText(app, "BROWSER UNAVAILABLE")).toBe(true);
    expect(app.enabled("label:Open browser for authorization")).toBe(false);
  } else {
    expect(containsText(app, "WAITING")).toBe(true);
    await app.press("label:Open browser for authorization");
    await app.waitUntil(() =>
      app
        .openedUrls()
        .includes(
          "https://auth.example.test/api/accounts/authorize?client_id=offline",
        ),
    );
  }

  const failed = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: "Fix login",
      model: "local-a",
      connection: "local",
      cwd: "/work/current",
      trusted: true,
      profiles,
    }),
    modelCatalog: { local: [{ id: "local-a" }] },
    oauthStartError: "ChatGPT sign-in failed: network unavailable",
  });
  await failed.press("id:status-model");
  await failed.waitFor("CHATGPT OAUTH");
  await failed.press("label:Sign in with ChatGPT");
  await failed.waitUntil(() => containsText(failed, "ChatGPT sign-in failed"));
  expect(containsText(failed, "SIGN-IN ERROR")).toBe(true);
  expect(containsText(failed, "AUTHORIZATION DENIED")).toBe(true);
  expect(failed.shows("label:Generate a new sign-in request")).toBe(true);
});

test("projects add from directories, trust from headers, and create chats on first send", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: "Fix login",
      cwd: "/work/current",
      projectRoot: "/work/current",
      trusted: false,
      recentDirs: ["/work/current", "/work/other"],
    }),
    directories: {
      "/work/current": {
        exists: true,
        trusted: false,
        root: "/work/current",
        branch: "feature/current",
      },
      "/work/other": {
        exists: true,
        trusted: true,
        root: "/work/other",
        branch: "release/other",
      },
      "/work/missing": { exists: false },
    },
  });
  await app.waitFor("id:project-header-0");
  expect(containsText(app, "/work/current")).toBe(true);
  expect(containsText(app, "BRANCH feature/current")).toBe(true);
  expect(containsText(app, "Trust current?")).toBe(true);
  expect(app.shows("label:Trust project and continue")).toBe(true);
  expect(app.shows("label:Do not trust project")).toBe(true);
  expect(app.shows("label:Cancel trust prompt")).toBe(false);
  expect(containsText(app, "Trust enables this project's AGENTS.md instructions")).toBe(false);
  expect(app.shows("label:Trust current project")).toBe(false);
  await app.press("label:Trust project and continue");
  await app.waitUntil(() => containsText(app, "Project instructions enabled"));
  expect(containsText(app, "Trust current?")).toBe(false);
  expect(app.shows("label:Revoke project trust")).toBe(false);

  await app.press("label:Add or switch project");
  await app.waitFor("id:project-picker-path");
  expect(app.value("id:project-picker-path")).toBe("/work/current");
  expect(app.texts()).toContain("RECENT PROJECTS");

  await app.clear("id:project-picker-path");
  await app.type("id:project-picker-path", "/work/missing");
  await app.press("label:Check directory");
  await app.waitUntil(() => containsText(app, "directory does not exist"));
  expect(app.enabled("label:Add project")).toBe(false);

  if (app.shows("id:terminal-shell")) {
    await app.type("label:Filter choices", "other");
    await app.keyboard.press("enter");
  } else {
    await app.press("role:option[other]");
  }
  await app.waitFor("id:project-picker-path", { state: "gone" });

  await app.waitUntil(() => containsText(app, "other · /work/other"));
  expect(containsText(app, "BRANCH release/other")).toBe(true);
  expect(app.shows(`id:session-row-${sessions[0].id}`)).toBe(false);
  expect(app.texts()).toContain("NO SESSIONS");
  expect(app.shows("id:session-row-session-new-1")).toBe(false);

  await app.press("label:New chat in /work/other");
  await app.waitFor("id:home-start");
  expect(app.shows("id:session-row-session-new-1")).toBe(false);
  expect(containsText(app, "NEW CHAT · other · /work/other")).toBe(true);
  expect(app.texts()).toContain("SEND");

  await app.type("id:composer-input", "Plan the release");
  await app.press("SEND");
  await app.waitFor("id:session-row-session-new-1");
  expect(app.texts()).toContain("Plan the release");
  expect(containsText(app, "SESSION on-new-1")).toBe(true);
});

test("cancelled turns insert a divider and retry resends the original message", async () => {
  const running = session("running-session", "Working", true);
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [running],
      totalSessions: 1,
      activeId: running.id,
      title: running.title,
      cwd: "/work/current",
      trusted: true,
      running: true,
      busy: true,
      status: "running",
      events: [
        event("user", { text: "Start a long task" }),
        event("assistant", { text: "Working on it", streaming: true }),
      ],
    }),
  });

  await app.waitFor("label:CANCEL");
  await app.press("label:CANCEL");
  await app.waitFor("id:cancelled-divider");
  expect(containsText(app, "TURN CANCELLED")).toBe(true);
  expect(app.texts()).toContain("CANCELLED");
  expect(app.texts()).not.toContain("HOST ERROR");
  await app.waitFor("label:Retry cancelled turn");
  const composer = app.layout("id:composer");
  const retry = app.layout("label:Retry cancelled turn");
  expect(composer).not.toBeNull();
  expect(retry).not.toBeNull();
  expect(retry!.y).toBeGreaterThanOrEqual(composer!.y);
  expect(retry!.y + retry!.height).toBeLessThanOrEqual(composer!.y + composer!.height + 1);
  await app.press("label:Retry cancelled turn");
  await app.waitFor("ECHO Start a long task");
  await app.waitFor("label:Retry cancelled turn", { state: "gone" });
  const occurrences = app.texts().filter((text) => text === "Start a long task").length;
  expect(occurrences).toBeGreaterThanOrEqual(2);
});

test("switching sessions resets following and scrolls to the new bottom", async () => {
  const longHistory = (prefix: string) => {
    const history: EventRow[] = [];
    for (let index = 1; index <= 12; index += 1) {
      history.push(
        event("user", { text: `${prefix} question ${index}\n${"context ".repeat(8)}` }),
        event("assistant", { text: `${prefix} answer ${index}\n${"details ".repeat(10)}` }),
      );
    }
    history.push(event("assistant", { text: `${prefix} FINAL ANSWER` }));
    return history;
  };
  const historyA = longHistory("ALPHA");
  const historyB = longHistory("BETA");
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: "Fix login",
      cwd: "/work/current",
      trusted: true,
      events: historyA,
    }),
    eventsBySession: {
      [sessions[0].id]: historyA,
      [sessions[1].id]: historyB,
    },
  });

  await app.waitFor("ALPHA FINAL ANSWER");
  await app.scroll("label:Conversation", -400);
  await app.waitFor("PAUSED");
  await app.press("Session B");
  await app.waitUntil(() => containsText(app, "BETA FINAL ANSWER"));
  await app.waitFor("FOLLOWING");
  const list = app.layout("id:transcript-list");
  const last = app.layout("id:last-event");
  expect(list).not.toBeNull();
  expect(last).not.toBeNull();
  expect(last!.clipped).toBe(false);
  expect(last!.y + last!.height).toBeGreaterThan(list!.y);
  expect(last!.y).toBeLessThan(list!.y + list!.height);
});

test("deleting a session clears its cached tool output", async () => {
  const cacheOutputPath = "/tmp/dot-code/session/outputs/bash-cache.txt";
  const cachePreview = [
    "CACHED LINE 1",
    "CACHED LINE 2",
    "CACHED LINE 3",
    "CACHED LINE 4",
    "CACHED LINE 5",
    "CACHED LINE 6",
    "CACHED PRESS",
  ].join("\n");
  const cacheFull = `${cachePreview}\nCACHED END`;
  const cachedTool = event("tool", {
    callId: "call-cache",
    command: "echo cache",
    status: "ok",
    exitCode: 0,
    durationMs: 5,
    outputPath: cacheOutputPath,
    outputPreview: cachePreview,
  });
  const cachedSession = session("session-new-1", "Cache test");
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [cachedSession],
      totalSessions: 1,
      activeId: cachedSession.id,
      title: cachedSession.title,
      cwd: "/work/current",
      projectRoot: "/work/current",
      trusted: true,
      events: [event("user", { text: "Run cache" }), cachedTool],
    }),
    outputs: { [cacheOutputPath]: cacheFull },
    newSessionEvents: [cachedTool],
  });

  await app.waitFor("id:tool-call");
  await app.press("label:Show full output");
  await app.waitUntil(() => containsText(app, "CACHED END"));
  expect(app.texts()).toContain("Collapse output");

  await app.press("label:Delete session");
  await app.waitFor("text:Delete session?");
  await app.press("label:Confirm delete session");
  await app.waitFor(`id:session-row-${cachedSession.id}`, { state: "gone" });

  expect(app.shows("id:session-row-session-new-1")).toBe(false);
  await app.press("label:New chat in /work/current");
  await app.waitFor("id:home-start");
  expect(app.shows("id:session-row-session-new-1")).toBe(false);
  await app.type("id:composer-input", "Run cache again");
  await app.press("SEND");
  await app.waitFor("id:tool-call");
  expect(app.shows("id:session-row-session-new-1")).toBe(true);
  expect(app.shows("label:Show full output")).toBe(true);
  expect(app.shows("label:Collapse output")).toBe(false);
  expect(containsText(app, "CACHED END")).toBe(false);
});

test("unmounting the workspace cancels an active run", async () => {
  const running = session("running-session", "Working", true);
  const app = await openHarness({
    testUnmount: true,
    snapshot: snapshot({
      sessions: [running],
      totalSessions: 1,
      activeId: running.id,
      title: running.title,
      cwd: "/work/current",
      trusted: true,
      running: true,
      busy: true,
      status: "running",
      events: [
        event("user", { text: "Long task" }),
        event("assistant", { text: "Working", streaming: true }),
      ],
    }),
  });

  await app.waitFor("id:shutdown-status");
  expect(containsText(app, "SHUTDOWNS 0 STATUS running")).toBe(true);
  await app.press("label:Unmount workspace");
  await app.waitFor("id:unmounted");
  await app.waitUntil(() => containsText(app, "SHUTDOWNS 1 STATUS cancelled"));
});

test("bash changes open a bounded diff and expand on demand", async () => {
  const longAdditions = Array.from(
    { length: 14 },
    (_, index) => `+export const line${index + 1} = ${index + 1};`,
  );
  const patch = [
    "diff --git a/src/app.ts b/src/app.ts",
    "index 1111111..2222222 100644",
    "--- a/src/app.ts",
    "+++ b/src/app.ts",
    "@@ -1,3 +1,17 @@",
    " export function run() {",
    "-  return false;",
    "+  return true;",
    ...longAdditions,
    " }",
    "diff --git a/src/new.ts b/src/new.ts",
    "index 0000000..3333333",
    "--- /dev/null",
    "+++ b/src/new.ts",
    "@@ -0,0 +1,2 @@",
    "+export const added = true;",
    "+export const two = 2;",
    "",
  ].join("\n");
  const diffTool = event("tool", {
    callId: "call-diff",
    command: "edit two files",
    status: "ok",
    exitCode: 0,
    durationMs: 12,
    step: 1,
    patchPath: "/tmp/dot-code/session/changes/0001.patch",
    files: [
      { path: "src/app.ts", status: "modified", added: 17, removed: 1, binary: false },
      { path: "src/new.ts", status: "added", added: 2, removed: 0, binary: false },
    ],
  });
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: "Fix login",
      cwd: "/work/current",
      trusted: true,
      events: [event("user", { text: "Edit both files" }), diffTool],
    }),
    patches: { [`${sessions[0].id}:1`]: patch },
    patchChunkSize: 120,
  });

  await app.waitFor("id:tool-call");
  expect(app.texts()).toContain("DIFF · 2 FILES · +19 -1");
  expect(app.shows("id:diff-section")).toBe(false);

  await app.press("label:Show diff");
  await app.waitFor("id:diff-view");
  await app.waitUntil(() => containsText(app, `DIFF LOADED · ${patch.length} BYTES`));
  expect(app.shows("label:Expand diff view")).toBe(true);
  expect(containsText(app, "src/app.ts")).toBe(true);
  expect(containsText(app, "return true")).toBe(true);
  expect(app.texts().join("\n")).toContain("−");
  expect(app.texts().join("\n")).toContain("+");
  if (app.shows("id:terminal-shell")) {
    const rows = await tuiRows(app);
    const addedRow = rows.find((row) => row.includes("return true"));
    const removedRow = rows.find((row) => row.includes("return false"));
    expect(addedRow).toBeDefined();
    expect(removedRow).toBeDefined();
    expect(addedRow).toContain("+");
    expect(removedRow).toContain("−");
  }
  const preview = app.layout("id:diff-view");
  expect(preview).not.toBeNull();
  expect(preview!.height).toBeLessThanOrEqual(240);

  await app.press("label:Expand diff view");
  await app.waitUntil(() => containsText(app, "DIFF VIEW EXPANDED"));
  expect(app.shows("label:Collapse diff view")).toBe(true);
  const full = app.layout("id:diff-view");
  expect(full).not.toBeNull();
  expect(full!.height).toBeGreaterThan(preview!.height);
  expect(full!.height).toBeLessThanOrEqual(500);
  expect(containsText(app, "export const two = 2;")).toBe(true);

  await app.press("label:Open patch file");
  await app.waitFor("OPENED PATCH FILE");
  await app.press("label:Hide diff");
  await app.waitFor("id:diff-section", { state: "gone" });
});

test("invalid recorded patches report DIFF UNAVAILABLE", async () => {
  const invalidTool = event("tool", {
    callId: "call-invalid-diff",
    command: "edit file",
    status: "ok",
    exitCode: 0,
    durationMs: 4,
    step: 1,
    patchPath: "/tmp/dot-code/session/changes/0001.patch",
    files: [{ path: "src/app.ts", status: "modified", added: 1, removed: 1, binary: false }],
  });
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: "Fix login",
      cwd: "/work/current",
      trusted: true,
      events: [event("user", { text: "Edit the file" }), invalidTool],
    }),
    patches: { [`${sessions[0].id}:1`]: "not a unified diff\n" },
  });

  await app.waitFor("id:tool-call");
  await app.press("label:Show diff");
  await app.waitFor("id:diff-view");
  await app.waitUntil(() => containsText(app, "DIFF UNAVAILABLE"));
  expect(containsText(app, "Could not parse this unified diff:")).toBe(true);
  await app.waitUntil(() => containsText(app, "DIFF PARSE ERROR ·"));
  expect(app.shows("label:Expand diff view")).toBe(false);
  await app.press("label:Hide diff");
  await app.waitFor("id:diff-section", { state: "gone" });
});

test("unavailable recorded patches report a load failure", async () => {
  const missingTool = event("tool", {
    callId: "call-missing-patch",
    command: "edit file",
    status: "ok",
    exitCode: 0,
    durationMs: 4,
    step: 1,
    patchPath: "/tmp/dot-code/session/changes/0001.patch",
    files: [{ path: "src/app.ts", status: "modified", added: 1, removed: 1, binary: false }],
  });
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: "Fix login",
      cwd: "/work/current",
      trusted: true,
      events: [event("user", { text: "Edit the file" }), missingTool],
    }),
  });

  await app.waitFor("id:tool-call");
  await app.press("label:Show diff");
  await app.waitFor("DIFF LOAD FAILED");
  expect(containsText(app, "step 1 has no recorded changes")).toBe(true);
  expect(app.shows("id:diff-view")).toBe(false);
  await app.press("label:Hide diff");
  await app.waitFor("id:diff-section", { state: "gone" });
});

test("session info opens the model-maintained context file read-only", async () => {
  const contextText = JSON.stringify(
    {
      items: [
        { role: "user", content: "hello from context" },
        { role: "assistant", content: "ready" },
      ],
    },
    null,
    2,
  );
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: "Fix login",
      cwd: "/work/current",
      trusted: true,
      events: [event("assistant", { text: "Context ready" })],
    }),
    contexts: { [sessions[0].id]: contextText },
    contextChunkSize: 24,
  });

  await app.press("label:Session info");
  await app.waitFor("id:session-info-panel");
  const panel = app.layout("id:session-info-panel");
  expect(panel).not.toBeNull();
  expect(panel!.width).toBeGreaterThanOrEqual(700);
  expect(panel!.width).toBeLessThanOrEqual(720);
  expect(panel!.x).toBeGreaterThanOrEqual(0);
  expect(panel!.x + panel!.width).toBeLessThanOrEqual(1280);
  expect(containsText(app, "会话信息")).toBe(true);
  expect(containsText(app, "context.json")).toBe(true);
  expect(app.enabled("label:复制会话 ID")).toBe(true);
  expect(app.enabled("label:归档当前会话")).toBe(true);
  expect(app.shows("id:context-viewer")).toBe(false);

  await app.press("label:查看 context 文件");
  await app.waitFor("id:context-text");
  const viewer = app.layout("id:context-viewer");
  expect(viewer).not.toBeNull();
  expect(viewer!.width).toBeGreaterThanOrEqual(800);
  expect(viewer!.width).toBeLessThanOrEqual(860);
  expect(viewer!.x).toBeGreaterThanOrEqual(0);
  expect(viewer!.x + viewer!.width).toBeLessThanOrEqual(1280);
  expect(containsText(app, "MODEL-MAINTAINED")).toBe(true);
  expect(containsText(app, "READ ONLY")).toBe(true);
  expect(containsText(app, "PREVIEW")).toBe(true);
  expect(app.shows("label:Load more context")).toBe(true);
  for (let index = 0; index < 12; index += 1) {
    if (!app.shows("label:Load more context")) {
      break;
    }
    await app.press("label:Load more context");
  }
  await app.waitUntil(() => containsText(app, "FULL ·"));
  expect(containsText(app, "hello from context")).toBe(true);
  expect(app.texts().join("\n")).toContain("/tmp/dot-code/");
  expect(app.shows("label:Save context")).toBe(false);

  await app.press("label:Back to session info");
  await app.waitFor("id:session-info-panel");
  expect(containsText(app, "会话信息")).toBe(true);
  await app.press("label:关闭会话信息");
  await app.waitFor("id:session-info-panel", { state: "gone" });
});

test("session info and context dialogs fit a narrow window", async () => {
  const app = await openHarness(
    {
      snapshot: snapshot({
        sessions,
        totalSessions: sessions.length,
        activeId: sessions[0].id,
        title: sessions[0].title,
        cwd: "/work/current",
        trusted: true,
      }),
      contexts: {
        [sessions[0].id]: JSON.stringify({ items: [] }),
      },
    },
    { width: 600, height: 640 },
  );

  await app.press("label:Session info");
  await app.waitFor("id:session-info-panel");
  const panel = app.layout("id:session-info-panel")!;
  expect(panel.x).toBeGreaterThanOrEqual(0);
  expect(panel.x + panel.width).toBeLessThanOrEqual(600);
  expect(panel.y).toBeGreaterThanOrEqual(0);
  expect(panel.y + panel.height).toBeLessThanOrEqual(640);

  await app.press("label:查看 context 文件");
  await app.waitFor("id:context-viewer");
  const viewer = app.layout("id:context-viewer")!;
  expect(viewer.x).toBeGreaterThanOrEqual(0);
  expect(viewer.x + viewer.width).toBeLessThanOrEqual(600);
  expect(viewer.y).toBeGreaterThanOrEqual(0);
  expect(viewer.y + viewer.height).toBeLessThanOrEqual(640);
});

test("model selection is session-local and SET DEFAULT is explicit", async () => {
  const profiles = [
    profile("alpha", "Alpha", {
      builtIn: false,
      saved: true,
      default: true,
      model: "alpha-model",
      defaultModel: null,
      credential: "saved ALPHA_API_KEY",
      credentialKind: "saved",
      credentialReady: true,
      guidance: null,
    }),
    profile("beta", "Beta", {
      builtIn: false,
      saved: true,
      model: "beta-model",
      defaultModel: null,
      credential: "saved BETA_API_KEY",
      credentialKind: "saved",
      credentialReady: true,
      guidance: null,
    }),
    profile("gamma", "Gamma", {
      builtIn: false,
      saved: true,
      model: "gamma-model",
      defaultModel: null,
      credential: "saved GAMMA_API_KEY",
      credentialKind: "saved",
      credentialReady: true,
      guidance: null,
    }),
  ];
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: "Fix login",
      model: "alpha-model",
      connection: "alpha",
      cwd: "/work/current",
      trusted: true,
      profiles,
    }),
    modelCatalog: {
      alpha: [{ id: "alpha-model" }, { id: "alpha-two" }],
      beta: [{ id: "beta-model" }],
      gamma: [{ id: "gamma-model" }],
    },
  });

  await app.press("id:status-model");
  await app.waitFor("Model and connections");
  expect(containsText(app, "DEFAULT alpha")).toBe(true);
  await app.press("label:Select connection Beta");
  await app.waitFor("label:Select model beta-model");
  await app.press("label:Select model beta-model");
  await app.waitUntil(() => containsText(app, "Model set to beta-model for this session on beta."));
  expect(containsText(app, "SESSION beta · beta-model")).toBe(true);
  expect(containsText(app, "DEFAULT alpha")).toBe(true);
  expect(app.shows("label:Set Beta as default connection")).toBe(true);

  await app.press("label:Set Gamma as default connection");
  await app.waitUntil(() => containsText(app, "Default connection set to gamma."));
  expect(containsText(app, "DEFAULT gamma")).toBe(true);
  expect(containsText(app, "SESSION beta · beta-model")).toBe(true);
});

test("custom connections require an explicit default model for new sessions", async () => {
  const profiles = [
    profile("alpha", "Alpha", {
      builtIn: false,
      saved: true,
      default: true,
      model: "alpha-model",
      defaultModel: null,
      credential: "saved ALPHA_API_KEY",
      credentialKind: "saved",
      credentialReady: true,
      guidance: null,
    }),
    profile("gateway", "Gateway", {
      builtIn: false,
      saved: true,
      default: false,
      provider: "openai-chat",
      apiBase: "http://127.0.0.1:9000/v1",
      model: "",
      defaultModel: null,
      apiKeyEnv: "GATEWAY_API_KEY",
      credential: "saved GATEWAY_API_KEY",
      credentialKind: "saved",
      credentialReady: true,
      guidance: null,
    }),
  ];
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: "Fix login",
      model: "alpha-model",
      connection: "alpha",
      cwd: "/work/current",
      trusted: true,
      profiles,
    }),
    modelCatalog: {
      alpha: [{ id: "alpha-model" }],
      gateway: [{ id: "gpt-x" }, { id: "gpt-y" }],
    },
  });

  await app.press("id:status-model");
  await app.waitFor("Model and connections");
  await app.press("label:Select connection Gateway");
  await app.waitFor("label:Select model gpt-x");
  expect(containsText(app, "NO DEFAULT MODEL FOR NEW SESSIONS")).toBe(true);
  expect(app.shows("label:Set gpt-x as default model for gateway")).toBe(true);
  expect(containsText(app, "DEFAULT alpha")).toBe(true);

  await app.press("label:Set gpt-x as default model for gateway");
  await app.waitUntil(() =>
    containsText(app, "Default model set to gpt-x for new sessions on gateway."),
  );
  expect(containsText(app, "DEFAULT alpha")).toBe(true);
  expect(containsText(app, "SESSION alpha · alpha-model")).toBe(true);
  await app.waitUntil(() => !containsText(app, "NO DEFAULT MODEL FOR NEW SESSIONS"));
  expect(app.shows("label:Set gpt-x as default model for gateway")).toBe(false);
  expect(containsText(app, "gateway · openai-chat · gpt-x")).toBe(true);
});

test("oauth account state can be signed out and custom connections use the host store", async () => {
  const profiles = [
    profile("local", "Local", {
      builtIn: false,
      saved: true,
      default: true,
      model: "local-a",
      defaultModel: null,
      credential: "saved DOT_CODE_LOCAL_API_KEY",
      credentialKind: "saved",
      credentialReady: true,
      guidance: null,
    }),
    profile("chatgpt", "ChatGPT", {
      builtIn: false,
      saved: true,
      oauth: true,
      oauthAccount: "dev@example.com",
      oauthExpiresAt: 1_800_000_000,
      credential: "oauth (dev@example.com)",
      credentialKind: "oauth",
      credentialReady: true,
      apiKeyEnv: null,
      apiBase: "https://api.openai.com/v1",
      model: "gpt-chat",
      guidance: null,
    }),
  ];
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: "Fix login",
      model: "local-a",
      connection: "local",
      cwd: "/work/current",
      trusted: true,
      profiles,
    }),
    modelCatalog: { local: [{ id: "local-a" }] },
  });

  await app.press("id:status-model");
  await app.waitFor("Model and connections");
  expect(containsText(app, "Signed in as dev@example.com")).toBe(true);
  await app.press("label:Sign out of ChatGPT");
  await app.waitUntil(() => !containsText(app, "Signed in as dev@example.com"));
  expect(containsText(app, "Removed saved credentials for chatgpt.")).toBe(true);
  expect(app.shows("label:Sign out of ChatGPT")).toBe(false);
  expect(app.shows("id:profile-chatgpt")).toBe(true);
  expect(containsText(app, "missing")).toBe(true);

  await app.press("label:Add custom connection");
  await app.waitFor("id:custom-connection-form");
  await app.type("id:custom-connection-name", "gateway");
  await app.type("id:custom-connection-base", "http://127.0.0.1:9000/v1");
  await app.type("id:custom-connection-env", "GATEWAY_API_KEY");
  await app.press("label:Create connection");
  await app.waitUntil(() =>
    containsText(app, "Added custom connection gateway (openai-chat, GATEWAY_API_KEY)."),
  );
  await app.waitFor("id:profile-gateway");
  expect(containsText(app, "missing GATEWAY_API_KEY")).toBe(true);
  expect(app.texts()).toContain("MISSING");
  expect(app.shows("id:custom-connection-form")).toBe(false);

  await app.press("label:Add custom connection");
  await app.waitFor("id:custom-connection-form");
  await app.type("id:custom-connection-name", "gateway");
  await app.type("id:custom-connection-base", "http://127.0.0.1:9000/v1");
  await app.type("id:custom-connection-env", "GATEWAY_API_KEY");
  await app.press("label:Create connection");
  await app.waitUntil(() => containsText(app, "connection gateway already exists"));
  expect(containsText(app, "ACTION FAILED")).toBe(true);
});

test("tui: shared shell stays navigable and sendable", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: 2,
      activeId: sessions[0].id,
      title: "Fix login",
      cwd: "/work/current",
      projectRoot: "/work/current",
      trusted: true,
      events: [event("assistant", { text: "Terminal session ready" })],
    }),
  });
  if (!app.shows("id:terminal-shell")) {
    return;
  }

  expect(app.texts()).toContain("DOT CODE");
  expect(app.texts()).toContain("PROJECTS");
  expect(app.texts()).toContain("ALL SESSIONS");
  expect(app.texts()).toContain("TRANSCRIPT");
  expect(app.texts()).toContain("Terminal session ready");

  await app.press("label:New chat in /work/current");
  await app.waitFor("id:home-start");
  await app.type("id:composer-input", "Terminal first message");
  await app.keyboard.press("enter");
  await app.waitFor("id:session-row-session-new-1");
  expect(app.texts()).toContain("Terminal first message");
});

test("keyboard shortcuts, sidebar arrows, and tab order work without a pointer", async () => {
  const alphaA = session("alpha-a", "Alpha A", false, "test-model", "idle", {
    cwd: "/work/alpha",
    branch: "feature/alpha",
  });
  const alphaB = session("alpha-b", "Alpha B", false, "test-model", "idle", {
    cwd: "/work/alpha",
    branch: "feature/alpha",
  });
  const betaA = session("beta-a", "Beta A", false, "test-model", "idle", {
    cwd: "/work/beta",
    branch: "release/beta",
  });
  const alphaProject: ProjectRow = {
    cwd: "/work/alpha",
    name: "alpha",
    root: "/work/alpha",
    branch: "feature/alpha",
    trusted: true,
    exists: true,
    sessions: [alphaA, alphaB],
  };
  const betaProject: ProjectRow = {
    cwd: "/work/beta",
    name: "beta",
    root: "/work/beta",
    branch: "release/beta",
    trusted: true,
    exists: true,
    sessions: [betaA],
  };
  const eventsBySession = {
    [alphaA.id]: [event("assistant", { text: "ALPHA A EVENT" })],
    [alphaB.id]: [event("assistant", { text: "ALPHA B EVENT" })],
    [betaA.id]: [event("assistant", { text: "BETA A EVENT" })],
  };
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [alphaA, alphaB, betaA],
      totalSessions: 3,
      activeId: alphaA.id,
      title: alphaA.title,
      cwd: alphaA.cwd,
      projectRoot: alphaA.cwd,
      trusted: true,
      recentDirs: [alphaA.cwd, betaA.cwd],
      currentProject: alphaProject,
      projects: [alphaProject, betaProject],
      projectCatalog: [alphaProject, betaProject],
      events: eventsBySession[alphaA.id],
    }),
    eventsBySession,
    directories: {
      [alphaA.cwd]: { exists: true, trusted: true, root: alphaA.cwd, branch: "feature/alpha" },
      [betaA.cwd]: { exists: true, trusted: true, root: betaA.cwd, branch: "release/beta" },
    },
  });

  await app.waitFor("ALPHA A EVENT");
  expect(containsText(app, "NEW")).toBe(true);
  expect(containsText(app, "PROJECT")).toBe(true);
  expect(containsText(app, "CANCEL/FOCUS")).toBe(true);
  expect(containsText(app, "SETTINGS")).toBe(true);

  await app.keyboard.press("tab");
  await app.keyboard.press("enter");
  await app.waitFor("Model and connections");
  await app.keyboard.press("escape");
  await app.waitFor("Model and connections", { state: "gone" });

  await app.keyboard.press("mod+f");
  await app.keyboard.press("x");
  await app.waitUntil(() => app.value("id:session-filter") === "x");
  await app.clear("id:session-filter");
  await app.waitUntil(() => app.value("id:session-filter") === "");

  await app.keyboard.press("tab");
  await app.keyboard.press("/");
  await app.keyboard.press("f");
  await app.waitUntil(() => app.value("id:session-filter") === "f");
  await app.clear("id:session-filter");

  await app.keyboard.press("escape");
  await app.keyboard.press("q");
  await app.waitUntil(() => app.value("id:composer-input") === "q");
  await app.clear("id:composer-input");

  await app.keyboard.press("mod+f");
  await app.keyboard.press("r");
  await app.waitUntil(() => app.value("id:session-filter") === "r");
  await app.clear("id:session-filter");
  await app.keyboard.press("escape");

  await app.keyboard.press("mod+n");
  await app.waitFor("id:home-start");
  expect(app.shows("id:session-row-session-new-1")).toBe(false);
  await app.keyboard.press("n");
  await app.waitUntil(() => app.value("id:composer-input") === "n");
  await app.clear("id:composer-input");

  await app.keyboard.press("mod+2");
  await app.waitUntil(() => containsText(app, "beta · /work/beta"));
  expect(app.shows(`id:session-row-${betaA.id}`)).toBe(true);
  expect(app.shows(`id:session-row-${alphaA.id}`)).toBe(false);
  expect(containsText(app, "BRANCH release/beta")).toBe(true);
  await app.waitFor("BETA A EVENT");

  await app.keyboard.press("mod+1");
  await app.waitUntil(() => containsText(app, "alpha · /work/alpha"));
  await app.waitFor("ALPHA A EVENT");

  await app.keyboard.press("mod+f");
  await app.keyboard.press("tab");
  await app.keyboard.press("down");
  await app.keyboard.press("enter");
  await app.waitUntil(() => !app.shows(`id:session-row-${alphaA.id}`));
  expect(app.accessibility("id:project-toggle-0")?.expanded).toBe(false);
  await app.keyboard.press("enter");
  await app.waitUntil(() => app.shows(`id:session-row-${alphaA.id}`));
  expect(app.accessibility("id:project-toggle-0")?.expanded).toBe(true);

  await app.keyboard.press("mod+f");
  await app.keyboard.press("tab");
  await app.keyboard.press("down");
  await app.keyboard.press("down");
  await app.keyboard.press("down");
  await app.keyboard.press("enter");
  await app.waitFor("ALPHA B EVENT");

  await app.keyboard.press("mod+f");
  await app.keyboard.press("tab");
  await app.keyboard.press("down");
  await app.keyboard.press("down");
  await app.keyboard.press("down");
  await app.keyboard.press("up");
  await app.keyboard.press("enter");
  await app.waitFor("ALPHA A EVENT");

  await app.keyboard.press("mod+f");
  const terminal = app.shows("id:terminal-shell");
  const unfocusedBorder = JSON.stringify(
    app.viewStyle("id:transcript-header")?.borderColors,
  );
  let transcriptFocused = false;
  for (let step = 0; step < 40; step += 1) {
    await app.keyboard.press("tab");
    const focused = terminal
      ? await tuiTextUnderlined(app, "TRANSCRIPT")
      : JSON.stringify(app.viewStyle("id:transcript-header")?.borderColors) !==
        unfocusedBorder;
    if (focused) {
      transcriptFocused = true;
      break;
    }
  }
  expect(transcriptFocused).toBe(true);
  await app.keyboard.press("tab");
  await app.keyboard.press("tab");
  await app.keyboard.press("z");
  await app.waitUntil(() => app.value("id:composer-input") === "z");
});

test("new chat home fills sample instructions into the composer without sending", async () => {
  const currentProject: ProjectRow = {
    cwd: "/work/current",
    name: "current",
    root: "/work/current",
    branch: "main",
    trusted: true,
    exists: true,
    sessions: [],
  };
  const app = await openHarness({
    snapshot: snapshot({
      cwd: "/work/current",
      projectRoot: "/work/current",
      trusted: true,
      recentDirs: ["/work/current"],
      currentProject,
      projects: [currentProject],
      projectCatalog: [currentProject],
    }),
    directories: {
      "/work/current": { exists: true, trusted: true, root: "/work/current", branch: "main" },
    },
  });
  await app.waitFor("id:home-start");
  expect(app.shows("id:home-wordmark")).toBe(true);
  expect(containsText(app, "在 current / main 开新对话")).toBe(true);
  expect(containsText(app, "[OK] 信任已授予")).toBe(true);
  expect(containsText(app, ":: 示例指令")).toBe(true);
  expect(containsText(app, "↑↓ 选择 · Enter 填入输入框（不自动发送）")).toBe(true);

  const sample = "检查当前 diff 的边界情况";
  await app.press(`label:填入示例指令：${sample}`);
  await app.waitUntil(() => app.value("id:composer-input") === sample);
  expect(app.shows("id:transcript-list")).toBe(false);
  expect(app.shows("id:session-row-session-new-1")).toBe(false);
  expect(containsText(app, "已填入")).toBe(true);

  await app.clear("id:composer-input");
  expect(app.value("id:composer-input")).toBe("");
});

test("project dialog offers a native folder picker on desktop and path entry in tui", async () => {
  const alphaProject: ProjectRow = {
    cwd: "/work/alpha",
    name: "alpha",
    root: "/work/alpha",
    branch: "feature/alpha",
    trusted: true,
    exists: true,
    sessions: [sessions[0]],
  };
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [sessions[0]],
      totalSessions: 1,
      activeId: sessions[0].id,
      title: sessions[0].title,
      cwd: "/work/alpha",
      projectRoot: "/work/alpha",
      trusted: true,
      recentDirs: ["/work/alpha"],
      currentProject: alphaProject,
      projects: [alphaProject],
      projectCatalog: [alphaProject],
    }),
    directories: {
      "/work/alpha": { exists: true, trusted: true, root: "/work/alpha", branch: "feature/alpha" },
      "/work/picked": { exists: true, trusted: true, root: "/work/picked", branch: "feature/picked" },
    },
    pickedFolder: "/work/picked",
  });
  await app.waitFor("id:session-rail");
  await app.press("label:Add or switch project");
  await app.waitFor("id:project-picker-path");
  await app.keyboard.press("escape");
  await app.waitFor("id:project-picker-path", { state: "gone" });
  await app.keyboard.press("e");
  await app.waitUntil(() => app.value("id:composer-input") === "e");
  await app.clear("id:composer-input");
  await app.press("label:Add or switch project");
  await app.waitFor("id:project-picker-path");
  if (app.shows("id:terminal-shell")) {
    expect(app.shows("label:Choose folder")).toBe(false);
    expect(containsText(app, "System folder picker is unavailable in the TUI")).toBe(true);
    await app.clear("id:project-picker-path");
    await app.type("id:project-picker-path", "/work/picked");
    await app.press("label:Check directory");
    await app.waitUntil(() => app.enabled("label:Add project"));
  } else {
    expect(app.shows("label:Choose folder")).toBe(true);
    await app.press("label:Choose folder");
    await app.waitUntil(() => app.value("id:project-picker-path") === "/work/picked");
    await app.waitUntil(() => app.enabled("label:Add project"));
  }
  expect(app.value("id:project-picker-path")).toBe("/work/picked");
  await app.press("label:Add project");
  await app.waitFor("id:project-picker-path", { state: "gone" });
  await app.waitUntil(() => containsText(app, "picked · /work/picked"));
  expect(containsText(app, "BRANCH feature/picked")).toBe(true);
});

test("project switching, archive filters, and recent project removal stay scoped", async () => {
  const alphaActive = session("alpha-active", "Alpha active", false, "test-model", "idle", {
    cwd: "/work/alpha",
    branch: "feature/alpha",
  });
  const alphaArchived = session(
    "alpha-archived",
    "Alpha archived",
    false,
    "test-model",
    "idle",
    {
      cwd: "/work/alpha",
      branch: "feature/alpha",
      archived: true,
    },
  );
  const betaActive = session("beta-active", "Beta active", false, "test-model", "idle", {
    cwd: "/work/beta",
    branch: "release/beta",
  });
  const betaArchived = session(
    "beta-archived",
    "Beta archived",
    false,
    "test-model",
    "idle",
    {
      cwd: "/work/beta",
      branch: "release/beta",
      archived: true,
    },
  );
  const alphaProject: ProjectRow = {
    cwd: "/work/alpha",
    name: "alpha",
    root: "/work/alpha",
    branch: "feature/alpha",
    trusted: true,
    exists: true,
    sessions: [alphaActive, alphaArchived],
  };
  const betaProject: ProjectRow = {
    cwd: "/work/beta",
    name: "beta",
    root: "/work/beta",
    branch: "release/beta",
    trusted: true,
    exists: true,
    sessions: [betaActive, betaArchived],
  };
  const gammaProject: ProjectRow = {
    cwd: "/work/gamma",
    name: "gamma",
    root: "/work/gamma",
    branch: "chore/gamma",
    trusted: true,
    exists: true,
    sessions: [],
  };
  const allSessions = [alphaActive, alphaArchived, betaActive, betaArchived];
  const eventsBySession = {
    [alphaActive.id]: [event("assistant", { text: "ALPHA ACTIVE" })],
    [alphaArchived.id]: [event("assistant", { text: "ALPHA ARCHIVED" })],
    [betaActive.id]: [event("assistant", { text: "BETA ACTIVE" })],
    [betaArchived.id]: [event("assistant", { text: "BETA ARCHIVED" })],
  };
  const app = await openHarness({
    snapshot: snapshot({
      sessions: allSessions,
      totalSessions: 4,
      activeId: alphaActive.id,
      title: alphaActive.title,
      cwd: alphaActive.cwd,
      projectRoot: alphaActive.cwd,
      trusted: true,
      recentDirs: ["/work/alpha", "/work/beta", "/work/gamma"],
      currentProject: alphaProject,
      projects: [alphaProject, betaProject, gammaProject],
      projectCatalog: [alphaProject, betaProject, gammaProject],
      events: eventsBySession[alphaActive.id],
    }),
    eventsBySession,
    directories: {
      "/work/alpha": { exists: true, trusted: true, root: "/work/alpha", branch: "feature/alpha" },
      "/work/beta": { exists: true, trusted: true, root: "/work/beta", branch: "release/beta" },
      "/work/gamma": { exists: true, trusted: true, root: "/work/gamma", branch: "chore/gamma" },
    },
  });

  await app.waitFor("ALPHA ACTIVE");
  await app.press("label:Show archived sessions");
  await app.waitFor(`id:session-row-${alphaArchived.id}`);
  expect(app.shows(`id:session-row-${alphaActive.id}`)).toBe(false);
  expect(app.shows(`id:session-row-${betaArchived.id}`)).toBe(false);

  await app.keyboard.press("mod+2");
  await app.waitFor(`id:session-row-${betaArchived.id}`);
  expect(app.shows(`id:session-row-${alphaArchived.id}`)).toBe(false);
  expect(containsText(app, "BRANCH release/beta")).toBe(true);
  expect(containsText(app, "beta · /work/beta")).toBe(true);

  await app.keyboard.press("mod+1");
  await app.waitFor(`id:session-row-${alphaArchived.id}`);
  expect(app.shows(`id:session-row-${betaArchived.id}`)).toBe(false);

  await app.press("label:Show all sessions");
  await app.waitFor(`id:session-row-${betaArchived.id}`);
  expect(app.shows(`id:session-row-${alphaArchived.id}`)).toBe(true);
  expect(containsText(app, "gamma")).toBe(false);

  await app.press("label:Show archived sessions");
  await app.waitFor(`id:session-row-${alphaActive.id}`);
  await app.waitFor(`id:session-row-${betaActive.id}`);
  expect(containsText(app, "gamma")).toBe(true);

  await app.press("label:Remove recent project /work/gamma");
  await app.waitUntil(() => !app.shows("label:Remove recent project /work/gamma"));
  expect(containsText(app, "gamma")).toBe(false);
  expect(app.shows(`id:session-row-${alphaActive.id}`)).toBe(true);
  expect(app.shows(`id:session-row-${betaActive.id}`)).toBe(true);

  await app.press("label:Remove recent project /work/alpha");
  await app.waitUntil(() => !app.shows("label:Remove recent project /work/alpha"));
  expect(app.shows(`id:session-row-${alphaActive.id}`)).toBe(true);
  expect(app.shows(`id:session-row-${betaActive.id}`)).toBe(true);
});

test("sidebar footer keeps session actions compact", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: sessions[0].title,
      cwd: "/work/current",
      projectRoot: "/work/current",
      trusted: true,
    }),
  });
  await app.waitFor("id:session-rail");
  const rail = app.layout("id:session-rail");
  const info = app.layout("label:Session info");
  const rename = app.layout("label:Rename session");
  const archive = app.layout("label:Archive session");
  const remove = app.layout("label:Delete session");
  expect(rail).not.toBeNull();
  expect(info).not.toBeNull();
  expect(rename).not.toBeNull();
  expect(archive).not.toBeNull();
  expect(remove).not.toBeNull();
  const rows = new Set(
    [info!, rename!, archive!, remove!].map((button) => Math.round(button.y)),
  );
  if (app.shows("id:terminal-shell")) {
    expect(rows.size).toBeLessThanOrEqual(2);
  } else {
    expect(rows.size).toBe(1);
  }
  for (const button of [info!, rename!, archive!, remove!]) {
    expect(button.width).toBeLessThan(rail!.width - 8);
  }
});

test("mod+comma opens settings and escape returns to the composer", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: sessions[0].title,
      cwd: "/work/current",
      projectRoot: "/work/current",
      trusted: true,
    }),
  });
  await app.waitFor("id:session-rail");
  await app.keyboard.press("mod+,");
  await app.waitFor("id:settings-window");
  expect(app.shows("id:settings-page-general")).toBe(true);
  await app.keyboard.press("mod+i");
  expect(app.shows("id:session-info-panel")).toBe(false);
  await app.keyboard.press("escape");
  await app.waitFor("id:settings-window", { state: "gone" });
  await app.keyboard.press("m");
  await app.waitUntil(() => app.value("id:composer-input") === "m");
  await app.clear("id:composer-input");

  await app.keyboard.press("mod+k");
  await app.waitFor("id:command-palette");
  await app.type("id:command-palette", "settings");
  await app.keyboard.press("enter");
  await app.waitFor("id:settings-window");
  expect(app.shows("id:settings-page-general")).toBe(true);
  await app.keyboard.press("escape");
  await app.waitFor("id:settings-window", { state: "gone" });
  await app.keyboard.press("n");
  await app.waitUntil(() => app.value("id:composer-input") === "n");
  await app.clear("id:composer-input");

  await app.keyboard.press("mod+i");
  await app.waitFor("id:session-info-panel");
  await app.keyboard.press("escape");
  await app.waitFor("id:session-info-panel", { state: "gone" });
  await app.keyboard.press("i");
  await app.waitUntil(() => app.value("id:composer-input") === "i");
});

test("workspace wires read-only skills and the branch selector subset", async () => {
  const currentProject: ProjectRow = {
    cwd: "/work/current",
    name: "current",
    root: "/work/current",
    branch: "main",
    trusted: true,
    exists: true,
    sessions: [sessions[0]],
  };
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [sessions[0]],
      totalSessions: 1,
      activeId: sessions[0].id,
      title: sessions[0].title,
      cwd: "/work/current",
      projectRoot: "/work/current",
      trusted: true,
      currentProject,
      projects: [currentProject],
      projectCatalog: [currentProject],
      skills: [
        {
          name: "deploy",
          description: "Project deploy checklist",
          path: "/work/current/.dot-code/skills/deploy/SKILL.md",
          scope: "project",
          modelInvocation: true,
        },
      ],
      git: {
        ...EMPTY_SNAPSHOT.git,
        available: true,
        isRepo: true,
        root: "/work/current",
        branch: "main",
        ahead: 2,
        behind: 1,
        dirty: true,
        stagedCount: 1,
      },
      worktrees: {
        ...EMPTY_SNAPSHOT.worktrees,
        available: false,
        reason: "worktree fixture disabled",
      },
    }),
  });

  await app.waitFor("id:workspace-branch-bar");
  expect(containsText(app, "↑2")).toBe(true);
  expect(containsText(app, "↓1")).toBe(true);
  expect(containsText(app, "[!]")).toBe(true);
  await app.press("label:当前分支 main。打开分支选择器。");
  await app.waitUntil(() =>
    containsText(app, "分支列表与切换不可用：宿主未提供分支列表或切换命令。"),
  );
  expect(
    containsText(app, "新建分支不可用：宿主未提供分支创建命令。"),
  ).toBe(true);
  expect(
    containsText(app, "新建工作树不可用：worktree fixture disabled"),
  ).toBe(true);
  await app.keyboard.press("escape");

  await app.keyboard.press("mod+,");
  await app.waitFor("id:settings-window");
  await app.press("id:settings-page-tools");
  await app.waitFor("id:integration-readonly-reason");
  expect(containsText(app, "deploy")).toBe(true);
  expect(containsText(app, "项目技能")).toBe(true);
  expect(containsText(app, "开关已置灰：当前为只读。")).toBe(true);
  expect(containsText(app, "MCP 不可用：宿主未提供 MCP 命令。")).toBe(true);
});

test("glyph tool call parts expose status, changes, diff entry, and full output", async () => {
  const patch = [
    "diff --git a/src/app.ts b/src/app.ts",
    "index 1111111..2222222 100644",
    "--- a/src/app.ts",
    "+++ b/src/app.ts",
    "@@ -1,3 +1,5 @@",
    " export function run() {",
    "-  return false;",
    "+  return true;",
    "+  const ready = true;",
    "+  return ready;",
    " }",
    "",
  ].join("\n");
  const files: EventRow["files"] = Array.from({ length: 10 }, (_, index) => ({
    path: `src/module-${index + 1}.ts`,
    status: (index % 3 === 0 ? "added" : index % 3 === 1 ? "modified" : "deleted") as
      | "added"
      | "modified"
      | "deleted",
    added: index + 1,
    removed: index,
    binary: false,
  }));
  const preview = [
    "line 1",
    "line 2",
    "line 3",
    "line 4",
    "line 5",
    "flat line",
    "    four spaces",
    "\ttabbed line",
  ].join("\n");
  const full = `${preview}\nFULL OUTPUT END`;
  const toolOutputPath = "/tmp/dot-code/session/outputs/tool-glyph.txt";
  const okTool = event("tool", {
    callId: "call-ok",
    command: "cargo test --workspace",
    description: "Run the workspace test suite",
    status: "ok",
    exitCode: 0,
    durationMs: 1240,
    outputPath: toolOutputPath,
    outputPreview: preview,
    step: 1,
    patchPath: "/tmp/dot-code/session/changes/0001.patch",
    files,
  });
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: sessions[0].title,
      cwd: "/work/current",
      trusted: true,
      events: [
        event("user", { text: "Run everything" }),
        event("tool", {
          callId: "call-error",
          command: "false",
          status: "error",
          exitCode: 2,
          durationMs: 2100,
          outputPreview: "command failed",
        }),
        event("tool", {
          callId: "call-cancelled",
          command: "sleep 99",
          status: "cancelled",
          exitCode: null,
          durationMs: 840,
          outputPreview: "partial",
        }),
        event("tool", {
          callId: "call-running",
          command: "cargo build",
          running: true,
        }),
        okTool,
      ],
    }),
    outputs: { [toolOutputPath]: full },
    patches: { [`${sessions[0].id}:1`]: patch },
  });

  await app.waitFor("id:tool-call");
  expect(app.shows("id:tool-header")).toBe(true);
  expect(app.shows("id:tool-command")).toBe(true);
  expect(app.shows("id:tool-changes")).toBe(true);
  expect(app.shows("id:tool-output")).toBe(true);
  const hasToolStatus = (word: string, marker: string) =>
    app.texts().some((text) => text === word || text.includes(`${marker} ${word}`));
  expect(hasToolStatus("OK", "[OK]")).toBe(true);
  expect(hasToolStatus("ERROR", "[ERR]")).toBe(true);
  expect(hasToolStatus("CANCELLED", "[-]")).toBe(true);
  expect(hasToolStatus("RUNNING", "[~]")).toBe(true);
  expect(containsText(app, "1.2s")).toBe(true);
  expect(containsText(app, "exit 0")).toBe(true);
  expect(containsText(app, "Run the workspace test suite")).toBe(true);
  expect(containsText(app, "cargo test --workspace")).toBe(true);
  expect(app.spanStyle("text:cargo test --workspace").color).not.toBe(
    app.spanStyle("text:Run the workspace test suite").color,
  );
  expect(containsText(app, "… 2 earlier lines")).toBe(true);
  expect(containsText(app, "    tabbed line")).toBe(true);
  expect(containsText(app, "    four spaces")).toBe(true);

  if (app.shows("id:terminal-shell")) {
    const rows = await tuiRows(app);
    const descriptionRow = rows.findIndex((row) =>
      row.includes("Run the workspace test suite"),
    );
    const commandRow = rows.findIndex((row) => row.includes("$ cargo test --workspace"));
    expect(descriptionRow).toBeGreaterThanOrEqual(0);
    expect(commandRow).toBeGreaterThan(descriptionRow);
    const tabbed = rows.find((row) => row.includes("tabbed line"));
    const flat = rows.find((row) => row.includes("flat line"));
    expect(tabbed).toBeDefined();
    expect(flat).toBeDefined();
    expect(tabbed!.indexOf("tabbed line")).toBeGreaterThanOrEqual(
      flat!.indexOf("flat line") + 4,
    );
  }

  expect(containsText(app, "src/module-8.ts")).toBe(true);
  expect(containsText(app, "src/module-9.ts")).toBe(false);
  await app.press("label:Show all 10 files");
  await app.waitUntil(() => containsText(app, "src/module-10.ts"));
  expect(app.shows("label:Show fewer files")).toBe(true);

  await app.press("label:Show diff");
  await app.waitFor("id:diff-view");
  await app.waitUntil(() => containsText(app, "DIFF LOADED ·"));
  expect(app.shows("id:diff-section")).toBe(true);

  await app.press("label:Show full output");
  await app.waitUntil(() => containsText(app, "FULL OUTPUT END"));
  expect(app.shows("label:Collapse output")).toBe(true);
  expect(app.shows("label:Load more output")).toBe(false);
  await app.press("label:Open file");
  await app.waitFor("OPENED OUTPUT FILE");
});

test("glyph code text preserves context indentation in the dialog viewer", async () => {
  const contextText = JSON.stringify(
    {
      items: [{ role: "user", content: "hello from context" }],
    },
    null,
    2,
  );
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: sessions[0].title,
      cwd: "/work/current",
      trusted: true,
      events: [event("assistant", { text: "Context ready" })],
    }),
    contexts: { [sessions[0].id]: contextText },
  });

  await app.press("label:Session info");
  await app.waitFor("id:session-info-panel");
  const panel = app.layout("id:session-info-panel");
  expect(panel).not.toBeNull();
  expect(panel!.height).toBeGreaterThan(0);
  expect(panel!.height).toBeLessThanOrEqual(480);

  await app.press("label:查看 context 文件");
  await app.waitFor("id:context-text");
  expect(containsText(app, '  "items": [')).toBe(true);
  expect(containsText(app, '      "role": "user"')).toBe(true);
  expect(app.shows("label:Save context")).toBe(false);

  if (app.shows("id:terminal-shell")) {
    const rows = await tuiRows(app);
    const items = rows.find((row) => row.includes('"items"'));
    const role = rows.find((row) => row.includes('"role"'));
    expect(items).toBeDefined();
    expect(role).toBeDefined();
    expect(role!.indexOf('"role"')).toBeGreaterThanOrEqual(items!.indexOf('"items"') + 4);
  }
});

test("glyph items and buttons drive project, session, connection, and model selection", async () => {
  const alphaA = session("alpha-a", "Alpha A", false, "test-model", "idle", {
    cwd: "/work/alpha",
    branch: "feature/alpha",
  });
  const alphaB = session("alpha-b", "Alpha B", false, "test-model", "idle", {
    cwd: "/work/alpha",
    branch: "feature/alpha",
  });
  const betaA = session("beta-a", "Beta A", false, "test-model", "idle", {
    cwd: "/work/beta",
    branch: "release/beta",
  });
  const alphaProject: ProjectRow = {
    cwd: "/work/alpha",
    name: "a-very-long-project-name-that-truncates-in-the-rail",
    root: "/work/alpha",
    branch: "feature/alpha",
    trusted: true,
    exists: true,
    sessions: [alphaA, alphaB],
  };
  const betaProject: ProjectRow = {
    cwd: "/work/beta",
    name: "beta",
    root: "/work/beta",
    branch: "release/beta",
    trusted: true,
    exists: true,
    sessions: [betaA],
  };
  const profiles = [
    profile("alpha", "Alpha", {
      builtIn: false,
      saved: true,
      default: true,
      model: "alpha-a",
      defaultModel: null,
      credential: "saved ALPHA_API_KEY",
      credentialKind: "saved",
      credentialReady: true,
      guidance: null,
    }),
    profile("beta", "Beta", {
      builtIn: false,
      saved: true,
      default: false,
      model: "beta-a",
      defaultModel: null,
      credential: "saved BETA_API_KEY",
      credentialKind: "saved",
      credentialReady: true,
      guidance: null,
    }),
  ];
  const eventsBySession = {
    [alphaA.id]: [event("assistant", { text: "ALPHA A EVENT" })],
    [alphaB.id]: [event("assistant", { text: "ALPHA B EVENT" })],
    [betaA.id]: [event("assistant", { text: "BETA A EVENT" })],
  };
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [alphaA, alphaB, betaA],
      totalSessions: 3,
      activeId: alphaA.id,
      title: alphaA.title,
      model: "alpha-a",
      connection: "alpha",
      cwd: alphaA.cwd,
      projectRoot: alphaA.cwd,
      trusted: true,
      recentDirs: [alphaA.cwd, betaA.cwd],
      currentProject: alphaProject,
      projects: [alphaProject, betaProject],
      projectCatalog: [alphaProject, betaProject],
      profiles,
      events: eventsBySession[alphaA.id],
    }),
    eventsBySession,
    directories: {
      "/work/alpha": { exists: true, trusted: true, root: "/work/alpha", branch: "feature/alpha" },
      "/work/beta": { exists: true, trusted: true, root: "/work/beta", branch: "release/beta" },
    },
    modelCatalog: {
      alpha: [{ id: "alpha-a" }, { id: "alpha-b" }],
      beta: [{ id: "beta-a" }, { id: "beta-b" }],
    },
  });

  await app.waitFor("ALPHA A EVENT");
  expect(app.accessibility("id:project-header-0")?.selected).toBe(true);
  expect(app.accessibility("id:project-header-1")?.selected).toBeFalsy();
  expect(app.accessibility(`id:session-row-${alphaA.id}`)?.selected).toBe(true);
  const rail = app.layout("id:session-rail");
  const projectName = app.layout("id:project-name-0");
  expect(rail).not.toBeNull();
  expect(projectName).not.toBeNull();
  expect(projectName!.width).toBeLessThan(rail!.width);
  expect(projectName!.clipped).toBe(false);

  await app.press("label:Show all sessions");
  await app.waitFor("id:project-name-1");
  await app.press(`id:session-row-${alphaB.id}`);
  await app.waitFor("ALPHA B EVENT");
  expect(app.accessibility(`id:session-row-${alphaB.id}`)?.selected).toBe(true);
  expect(app.accessibility(`id:session-row-${alphaA.id}`)?.selected).toBeFalsy();

  await app.press("id:project-name-1");
  await app.waitUntil(() => containsText(app, "beta · /work/beta"));
  await app.waitFor("BETA A EVENT");
  expect(app.accessibility("id:project-header-0")?.selected).toBe(true);

  await app.press("label:Show all sessions");
  await app.waitFor("id:project-name-1");
  expect(app.accessibility("id:project-header-1")?.selected).toBe(true);
  expect(app.accessibility("id:project-header-0")?.selected).toBeFalsy();
  await app.press("label:Switch to project /work/alpha");
  await app.waitUntil(() => containsText(app, "a-very-long-project-name-that-truncates-in-the-rail · /work/alpha"));
  await app.waitFor("ALPHA A EVENT");

  await app.press("id:status-model");
  await app.waitFor("Model and connections");
  expect(app.accessibility("id:profile-alpha")?.selected).toBe(true);
  await app.press("label:Select connection Beta");
  await app.waitUntil(() => app.accessibility("id:profile-beta")?.selected === true);
  expect(app.accessibility("id:profile-alpha")?.selected).toBeFalsy();
  await app.waitFor("id:model-beta-beta-a");
  await app.press("label:Select model beta-a");
  await app.waitUntil(() =>
    containsText(app, "Model set to beta-a for this session on beta."),
  );
  expect(app.accessibility("id:model-beta-beta-a")?.selected).toBe(true);
  expect(app.accessibility("id:model-beta-beta-b")?.selected).toBeFalsy();
  await app.press("label:Set Beta as default connection");
  await app.waitUntil(() => containsText(app, "Default connection set to beta."));
  expect(app.shows("label:Set Alpha as default connection")).toBe(true);
  expect(app.accessibility("id:profile-beta")?.selected).toBe(true);
  expect(app.accessibility("id:profile-alpha")?.selected).toBeFalsy();
  expect(app.accessibility("id:model-beta-beta-a")?.selected).toBe(true);
  await app.keyboard.press("escape");
  await app.waitFor("Model and connections", { state: "gone" });

  await app.press("label:Rename session");
  await app.waitFor("id:rename-panel");
  expect(app.layout("id:rename-panel")!.height).toBeGreaterThan(0);
  await app.press("label:Cancel rename");
  await app.waitFor("id:rename-panel", { state: "gone" });

  await app.press("label:Delete session");
  await app.waitFor("id:delete-panel");
  expect(app.layout("id:delete-panel")!.height).toBeGreaterThan(0);
  await app.press("label:Cancel delete");
  await app.waitFor("id:delete-panel", { state: "gone" });
});

test("glyph dialogs, alerts, rules, and badge dots stay usable", async () => {
  const profiles = [
    profile("chatgpt", "ChatGPT", {
      oauth: true,
      oauthAccount: null,
      oauthExpiresAt: null,
      credential: "oauth (missing)",
      credentialKind: "missing",
      credentialReady: false,
      apiKeyEnv: null,
      apiBase: "https://api.openai.com/v1",
      model: "gpt-chat",
      defaultModel: null,
      guidance: "Sign in with ChatGPT to connect chatgpt.",
    }),
    profile("local", "Local", {
      default: true,
      model: "local-a",
      defaultModel: null,
      credential: "saved LOCAL_API_KEY",
      credentialKind: "saved",
      credentialReady: true,
      guidance: "Missing LOCAL_API_KEY. Export LOCAL_API_KEY or save a key for local.",
    }),
  ];
  const untrustedProject: ProjectRow = {
    cwd: "/work/untrusted",
    name: "untrusted",
    root: "/work/untrusted",
    branch: "",
    trusted: false,
    exists: true,
    sessions: [],
  };
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: sessions[0].title,
      model: "local-a",
      connection: "local",
      cwd: "/work/current",
      projectRoot: "/work/current",
      trusted: true,
      recentDirs: ["/work/current", "/work/untrusted"],
      projects: [untrustedProject],
      projectCatalog: [untrustedProject],
      profiles,
      events: [event("cancelled", { text: "" })],
    }),
    directories: {
      "/work/current": { exists: true, trusted: true, root: "/work/current", branch: "" },
      "/work/untrusted": { exists: true, trusted: false, root: "/work/untrusted", branch: "" },
    },
    modelCatalog: { local: [{ id: "local-a" }], chatgpt: [{ id: "gpt-chat" }] },
  });

  await app.waitFor("id:cancelled-divider");
  await app.press("label:Show all sessions");
  await app.waitFor("label:Trust project and continue");
  expect(containsText(app, "[ TURN CANCELLED ]")).toBe(true);
  if (app.shows("id:terminal-shell")) {
    const rows = await tuiRows(app);
    const divider = rows.find((row) => row.includes("TURN CANCELLED"));
    expect(divider).toBeDefined();
    const label = divider!.indexOf("TURN CANCELLED");
    expect(divider!.indexOf("─")).toBeGreaterThanOrEqual(0);
    expect(divider!.indexOf("─")).toBeLessThan(label);
    expect(divider!.lastIndexOf("─")).toBeGreaterThan(label);
    expect(rows.some((row) => row.includes("Trust untrusted?"))).toBe(true);
  }

  await app.press("id:status-model");
  await app.waitFor("id:model-panel");
  expect(app.layout("id:model-panel")!.height).toBeGreaterThan(0);
  expect(app.layout("id:model-panel")!.height).toBeLessThanOrEqual(480);
  expect(app.shows("label:Refresh credential status")).toBe(true);
  await app.press("label:Refresh credential status");
  expect(app.shows("id:model-panel")).toBe(true);

  await app.press("label:Select connection Local");
  await app.waitFor("id:model-local-local-a");
  await app.press("label:Select connection ChatGPT");
  await app.waitFor("label:Sign in from credential alert");
  await app.press("label:Sign in from credential alert");
  await app.waitFor("label:Authorization URL");
  await app.keyboard.press("escape");
  await app.waitFor("id:model-panel", { state: "gone" });

  await app.press("label:Session info");
  await app.waitFor("id:session-info-panel");
  expect(app.layout("id:session-info-panel")!.height).toBeGreaterThan(0);
  await app.keyboard.press("escape");
  await app.waitFor("id:session-info-panel", { state: "gone" });

  await app.press("label:Add or switch project");
  await app.waitFor("id:project-panel");
  expect(app.layout("id:project-panel")!.height).toBeGreaterThan(0);
  await app.keyboard.press("escape");
  await app.waitFor("id:project-panel", { state: "gone" });

  await app.press("label:Delete session");
  await app.waitFor("id:delete-panel");
  expect(containsText(app, "Moves the session directory to host trash.")).toBe(true);
  await app.press("label:Cancel delete");
});

test("glyph message scroller stays following while tool output and diff expand", async () => {
  const history: EventRow[] = [];
  for (let index = 1; index <= 10; index += 1) {
    history.push(
      event("user", { text: `Question ${index}\n${"context ".repeat(10)}` }),
      event("assistant", { text: `Answer ${index}\n${"details ".repeat(12)}` }),
    );
  }
  const deepOutputPath = "/tmp/dot-code/session/outputs/bash-scroll.txt";
  const deepPreview = [
    "    indented line",
    "flat line",
    ...Array.from({ length: 12 }, (_, index) => `preview ${index + 4}`),
  ].join("\n");
  const deepFull = [
    deepPreview,
    ...Array.from({ length: 40 }, (_, index) => `chunk line ${index + 1}`),
    "FULL OUTPUT END",
  ].join("\n");
  const patch = [
    "diff --git a/src/scroll.ts b/src/scroll.ts",
    "index 1111111..2222222 100644",
    "--- a/src/scroll.ts",
    "+++ b/src/scroll.ts",
    "@@ -1,2 +1,3 @@",
    " export const scroll = true;",
    "+export const follow = true;",
    " ",
  ].join("\n");
  const scrollTool = event("tool", {
    callId: "call-scroll",
    command: "cargo test --workspace",
    status: "ok",
    exitCode: 0,
    durationMs: 640,
    outputPath: deepOutputPath,
    outputPreview: deepPreview,
    step: 1,
    patchPath: "/tmp/dot-code/session/changes/0001.patch",
    files: [{ path: "src/scroll.ts", status: "modified", added: 1, removed: 0, binary: false }],
  });
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: sessions[0].title,
      cwd: "/work/current",
      trusted: true,
      events: [...history, scrollTool],
    }),
    outputs: { [deepOutputPath]: deepFull },
    outputChunkSize: 180,
    patches: { [`${sessions[0].id}:1`]: patch },
  });

  const lastEventVisible = () => {
    const list = app.layout("id:transcript-list");
    const row = app.layout("id:last-event");
    if (!list || !row) {
      return false;
    }
    const bottom = row.y + row.height;
    return bottom > list.y && bottom <= list.y + list.height + 1;
  };

  await app.waitFor("id:tool-call");
  expect(app.texts()).toContain("FOLLOWING");
  expect(lastEventVisible()).toBe(true);

  await app.press("label:Show diff");
  await app.waitFor("id:diff-view");
  await app.waitUntil(() => containsText(app, "DIFF LOADED ·"));
  expect(app.texts()).toContain("FOLLOWING");
  expect(app.texts()).not.toContain("PAUSED");

  await app.press("label:Show full output");
  await app.waitFor("label:Load more output");
  for (let index = 0; index < 20 && app.shows("label:Load more output"); index += 1) {
    await app.press("label:Load more output");
  }
  await app.waitUntil(() => containsText(app, "FULL OUTPUT END"));
  expect(app.texts()).toContain("FOLLOWING");
  expect(lastEventVisible()).toBe(true);

  await app.scroll("label:Conversation", -500);
  await app.waitFor("PAUSED");
  await app.waitFor("label:Scroll to latest");
  await app.press("label:Scroll to latest");
  await app.waitFor("FOLLOWING");
  await app.waitFor("label:Scroll to latest", { state: "gone" });
  expect(lastEventVisible()).toBe(true);
});

test("glyph spinner announces spoken labels without drawing them", async () => {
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
  await app.waitFor("label:CANCEL");
  expect(app.accessibility("role:progressbar[Running]")?.label).toBe("Running");
  expect(app.accessibility("role:progressbar[Streaming]")?.label).toBe("Streaming");
  expect(app.texts()).not.toContain("Running");
  expect(app.texts()).not.toContain("Streaming");
  expect(app.texts()).toContain("STREAMING");
});

test("glyph dialog bodies size naturally within their semantic caps", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: sessions[0].title,
      cwd: "/work/current",
      projectRoot: "/work/current",
      trusted: true,
    }),
  });
  await app.waitFor("id:session-rail");

  await app.press("label:Rename session");
  await app.waitFor("id:rename-panel");
  const rename = app.layout("id:rename-panel");
  expect(rename).not.toBeNull();
  expect(rename!.height).toBeGreaterThan(0);
  expect(rename!.height).toBeLessThan(160);
  await app.press("label:Cancel rename");
  await app.waitFor("id:rename-panel", { state: "gone" });

  await app.press("label:Add or switch project");
  await app.waitFor("id:project-panel");
  const project = app.layout("id:project-panel");
  expect(project).not.toBeNull();
  expect(project!.height).toBeGreaterThan(0);
  expect(project!.height).toBeLessThanOrEqual(320);
  await app.keyboard.press("escape");
  await app.waitFor("id:project-panel", { state: "gone" });

  await app.press("id:status-model");
  await app.waitFor("id:model-panel");
  const model = app.layout("id:model-panel");
  expect(model).not.toBeNull();
  expect(model!.height).toBeGreaterThan(0);
  expect(model!.height).toBeLessThanOrEqual(480);
  expect(app.shows("CLOSE")).toBe(true);
});

test("sending while paused resumes following and reveals the new message", async () => {
  const history: EventRow[] = [];
  for (let index = 1; index <= 10; index += 1) {
    history.push(
      event("user", { text: `Paused question ${index}\n${"context ".repeat(10)}` }),
      event("assistant", { text: `Paused answer ${index}\n${"details ".repeat(10)}` }),
    );
  }
  const active = session("paused-session", "Paused chat");
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [active],
      totalSessions: 1,
      activeId: active.id,
      title: active.title,
      cwd: "/work/current",
      trusted: true,
      events: history,
    }),
  });
  const lastEventVisible = () => {
    const list = app.layout("id:transcript-list");
    const row = app.layout("id:last-event");
    if (!list || !row || row.clipped) {
      return false;
    }
    return row.y + row.height > list.y && row.y < list.y + list.height;
  };
  await app.waitUntil(() => containsText(app, "Paused answer 10"));
  await app.waitUntil(() => lastEventVisible());

  await app.scroll("label:Conversation", -600);
  await app.waitFor("PAUSED");
  expect(lastEventVisible()).toBe(false);

  await app.type("id:composer-input", "Follow this");
  await app.keyboard.press("enter");
  await app.waitFor("FOLLOWING");
  await app.waitFor("label:Scroll to latest", { state: "gone" });
  await app.waitUntil(() => containsText(app, "ECHO Follow this"));
  await app.waitUntil(() => lastEventVisible());
});

test("missing projects explain why their actions are unavailable", async () => {
  const missing = "/work/missing";
  const missingProject: ProjectRow = {
    cwd: missing,
    name: "missing",
    root: missing,
    branch: "",
    trusted: false,
    exists: false,
    sessions: [],
  };
  const app = await openHarness({
    snapshot: snapshot({
      cwd: missing,
      currentProject: missingProject,
      projects: [missingProject],
      projectCatalog: [missingProject],
      recentDirs: [missing],
    }),
    directories: { [missing]: { exists: false } },
  });
  await app.waitFor("id:project-header-0");
  expect(app.texts()).toContain("MISSING");
  expect(containsText(app, "UNTRUSTED")).toBe(false);
  expect(app.shows(`label:Trust project ${missing}`)).toBe(false);
  expect(app.enabled(`label:Switch to project ${missing}`)).toBe(false);
  expect(app.enabled(`label:New chat in ${missing}`)).toBe(false);
  expect(app.enabled(`label:Remove recent project ${missing}`)).toBe(true);
});

test("project action failures surface a dismissible error banner", async () => {
  const alpha = session("alpha", "Alpha", false, "test-model", "idle", {
    cwd: "/work/alpha",
    branch: "main",
  });
  const beta = session("beta", "Beta", false, "test-model", "idle", {
    cwd: "/work/beta",
    branch: "main",
  });
  const alphaProject: ProjectRow = {
    cwd: "/work/alpha",
    name: "alpha",
    root: "/work/alpha",
    branch: "main",
    trusted: false,
    exists: true,
    sessions: [alpha],
  };
  const betaProject: ProjectRow = {
    cwd: "/work/beta",
    name: "beta",
    root: "/work/beta",
    branch: "main",
    trusted: true,
    exists: true,
    sessions: [beta],
  };
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [alpha, beta],
      totalSessions: 2,
      activeId: alpha.id,
      title: alpha.title,
      cwd: "/work/alpha",
      projectRoot: "/work/alpha",
      trusted: false,
      allSessions: true,
      recentDirs: ["/work/alpha", "/work/beta"],
      currentProject: alphaProject,
      projects: [alphaProject, betaProject],
      projectCatalog: [alphaProject, betaProject],
      events: [event("assistant", { text: "Alpha ready" })],
    }),
    directories: {
      "/work/alpha": { exists: true, trusted: false, root: "/work/alpha", branch: "main" },
      "/work/beta": { exists: true, trusted: true, root: "/work/beta", branch: "main" },
    },
    actionErrors: {
      selectProject: "cannot switch projects: host busy",
      trustProject: "could not save trust for /work/alpha",
    },
  });
  await app.waitFor("Alpha ready");
  await app.press("label:Switch to project /work/beta");
  await app.waitFor("id:action-error");
  expect(containsText(app, "cannot switch projects: host busy")).toBe(true);
  expect(containsText(app, "ACTION FAILED")).toBe(true);
  expect(app.shows("id:transcript-list")).toBe(true);
  await app.press("label:Dismiss action error");
  await app.waitFor("id:action-error", { state: "gone" });

  await app.press("label:Trust project and continue");
  await app.waitFor("id:action-error");
  expect(containsText(app, "could not save trust for /work/alpha")).toBe(true);
  await app.waitFor("TRUST UPDATE FAILED");
  await app.press("label:Dismiss action error");
  await app.waitFor("id:action-error", { state: "gone" });
});

test("rename and delete failures stay visible inside their dialogs", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: sessions[0].title,
      cwd: "/work/current",
      trusted: true,
    }),
    actionErrors: {
      renameSession: "rename rejected by host",
      deleteSession: "delete rejected by host",
    },
  });
  await app.press("label:Rename session");
  await app.waitFor("text:Rename session");
  await app.clear("id:rename-input");
  await app.keyboard.press("enter");
  await app.waitFor("id:rename-error");
  expect(containsText(app, "Session title is required.")).toBe(true);
  await app.type("id:rename-input", "New title");
  await app.press("label:Save session title");
  await app.waitUntil(() => containsText(app, "Could not rename this session."));
  expect(app.shows("id:rename-input")).toBe(true);
  await app.press("label:Cancel rename");
  await app.waitFor("id:rename-panel", { state: "gone" });

  await app.press("label:Delete session");
  await app.waitFor("id:delete-panel");
  await app.press("label:Confirm delete session");
  await app.waitFor("id:delete-error");
  expect(containsText(app, "Could not delete this session.")).toBe(true);
  expect(app.shows(`id:session-row-${sessions[0].id}`)).toBe(true);
  await app.press("label:Cancel delete");
  await app.waitFor("id:delete-panel", { state: "gone" });
});

test("context load failures can be retried in place", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: sessions[0].title,
      cwd: "/work/current",
      trusted: true,
    }),
    contexts: { [sessions[0].id]: '{"items":[]}' },
    contextFailures: 1,
  });
  await app.press("label:Session info");
  await app.waitFor("id:session-info-panel");
  await app.press("label:查看 context 文件");
  await app.waitFor("label:Retry context load");
  expect(containsText(app, "context temporarily unavailable")).toBe(true);
  await app.press("label:Retry context load");
  await app.waitFor("id:context-text");
  expect(containsText(app, '"items"')).toBe(true);
  await app.waitFor("label:Retry context load", { state: "gone" });
});

test("attached images can be added, removed, sent, and shown in the transcript", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: 1,
      activeId: sessions[0].id,
      title: sessions[0].title,
      cwd: "/work/current",
      projectRoot: "/work/current",
      trusted: true,
    }),
    pickedImages: ["/work/current/shot.png", "/work/current/photo.jpg"],
    images: {
      "/work/current/shot.png": {
        name: "shot.png",
        mime: "image/png",
        bytes: 2048,
        originalBytes: 2048,
      },
      "/work/current/photo.jpg": {
        name: "photo.jpg",
        mime: "image/jpeg",
        bytes: 120000,
        originalBytes: 2400000,
        resized: true,
      },
    },
  });
  await app.waitFor("id:composer");
  const terminal = app.shows("id:terminal-shell");
  await app.press("label:Attach image");
  await app.waitFor("id:attach-path");
  expect(app.shows("label:Choose images with system picker")).toBe(!terminal);
  if (terminal) {
    await app.type("id:attach-path", "/work/current/shot.png");
    await app.press("label:Add image path");
    await app.waitUntil(() => containsText(app, "1 / 8 ATTACHED"));
    await app.clear("id:attach-path");
    await app.type("id:attach-path", "/work/current/photo.jpg");
    await app.press("label:Add image path");
  } else {
    await app.press("label:Choose images with system picker");
  }
  await app.waitUntil(() => containsText(app, "2 / 8 ATTACHED"));
  await app.clear("id:attach-path");
  await app.type("id:attach-path", "/work/current/notes.txt");
  await app.press("label:Add image path");
  await app.waitUntil(() => containsText(app, "not a supported"));
  await app.clear("id:attach-path");
  await app.type("id:attach-path", "/work/current/shot.png");
  await app.press("label:Add image path");
  await app.waitUntil(() => containsText(app, "already attached"));
  await app.press("label:Done attaching images");
  await app.waitFor("id:attach-path", { state: "gone" });
  expect(containsText(app, "shot.png")).toBe(true);
  expect(containsText(app, "photo.jpg")).toBe(true);
  expect(containsText(app, "resized")).toBe(true);
  await app.press("label:Remove image shot.png");
  await app.waitUntil(() => !containsText(app, "shot.png"));
  await app.press("label:Attach image");
  await app.waitFor("id:attach-path");
  await app.type("id:attach-path", "/work/current/shot.png");
  await app.press("label:Add image path");
  await app.waitUntil(() => containsText(app, "2 / 8 ATTACHED"));
  await app.press("label:Done attaching images");
  await app.waitFor("id:attach-path", { state: "gone" });
  await app.type("id:composer-input", "describe these");
  await app.keyboard.press("enter");
  await app.waitUntil(() => containsText(app, "ECHO describe these"));
  await app.waitFor("id:user-images");
  const texts = app.texts().join("\n");
  expect(texts).toContain("describe these");
  expect(texts).toContain("shot.png");
  expect(texts).toContain("photo.jpg");
  expect(texts).toContain("attached");
  expect(texts).toContain("resized");
  expect(app.value("id:composer-input")).toBe("");
  expect(app.shows("id:composer-images")).toBe(false);
});

test("transcript shows recorded image attachment status", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: 1,
      activeId: sessions[0].id,
      title: sessions[0].title,
      events: [
        event("user", {
          text: "inspect the screenshots",
          images: [
            {
              name: "diagram.png",
              mime: "image/png",
              bytes: 12345,
              originalBytes: 12345,
              resized: false,
            },
            {
              name: "photo.jpg",
              mime: "image/jpeg",
              bytes: 120000,
              originalBytes: 2400000,
              resized: true,
            },
          ],
        }),
        event("assistant", { text: "I see both images." }),
      ],
    }),
  });
  await app.waitFor("id:user-images");
  const texts = app.texts().join("\n");
  expect(texts).toContain("diagram.png");
  expect(texts).toContain("12 KB");
  expect(texts).toContain("2.4 MB -> 120 KB");
  expect(texts).toContain("resized");
  expect(texts).toContain("attached");
});

test("pending approvals hold the composer in WAITING until resolved", async () => {
  const approvalSession = session("approval-session", "Approval");
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [approvalSession],
      totalSessions: 1,
      activeId: approvalSession.id,
      title: approvalSession.title,
      status: "waiting",
      running: true,
      busy: true,
      approvals: [
        {
          request: {
            id: "approval-1",
            kind: "command",
            title: "Allow this command?",
            body: "The command removes the marker file.",
            tool: "bash",
            command: "rm -f marker.txt",
            paths: ["marker.txt"],
            preview: "$ rm -f marker.txt",
            risk: "high",
            riskLabel: "destructive",
            defaultOptionId: "deny",
            options: [
              {
                id: "once",
                label: "Allow once",
                action: "allow_once",
                disabled: false,
                reason: null,
              },
              {
                id: "session",
                label: "Allow for session",
                action: "allow_session",
                disabled: false,
                reason: null,
              },
              {
                id: "deny",
                label: "Deny",
                action: "deny",
                disabled: false,
                reason: null,
              },
            ],
            note: null,
            expiresAt: null,
          },
          resolution: null,
        },
        {
          request: {
            id: "approval-2",
            kind: "file_write",
            title: "Allow the second command?",
            body: "The next command writes the release marker.",
            tool: "bash",
            command: "touch released.txt",
            paths: ["released.txt"],
            preview: "$ touch released.txt",
            risk: "medium",
            riskLabel: "writes a file",
            defaultOptionId: "deny",
            options: [
              {
                id: "once",
                label: "Allow once",
                action: "allow_once",
                disabled: false,
                reason: null,
              },
              {
                id: "deny",
                label: "Deny",
                action: "deny",
                disabled: false,
                reason: null,
              },
            ],
            note: null,
            expiresAt: null,
          },
          resolution: null,
        },
      ],
    }),
  });
  await app.waitFor("id:interaction-gate");
  expect(containsText(app, "WAITING")).toBe(true);
  expect(containsText(app, "Allow this command?")).toBe(true);
  expect(containsText(app, "待你处理 · 1 of 2")).toBe(true);
  await app.press("label:Allow once");
  await app.waitUntil(() => !containsText(app, "待你处理 · 1 of 2"));
  expect(containsText(app, "Allow the second command?")).toBe(true);
  expect(containsText(app, "Allow this command?")).toBe(false);
  await app.press("label:Allow once");
  await app.waitFor("id:interaction-gate", { state: "gone" });
  await app.waitUntil(() => containsText(app, "RUNNING"));
});

test("running turn stats advance without a host elapsed value", async () => {
  const statsSession = session("stats-session", "Stats", true, "test-model", "running");
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [statsSession],
      totalSessions: 1,
      activeId: statsSession.id,
      title: statsSession.title,
      status: "running",
      running: true,
      busy: true,
      turnStats: {
        available: true,
        reason: null,
        state: "running",
        elapsedMs: null,
        steps: null,
        failedSteps: 0,
        inputTokens: null,
        outputTokens: null,
        cacheHitPercent: null,
        costUsd: null,
        testsPassed: null,
        testsFailed: null,
        toolCalls: 2,
        hasData: true,
      },
    }),
  });
  await app.waitFor("id:turn-stats-row");
  expect(containsText(app, "Running for")).toBe(true);
  await app.waitUntil(
    () =>
      app.texts().some((text) => {
        const match = /^([0-9]+(?:\.[0-9])?)s$/.exec(text);
        return match !== null && Number(match[1]) > 0;
      }),
    { timeout: 2000 },
  );
});

test("checkpoint discard previews before reverting the whole step", async () => {
  const checkpointSession = session("checkpoint-session", "Checkpoint");
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [checkpointSession],
      totalSessions: 1,
      activeId: checkpointSession.id,
      title: checkpointSession.title,
      events: [event("assistant", { text: "Done." })],
      checkpoints: [
        {
          id: "cp-1",
          turn: 1,
          title: "Notes",
          createdAt: "2026-12-20T09:00:00Z",
          turnStatus: "completed",
          steps: [
            {
              step: 1,
              callId: "call-1",
              patchPath: "/tmp/dot-code/changes/0001.patch",
            },
          ],
          files: [
            {
              step: 1,
              path: "notes.txt",
              status: "modified",
              added: 2,
              removed: 0,
              binary: false,
            },
          ],
          fileCount: 1,
          contextAvailable: true,
          reverted: false,
          current: true,
        },
      ],
    }),
    reverts: {
      [`${checkpointSession.id}:1`]: {
        sessionId: checkpointSession.id,
        step: 1,
        files: [
          {
            path: "notes.txt",
            status: "restore",
            added: 2,
            removed: 0,
            binary: false,
            detail: "The step's edits will be removed from this file.",
          },
        ],
        canRevert: true,
        overwriteCount: 0,
        reason: null,
      },
    },
  });
  await app.waitFor("id:checkpoint-strip");
  expect(containsText(app, "Checkpoint saved · 1 file")).toBe(true);
  await app.press("label:Discard");
  await app.waitFor("id:undo-preview-body");
  expect(containsText(app, "[RESTORE]")).toBe(true);
  expect(containsText(app, "This is a dry run")).toBe(true);
  expect(containsText(app, "Discarded checkpoint")).toBe(false);
  await app.press("label:Revert step");
  await app.waitFor("id:undo-preview-body", { state: "gone" });
  await app.waitUntil(() => containsText(app, "Discarded checkpoint"));
  expect(app.shows("id:checkpoint-strip")).toBe(true);
});

test("legacy snapshots default checkpoint rewind fields", () => {
  const parsed = parseSnapshot(
    JSON.stringify({
      sessions: [session("legacy-session", "Legacy")],
      events: [event("user", { text: "Legacy prompt" })],
      checkpoints: [
        {
          id: "legacy-checkpoint",
          turn: 1,
          createdAt: "not-a-date",
          turnStatus: "completed",
          steps: [],
          files: [],
          fileCount: 0,
        },
      ],
    }),
  );
  expect(parsed.checkpoints[0].title).toBe("");
  expect(parsed.checkpoints[0].reverted).toBe(false);
  expect(parsed.checkpoints[0].current).toBe(false);
  expect(parsed.checkpoints[0].contextAvailable).toBe(false);
  expect(parsed.events[0].turn).toBeNull();
});

test("checkpoint timeline previews selection and rewinds without overwrite", async () => {
  const checkpointSession = session("timeline-session", "Timeline");
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [checkpointSession],
      totalSessions: 1,
      activeId: checkpointSession.id,
      title: checkpointSession.title,
      events: [
        event("user", { text: "First prompt", turn: 1 }),
        event("assistant", { text: "First done" }),
        event("user", { text: "Second prompt", turn: 2 }),
        event("assistant", { text: "Second done" }),
      ],
      checkpoints: [
        checkpoint("cp-1", 1, { title: "First change", fileCount: 1 }),
        checkpoint("cp-2", 2, {
          title: "Second change",
          fileCount: 2,
          current: true,
        }),
      ],
    }),
    rewinds: {
      [`${checkpointSession.id}:cp-1`]: {
        preview: { canRewind: false, reason: "preview selected cp-1" },
      },
      [`${checkpointSession.id}:cp-2`]: {
        preview: { canRewind: true, overwriteCount: 0, reason: null },
      },
    },
  });

  await app.waitFor("id:checkpoint-timeline");
  expect(containsText(app, "检查点时间线")).toBe(true);
  expect(containsText(app, "First change")).toBe(true);
  await app.press("id:checkpoint-cp-1");
  await app.waitUntil(() => containsText(app, "preview selected cp-1"));
  expect(app.enabled("label:回滚到第 1 轮")).toBe(false);
  await app.press("id:checkpoint-cp-2");
  await app.waitUntil(
    () =>
      !containsText(app, "preview selected cp-1") &&
      app.enabled("label:回滚到第 2 轮"),
  );
  await app.press("label:回滚到第 2 轮");
  await app.waitFor("label:确认回滚到第 2 轮");
  await app.press("label:确认回滚到第 2 轮");
  await app.waitUntil(() => containsText(app, "已撤销"));
  expect(app.shows("id:undo-preview-body")).toBe(false);
});

test("checkpoint rewind uses the overwrite dialog and hides a reverted strip", async () => {
  const checkpointSession = session("overwrite-session", "Overwrite");
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [checkpointSession],
      totalSessions: 1,
      activeId: checkpointSession.id,
      title: checkpointSession.title,
      events: [
        event("user", { text: "Change notes", turn: 1 }),
        event("assistant", { text: "Updated notes." }),
      ],
      checkpoints: [
        checkpoint("cp-overwrite", 1, {
          title: "Change notes",
          fileCount: 1,
          current: true,
          files: [
            {
              step: 1,
              path: "notes.txt",
              status: "modified",
              added: 3,
              removed: 1,
              binary: false,
            },
          ],
        }),
      ],
    }),
    rewinds: {
      [`${checkpointSession.id}:cp-overwrite`]: {
        preview: {
          canRewind: true,
          overwriteCount: 1,
          reason: "Conflicting files need explicit overwrite confirmation.",
          files: [
            {
              path: "notes.txt",
              status: "overwrite",
              added: 3,
              removed: 1,
              binary: false,
              detail: "Newer changes overlap this checkpoint.",
            },
          ],
        },
        requireOverwrite: true,
      },
    },
  });

  await app.waitFor("id:checkpoint-strip");
  expect(containsText(app, "Change notes")).toBe(true);
  await app.press("label:回滚到第 1 轮");
  await app.waitFor("id:undo-preview-body");
  expect(containsText(app, "Rewind to turn 1?")).toBe(true);
  expect(containsText(app, "Undo step 1?")).toBe(false);
  await app.press("label:Review overwrite before undo");
  await app.waitFor("label:Confirm overwrite and revert step");
  await app.press("label:Confirm overwrite and revert step");
  await app.waitFor("id:undo-preview-body", { state: "gone" });
  await app.waitFor("id:checkpoint-strip", { state: "gone" });
  await app.waitUntil(() => containsText(app, "已撤销"));
});

test("user messages resolve rewind availability per turn", async () => {
  const rewindSession = session("rewind-reasons", "Rewind reasons");
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [rewindSession],
      totalSessions: 1,
      activeId: rewindSession.id,
      title: rewindSession.title,
      cwd: rewindSession.cwd,
      trusted: true,
      git: {
        ...EMPTY_SNAPSHOT.git,
        available: true,
        isRepo: true,
        root: rewindSession.cwd,
        branch: "main",
      },
      events: [
        event("user", { text: "Legacy prompt", turn: null }),
        event("user", { text: "Ready prompt", turn: 1 }),
        event("user", { text: "Reverted prompt", turn: 2 }),
        event("user", { text: "Ambiguous prompt", turn: 3 }),
        event("user", { text: "Missing prompt", turn: 4 }),
      ],
      checkpoints: [
        checkpoint("cp-ready", 1, { current: true }),
        checkpoint("cp-reverted", 2, { reverted: true }),
        checkpoint("cp-ambiguous-a", 3),
        checkpoint("cp-ambiguous-b", 3),
      ],
    }),
  });

  await app.waitFor("id:user-message");
  expect(app.shows("id:rewind-button")).toBe(true);
  expect(app.enabled("label:回到这条消息：Ready prompt")).toBe(true);
  expect(app.enabled("label:回到这条消息：Legacy prompt")).toBe(false);
  expect(app.enabled("label:回到这条消息：Reverted prompt")).toBe(false);
  expect(app.enabled("label:回到这条消息：Ambiguous prompt")).toBe(false);
  expect(app.enabled("label:回到这条消息：Missing prompt")).toBe(false);
  expect(containsText(app, "缺少轮次信息")).toBe(true);
  expect(containsText(app, "回退不可用 · 已撤销")).toBe(true);
  expect(containsText(app, "ambiguous_turn")).toBe(true);
  expect(containsText(app, "该轮没有已保存的检查点")).toBe(true);
});

test("per-message rewind restores the original message and does not send it", async () => {
  const rewindSession = session("rewind-success", "Rewind success");
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [rewindSession],
      totalSessions: 1,
      activeId: rewindSession.id,
      title: rewindSession.title,
      cwd: rewindSession.cwd,
      trusted: true,
      events: [
        event("user", { text: "First prompt", turn: 1 }),
        event("assistant", { text: "First reply" }),
        event("user", { text: "Second prompt", turn: 2 }),
        event("assistant", { text: "Second reply" }),
      ],
      checkpoints: [
        checkpoint("cp-first", 1),
        checkpoint("cp-second", 2, { current: true }),
      ],
    }),
    rewinds: {
      [`${rewindSession.id}:cp-first`]: {
        preview: {
          canRewind: true,
          overwriteCount: 0,
          reason: null,
          files: [
            {
              path: "notes.txt",
              status: "restore",
              added: 2,
              removed: 0,
              binary: false,
              detail: "Restore the file from before this turn.",
            },
          ],
        },
      },
    },
  });

  await app.waitFor("label:回到这条消息：First prompt");
  await app.type("id:composer-input", "existing draft");
  await app.press("label:回到这条消息：First prompt");
  await app.waitFor("id:undo-preview-body");
  expect(containsText(app, "Rewind to turn 1?")).toBe(true);
  await app.press("label:Revert step");
  await app.waitFor("id:undo-preview-body", { state: "gone" });
  await app.waitUntil(() => app.value("id:composer-input") === "First prompt");
  expect(app.shows("label:回到这条消息：First prompt")).toBe(false);
  expect(app.shows("label:回到这条消息：Second prompt")).toBe(false);
  await app.waitUntil(() => containsText(app, "已撤销"));
});

test("per-message rewind keeps the draft and shows failure errors", async () => {
  const rewindSession = session("rewind-failure", "Rewind failure");
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [rewindSession],
      totalSessions: 1,
      activeId: rewindSession.id,
      title: rewindSession.title,
      cwd: rewindSession.cwd,
      trusted: true,
      events: [
        event("user", { text: "Failed prompt", turn: 1 }),
        event("assistant", { text: "Still here" }),
      ],
      checkpoints: [
        checkpoint("cp-fail", 1, { current: true }),
      ],
    }),
    rewinds: {
      [`${rewindSession.id}:cp-fail`]: {
        preview: {
          canRewind: true,
          overwriteCount: 0,
          reason: null,
        },
        resultError: "rewind failed: conflict.txt",
      },
    },
  });

  await app.waitFor("label:回到这条消息：Failed prompt");
  await app.type("id:composer-input", "keep this draft");
  await app.press("label:回到这条消息：Failed prompt");
  await app.waitFor("id:undo-preview-body");
  await app.press("label:Revert step");
  await app.waitFor("id:action-error");
  expect(containsText(app, "rewind failed: conflict.txt")).toBe(true);
  expect(app.value("id:composer-input")).toBe("keep this draft");
  expect(app.shows("label:回到这条消息：Failed prompt")).toBe(true);
});

test("per-message rewind disables unavailable sessions and snapshots", async () => {
  const runningSession = session("rewind-running", "Running rewind", true);
  const running = await openHarness({
    snapshot: snapshot({
      sessions: [runningSession],
      totalSessions: 1,
      activeId: runningSession.id,
      title: runningSession.title,
      cwd: runningSession.cwd,
      trusted: true,
      running: true,
      busy: true,
      status: "running",
      events: [event("user", { text: "Running prompt", turn: 1 })],
      checkpoints: [checkpoint("cp-running", 1, { current: true })],
    }),
  });
  await running.waitFor("label:回到这条消息：Running prompt");
  expect(running.enabled("label:回到这条消息：Running prompt")).toBe(false);
  expect(containsText(running, "运行中不可回退")).toBe(true);

  const noContextSession = session("rewind-no-context", "No context");
  const noContext = await openHarness({
    snapshot: snapshot({
      sessions: [noContextSession],
      totalSessions: 1,
      activeId: noContextSession.id,
      title: noContextSession.title,
      cwd: noContextSession.cwd,
      trusted: true,
      events: [event("user", { text: "No context prompt", turn: 1 })],
      checkpoints: [
        checkpoint("cp-no-context", 1, {
          current: true,
          contextAvailable: false,
        }),
      ],
    }),
  });
  await noContext.waitFor("label:回到这条消息：No context prompt");
  expect(
    noContext.enabled("label:回到这条消息：No context prompt"),
  ).toBe(false);
  expect(containsText(noContext, "context_unavailable")).toBe(true);

  const archivedSession = session(
    "rewind-archived",
    "Archived rewind",
    false,
    "test-model",
    undefined,
    { archived: true },
  );
  const archived = await openHarness({
    snapshot: snapshot({
      sessions: [archivedSession],
      totalSessions: 1,
      activeId: archivedSession.id,
      title: archivedSession.title,
      cwd: archivedSession.cwd,
      trusted: true,
      archivedView: true,
      activeArchived: true,
      events: [event("user", { text: "Archived prompt", turn: 1 })],
      checkpoints: [checkpoint("cp-archived", 1, { current: true })],
    }),
  });
  await archived.waitFor("label:回到这条消息：Archived prompt");
  expect(
    archived.enabled("label:回到这条消息：Archived prompt"),
  ).toBe(false);
  expect(containsText(archived, "归档只读")).toBe(true);
});

test("checkpoint timeline loads multi-step patch previews across chunks", async () => {
  const timelineSession = session("timeline-patch", "Timeline patch");
  const otherSession = session("timeline-other", "Timeline other");
  const patchOne = [
    "diff --git a/one.ts b/one.ts",
    "--- a/one.ts",
    "+++ b/one.ts",
    "@@ -1 +1 @@",
    "-const one = 0;",
    "+const one = 1;",
    "",
  ].join("\n");
  const patchTwo = [
    "diff --git a/two.ts b/two.ts",
    "--- /dev/null",
    "+++ b/two.ts",
    "@@ -0,0 +1 @@",
    "+const two = 2;",
    "",
  ].join("\n");
  const patchThree = [
    "diff --git a/three.ts b/three.ts",
    "--- /dev/null",
    "+++ b/three.ts",
    "@@ -0,0 +1 @@",
    "+const three = 3;",
    "",
  ].join("\n");
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [timelineSession, otherSession],
      totalSessions: 2,
      activeId: timelineSession.id,
      title: timelineSession.title,
      cwd: timelineSession.cwd,
      trusted: true,
      git: {
        ...EMPTY_SNAPSHOT.git,
        available: true,
        isRepo: true,
        root: timelineSession.cwd,
        branch: "main",
      },
      events: [event("user", { text: "Patch previews", turn: 1 })],
      checkpoints: [
        checkpoint("cp-one", 1, {
          current: true,
          steps: [
            {
              step: 1,
              callId: "call-1",
              patchPath: "/tmp/dot-code/changes/0001.patch",
            },
          ],
        }),
        checkpoint("cp-two", 2, {
          steps: [
            {
              step: 2,
              callId: "call-2",
              patchPath: "/tmp/dot-code/changes/0002.patch",
            },
            {
              step: 3,
              callId: "call-3",
              patchPath: "/tmp/dot-code/changes/0003.patch",
            },
          ],
        }),
      ],
    }),
    eventsBySession: { [otherSession.id]: [] },
    patches: {
      [`${timelineSession.id}:1`]: patchOne,
      [`${timelineSession.id}:2`]: patchTwo,
      [`${timelineSession.id}:3`]: patchThree,
    },
    patchChunkSize: 32,
    rewinds: {
      [`${timelineSession.id}:cp-one`]: {},
      [`${timelineSession.id}:cp-two`]: {},
    },
  });

  await app.waitFor("id:checkpoint-diff-preview");
  await app.waitUntil(() => containsText(app, "const one = 1;"));
  expect(containsText(app, "const two = 2;")).toBe(false);

  await app.press("id:checkpoint-cp-two");
  await app.waitUntil(
    () =>
      !containsText(app, "const one = 1;") &&
      containsText(app, "const two = 2;") &&
      containsText(app, "const three = 3;"),
  );

  await app.press(`id:session-row-${otherSession.id}`);
  await app.waitUntil(
    () =>
      !containsText(app, "const two = 2;") &&
      !containsText(app, "const three = 3;"),
  );
});

test("startup highlights and recovery actions use host state", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: sessions[0].title,
      cwd: "/work/current",
      projectRoot: "/work/current",
      trusted: true,
      git: {
        ...EMPTY_SNAPSHOT.git,
        available: true,
        reason: "Current directory is not a Git repository.",
        isRepo: false,
      },
      highlights: {
        available: true,
        reason: null,
        currentVersion: "1.0.0",
        source: "/tmp/dot-code/highlights.json",
        releases: [
          {
            id: "release-1",
            version: "1.0.0",
            title: "Workbench wiring",
            body: "P2 components now use host state.",
            icon: null,
            imageSrc: null,
          },
        ],
        hiddenVersions: [],
        hideCurrent: false,
      },
      recovery: {
        available: true,
        reason: null,
        needsRecovery: true,
        state: "idle",
        tone: "warning",
        title: "Interrupted sessions detected",
        detail: "1 session(s) stopped before their turn finished.",
        summary: [{ label: "Interrupted sessions", value: "1" }],
        backupAvailable: true,
        backupReason: null,
        backupPath: null,
        configBackupAvailable: true,
        configBackupPath: "/tmp/dot-code/config.backup.json",
        dataDirAvailable: true,
        diagnosticsAvailable: true,
        recoveredLabel: null,
        error: null,
        issues: [],
      },
    }),
  });

  await app.waitFor("id:highlights-dialog");
  expect(containsText(app, "Workbench wiring")).toBe(true);
  await app.press("label:不再显示 v1.0.0");
  await app.waitFor("id:highlights-dialog", { state: "gone" });

  await app.waitFor("id:recovery-card");
  expect(containsText(app, "Interrupted sessions detected")).toBe(true);
  await app.press("label:从备份恢复");
  await app.waitFor("id:recovery-card", { state: "gone" });
  await app.waitFor("id:recovery-notice");
  expect(containsText(app, "Restored 1 file(s) from backup")).toBe(true);
  expect(app.enabled("label:打开 Git 与工作树")).toBe(false);
  await app.keyboard.press("mod+k");
  await app.waitFor("id:command-palette");
  await app.type("id:command-palette", "Git");
  await app.waitUntil(() =>
    containsText(
      app,
      "Git 与工作树（Current directory is not a Git repository.）",
    ),
  );
  await app.keyboard.press("escape");
});

test("git dialog wires review, actions, commits, worktrees, and tool permissions", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions,
      totalSessions: sessions.length,
      activeId: sessions[0].id,
      title: sessions[0].title,
      cwd: "/work/current",
      projectRoot: "/work/current",
      trusted: true,
      git: {
        available: true,
        reason: null,
        isRepo: true,
        root: "/work/current",
        branch: "main",
        detached: false,
        head: "abc1234",
        ahead: 1,
        behind: 1,
        dirty: true,
        stagedCount: 1,
        unstagedCount: 1,
        untrackedCount: 1,
        conflictCount: 0,
        hasRemote: true,
        remote: "origin",
        remoteUrl: "https://example.test/repo.git",
        upstream: "origin/main",
        canFastForwardPull: false,
        pullReason:
          "Current branch has diverged from upstream; fast-forward pull is unavailable.",
        stashCount: 0,
      },
      commit: {
        available: true,
        reason: null,
        isRepo: true,
        stagedCount: 1,
        unstagedCount: 1,
        untrackedCount: 1,
        additions: 12,
        deletions: 3,
        binaryCount: 1,
        conflict: false,
        canCommit: true,
        commitReason: null,
        canUndo: false,
        undoExpired: false,
        undoReason: "No commit to undo.",
        lastCommit: null,
      },
      worktrees: {
        available: true,
        reason: null,
        repositoryRoot: "/work/current",
        mainPath: "/work/current",
        currentPath: "/work/current",
        worktrees: [
          {
            path: "/work/current",
            shortPath: "current",
            head: "abc1234",
            branch: "main",
            bare: false,
            detached: false,
            locked: false,
            lockReason: null,
            prunable: false,
            prunableReason: null,
            isMain: true,
            isCurrent: true,
            dirty: false,
            dirtyReason: null,
            runningSessions: 0,
            canMerge: false,
            mergeReason: "The main worktree cannot be merged into itself.",
            canRemove: false,
            removeReason: "The main worktree cannot be removed.",
          },
          {
            path: "/tmp/worktrees/feature",
            shortPath: "feature",
            head: "def5678",
            branch: "feature",
            bare: false,
            detached: false,
            locked: false,
            lockReason: null,
            prunable: false,
            prunableReason: null,
            isMain: false,
            isCurrent: false,
            dirty: false,
            dirtyReason: null,
            runningSessions: 0,
            canMerge: true,
            mergeReason: null,
            canRemove: true,
            removeReason: null,
          },
        ],
      },
      review: {
        loading: false,
        cwd: "",
        status: {
          available: false,
          reason: "PR status has not been loaded.",
          noPrReason: null,
          repository: null,
          pr: null,
        },
        error: null,
      },
      toolPermissions: {
        available: true,
        reason: null,
        rows: [
          {
            tool: "bash",
            label: "Bash",
            dangerous: true,
            effect: "allow",
            locked: false,
            lockedReason: null,
          },
          {
            tool: "read",
            label: "Read files",
            dangerous: false,
            effect: "allow",
            locked: true,
            lockedReason:
              "Reads run inside Bash and follow the Bash permission.",
          },
          {
            tool: "write",
            label: "Write files",
            dangerous: true,
            effect: "allow",
            locked: true,
            lockedReason:
              "Writes run inside Bash and follow the Bash permission.",
          },
          {
            tool: "network",
            label: "Network access",
            dangerous: true,
            effect: "allow",
            locked: true,
            lockedReason:
              "Network commands run inside Bash and follow the Bash permission.",
          },
          {
            tool: "mcp",
            label: "MCP tools",
            dangerous: false,
            effect: "deny",
            locked: true,
            lockedReason: "MCP tools are not supported by this host.",
          },
        ],
      },
    }),
    reviewOnLoad: {
      loading: false,
      cwd: "/work/current",
      status: {
        available: true,
        reason: null,
        noPrReason: null,
        repository: "example/repo",
        pr: {
          number: 42,
          title: "Wire P2 components",
          author: "alice",
          headBranch: "feature",
          baseBranch: "main",
          additions: 120,
          deletions: 8,
          mergeable: "mergeable",
          mergeStateStatus: "CLEAN",
          checks: {
            state: "passed",
            passed: 3,
            total: 3,
            failedName: null,
          },
          url: "https://example.test/pr/42",
          state: "OPEN",
          draft: false,
          reviewDecision: null,
          reviewers: [],
        },
      },
      error: null,
    },
  });

  await app.waitFor("id:session-rail");
  await app.press("label:打开 Git 与工作树");
  await app.waitFor("id:project-git-dialog");
  const gitDialog = app.layout("id:project-git-dialog")!;
  expect(Math.round(gitDialog.width)).toBe(960);
  expect(gitDialog.x).toBeGreaterThanOrEqual(0);
  expect(gitDialog.x + gitDialog.width).toBeLessThanOrEqual(1280);
  await app.waitUntil(() => containsText(app, "Wire P2 components"));
  expect(app.shows("id:review-header")).toBe(true);
  expect(app.shows("id:git-action-menu")).toBe(true);
  expect(app.shows("id:commit-box")).toBe(true);
  expect(app.shows("id:worktree-badge")).toBe(true);

  await app.press("label:打开 Git 动作菜单");
  await app.waitUntil(
    () => findAccessibilityNode(app.accessibility(), "Fetch") !== null,
  );
  const fetchNode = findAccessibilityNode(app.accessibility(), "Fetch");
  expect(fetchNode).not.toBeNull();
  expect(containsText(app, "fast-forward pull is unavailable")).toBe(true);
  await app.press(accessibilitySelector(fetchNode!));
  await app.waitUntil(() => containsText(app, "Fetched from origin."));

  await app.type("label:提交信息", "Wire P2");
  await app.press("label:提交");
  await app.waitUntil(() => containsText(app, "Committed 0123456: Wire P2"));
  await app.waitFor("id:last-commit");
  expect(containsText(app, "0123456 Wire P2")).toBe(true);
  await app.press("label:撤销提交");
  await app.waitUntil(() => containsText(app, "Undid commit 0123456"));
  await app.press("label:取消全部暂存");
  await app.waitUntil(() => containsText(app, "Unstaged 1 path(s)."));

  await app.type("label:工作树分支", "release");
  await app.press("label:创建工作树");
  await app.waitUntil(() =>
    containsText(app, "Created worktree at /tmp/dot-code-worktrees/release"),
  );
  await app.press(
    "label:工作树 feature · /tmp/worktrees/feature。打开工作树菜单。",
  );
  await app.waitFor("label:合并回主分支");
  await app.press("label:合并回主分支");
  await app.waitUntil(() => containsText(app, "Merged feature into main."));
  await app.press(
    "label:工作树 feature · /tmp/worktrees/feature。打开工作树菜单。",
  );
  await app.waitFor("label:移除工作树");
  await app.press("label:移除工作树");
  await app.waitFor("label:确认移除工作树");
  await app.press("label:确认移除工作树");
  await app.waitUntil(() => !containsText(app, "/tmp/worktrees/feature"));

  await app.press("label:关闭 Git 与工作树");
  await app.waitFor("id:project-git-dialog", { state: "gone" });

  await app.keyboard.press("mod+,");
  await app.waitFor("id:settings-window");
  await app.press("label:设置页面：工具");
  await app.waitFor("id:tool-permissions-table");
  expect(
    containsText(
      app,
      "Reads run inside Bash and follow the Bash permission.",
    ),
  ).toBe(true);
  await app.press("label:Bash：ask");
  await app.waitUntil(
    () => findAccessibilityNode(app.accessibility(), "Bash：ask")?.checked === "true",
  );
});

test("inbox rows mark messages read and open the source session", async () => {
  const third = session("20261219-080000-cccc3333", "Session C");
  const readMessage = {
    id: `inbox-${sessions[1].id}-7`,
    sessionId: sessions[1].id,
    sender: sessions[1].title,
    body: "Background session finished.",
    time: "2026-12-19T10:05:00Z",
    unread: true,
    kind: "assistant" as const,
    eventSeq: 7,
  };
  const openMessage = {
    id: `inbox-${third.id}-8`,
    sessionId: third.id,
    sender: third.title,
    body: "Another background session finished.",
    time: "2026-12-19T10:06:00Z",
    unread: true,
    kind: "assistant" as const,
    eventSeq: 8,
  };
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [...sessions, third],
      totalSessions: 3,
      activeId: sessions[0].id,
      title: sessions[0].title,
      cwd: "/work/current",
      projectRoot: "/work/current",
      trusted: true,
      inbox: {
        available: true,
        reason: null,
        unreadCount: 2,
        messages: [readMessage, openMessage],
      },
    }),
  });

  await app.waitFor("id:session-rail");
  await app.press("label:打开跨会话消息");
  await app.waitFor("id:inbox-dialog");
  const inboxDialog = app.layout("id:inbox-dialog")!;
  expect(Math.round(inboxDialog.width)).toBe(760);
  expect(inboxDialog.x).toBeGreaterThanOrEqual(0);
  expect(inboxDialog.x + inboxDialog.width).toBeLessThanOrEqual(1280);
  await app.waitFor("id:activity-inbox");
  expect(containsText(app, "Session B")).toBe(true);
  expect(containsText(app, "ASSISTANT · #7")).toBe(true);
  expect(containsText(app, "Background session finished.")).toBe(true);
  expect(containsText(app, "UNREAD 2")).toBe(true);

  await app.press("label:Mark Session B as read");
  await app.waitUntil(() => !app.shows("label:Mark Session B as read"));
  expect(containsText(app, "UNREAD 1")).toBe(true);

  await app.press("label:Open activity Session C");
  await app.waitFor("id:inbox-dialog", { state: "gone" });
  await app.waitUntil(() =>
    containsText(app, `ACTIVE ${third.id.slice(-8)}`),
  );
});

test("inbox separates background activities and explains unavailable stop", async () => {
  const active = session(sessions[0].id, "Active chat");
  const running = session(sessions[1].id, "Background build", true);
  const unread = session("20261219-080000-cccc3333", "Session C");
  const failed = session(
    "20261219-070000-dddd4444",
    "Session D",
    false,
    "test-model",
    "error",
  );
  const messages = [
    {
      id: "inbox-running-3",
      sessionId: running.id,
      sender: running.title,
      body: "Running background work.\nSecond line of running output.",
      time: "2026-12-19T10:05:00Z",
      unread: false,
      kind: "assistant" as const,
      eventSeq: 3,
    },
    {
      id: "inbox-unread-4",
      sessionId: unread.id,
      sender: unread.title,
      body: "Unread background message.",
      time: "2026-12-19T10:06:00Z",
      unread: true,
      kind: "assistant" as const,
      eventSeq: 4,
    },
    {
      id: "inbox-failed-5",
      sessionId: failed.id,
      sender: failed.title,
      body: "Background command failed.",
      time: "2026-12-19T10:07:00Z",
      unread: false,
      kind: "error" as const,
      eventSeq: 5,
    },
  ];
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [active, running, unread, failed],
      totalSessions: 4,
      activeId: running.id,
      title: running.title,
      cwd: "/work/current",
      projectRoot: "/work/current",
      trusted: true,
      busy: true,
      running: true,
      status: "running",
      inbox: {
        available: true,
        reason: null,
        unreadCount: 1,
        messages,
      },
    }),
  });

  await app.waitFor("id:session-rail");
  await app.press("Active chat");
  await app.waitFor(`ACTIVE ${active.id.slice(-8)}`);
  await app.press("label:打开跨会话消息");
  await app.waitFor("id:activity-inbox");
  expect(containsText(app, "RUNNING 1")).toBe(true);
  expect(containsText(app, "UNREAD 1")).toBe(true);
  expect(containsText(app, "FAILED 1")).toBe(true);
  expect(containsText(app, "Running background work. Second line of running output.")).toBe(true);
  expect(
    app
      .texts()
      .some((text) =>
        text.includes("Running background work.\nSecond line of running output."),
      ),
  ).toBe(false);
  await app.press("label:Expand body for Background build");
  await app.waitFor("label:Collapse body for Background build");
  expect(
    app
      .texts()
      .some((text) =>
        text.includes("Running background work.\nSecond line of running output."),
      ),
  ).toBe(true);
  expect(app.shows("label:Stop session Background build")).toBe(false);
  expect(
    containsText(app, "此宿主只能停止当前活动运行，无法停止其他后台会话。"),
  ).toBe(true);
  expect(app.shows("label:Open error for Session D")).toBe(false);
  await app.press("label:关闭跨会话消息");
  await app.waitFor("id:inbox-dialog", { state: "gone" });
  expect(containsText(app, "TURN CANCELLED")).toBe(false);
});

test("project git and inbox dialogs fit a narrow window", async () => {
  const message = {
    id: "inbox-narrow-1",
    sessionId: sessions[1].id,
    sender: sessions[1].title,
    body: "Narrow inbox message.",
    time: "2026-12-19T10:05:00Z",
    unread: true,
    kind: "assistant" as const,
    eventSeq: 1,
  };
  const app = await openHarness(
    {
      snapshot: snapshot({
        sessions,
        totalSessions: sessions.length,
        activeId: sessions[0].id,
        title: sessions[0].title,
        cwd: "/work/current",
        projectRoot: "/work/current",
        trusted: true,
        git: {
          ...EMPTY_SNAPSHOT.git,
          available: true,
          reason: null,
          isRepo: true,
          root: "/work/current",
          branch: "main",
        },
        inbox: {
          available: true,
          reason: null,
          unreadCount: 1,
          messages: [message],
        },
      }),
    },
    { width: 600, height: 640 },
  );

  await app.waitFor("id:session-rail");
  const terminal = app.shows("id:terminal-shell");
  await app.press("label:打开 Git 与工作树");
  await app.waitFor("id:project-git-dialog");
  const gitDialog = app.layout("id:project-git-dialog")!;
  expect(gitDialog.x).toBeGreaterThanOrEqual(terminal ? 0 : 16);
  expect(gitDialog.x + gitDialog.width).toBeLessThanOrEqual(600);
  expect(gitDialog.y).toBeGreaterThanOrEqual(0);
  expect(gitDialog.y + gitDialog.height).toBeLessThanOrEqual(640);

  await app.press("label:关闭 Git 与工作树");
  await app.waitFor("id:project-git-dialog", { state: "gone" });
  await app.press("label:打开跨会话消息");
  await app.waitFor("id:inbox-dialog");
  const inboxDialog = app.layout("id:inbox-dialog")!;
  expect(inboxDialog.x).toBeGreaterThanOrEqual(terminal ? 0 : 16);
  expect(inboxDialog.x + inboxDialog.width).toBeLessThanOrEqual(600);
  expect(inboxDialog.y).toBeGreaterThanOrEqual(0);
  expect(inboxDialog.y + inboxDialog.height).toBeLessThanOrEqual(640);

  await app.keyboard.press("escape");
  await app.waitFor("id:inbox-dialog", { state: "gone" });
  await app.press("label:Add or switch project");
  await app.waitFor("id:project-panel");
  const projectDialog = app.layout("id:project-dialog")!;
  expect(projectDialog.x).toBeGreaterThanOrEqual(terminal ? 0 : 16);
  expect(projectDialog.x + projectDialog.width).toBeLessThanOrEqual(600);
  expect(projectDialog.y).toBeGreaterThanOrEqual(0);
  expect(projectDialog.y + projectDialog.height).toBeLessThanOrEqual(640);
  expect(app.layout("id:project-panel")!.clipped).toBe(false);
});

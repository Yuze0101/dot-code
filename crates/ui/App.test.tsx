import { expect, open, test, type LayoutTreeNode } from "nsh/test";
import type {
  CheckpointRow,
  EventRow,
  FileBrowseRow,
  FileContentRow,
  GitBranchRow,
  GitFileRow,
  GitLogEntryRow,
  McpServerRow,
  McpToolRow,
  ModelInfo,
  PreparedImage,
  ProfileInfo,
  ProjectRow,
  ProjectScriptRow,
  ServiceHealthRow,
  SessionRow,
  Snapshot,
  TerminalReadRow,
  TrashEntryRow,
  UsageHistoryItemRow,
  UserCommandRow,
  WorkspaceRow,
} from "./src/workspace";
import { EMPTY_SNAPSHOT, openNotificationSession } from "./src/workspace-state";
import { classifyLink, splitMessageFiles } from "./src/transcript";

type App = Awaited<ReturnType<typeof open>>;

type ModelCatalogEntry =
  | ModelInfo[]
  | {
      models?: ModelInfo[];
      error?: string;
      delayMs?: number;
    };

interface Fixture {
  snapshot: Snapshot;
  eventsBySession?: Record<string, EventRow[]>;
  outputs?: Record<string, string>;
  outputChunkSize?: number;
  patches?: Record<string, string>;
  patchChunkSize?: number;
  contexts?: Record<string, string>;
  contextChunkSize?: number;
  holdRun?: boolean;
  autoFinish?: { delayMs: number; status: string };
  testUnmount?: boolean;
  stream?: { afterPolls: number; text: string }[];
  thinkingStream?: { afterMs: number; text: string }[];
  pushTimeline?: {
    afterMs: number;
    kind: "thinking" | "assistant" | "event" | "finish";
    text?: string;
    status?: string;
    event?: EventRow;
  }[];
  directories?: Record<
    string,
    { exists?: boolean; trusted?: boolean; root?: string; branch?: string }
  >;
  modelCatalog?: Record<string, ModelCatalogEntry>;
  modelCatalogAfterSave?: Record<string, ModelCatalogEntry>;
  applyModelEffortError?: string;
  modelProbes?: Record<string, ModelCatalogEntry>;
  modelProbeDefault?: ModelCatalogEntry;
  draftProbeByBase?: Record<string, ModelCatalogEntry>;
  pickedFolder?: string;
  pickedImages?: string[];
  pickedSavePath?: string | null;
  images?: Record<string, Partial<PreparedImage> & { error?: string }>;
  rewinds?: Record<
    string,
    {
      preview?: Record<string, unknown>;
      previewError?: string;
      previewCode?: string;
      resultError?: string;
      resultCode?: string;
      requireOverwrite?: boolean;
    }
  >;
  fileListings?: Record<string, FileBrowseRow>;
  fileContents?: Record<string, FileContentRow>;
  settings?: Record<string, unknown>;
  trash?: TrashEntryRow[];
  workspaces?: WorkspaceRow[];
  serviceHealth?: Partial<ServiceHealthRow>;
  git?: {
    files?: GitFileRow[];
    diff?: Record<string, string>;
    log?: GitLogEntryRow[];
    branches?: GitBranchRow[];
    remotes?: { name: string; url: string }[];
    commit?: Record<
      string,
      {
        files?: { path: string; added: number; removed: number; binary: boolean }[];
        patch?: string;
        subject?: string;
        author?: string;
        date?: string;
      }
    >;
  };
  createPr?: { ok?: boolean; url?: string | null; created?: boolean; error?: string };
  requireEditorLine?: boolean;
  stagePathsError?: string;
  commitChunkSize?: number;
  attachments?: Record<string, Record<string, unknown>>;
  terminals?: TerminalReadRow[];
  searchFiles?: string[];
  suggestions?: Record<string, string>;
  usageHistory?: UsageHistoryItemRow[];
  mcpServers?: McpServerRow[];
  mcpTools?: Record<string, { ok?: boolean; tools?: McpToolRow[]; error?: string }>;
  projectScripts?: Record<string, ProjectScriptRow[]>;
  commands?: UserCommandRow[];
  debugProbe?: boolean;
  holdSuggestions?: boolean;
  drafts?: Record<string, { seq?: number; text?: string; attachments?: Record<string, unknown>[] }>;
  uiPreferences?: Record<string, string | null>;
  draftSaveError?: string;
  externalPush?: {
    delayMs?: number;
    revision?: number;
    sessions?: SessionRow[];
    settings?: Record<string, unknown>;
    preferences?: Record<string, string | null>;
    drafts?: Record<string, { seq?: number; text?: string; attachments?: Record<string, unknown>[] }>;
  };
}

function event(kind: EventRow["kind"], values: Partial<EventRow>): EventRow {
  return {
    kind,
    turn: null,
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
  model = "gpt-test",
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
    cwd: "/work/dot-code",
    branch: "main",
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
    model: "gpt-test",
    defaultModel: "gpt-test",
    apiKeyEnv: env,
    credential: `missing ${env}`,
    credentialKind: "missing",
    credentialReady: false,
    oauth: false,
    oauthAccount: null,
    oauthExpiresAt: null,
    guidance: `Missing ${env}. Export ${env} in your shell or save an API key for ${label}.`,
    ...values,
  };
}

function readyProfile(name = "openai", label = "OpenAI"): ProfileInfo {
  return profile(name, label, {
    default: true,
    saved: true,
    credential: "saved OPENAI_API_KEY",
    credentialKind: "saved",
    credentialReady: true,
    guidance: null,
  });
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
    model: "gpt-test",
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
  options: {
    reducedMotion?: boolean;
    platform?: "macos" | "linux" | "windows" | "web";
    storage?: Record<string, string>;
    modules?: Record<string, Record<string, unknown>>;
  } = {},
) {
  return open("./tests/Harness.tsx", {
    width: size.width,
    height: size.height,
    platform: options.platform ?? "macos",
    reducedMotion: options.reducedMotion ?? null,
    storage: options.storage ?? null,
    modules: (options.modules ?? null) as never,
    host: {
      params: { fixture: JSON.stringify(fixture) },
    },
  });
}

async function attachImageViaMenu(app: App, path: string) {
  await app.waitFor("label:Attach images or files");
  await app.press("label:Attach images or files");
  if (app.shows("id:terminal-shell")) {
    await app.press("Attach file by path…");
    await app.waitFor("text:Attach file");
    await app.type("label:Attach file", path);
    await app.press("Attach");
  } else {
    await app.press("Choose images…");
  }
}

async function attachFileViaPath(app: App, path: string) {
  await app.waitFor("label:Attach images or files");
  await app.press("label:Attach images or files");
  await app.press("Attach file by path…");
  await app.waitFor("text:Attach file");
  await app.type("label:Attach file", path);
  await app.press("Attach");
}

function layoutWidthFor(app: App, width: number) {
  return app.shows("id:terminal-shell") ? Math.floor(width / 8) * 8 : width;
}

function drawerWidthFor(app: App) {
  return app.shows("id:terminal-shell") ? 320 : 420;
}

function appearanceRecord(app: App): Record<string, unknown> | null {
  const raw = app.storage()["dotcode.appearance"];
  if (!raw) {
    return null;
  }
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return null;
    }
    return Object.fromEntries(Object.entries(parsed));
  } catch {
    return null;
  }
}

const sessions = [
  session("s1", "Fix login"),
  session("s2", "Session B"),
];

const outputPath = "/tmp/dot-code/session/outputs/bash-001.txt";
const fullOutput = Array.from(
  { length: 40 },
  (_, index) => `FULL OUTPUT LINE ${index + 1}`,
).join("\n");
const patchText = [
  "--- a/src/app.ts",
  "+++ b/src/app.ts",
  "@@ -1 +1,2 @@",
  "-const old = 1;",
  "+const next = 2;",
  "+export { next };",
].join("\n");

const toolEvents = [
  event("user", { turn: 1, text: "Run the checks" }),
  event("assistant", { text: "I will run the test suite." }),
  event("tool", {
    callId: "call-1",
    command: "cargo test",
    status: "ok",
    exitCode: 0,
    durationMs: 1240,
    outputPath,
    outputPreview: "compiling dot-code",
    step: 1,
    patchPath: "/tmp/dot-code/session/changes/0001.patch",
    files: [
      {
        path: "src/app.ts",
        status: "modified",
        added: 2,
        removed: 1,
        binary: false,
      },
    ],
  }),
];

const baseCheckpoint = checkpoint("cp-1", 1, {
  current: true,
  fileCount: 1,
  steps: [{ step: 1, callId: "call-1", patchPath: "/tmp/dot-code/session/changes/0001.patch" }],
  files: [
    {
      step: 1,
      path: "src/app.ts",
      status: "modified",
      added: 2,
      removed: 1,
      binary: false,
    },
  ],
});

function activeFixture(values: Partial<Snapshot> = {}, fixture: Partial<Fixture> = {}): Fixture {
  return {
    snapshot: snapshot({
      sessions,
      activeId: "s1",
      title: "Fix login",
      model: "gpt-test",
      connection: "openai",
      cwd: "/work/dot-code",
      projectRoot: "/work/dot-code",
      trusted: true,
      profiles: [readyProfile()],
      models: {
        connection: "openai",
        loading: false,
        models: [{ id: "gpt-test" }],
        error: null,
      },
      events: [],
      ...values,
    }),
    ...fixture,
  };
}

function missingProjectFixture(values: Partial<Fixture> = {}): Fixture {
  return {
    snapshot: snapshot({
      sessions: [],
      conversations: [],
      activeId: null,
      title: "NEW CHAT",
      cwd: "/work/gone",
      projectRoot: "/work/gone",
      trusted: false,
      currentProject: {
        cwd: "/work/gone",
        name: "gone",
        root: "/work/gone",
        branch: "",
        trusted: false,
        exists: false,
        sessions: [],
      },
      profiles: [readyProfile()],
      models: {
        connection: "openai",
        loading: false,
        models: [{ id: "gpt-test" }],
        error: null,
      },
    }),
    directories: {
      "/work/gone": { exists: false },
    },
    ...values,
  };
}

test("shell lays out sidebar, header, transcript and composer across the window", async () => {
  const app = await openHarness(
    activeFixture(
      { events: toolEvents, checkpoints: [baseCheckpoint] },
      { outputs: { [outputPath]: fullOutput }, patches: { "s1:1": patchText } },
    ),
  );

  await app.waitFor("id:composer-dock");
  expect(app.shows("id:app-shell") || app.shows("id:terminal-shell")).toBe(true);
  expect(app.shows("id:sidebar")).toBe(true);
  expect(app.shows("id:main-header")).toBe(true);
  expect(app.shows("id:transcript")).toBe(true);
  expect(app.shows("id:composer-dock")).toBe(true);
  expect(app.shows("id:tool-call")).toBe(true);

  const sidebar = app.layout("id:sidebar");
  const header = app.layout("id:main-header");
  const transcript = app.layout("id:transcript");
  const composer = app.layout("id:composer-dock");
  expect(sidebar).not.toBeNull();
  expect(header).not.toBeNull();
  expect(transcript).not.toBeNull();
  expect(composer).not.toBeNull();
  expect(sidebar!.width).toBe(264);
  expect(header!.x).toBeGreaterThanOrEqual(sidebar!.width);
  expect(header!.width).toBeGreaterThan(900);
  expect(transcript!.width).toBeGreaterThan(900);
  expect(composer!.width).toBeGreaterThan(900);
  expect(composer!.y + composer!.height).toBeLessThanOrEqual(800);

  expect(app.texts()).toContain("DOT CODE");
  expect(app.texts()).toContain("New conversation");
  expect(app.texts()).toContain("Activity");
  expect(app.texts()).toContain("Fix login");
  expect(app.texts()).toContain("gpt-test");
  expect(app.texts()).toContain("Send");
  expect(app.texts()).toContain("Run the checks");
  expect(app.texts()).toContain("I will run the test suite.");
  expect(app.texts().filter((text) => text.includes("Enter sends")).length).toBe(1);

  const row = app.layout("id:session-row-s1");
  const title = app.layout("id:session-title-s1");
  expect(row).not.toBeNull();
  expect(title).not.toBeNull();
  if (row && title) {
    expect(title.x - row.x).toBeLessThanOrEqual(32);
    expect(row.height).toBeLessThanOrEqual(36);
  }
});

test("composer dock is flat and aligned with the chat column from desktop to an 80x24 terminal", async () => {
  const images = {
    "/tmp/drop.png": {
      name: "drop.png",
      mime: "image/png",
      path: "/tmp/drop.png",
      bytes: 256,
      originalBytes: 256,
      resized: false,
      width: 32,
      height: 32,
    },
  };
  for (const size of [
    { width: 1280, height: 800 },
    { width: 640, height: 384 },
  ]) {
    const app = await openHarness(
      activeFixture(
        { events: toolEvents, checkpoints: [baseCheckpoint] },
        {
          outputs: { [outputPath]: fullOutput },
          patches: { "s1:1": patchText },
          images,
        },
      ),
      size,
    );
    await app.waitFor("id:composer-dock");
    await app.waitFor("id:turn");
    const terminal = app.shows("id:terminal-shell");

    const dock = app.layout("id:composer-dock");
    expect(dock).not.toBeNull();
    if (!dock) {
      continue;
    }
    const dockStyle = app.viewStyle("id:composer-dock");
    expect(dockStyle).not.toBeNull();
    expect(dockStyle!.borderWidths ?? null).toBeNull();
    expect(dockStyle!.backgroundColor ?? null).toBeNull();

    const frame = app.layout("label:Message composer");
    expect(frame).not.toBeNull();
    if (!frame) {
      continue;
    }
    const frameStyle = app.viewStyle("label:Message composer");
    expect(frameStyle).not.toBeNull();
    expect(frameStyle!.backgroundColor ?? null).not.toBeNull();
    expect(
      frameStyle!.borderWidths?.every((width) => width > 0) ?? false,
    ).toBe(true);

    expect(frame.x).toBeGreaterThanOrEqual(dock.x - 0.5);
    expect(frame.y).toBeGreaterThanOrEqual(dock.y - 0.5);
    expect(frame.x + frame.width).toBeLessThanOrEqual(dock.x + dock.width + 0.5);
    expect(frame.y + frame.height).toBeLessThanOrEqual(dock.y + dock.height + 0.5);

    const turn = app.layout("id:turn");
    expect(turn).not.toBeNull();
    if (turn) {
      expect(Math.abs(frame.x - turn.x)).toBeLessThanOrEqual(1);
      expect(Math.abs(frame.width - turn.width)).toBeLessThanOrEqual(1);
    }

    const insideFrame = (selector: string) => {
      const current = app.layout("label:Message composer");
      expect(current).not.toBeNull();
      const box = app.layout(selector);
      expect(box).not.toBeNull();
      if (!current || !box) {
        return;
      }
      expect(box.x).toBeGreaterThanOrEqual(current.x - 0.5);
      expect(box.y).toBeGreaterThanOrEqual(current.y - 0.5);
      expect(box.x + box.width).toBeLessThanOrEqual(current.x + current.width + 0.5);
      expect(box.y + box.height).toBeLessThanOrEqual(
        current.y + current.height + 0.5,
      );
    };
    insideFrame("id:composer-input");
    insideFrame("label:Attach images or files");
    insideFrame("label:Model gpt-test. Open model and reasoning effort picker.");
    insideFrame("label:Send");
    insideFrame("id:shortcut-hints");

    expect(dock.x).toBeGreaterThanOrEqual(-0.5);
    expect(dock.y).toBeGreaterThanOrEqual(-0.5);
    expect(dock.x + dock.width).toBeLessThanOrEqual(size.width + 0.5);
    expect(dock.y + dock.height).toBeLessThanOrEqual(size.height + 0.5);

    if (!terminal) {
      const findNode = (
        nodes: LayoutTreeNode[],
        testID: string,
      ): LayoutTreeNode | null => {
        for (const node of nodes) {
          if (node.testID === testID) {
            return node;
          }
          const found = findNode(node.children, testID);
          if (found) {
            return found;
          }
        }
        return null;
      };
      const dockNode = findNode(app.layoutTree(), "composer-dock");
      expect(dockNode).not.toBeNull();
      if (dockNode) {
        const check = (nodes: LayoutTreeNode[]) => {
          for (const node of nodes) {
            if (node.hidden) {
              continue;
            }
            expect(node.frame.x).toBeGreaterThanOrEqual(dockNode.frame.x - 1);
            expect(node.frame.y).toBeGreaterThanOrEqual(dockNode.frame.y - 1);
            expect(node.frame.x + node.frame.width).toBeLessThanOrEqual(
              dockNode.frame.x + dockNode.frame.width + 1,
            );
            expect(node.frame.y + node.frame.height).toBeLessThanOrEqual(
              dockNode.frame.y + dockNode.frame.height + 1,
            );
            check(node.children);
          }
        };
        check(dockNode.children);
      }
    }

    if (!terminal) {
      const inputBefore = app.layout("id:composer-input");
      const hintsBefore = app.layout("id:shortcut-hints");
      await app.dropFiles("id:composer-dock", ["file:///tmp/drop.png"]);
      await app.waitFor("label:Attached image drop.png");
      expect(app.shows("id:composer-attachments")).toBe(true);
      insideFrame("id:composer-attachments");
      const inputAfter = app.layout("id:composer-input");
      const hintsAfter = app.layout("id:shortcut-hints");
      expect(inputAfter).not.toBeNull();
      expect(hintsAfter).not.toBeNull();
      if (inputBefore && inputAfter) {
        expect(Math.abs(inputAfter.y - inputBefore.y)).toBeLessThanOrEqual(1);
      }
      if (hintsBefore && hintsAfter) {
        expect(Math.abs(hintsAfter.y - hintsBefore.y)).toBeLessThanOrEqual(1);
      }
    }

    await app.type("id:composer-input", "Composer layout check");
    await app.press("Send");
    await app.waitFor("text:ECHO Composer layout check");
    await app.waitUntil(() => app.value("id:composer-input") === "");
  }
});

test("new conversation works without a project and lists under Conversations", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [],
      conversations: [],
      activeId: null,
      title: "NO SESSION",
      cwd: "",
      projectRoot: "",
      trusted: false,
      currentProject: {
        cwd: "",
        name: "",
        root: "",
        branch: "",
        trusted: false,
        exists: false,
        sessions: [],
      },
      profiles: [readyProfile()],
      models: {
        connection: "openai",
        loading: false,
        models: [{ id: "gpt-test" }],
        error: null,
      },
    }),
  });
  await app.waitFor("id:sidebar");
  expect(app.texts()).toContain("Conversations");
  await app.press("New conversation");
  await app.waitFor("id:composer-input");
  expect(app.texts()).toContain("No project");
  expect(app.texts()).not.toContain("Add or select a project first.");
  await app.type("id:composer-input", "No project task");
  await app.press("Send");
  await app.waitFor("text:ECHO No project task");
  expect(app.shows("id:session-row-session-new-1")).toBe(true);
  expect(app.texts()).toContain("No project task");
  expect(app.texts()).toContain("No project");
  expect(app.texts()).not.toContain("missing");
  await app.press("label:Show the side panel");
  await app.waitFor("id:files-panel");
  expect(app.texts()).toContain("Local workspace");
});

test("global new conversation clears the current project and sends projectless", async () => {
  const app = await openHarness(
    activeFixture({ events: [event("assistant", { text: "Project reply" })] }),
  );
  await app.waitFor("id:project-row-/work/dot-code");
  expect(app.texts()).toContain("dot-code");
  await app.press("New conversation");
  await app.waitFor("id:composer-input");
  expect(app.texts()).not.toContain("Project reply");
  expect(app.texts()).toContain("No project");

  await app.type("id:composer-input", "Projectless task");
  await app.press("Send");
  await app.waitFor("text:ECHO Projectless task");
  expect(app.texts()).toContain("No project");
  expect(app.shows("id:session-row-session-new-1")).toBe(true);
  const projectRow = app.layout("id:project-row-/work/dot-code");
  const sessionRow = app.layout("id:session-row-session-new-1");
  expect(projectRow).not.toBeNull();
  expect(sessionRow).not.toBeNull();
  if (projectRow && sessionRow) {
    expect(sessionRow.y).toBeLessThan(projectRow.y);
  }
  await app.press("label:Show the side panel");
  await app.waitFor("id:files-panel");
  expect(app.texts()).toContain("Local workspace");
  await app.press("label:Hide the side panel");
  await app.waitUntil(() => app.shows("id:side-drawer") === false);

  await app.press("label:Fix login");
  await app.waitUntil(() => app.texts().includes("No project") === false);
  await app.press("label:Projectless task");
  await app.waitUntil(() => app.texts().includes("No project"));
});

test("palette and shortcut new conversations start without a project", async () => {
  const app = await openHarness(activeFixture());
  await app.waitFor("id:composer-input");
  expect(app.texts()).not.toContain("No project");

  await app.keyboard.press("mod+k");
  await app.waitFor("text:Go anywhere");
  await app.type("label:Go anywhere", "New conversation");
  await app.keyboard.press("enter");
  await app.waitUntil(() => app.texts().includes("No project"));

  await app.press("label:Fix login");
  await app.waitUntil(() => app.texts().includes("No project") === false);
  await app.keyboard.press("mod+n");
  await app.waitUntil(() => app.texts().includes("No project"));
  expect(app.shows("id:composer-input")).toBe(true);
});

test("command palette adds a project by path", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [],
      conversations: [],
      activeId: null,
      profiles: [readyProfile()],
      models: {
        connection: "openai",
        loading: false,
        models: [{ id: "gpt-test" }],
        error: null,
      },
    }),
    directories: {
      "/work/other": {
        exists: true,
        trusted: true,
        root: "/work/other",
        branch: "main",
      },
    },
  });
  await app.waitFor("id:composer-input");
  await app.keyboard.press("mod+k");
  await app.waitFor("text:Go anywhere");
  await app.type("label:Go anywhere", "Add project by path");
  await app.waitFor("label:Add project by path…");
  await app.press("label:Add project by path…");
  await app.waitFor("text:Absolute path to the project folder.");
  await app.type("label:Add project", "/work/other");
  await app.press("id:prompt-confirm");
  await app.waitFor("id:project-row-/work/other");
});

test("deleting an active projectless conversation returns to a projectless draft", async () => {
  const projectless = session("c1", "Private chat", false, "gpt-test", undefined, {
    cwd: "/tmp/dot-code/workspaces/c1",
    noProject: true,
  });
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [],
      conversations: [projectless],
      activeId: "c1",
      title: "Private chat",
      cwd: projectless.cwd,
      currentProject: {
        cwd: "",
        name: "",
        root: "",
        branch: "",
        trusted: false,
        exists: false,
        sessions: [],
      },
      profiles: [readyProfile()],
      models: {
        connection: "openai",
        loading: false,
        models: [{ id: "gpt-test" }],
        error: null,
      },
    }),
  });
  await app.waitFor("id:sidebar");
  expect(app.texts()).toContain("No project");
  await app.press("label:Session menu");
  await app.press("Delete");
  await app.waitFor("text:Delete this session?");
  await app.press("Delete");
  await app.waitUntil(() => app.texts().includes("Private chat") === false);
  expect(app.texts()).toContain("No project");
  await app.type("id:composer-input", "Fresh projectless task");
  await app.press("Send");
  await app.waitFor("text:ECHO Fresh projectless task");
  expect(app.texts()).toContain("No project");
});

test("panel toggle opens the right drawer without changing the sidebar", async () => {
  const app = await openHarness(activeFixture());
  await app.waitFor("id:sidebar");
  const sidebar = app.layout("id:sidebar");
  expect(sidebar).not.toBeNull();
  expect(sidebar!.width).toBe(264);

  await app.press("label:Show the side panel");
  await app.waitFor("id:side-drawer");
  expect(app.shows("id:sidebar")).toBe(true);
  expect(app.layout("id:sidebar")!.width).toBe(sidebar!.width);
  expect(app.layout("id:main-header")!.x).toBeGreaterThanOrEqual(sidebar!.width);

  await app.press("label:Hide the side panel");
  await app.waitUntil(() => app.shows("id:side-drawer") === false);
  expect(app.shows("id:sidebar")).toBe(true);
  expect(app.layout("id:sidebar")!.width).toBe(sidebar!.width);

  await app.keyboard.press("mod+b");
  await app.waitUntil(() => app.shows("id:sidebar") === false);
  await app.press("label:Show the side panel");
  await app.waitFor("id:side-drawer");
  expect(app.shows("id:sidebar")).toBe(false);

  await app.press("label:Hide the side panel");
  await app.waitUntil(() => app.shows("id:side-drawer") === false);
  expect(app.shows("id:sidebar")).toBe(false);
  await app.press("label:Show the sidebar");
  await app.waitFor("id:sidebar");
  expect(app.layout("id:sidebar")!.width).toBe(sidebar!.width);
});

test("sidebar and side panel resize, persist widths and stay independent", async () => {
  const app = await openHarness(activeFixture());
  await app.waitFor("id:sidebar");
  expect(app.shows("role:adjustable[Resize sidebar]")).toBe(true);
  const initialSidebar = app.layout("id:sidebar")!.width;
  await app.drag("role:adjustable[Resize sidebar]", { x: 48, y: 0 });
  await app.waitUntil(() => app.layout("id:sidebar")!.width > initialSidebar + 20);
  const sidebarWidth = app.layout("id:sidebar")!.width;
  expect(sidebarWidth).toBeLessThanOrEqual(420);
  await app.waitUntil(() =>
    Math.abs(Number(app.storage()["dotcode.sidebar.width"]) - sidebarWidth) <= 1,
  );

  await app.keyboard.press("mod+b");
  await app.waitUntil(() => app.shows("id:sidebar") === false);
  await app.keyboard.press("mod+b");
  await app.waitFor("id:sidebar");
  await app.waitUntil(() =>
    Math.abs(app.layout("id:sidebar")!.width - sidebarWidth) <= 1,
  );

  await app.press("label:Show the side panel");
  await app.waitFor("id:side-drawer");
  expect(app.shows("role:adjustable[Resize side panel]")).toBe(true);
  const initialDrawer = app.layout("id:side-drawer")!.width;
  await app.drag("role:adjustable[Resize side panel]", { x: -40, y: 0 });
  await app.waitUntil(() => app.layout("id:side-drawer")!.width > initialDrawer + 20);
  const drawerWidth = app.layout("id:side-drawer")!.width;
  expect(drawerWidth).toBeLessThanOrEqual(app.shows("id:terminal-shell") ? 520 : 720);
  await app.waitUntil(() =>
    Math.abs(Number(app.storage()["dotcode.drawer.width"]) - drawerWidth) <= 1,
  );

  await app.press("label:Hide the side panel");
  await app.waitUntil(() => app.shows("id:side-drawer") === false);
  await app.press("label:Show the side panel");
  await app.waitFor("id:side-drawer");
  await app.waitUntil(() =>
    Math.abs(app.layout("id:side-drawer")!.width - drawerWidth) <= 1,
  );
  await app.waitUntil(() =>
    Math.abs(app.layout("id:sidebar")!.width - sidebarWidth) <= 1,
  );
});

test("panel chrome toggles without motion under reduced motion", async () => {
  const app = await openHarness(
    activeFixture(),
    { width: 1280, height: 800 },
    { reducedMotion: true },
  );
  await app.waitFor("id:sidebar");
  await app.keyboard.press("mod+b");
  await app.waitUntil(() => app.shows("id:sidebar") === false);
  await app.keyboard.press("mod+b");
  await app.waitFor("id:sidebar");
  await app.press("label:Show the side panel");
  await app.waitFor("id:side-drawer");
  await app.press("label:Hide the side panel");
  await app.waitUntil(() => app.shows("id:side-drawer") === false);
});

test("sending, queuing and taking back a message works from the composer", async () => {
  const app = await openHarness(activeFixture({}, { holdRun: true }));
  await app.waitFor("id:composer-input");

  await app.type("id:composer-input", "first task");
  await app.press("Send");
  await app.waitFor("text:first task");
  await app.waitFor("text:Stop");
  expect(app.texts()).toContain("first task");
  expect(app.shows("label:Stop")).toBe(true);
  expect(app.value("id:composer-input")).toBe("");

  await app.type("id:composer-input", "queued task");
  await app.keyboard.press("mod+enter");
  await app.waitFor("text:queued task");
  expect(app.texts().some((text) => text.includes("Waiting to be sent"))).toBe(true);
  expect(app.value("id:composer-input")).toBe("");

  await app.press("Take back");
  await app.waitFor("id:composer-input");
  await app.waitUntil(() =>
    (app.value("id:composer-input") ?? "").includes("queued task"),
  );
  expect(app.value("id:composer-input")).toContain("queued task");
  expect(app.texts().some((text) => text.includes("Waiting to be sent"))).toBe(false);

  await app.press("Steer");
  await app.waitUntil(() => app.value("id:composer-input") === "");
  expect(app.texts()).toContain("queued task");

  await app.press("Stop");
  await app.waitFor("text:STOPPED");
  expect(app.texts()).toContain("STOPPED");
});

test("welcome setup opens models and saving a key makes the workspace ready", async () => {
  const openai = profile("openai", "OpenAI", { default: true });
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [],
      activeId: null,
      model: "NO MODEL",
      profiles: [openai],
    }),
    modelCatalog: { openai: [{ id: "gpt-test" }] },
  });

  await app.waitFor("id:welcome");
  expect(app.texts()).toContain("Welcome to Dot Code");
  expect(app.texts()).toContain("OpenAI");
  expect(app.texts()).toContain("Anthropic");

  await app.press("OpenAI · API key or ChatGPT sign-in");
  await app.waitFor("id:settings-window");
  expect(app.texts()).toContain("Models");
  expect(app.texts()).toContain("YOUR CONNECTIONS");
  expect(app.shows("label:API key for OpenAI")).toBe(true);

  await app.type("label:API key for OpenAI", "sk-test");
  await app.press("Save key");
  await app.waitFor("text:API key saved for OpenAI.");
  expect(app.texts().some((text) => text.includes("Ready"))).toBe(true);
  await app.press("label:Close settings");
  await app.waitFor("id:welcome-ready");
  expect(app.shows("label:Choose a project")).toBe(false);
  expect(app.shows("label:Add project by path…")).toBe(false);
  expect(app.texts()).not.toContain("Work in");
  expect(app.texts()).not.toContain("Project not trusted");
  expect(app.texts()).toContain("No project");

  await app.type("id:composer-input", "Hello");
  await app.press("Send");
  await app.waitFor("text:ECHO Hello");
  expect(app.texts()).toContain("Hello");
  expect(app.texts()).toContain("ECHO Hello");
});

test("header rename and session menu pin and delete act on the session", async () => {
  const app = await openHarness(activeFixture());
  await app.waitFor("id:active-title");

  await app.press("label:Rename session");
  await app.waitFor("id:title-input");
  await app.clear("id:title-input");
  await app.type("id:title-input", "Renamed task");
  await app.keyboard.press("enter");
  await app.waitFor("text:Renamed task");
  expect(app.texts()).toContain("Renamed task");

  await app.press("label:Session menu");
  await app.press("Pin to the top");
  await app.waitFor("text:Pinned");
  expect(app.texts()).toContain("Pinned");
  expect(app.shows("label:Unpin")).toBe(false);

  await app.press("label:Session menu");
  await app.press("Delete");
  await app.waitFor("text:Delete this session?");
  expect(app.texts()).toContain("Delete this session?");
  await app.press("Delete");
  await app.waitUntil(() => app.texts().includes("Renamed task") === false);
  expect(app.texts()).toContain("Session B");
});

test("sidebar session rows use a three-item context menu and no overflow button", async () => {
  const eventsBySession = {
    s1: [event("assistant", { text: "First session" })],
    s2: [event("assistant", { text: "Session B selected" })],
  };
  const app = await openHarness(
    activeFixture({ events: eventsBySession.s1 }, { eventsBySession }),
  );
  await app.waitFor("id:session-row-s1");
  const terminal = app.shows("id:terminal-shell");
  expect(app.shows("id:session-menu-s1")).toBe(false);
  expect(app.shows("label:Session actions: Fix login")).toBe(false);
  if (terminal) {
    return;
  }

  const labels = ["Rename", "Pin to the top", "Delete"];
  const removed = [
    "Mark as unread",
    "Archive",
    "Export as Markdown",
    "Export as a web page",
  ];

  await app.rightClick("id:session-row-s1");
  await app.waitFor("label:Pin to the top");
  for (const label of labels) {
    expect(app.shows(`label:${label}`)).toBe(true);
  }
  for (const label of removed) {
    expect(app.shows(`label:${label}`)).toBe(false);
  }
  await app.press("label:Rename");
  await app.waitFor("text:A title for this session.");
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.shows("text:A title for this session.") === false);

  await app.rightClick("id:session-row-s1");
  await app.press("label:Pin to the top");
  await app.waitFor("text:Pinned");
  expect(app.texts()).toContain("Pinned");

  await app.rightClick("id:session-row-s1 >> nth=0");
  await app.waitFor("label:Unpin");
  expect(app.shows("label:Pin to the top")).toBe(false);
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.shows("label:Unpin") === false);

  await app.press("label:Session B");
  await app.waitFor("text:Session B selected");
  expect(app.texts()).toContain("Session B selected");
});

test("session quick archive appears on hover or focus and archives without opening", async () => {
  const eventsBySession = {
    s1: [event("assistant", { text: "First session" })],
    s2: [event("assistant", { text: "Session B selected" })],
  };
  const app = await openHarness(
    activeFixture({ events: eventsBySession.s1 }, { eventsBySession }),
  );
  await app.waitFor("id:session-row-s2");
  const terminal = app.shows("id:terminal-shell");

  if (terminal) {
    expect(app.shows("id:session-quick-archive-s2")).toBe(true);
    await app.press("id:session-quick-archive-s2");
  } else {
    expect(app.shows("id:session-quick-archive-s2")).toBe(false);
    await app.hover("id:session-row-s2");
    await app.waitFor("id:session-quick-archive-s2");
    expect(app.shows("label:Archive conversation")).toBe(true);
    await app.hover("id:composer-input");
    await app.waitUntil(() => app.shows("id:session-quick-archive-s2") === false);

    let tabs = 0;
    while (!app.shows("id:session-quick-archive-s2") && tabs < 40) {
      await app.keyboard.press("tab");
      tabs = tabs + 1;
    }
    expect(app.shows("id:session-quick-archive-s2")).toBe(true);
    await app.keyboard.press("tab");
    await app.keyboard.press("enter");
  }

  await app.waitUntil(() => app.shows("id:session-row-s2") === false);
  expect(app.texts()).not.toContain("Session B selected");
  expect(app.texts()).toContain("Archived: hidden from the list");
});

test("project rows keep their context menu and show a quiet new conversation action", async () => {
  const app = await openHarness(
    activeFixture({
      trusted: false,
      events: [event("assistant", { text: "First session" })],
    }),
  );
  await app.waitFor("id:project-row-/work/dot-code");
  await app.waitFor("text:First session");
  const terminal = app.shows("id:terminal-shell");
  expect(app.shows("label:Project actions: dot-code")).toBe(false);
  if (terminal) {
    expect(app.shows("label:New conversation in dot-code")).toBe(true);
    return;
  }
  expect(app.shows("label:New conversation in dot-code")).toBe(false);
  await app.hover("id:project-row-/work/dot-code");
  await app.waitFor("label:New conversation in dot-code");
  await app.hover("id:composer-input");
  await app.waitUntil(() => app.shows("label:New conversation in dot-code") === false);

  await app.rightClick("id:project-row-/work/dot-code");
  await app.waitFor("label:New conversation here");
  for (const label of [
    "New conversation here",
    "Trust project",
    "Copy its path",
    "Show archived conversations",
    "Remove from the sidebar",
  ]) {
    expect(app.shows(`label:${label}`)).toBe(true);
  }
  await app.press("label:New conversation here");
  await app.waitUntil(() => app.texts().includes("First session") === false);
  expect(app.shows("id:composer-input")).toBe(true);
  await app.waitFor("text:Project not trusted");
  await app.press("Trust project and continue");
  await app.waitUntil(() => app.texts().includes("Project not trusted") === false);

  await app.type("id:composer-input", "Project scoped task");
  await app.press("Send");
  await app.waitFor("text:ECHO Project scoped task");
  expect(app.shows("id:session-row-session-new-1")).toBe(true);
  const projectRow = app.layout("id:project-row-/work/dot-code");
  const sessionRow = app.layout("id:session-row-session-new-1");
  expect(projectRow).not.toBeNull();
  expect(sessionRow).not.toBeNull();
  if (projectRow && sessionRow) {
    expect(sessionRow.y).toBeGreaterThan(projectRow.y);
  }
});

test("project quick new conversation starts a chat in the project without folding", async () => {
  const app = await openHarness(
    activeFixture({ events: [event("assistant", { text: "First session" })] }),
  );
  await app.waitFor("id:project-row-/work/dot-code");
  await app.waitFor("text:First session");
  await app.waitFor("id:session-row-s1");
  const terminal = app.shows("id:terminal-shell");
  const quick = "id:project-new-chat-/work/dot-code";

  if (terminal) {
    expect(app.shows(quick)).toBe(true);
    await app.press(quick);
  } else {
    expect(app.shows(quick)).toBe(false);
    await app.hover("id:project-row-/work/dot-code");
    await app.waitFor(quick);
    expect(app.shows("label:New conversation in dot-code")).toBe(true);
    await app.hover("id:composer-input");
    await app.waitUntil(() => app.shows(quick) === false);

    let tabs = 0;
    while (!app.shows(quick) && tabs < 40) {
      await app.keyboard.press("tab");
      tabs = tabs + 1;
    }
    expect(app.shows(quick)).toBe(true);
    await app.keyboard.press("tab");
    await app.keyboard.press("enter");
  }

  await app.waitUntil(() => app.texts().includes("First session") === false);
  expect(app.shows("id:session-row-s1")).toBe(true);
  expect(app.shows("id:composer-input")).toBe(true);
  await app.type("id:composer-input", "Project quick task");
  await app.press("Send");
  await app.waitFor("text:ECHO Project quick task");
  expect(app.shows("id:session-row-session-new-1")).toBe(true);
  expect(app.texts()).not.toContain("No project");
  const projectRow = app.layout("id:project-row-/work/dot-code");
  const sessionRow = app.layout("id:session-row-session-new-1");
  expect(projectRow).not.toBeNull();
  expect(sessionRow).not.toBeNull();
  if (projectRow && sessionRow) {
    expect(sessionRow.y).toBeGreaterThan(projectRow.y);
  }
});

test("empty project offers a visible new conversation entry", async () => {
  const projectless = session("c1", "Private chat", false, "gpt-test", undefined, {
    cwd: "/tmp/dot-code/workspaces/c1",
    noProject: true,
  });
  const app = await openHarness(
    activeFixture({
      sessions: [],
      conversations: [projectless],
      activeId: "c1",
      events: [event("assistant", { text: "Private reply" })],
    }),
  );
  await app.waitFor("id:project-row-/work/dot-code");
  expect(app.texts()).toContain("No sessions yet");
  const entry = "id:project-empty-new-chat-/work/dot-code";
  expect(app.shows(entry)).toBe(true);
  const terminal = app.shows("id:terminal-shell");
  if (terminal) {
    expect(app.shows("id:project-new-chat-/work/dot-code")).toBe(true);
  } else {
    expect(app.shows("id:project-new-chat-/work/dot-code")).toBe(false);
  }

  await app.press(entry);
  await app.waitUntil(() => app.texts().includes("Private reply") === false);
  await app.waitFor("id:composer-input");
  expect(app.texts()).toContain("No sessions yet");
  await app.type("id:composer-input", "Empty project task");
  await app.press("Send");
  await app.waitFor("text:ECHO Empty project task");
  expect(app.shows("id:session-row-session-new-1")).toBe(true);
  expect(app.texts()).not.toContain("No sessions yet");
  const projectRow = app.layout("id:project-row-/work/dot-code");
  const sessionRow = app.layout("id:session-row-session-new-1");
  expect(projectRow).not.toBeNull();
  expect(sessionRow).not.toBeNull();
  if (projectRow && sessionRow) {
    expect(sessionRow.y).toBeGreaterThan(projectRow.y);
  }
});

test("missing project explains the cause and exposes removal in English and Chinese", async () => {
  for (const locale of [
    {
      uiPreferences: { language: "en" },
      badge: "Missing directory",
      empty: "Directory does not exist. Remove it from the sidebar.",
      hint:
        "This directory no longer exists. Removing it from the sidebar does not delete files on disk.",
      remove: "Remove from the sidebar",
    },
    {
      uiPreferences: { language: "zh-CN" },
      badge: "目录不存在",
      empty: "目录不存在，可从侧栏移除。",
      hint: "该目录不存在。从侧栏移除不会删除磁盘上的文件。",
      remove: "从侧栏移除",
    },
  ]) {
    const app = await openHarness(
      missingProjectFixture({ uiPreferences: locale.uiPreferences }),
    );
    await app.waitFor("id:project-row-/work/gone");
    await app.waitUntil(() => app.texts().includes(locale.empty));
    expect(app.texts()).toContain(locale.badge);
    expect(app.texts()).toContain(locale.empty);
    expect(app.texts()).not.toContain("No sessions yet");
    expect(app.shows("id:project-new-chat-/work/gone")).toBe(false);
    expect(app.shows("id:project-empty-new-chat-/work/gone")).toBe(false);
    expect(app.shows("label:New conversation in gone")).toBe(false);
    if (app.shows("id:terminal-shell")) {
      expect(app.shows("id:project-remove-/work/gone")).toBe(true);
      expect(app.shows(`label:${locale.remove}`)).toBe(true);
      continue;
    }
    expect(app.shows("id:project-remove-/work/gone")).toBe(false);
    await app.hover("id:project-missing-badge-/work/gone");
    await app.waitFor(`text:${locale.hint}`);
    await app.hover("id:project-row-/work/gone");
    await app.waitFor("id:project-remove-/work/gone");
    await app.waitFor(`label:${locale.remove}`);
    await app.hover("id:composer-input");
    await app.waitUntil(() => app.shows("id:project-remove-/work/gone") === false);
    let tabs = 0;
    while (!app.shows("id:project-remove-/work/gone") && tabs < 40) {
      await app.keyboard.press("tab");
      tabs += 1;
    }
    expect(app.shows("id:project-remove-/work/gone")).toBe(true);
  }
});

test("missing project removal works from the visible button and context menu", async () => {
  const app = await openHarness(missingProjectFixture());
  await app.waitFor("id:project-row-/work/gone");
  const terminal = app.shows("id:terminal-shell");
  if (terminal) {
    expect(app.shows("id:project-remove-/work/gone")).toBe(true);
    await app.press("id:project-remove-/work/gone");
  } else {
    await app.hover("id:project-row-/work/gone");
    await app.waitFor("id:project-remove-/work/gone");
    await app.hover("id:project-remove-/work/gone");
    await app.waitFor("text:Remove from the sidebar");
    await app.press("id:project-remove-/work/gone");
  }
  await app.waitUntil(() => app.shows("id:project-row-/work/gone") === false);
  await app.waitUntil(() =>
    app
      .texts()
      .some((text) => text.includes("Removed from the sidebar; its sessions are kept.")),
  );

  if (terminal) {
    return;
  }
  const menu = await openHarness(missingProjectFixture());
  await menu.waitFor("id:project-row-/work/gone");
  await menu.rightClick("id:project-row-/work/gone");
  await menu.waitFor("label:Copy its path");
  expect(menu.shows("label:Refresh path")).toBe(true);
  expect(menu.shows("label:Remove from the sidebar")).toBe(true);
  expect(menu.shows("label:New conversation here")).toBe(false);
  await menu.press("label:Remove from the sidebar");
  await menu.waitUntil(() => menu.shows("id:project-row-/work/gone") === false);
});

test("removing a missing project keeps working when old sessions remain in all sessions view", async () => {
  const gone = session("gone-1", "Gone task", false, "gpt-test", undefined, {
    cwd: "/work/gone",
    branch: "",
  });
  const app = await openHarness({
    ...missingProjectFixture(),
    snapshot: snapshot({
      sessions: [gone],
      conversations: [],
      allSessions: true,
      activeId: null,
      title: "NEW CHAT",
      cwd: "/work/gone",
      projectRoot: "/work/gone",
      trusted: false,
      currentProject: {
        cwd: "/work/gone",
        name: "gone",
        root: "/work/gone",
        branch: "",
        trusted: false,
        exists: false,
        sessions: [],
      },
      profiles: [readyProfile()],
      models: {
        connection: "openai",
        loading: false,
        models: [{ id: "gpt-test" }],
        error: null,
      },
    }),
  });
  await app.waitFor("id:project-row-/work/gone");
  await app.waitFor("id:session-row-gone-1");
  if (app.shows("id:terminal-shell")) {
    await app.press("id:project-remove-/work/gone");
  } else {
    await app.hover("id:project-row-/work/gone");
    await app.waitFor("id:project-remove-/work/gone");
    await app.press("id:project-remove-/work/gone");
  }
  await app.waitUntil(() => app.shows("id:project-row-/work/gone") === false);
  expect(app.shows("id:session-row-gone-1")).toBe(false);
  await app.waitUntil(() =>
    app
      .texts()
      .some((text) => text.includes("Removed from the sidebar; its sessions are kept.")),
  );
});

test("missing project actions remain reachable in an 80x24 terminal", async () => {
  const app = await openHarness(missingProjectFixture(), { width: 640, height: 384 });
  await app.waitFor("id:composer-dock");
  if (!app.shows("id:terminal-shell")) {
    return;
  }
  if (!app.shows("id:sidebar")) {
    await app.press("label:Open navigation");
    await app.waitFor("text:Go anywhere");
    await app.keyboard.press("escape");
    await app.waitUntil(() => app.texts().includes("Go anywhere") === false);
    return;
  }
  await app.waitFor("id:project-row-/work/gone");
  expect(app.texts()).toContain("Missing directory");
  expect(app.texts()).toContain("Directory does not exist. Remove it from the sidebar.");
  expect(app.shows("id:project-remove-/work/gone")).toBe(true);
  const row = app.layout("id:project-row-/work/gone");
  const remove = app.layout("id:project-remove-/work/gone");
  expect(row).not.toBeNull();
  expect(remove).not.toBeNull();
  if (row && remove) {
    expect(remove.x + remove.width).toBeLessThanOrEqual(row.x + row.width + 0.5);
    expect(row.x + row.width).toBeLessThanOrEqual(640);
  }
  await app.press("id:project-remove-/work/gone");
  await app.waitUntil(() => app.shows("id:project-row-/work/gone") === false);
});

test("archived view exposes a hover or focus quick unarchive action", async () => {
  const app = await openHarness(
    activeFixture({
      archivedView: true,
      sessions: [
        ...sessions,
        session("s3", "Archived task", false, "gpt-test", undefined, { archived: true }),
      ],
    }),
  );
  await app.waitFor("id:session-row-s3");
  const terminal = app.shows("id:terminal-shell");

  if (terminal) {
    expect(app.shows("id:session-quick-archive-s3")).toBe(true);
    await app.press("id:session-quick-archive-s3");
  } else {
    expect(app.shows("id:session-quick-archive-s3")).toBe(false);
    await app.hover("id:session-row-s3");
    await app.waitFor("label:Unarchive conversation");
    await app.press("label:Unarchive conversation");
  }

  await app.waitFor("text:Back in the list");
  expect(app.shows("id:session-row-s3")).toBe(true);
  expect(app.texts()).not.toContain("archived · ");
});

test("section add actions stay quiet on desktop and remain directly reachable in the terminal", async () => {
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [],
      conversations: [],
      activeId: null,
      title: "NO SESSION",
      cwd: "",
      projectRoot: "",
      trusted: false,
      currentProject: {
        cwd: "",
        name: "",
        root: "",
        branch: "",
        trusted: false,
        exists: false,
        sessions: [],
      },
      profiles: [readyProfile()],
      models: {
        connection: "openai",
        loading: false,
        models: [{ id: "gpt-test" }],
        error: null,
      },
    }),
    pickedFolder: "/work/other",
    directories: {
      "/work/other": {
        exists: true,
        trusted: true,
        root: "/work/other",
        branch: "main",
      },
    },
  });
  await app.waitFor("id:sidebar");
  const terminal = app.shows("id:terminal-shell");
  const newNoProject = "label:New conversation without a project";
  const addProject = "label:Add a project";

  if (terminal) {
    expect(app.shows(newNoProject)).toBe(true);
    expect(app.shows(addProject)).toBe(true);
    await app.press(newNoProject);
    await app.waitFor("id:composer-input");
    await app.type("id:composer-input", "Terminal no project");
    await app.press("Send");
    await app.waitFor("text:ECHO Terminal no project");
    await app.press(addProject);
    await app.waitFor("text:Absolute path to the project folder.");
    await app.keyboard.press("escape");
  } else {
    expect(app.shows(newNoProject)).toBe(false);
    expect(app.shows(addProject)).toBe(false);
    await app.hover("id:section-conversations");
    await app.waitFor(newNoProject);
    await app.press(newNoProject);
    await app.waitFor("id:composer-input");
    await app.type("id:composer-input", "Desktop no project");
    await app.press("Send");
    await app.waitFor("text:ECHO Desktop no project");
    expect(app.shows("id:session-row-session-new-1")).toBe(true);

    await app.hover("id:section-projects");
    await app.waitFor(addProject);
    expect(app.shows(newNoProject)).toBe(false);
    await app.press(addProject);
    await app.waitFor("id:project-row-/work/other");

    await app.hover("id:composer-input");
    let tabs = 0;
    while (!app.shows(addProject) && tabs < 40) {
      await app.keyboard.press("tab");
      tabs = tabs + 1;
    }
    expect(app.shows(addProject)).toBe(true);
  }
});

test("tool output and diff load in the transcript and changes chip opens the panel", async () => {
  const app = await openHarness(
    activeFixture(
      { events: toolEvents, checkpoints: [baseCheckpoint] },
      { outputs: { [outputPath]: fullOutput }, patches: { "s1:1": patchText } },
    ),
  );
  await app.waitFor("id:tool-call");
  expect(app.texts()).toContain("$ cargo test");
  expect(app.texts()).toContain("1 file changed");

  await app.press("$ cargo test");
  await app.waitFor("text:Show full output");
  await app.press("Show full output");
  await app.waitFor("text:Hide output");
  expect(app.texts().join("\n")).toContain("FULL OUTPUT LINE 1");

  await app.press("Show diff");
  await app.waitFor("text:Hide diff");
  expect(app.texts().join("\n")).toContain("const next = 2");

  await app.press("1 files changed. Open changes panel.");
  await app.waitFor("id:changes-panel");
  expect(app.texts()).toContain("Changes");
  expect(app.texts().some((text) => text.includes("1 file"))).toBe(true);
});

test("running work fold stays open through live updates and completion", async () => {
  const initialEvents = [
    event("user", { turn: 1, text: "Wait" }),
    event("tool", {
      callId: "call-early",
      command: "sleep 5",
      description: "Long command",
      running: true,
      status: "running",
      step: 1,
      outputPath: "/tmp/dot-code/session/outputs/early.txt",
    }),
  ];
  const app = await openHarness(
    activeFixture(
      {
        events: initialEvents,
        sessions: [session("s1", "Fix login", true), session("s2", "Session B")],
        running: true,
        busy: true,
        status: "running",
      },
      {
        pushTimeline: [
          { afterMs: 900, kind: "thinking", text: "Late " },
          { afterMs: 1100, kind: "thinking", text: "thought" },
          {
            afterMs: 1700,
            kind: "event",
            event: event("tool", {
              callId: "call-late",
              command: "echo late",
              description: "Late command",
              running: true,
              status: "running",
              step: 2,
              outputPath: "/tmp/dot-code/session/outputs/late.txt",
            }),
          },
          {
            afterMs: 2000,
            kind: "event",
            event: event("tool", {
              callId: "call-late-2",
              command: "echo later",
              description: "Later command",
              running: true,
              status: "running",
              step: 3,
              outputPath: "/tmp/dot-code/session/outputs/later.txt",
            }),
          },
          { afterMs: 2400, kind: "assistant", text: "Stream " },
          { afterMs: 2600, kind: "assistant", text: "reply" },
          { afterMs: 3100, kind: "finish", status: "completed" },
        ],
      },
    ),
  );
  await app.waitFor("id:work-fold");
  await app.press("id:work-fold-toggle");
  await app.waitFor("id:work-fold-body");
  await app.waitFor("text:Late command");
  expect(app.shows("id:work-fold-body")).toBe(true);
  await app.waitFor("text:Later command");
  expect(app.shows("id:work-fold-body")).toBe(true);
  await app.waitFor("text:Stream reply");
  expect(app.shows("id:work-fold-body")).toBe(true);
  expect(app.count("id:transcript-thinking")).toBe(1);
  await app.waitFor("label:Worked");
  expect(app.shows("id:work-fold-body")).toBe(true);
  expect(app.shows("id:work-fold-body") && app.texts().includes("Late command")).toBe(true);
  await app.press("Long command");
  await app.waitFor("id:tool-call-body");
  await app.press("id:session-row-s2 >> role:button >> nth=0");
  await app.waitUntil(() => app.shows("id:work-fold-body") === false);
  await app.press("id:session-row-s1 >> role:button >> nth=0");
  await app.waitFor("id:work-fold-body");
  expect(app.texts()).toContain("Late command");
});

test("worked and tool blocks use flat chrome without nested borders", async () => {
  const workedEvents = [
    event("user", { turn: 1, text: "Run the checks" }),
    event("assistant", { text: "Working on it." }),
    toolEvents[2],
    event("assistant", { text: "Done." }),
  ];
  const app = await openHarness(
    activeFixture(
      { events: workedEvents, checkpoints: [baseCheckpoint] },
      { outputs: { [outputPath]: fullOutput }, patches: { "s1:1": patchText } },
    ),
  );
  await app.waitFor("id:work-fold");
  await app.press("id:work-fold-toggle");
  await app.waitFor("text:$ cargo test");
  await app.press("$ cargo test");
  await app.waitFor("text:Show full output");
  await app.press("Show full output");
  await app.waitFor("text:Hide output");

  expect(app.texts()).not.toContain("1 command");
  const fold = app.viewStyle("id:work-fold");
  expect(fold).not.toBeNull();
  expect(fold!.borderWidths ?? null).toBeNull();
  expect(fold!.backgroundColor ?? null).toBeNull();

  const foldBody = app.viewStyle("id:work-fold-body");
  expect(foldBody).not.toBeNull();
  expect(foldBody!.borderWidths ?? null).toBeNull();
  expect(foldBody!.backgroundColor ?? null).toBeNull();

  const foldAssistant = app.viewStyle("id:work-fold-assistant");
  expect(foldAssistant).not.toBeNull();
  expect(foldAssistant!.borderWidths ?? null).toBeNull();
  expect(foldAssistant!.backgroundColor ?? null).toBeNull();

  const tool = app.viewStyle("id:tool-call");
  expect(tool).not.toBeNull();
  expect(tool!.backgroundColor ?? null).toBeNull();
  expect(tool!.borderWidths?.[0] ?? 0).toBe(0);
  expect(tool!.borderWidths?.[1] ?? 0).toBe(0);
  expect(tool!.borderWidths?.[2] ?? 0).toBe(0);
  expect(tool!.borderWidths?.[3] ?? 0).toBe(2);

  const toolBody = app.viewStyle("id:tool-call-body");
  expect(toolBody).not.toBeNull();
  expect(toolBody!.borderWidths ?? null).toBeNull();
  expect(toolBody!.backgroundColor ?? null).toBeNull();

  const output = app.viewStyle("id:tool-call-output");
  expect(output).not.toBeNull();
  expect(output!.borderWidths ?? null).toBeNull();
  expect(output!.backgroundColor ?? null).toBeNull();
});

test("rewind returns the user message to the composer and updates the session", async () => {
  const app = await openHarness(
    activeFixture(
      { events: toolEvents, checkpoints: [baseCheckpoint] },
      {
        rewinds: {
          "s1:cp-1": {
            preview: {
              files: [
                {
                  path: "src/app.ts",
                  status: "restore",
                  added: 2,
                  removed: 1,
                  binary: false,
                  detail: "restore",
                },
              ],
              overwriteCount: 0,
              canRewind: true,
            },
          },
        },
      },
    ),
  );
  await app.waitFor("label:Go back to before this message");
  await app.press("label:Go back to before this message");
  await app.waitFor("text:Go back to before this message?");
  await app.waitFor("text:Files affected since “Turn 1”");
  await app.press("Confirm");
  await app.waitFor("text:Rewound. The message is back in the composer.");
  expect(app.value("id:composer-input")).toBe("Run the checks");
  expect(app.texts()).not.toContain("Run the checks");
});

test("side drawer files browse, preview and git diff render in the panel", async () => {
  const readme: FileBrowseRow = {
    ok: true,
    root: "work",
    rootPath: "/work/dot-code",
    folder: ".",
    relative: "",
    items: [
      {
        name: "src",
        path: "src",
        relative: "src",
        directory: true,
        size: 0,
        modified: null,
      },
      {
        name: "README.md",
        path: "README.md",
        relative: "README.md",
        directory: false,
        size: 120,
        modified: "2026-12-20T09:00:00Z",
      },
    ],
  };
  const content: FileContentRow = {
    ok: true,
    root: "work",
    path: "README.md",
    absPath: "/work/dot-code/README.md",
    name: "README.md",
    kind: "markdown",
    size: 120,
    mime: "text/markdown",
    content: "# Hello\nreadme body",
    truncated: false,
  };
  const files: GitFileRow[] = [
    {
      path: "src/app.ts",
      index: "M",
      worktree: "M",
      staged: false,
      unstaged: true,
      untracked: false,
      added: 2,
      removed: 1,
      binary: false,
    },
  ];
  const app = await openHarness(
    activeFixture(
      {
        git: {
          ...EMPTY_SNAPSHOT.git,
          available: true,
          isRepo: true,
          root: "/work/dot-code",
          branch: "main",
          dirty: true,
          unstagedCount: 1,
        },
      },
      {
        fileListings: {
          "work:.": readme,
          "work:src": {
            ok: true,
            root: "work",
            rootPath: "/work/dot-code",
            folder: "/work/dot-code/src",
            relative: "src",
            items: [
              {
                name: "app.ts",
                path: "src/app.ts",
                relative: "app.ts",
                directory: false,
                size: 40,
                modified: "2026-12-19T09:00:00Z",
              },
            ],
          },
        },
        fileContents: { "work:README.md": content },
        git: {
          files,
          diff: { "src/app.ts": patchText },
          log: [
            {
              hash: "abc123",
              shortHash: "abc123",
              subject: "Initial commit",
              author: "Tester",
              date: "2026-12-20",
            },
          ],
          branches: [{ name: "main", current: true, merged: true }],
          remotes: [{ name: "origin", url: "https://example.test/dot-code" }],
        },
      },
    ),
  );
  await app.waitFor("id:main-header");

  await app.press("label:Workspace menu");
  await app.press("Files");
  await app.waitFor("id:side-drawer");
  expect(app.shows("id:sidebar")).toBe(true);
  expect(app.layout("id:sidebar")!.width).toBe(264);
  const drawer = app.layout("id:side-drawer");
  expect(drawer).not.toBeNull();
  expect(drawer!.width).toBe(drawerWidthFor(app));
  expect(app.shows("id:files-tree")).toBe(true);
  expect(app.texts()).toContain("README.md");
  expect(app.texts()).toContain("src");

  await app.press("src");
  await app.waitFor("text:app.ts");
  expect(app.texts()).toContain("app.ts");
  await app.press("label:Refresh panel");
  await app.waitFor("text:app.ts");
  await app.press("src");
  await app.waitUntil(() => app.texts().includes("app.ts") === false);
  await app.press("src");
  await app.waitFor("text:app.ts");

  await app.press("README.md");
  await app.waitFor("text:readme body");
  expect(app.texts().some((text) => text.includes("readme body"))).toBe(true);

  await app.press("Files");
  await app.waitFor("id:files-tree");
  await app.press("README.md");
  await app.waitFor("text:readme body");
  await app.press("Files");
  await app.waitFor("label:Git panel");
  await app.press("label:Git panel");
  await app.waitFor("id:git-panel");
  await app.waitFor("text:src/app.ts");
  await app.waitFor("text:const next = 2;");
  expect(app.texts()).toContain("const next = 2;");

  await app.press("label:History tab");
  await app.waitFor("text:Initial commit");
  expect(app.texts()).toContain("Initial commit");
});

test("files tree expands folders, sorts, filters changed files and opens row menus", async () => {
  const rootListing: FileBrowseRow = {
    ok: true,
    root: "work",
    rootPath: "/work/dot-code",
    folder: "/work/dot-code",
    relative: ".",
    items: [
      {
        name: "src",
        path: "src",
        relative: "src/",
        directory: true,
        size: 0,
        modified: "2026-12-18T09:00:00Z",
      },
      {
        name: "alpha.md",
        path: "alpha.md",
        relative: "alpha.md",
        directory: false,
        size: 12,
        modified: "2026-12-21T09:00:00Z",
      },
      {
        name: "beta.ts",
        path: "beta.ts",
        relative: "beta.ts",
        directory: false,
        size: 20,
        modified: "2026-12-19T09:00:00Z",
      },
      {
        name: "zeta.ts",
        path: "zeta.ts",
        relative: "zeta.ts",
        directory: false,
        size: 30,
        modified: "2026-12-20T09:00:00Z",
      },
    ],
  };
  const srcListing: FileBrowseRow = {
    ok: true,
    root: "work",
    rootPath: "/work/dot-code",
    folder: "/work/dot-code/src",
    relative: "src",
    items: [
      {
        name: "app.ts",
        path: "src/app.ts",
        relative: "app.ts",
        directory: false,
        size: 40,
        modified: "2026-12-19T09:00:00Z",
      },
    ],
  };
  const alphaContent: FileContentRow = {
    ok: true,
    root: "work",
    path: "alpha.md",
    absPath: "/work/dot-code/alpha.md",
    name: "alpha.md",
    kind: "markdown",
    size: 12,
    mime: "text/markdown",
    content: "# Alpha\nalpha body",
    truncated: false,
  };
  const app = await openHarness(
    activeFixture(
      { events: [], checkpoints: [baseCheckpoint] },
      {
        fileListings: { "work:.": rootListing, "work:src": srcListing },
        fileContents: { "work:alpha.md": alphaContent },
      },
    ),
  );
  await app.waitFor("id:composer-dock");
  await app.press("label:Workspace menu");
  await app.press("Files");
  await app.waitFor("id:files-tree");

  const y = (label: string) => app.layout(`label:${label}`)!.y;
  expect(y("src")).toBeLessThan(y("alpha.md"));
  expect(y("alpha.md")).toBeLessThan(y("beta.ts"));
  expect(y("beta.ts")).toBeLessThan(y("zeta.ts"));

  await app.press("label:Folder actions");
  await app.press("Recently modified");
  expect(y("src")).toBeLessThan(y("alpha.md"));
  expect(y("alpha.md")).toBeLessThan(y("zeta.ts"));
  expect(y("zeta.ts")).toBeLessThan(y("beta.ts"));

  await app.press("label:Folder actions");
  await app.press("Changed files");
  await app.waitFor("text:app.ts");
  expect(app.texts()).toContain("M");
  expect(app.texts()).toContain("+2");
  expect(app.texts()).toContain("-1");
  expect(app.texts()).not.toContain("alpha.md");

  await app.press("label:Folder actions");
  await app.press("All files");
  await app.waitFor("text:alpha.md");

  await app.press("label:File actions: alpha.md");
  await app.waitFor("text:Preview in sidebar");
  await app.press("Preview in sidebar");
  await app.waitFor("id:file-preview");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("alpha body")),
  );
  expect(app.texts().some((text) => text.includes("alpha body"))).toBe(true);
});

test("image file preview adapts to the active dialect", async () => {
  const listing: FileBrowseRow = {
    ok: true,
    root: "work",
    rootPath: "/work/dot-code",
    folder: ".",
    relative: "",
    items: [
      {
        name: "shot.png",
        path: "shot.png",
        relative: "shot.png",
        directory: false,
        size: 10,
        modified: "2026-12-20T09:00:00Z",
      },
    ],
  };
  const imageContent: FileContentRow = {
    ok: true,
    root: "work",
    path: "shot.png",
    absPath: "/work/dot-code/shot.png",
    name: "shot.png",
    kind: "image",
    size: 10,
    mime: "image/png",
    dataUrl: "data:image/png;base64,iVBORw0KGgo=",
    truncated: false,
  };
  const app = await openHarness(
    activeFixture(
      {},
      {
        fileListings: { "work:.": listing },
        fileContents: { "work:shot.png": imageContent },
      },
    ),
  );
  await app.waitFor("id:composer-dock");
  const terminal = app.shows("id:terminal-shell");
  await app.press("label:Workspace menu");
  await app.press("Files");
  await app.waitFor("id:side-drawer");
  await app.waitFor("id:files-tree");
  await app.press("shot.png");
  await app.waitFor("id:image-lightbox");
  expect(app.texts()).toContain("shot.png");
  if (terminal) {
    expect(app.texts().some((text) => text.includes("unavailable in the terminal"))).toBe(true);
    expect(app.texts()).not.toContain("Zoom in");
    expect(app.shows("Download image")).toBe(false);
  } else {
    expect(app.texts()).toContain("Zoom in");
    expect(app.shows("label:Download image")).toBe(true);
  }
  await app.press("Close image preview");
  await app.waitUntil(() => app.shows("id:image-lightbox") === false);
});

test("settings pages, progress toggle and trash restore work", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        trash: [
          {
            id: "deleted-1",
            title: "Old task",
            cwd: "/work/dot-code",
            deletedAt: "2026-12-19T10:00:00Z",
          },
        ],
      },
    ),
  );
  await app.waitFor("id:sidebar");

  await app.press("Settings");
  await app.waitFor("id:settings-window");
  expect(app.layout("id:settings-window")!.width).toBe(
    app.shows("id:terminal-shell") ? layoutWidthFor(app, 1280) : 900,
  );
  expect(app.texts()).toContain("General");

  await app.press("label:Progress updates");
  await app.waitFor("text:Progress updates disabled.");
  expect(app.texts()).toContain("Progress updates disabled.");

  await app.press("label:Trash settings");
  await app.waitFor("text:Old task");
  expect(app.texts()).toContain("Old task");
  await app.press("Restore");
  await app.waitFor("text:Conversation restored.");
  await app.waitFor("text:Trash is empty");
  expect(app.texts()).toContain("Trash is empty");

  await app.press("label:Close settings");
  await app.waitUntil(() => app.shows("id:settings-window") === false);
  expect(app.shows("id:active-title")).toBe(true);
  expect(app.texts().some((text) => text.includes("Old task"))).toBe(true);
});

test("command palette switches sessions and shortcuts toggle chrome", async () => {
  const eventsBySession = {
    s1: [event("assistant", { text: "First session" })],
    s2: [event("assistant", { text: "Session B selected" })],
  };
  const app = await openHarness(activeFixture({ events: eventsBySession.s1 }, { eventsBySession }));
  await app.waitFor("id:sidebar");

  await app.keyboard.press("mod+b");
  await app.waitUntil(() => app.shows("id:sidebar") === false);
  expect(app.shows("id:sidebar")).toBe(false);
  await app.keyboard.press("mod+b");
  await app.waitFor("id:sidebar");

  await app.keyboard.press("mod+k");
  await app.waitFor("text:Go anywhere");
  await app.type("label:Go anywhere", "Session B");
  await app.wait(250);
  await app.keyboard.press("enter");
  await app.waitFor("text:Session B selected");
  expect(app.texts()).toContain("Session B selected");

  await app.keyboard.press("mod+alt+b");
  await app.waitFor("id:side-drawer");
  expect(app.layout("id:side-drawer")!.width).toBe(drawerWidthFor(app));
  await app.keyboard.press("mod+alt+b");
  await app.waitUntil(() => app.shows("id:side-drawer") === false);

  await app.keyboard.press("mod+,");
  await app.waitFor("id:settings-window");
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.shows("id:settings-window") === false);
});

test("terminal dock opens a terminal for the active conversation", async () => {
  const app = await openHarness(activeFixture());
  await app.waitFor("id:composer-dock");
  const terminal = app.shows("id:terminal-shell");
  if (terminal) {
    await app.type("id:composer-input", "first line");
    await app.keyboard.press("ctrl+j");
    await app.waitUntil(() =>
      (app.value("id:composer-input") ?? "").includes("first line\n"),
    );
    expect(app.shows("id:terminal-dock")).toBe(false);
    return;
  }

  await app.keyboard.press("mod+j");
  await app.waitFor("id:terminal-dock");
  await app.waitFor("label:Terminal");
  expect(app.texts()).toContain("Terminal");
  expect(app.shows("label:New terminal")).toBe(true);
  expect(app.shows("label:Hide the terminal")).toBe(true);

  await app.press("label:Hide the terminal");
  await app.waitUntil(() => app.shows("id:terminal-dock") === false);
});

test("closing a running terminal asks before stopping its process", async () => {
  const app = await openHarness(activeFixture());
  await app.waitFor("id:composer-dock");
  if (app.shows("id:terminal-shell")) {
    return;
  }

  await app.keyboard.press("mod+j");
  await app.waitFor("id:terminal-dock");
  await app.waitFor("label:Close Terminal");

  await app.press("label:Close Terminal");
  await app.waitFor("id:terminal-close-confirm");
  expect(app.texts()).toContain(
    "Close this running terminal? Its process will stop. (Terminal)",
  );

  await app.press("label:Cancel");
  await app.waitUntil(() => app.shows("id:terminal-close-confirm") === false);

  await app.press("label:Close Terminal");
  await app.waitFor("id:terminal-close-confirm");
  await app.press("label:Close running terminal");
  await app.waitUntil(() => app.shows("id:terminal-dock") === false);
});

test("activity panel lists unread conversations and marks them reviewed", async () => {
  const app = await openHarness(
    activeFixture({
      inbox: {
        available: true,
        reason: null,
        unreadCount: 1,
        messages: [
          {
            id: "m1",
            sessionId: "s2",
            sender: "assistant",
            body: "Finished summary",
            time: "2026-12-19T10:05:00Z",
            unread: true,
            kind: "assistant",
            eventSeq: 2,
          },
        ],
      },
    }),
  );
  await app.waitFor("id:sidebar");
  await app.press("label:Activity: running and unread conversations");
  await app.waitFor("id:activity-panel");
  await app.waitFor("text:Finished summary");
  expect(app.texts()).toContain("Session B");
  expect(app.texts()).toContain("Finished summary");

  await app.press("Needs review conversations");
  await app.waitFor("label:Mark reviewed");
  await app.press("Mark reviewed");
  await app.waitFor("text:All caught up");
  expect(app.texts()).toContain("All caught up");
  expect(app.texts()).not.toContain("Finished summary");
});

test("activity opens as a side panel tab and stays in sync with the sidebar", async () => {
  const app = await openHarness(activeFixture(), undefined, { platform: "linux" });
  await app.waitFor("id:sidebar");
  await app.press("label:Activity: running and unread conversations");
  await app.waitFor("id:activity-panel");
  for (const label of [
    "Changes panel",
    "Files panel",
    "Git panel",
    "Preview panel",
    "Activity panel",
  ]) {
    expect(app.shows(`label:${label}`)).toBe(true);
  }
  expect(String(app.accessibility("label:Activity panel")?.selected)).toBe("true");
  expect(
    String(
      app.accessibility(
        "label:Activity: running and unread conversations",
      )?.selected,
    ),
  ).toBe("true");

  await app.press("label:Files panel");
  await app.waitFor("id:files-panel");
  expect(String(app.accessibility("label:Files panel")?.selected)).toBe("true");
  expect(String(app.accessibility("label:Activity panel")?.selected)).not.toBe(
    "true",
  );
  expect(
    String(
      app.accessibility(
        "label:Activity: running and unread conversations",
      )?.selected,
    ),
  ).not.toBe("true");

  await app.press("label:Files panel");
  await app.keyboard.press("right");
  await app.waitUntil(
    () => String(app.accessibility("label:Git panel")?.selected) === "true",
  );
  expect(String(app.accessibility("label:Git panel")?.selected)).toBe("true");
  await app.keyboard.press("end");
  await app.waitFor("id:activity-panel");
  expect(String(app.accessibility("label:Activity panel")?.selected)).toBe("true");
  expect(
    String(
      app.accessibility(
        "label:Activity: running and unread conversations",
      )?.selected,
    ),
  ).toBe("true");
  await app.keyboard.press("right");
  await app.waitFor("id:changes-panel");
  expect(String(app.accessibility("label:Changes panel")?.selected)).toBe(
    "true",
  );
  expect(
    String(
      app.accessibility(
        "label:Activity: running and unread conversations",
      )?.selected,
    ),
  ).not.toBe("true");
  await app.keyboard.press("left");
  await app.waitFor("id:activity-panel");
  expect(String(app.accessibility("label:Activity panel")?.selected)).toBe("true");
  expect(
    String(
      app.accessibility(
        "label:Activity: running and unread conversations",
      )?.selected,
    ),
  ).toBe("true");
});

test("activity tab hides during file preview and returns when browsing files", async () => {
  const app = await openHarness(filesPreviewFixture());
  await app.waitFor("id:composer-dock");
  await app.press("label:Workspace menu");
  await app.press("Files");
  await app.waitFor("id:files-tree");
  expect(app.shows("label:Activity panel")).toBe(true);
  expect(String(app.accessibility("label:Files panel")?.selected)).toBe("true");

  await app.press("main.rs");
  await app.waitFor("id:file-preview");
  expect(app.shows("label:Activity panel")).toBe(false);
  expect(app.shows("label:Browse files")).toBe(true);

  await app.press("label:Browse files");
  await app.waitFor("id:files-tree");
  expect(app.shows("label:Activity panel")).toBe(true);
  expect(String(app.accessibility("label:Files panel")?.selected)).toBe("true");
});

test("activity side panel tabs fit an 80x24 terminal", async () => {
  const app = await openHarness(activeFixture(), { width: 640, height: 384 });
  await app.waitFor("id:composer-dock");
  const terminal = app.shows("id:terminal-shell");
  if (terminal) {
    expect(app.shows("id:sidebar")).toBe(false);
  }
  await app.keyboard.press("mod+k");
  await app.waitFor("text:Go anywhere");
  await app.type("label:Go anywhere", "Activity");
  await app.press("label:Activity");
  await app.waitFor("id:activity-panel");
  expect(String(app.accessibility("label:Activity panel")?.selected)).toBe("true");
  if (terminal) {
    const drawer = app.layout("id:side-drawer")!;
    const right = drawer.x + drawer.width;
    for (const label of [
      "Changes panel",
      "Files panel",
      "Git panel",
      "Preview panel",
      "Activity panel",
    ]) {
      const frame = app.layout(`label:${label}`);
      expect(frame).not.toBeNull();
      expect(frame!.x).toBeGreaterThanOrEqual(drawer.x);
      expect(frame!.x + frame!.width).toBeLessThanOrEqual(right + 1);
    }
    const refresh = app.layout("label:Refresh panel");
    expect(refresh).not.toBeNull();
    expect(refresh!.x + refresh!.width).toBeLessThanOrEqual(right + 1);
  }
});

test("context panel shows readings and file, preview validates its address", async () => {
  const app = await openHarness(
    activeFixture(
      {
        contextWindow: 128000,
        contextTokens: 4200,
        contextDetails: {
          estimatedTokens: 4200,
          breakdown: {
            systemTokens: 1000,
            toolSchemaTokens: 200,
            toolResultTokens: 500,
            messageTokens: 2500,
            imageTokens: 0,
          },
          freeTokens: 123800,
          cacheReadTokens: 640,
          compactionThresholdTokens: 100000,
          manualCompactionAvailable: false,
          tokensSource: "provider_usage",
        },
      },
      { contexts: { s1: '{"system":"context body"}' } },
    ),
  );
  await app.waitFor("id:active-title");

  await app.press("label:Session menu");
  await app.press("Look inside the model's context");
  await app.waitFor("id:side-drawer");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("tokens in context of 128.0K")),
  );
  expect(app.texts().join("\n")).toContain("Context size reported by provider usage.");
  expect(app.texts().join("\n")).toContain("Cache read 640");
  await app.waitFor("label:Model context file");
  expect(app.texts().join("\n")).toContain("context body");

  await app.press("label:Close the side panel");
  await app.waitUntil(() => app.shows("id:side-drawer") === false);

  await app.press("label:Show the side panel");
  await app.waitFor("id:side-drawer");
  await app.press("label:Preview panel");
  await app.waitFor("id:preview-panel");
  await app.type("label:Development server URL", "https://example.com:3000");
  await app.keyboard.press("enter");
  await app.waitFor("text:Use an address on this computer: localhost or 127.0.0.1.");
  expect(app.texts()).toContain("Use an address on this computer: localhost or 127.0.0.1.");
  await app.clear("label:Development server URL");
  await app.type("label:Development server URL", "http://user:pw@localhost:3000");
  await app.keyboard.press("enter");
  await app.waitFor(
    "text:Credentials are not allowed in the preview address.",
  );
  expect(app.texts()).toContain(
    "Credentials are not allowed in the preview address.",
  );
});

test("unknown context window shows token counts without a fake percentage", async () => {
  const app = await openHarness(
    activeFixture(
      {
        contextWindow: null,
        contextTokens: 4200,
        contextDetails: {
          estimatedTokens: 4200,
          breakdown: {
            systemTokens: 1000,
            toolSchemaTokens: 200,
            toolResultTokens: 500,
            messageTokens: 2500,
            imageTokens: 0,
          },
          freeTokens: null,
          cacheReadTokens: 640,
          compactionThresholdTokens: null,
          manualCompactionAvailable: false,
          tokensSource: "estimated",
        },
      },
      { contexts: { s1: '{"system":"context body"}' } },
    ),
  );
  await app.waitFor("id:active-title");
  await app.waitUntil(() => app.texts().some((text) => text.includes("4.2K ctx")));
  expect(app.texts().some((text) => text.includes("4.2K /"))).toBe(false);

  await app.press("label:Session menu");
  await app.press("Look inside the model's context");
  await app.waitFor("id:side-drawer");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("4.2K tokens in context")),
  );
  expect(app.texts().some((text) => text.includes("tokens in context of"))).toBe(false);
  expect(app.texts().join("\n")).toContain("Context size is a local estimate.");

  await app.press("label:Close the side panel");
  await app.waitUntil(() => app.shows("id:side-drawer") === false);
});

test("model picker applies model and reasoning effort in two steps, and attach file prompt adds a file", async () => {
  const catalog = [
    { id: "gpt-test", reasoning_efforts: ["low", "medium"] },
    { id: "gpt-pro", reasoning_efforts: ["medium", "high"] },
  ];
  const app = await openHarness(
    activeFixture(
      {
        reasoningEffort: null,
        reasoningEfforts: ["low", "medium"],
        models: {
          connection: "openai",
          loading: false,
          models: catalog,
          error: null,
        },
      },
      {
        modelCatalog: { openai: catalog },
        attachments: {
          "/work/dot-code/notes.txt": {
            ok: true,
            attachment: {
              name: "notes.txt",
              path: "/work/dot-code/notes.txt",
              mime: "text/plain",
              kind: "text",
              size: 12,
              text: "hello notes",
              truncated: false,
            },
          },
        },
      },
    ),
  );
  await app.waitFor("id:composer-dock");

  await app.press("label:Model gpt-test. Open model and reasoning effort picker.");
  await app.waitFor("id:model-picker-view-model");
  expect(app.texts()).toContain("Select Model and Effort");
  expect(app.texts()).toContain("(current)");
  await app.press("label:Use model gpt-pro");
  await app.waitFor("id:model-picker-view-reasoning");
  expect(app.texts()).toContain("Select Reasoning Level for gpt-pro");
  expect(app.shows("label:Use default reasoning effort")).toBe(true);
  expect(app.shows("label:Reasoning effort MEDIUM")).toBe(true);
  expect(app.shows("label:Reasoning effort HIGH")).toBe(true);
  expect(app.shows("label:Reasoning effort LIGHT")).toBe(false);
  await app.press("label:Reasoning effort HIGH");
  await app.waitFor("id:model-picker-view-reasoning", { state: "gone" });
  await app.waitFor("label:Model gpt-pro. Open model and reasoning effort picker.");
  await app.waitUntil(() =>
    app.texts().some(
      (text) => text.includes("Model set to gpt-pro") && text.includes("Reasoning effort set to HIGH"),
    ),
  );
  expect(app.texts()).toContain("HIGH");

  await app.press("label:Attach images or files");
  await app.press("Attach file by path…");
  await app.waitFor("text:Attach file");
  await app.type("label:Attach file", "/work/dot-code/notes.txt");
  await app.press("Attach");
  await app.waitFor("text:notes.txt");
  expect(app.texts()).toContain("notes.txt");
  expect(app.shows("label:Attached text notes.txt")).toBe(true);
});

test("favorite stars toggle grouping, persist and do not select the model", async () => {
  const fixture = activeFixture(
    {
      models: {
        connection: "openai",
        loading: false,
        models: [{ id: "gpt-test" }, { id: "gpt-pro" }],
        error: null,
      },
    },
    {
      modelCatalog: {
        openai: [{ id: "gpt-test" }, { id: "gpt-pro" }],
      },
    },
  );
  const app = await openHarness(fixture);
  await app.waitFor("id:composer-dock");
  await app.press("label:Model gpt-test. Open model and reasoning effort picker.");
  await app.waitFor("label:Add gpt-pro to favorites");
  await app.press("label:Add gpt-pro to favorites");
  await app.waitFor("label:Remove gpt-pro from favorites");
  expect(app.shows("id:model-picker-view-model")).toBe(true);
  expect(app.shows("label:Model gpt-test. Open model and reasoning effort picker.")).toBe(true);
  expect(String(app.accessibility("label:Use model gpt-test")?.selected)).toBe("true");
  expect(app.texts()).toContain("FAVORITES");
  expect(app.texts()).toContain("★");
  expect(app.shows("label:Remove gpt-pro from favorites")).toBe(true);
  await app.waitUntil(() =>
    (app.storage()["dotcode.modelFavorites"] ?? "").includes("gpt-pro"),
  );
  const reopened = await open("./tests/Harness.tsx", {
    width: 1280,
    height: 800,
    platform: "macos",
    host: { params: { fixture: JSON.stringify(fixture) } },
    storage: app.storage(),
  });
  await reopened.waitFor("id:composer-dock");
  await reopened.press("label:Model gpt-test. Open model and reasoning effort picker.");
  await reopened.waitFor("label:Remove gpt-pro from favorites");
  expect(reopened.texts()).toContain("FAVORITES");
  expect(reopened.texts()).toContain("★");
  await reopened.press("label:Remove gpt-pro from favorites");
  await reopened.waitFor("label:Add gpt-pro to favorites");
  expect(reopened.shows("label:Remove gpt-pro from favorites")).toBe(false);
  expect(reopened.texts()).toContain("☆");
});

test("two-step reasoning picker stages models, separates advanced efforts and keeps state on escape", async () => {
  const catalog = [
    { id: "gpt-test", reasoning_efforts: ["low", "medium"] },
    { id: "gpt-pro", reasoning_efforts: ["medium", "high", "xhigh", "max", "ultra"] },
  ];
  const app = await openHarness(
    activeFixture(
      {
        reasoningEffort: null,
        reasoningEfforts: ["low", "medium"],
        models: { connection: "openai", loading: false, models: catalog, error: null },
      },
      { modelCatalog: { openai: catalog } },
    ),
  );
  await app.waitFor("id:composer-dock");
  await app.press("label:Model gpt-test. Open model and reasoning effort picker.");
  await app.waitFor("id:model-picker-view-model");
  expect(app.texts()).toContain("Select Model and Effort");

  await app.type("label:Search models", "gpt-pro");
  await app.waitFor("label:Use model gpt-pro");
  expect(app.shows("id:model-picker-view-reasoning")).toBe(false);
  expect(app.shows("label:Model gpt-test. Open model and reasoning effort picker.")).toBe(true);
  await app.keyboard.press("enter");
  await app.waitFor("id:model-picker-view-reasoning");
  expect(app.texts()).toContain("Select Reasoning Level for gpt-pro");
  expect(app.texts()).toContain("(default)");
  expect(app.texts()).not.toContain("(current)");
  expect(app.texts()).toContain("MEDIUM");
  expect(app.texts()).toContain("HIGH");
  expect(app.texts()).toContain("EXTRA HIGH");
  expect(app.texts()).not.toContain("MAX");
  expect(app.texts()).not.toContain("ULTRA");
  expect(app.shows("label:More reasoning options")).toBe(true);

  await app.keyboard.press("escape");
  await app.waitFor("id:model-picker-view-model");
  expect(app.shows("label:Model gpt-test. Open model and reasoning effort picker.")).toBe(true);
  await app.keyboard.press("enter");
  await app.waitFor("id:model-picker-view-reasoning");
  expect(app.texts()).toContain("Select Reasoning Level for gpt-pro");

  await app.keyboard.press("end");
  await app.keyboard.press("home");
  await app.keyboard.press("end");
  await app.keyboard.press("enter");
  await app.waitFor("id:model-picker-view-advanced");
  expect(app.texts()).toContain("Advanced Reasoning");
  expect(app.texts()).toContain("⚠ Consumes usage limits faster");
  expect(app.shows("label:Reasoning effort MAX")).toBe(true);
  expect(app.shows("label:Reasoning effort ULTRA")).toBe(true);

  await app.keyboard.press("escape");
  await app.waitFor("id:model-picker-view-reasoning");
  await app.keyboard.press("escape");
  await app.waitFor("id:model-picker-view-model");
  expect(app.shows("label:Model gpt-test. Open model and reasoning effort picker.")).toBe(true);

  await app.keyboard.press("enter");
  await app.waitFor("id:model-picker-view-reasoning");
  await app.keyboard.press("end");
  await app.keyboard.press("enter");
  await app.waitFor("id:model-picker-view-advanced");
  await app.keyboard.press("home");
  await app.keyboard.press("enter");
  await app.waitFor("id:model-picker-view-advanced", { state: "gone" });
  await app.waitFor("label:Model gpt-pro. Open model and reasoning effort picker.");
  await app.waitUntil(() =>
    app.texts().some(
      (text) => text.includes("Model set to gpt-pro") && text.includes("Reasoning effort set to MAX"),
    ),
  );
  expect(app.texts()).toContain("MAX");

  await app.type("id:composer-input", "/effort");
  await app.keyboard.press("enter");
  await app.waitFor("id:model-picker-view-reasoning");
  expect(app.texts()).toContain("Select Reasoning Level for gpt-pro");
  expect(app.texts()).toContain("(current)");
  await app.keyboard.press("enter");
  await app.waitFor("id:model-picker-view-advanced");
  expect(app.texts()).toContain("(current)");
  await app.press("label:Reasoning effort ULTRA");
  await app.waitFor("id:model-picker-view-advanced", { state: "gone" });
  await app.waitFor("label:Model gpt-pro. Open model and reasoning effort picker.");
  await app.waitFor("text:Reasoning effort set to ULTRA");
  expect(app.texts()).toContain("ULTRA");
});

test("model picker directly applies single-effort and fixed models, clamps, and retains failure state", async () => {
  const catalog = [
    { id: "gpt-test", reasoning_efforts: ["low", "medium", "high"] },
    { id: "gpt-single", reasoning_efforts: ["high"] },
    { id: "gpt-fixed", reasoning_efforts: [] },
  ];
  const app = await openHarness(
    activeFixture(
      {
        reasoningEffort: "medium",
        reasoningEfforts: ["low", "medium", "high"],
        models: { connection: "openai", loading: false, models: catalog, error: null },
      },
      { modelCatalog: { openai: catalog } },
    ),
  );
  await app.waitFor("id:composer-dock");
  await app.press("label:Model gpt-test. Open model and reasoning effort picker.");
  await app.waitFor("id:model-picker-view-model");
  await app.press("label:Use model gpt-single");
  await app.waitFor("id:model-picker-view-model", { state: "gone" });
  await app.waitFor("label:Model gpt-single. Open model and reasoning effort picker.");
  await app.waitUntil(() => app.texts().some((text) => text.includes("MEDIUM") && text.includes("HIGH")));
  expect(app.texts()).toContain("HIGH");

  await app.press("label:Model gpt-single. Open model and reasoning effort picker.");
  await app.waitFor("id:model-picker-view-model");
  await app.press("label:Use model gpt-fixed");
  await app.waitFor("label:Model gpt-fixed. Open model and reasoning effort picker.");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("Reasoning effort HIGH cleared")),
  );
  await app.type("id:composer-input", "/effort");
  await app.keyboard.press("enter");
  await app.waitFor("id:model-picker-view-model");
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.shows("id:model-picker-view-model") === false);

  await app.press("label:Model gpt-fixed. Open model and reasoning effort picker.");
  await app.waitFor("id:model-picker-view-model");
  await app.press("label:Use model gpt-test");
  await app.waitFor("id:model-picker-view-reasoning");
  await app.press("label:Reasoning effort MEDIUM");
  await app.waitFor("id:model-picker-view-reasoning", { state: "gone" });
  await app.waitFor("label:Model gpt-test. Open model and reasoning effort picker.");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("Reasoning effort set to MEDIUM")),
  );
  await app.type("id:composer-input", "/effort");
  await app.keyboard.press("enter");
  await app.waitFor("id:model-picker-view-reasoning");
  await app.press("label:Use default reasoning effort");
  await app.waitFor("id:model-picker-view-reasoning", { state: "gone" });
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("Reasoning effort set to AUTO")),
  );

  const failingCatalog = [
    { id: "gpt-test", reasoning_efforts: ["low", "medium"] },
    { id: "gpt-pro", reasoning_efforts: ["low", "medium", "high"] },
  ];
  const failing = await openHarness(
    activeFixture(
      {
        reasoningEffort: null,
        reasoningEfforts: ["low", "medium"],
        models: {
          connection: "openai",
          loading: false,
          models: failingCatalog,
          error: null,
        },
      },
      {
        modelCatalog: { openai: failingCatalog },
        applyModelEffortError:
          "reasoning effort high is not supported by model gpt-pro; supported: low, medium",
      },
    ),
  );
  await failing.waitFor("id:composer-dock");
  await failing.press("label:Model gpt-test. Open model and reasoning effort picker.");
  await failing.waitFor("id:model-picker-view-model");
  await failing.press("label:Use model gpt-pro");
  await failing.waitFor("id:model-picker-view-reasoning");
  await failing.press("label:Reasoning effort HIGH");
  await failing.waitUntil(() =>
    failing.texts().some(
      (text) => text.includes("reasoning effort high is not supported by model gpt-pro"),
    ),
  );
  expect(failing.shows("id:model-picker-view-reasoning")).toBe(true);
  expect(failing.shows("label:Reasoning effort HIGH")).toBe(true);
  expect(failing.shows("label:Model gpt-test. Open model and reasoning effort picker.")).toBe(true);
  await failing.keyboard.press("escape");
  await failing.waitFor("id:model-picker-view-model");
  await failing.keyboard.press("enter");
  await failing.waitFor("id:model-picker-view-reasoning");
  expect(failing.texts()).toContain("Select Reasoning Level for gpt-pro");

  const unsupported = await openHarness(
    activeFixture(
      {
        reasoningEffort: "ultra",
        reasoningEfforts: ["low", "medium"],
        models: {
          connection: "openai",
          loading: false,
          models: [{ id: "gpt-test", reasoning_efforts: ["low", "medium"] }],
          error: null,
        },
      },
      { modelCatalog: { openai: [{ id: "gpt-test", reasoning_efforts: ["low", "medium"] }] } },
    ),
  );
  await unsupported.waitFor("id:composer-dock");
  await unsupported.type("id:composer-input", "/effort");
  await unsupported.keyboard.press("enter");
  await unsupported.waitFor("id:model-picker-view-reasoning");
  await unsupported.waitFor("text:Saved ULTRA is not supported by gpt-test; it will not be sent.");
});

test("model and effort triggers open the right view and direct slash arguments validate", async () => {
  const catalog = [
    { id: "gpt-test", reasoning_efforts: ["low", "medium", "high"] },
    { id: "gpt-pro", reasoning_efforts: ["low", "high"] },
  ];
  const app = await openHarness(
    activeFixture(
      {
        reasoningEffort: "medium",
        reasoningEfforts: ["low", "medium", "high"],
        models: { connection: "openai", loading: false, models: catalog, error: null },
      },
      { modelCatalog: { openai: catalog }, debugProbe: true },
    ),
  );
  await app.waitFor("id:composer-dock");

  await app.type("id:composer-input", "/model");
  await app.keyboard.press("enter");
  await app.waitFor("id:model-picker-view-model");
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.shows("id:model-picker-view-model") === false);

  await app.type("id:composer-input", "/effort");
  await app.keyboard.press("enter");
  await app.waitFor("id:model-picker-view-reasoning");
  expect(app.texts()).toContain("Select Reasoning Level for gpt-test");
  await app.keyboard.press("escape");
  await app.waitFor("id:model-picker-view-model");
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.shows("id:model-picker-view-model") === false);

  await app.keyboard.press("mod+k");
  await app.waitFor("text:Go anywhere");
  await app.type("label:Go anywhere", "/model");
  await app.waitFor("text:/model · switch the model");
  await app.keyboard.press("enter");
  await app.waitFor("id:model-picker-view-model");
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.shows("id:model-picker-view-model") === false);

  await app.keyboard.press("mod+k");
  await app.waitFor("text:Go anywhere");
  await app.type("label:Go anywhere", "/effort");
  await app.waitFor("text:/effort · reasoning effort");
  await app.keyboard.press("enter");
  await app.waitFor("id:model-picker-view-reasoning");
  await app.keyboard.press("escape");
  await app.waitFor("id:model-picker-view-model");
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.shows("id:model-picker-view-model") === false);

  await app.type("id:composer-input", "/model gpt-pro");
  await app.keyboard.press("enter");
  await app.waitFor("label:Model gpt-pro. Open model and reasoning effort picker.");
  await app.waitUntil(() =>
    app.texts().some(
      (text) => text.includes("Model set to gpt-pro") && text.includes("MEDIUM") && text.includes("LIGHT"),
    ),
  );
  await app.type("id:composer-input", "/effort high");
  await app.keyboard.press("enter");
  await app.waitFor("label:Model gpt-pro. Open model and reasoning effort picker.");
  await app.waitUntil(() => app.texts().some((text) => text.includes("Reasoning effort set to HIGH")));
  await app.type("id:composer-input", "/effort ultra");
  await app.keyboard.press("enter");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("reasoning effort ultra is not supported by model gpt-pro")),
  );
  await app.type("id:composer-input", "/effort auto");
  await app.keyboard.press("enter");
  await app.waitUntil(() => app.texts().some((text) => text.includes("Reasoning effort set to AUTO")));
});

test("model picker fits a small terminal, keeps selections visible and exposes current accessibility state", async () => {
  const catalog = Array.from({ length: 12 }, (_, index) => ({
    id: `m-${index + 1}`,
    reasoning_efforts: ["low", "medium", "high", "xhigh", "max"],
  }));
  const app = await openHarness(
    activeFixture(
      {
        model: "m-1",
        reasoningEffort: "medium",
        reasoningEfforts: ["low", "medium", "high", "xhigh", "max"],
        models: { connection: "openai", loading: false, models: catalog, error: null },
      },
      { modelCatalog: { openai: catalog } },
    ),
    { width: 640, height: 384 },
  );
  await app.waitFor("id:composer-dock");
  await app.press("label:Model m-1. Open model and reasoning effort picker.");
  await app.waitFor("id:model-picker-view-model");
  expect(app.shows("role:listbox[Models]")).toBe(true);
  expect(String(app.accessibility("label:Use model m-1")?.current)).toBe("true");
  expect(String(app.accessibility("label:Use model m-1")?.selected)).toBe("true");

  await app.type("label:Search models", "m-12");
  await app.keyboard.press("down");
  await app.keyboard.press("up");
  await app.keyboard.press("home");
  await app.keyboard.press("end");
  await app.waitFor("label:Use model m-12");
  expect(String(app.accessibility("label:Use model m-12")?.selected)).toBe("true");
  const option = app.layout("label:Use model m-12");
  expect(option).not.toBeNull();
  expect(option!.y).toBeGreaterThanOrEqual(0);
  expect(option!.y + option!.height).toBeLessThanOrEqual(384 + 1);
  const manage = app.layout("label:Manage connections");
  expect(manage).not.toBeNull();
  expect(manage!.y).toBeGreaterThanOrEqual(0);
  expect(manage!.y + manage!.height).toBeLessThanOrEqual(384 + 1);

  await app.keyboard.press("enter");
  await app.waitFor("id:model-picker-view-reasoning");
  expect(app.shows("label:Use default reasoning effort")).toBe(true);
  expect(app.shows("label:Reasoning effort EXTRA HIGH")).toBe(true);
  expect(app.shows("label:More reasoning options")).toBe(true);
  const reasoningView = app.layout("id:model-picker-view-reasoning");
  expect(reasoningView).not.toBeNull();
  expect(reasoningView!.y).toBeGreaterThanOrEqual(0);
  expect(reasoningView!.y + reasoningView!.height).toBeLessThanOrEqual(384 + 1);
  await app.keyboard.press("end");
  await app.keyboard.press("up");
  await app.keyboard.press("home");
  await app.keyboard.press("down");
  await app.keyboard.press("down");
  await app.keyboard.press("down");
  await app.keyboard.press("down");
  await app.keyboard.press("enter");
  await app.waitFor("id:model-picker-view-reasoning", { state: "gone" });
  await app.waitFor("label:Model m-12. Open model and reasoning effort picker.");
  expect(app.texts()).toContain("EXTRA HIGH");

  await app.type("id:composer-input", "/effort");
  await app.keyboard.press("enter");
  await app.waitFor("id:model-picker-view-reasoning");
  expect(String(app.accessibility("label:Reasoning effort EXTRA HIGH")?.current)).toBe("true");
  expect(String(app.accessibility("label:Reasoning effort EXTRA HIGH")?.selected)).toBe("true");
});

test("model picker shows loading and error states and /effort degrades without a model", async () => {
  const loading = await openHarness(
    activeFixture(
      {
        models: { connection: "openai", loading: true, models: [], error: null },
      },
      { modelCatalog: { openai: { models: [], delayMs: 500 } } },
    ),
  );
  await loading.waitFor("id:composer-dock");
  await loading.press("label:Model gpt-test. Open model and reasoning effort picker.");
  await loading.waitFor("id:model-picker-view-model");
  await loading.waitFor("text:Loading models…");
  expect(loading.shows("label:Loading models")).toBe(true);

  const errored = await openHarness(
    activeFixture(
      {
        models: {
          connection: "openai",
          loading: false,
          models: [{ id: "gpt-test" }],
          error: "could not load catalog",
        },
      },
      { modelCatalog: { openai: { models: [{ id: "gpt-test" }], error: "could not load catalog" } } },
    ),
  );
  await errored.waitFor("id:composer-dock");
  await errored.press("label:Model gpt-test. Open model and reasoning effort picker.");
  await errored.waitFor("id:model-picker-view-model");
  await errored.waitFor("text:could not load catalog");

  const noModel = await openHarness(
    activeFixture(
      {
        sessions: [session("s1", "Fix login", false, "NO MODEL")],
        model: "NO MODEL",
        reasoningEfforts: [],
      },
      { modelCatalog: { openai: [{ id: "gpt-test" }] } },
    ),
  );
  await noModel.waitFor("id:composer-dock");
  await noModel.type("id:composer-input", "/effort");
  await noModel.keyboard.press("enter");
  await noModel.waitFor("id:model-picker-view-model");
  await noModel.keyboard.press("escape");
  await noModel.waitUntil(() => noModel.shows("id:model-picker-view-model") === false);
});

test("find bar counts transcript matches and closes", async () => {
  const app = await openHarness(activeFixture({ events: toolEvents }));
  await app.waitFor("id:transcript-list");

  await app.keyboard.press("mod+f");
  await app.waitFor("id:find-bar");
  await app.type("label:Find in this conversation", "Run the checks");
  await app.waitFor("text:1 of 1");
  expect(app.texts()).toContain("1 of 1");

  await app.press("Next match");
  await app.waitFor("text:1 of 1");
  await app.press("Close find");
  await app.waitUntil(() => app.shows("id:find-bar") === false);
});

test("settings navigation renders every settings page", async () => {
  const app = await openHarness(activeFixture());
  await app.waitFor("id:sidebar");
  await app.press("Settings");
  await app.waitFor("id:settings-window");

  const pages: [string, string][] = [
    ["Appearance", "Color scheme"],
    ["Shortcuts", "KEYBOARD SHORTCUTS"],
    ["Context", "Overflow fallback"],
    ["MCP servers", "No MCP servers yet."],
    ["Skills", "No user skills yet"],
    ["Usage", "No usage yet"],
    ["Workspaces", "FOLDERS"],
    ["Trash", "Trash is empty"],
    ["About", "Diagnostics"],
    ["Models", "YOUR CONNECTIONS"],
    ["General", "CONVERSATION"],
  ];
  for (const [label, marker] of pages) {
    await app.press(`label:${label} settings`);
    await app.waitUntil(() =>
      app.texts().some((text) => text.includes(marker)),
    );
  }
  await app.press("label:Close settings");
  await app.waitUntil(() => app.shows("id:settings-window") === false);
});

test("composer attaches an image chosen from the host", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        pickedImages: ["/tmp/shot.png"],
        images: {
          "/tmp/shot.png": {
            name: "shot.png",
            mime: "image/png",
            path: "/tmp/shot.png",
            bytes: 512,
            originalBytes: 1024,
            resized: true,
            width: 64,
            height: 64,
          },
        },
      },
    ),
  );
  await app.waitFor("id:composer-dock");
  const terminal = app.shows("id:terminal-shell");
  await app.waitFor("label:Attach images or files");

  await app.press("label:Attach images or files");
  if (terminal) {
    await app.press("Attach file by path…");
    await app.waitFor("text:Attach file");
    await app.type("label:Attach file", "/tmp/shot.png");
    await app.press("Attach");
  } else {
    await app.press("Choose images…");
  }
  await app.waitFor("label:Attached image shot.png");
  expect(app.shows("label:Remove shot.png")).toBe(true);
  expect(app.shows("id:composer-attachments")).toBe(true);
  expect(app.shows("id:composer-attachment-0")).toBe(true);
  if (!terminal) {
    expect(app.shows("id:composer-attachment-image-0")).toBe(true);
  }
  await app.press("label:Remove shot.png");
  await app.waitUntil(() => app.shows("label:Attached image shot.png") === false);
  expect(app.shows("id:composer-attachments")).toBe(false);
});

test("composer slash menu, file mentions and shell commands execute", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        searchFiles: ["src/app.ts", "src/main.ts"],
        commands: [
          {
            name: "deploy",
            description: "Deploy app",
            body: "Deploy body",
            kind: "command",
          },
        ],
      },
    ),
  );
  await app.waitFor("id:composer-input");

  await app.type("id:composer-input", "/");
  await app.waitFor("id:composer-popup");
  expect(app.shows("label:/help command")).toBe(true);
  expect(app.shows("label:/rewind command")).toBe(true);
  await app.type("id:composer-input", "help");
  await app.waitFor("label:/help command");
  await app.press("label:/help command");
  await app.waitFor("id:help-dialog");
  expect(app.texts()).toContain("Keys and commands");
  expect(app.texts()).toContain("KEYBOARD");
  expect(app.texts()).toContain("COMMANDS");
  expect(app.texts()).toContain("/new");
  await app.waitUntil(() => app.texts().includes("/deploy"));
  await app.press("Close");
  await app.waitUntil(() => app.shows("id:help-dialog") === false);

  await app.type("id:composer-input", "@app");
  await app.waitFor("id:composer-popup");
  expect(app.texts()).toContain("@src/app.ts");
  await app.press("label:Use file src/app.ts");
  await app.waitUntil(() => app.shows("id:composer-popup") === false);
  expect(app.value("id:composer-input")).toBe("@src/app.ts ");

  await app.clear("id:composer-input");
  await app.type("id:composer-input", "!!printf local");
  await app.press("Send");
  await app.waitFor("text:$ printf local");
  await app.waitFor("text:Not shared with the model.");
  expect(app.texts()).toContain("you ran this");

  await app.type("id:composer-input", "/deploy");
  await app.waitFor("id:composer-popup");
  expect(app.shows("label:/deploy command")).toBe(true);
  await app.press("label:/deploy command");
  await app.waitUntil(() => app.shows("id:composer-popup") === false);
  expect(app.value("id:composer-input")).toBe("/deploy ");
});

test("composer command popup floats without growing the input", async () => {
  const app = await openHarness(activeFixture());
  await app.waitFor("id:composer-input");
  const frameBefore = app.layout("label:Message composer");
  const dockBefore = app.layout("id:composer-dock");
  expect(frameBefore).not.toBeNull();
  expect(dockBefore).not.toBeNull();
  await app.type("id:composer-input", "/");
  await app.waitFor("id:composer-popup");
  const frameAfter = app.layout("label:Message composer");
  const dockAfter = app.layout("id:composer-dock");
  expect(frameAfter).not.toBeNull();
  expect(dockAfter).not.toBeNull();
  if (frameBefore && frameAfter && dockBefore && dockAfter) {
    expect(frameAfter.height).toBe(frameBefore.height);
    expect(dockAfter.height).toBe(dockBefore.height);
    const popup = app.layout("id:composer-popup");
    expect(popup).not.toBeNull();
    if (popup) {
      expect(popup.y + popup.height).toBeLessThanOrEqual(frameAfter.y + 1);
    }
  }
});

test("transcript timeline, earlier history, branching and image lightbox work", async () => {
  const many: EventRow[] = [];
  for (let turn = 1; turn <= 12; turn += 1) {
    many.push(event("user", { turn, text: `Task ${turn}` }));
    many.push(event("assistant", { text: `Answer ${turn}` }));
  }
  const app = await openHarness(activeFixture({ events: many }));
  await app.waitFor("id:composer-dock");
  await app.waitFor("text:Task 12");
  const terminal = app.shows("id:terminal-shell");
  if (terminal) {
    expect(app.shows("id:timeline-rail")).toBe(false);
  } else {
    await app.waitFor("id:timeline-rail");
  }
  expect(app.texts()).not.toContain("Task 1");
  expect(app.texts()).toContain("Task 12");
  await app.press("Load earlier messages");
  await app.waitFor("text:Task 1");
  expect(app.texts()).toContain("Task 1");

  if (!terminal) {
    await app.hover("label:Jump to turn 12: Task 12");
    await app.waitFor("id:timeline-preview");
    expect(app.texts()).toContain("Answer 12");
    expect(app.texts()).toContain("TURN 12");

    await app.press("label:Jump to turn 1: Task 1");
    await app.waitFor("text:Task 1");
    expect(app.texts()).toContain("Answer 1");
  }

  await app.press("label:Branch in new chat >> nth=0");
  await app.waitFor("text:Fix login (branch)");
  expect(app.texts()).toContain("Fix login (branch)");
  expect(app.texts()).toContain("Answer 1");
  expect(app.texts()).not.toContain("Answer 12");
});

test("transcript shows attached images and opens the lightbox", async () => {
  const app = await openHarness(
    activeFixture({
      events: [
        event("user", {
          turn: 1,
          text: "Look at this",
          images: [
            {
              name: "shot.png",
              mime: "image/png",
              bytes: 10,
              originalBytes: 10,
              resized: false,
              dataUrl: "data:image/png;base64,iVBORw0KGgo=",
            },
          ],
        }),
        event("assistant", { text: "Seen." }),
      ],
    }),
  );
  await app.waitFor("id:composer-dock");
  const terminal = app.shows("id:terminal-shell");
  await app.waitFor("label:Attached image shot.png");
  await app.press("label:Attached image shot.png");
  await app.waitFor("id:image-lightbox");
  expect(app.texts()).toContain("shot.png");
  if (terminal) {
    expect(app.texts().some((text) => text.includes("unavailable in the terminal"))).toBe(true);
  } else {
    await app.press("Zoom in");
    await app.waitFor("text:125%");
    expect(app.texts()).toContain("125%");
  }
  await app.press("Close image preview");
  await app.waitUntil(() => app.shows("id:image-lightbox") === false);
});

test("changes panel adds file feedback, reverts one file, and rewind can leave files alone", async () => {
  const app = await openHarness(
    activeFixture(
      { events: toolEvents, checkpoints: [baseCheckpoint] },
      {
        outputs: { [outputPath]: fullOutput },
        patches: { "s1:1": patchText },
        rewinds: {
          "s1:cp-1": {
            preview: {
              files: [
                {
                  path: "src/app.ts",
                  status: "overwrite",
                  added: 2,
                  removed: 1,
                  binary: false,
                  detail: "overwrite",
                },
              ],
              overwriteCount: 1,
              canRewind: true,
            },
          },
        },
      },
    ),
  );
  await app.waitFor("id:tool-call");
  await app.press("1 files changed. Open changes panel.");
  await app.waitFor("id:changes-panel");
  await app.waitFor("label:Comment / feedback on src/app.ts");

  await app.press("label:Comment / feedback on src/app.ts");
  await app.waitFor("text:Comment / feedback on src/app.ts");
  await app.type("label:Comment / feedback on src/app.ts", "Please rename next");
  await app.press("Add to draft");
  await app.waitFor("id:composer-input");
  expect(app.value("id:composer-input")).toContain("Review: src/app.ts");
  expect(app.value("id:composer-input")).toContain("Please rename next");

  await app.press("label:Revert this file src/app.ts");
  await app.waitFor("text:Revert src/app.ts?");
  await app.press("Revert");
  await app.waitUntil(() => app.texts().some((text) => text.includes("reverted 1 file")));

  await app.press("label:Close the side panel");
  await app.waitUntil(() => app.shows("id:side-drawer") === false);
  await app.press("label:Go back to before this message");
  await app.waitFor("text:Revert file changes");
  await app.press("label:Revert file changes");
  await app.waitFor("text:Confirm");
  await app.press("Confirm");
  await app.waitFor("text:Rewound conversation; files kept.");
  expect(app.value("id:composer-input")).toBe(
    "Run the checks\n\nReview: src/app.ts\nPlease rename next",
  );
});

test("dropping a local image attaches it to the composer", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        images: {
          "/tmp/drop.png": {
            name: "drop.png",
            mime: "image/png",
            path: "/tmp/drop.png",
            bytes: 256,
            originalBytes: 256,
            resized: false,
            width: 32,
            height: 32,
          },
        },
      },
    ),
  );
  await app.waitFor("id:composer-dock");
  if (app.shows("id:terminal-shell")) {
    return;
  }
  await app.dropFiles("id:composer-dock", ["file:///tmp/drop.png"]);
  await app.waitFor("label:Attached image drop.png");
  expect(app.shows("label:Remove drop.png")).toBe(true);
  expect(app.shows("id:composer-attachment-image-0")).toBe(true);
  expect(app.shows("id:composer-attachments")).toBe(true);
});

test("next-question suggestion appears when enabled and Tab accepts it", async () => {
  const app = await openHarness(
    activeFixture(
      {
        events: [
          event("user", { turn: 1, text: "First task" }),
          event("assistant", { text: "First answer" }),
        ],
      },
      { suggestions: { "1": "Add a regression test" } },
    ),
  );
  await app.waitFor("id:composer-input");
  await app.press("Settings");
  await app.waitFor("text:Next question");
  await app.press("label:Next question");
  await app.waitFor("text:Enable next-question suggestions?");
  await app.press("Enable suggestions");
  await app.waitUntil(() => app.shows("text:Enable next-question suggestions?") === false);
  await app.press("label:Close settings");
  await app.waitUntil(() => app.shows("id:settings-window") === false);
  await app.waitUntil(() => app.texts().some((text) => text.includes("Add a regression test")));
  await app.keyboard.press("tab");
  await app.waitUntil(() =>
    (app.value("id:composer-input") ?? "").includes("Add a regression test"),
  );
});

test("settings records shortcuts, changes appearance, and saves network settings", async () => {
  const app = await openHarness(activeFixture());
  await app.waitFor("id:sidebar");
  await app.press("Settings");
  await app.waitFor("id:settings-window");

  await app.press("label:Shortcuts settings");
  await app.waitFor("text:KEYBOARD SHORTCUTS");
  await app.press("label:Record New conversation");
  await app.waitFor("id:shortcut-recorder");
  await app.press("id:shortcut-recorder");
  await app.keyboard.press("mod+shift+n");
  await app.waitUntil(() => showsShortcut(app, "⇧⌘N", "Ctrl+Shift+N"));
  expect(showsShortcut(app, "⇧⌘N", "Ctrl+Shift+N")).toBe(true);

  await app.press("label:Appearance settings");
  await app.waitFor("text:Density");
  await app.press("label:Compact");
  await app.press("label:Light");
  await app.waitFor("text:ASCII Terminal");
  expect(app.texts().some((text) => text.includes("Active theme: ASCII Terminal"))).toBe(true);
  expect(app.texts().some((text) => text.includes("Color scheme: Light"))).toBe(true);
  await app.press("text:Amber Phosphor");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("Active theme: Amber Phosphor")),
  );
  await app.press("text:Monochrome");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("Active theme: Monochrome")),
  );

  await app.press("label:General settings");
  await app.press("label:Commands and network");
  await app.waitFor("label:Bash timeout");
  await app.type("label:Bash timeout", "180");
  await app.press("label:Save >> nth=1");
  await app.waitFor("text:Save commands and network settings?");
  await app.press("id:confirm-dialog-action");
  await app.waitUntil(() => app.texts().some((text) => text.includes("Saved for new conversations.")));

  await app.press("label:Close settings");
  await app.waitUntil(() => app.shows("id:settings-window") === false);
});

test("appearance app font applies to theme tokens, validates custom families, and survives theme preview", async () => {
  const app = await openHarness(activeFixture({}, { debugProbe: true }));
  await app.waitFor("id:sidebar");
  await app.press("Settings");
  await app.waitFor("id:settings-window");
  await app.press("label:Appearance settings");
  await app.waitFor("id:appearance-theme-status");
  const terminal = app.shows("id:terminal-shell");
  if (terminal) {
    expect(
      app.texts().some((text) =>
        text.includes("Terminal font is chosen by the terminal host"),
      ),
    ).toBe(true);
  }
  await app.scroll("id:settings-scroll", 2000);
  await app.waitFor("id:appearance-font-current");

  expect(app.texts().some((text) => text.includes("Current: Default (theme font)"))).toBe(true);
  if (!terminal) {
    expect(app.spanStyle("text:App font").fontFamily ?? "").toContain("JetBrains Mono");
  }

  await app.press("label:App font");
  await app.wait(100);
  await app.press("text:JetBrains Mono");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("Current: JetBrains Mono")),
  );
  await app.waitUntil(
    () => appearanceRecord(app)?.fontFamily === '"JetBrains Mono", "JetBrainsMono Nerd Font", monospace',
  );
  await app.waitUntil(() =>
    app.texts().some(
      (text) =>
        text.includes("PROBE") &&
        text.includes("appearance=") &&
        text.includes("JetBrains Mono"),
    ),
  );
  if (!terminal) {
    expect(app.spanStyle("text:App font").fontFamily ?? "").toContain("JetBrains Mono");
  }

  await app.press("label:App font");
  await app.wait(100);
  await app.press("text:Custom font-family…");
  await app.waitFor("id:appearance-font-custom");
  await app.press("id:appearance-font-apply");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("Enter a font family name or stack.")),
  );
  await app.type("id:appearance-font-custom", "Bad;Family");
  await app.press("id:appearance-font-apply");
  await app.waitFor("id:appearance-font-error");
  expect(
    app.texts().some((text) =>
      text.includes("Use family names separated by commas; do not include ; { } < > or backslashes."),
    ),
  ).toBe(true);
  expect(appearanceRecord(app)?.fontFamily).toBe(
    '"JetBrains Mono", "JetBrainsMono Nerd Font", monospace',
  );

  await app.clear("id:appearance-font-custom");
  await app.type("id:appearance-font-custom", '"Iosevka", Menlo, monospace');
  await app.press("id:appearance-font-apply");
  await app.waitUntil(() =>
    app.texts().some((text) =>
      text.includes('Current: "Iosevka", Menlo, monospace'),
    ),
  );
  expect(appearanceRecord(app)?.fontFamily).toBe('"Iosevka", Menlo, monospace');
  if (!terminal) {
    expect(app.spanStyle("text:App font").fontFamily ?? "").toContain("Iosevka");
  }

  if (!terminal) {
    await app.scroll("id:settings-scroll", -2000);
    await app.waitFor("id:appearance-theme-status");
    await app.hover("text:Amber Phosphor");
    await app.waitUntil(() =>
      app.texts().some((text) => text.includes("Preview: Amber Phosphor")),
    );
    expect(app.spanStyle("text:THEME").fontFamily ?? "").toContain("Iosevka");
  }

  await app.press("text:Monochrome");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("Active theme: Monochrome")),
  );
  await app.waitUntil(() => {
    const stored = appearanceRecord(app);
    return stored?.themeId === "monochrome" && stored?.fontFamily === '"Iosevka", Menlo, monospace';
  });
  if (!terminal) {
    expect(app.spanStyle("text:THEME").fontFamily ?? "").toContain("Iosevka");
  }

  await app.press("id:appearance-font-reset");
  await app.waitFor("id:appearance-font-current");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("Current: Default (theme font)")),
  );
  await app.waitUntil(() => appearanceRecord(app)?.fontFamily === "");
  const stored = appearanceRecord(app);
  expect(stored?.themeId).toBe("monochrome");
  expect(stored?.renderScale).toBe(1);
  if (!terminal) {
    expect(app.spanStyle("text:App font").fontFamily ?? "").toContain("JetBrains Mono");
  }
});

test("appearance render scale clamps server preferences, persists locally and restores", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        debugProbe: true,
        uiPreferences: {
          appearance: JSON.stringify({
            themeId: "amber",
            scheme: "dark",
            font: "mono",
            size: 16,
            density: "compact",
            renderScale: 3,
          }),
        },
      },
    ),
  );
  await app.waitFor("id:sidebar");
  await app.press("Settings");
  await app.waitFor("id:settings-window");
  await app.press("label:Appearance settings");
  await app.waitFor("id:appearance-render-scale-value");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("Current: 150%")),
  );
  expect(app.texts().some((text) => text.includes("Current: monospace"))).toBe(true);
  expect(app.texts().some((text) => text.includes("Active theme: Amber Phosphor"))).toBe(true);
  await app.waitUntil(() => {
    const parsed = appearanceRecord(app);
    return (
      parsed?.renderScale === 1.5 &&
      parsed?.fontFamily === "monospace" &&
      parsed?.themeId === "amber" &&
      !("font" in parsed)
    );
  });
  const terminal = app.shows("id:terminal-shell");
  if (terminal) {
    expect(app.texts().some((text) => text.includes("Not applicable in the terminal"))).toBe(true);
    expect(app.enabled("id:appearance-render-scale-select")).toBe(false);
  } else {
    const unavailable = app.texts().some((text) => text.includes("does not expose setUiScale"));
    expect(app.enabled("id:appearance-render-scale-select")).toBe(!unavailable);
  }

  const restored = await open("./tests/Harness.tsx", {
    width: 1280,
    height: 800,
    platform: "macos",
    host: { params: { fixture: JSON.stringify(activeFixture()) } },
    storage: app.storage(),
  });
  await restored.waitFor("id:sidebar");
  await restored.press("Settings");
  await restored.waitFor("id:settings-window");
  await restored.press("label:Appearance settings");
  await restored.waitFor("id:appearance-render-scale-value");
  await restored.waitUntil(() =>
    restored.texts().some((text) => text.includes("Current: 150%")),
  );
  expect(restored.texts().some((text) => text.includes("Current: monospace"))).toBe(true);
  expect(restored.texts().some((text) => text.includes("Active theme: Amber Phosphor"))).toBe(
    true,
  );
});

test("external appearance push clamps scale and drops invalid font families", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        externalPush: {
          delayMs: 80,
          preferences: {
            appearance: JSON.stringify({
              themeId: "monochrome",
              scheme: "light",
              font: "serif",
              size: 14,
              density: "comfortable",
              fontFamily: "Bad;Font",
              renderScale: 0.1,
            }),
          },
        },
      },
    ),
  );
  await app.waitFor("id:sidebar");
  await app.waitUntil(() => {
    const parsed = appearanceRecord(app);
    return (
      parsed?.renderScale === 0.8 &&
      parsed?.fontFamily === "" &&
      parsed?.themeId === "monochrome"
    );
  });
  await app.press("Settings");
  await app.waitFor("id:settings-window");
  await app.press("label:Appearance settings");
  await app.waitFor("id:appearance-render-scale-value");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("Current: 80%")),
  );
  expect(app.texts().some((text) => text.includes("Current: Default (theme font)"))).toBe(true);
  expect(app.texts().some((text) => text.includes("Active theme: Monochrome"))).toBe(true);
});

test("settings edits skills, checks and removes MCP servers, and shows usage history", async () => {
  const app = await openHarness(
    activeFixture(
      {
        usageLimit: {
          available: true,
          state: "available",
          source: "config",
          modelLabel: "gpt-test",
          costUsd: 0.12,
          limitUsd: 5,
          remainingUsd: 4.88,
          remainingPercent: 97,
          remainingLabel: "$4.88 left",
          resetAt: null,
          remainingSeconds: null,
          autoResumeSupported: false,
          autoResumeReason: null,
          canSwitchModel: true,
          switchModelReason: null,
          extraTimeSupported: false,
          message: null,
          reason: null,
        },
      },
      {
        usageHistory: [
          {
            id: "s1",
            title: "Fix login",
            updatedAt: "2026-12-21T10:00:00Z",
            connection: "openai",
            provider: "openai-responses",
            model: "gpt-test",
            inputTokens: 1200,
            outputTokens: 300,
            cachedTokens: 100,
            costUsd: 0.12,
            costKnown: true,
            userTurns: 2,
          },
        ],
        mcpServers: [{ name: "fs", target: "npx fs" }],
        mcpTools: {
          fs: {
            ok: true,
            tools: [{ name: "read_file", description: "Read files from disk" }],
          },
        },
      },
    ),
  );
  await app.waitFor("id:sidebar");
  await app.press("Settings");
  await app.waitFor("id:settings-window");

  await app.press("label:Skills settings");
  await app.waitFor("text:No user skills yet");
  await app.press("New skill");
  await app.waitFor("text:Write a skill");
  await app.type("label:Skill name", "notes");
  await app.type(
    "label:SKILL.md",
    "---\nname: notes\ndescription: Take notes\n---\nWrite notes for the team.",
  );
  await app.press("Save skill");
  await app.waitUntil(() => app.texts().includes("Take notes"));
  expect(app.texts()).toContain("notes");
  expect(app.shows("id:skill-edit-notes")).toBe(true);

  await app.press("label:MCP servers settings");
  await app.waitFor("text:fs");
  expect(
    app.texts().some((text) => text.includes("MCP tools are not callable by the agent")),
  ).toBe(true);
  await app.press("id:mcp-check-fs");
  await app.waitUntil(() => app.texts().some((text) => text.includes("read_file: Read files from disk")));
  expect(
    app.texts().some((text) =>
      text.includes("Listed by the server only; the agent cannot call these tools."),
    ),
  ).toBe(true);
  await app.press("id:mcp-remove-fs");
  await app.waitFor("text:Remove fs?");
  await app.press("Remove");
  await app.waitUntil(() => app.texts().includes("No MCP servers yet."));

  await app.press("label:Usage settings");
  await app.waitFor("text:Cost limit");
  await app.waitUntil(() => app.texts().includes("gpt-test"));
  expect(app.texts()).toContain("gpt-test");
  expect(app.texts().some((text) => text.includes("$0.12") || text.includes("12¢"))).toBe(true);

  await app.press("label:Workspaces settings");
  await app.waitFor("text:FOLDERS");
  await app.waitUntil(() => app.texts().includes("dot-code"));

  await app.press("label:Close settings");
  await app.waitUntil(() => app.shows("id:settings-window") === false);
});

test("about page reports service health and recovery with masked diagnostics", async () => {
  const homePath = "/home/alice/.dot-code";
  const recovery = {
    available: true,
    reason: null,
    needsRecovery: true,
    state: "idle" as const,
    tone: "danger" as const,
    title: "Configuration file is damaged",
    detail: "config.json could not be parsed; a valid backup is available to restore.",
    summary: [{ label: "config.json", value: "bad json" }],
    backupAvailable: true,
    backupReason: null,
    backupPath: `${homePath}/config.json.bak`,
    configBackupAvailable: true,
    configBackupPath: `${homePath}/config.json.bak`,
    dataDirAvailable: true,
    diagnosticsAvailable: true,
    recoveredLabel: null,
    error: null,
    issues: [
      {
        kind: "config_damaged",
        sessionId: null,
        path: `${homePath}/config.json`,
        summary: "config.json could not be parsed",
        backupAvailable: true,
        backupReason: null,
      },
    ],
  };
  const app = await openHarness(
    activeFixture(
      { recovery },
      {
        settings: {
          home: homePath,
          dataDir: homePath,
          configPath: `${homePath}/config.json`,
          sessionsPath: `${homePath}/sessions`,
          trashPath: `${homePath}/trash`,
        },
        serviceHealth: { storageBytes: 4096, storageFiles: 7, terminals: 1 },
      },
    ),
  );
  await app.waitFor("id:sidebar");
  await app.press("Settings");
  await app.waitFor("id:settings-window");
  await app.press("label:About settings");
  await app.waitFor("id:recovery-card");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("Configuration file is damaged")),
  );
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("version 0.1.0")),
  );
  expect(app.texts().some((text) => text.includes("1 terminals"))).toBe(true);
  expect(app.texts().some((text) => text.includes("Healthy · idle"))).toBe(true);
  await app.press("Recover from backup");
  await app.waitUntil(() =>
    app.texts().some((text) =>
      text.includes("Restored 1 file(s) from backup: config.json"),
    ),
  );
  await app.press("Copy diagnostics");
  await app.waitUntil(() => (app.clipboard() ?? "").includes("$DOT_CODE_HOME"));
  const payload = JSON.parse(app.clipboard() ?? "{}");
  expect(payload.settings.home).toBe("$DOT_CODE_HOME");
  expect(payload.health.storageBytes).toBe(4096);
  expect(payload.recovery.issues[0].path).toBe("$DOT_CODE_HOME/config.json");
  expect(JSON.stringify(payload)).not.toContain("/home/alice");
  await app.press("label:Close settings");
  await app.waitUntil(() => app.shows("id:settings-window") === false);
});

test("healthy backup button is disabled while config backup exists", async () => {
  const homePath = "/home/alice/.dot-code";
  const app = await openHarness(
    activeFixture(
      {
        recovery: {
          available: true,
          reason: "No recovery is needed; a config backup is available.",
          needsRecovery: false,
          state: "idle",
          tone: null,
          title: "",
          detail: "",
          summary: [],
          backupAvailable: false,
          backupReason: "No recovery is needed; a config backup is available.",
          backupPath: null,
          configBackupAvailable: true,
          configBackupPath: `${homePath}/config.json.bak`,
          dataDirAvailable: true,
          diagnosticsAvailable: true,
          recoveredLabel: null,
          error: null,
          issues: [],
        },
      },
      { settings: { home: homePath, dataDir: homePath } },
    ),
  );
  await app.waitFor("id:sidebar");
  await app.press("Settings");
  await app.waitFor("id:settings-window");
  await app.press("label:About settings");
  await app.waitUntil(() =>
    app.texts().some((text) =>
      text.includes("No recovery is needed; a config backup is available."),
    ),
  );
  expect(app.shows("id:recovery-card")).toBe(false);
  await expect(app.press("Recover from backup…")).rejects.toMatchObject({
    code: "ERR_NSH_TEST_DISABLED",
  });
  await app.press("label:Close settings");
  await app.waitUntil(() => app.shows("id:settings-window") === false);
});

test("workspaces inventory shows owners, protects referenced rows, and cleans or copies safely", async () => {
  const row = (
    id: string,
    bytes: number,
    files: number,
    owners: Array<{ id: string; title: string; trashed: boolean }>,
    removable: boolean,
    canMove: boolean,
  ) => ({
    id,
    path: `/tmp/dot-code/data/workspaces/${id}`,
    bytes,
    files,
    partial: false,
    owners: owners.map((owner) => ({
      ...owner,
      archived: false,
      noProject: true,
    })),
    removable,
    removeReason: removable
      ? null
      : "This workspace is still owned by sessions (including Trash). Restore or remove them first.",
    canMove,
    moveReason: canMove
      ? null
      : "This workspace is shared with another conversation or Trash entry. Copy it instead, so the other conversation keeps its files.",
  });
  const app = await openHarness(
    activeFixture(
      {},
      {
        pickedFolder: "/work/new-project",
        workspaces: [
          row("ws-owned", 2048, 2, [{ id: "conv-1", title: "No project task", trashed: false }], false, true),
          row("ws-shared", 1024, 1, [{ id: "conv-2", title: "Shared task", trashed: true }], false, false),
          row("ws-orphan", 512, 3, [], true, false),
        ],
      },
    ),
  );
  await app.waitFor("id:sidebar");
  await app.press("Settings");
  await app.waitFor("id:settings-window");
  await app.press("label:Workspaces settings");
  await app.waitFor("text:NO-PROJECT WORKSPACES");
  await app.waitUntil(() => app.texts().some((text) => text.includes("No project task")));
  expect(app.texts().some((text) => text.includes("Not used by a conversation"))).toBe(true);
  expect(app.texts().some((text) => text.includes("3 files"))).toBe(true);
  await expect(
    app.press("label:Move workspace ws-shared files to a project"),
  ).rejects.toMatchObject({ code: "ERR_NSH_TEST_DISABLED" });

  await app.press("label:Copy workspace ws-owned files to a project");
  await app.waitFor("text:Copy workspace files to project?");
  await app.press("id:confirm-dialog-action");
  await app.waitUntil(() =>
    app.texts().some((text) =>
      text.includes("Copied workspace files to /work/new-project."),
    ),
  );

  await app.press("label:Clean up workspace ws-orphan");
  await app.waitFor("text:Permanently remove workspace");
  await app.type("label:Permanently remove workspace", "ws-orphan");
  await app.press("id:prompt-confirm");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("Removed workspace ws-orphan.")),
  );
  await app.waitUntil(() => app.shows("id:workspace-row-ws-orphan") === false);
  expect(app.shows("id:workspace-row-ws-owned")).toBe(true);
  await app.press("label:Close settings");
  await app.waitUntil(() => app.shows("id:settings-window") === false);
});

test("appearance language switches the interface to Chinese", async () => {
  const app = await openHarness(activeFixture());
  await app.waitFor("id:sidebar");
  await app.press("Settings");
  await app.waitFor("id:settings-window");
  await app.press("label:Appearance settings");
  await app.waitFor("text:Language");
  await app.press("label:Language");
  await app.wait(100);
  await app.press("text:简体中文");
  await app.waitUntil(() => app.texts().includes("设置") || app.texts().includes("外观"));
  expect(app.texts()).toContain("主题");
  expect(app.texts()).toContain("配色方案");
  expect(app.texts().some((text) => text.includes("ASCII 终端"))).toBe(true);
  expect(app.texts().some((text) => text.includes("[✓] 当前"))).toBe(true);
  await app.press("label:关闭设置");
  await app.waitUntil(() => app.shows("id:settings-window") === false);
  await app.waitUntil(() => app.texts().includes("新建对话"));
  expect(app.texts()).toContain("新建对话");
  if (app.shows("id:terminal-shell")) {
    expect(app.texts()).toContain("[会话 ▾]");
    expect(app.texts()).toContain("[工作区 ▾]");
    expect(app.texts()).toContain("[面板]");
    expect(app.texts()).toContain("设置");
    expect(app.texts().some((text) => text.includes("Enter 发送"))).toBe(true);
  }
});

test("magpie local profile exposes detected models without an API key", async () => {
  const magpie = profile("magpie", "Magpie", {
    builtIn: false,
    saved: false,
    default: false,
    provider: "openai-chat",
    apiBase: "http://127.0.0.1:3425/v1",
    model: "",
    defaultModel: null,
    apiKeyEnv: null,
    credential: "Magpie gateway",
    credentialKind: "local",
    credentialReady: true,
    guidance: null,
  });
  const app = await openHarness({
    snapshot: snapshot({
      activeId: null,
      connection: "",
      model: "NO MODEL",
      profiles: [magpie],
      models: { connection: "", loading: false, models: [], error: null },
    }),
    modelCatalog: {
      magpie: [{ id: "opencode-go/model-a", display_name: "Model A", context_window: 1048576 }],
    },
  });
  await app.waitFor("id:welcome");
  expect(app.texts().some((text) => text.includes("Magpie"))).toBe(true);
  await app.press("label:Magpie · Detected locally · choose a model");
  await app.waitFor("id:settings-window");
  await app.waitUntil(() => app.texts().includes("Model A"));
  expect(app.texts().some((text) => text.includes("Detected"))).toBe(true);
  expect(app.shows("label:API key for Magpie")).toBe(false);
  expect(
    app.texts().some((text) => text.includes("Detected from the local Magpie gateway")),
  ).toBe(true);
  await app.press("label:Close settings");
  await app.waitUntil(() => app.shows("id:settings-window") === false);

  await app.press("label:Model NO MODEL. Open model and reasoning effort picker.");
  await app.waitFor("label:Use model opencode-go/model-a");
  await app.press("label:Use model opencode-go/model-a");
  await app.waitFor("label:Model opencode-go/model-a. Open model and reasoning effort picker.");
});

test("custom connection probes its address after debounce, lets users pick a model and refreshes after save", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        draftProbeByBase: {
          "https://second.example.test/v1": [{ id: "later-model" }],
        },
        modelCatalogAfterSave: {
          Gateway: [{ id: "saved-after-save" }],
        },
      },
    ),
  );
  await openModelsSettings(app);
  await app.press("label:Add connection");
  await app.waitFor("label:Custom connection");
  await app.press("label:Custom connection");
  await app.waitFor("label:Address");
  await app.type("label:Name", "Gateway");
  await app.type("label:Address", "https://second.example.test/v1");
  await app.waitFor("text:later-model");
  await app.press("label:Use model later-model");
  await app.waitUntil(() => app.value("label:Model") === "later-model");
  await app.press("label:Add connection");
  await app.waitFor("text:saved-after-save");
  expect(app.texts()).toContain("Gateway");
});

test("draft and saved model refresh shows loading, errors and a manual refresh action", async () => {
  const success = await openHarness(
    activeFixture(
      {},
      {
        modelCatalog: {
          openai: [{ id: "refreshed-model" }],
        },
      },
    ),
  );
  await openModelsSettings(success);
  await success.waitFor("text:refreshed-model");
  expect(success.texts().join("\n")).toContain("Models available: 1");
  await success.press("label:Refresh models");
  await success.waitFor("text:refreshed-model");

  const failure = await openHarness(
    activeFixture(
      {},
      {
        modelCatalog: {
          openai: {
            error: "base URL must be a valid http:// or https:// URL",
          },
        },
        modelProbeDefault: {
          error: "base URL must be a valid http:// or https:// URL",
          delayMs: 2000,
        },
      },
    ),
  );
  await openModelsSettings(failure);
  await failure.waitFor("text:base URL must be a valid http:// or https:// URL");
  await failure.press("label:Refresh models");
  await failure.waitFor("text:base URL must be a valid http:// or https:// URL");

  await failure.press("label:Add connection");
  await failure.waitFor("label:Custom connection");
  await failure.press("label:Custom connection");
  await failure.waitFor("label:Address");
  await failure.type("label:Address", "https://bad.example.test/v1");
  await failure.waitFor("text:Loading models from this address…");
  await failure.waitFor("text:base URL must be a valid http:// or https:// URL");
  await failure.press("label:Refresh models");
  await failure.waitFor("text:base URL must be a valid http:// or https:// URL");
});

test("advanced editor probes edited endpoint, picks a model and refreshes after save without a new key", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        modelProbes: {
          openai: [{ id: "adv-initial-model" }],
        },
        draftProbeByBase: {
          "https://edited.example.test/v1": [{ id: "adv-edited-model" }],
        },
        modelCatalog: {
          openai: [{ id: "before-save-model" }],
        },
        modelCatalogAfterSave: {
          openai: [{ id: "after-save-model" }],
        },
      },
    ),
  );
  await openModelsSettings(app);
  await app.press("label:Advanced settings");
  await app.waitFor("label:Endpoint");
  await app.waitFor("text:adv-initial-model");
  await app.clear("label:Endpoint");
  await app.type("label:Endpoint", "https://edited.example.test/v1");
  await app.waitFor("text:adv-edited-model");
  expect(app.texts()).not.toContain("adv-initial-model");
  await app.press("label:Use model adv-edited-model");
  await app.waitUntil(() => app.value("label:Model") === "adv-edited-model");
  expect(app.value("label:API key")).toBe("");
  await app.press("label:Save");
  await app.waitFor("text:after-save-model");
  expect(app.texts()).toContain("Current: adv-edited-model");
});

test("expanded profile filters models, saves a model list and sets the default model", async () => {
  const openai = readyProfile();
  const app = await openHarness(
    activeFixture(
      {
        profiles: [{ ...openai, models: ["saved-model"] }],
      },
      {
        modelCatalog: {
          openai: [{ id: "alpha-model" }, { id: "beta-model" }],
        },
      },
    ),
  );
  await openModelsSettings(app);
  await app.waitFor("text:alpha-model");
  await app.type("label:Filter models", "beta");
  await app.waitFor("text:beta-model");
  expect(app.shows("label:Include beta-model in saved list")).toBe(true);
  expect(app.shows("label:Include alpha-model in saved list")).toBe(false);
  await app.clear("label:Filter models");
  await app.waitFor("text:alpha-model");
  await app.press("label:Include beta-model in saved list");
  await app.press("label:Save list");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("Saved list: 3 models")),
  );
  await app.press("label:Set beta-model as default");
  await app.waitFor("text:Current: beta-model");
});

test("narrow terminal collapses the sidebar into command navigation", async () => {
  const app = await openHarness(activeFixture(), { width: 640, height: 640 });
  await app.waitFor("id:composer-dock");
  if (app.shows("id:terminal-shell")) {
    expect(app.shows("id:sidebar")).toBe(false);
    await app.press("label:Open navigation");
    await app.waitFor("text:Go anywhere");
    await app.keyboard.press("escape");
    await app.waitUntil(() => app.texts().includes("Go anywhere") === false);
  } else {
    expect(app.shows("id:sidebar")).toBe(true);
  }
});

test("copy receipt confirms message and reply copies", async () => {
  const app = await openHarness(activeFixture({ events: toolEvents }));
  await app.waitFor("id:transcript");
  const terminal = app.shows("id:terminal-shell");

  const copyMessage = app.layout("label:Copy message");
  const rewindMessage = app.layout("label:Go back to before this message");
  expect(copyMessage).not.toBeNull();
  expect(rewindMessage).not.toBeNull();
  if (copyMessage && rewindMessage) {
    expect(copyMessage.x + copyMessage.width).toBeLessThanOrEqual(rewindMessage.x);
  }
  if (!terminal) {
    expect(app.shows("text:Copy")).toBe(false);
  }

  await app.press("label:Copy message");
  await app.waitFor("label:Message copied");
  expect(app.shows("label:Message copied")).toBe(true);
  const copiedMessage = app.layout("label:Message copied");
  const rewindAfter = app.layout("label:Go back to before this message");
  if (copiedMessage && rewindAfter) {
    expect(copiedMessage.x + copiedMessage.width).toBeLessThanOrEqual(rewindAfter.x);
  }
  if (!terminal) {
    expect(app.shows("text:[OK] Copied")).toBe(false);
  }

  const copyReply = app.layout("label:Copy reply");
  const branchReply = app.layout("label:Branch in new chat");
  expect(copyReply).not.toBeNull();
  expect(branchReply).not.toBeNull();
  if (copyReply && branchReply) {
    expect(copyReply.x + copyReply.width).toBeLessThanOrEqual(branchReply.x);
  }

  await app.press("label:Copy reply");
  await app.waitFor("label:Reply copied");
  expect(app.shows("label:Reply copied")).toBe(true);
});

test("icon-only controls expose visible tooltips and keep their actions", async () => {
  const app = await openHarness(activeFixture());
  await app.waitFor("id:sidebar");
  await app.waitFor("id:composer-dock");

  if (app.shows("id:terminal-shell")) {
    expect(app.shows("label:Attach images or files")).toBe(true);
    await app.press("label:Attach images or files");
    await app.waitFor("text:Attach file by path…");
    await app.keyboard.press("escape");
    return;
  }

  await app.hover("label:Attach images or files");
  await app.waitFor("text:Attach images or files");

  await app.hover("id:session-row-s1");
  await app.hover("label:Archive conversation");
  await app.waitFor("text:Archive conversation");

  await app.hover("label:Show the side panel");
  await app.waitFor("text:Show the side panel");
});

test("external server pushes update sessions, settings, appearance and shortcuts without losing draft or selection", async () => {
  const externalAppearance = JSON.stringify({
    themeId: "monochrome",
    scheme: "light",
    font: "system",
    size: 14,
    density: "comfortable",
    language: "en",
  });
  const externalShortcuts = JSON.stringify({ new: "mod+shift+n" });
  const app = await openHarness(
    activeFixture(
      {},
      {
        externalPush: {
          delayMs: 220,
          sessions: [...sessions, session("s3", "External session")],
          settings: { configPath: "/tmp/external-config.json" },
          preferences: { appearance: externalAppearance, shortcuts: externalShortcuts },
        },
      },
    ),
  );
  await app.waitFor("id:composer-input");
  await app.type("id:composer-input", "local draft stays");
  await app.press("Settings");
  await app.waitFor("id:settings-window");
  await app.press("label:General settings");
  await app.waitFor("text:Configuration: /tmp/external-config.json");

  await app.press("label:Appearance settings");
  await app.waitUntil(() => app.texts().some((text) => text.includes("Active theme: Monochrome")));
  await app.press("label:Shortcuts settings");
  await app.waitFor("label:New conversation");
  await app.waitUntil(() => showsShortcut(app, "⇧⌘N", "Ctrl+Shift+N"));
  expect(showsShortcut(app, "⇧⌘N", "Ctrl+Shift+N")).toBe(true);

  await app.press("label:Close settings");
  await app.waitFor("id:composer-input");
  expect(app.value("id:composer-input")).toBe("local draft stays");
  expect(app.texts()).toContain("External session");
  expect(app.texts()).toContain("Fix login");
  expect(app.shows("id:transcript")).toBe(true);
});

test("projectless draft survives external pushes and trust refreshes", async () => {
  const app = await openHarness(
    activeFixture(
      { trusted: false },
      {
        externalPush: {
          delayMs: 800,
          sessions: [...sessions, session("s3", "External session")],
        },
      },
    ),
  );
  await app.waitFor("id:composer-input");
  await app.press("New conversation");
  await app.waitFor("id:composer-input");
  expect(app.texts()).toContain("No project");
  await app.waitFor("text:External session", { timeout: 4000 });
  expect(app.texts()).toContain("No project");

  if (!app.shows("id:terminal-shell")) {
    await app.rightClick("id:project-row-/work/dot-code");
    await app.waitFor("label:Trust project");
    await app.press("label:Trust project");
    await app.waitUntil(() => app.texts().includes("Project not trusted") === false);
    expect(app.texts()).toContain("No project");
  }
});

function filesPreviewFixture(): Fixture {
  const rootListing: FileBrowseRow = {
    ok: true,
    root: "work",
    rootPath: "/work/dot-code",
    folder: ".",
    relative: "",
    items: [
      {
        name: "src",
        path: "src",
        relative: "src",
        directory: true,
        size: 0,
        modified: null,
      },
      {
        name: "App.tsx",
        path: "App.tsx",
        relative: "App.tsx",
        directory: false,
        size: 62,
        modified: "2026-12-20T09:00:00Z",
      },
      {
        name: "Cargo.lock",
        path: "Cargo.lock",
        relative: "Cargo.lock",
        directory: false,
        size: 20,
        modified: "2026-12-20T09:00:00Z",
      },
      {
        name: "Dockerfile",
        path: "Dockerfile",
        relative: "Dockerfile",
        directory: false,
        size: 18,
        modified: "2026-12-20T09:00:00Z",
      },
      {
        name: "README.md",
        path: "README.md",
        relative: "README.md",
        directory: false,
        size: 22,
        modified: "2026-12-20T09:00:00Z",
      },
      {
        name: "data.json",
        path: "data.json",
        relative: "data.json",
        directory: false,
        size: 24,
        modified: "2026-12-20T09:00:00Z",
      },
      {
        name: "main.rs",
        path: "main.rs",
        relative: "main.rs",
        directory: false,
        size: 96,
        modified: "2026-12-20T09:00:00Z",
      },
      {
        name: "run.sh",
        path: "run.sh",
        relative: "run.sh",
        directory: false,
        size: 16,
        modified: "2026-12-20T09:00:00Z",
      },
      {
        name: "shot.png",
        path: "shot.png",
        relative: "shot.png",
        directory: false,
        size: 10,
        modified: "2026-12-20T09:00:00Z",
      },
      {
        name: "theme.css",
        path: "theme.css",
        relative: "theme.css",
        directory: false,
        size: 28,
        modified: "2026-12-20T09:00:00Z",
      },
    ],
  };
  const contents: Record<string, FileContentRow> = {
    "work:main.rs": {
      ok: true,
      root: "work",
      path: "main.rs",
      absPath: "/work/dot-code/main.rs",
      name: "main.rs",
      kind: "text",
      size: 96,
      mime: "text/plain",
      content:
        'fn compute_total() {\n    let total = 42; // sum\n    println!("total");\n}\n',
      truncated: false,
    },
    "work:App.tsx": {
      ok: true,
      root: "work",
      path: "App.tsx",
      absPath: "/work/dot-code/App.tsx",
      name: "App.tsx",
      kind: "text",
      size: 62,
      mime: "text/plain",
      content: 'export const App = () => <div className="box">ok</div>;\n',
      truncated: false,
    },
    "work:README.md": {
      ok: true,
      root: "work",
      path: "README.md",
      absPath: "/work/dot-code/README.md",
      name: "README.md",
      kind: "markdown",
      size: 22,
      mime: "text/markdown",
      content: "# Hello\nreadme body",
      truncated: false,
    },
  };
  return activeFixture(
    {},
    { fileListings: { "work:.": rootListing }, fileContents: contents },
  );
}

function normalizedTexts(app: App): string[] {
  return app.texts().map((text) => text.replace(/\u00a0/g, " "));
}

function hasLayoutType(nodes: LayoutTreeNode[], type: string): boolean {
  return nodes.some(
    (node) =>
      node.type === type || hasLayoutType(node.children, type),
  );
}

test("files tree and preview render distinct file icons and highlighted code", async () => {
  const app = await openHarness(filesPreviewFixture());
  await app.waitFor("id:composer-dock");
  const terminal = app.shows("id:terminal-shell");
  await app.press("label:Workspace menu");
  await app.press("Files");
  await app.waitFor("id:files-tree");

  for (const type of [
    "folder",
    "tsx",
    "lock",
    "config",
    "md",
    "json",
    "rust",
    "shell",
    "image",
    "css",
  ]) {
    expect(app.shows(`id:file-type-tree-${type}`)).toBe(true);
  }
  const rustIcon = app.layout("id:file-type-tree-rust");
  const tsxIcon = app.layout("id:file-type-tree-tsx");
  expect(rustIcon).not.toBeNull();
  expect(tsxIcon).not.toBeNull();
  if (rustIcon && tsxIcon) {
    expect(rustIcon.x).toBe(tsxIcon.x);
    expect(rustIcon.width).toBe(tsxIcon.width);
  }
  if (terminal) {
    const texts = app.texts();
    expect(texts).toContain("▰");
    expect(texts).toContain("#");
    expect(texts).toContain("≡");
    expect(texts).toContain("▤");
    expect(texts).toContain("▣");
    expect(texts).toContain(">");
  }

  await app.press("main.rs");
  await app.waitFor("id:file-preview");
  await app.waitFor("id:file-code-block");
  expect(app.shows("id:file-code-language")).toBe(true);
  expect(app.shows("id:file-type-header-rust")).toBe(true);
  expect(app.shows("id:file-type-tab-rust")).toBe(true);
  const texts = normalizedTexts(app);
  expect(texts.some((text) => text.includes("Rust"))).toBe(true);
  expect(texts.some((text) => text.includes("fn"))).toBe(true);
  expect(texts.some((text) => text.includes("compute_total"))).toBe(true);
  expect(texts.some((text) => text.includes("42"))).toBe(true);
  expect(texts.some((text) => text.includes("// sum"))).toBe(true);

  if (!terminal) {
    const keyword = app.spanStyle("text:fn");
    const functionName = app.spanStyle("text:compute_total");
    expect(keyword.color).not.toBe(functionName.color);
  }
});

test("preview tabs switch and close without changing the side drawer width", async () => {
  const app = await openHarness(filesPreviewFixture());
  await app.waitFor("id:composer-dock");
  const terminal = app.shows("id:terminal-shell");
  await app.press("label:Workspace menu");
  await app.press("Files");
  await app.waitFor("id:files-tree");
  const drawerWidth = app.layout("id:side-drawer")!.width;
  const transcriptWidth = app.layout("id:transcript")!.width;

  await app.press("main.rs");
  await app.waitFor("id:file-preview");
  await app.waitFor("id:file-code-block");
  expect(app.layout("id:side-drawer")!.width).toBe(drawerWidth);
  expect(app.layout("id:transcript")!.width).toBe(transcriptWidth);
  if (terminal) {
    expect(app.shows("id:files-tree")).toBe(false);
  }

  await app.press("label:Browse files");
  await app.waitFor("id:files-tree");
  await app.waitUntil(() => app.shows("id:file-preview") === false);
  expect(app.layout("id:side-drawer")!.width).toBe(drawerWidth);

  await app.press("App.tsx");
  await app.waitFor("id:file-preview");
  await app.waitFor("id:file-type-tab-tsx");
  await app.waitFor("id:file-type-header-tsx");
  expect(app.layout("id:side-drawer")!.width).toBe(drawerWidth);
  expect(normalizedTexts(app).some((text) => text.includes("TSX"))).toBe(true);

  await app.press("role:tab[main.rs]");
  await app.waitFor("id:file-type-header-rust");
  expect(app.layout("id:side-drawer")!.width).toBe(drawerWidth);

  await app.press("label:Close main.rs");
  await app.waitFor("id:file-type-header-tsx");
  expect(app.layout("id:side-drawer")!.width).toBe(drawerWidth);

  await app.press("label:Close App.tsx");
  await app.waitFor("id:files-tree");
  expect(app.shows("id:side-drawer")).toBe(true);
  expect(app.shows("id:file-preview")).toBe(false);
  expect(app.layout("id:side-drawer")!.width).toBe(drawerWidth);
  expect(app.layout("id:transcript")!.width).toBe(transcriptWidth);
});

test("wide files drawer splits tree and preview without resizing", async () => {
  const app = await openHarness(filesPreviewFixture());
  await app.waitFor("id:composer-dock");
  const terminal = app.shows("id:terminal-shell");
  await app.press("label:Workspace menu");
  await app.press("Files");
  await app.waitFor("id:files-tree");
  if (terminal) {
    expect(app.shows("id:files-panel-layout")).toBe(true);
    return;
  }

  const initialDrawer = app.layout("id:side-drawer")!.width;
  await app.drag("role:adjustable[Resize side panel]", { x: -320, y: 0 });
  await app.waitUntil(() => app.layout("id:side-drawer")!.width > initialDrawer + 120);
  const wideDrawer = app.layout("id:side-drawer")!.width;
  expect(wideDrawer).toBeLessThanOrEqual(720);

  await app.press("main.rs");
  await app.waitFor("id:file-preview");
  await app.waitFor("id:file-code-block");
  expect(app.shows("id:files-tree")).toBe(true);
  expect(app.shows("id:files-tree-pane")).toBe(true);
  expect(app.shows("id:files-preview-pane")).toBe(true);
  const treePane = app.layout("id:files-tree-pane")!;
  const previewPane = app.layout("id:files-preview-pane")!;
  expect(treePane.width).toBe(200);
  expect(previewPane.width).toBeGreaterThan(260);
  expect(previewPane.x).toBeGreaterThanOrEqual(treePane.x + treePane.width);
  expect(app.layout("id:side-drawer")!.width).toBe(wideDrawer);
  expect(app.shows("id:file-type-tree-rust")).toBe(true);
  expect(app.shows("id:file-type-header-rust")).toBe(true);

  await app.press("label:Close main.rs");
  await app.waitFor("id:files-tree");
  await app.waitUntil(() => app.shows("id:file-preview") === false);
  expect(app.layout("id:side-drawer")!.width).toBe(wideDrawer);
  const fullTree = app.layout("id:files-tree-pane")!;
  expect(fullTree.width).toBeGreaterThan(320);
});

test("file actions limit browser previews, save copies and preview tables safely", async () => {
  const listing: FileBrowseRow = {
    ok: true,
    root: "work",
    rootPath: "/work/dot-code",
    folder: ".",
    relative: ".",
    cut: true,
    items: [
      {
        name: "notes.txt",
        path: "notes.txt",
        relative: "notes.txt",
        directory: false,
        size: 10,
        modified: "2026-12-20T09:00:00Z",
      },
      {
        name: "index.html",
        path: "index.html",
        relative: "index.html",
        directory: false,
        size: 80,
        modified: "2026-12-20T09:00:00Z",
      },
      {
        name: "data.tsv",
        path: "data.tsv",
        relative: "data.tsv",
        directory: false,
        size: 30,
        modified: "2026-12-20T09:00:00Z",
      },
      {
        name: "host.csv",
        path: "host.csv",
        relative: "host.csv",
        directory: false,
        size: 20,
        modified: "2026-12-20T09:00:00Z",
      },
      {
        name: "icon.svg",
        path: "icon.svg",
        relative: "icon.svg",
        directory: false,
        size: 70,
        modified: "2026-12-20T09:00:00Z",
      },
    ],
  };
  const contents: Record<string, FileContentRow> = {
    "work:notes.txt": {
      ok: true,
      root: "work",
      path: "notes.txt",
      absPath: "/work/dot-code/notes.txt",
      name: "notes.txt",
      kind: "text",
      size: 10,
      mime: "text/plain",
      content: "notes body",
      truncated: false,
    },
    "work:index.html": {
      ok: true,
      root: "work",
      path: "index.html",
      absPath: "/work/dot-code/index.html",
      name: "index.html",
      kind: "html",
      size: 80,
      mime: "text/html",
      content: "<html><body><script>window.pwned = 1;</script>hello</body></html>",
      truncated: false,
    },
    "work:data.tsv": {
      ok: true,
      root: "work",
      path: "data.tsv",
      absPath: "/work/dot-code/data.tsv",
      name: "data.tsv",
      kind: "text",
      size: 30,
      mime: "text/plain",
      content: "name\tvalue\nalpha\t1\n",
      truncated: false,
    },
    "work:host.csv": {
      ok: true,
      root: "work",
      path: "host.csv",
      absPath: "/work/dot-code/host.csv",
      name: "host.csv",
      kind: "csv",
      size: 20,
      mime: "text/csv",
      rows: [
        ["h1", "h2"],
        ["a", "b"],
      ],
      cut: true,
      truncated: false,
    },
    "work:icon.svg": {
      ok: true,
      root: "work",
      path: "icon.svg",
      absPath: "/work/dot-code/icon.svg",
      name: "icon.svg",
      kind: "text",
      size: 70,
      mime: "image/svg+xml",
      content:
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><script>window.svgPwned = 1;</script></svg>",
      truncated: false,
    },
  };
  const app = await openHarness(
    activeFixture(
      {},
      {
        pickedSavePath: "/tmp/notes-copy.txt",
        fileListings: { "work:.": listing },
        fileContents: contents,
      },
    ),
  );
  await app.waitFor("id:composer-dock");
  await app.press("label:Workspace menu");
  await app.press("Files");
  await app.waitFor("id:files-tree");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("This folder is too large")),
  );

  await app.press("label:File actions: notes.txt");
  await app.waitFor("label:Preview in sidebar");
  expect(app.shows("label:Open in browser")).toBe(false);
  await app.press("label:Save a copy…");
  if (app.shows("id:terminal-shell")) {
    await app.waitUntil(() =>
      app
        .texts()
        .some((text) => text.includes("Choose an absolute destination path.")),
    );
    await app.type("label:Save a copy", "/tmp/notes-copy.txt");
    await app.press("id:prompt-confirm");
  }
  await app.waitFor("text:Saved a copy to /tmp/notes-copy.txt");

  await app.press("label:File actions: index.html");
  await app.waitFor("label:Open in browser");
  await app.press("label:Preview in sidebar");
  await app.waitFor("id:file-preview");
  await app.waitFor("text:Rendered HTML preview is disabled");
  expect(app.texts().join("\n")).toContain("window.pwned = 1;");
  if (!app.shows("id:terminal-shell")) {
    expect(hasLayoutType(app.layoutTree(), "webView")).toBe(false);
  }
  expect(app.shows("label:Show HTML source")).toBe(false);

  await app.press("label:Browse files");
  await app.waitFor("id:files-tree");
  await app.press("icon.svg");
  await app.waitFor("id:file-preview");
  expect(app.texts().join("\n")).toContain("window.svgPwned = 1;");
  if (!app.shows("id:terminal-shell")) {
    expect(hasLayoutType(app.layoutTree(), "webView")).toBe(false);
  }
  expect(app.shows("label:Open in browser")).toBe(false);

  await app.press("label:Browse files");
  await app.waitFor("id:files-tree");
  await app.press("data.tsv");
  await app.waitFor("id:file-preview");
  for (const cell of ["name", "value", "alpha", "1"]) {
    expect(app.texts()).toContain(cell);
  }

  await app.press("label:Browse files");
  await app.waitFor("id:files-tree");
  await app.press("host.csv");
  await app.waitFor("id:file-preview");
  for (const cell of ["h1", "h2", "a", "b"]) {
    expect(app.texts()).toContain(cell);
  }
  expect(app.texts()).toContain("More rows available in the downloaded file.");
});

test("code preview wraps lines and refresh keeps the reading position", async () => {
  const longLine = `const long = "${"x".repeat(600)}";\n`;
  const markdown = [
    "# Scrollable",
    ...Array.from(
      { length: 180 },
      (_, index) => `Paragraph ${index}\n\n${"Content ".repeat(18)}`,
    ),
    "END MARKER",
  ].join("\n\n");
  const listing: FileBrowseRow = {
    ok: true,
    root: "work",
    rootPath: "/work/dot-code",
    folder: ".",
    relative: ".",
    items: [
      {
        name: "wrap.ts",
        path: "wrap.ts",
        relative: "wrap.ts",
        directory: false,
        size: longLine.length,
        modified: null,
      },
      {
        name: "scroll.md",
        path: "scroll.md",
        relative: "scroll.md",
        directory: false,
        size: markdown.length,
        modified: null,
      },
    ],
  };
  const app = await openHarness(
    activeFixture(
      {},
      {
        fileListings: { "work:.": listing },
        fileContents: {
          "work:wrap.ts": {
            ok: true,
            root: "work",
            path: "wrap.ts",
            absPath: "/work/dot-code/wrap.ts",
            name: "wrap.ts",
            kind: "text",
            size: longLine.length,
            mime: "text/plain",
            content: longLine,
            truncated: false,
          },
          "work:scroll.md": {
            ok: true,
            root: "work",
            path: "scroll.md",
            absPath: "/work/dot-code/scroll.md",
            name: "scroll.md",
            kind: "markdown",
            size: markdown.length,
            mime: "text/markdown",
            content: markdown,
            truncated: false,
          },
        },
      },
    ),
  );
  await app.waitFor("id:composer-dock");
  await app.press("label:Workspace menu");
  await app.press("Files");
  await app.waitFor("id:files-tree");
  await app.press("wrap.ts");
  await app.waitFor("id:file-code-block");
  const unwrappedHeight = app.layout("id:file-code-block")!.height;
  await app.press("id:file-code-wrap");
  await app.waitUntil(
    () => app.layout("id:file-code-block")!.height > unwrappedHeight + 20,
  );
  expect(app.accessibility("id:file-code-wrap")?.pressed).toBe("true");

  await app.press("label:Browse files");
  await app.waitFor("id:files-tree");
  await app.press("scroll.md");
  await app.waitFor("text:Scrollable");
  await app.scroll("id:file-preview-scroll", 5000);
  await app.waitFor("text:END MARKER");
  const before = app.layout("text:END MARKER")!.y;
  await app.press("label:Refresh panel");
  await app.wait(50);
  const after = app.layout("text:END MARKER")!.y;
  expect(Math.abs(after - before)).toBeLessThan(5);
  expect(app.texts()).toContain("END MARKER");
});

test("file preview tabs switch with arrow, home and end keys", async () => {
  const app = await openHarness(
    filesPreviewFixture(),
    { width: 1280, height: 800 },
    { platform: "linux" },
  );
  await app.waitFor("id:composer-dock");
  await app.press("label:Workspace menu");
  await app.press("Files");
  await app.waitFor("id:files-tree");
  await app.press("main.rs");
  await app.waitFor("id:file-type-header-rust");
  await app.press("label:Browse files");
  await app.waitFor("id:files-tree");
  await app.press("App.tsx");
  await app.waitFor("id:file-type-header-tsx");
  await app.press("role:tab[main.rs]");
  await app.waitFor("id:file-type-header-rust");
  await app.keyboard.press("right");
  await app.waitFor("id:file-type-header-tsx");
  await app.keyboard.press("left");
  await app.waitFor("id:file-type-header-rust");
  await app.keyboard.press("end");
  await app.waitFor("id:file-type-header-tsx");
  await app.keyboard.press("home");
  await app.waitFor("id:file-type-header-rust");
});

test("projectless files can be copied or moved into a new project", async () => {
  const projectless = session("c1", "Private chat", false, "gpt-test", undefined, {
    cwd: "/tmp/dot-code/workspaces/c1",
    noProject: true,
  });
  const listing: FileBrowseRow = {
    ok: true,
    root: "work",
    rootPath: projectless.cwd,
    folder: ".",
    relative: ".",
    items: [
      {
        name: "notes.txt",
        path: "notes.txt",
        relative: "notes.txt",
        directory: false,
        size: 4,
        modified: null,
      },
    ],
  };
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [],
      conversations: [projectless],
      activeId: "c1",
      title: "Private chat",
      cwd: projectless.cwd,
      currentProject: {
        cwd: "",
        name: "",
        root: "",
        branch: "",
        trusted: false,
        exists: false,
        sessions: [],
      },
      profiles: [readyProfile()],
      models: {
        connection: "openai",
        loading: false,
        models: [{ id: "gpt-test" }],
        error: null,
      },
    }),
    fileListings: { "work:.": listing },
    fileContents: {
      "work:notes.txt": {
        ok: true,
        root: "work",
        path: "notes.txt",
        absPath: `${projectless.cwd}/notes.txt`,
        name: "notes.txt",
        kind: "text",
        size: 4,
        mime: "text/plain",
        content: "note",
        truncated: false,
      },
    },
  });
  await app.waitFor("id:sidebar");
  await app.press("label:Show the side panel");
  await app.waitFor("id:files-panel");
  await app.press("label:Folder actions");
  await app.waitFor("label:Copy workspace to project…");
  expect(app.shows("label:Move workspace to project…")).toBe(true);
  await app.press("label:Copy workspace to project…");
  await app.waitFor("text:Copy workspace to project");
  await app.type("label:Copy workspace to project", "/tmp/copied-project");
  await app.press("id:prompt-confirm");
  await app.waitFor(
    "text:Project ready at /tmp/copied-project. The original conversation is preserved.",
  );

  await app.press("label:Folder actions");
  await app.press("label:Move workspace to project…");
  await app.type("label:Move workspace to project", "/tmp/moved-project");
  await app.press("id:prompt-confirm");
  await app.waitFor("text:Move working files?");
  await app.press("label:Move files");
  await app.waitFor(
    "text:Project ready at /tmp/moved-project. The original conversation is preserved.",
  );
  expect(app.texts()).toContain("Private chat");
});

test("subscription applies the initial push and a later external push to settings and snapshot", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        settings: { configPath: "/tmp/initial-config.json" },
        externalPush: {
          delayMs: 5000,
          sessions: [...sessions, session("s3", "Pushed session")],
          settings: { configPath: "/tmp/external-config.json" },
        },
      },
    ),
  );
  await app.waitFor("id:composer-input");
  await app.press("Settings");
  await app.waitFor("id:settings-window");
  await app.press("label:General settings");
  await app.waitFor("text:Configuration: /tmp/initial-config.json", { timeout: 10000 });
  await app.press("label:Close settings");
  await app.waitFor("id:composer-input", { timeout: 10000 });
  expect(app.texts()).toContain("Fix login");

  await app.waitUntil(
    () => app.texts().some((text) => text.includes("Pushed session")),
    { timeout: 10000 },
  );
  await app.press("Settings");
  await app.waitFor("id:settings-window", { timeout: 10000 });
  await app.press("label:General settings");
  await app.waitFor("text:Configuration: /tmp/external-config.json");
});

test("workspace unsubscribes once before shutdown on unmount and ignores late pushes", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        testUnmount: true,
        externalPush: {
          delayMs: 350,
          sessions: [...sessions, session("s3", "Late session")],
        },
      },
    ),
  );
  await app.waitFor("id:composer-input");
  await app.press("label:Unmount workspace");
  await app.waitFor("id:unmounted");
  const finalStatus =
    "SUBSCRIBES 1 UNSUBSCRIBES 1 LISTENING 0 SHUTDOWNS 1 LIFECYCLE subscribe,unsubscribe,shutdown";
  await app.waitUntil(() => app.texts().some((text) => text.includes(finalStatus)));
  await app.wait(500);
  expect(app.texts().some((text) => text.includes(finalStatus))).toBe(true);
});


test("composer attachments render compact tiles, open the lightbox and remove cleanly", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        pickedImages: ["/tmp/shot.png"],
        images: {
          "/tmp/shot.png": {
            name: "shot.png",
            mime: "image/png",
            path: "/tmp/shot.png",
            bytes: 512,
            originalBytes: 1024,
            resized: true,
            width: 64,
            height: 64,
          },
        },
        attachments: {
          "/work/dot-code/src/app.ts": {
            ok: true,
            attachment: {
              name: "app.ts",
              path: "/work/dot-code/src/app.ts",
              mime: "text/plain",
              kind: "text",
              size: 48,
              text: "export const app = 1;\n",
              truncated: false,
            },
          },
        },
      },
    ),
  );
  await app.waitFor("id:composer-dock");
  const terminal = app.shows("id:terminal-shell");

  await attachImageViaMenu(app, "/tmp/shot.png");
  await app.waitFor("label:Attached image shot.png");
  await attachFileViaPath(app, "/work/dot-code/src/app.ts");
  await app.waitFor("label:Attached text app.ts");
  await app.waitFor("text:app.ts");
  expect(app.texts()).toContain("app.ts");
  expect(app.texts().some((text) => text.includes("48 B") || text.includes("text/plain"))).toBe(true);
  expect(app.shows("label:Remove shot.png")).toBe(true);
  expect(app.shows("label:Remove app.ts")).toBe(true);

  const attachments = app.layout("id:composer-attachments");
  const dock = app.layout("id:composer-dock");
  expect(attachments).not.toBeNull();
  expect(dock).not.toBeNull();
  expect(attachments!.width).toBeLessThanOrEqual(dock!.width + 1);

  if (terminal) {
    expect(app.texts()).toContain("IMG");
    expect(app.texts()).toContain("TXT");
    expect(app.shows("id:composer-attachment-image-0")).toBe(false);
  } else {
    expect(app.shows("id:composer-attachment-image-0")).toBe(true);
    expect(app.shows("id:file-type-ts")).toBe(true);
    await app.hover("label:Attached image shot.png");
  }

  await app.press("label:Attached image shot.png");
  await app.waitFor("id:image-lightbox");
  expect(app.texts()).toContain("shot.png");
  if (terminal) {
    expect(app.texts().some((text) => text.includes("unavailable in the terminal"))).toBe(true);
  }
  await app.press("Close image preview");
  await app.waitUntil(() => app.shows("id:image-lightbox") === false);

  await app.press("label:Remove shot.png");
  await app.waitUntil(() => app.shows("label:Attached image shot.png") === false);
  expect(app.shows("label:Attached text app.ts")).toBe(true);
  await app.press("label:Remove app.ts");
  await app.waitUntil(() => app.shows("id:composer-attachments") === false);
});

test("dropping image and file URIs attaches them without opening a file", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        images: {
          "/tmp/drop.png": {
            name: "drop.png",
            mime: "image/png",
            path: "/tmp/drop.png",
            bytes: 256,
            originalBytes: 256,
            resized: false,
            width: 32,
            height: 32,
          },
        },
        attachments: {
          "/work/dot-code/notes.txt": {
            ok: true,
            attachment: {
              name: "notes.txt",
              path: "/work/dot-code/notes.txt",
              mime: "text/plain",
              kind: "text",
              size: 12,
              text: "hello notes",
              truncated: false,
            },
          },
        },
      },
    ),
  );
  await app.waitFor("id:composer-dock");
  if (app.shows("id:terminal-shell")) {
    return;
  }
  await app.dropFiles("id:composer-dock", [
    "file:///tmp/drop.png",
    "file:///work/dot-code/notes.txt",
  ]);
  await app.waitFor("label:Attached image drop.png");
  await app.waitFor("label:Attached text notes.txt");
  expect(app.shows("id:composer-attachment-image-0")).toBe(true);
  expect(app.shows("label:Remove drop.png")).toBe(true);
  expect(app.shows("label:Remove notes.txt")).toBe(true);
  expect(app.shows("id:side-drawer")).toBe(false);
  expect(app.shows("id:composer-drop-hint")).toBe(false);
});

test("sending an image keeps the transcript image and clears the composer", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        pickedImages: ["/tmp/shot.png"],
        images: {
          "/tmp/shot.png": {
            name: "shot.png",
            mime: "image/png",
            path: "/tmp/shot.png",
            bytes: 512,
            originalBytes: 512,
            resized: false,
            width: 64,
            height: 64,
          },
        },
      },
    ),
  );
  await app.waitFor("id:composer-dock");
  await attachImageViaMenu(app, "/tmp/shot.png");
  await app.waitFor("label:Attached image shot.png");
  await app.type("id:composer-input", "Describe the image");
  await app.press("Send");
  await app.waitUntil(() => app.shows("id:composer-attachments") === false);
  await app.waitFor("text:Describe the image");
  await app.waitFor("text:ECHO Describe the image");
  await app.waitFor("label:Attached image shot.png");
  expect(app.value("id:composer-input")).toBe("");
  expect(app.count("label:Attached image shot.png")).toBeGreaterThan(0);
});

test("queued attachments survive take back and stop", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        holdRun: true,
        pickedImages: ["/tmp/shot.png"],
        images: {
          "/tmp/shot.png": {
            name: "shot.png",
            mime: "image/png",
            path: "/tmp/shot.png",
            bytes: 512,
            originalBytes: 512,
            resized: false,
            width: 64,
            height: 64,
          },
        },
      },
    ),
  );
  await app.waitFor("id:composer-input");
  await app.type("id:composer-input", "first task");
  await app.press("Send");
  await app.waitFor("text:Stop");

  await attachImageViaMenu(app, "/tmp/shot.png");
  await app.waitFor("label:Attached image shot.png");
  await app.type("id:composer-input", "queued with image");
  await app.keyboard.press("mod+enter");
  await app.waitFor("text:Waiting to be sent · 1 attachment");
  expect(app.texts()).toContain("IMG shot.png");
  expect(app.shows("id:composer-attachments")).toBe(false);

  await app.press("Take back");
  await app.waitFor("label:Attached image shot.png");
  expect(app.value("id:composer-input")).toContain("queued with image");
  expect(app.texts().some((text) => text.includes("Waiting to be sent"))).toBe(false);

  await app.keyboard.press("escape");
  await app.waitFor("text:STOPPED");
  expect(app.shows("label:Attached image shot.png")).toBe(true);
  await app.press("label:Remove shot.png");
  await app.waitUntil(() => app.shows("label:Attached image shot.png") === false);
}, 60000);

test("draft attachments follow each session and removals persist", async () => {
  const eventsBySession = {
    s1: [event("assistant", { text: "First session" })],
    s2: [event("assistant", { text: "Session B selected" })],
  };
  const app = await openHarness(
    activeFixture(
      { events: eventsBySession.s1 },
      {
        eventsBySession,
        pickedImages: ["/tmp/shot.png"],
        images: {
          "/tmp/shot.png": {
            name: "shot.png",
            mime: "image/png",
            path: "/tmp/shot.png",
            bytes: 512,
            originalBytes: 512,
            resized: false,
            width: 64,
            height: 64,
          },
        },
      },
    ),
  );
  await app.waitFor("id:composer-dock");
  await attachImageViaMenu(app, "/tmp/shot.png");
  await app.waitFor("label:Attached image shot.png");
  await app.type("id:composer-input", "draft in s1");

  await app.press("label:Session B");
  await app.waitFor("text:Session B selected");
  expect(app.shows("id:composer-attachments")).toBe(false);
  expect(app.value("id:composer-input")).toBe("");
  await app.type("id:composer-input", "draft in s2");

  await app.press("label:Fix login");
  await app.waitUntil(() => app.value("id:composer-input") === "draft in s1");
  await app.waitFor("label:Attached image shot.png");
  await app.press("label:Remove shot.png");
  await app.waitUntil(() => app.shows("label:Attached image shot.png") === false);

  await app.press("label:Session B");
  await app.waitUntil(() => app.value("id:composer-input") === "draft in s2");
  expect(app.shows("id:composer-attachments")).toBe(false);
  await app.press("label:Fix login");
  await app.waitUntil(() => app.value("id:composer-input") === "draft in s1");
  expect(app.shows("id:composer-attachments")).toBe(false);
});

test("external pushes keep staged draft attachments", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        pickedImages: ["/tmp/shot.png"],
        images: {
          "/tmp/shot.png": {
            name: "shot.png",
            mime: "image/png",
            path: "/tmp/shot.png",
            bytes: 512,
            originalBytes: 512,
            resized: false,
            width: 64,
            height: 64,
          },
        },
        externalPush: {
          delayMs: 220,
          sessions: [...sessions, session("s3", "External session")],
          settings: { configPath: "/tmp/external-config.json" },
        },
      },
    ),
  );
  await app.waitFor("id:composer-dock");
  await attachImageViaMenu(app, "/tmp/shot.png");
  await app.waitFor("label:Attached image shot.png");
  await app.type("id:composer-input", "keep attachment");
  await app.press("Settings");
  await app.waitFor("id:settings-window");
  await app.press("label:General settings");
  await app.waitFor("text:Configuration: /tmp/external-config.json");
  await app.press("label:Close settings");
  await app.waitFor("id:composer-input");
  expect(app.value("id:composer-input")).toBe("keep attachment");
  expect(app.shows("label:Attached image shot.png")).toBe(true);
  expect(app.texts()).toContain("External session");
});

test("pasting text leaves the composer text unchanged", async () => {
  const app = await openHarness(activeFixture());
  await app.waitFor("id:composer-input");
  await app.paste("id:composer-input", { text: "plain paste" });
  expect(app.value("id:composer-input")).toBe("plain paste");
  expect(app.shows("id:composer-attachments")).toBe(false);
});

test("composer paste attaches images, files and local file URLs without path text", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        attachments: {
          "/work/dot-code/notes.txt": {
            ok: true,
            attachment: {
              name: "notes.txt",
              path: "/work/dot-code/notes.txt",
              mime: "text/plain",
              kind: "text",
              size: 12,
              text: "hello notes",
              truncated: false,
            },
          },
        },
      },
    ),
  );
  await app.waitFor("id:composer-input");
  const terminal = app.shows("id:terminal-shell");
  if (terminal) {
    await app.paste("id:composer-input", {
      files: ["crates/ui/tests/fixtures/shot.png"],
    });
    await app.waitFor(
      "text:Attachments cannot be pasted in the terminal. Use Attach file by path instead.",
    );
    expect(app.shows("id:composer-attachments")).toBe(false);
    await app.paste("id:composer-input", { text: "terminal paste" });
    expect(app.value("id:composer-input")).toBe("terminal paste");
    return;
  }

  await app.paste("id:composer-input", {
    files: ["crates/ui/tests/fixtures/shot.png"],
  });
  await app.waitFor("label:Attached image shot.png");
  expect(app.value("id:composer-input")).toBe("");
  expect(app.shows("id:composer-attachment-image-0")).toBe(true);

  await app.paste("id:composer-input", {
    files: ["crates/ui/tests/fixtures/shot.png"],
  });
  await app.waitFor("text:This image is already attached.");
  expect(app.count("label:Attached image shot.png")).toBe(1);

  await app.paste("id:composer-input", { text: "plain text" });
  expect(app.value("id:composer-input")).toBe("plain text");
  expect(app.count("label:Attached image shot.png")).toBe(1);
  await app.clear("id:composer-input");

  await app.paste("id:composer-input", {
    files: ["crates/ui/tests/fixtures/notes.txt"],
  });
  await app.waitFor("label:Attached text notes.txt");
  expect(app.value("id:composer-input")).toBe("");
  expect(app.texts().some((text) => text.includes("24 B"))).toBe(true);
  await app.press("label:Remove notes.txt");
  await app.waitUntil(() => app.shows("label:Attached text notes.txt") === false);

  await app.paste("id:composer-input", {
    uris: ["file:///work/dot-code/notes.txt"],
  });
  await app.waitFor("label:Attached text notes.txt");
  expect(app.value("id:composer-input")).toBe("");

  await app.paste("id:composer-input", {
    text: "look at this",
    uris: ["file:///work/dot-code/extra.png"],
  });
  await app.waitFor("label:Attached image extra.png");
  expect(app.value("id:composer-input")).toBe("look at this");
  expect(app.shows("id:composer-attachment-image-2")).toBe(true);
});

test("composer paste enforces the eight image limit", async () => {
  const app = await openHarness(activeFixture());
  await app.waitFor("id:composer-input");
  if (app.shows("id:terminal-shell")) {
    return;
  }
  const uris = Array.from({ length: 9 }, (_, index) => `file:///work/dot-code/img-${index + 1}.png`);
  await app.paste("id:composer-input", { uris });
  await app.waitFor("text:Eight images at most.");
  await app.waitFor("label:Attached image img-8.png");
  expect(app.shows("label:Attached image img-9.png")).toBe(false);
  expect(app.count("id:composer-attachments")).toBe(1);
});

test("attachment-only messages send with image paths", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        pickedImages: ["/tmp/shot.png"],
        images: {
          "/tmp/shot.png": {
            name: "shot.png",
            mime: "image/png",
            path: "/tmp/shot.png",
            bytes: 512,
            originalBytes: 512,
            resized: false,
            width: 64,
            height: 64,
          },
        },
      },
    ),
  );
  await app.waitFor("id:composer-dock");
  await attachImageViaMenu(app, "/tmp/shot.png");
  await app.waitFor("label:Attached image shot.png");
  expect(app.value("id:composer-input")).toBe("");
  await app.press("Send");
  await app.waitUntil(() => app.shows("id:composer-attachments") === false);
  await app.waitFor("text:(see the image)");
  await app.waitFor("label:Attached image shot.png");
  expect(app.shows("id:composer-attachments")).toBe(false);
});

test("attach menu keeps the clipboard paste entry as a discoverable fallback", async () => {
  const app = await openHarness(activeFixture());
  await app.waitFor("id:composer-dock");
  const terminal = app.shows("id:terminal-shell");
  await app.waitFor("label:Attach images or files");
  await app.press("label:Attach images or files");
  if (terminal) {
    expect(app.shows("label:Attach file by path…")).toBe(true);
    expect(app.shows("label:Paste image from clipboard")).toBe(false);
    expect(app.shows("label:Choose images…")).toBe(false);
    await app.press("Attach file by path…");
    await app.waitFor("text:Attach file");
    await app.keyboard.press("escape");
    await app.waitUntil(() => app.shows("text:Attach file") === false);
    return;
  }
  expect(app.shows("label:Choose images…")).toBe(true);
  expect(app.shows("label:Paste image from clipboard")).toBe(true);
  expect(app.shows("label:Attach file by path…")).toBe(true);
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.shows("label:Paste image from clipboard") === false);
});

test("changes panel loads a large multi-step diff across chunks without truncation", async () => {
  const longLine = `${"A".repeat(35_000)}TAIL_MARKER_END`;
  const stepOne = [
    "diff --git a/src/app.ts b/src/app.ts",
    "--- a/src/app.ts",
    "+++ b/src/app.ts",
    "@@ -0,0 +1,2 @@",
    `+${longLine}`,
    `+${"B".repeat(35_000)}`,
  ].join("\n");
  const stepTwo = [
    "diff --git a/src/other.ts b/src/other.ts",
    "--- /dev/null",
    "+++ b/src/other.ts",
    "@@ -0,0 +1 @@",
    "+second-step-marker",
  ].join("\n");
  const checkpointFiles = {
    ...baseCheckpoint,
    steps: [
      { step: 1, callId: "call-1", patchPath: "/tmp/dot-code/session/changes/0001.patch" },
      { step: 2, callId: "call-2", patchPath: "/tmp/dot-code/session/changes/0002.patch" },
    ],
    files: [
      ...baseCheckpoint.files,
      {
        step: 2,
        path: "src/other.ts",
        status: "added" as const,
        added: 1,
        removed: 0,
        binary: false,
      },
    ],
  };
  const app = await openHarness(
    activeFixture(
      {
        events: toolEvents,
        checkpoints: [checkpointFiles],
        git: {
          ...EMPTY_SNAPSHOT.git,
          available: true,
          isRepo: true,
          root: "/work/dot-code",
          branch: "main",
        },
      },
      {
        patches: { "s1:1": stepOne, "s1:2": stepTwo },
        patchChunkSize: 4096,
      },
    ),
  );
  await app.waitFor("id:main-header");
  await app.press("label:Workspace menu");
  await app.press("Changes");
  await app.waitFor("id:changes-panel");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("TAIL_MARKER_END")),
  );
  expect(app.texts().some((text) => text.includes("second-step-marker"))).toBe(true);
  expect(
    app.texts().some((text) => text.includes("truncated at the safety limit")),
  ).toBe(false);
});

test("changes review supports shift-selected line ranges", async () => {
  const app = await openHarness(
    activeFixture(
      { events: toolEvents, checkpoints: [baseCheckpoint] },
      { patches: { "s1:1": patchText } },
    ),
  );
  await app.waitFor("id:main-header");
  await app.press("label:Workspace menu");
  await app.press("Changes");
  await app.waitFor("id:changes-panel");
  await app.waitUntil(() => app.texts().includes("Current"));
  await app.waitFor("id:diff-line:new:1");
  await app.press("id:diff-line:new:1");
  await app.waitFor("text:Comment on src/app.ts:1");
  if (app.shows("id:terminal-shell")) {
    await app.type("label:Comment on src/app.ts:1", "Fix this line");
    await app.press("Add to draft");
    await app.waitFor("id:composer-input");
    expect(app.value("id:composer-input")).toContain("Review: src/app.ts:1");
    expect(app.value("id:composer-input")).toContain("const next = 2;");
    return;
  }
  await app.press("Cancel");
  await app.keyboard.down("shift");
  await app.press("id:diff-line:new:2");
  await app.keyboard.up("shift");
  await app.waitFor("text:Comment 2 lines");
  await app.press("text:Comment 2 lines");
  await app.waitFor("text:Comment on src/app.ts:1-2");
  await app.type("label:Comment on src/app.ts:1-2", "Fix both lines");
  await app.press("Add to draft");
  await app.waitFor("id:composer-input");
  const draft = app.value("id:composer-input");
  expect(draft).toContain("Review: src/app.ts:1-2");
  expect(draft).toContain("const next = 2;");
  expect(draft).toContain("export { next };");
});

test("changes panel queries staged files and shows overlap while a turn runs", async () => {
  const runningSession = session("s1", "Fix login", true, "gpt-test", "running");
  const stagedFile: GitFileRow = {
    path: "src/app.ts",
    index: "M",
    worktree: " ",
    staged: true,
    unstaged: false,
    untracked: false,
    added: 2,
    removed: 1,
    binary: false,
  };
  const app = await openHarness(
    activeFixture(
      {
        sessions: [runningSession],
        activeId: "s1",
        running: true,
        busy: true,
        events: toolEvents,
        checkpoints: [baseCheckpoint],
        git: {
          ...EMPTY_SNAPSHOT.git,
          available: true,
          isRepo: true,
          root: "/work/dot-code",
          branch: "main",
          dirty: true,
          stagedCount: 1,
        },
      },
      { patches: { "s1:1": patchText }, git: { files: [stagedFile] } },
    ),
  );
  await app.waitFor("id:main-header");
  await app.press("label:Workspace menu");
  await app.press("Changes");
  await app.waitFor("id:changes-panel");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("1 file is already staged in Git")),
  );
});

test("quick commit commits only staged files and never silently stages the rest", async () => {
  const staged: GitFileRow = {
    path: "staged.ts",
    index: "M",
    worktree: " ",
    staged: true,
    unstaged: false,
    untracked: false,
    added: 1,
    removed: 0,
    binary: false,
  };
  const unstaged: GitFileRow = {
    path: "unstaged.ts",
    index: " ",
    worktree: "M",
    staged: false,
    unstaged: true,
    untracked: false,
    added: 1,
    removed: 0,
    binary: false,
  };
  const app = await openHarness(
    activeFixture(
      {
        git: {
          ...EMPTY_SNAPSHOT.git,
          available: true,
          isRepo: true,
          root: "/work/dot-code",
          branch: "main",
          dirty: true,
          stagedCount: 1,
          unstagedCount: 1,
        },
        commit: {
          ...EMPTY_SNAPSHOT.commit,
          available: true,
          isRepo: true,
          stagedCount: 1,
          unstagedCount: 1,
          canCommit: true,
          conflict: false,
        },
      },
      { git: { files: [staged, unstaged] }, stagePathsError: "stage should not run" },
    ),
  );
  await app.waitFor("id:main-header");
  await app.press("label:Workspace menu");
  await app.press("Commit 2 changed files on main");
  await app.waitFor("text:Commit message");
  await app.type("label:Commit message", "Only staged");
  await app.press("Continue");
  await app.waitUntil(() => app.texts().includes("Committed"));
  expect(app.texts()).not.toContain("stage should not run");
  expect(app.texts().some((text) => text.includes("Stage all"))).toBe(false);
});

test("quick commit asks before staging all files when nothing is staged", async () => {
  const unstaged: GitFileRow = {
    path: "a.txt",
    index: " ",
    worktree: "M",
    staged: false,
    unstaged: true,
    untracked: false,
    added: 1,
    removed: 0,
    binary: false,
  };
  const app = await openHarness(
    activeFixture(
      {
        git: {
          ...EMPTY_SNAPSHOT.git,
          available: true,
          isRepo: true,
          root: "/work/dot-code",
          branch: "main",
          dirty: true,
          unstagedCount: 1,
        },
        commit: {
          ...EMPTY_SNAPSHOT.commit,
          available: true,
          isRepo: true,
          stagedCount: 0,
          unstagedCount: 1,
          canCommit: false,
          commitReason: "No staged changes to commit.",
          conflict: false,
        },
      },
      { git: { files: [unstaged] } },
    ),
  );
  await app.waitFor("id:main-header");
  await app.press("label:Workspace menu");
  await app.press("Commit 1 changed file on main");
  await app.waitFor("text:Commit message");
  await app.type("label:Commit message", "Stage all then commit");
  await app.press("Continue");
  await app.waitFor("text:Stage all files?");
  expect(app.texts().some((text) => text.includes("Stage all 1 changed files"))).toBe(true);
  await app.press("Stage all & commit");
  await app.waitUntil(() => app.texts().includes("Committed"));
});

test("worktree merge action confirms, runs, refreshes and shows blocked reasons", async () => {
  const main = {
    path: "/work/dot-code",
    shortPath: "dot-code",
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
  };
  const feature = {
    ...main,
    path: "/tmp/dot-code-worktrees/feature",
    shortPath: "feature",
    branch: "feature/x",
    isMain: false,
    isCurrent: false,
    canMerge: true,
    mergeReason: null,
    canRemove: true,
    removeReason: null,
  };
  const app = await openHarness(
    activeFixture(
      {
        git: {
          ...EMPTY_SNAPSHOT.git,
          available: true,
          isRepo: true,
          root: "/work/dot-code",
          branch: "main",
        },
        worktrees: {
          available: true,
          reason: null,
          repositoryRoot: "/work/dot-code",
          mainPath: "/work/dot-code",
          currentPath: "/work/dot-code",
          worktrees: [main, feature],
        },
      },
      {},
    ),
  );
  await app.waitFor("label:Workspace menu");
  await app.press("label:Workspace menu");
  await app.press("Git actions…");
  await app.waitFor("id:git-panel");
  await app.press("label:Worktrees tab");
  await app.waitFor("text:feature/x");
  await app.press("Merge worktree…");
  await app.waitFor("text:Merge worktree?");
  await app.press("Merge");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("Merged feature/x into main.")),
  );
  await app.waitUntil(() =>
    app.texts().some((text) =>
      text.includes("The worktree branch is already checked out in the main worktree."),
    ),
  );
});

test("creating a worktree runs its project setup scripts in that worktree", async () => {
  const app = await openHarness(
    activeFixture(
      {
        git: {
          ...EMPTY_SNAPSHOT.git,
          available: true,
          isRepo: true,
          root: "/work/dot-code",
          branch: "main",
        },
        worktrees: {
          available: true,
          reason: null,
          repositoryRoot: "/work/dot-code",
          mainPath: "/work/dot-code",
          currentPath: "/work/dot-code",
          worktrees: [],
        },
      },
      {
        projectScripts: {
          "/work/dot-code": [
            { name: "Setup", command: "echo setup-ready", setup: true },
            { name: "Manual", command: "echo manual-skip", setup: false },
          ],
        },
      },
    ),
  );
  await app.waitFor("label:Workspace menu");
  await app.press("label:Workspace menu");
  await app.press("Git actions…");
  await app.waitFor("id:git-panel");
  await app.press("label:Worktrees tab");
  await app.press("New isolated worktree…");
  await app.type("label:New isolated worktree", "feat/setup");
  await app.press("Create worktree");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("Created worktree at /tmp/dot-code-worktrees/feat/setup")),
  );
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("$ echo setup-ready")),
  );
  expect(app.texts().some((text) => text.includes("$ echo manual-skip"))).toBe(false);
});

test("opening a worktree project runs its setup scripts there", async () => {
  const main = {
    path: "/work/dot-code",
    shortPath: "dot-code",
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
  };
  const feature = {
    ...main,
    path: "/tmp/dot-code-worktrees/opened",
    shortPath: "opened",
    branch: "feature/opened",
    isMain: false,
    isCurrent: false,
    canMerge: true,
    mergeReason: null,
    canRemove: true,
    removeReason: null,
  };
  const app = await openHarness(
    activeFixture(
      {
        git: {
          ...EMPTY_SNAPSHOT.git,
          available: true,
          isRepo: true,
          root: "/work/dot-code",
          branch: "main",
        },
        worktrees: {
          available: true,
          reason: null,
          repositoryRoot: "/work/dot-code",
          mainPath: "/work/dot-code",
          currentPath: "/work/dot-code",
          worktrees: [main, feature],
        },
      },
      {
        projectScripts: {
          "/work/dot-code": [
            { name: "Setup", command: "echo setup-opened", setup: true },
          ],
        },
      },
    ),
  );
  await app.waitFor("label:Workspace menu");
  await app.press("label:Workspace menu");
  await app.press("Git actions…");
  await app.waitFor("id:git-panel");
  await app.press("label:Worktrees tab");
  await app.waitFor("text:feature/opened");
  await app.press("label:Open project >> nth=1");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("$ echo setup-opened")),
  );
});

test("project scripts run in their own project instead of the active session folder", async () => {
  const other = session("s2", "Other project", false, "gpt-test", "idle", {
    cwd: "/work/other",
    branch: "main",
  });
  const app = await openHarness(
    activeFixture(
      {
        sessions: [other],
        activeId: "s2",
        cwd: "/work/other",
        currentProject: {
          cwd: "/work/dot-code",
          name: "dot-code",
          root: "/work/dot-code",
          branch: "main",
          trusted: true,
          exists: true,
          sessions: [],
        },
      },
      {
        projectScripts: {
          "/work/dot-code": [{ name: "Run A", command: "echo project-a", setup: false }],
        },
      },
    ),
  );
  await app.waitFor("label:Workspace menu");
  await app.press("label:Workspace menu");
  await app.press("Project scripts…");
  await app.waitFor("text:Run A");
  await app.press("Run A");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("$ echo project-a")),
  );
  expect(app.texts()).toContain("/work/dot-code");
  expect(app.texts().some((text) => text.includes("/work/other"))).toBe(false);
});

test("project scripts reject names beyond 60 characters in the editor", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        projectScripts: {
          "/work/dot-code": [
            { name: "x".repeat(61), command: "echo ok", setup: false },
          ],
        },
      },
    ),
  );
  await app.waitFor("label:Workspace menu");
  await app.press("label:Workspace menu");
  await app.press("Project scripts…");
  await app.press("Edit scripts…");
  await app.waitFor("label:Name (Dev server)");
  await app.press("Save");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("script name is invalid")),
  );
  expect(app.shows("label:Name (Dev server)")).toBe(true);
});

test("history opens commit inspection with files, paged patch and back", async () => {
  const detailPatch = [
    "diff --git a/a.ts b/a.ts",
    "--- a/a.ts",
    "+++ b/a.ts",
    "@@ -1 +1,2 @@",
    "-old",
    "+new",
    "+END_MARKER",
  ].join("\n");
  const app = await openHarness(
    activeFixture(
      {
        git: {
          ...EMPTY_SNAPSHOT.git,
          available: true,
          isRepo: true,
          root: "/work/dot-code",
          branch: "main",
        },
      },
      {
        git: {
          log: [
            {
              hash: "abcdef123456",
              shortHash: "abcdef1",
              subject: "Initial commit",
              author: "Tester",
              date: "2026-12-20",
            },
          ],
          commit: {
            abcdef123456: {
              files: [{ path: "a.ts", added: 2, removed: 1, binary: false }],
              patch: detailPatch,
            },
          },
        },
        commitChunkSize: 45,
      },
    ),
  );
  await app.waitFor("label:Workspace menu");
  await app.press("label:Workspace menu");
  await app.press("Git actions…");
  await app.waitFor("id:git-panel");
  await app.press("label:History tab");
  await app.waitFor("text:Initial commit");
  await app.press("label:Commit abcdef1 Initial commit");
  await app.waitFor("id:commit-detail");
  await app.waitFor("text:a.ts");
  expect(app.texts().some((text) => text.includes("patch"))).toBe(true);
  for (let attempt = 0; attempt < 4; attempt += 1) {
    if (app.texts().some((text) => text.includes("END_MARKER"))) {
      break;
    }
    if (app.shows("label:Load more")) {
      await app.press("Load more");
    } else {
      await app.wait(50);
    }
  }
  await app.waitUntil(() => app.texts().some((text) => text.includes("END_MARKER")));
  await app.press("Back to history");
  await app.waitUntil(() => app.shows("id:commit-detail") === false);
  expect(app.texts()).toContain("Initial commit");
});

test("composer branch chip lists and switches branches", async () => {
  const app = await openHarness(
    activeFixture(
      {
        git: {
          ...EMPTY_SNAPSHOT.git,
          available: true,
          isRepo: true,
          root: "/work/dot-code",
          branch: "main",
        },
      },
      {
        git: {
          branches: [
            { name: "main", current: true, merged: true },
            { name: "feature/x", current: false, merged: false },
          ],
        },
      },
    ),
  );
  await app.waitFor("id:composer-dock");
  await app.press("label:On branch main. Open branch menu.");
  await app.waitFor("text:feature/x");
  await app.press("feature/x");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("Switched to feature/x")),
  );
  await app.waitUntil(() => app.shows("label:On branch feature/x. Open branch menu."));
});

test("git panel creates a pull request and falls back to the compare page", async () => {
  const app = await openHarness(
    activeFixture(
      {
        git: {
          ...EMPTY_SNAPSHOT.git,
          available: true,
          isRepo: true,
          root: "/work/dot-code",
          branch: "feature/x",
          hasRemote: true,
          remote: "origin",
        },
      },
      {
        createPr: {
          ok: true,
          url: "https://github.com/owner/repo/compare/main...feature%2Fx?expand=1",
          created: false,
        },
      },
    ),
  );
  await app.waitFor("label:Workspace menu");
  await app.press("label:Workspace menu");
  await app.press("Git actions…");
  await app.waitFor("id:git-panel");
  await app.press("Git actions");
  await app.waitFor("text:Create pull request…");
  await app.press("Create pull request…");
  await app.waitFor("text:Pull request title");
  await app.type("label:Pull request title", "Fix branch");
  await app.press("Continue");
  await app.waitFor("text:Open a pull request?");
  await app.press("Create pull request");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("Opened the pull request page")),
  );
});

test("remote add asks for confirmation before running", async () => {
  const app = await openHarness(
    activeFixture(
      {
        git: {
          ...EMPTY_SNAPSHOT.git,
          available: true,
          isRepo: true,
          root: "/work/dot-code",
          branch: "main",
        },
      },
      { git: { remotes: [] } },
    ),
  );
  await app.waitFor("label:Workspace menu");
  await app.press("label:Workspace menu");
  await app.press("Git actions…");
  await app.waitFor("id:git-panel");
  await app.press("label:Remotes tab");
  await app.press("Add remote…");
  await app.type("label:Remote name", "origin");
  await app.press("Next");
  await app.type("label:Remote URL", "https://example.com/org/repo.git");
  await app.press("Add remote");
  await app.waitFor("text:Add remote?");
  expect(app.texts().some((text) => text.includes("https://example.com/org/repo.git"))).toBe(true);
  await app.press("Add remote");
  await app.waitUntil(() => app.texts().some((text) => text.includes("add origin")));
});

test("git diffs quote lines into the draft", async () => {
  const app = await openHarness(
    activeFixture(
      {
        git: {
          ...EMPTY_SNAPSHOT.git,
          available: true,
          isRepo: true,
          root: "/work/dot-code",
          branch: "main",
          dirty: true,
          unstagedCount: 1,
        },
      },
      {
        git: {
          files: [
            {
              path: "src/app.ts",
              index: " ",
              worktree: "M",
              staged: false,
              unstaged: true,
              untracked: false,
              added: 2,
              removed: 1,
              binary: false,
            },
          ],
          diff: { "src/app.ts": patchText },
        },
      },
    ),
  );
  await app.waitFor("label:Workspace menu");
  await app.press("label:Workspace menu");
  await app.press("Git actions…");
  await app.waitFor("id:git-panel");
  await app.waitFor("id:diff-line:new:2");
  await app.press("id:diff-line:new:2");
  await app.waitFor("text:Comment on src/app.ts:2");
  await app.type("label:Comment on src/app.ts:2", "Quote this line");
  await app.press("Add to draft");
  await app.waitFor("id:composer-input");
  const draft = app.value("id:composer-input");
  expect(draft).toContain("Review: src/app.ts:2");
  expect(draft).toContain("export { next };");
});

test("changes editor passes the selected line to the editor action", async () => {
  const app = await openHarness(
    activeFixture(
      { events: toolEvents, checkpoints: [baseCheckpoint] },
      { patches: { "s1:1": patchText }, requireEditorLine: true },
    ),
  );
  await app.waitFor("id:main-header");
  await app.press("label:Workspace menu");
  await app.press("Changes");
  await app.waitFor("id:changes-panel");
  await app.waitFor("id:diff-line:new:2");
  await app.press("id:diff-line:new:2");
  await app.waitFor("text:Comment on src/app.ts:2");
  await app.press("Cancel");
  await app.press("label:Open src/app.ts in editor");
  await app.wait(100);
  expect(app.texts().some((text) => text.includes("editor line missing"))).toBe(false);
});

test("model picker and effort stay usable while running and apply to the next message", async () => {
  const catalog = [
    { id: "gpt-test", reasoning_efforts: ["low", "medium", "high"] },
    { id: "gpt-other", reasoning_efforts: ["low", "medium"] },
  ];
  const app = await openHarness(
    activeFixture(
      {
        busy: true,
        running: true,
        status: "running",
        reasoningEffort: "high",
        reasoningEfforts: ["low", "medium", "high"],
        models: { connection: "openai", loading: false, models: catalog, error: null },
      },
      { modelCatalog: { openai: catalog }, debugProbe: true },
    ),
  );
  await app.waitFor("id:composer-dock");
  expect(app.shows("label:Stop")).toBe(true);
  await app.press("label:Model gpt-test. Open model and reasoning effort picker.");
  await app.waitFor("id:model-picker-view-model");
  await app.press("label:Use model gpt-other");
  await app.waitFor("id:model-picker-view-reasoning");
  expect(app.shows("label:Model gpt-test. Open model and reasoning effort picker.")).toBe(true);
  await app.press("label:Reasoning effort LIGHT");
  await app.waitFor("id:model-picker-view-reasoning", { state: "gone" });
  await app.waitFor("label:Model gpt-other. Open model and reasoning effort picker.");
  expect(app.shows("label:Stop")).toBe(true);
  await app.waitUntil(() =>
    app.texts().some(
      (text) =>
        text.includes("gpt-other will be used for your next message") &&
        text.includes("Reasoning effort LIGHT will be used for your next message"),
    ),
  );

  await app.type("id:composer-input", "/effort");
  await app.keyboard.press("enter");
  await app.waitFor("id:model-picker-view-reasoning");
  expect(app.texts()).toContain("Select Reasoning Level for gpt-other");
  expect(app.texts()).toContain("(current)");
  await app.press("label:Reasoning effort MEDIUM");
  await app.waitFor("id:model-picker-view-reasoning", { state: "gone" });
  await app.waitFor("label:Model gpt-other. Open model and reasoning effort picker.");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("Reasoning effort MEDIUM will be used for your next message")),
  );
  expect(app.shows("label:Stop")).toBe(true);
  expect(app.texts()).toContain("next");

  await app.type("id:composer-input", "/model gpt-test");
  await app.keyboard.press("enter");
  await app.waitFor("label:Model gpt-test. Open model and reasoning effort picker.");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("gpt-test will be used for your next message")),
  );
  expect(app.shows("label:Stop")).toBe(true);

  await app.type("id:composer-input", "/effort");
  await app.keyboard.press("enter");
  await app.waitFor("id:model-picker-view-reasoning");
  await app.keyboard.press("escape");
  await app.waitFor("id:model-picker-view-model");
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.shows("id:model-picker-view-model") === false);
  expect(app.shows("label:Model gpt-test. Open model and reasoning effort picker.")).toBe(true);
});

test("model picker browses and searches other connections before a session", async () => {
  const fixture: Fixture = {
    snapshot: snapshot({
      sessions: [],
      conversations: [],
      activeId: null,
      connection: "openai",
      model: "gpt-test",
      reasoningEffort: null,
      reasoningEfforts: ["low", "medium", "high"],
      cwd: "/work/dot-code",
      projectRoot: "/work/dot-code",
      trusted: true,
      profiles: [
        readyProfile("openai", "OpenAI"),
        profile("anthropic", "Anthropic", {
          saved: true,
          credentialReady: true,
          credential: "saved ANTHROPIC_API_KEY",
          credentialKind: "saved",
          guidance: null,
          model: "claude-a",
          defaultModel: "claude-a",
        }),
      ],
      models: {
        connection: "openai",
        loading: false,
        models: [{ id: "gpt-test" }, { id: "gpt-pro" }],
        error: null,
      },
    }),
    debugProbe: true,
    modelCatalog: {
      openai: [{ id: "gpt-test" }, { id: "gpt-pro" }],
      anthropic: [{ id: "claude-a" }, { id: "claude-b" }],
    },
  };
  const app = await openHarness(fixture);
  await app.waitFor("id:composer-dock");
  await app.press("label:Model gpt-test. Open model and reasoning effort picker.");
  await app.waitFor("label:Use model gpt-pro");
  await app.keyboard.press("down");
  await app.keyboard.press("enter");
  await app.waitFor("label:Model gpt-pro. Open model and reasoning effort picker.");
  await app.waitUntil(() => app.texts().some((text) => text.includes("New conversations will use gpt-pro on OpenAI")));

  await app.press("label:Model gpt-pro. Open model and reasoning effort picker.");
  await app.waitFor("label:Use model gpt-pro");
  await app.keyboard.press("mod+d");
  await app.waitFor("label:Remove gpt-pro from favorites");
  expect(app.texts()).toContain("FAVORITES");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("prefs=") && text.includes("favorites")),
  );
  await app.keyboard.press("end");
  await app.keyboard.press("home");
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.shows("label:Use model gpt-pro") === false);

  await app.press("label:Model gpt-pro. Open model and reasoning effort picker.");
  await app.type("label:Search models", "claude");
  await app.waitFor("label:Use model claude-b");
  expect(app.texts().some((text) => text === "Anthropic")).toBe(true);
  await app.keyboard.press("enter");
  await app.waitFor("label:Model claude-a. Open model and reasoning effort picker.");
  await app.waitUntil(() => app.texts().some((text) => text.includes("New conversations will use claude-a on Anthropic")));

  await app.press("label:Model claude-a. Open model and reasoning effort picker.");
  await app.waitFor("label:Use model claude-b");
  expect(app.shows("label:Remove gpt-pro from favorites")).toBe(false);
  expect(app.texts()).not.toContain("FAVORITES");
  await app.type("label:Search models", "vendor/custom");
  await app.waitFor('label:Use "vendor/custom"');
  await app.keyboard.press("enter");
  await app.waitFor("label:Model vendor/custom. Open model and reasoning effort picker.");
  expect(app.texts()).toContain("vendor/custom");
});

test("next-question suggestion only requests when idle, restores after accept, and cancels on Escape or attachments", async () => {
  const fixture = activeFixture(
    {
      events: [
        event("user", { turn: 1, text: "First task" }),
        event("assistant", { text: "First answer" }),
      ],
    },
    {
      debugProbe: true,
      uiPreferences: { nextQuestion: "true" },
      suggestions: { "1": "Add a regression test" },
      attachments: {
        "/work/dot-code/notes.txt": {
          ok: true,
          attachment: {
            name: "notes.txt",
            path: "/work/dot-code/notes.txt",
            mime: "text/plain",
            kind: "text",
            size: 12,
            text: "hello notes",
            truncated: false,
          },
        },
      },
    },
  );
  const app = await openHarness(fixture);
  await app.waitFor("id:composer-dock");
  await app.press("Settings");
  await app.waitFor("id:settings-window");
  await app.press("label:Close settings");
  await app.waitUntil(() => app.shows("id:settings-window") === false);
  await app.waitUntil(() => app.texts().some((text) => text.includes("Add a regression test")));
  await app.waitUntil(() => app.texts().some((text) => text.includes('"turn":1')));
  await app.keyboard.press("tab");
  await app.waitUntil(() => app.value("id:composer-input") === "Add a regression test");
  await app.clear("id:composer-input");
  await app.waitUntil(() => app.texts().some((text) => text.includes("Add a regression test")));
  await app.keyboard.press("tab");
  await app.waitUntil(() => app.value("id:composer-input") === "Add a regression test");
  expect(app.texts().some((text) => text.includes('suggests=[{"sessionId":"s1","turn":1}]'))).toBe(true);
  await app.clear("id:composer-input");

  await app.waitUntil(() => app.texts().some((text) => text.includes("Add a regression test")));
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.texts().some((text) => text.includes("cancels=[[") || text.includes('cancels=[{"sessionId":"s1"')));
  await app.waitUntil(() => app.texts().some((text) => text.includes("Add a regression test")) === false);

  await attachFileViaPath(app, "/work/dot-code/notes.txt");
  await app.waitFor("label:Attached text notes.txt");
});

test("next-question suggestion skips non-empty drafts and attachments and cancels a pending request on session switch", async () => {
  const emptySuggestion = await openHarness(
    activeFixture(
      {
        events: [
          event("user", { turn: 1, text: "First task" }),
          event("assistant", { text: "First answer" }),
        ],
      },
      {
        debugProbe: true,
        uiPreferences: { nextQuestion: "true" },
        drafts: { s1: { seq: 1, text: "prefilled", attachments: [] } },
        suggestions: { "1": "Next step" },
        attachments: {
          "/work/dot-code/notes.txt": {
            ok: true,
            attachment: {
              name: "notes.txt",
              path: "/work/dot-code/notes.txt",
              mime: "text/plain",
              kind: "text",
              size: 12,
              text: "hello notes",
              truncated: false,
            },
          },
        },
      },
    ),
  );
  await emptySuggestion.waitFor("id:composer-dock");
  expect(emptySuggestion.value("id:composer-input")).toBe("prefilled");
  await emptySuggestion.wait(400);
  expect(emptySuggestion.texts().some((text) => text.includes("suggests=[]"))).toBe(true);
  await emptySuggestion.clear("id:composer-input");
  await emptySuggestion.waitUntil(() =>
    emptySuggestion.texts().some((text) => text.includes("Next step")),
  );
  await emptySuggestion.waitUntil(() =>
    emptySuggestion.texts().some((text) => text.includes("suggests=[{\"sessionId\":\"s1\",\"turn\":1}]")),
  );
  await attachFileViaPath(emptySuggestion, "/work/dot-code/notes.txt");
  await emptySuggestion.waitFor("label:Attached text notes.txt");
  await emptySuggestion.waitUntil(() =>
    emptySuggestion.texts().some((text) => text.includes('cancels=[{"sessionId":"s1","turn":1}]')),
  );
  await emptySuggestion.waitUntil(() =>
    emptySuggestion.texts().some((text) => text.includes("Next step")) === false,
  );

  const eventsBySession = {
    s1: [
      event("user", { turn: 1, text: "First task" }),
      event("assistant", { text: "First answer" }),
    ],
    s2: [event("assistant", { text: "Session B selected" })],
  };
  const switching = await openHarness(
    activeFixture(
      { events: eventsBySession.s1 },
      {
        eventsBySession,
        debugProbe: true,
        holdSuggestions: true,
        uiPreferences: { nextQuestion: "true" },
        suggestions: { "1": "Pending next step" },
      },
    ),
  );
  await switching.waitFor("id:composer-dock");
  await switching.waitUntil(() =>
    switching.texts().some((text) => text.includes('{"sessionId":"s1","turn":1}')),
  );
  await switching.press("label:Session B");
  await switching.waitFor("text:Session B selected");
  await switching.waitUntil(() =>
    switching.texts().some((text) => text.includes('cancels=[{"sessionId":"s1","turn":1}]')),
  );
  await switching.press("label:Fix login");
  await switching.waitUntil(() =>
    switching.texts().some((text) => text.includes('suggests=[{"sessionId":"s1","turn":1}]')),
  );
  expect(
    switching.texts().filter((text) => text.includes('"sessionId":"s1"') && text.includes('"turn":1')).length,
  ).toBe(1);
});

test("cached next-question suggestions return on session switch without another request", async () => {
  const eventsBySession = {
    s1: [
      event("user", { turn: 1, text: "First task" }),
      event("assistant", { text: "First answer" }),
    ],
    s2: [event("assistant", { text: "Session B selected" })],
  };
  const app = await openHarness(
    activeFixture(
      { events: eventsBySession.s1 },
      {
        eventsBySession,
        debugProbe: true,
        uiPreferences: { nextQuestion: "true" },
        suggestions: { "1": "Cached next step" },
      },
    ),
  );
  await app.waitFor("id:composer-dock");
  await app.waitUntil(() => app.texts().some((text) => text.includes("Cached next step")));
  await app.press("label:Session B");
  await app.waitFor("text:Session B selected");
  expect(app.texts().some((text) => text.includes("Cached next step"))).toBe(false);
  await app.press("label:Fix login");
  await app.waitUntil(() => app.texts().some((text) => text.includes("Cached next step")));
  expect(app.texts().some((text) => text.includes('suggests=[{"sessionId":"s1","turn":1}]'))).toBe(true);
  expect(app.texts().some((text) => text.includes('"suggests":[{"sessionId":"s1","turn":1},{"sessionId":"s1"'))).toBe(false);
});

test("draft and preference persistence restores after reload and applies remote pushes", async () => {
  const live = await openHarness(activeFixture({}, { debugProbe: true }));
  await live.waitFor("id:composer-dock");
  await live.type("id:composer-input", "saved draft");
  await live.waitUntil(() =>
    live.texts().some((text) => text.includes("draft_s1=saved draft")),
  );
  await attachFileViaPath(live, "/work/dot-code/notes.txt");
  await live.waitUntil(() => live.texts().some((text) => text.includes("attach_s1=1")));

  const restored = await openHarness(
    activeFixture(
      {},
      {
        debugProbe: true,
        images: {
          "/tmp/shot.png": {
            name: "shot.png",
            mime: "image/png",
            path: "/tmp/shot.png",
            bytes: 256,
            originalBytes: 256,
            resized: false,
            width: 32,
            height: 32,
            dataUrl:
              "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAusB9Y9Zl1sAAAAASUVORK5CYII=",
          },
        },
        drafts: {
          s1: {
            seq: 4,
            text: "restored draft",
            attachments: [
              {
                kind: "text",
                name: "notes.txt",
                path: "/work/dot-code/notes.txt",
                mime: "text/plain",
                size: 12,
                text: "hello notes",
                truncated: false,
              },
              {
                kind: "image",
                name: "shot.png",
                path: "/tmp/shot.png",
                mime: "image/png",
                size: 256,
              },
            ],
          },
        },
      },
    ),
  );
  await restored.waitFor("id:composer-dock");
  expect(restored.value("id:composer-input")).toBe("restored draft");
  expect(restored.shows("label:Attached text notes.txt")).toBe(true);
  if (restored.shows("id:terminal-shell")) {
    expect(restored.texts().some((text) => text.includes("shot.png"))).toBe(true);
  } else {
    await restored.waitFor("id:composer-attachment-image-1");
  }

  const pushed = await openHarness(
    activeFixture(
      {},
      {
        debugProbe: true,
        externalPush: {
          delayMs: 80,
          drafts: { s1: { seq: 3, text: "remote draft", attachments: [] } },
          preferences: {
            notify: "true",
            editor: "vim",
            sidebarWidth: "300",
            favorites: JSON.stringify({ openai: ["gpt-test"] }),
          },
        },
      },
    ),
  );
  await pushed.waitFor("id:composer-dock");
  await pushed.waitUntil(() => pushed.value("id:composer-input") === "remote draft");
  await pushed.waitUntil(() => pushed.storage()["dotcode.editor"] === "vim");
  expect(pushed.storage()["dotcode.notify"]).toBe("true");
  await pushed.waitUntil(() => pushed.storage()["dotcode.sidebar.width"] === "300");
  await pushed.press("label:Model gpt-test. Open model and reasoning effort picker.");
  await pushed.waitFor("label:Remove gpt-test from favorites");
  await pushed.keyboard.press("escape");

  const older = await openHarness(
    activeFixture(
      {},
      {
        debugProbe: true,
        drafts: { s1: { seq: 5, text: "newer draft", attachments: [] } },
        externalPush: {
          delayMs: 50,
          drafts: { s1: { seq: 4, text: "older draft", attachments: [] } },
        },
      },
    ),
  );
  await older.waitFor("id:composer-dock");
  await older.wait(250);
  expect(older.value("id:composer-input")).toBe("newer draft");

  const failing = await openHarness(
    activeFixture({}, { debugProbe: true, draftSaveError: "disk full" }),
  );
  await failing.waitFor("id:composer-dock");
  await failing.type("id:composer-input", "cannot save");
  await failing.waitUntil(() =>
    failing.texts().some((text) => text.includes("disk full")),
  );
});

test("composer enforces literal leading space, unknown slashes, paths and slash arguments", async () => {
  const app = await openHarness(
    activeFixture(
      {
        events: [
          event("user", { turn: 1, text: "First task" }),
          event("assistant", {
            text: "First reply\n```ts\nconst answer = 42;\n```\nSecond line",
          }),
        ],
      },
      {
        debugProbe: true,
        commands: [
          {
            name: "deploy",
            description: "Deploy app",
            body: "Deploy body",
            kind: "command",
          },
        ],
        modelCatalog: {
          openai: [{ id: "gpt-test" }, { id: "gpt-pro" }],
        },
      },
    ),
  );
  await app.waitFor("id:composer-dock");

  await app.type("id:composer-input", " !printf local");
  await app.keyboard.press("enter");
  await app.waitUntil(() => app.texts().some((text) => text.includes("ECHO !printf local")));
  expect(app.texts().some((text) => text.includes("$ printf local"))).toBe(false);

  await app.type("id:composer-input", "/zzz");
  await app.keyboard.press("enter");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("/zzz is not a command here")),
  );
  expect(app.value("id:composer-input")).toBe("/zzz");
  expect(app.texts().some((text) => text.includes("ECHO /zzz"))).toBe(false);

  await app.clear("id:composer-input");
  await app.type("id:composer-input", "/usr/local/bin");
  await app.keyboard.press("enter");
  await app.waitUntil(() => app.texts().some((text) => text.includes("ECHO /usr/local/bin")));

  await app.type("id:composer-input", "please /dep");
  await app.waitFor("label:/deploy command");
  await app.keyboard.press("enter");
  await app.waitUntil(() => app.value("id:composer-input") === "please /deploy ");
  expect(app.texts().some((text) => text.includes("ECHO please /deploy"))).toBe(false);

  await app.clear("id:composer-input");
  await app.type("id:composer-input", "ask /hel");
  await app.waitFor("label:/help command");
  await app.keyboard.press("tab");
  await app.waitUntil(() => app.value("id:composer-input") === "ask /help ");
  expect(app.shows("id:help-dialog")).toBe(false);

  await app.clear("id:composer-input");
  await app.type("id:composer-input", "/model gpt-pro");
  await app.keyboard.press("enter");
  await app.waitFor("label:Model gpt-pro. Open model and reasoning effort picker.");

  await app.type("id:composer-input", "/theme dark");
  await app.keyboard.press("enter");
  await app.waitUntil(() =>
    (app.storage()["dotcode.appearance"] ?? "").includes('"scheme":"dark"'),
  );

  await app.type("id:composer-input", "/vim");
  await app.keyboard.press("enter");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("/vim is not available in this interface")),
  );

  await app.type("id:composer-input", "/copy code 3");
  await app.keyboard.press("enter");
  await app.waitUntil(() => app.texts().some((text) => text.includes("code block copied")));

  await app.type("id:composer-input", "/export notes.md");
  await app.keyboard.press("enter");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("/work/dot-code/notes.md")),
  );

  await app.type("id:composer-input", "/fork");
  await app.keyboard.press("enter");
  await app.waitUntil(() => app.texts().some((text) => text.includes("Fix login (branch)")));

  await app.type("id:composer-input", "/resume");
  await app.keyboard.press("enter");
  await app.waitFor("text:Go anywhere");
  await app.keyboard.press("escape");
});

test("question mark opens help and double Escape clears the composer", async () => {
  const app = await openHarness(
    activeFixture(
      {
        events: [event("user", { turn: 1, text: "First task" })],
      },
      { debugProbe: true },
    ),
  );
  await app.waitFor("id:composer-input");
  await app.type("id:composer-input", "?");
  await app.waitFor("id:help-dialog");
  await app.waitUntil(() => app.value("id:composer-input") === "");
  await app.press("Close");
  await app.waitUntil(() => app.shows("id:help-dialog") === false);
  await app.type("id:composer-input", "temporary draft");
  await app.keyboard.press("escape");
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.value("id:composer-input") === "");
});

test("taking back a queued message with Up while working returns it to the composer", async () => {
  const app = await openHarness(
    activeFixture(
      { busy: true, running: true, status: "running" },
      { debugProbe: true },
    ),
  );
  await app.waitFor("id:composer-input");
  await app.type("id:composer-input", "queued follow-up");
  await app.keyboard.press("mod+enter");
  await app.waitFor("text:Waiting to be sent");
  await app.keyboard.press("up");
  await app.waitUntil(() => app.value("id:composer-input") === "queued follow-up");
  expect(app.shows("text:Waiting to be sent")).toBe(false);
});


test("switching sessions flushes and restores persisted drafts", async () => {
  const eventsBySession = {
    s1: [event("assistant", { text: "Session one" })],
    s2: [event("assistant", { text: "Session B selected" })],
  };
  const app = await openHarness(
    activeFixture(
      { events: eventsBySession.s1 },
      {
        eventsBySession,
        debugProbe: true,
        drafts: { s2: { seq: 1, text: "draft from s2", attachments: [] } },
      },
    ),
  );
  await app.waitFor("id:composer-dock");
  await app.type("id:composer-input", "draft from s1");
  await app.press("label:Session B");
  await app.waitFor("text:Session B selected");
  await app.waitUntil(() => app.value("id:composer-input") === "draft from s2");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("draft_s1=draft from s1")),
  );
  await app.press("label:Fix login");
  await app.waitUntil(() => app.value("id:composer-input") === "draft from s1");
});

test("changes drawer short diff fills the side drawer to its bottom", async () => {
  const app = await openHarness(
    activeFixture(
      { events: toolEvents, checkpoints: [baseCheckpoint] },
      { patches: { "s1:1": patchText } },
    ),
  );
  await app.waitFor("id:main-header");
  await app.press("label:Workspace menu");
  await app.press("Changes");
  await app.waitFor("id:changes-panel");
  await app.waitFor("id:changes-diff-view");
  const drawer = app.layout("id:side-drawer")!;
  const panel = app.layout("id:changes-panel")!;
  const diff = app.layout("id:changes-diff-view")!;
  const drawerBottom = drawer.y + drawer.height;
  const panelBottom = panel.y + panel.height;
  const diffBottom = diff.y + diff.height;
  expect(drawerBottom - panelBottom).toBeGreaterThanOrEqual(0);
  expect(drawerBottom - panelBottom).toBeLessThanOrEqual(24);
  expect(drawerBottom - diffBottom).toBeGreaterThanOrEqual(0);
  expect(drawerBottom - diffBottom).toBeLessThanOrEqual(64);
  expect(diff.height).toBeGreaterThanOrEqual(drawer.height * 0.25);
  expect(drawer.width - panel.width).toBeLessThanOrEqual(32);
});

test("changes drawer long diff scrolls inside the drawer without overflowing", async () => {
  const longLines = [
    "diff --git a/src/long.ts b/src/long.ts",
    "--- a/src/long.ts",
    "+++ b/src/long.ts",
    "@@ -0,0 +1,160 @@",
  ];
  for (let index = 1; index <= 160; index += 1) {
    longLines.push(`+line ${index}${index === 160 ? " LONG_DIFF_TAIL" : ""}`);
  }
  const longCheckpoint = {
    ...baseCheckpoint,
    fileCount: 1,
    files: [
      {
        step: 1,
        path: "src/long.ts",
        status: "modified" as const,
        added: 160,
        removed: 0,
        binary: false,
      },
    ],
  };
  const app = await openHarness(
    activeFixture(
      { events: toolEvents, checkpoints: [longCheckpoint] },
      { patches: { "s1:1": longLines.join("\n") } },
    ),
  );
  await app.waitFor("id:main-header");
  await app.press("label:Workspace menu");
  await app.press("Changes");
  await app.waitFor("id:changes-panel");
  await app.waitFor("id:changes-diff-view");
  const drawer = app.layout("id:side-drawer")!;
  const before = app.layout("id:changes-diff-view")!;
  expect(before.y + before.height).toBeLessThanOrEqual(drawer.y + drawer.height);
  expect(app.shows("id:diff-line:new:160")).toBe(false);
  await app.scroll("id:changes-diff-view", 5000);
  await app.waitFor("id:diff-line:new:160");
  expect(app.shows("id:diff-line:new:160")).toBe(true);
  expect(app.shows("id:diff-line:new:1")).toBe(false);
  const after = app.layout("id:changes-diff-view")!;
  expect(after.y).toBe(before.y);
  expect(after.height).toBe(before.height);
  const drawerAfter = app.layout("id:side-drawer")!;
  expect(after.y + after.height).toBeLessThanOrEqual(drawerAfter.y + drawerAfter.height);
  const panelAfter = app.layout("id:changes-panel")!;
  expect(panelAfter.y + panelAfter.height).toBeLessThanOrEqual(
    drawerAfter.y + drawerAfter.height,
  );
  const tail = app.layout("id:diff-line:new:160")!;
  expect(tail.y).toBeGreaterThanOrEqual(after.y);
  expect(tail.y + tail.height).toBeLessThanOrEqual(after.y + after.height + 1);
});

test("changes drawer keeps a long file list bounded and scrollable", async () => {
  const longFiles = Array.from({ length: 40 }, (_, index) => ({
    step: 1,
    path: `src/file-${String(index).padStart(2, "0")}.ts`,
    status: "modified" as const,
    added: 1,
    removed: 0,
    binary: false,
  }));
  const longCheckpoint = {
    ...baseCheckpoint,
    fileCount: longFiles.length,
    files: longFiles,
  };
  const app = await openHarness(
    activeFixture(
      { events: toolEvents, checkpoints: [longCheckpoint] },
      { patches: { "s1:1": patchText } },
    ),
  );
  await app.waitFor("id:main-header");
  await app.press("label:Workspace menu");
  await app.press("Changes");
  await app.waitFor("id:changes-panel");
  await app.waitFor("id:changes-file-list");
  await app.waitFor("id:changes-diff-view");
  const drawer = app.layout("id:side-drawer")!;
  const panel = app.layout("id:changes-panel")!;
  const files = app.layout("id:changes-file-list")!;
  const diff = app.layout("id:changes-diff-view")!;
  expect(files.height).toBeLessThanOrEqual(panel.height * 0.45);
  expect(drawer.y + drawer.height - (diff.y + diff.height)).toBeLessThanOrEqual(64);
  const tailBefore = app.layout("label:Open src/file-39.ts")!;
  expect(tailBefore.y).toBeGreaterThanOrEqual(files.y + files.height);
  await app.scroll("id:changes-file-list", 5000);
  await app.waitUntil(() => {
    const tail = app.layout("label:Open src/file-39.ts");
    return (
      tail !== null &&
      tail.y >= files.y &&
      tail.y + tail.height <= files.y + files.height
    );
  });
  const tailAfter = app.layout("label:Open src/file-39.ts")!;
  expect(tailAfter.y).toBeLessThan(tailBefore.y);
  expect(app.layout("id:changes-file-list")!.height).toBe(files.height);
  expect(app.layout("id:changes-diff-view")!.height).toBe(diff.height);
});

test("changes drawer empty states fill the side drawer", async () => {
  const app = await openHarness(activeFixture({ events: toolEvents }));
  await app.waitFor("id:main-header");
  await app.press("label:Workspace menu");
  await app.press("Changes");
  await app.waitFor("id:changes-panel");
  await app.waitFor("text:No changes yet");
  const drawer = app.layout("id:side-drawer")!;
  const panel = app.layout("id:changes-panel")!;
  const title = app.layout("text:No changes yet")!;
  expect(drawer.y + drawer.height - (panel.y + panel.height)).toBeGreaterThanOrEqual(0);
  expect(drawer.y + drawer.height - (panel.y + panel.height)).toBeLessThanOrEqual(24);
  expect(panel.height).toBeGreaterThanOrEqual(drawer.height * 0.5);
  expect(title.y).toBeGreaterThan(panel.y);
  expect(title.y + title.height).toBeLessThanOrEqual(panel.y + panel.height);
});
function showsShortcut(app: App, mac: string, terminal: string) {
  return app
    .texts()
    .some((text) => text.includes(mac) || text.includes(terminal));
}

async function openModelsSettings(app: App) {
  await app.waitFor("id:composer-dock");
  await app.press("Settings");
  await app.waitFor("id:settings-window");
  await app.press("label:Models settings");
  await app.waitFor("text:YOUR CONNECTIONS");
}

test("running turns allow new chats and project switches and stop from activity", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        holdRun: true,
        directories: {
          "/work/other": {
            exists: true,
            trusted: true,
            root: "/work/other",
            branch: "main",
          },
        },
      },
    ),
  );
  await app.waitFor("id:composer-input");
  await app.type("id:composer-input", "background work");
  await app.press("Send");
  await app.waitFor("text:Stop");

  await app.press("New conversation");
  await app.waitUntil(() => app.texts().includes("No project"));
  expect(app.texts()).not.toContain("background work");

  await app.press("label:Activity: running and unread conversations");
  await app.waitFor("id:activity-card-s1");
  expect(app.shows("id:activity-stop-s1")).toBe(true);

  await app.press("label:Fix login");
  await app.waitFor("text:background work");
  await app.waitFor("text:Stop");

  await app.keyboard.press("mod+k");
  await app.waitFor("text:Go anywhere");
  await app.type("label:Go anywhere", "Add project by path");
  await app.waitFor("label:Add project by path…");
  await app.press("label:Add project by path…");
  await app.waitFor("text:Absolute path to the project folder.");
  await app.type("label:Add project", "/work/other");
  await app.press("id:prompt-confirm");
  await app.waitFor("id:project-row-/work/other");
  expect(app.texts()).not.toContain("background work");

  await app.press("label:Activity: running and unread conversations");
  await app.waitFor("id:activity-card-s1");
  await app.press("id:activity-stop-s1");
  await app.waitUntil(() => app.shows("id:activity-card-s1") === false);
  await app.waitFor("text:Nothing running");
  expect(app.texts()).not.toContain("Running elsewhere");
}, 90000);

test("activity stops whichever conversation is running", async () => {
  const app = await openHarness(
    activeFixture(
      {
        busy: true,
        running: false,
        sessions: [
          session("s1", "Fix login"),
          session("s2", "Session B", true, "gpt-test", "running"),
        ],
        events: [event("assistant", { text: "First session idle" })],
      },
      {
        eventsBySession: {
          s1: [event("assistant", { text: "First session idle" })],
          s2: [event("assistant", { text: "Session B running" })],
        },
      },
    ),
  );
  await app.waitFor("id:sidebar");
  await app.press("label:Activity: running and unread conversations");
  await app.waitFor("id:activity-card-s2");
  expect(app.shows("id:activity-stop-s2")).toBe(true);
  await app.press("id:activity-stop-s2");
  await app.waitUntil(() => app.shows("id:activity-card-s2") === false);
  await app.waitFor("text:Nothing running");
  expect(app.texts()).toContain("First session idle");
  expect(app.texts()).not.toContain("Session B running");
});

test("attention sessions stay visible in activity outside the current scope", async () => {
  const hidden = session(
    "s-hidden",
    "Background elsewhere",
    true,
    "gpt-test",
    "running",
    { cwd: "/work/other", branch: "main" },
  );
  const app = await openHarness(activeFixture({ attentionSessions: [hidden] }));
  await app.waitFor("id:sidebar");
  await app.press("label:Activity: running and unread conversations");
  await app.waitFor("id:activity-card-s-hidden");
  expect(app.texts()).toContain("Background elsewhere");
  expect(app.texts()).toContain("other · main · gpt-test");
  expect(app.shows("id:activity-stop-s-hidden")).toBe(true);
});

test("archived conversations are reachable from the palette and search hits", async () => {
  const archived = session(
    "c-arch",
    "Old archived",
    false,
    "gpt-test",
    "completed",
    {
      cwd: "/tmp/dot-code/workspaces/c-arch",
      noProject: true,
      archived: true,
    },
  );
  const app = await openHarness({
    snapshot: snapshot({
      sessions: [archived],
      conversations: [],
      activeId: null,
      cwd: "",
      profiles: [readyProfile()],
      models: {
        connection: "openai",
        loading: false,
        models: [{ id: "gpt-test" }],
        error: null,
      },
    }),
    eventsBySession: { "c-arch": [event("assistant", { text: "Archived reply" })] },
  });
  await app.waitFor("id:sidebar");
  expect(app.shows("id:session-row-c-arch")).toBe(false);

  await app.keyboard.press("mod+k");
  await app.waitFor("text:Go anywhere");
  await app.type("label:Go anywhere", "Old archived");
  await app.waitFor("label:Old archived");
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.shows("label:Old archived") === false);

  await app.keyboard.press("mod+k");
  await app.waitFor("text:Go anywhere");
  await app.type("label:Go anywhere", "Archived conversations");
  await app.waitFor("label:Archived conversations");
  await app.press("label:Archived conversations");
  await app.waitFor("id:session-row-c-arch");
  expect(app.texts()).toContain("Old archived");

  await app.keyboard.press("mod+k");
  await app.waitFor("text:Go anywhere");
  await app.type("label:Go anywhere", "Active conversations");
  await app.waitFor("label:Active conversations");
  await app.press("label:Active conversations");
  await app.waitUntil(() => app.shows("id:session-row-c-arch") === false);

  await app.keyboard.press("mod+k");
  await app.waitFor("text:Go anywhere");
  await app.type("label:Go anywhere", "Filter sessions");
  await app.waitFor("label:Filter sessions");
  await app.press("label:Filter sessions");
  await app.waitFor("label:Search sessions");
  await app.type("label:Search sessions", "Old archived");
  await app.waitFor("text:matched Old archived");
  await app.keyboard.press("enter");
  await app.waitFor("id:session-row-c-arch");
  await app.waitFor("text:Archived reply");
  expect(app.shows("label:Search sessions")).toBe(false);
});

test("sidebar filter Enter picks the first visible match and clears the filter", async () => {
  const eventsBySession = {
    s1: [event("assistant", { text: "Unique content word" })],
    s2: [event("assistant", { text: "Session B selected" })],
  };
  const app = await openHarness(
    activeFixture({ activeId: "s2", events: eventsBySession.s2 }, { eventsBySession }),
  );
  await app.waitFor("id:sidebar");
  const openFilter = async () => {
    await app.keyboard.press("mod+k");
    await app.waitFor("text:Go anywhere");
    await app.type("label:Go anywhere", "Filter sessions");
    await app.waitFor("label:Filter sessions");
    await app.press("label:Filter sessions");
    await app.waitFor("label:Search sessions");
  };
  const expectFilterClosed = () => app.waitUntil(() => app.shows("label:Search sessions") === false);

  await openFilter();
  await app.type("label:Search sessions", "Session B selected");
  await app.waitFor("text:assistant: Session B selected");
  await app.keyboard.press("enter");
  await app.waitFor("text:Session B selected");
  await expectFilterClosed();
  expect(app.value("id:composer-input")).toBe("");

  await openFilter();
  await app.type("label:Search sessions", "Unique content word");
  await app.waitFor("text:assistant: Unique content word");
  await app.keyboard.press("enter");
  await app.waitFor("text:Unique content word");
  await expectFilterClosed();
  expect(app.texts()).not.toContain("Session B selected");

  await openFilter();
  await app.type("label:Search sessions", "dot-code");
  await app.waitFor("label:Open dot-code");
  await app.keyboard.press("enter");
  await expectFilterClosed();
  await app.waitUntil(() => app.texts().includes("Unique content word") === false);
});

test("rewind prepends the message and restores its images without replacing the draft", async () => {
  const ask = event("user", {
    turn: 1,
    text: "Ask with image",
    images: [
      {
        name: "ask.png",
        mime: "image/png",
        bytes: 8,
        originalBytes: 8,
        resized: false,
        dataUrl: "data:image/png;base64,iVBORw0KGgo=",
      },
    ],
  });
  const app = await openHarness(
    activeFixture(
      {
        events: [ask, event("assistant", { text: "Answer" })],
        checkpoints: [checkpoint("cp-1", 1, { current: true })],
      },
      {
        rewinds: {
          "s1:cp-1": {
            preview: {
              files: [],
              overwriteCount: 0,
              canRewind: true,
            },
          },
        },
      },
    ),
  );
  await app.waitFor("id:composer-input");
  await app.type("id:composer-input", "keep draft");
  await app.press("label:Go back to before this message");
  await app.waitFor("text:Go back to before this message?");
  await app.press("Confirm");
  await app.waitFor("text:Rewound. The message is back in the composer.");
  expect(app.value("id:composer-input")).toBe("Ask with image\n\nkeep draft");
  await app.waitFor("label:Attached image ask.png");
  expect(app.shows("id:composer-attachments")).toBe(true);
});

test("failed turns offer retry that rewinds and resends once", async () => {
  const app = await openHarness(
    activeFixture({
      status: "failed",
      sessions: [session("s1", "Fix login", false, "gpt-test", "failed")],
      events: [
        event("user", { turn: 1, text: "failing task" }),
        event("note", { text: "boom", error: true }),
      ],
    }),
  );
  await app.waitFor("text:The turn did not finish");
  await app.press("Retry");
  await app.waitFor("text:ECHO failing task");
  await app.waitUntil(() => app.texts().includes("boom") === false);
  expect(app.count("id:user-message")).toBe(1);
  expect(app.texts()).not.toContain("The turn did not finish");
});

test("cancelling a run returns queued messages to the input", async () => {
  const app = await openHarness(activeFixture({}, { holdRun: true }));
  await app.waitFor("id:composer-input");
  await app.type("id:composer-input", "first task");
  await app.press("Send");
  await app.waitFor("text:Stop");
  await app.type("id:composer-input", "queued second");
  await app.keyboard.press("mod+enter");
  await app.waitFor("text:Waiting to be sent");
  await app.wait(750);
  await app.press("Stop");
  await app.waitFor("text:STOPPED");
  await app.waitFor("text:Returned 1 queued message(s) to the input.");
  await app.waitUntil(() => (app.value("id:composer-input") ?? "").includes("queued second"));
  expect(app.value("id:composer-input")).toContain("queued second");
  expect(app.texts()).not.toContain("Waiting to be sent");
  expect(app.texts()).not.toContain("ECHO queued second");
});

test("failed runs return queued messages to the input", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        holdRun: true,
        autoFinish: { delayMs: 20000, status: "failed" },
      },
    ),
  );
  await app.waitFor("id:composer-input");
  await app.type("id:composer-input", "first task");
  await app.press("Send");
  await app.waitFor("text:Stop");
  await app.type("id:composer-input", "queued after failure");
  await app.keyboard.press("mod+enter");
  await app.waitFor("text:Waiting to be sent");
  await app.waitFor("text:Returned 1 queued message(s) to the input.", {
    timeout: 26000,
  });
  await app.waitUntil(
    () => (app.value("id:composer-input") ?? "").includes("queued after failure"),
    { timeout: 26000 },
  );
  expect(app.texts()).not.toContain("Waiting to be sent");
  expect(app.texts()).not.toContain("ECHO queued after failure");
  await app.waitFor("text:Retry");
}, 60000);

test("completed runs flush queued messages automatically", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        holdRun: true,
        autoFinish: { delayMs: 20000, status: "completed" },
      },
    ),
  );
  await app.waitFor("id:composer-input");
  await app.type("id:composer-input", "first task");
  await app.press("Send");
  await app.waitFor("text:Stop");
  await app.type("id:composer-input", "queued follow up");
  await app.keyboard.press("mod+enter");
  await app.waitFor("text:Waiting to be sent");
  await app.waitUntil(() => app.count("id:user-message") === 2, {
    timeout: 26000,
  });
  await app.waitUntil(() => app.texts().includes("Waiting to be sent") === false, {
    timeout: 26000,
  });
  expect(app.value("id:composer-input")).toBe("");
}, 60000);

test("steering accepts images instead of queueing them", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        holdRun: true,
        pickedImages: ["/tmp/shot.png"],
        images: {
          "/tmp/shot.png": {
            name: "shot.png",
            mime: "image/png",
            path: "/tmp/shot.png",
            bytes: 512,
            originalBytes: 512,
            resized: false,
            width: 64,
            height: 64,
          },
        },
      },
    ),
  );
  await app.waitFor("id:composer-input");
  await app.type("id:composer-input", "first task");
  await app.press("Send");
  await app.waitFor("text:Stop");
  await attachImageViaMenu(app, "/tmp/shot.png");
  await app.waitFor("label:Attached image shot.png");
  await app.type("id:composer-input", "steer with image");
  await app.press("Steer");
  await app.waitFor("text:steer with image");
  await app.waitUntil(() => app.shows("id:composer-attachments") === false);
  expect(app.texts()).not.toContain("Waiting to be sent");
  expect(app.count("label:Attached image shot.png")).toBeGreaterThan(0);
}, 60000);

test("file attachments split from sent messages and open in the files panel", async () => {
  const files = splitMessageFiles("/work/dot-code/src/main.ts");
  expect(files.files.length).toBe(1);
  expect(files.files[0].name).toBe("main.ts");
  expect(files.text).toBe("");
  expect(splitMessageFiles("please read /work/dot-code/src/main.ts").files.length).toBe(0);
  expect(splitMessageFiles("```\n/work/dot-code/src/main.ts\n```").files.length).toBe(0);
  expect(classifyLink("https://example.com")).toEqual({
    kind: "external",
    url: "https://example.com",
  });
  for (const url of [
    "mailto:dev@example.com",
    "javascript:alert(1)",
    "data:text/plain,hi",
    "blob:https://example.com/id",
    "file:///etc/passwd",
    "asset:/logo.png",
    "about:blank",
    "//example.com/file.ts",
    "/work/dot-code/src/main.ts",
    "../escape.ts",
    "src/../../escape.ts",
  ]) {
    expect(classifyLink(url)).toEqual({ kind: "unsupported" });
  }
  expect(classifyLink("#heading")).toEqual({ kind: "anchor" });
  expect(classifyLink("./src/main.ts")).toEqual({
    kind: "local",
    path: "src/main.ts",
  });

  const app = await openHarness(
    activeFixture(
      {
        events: [
          event("user", { turn: 1, text: "/work/dot-code/src/main.ts" }),
          event("assistant", { text: "Read it." }),
        ],
      },
      {
        fileContents: {
          "work:src/main.ts": {
            ok: true,
            root: "work",
            path: "src/main.ts",
            absPath: "/work/dot-code/src/main.ts",
            name: "main.ts",
            kind: "text",
            size: 14,
            mime: "text/plain",
            content: "const value = 1;",
            truncated: false,
          },
        },
      },
    ),
  );
  await app.waitFor("id:user-message-files");
  expect(app.texts()).toContain("main.ts");
  expect(app.texts()).not.toContain("/work/dot-code/src/main.ts");
  await app.press("label:Open main.ts");
  await app.waitFor("text:const value = 1;");
}, 90000);

test("find searches loaded tool output, expands folded work and steps with mod+g", async () => {
  const events = [
    event("user", { turn: 1, text: "Check output" }),
    event("tool", {
      callId: "call-1",
      command: "cargo test",
      description: "Run tests",
      status: "ok",
      exitCode: 0,
      durationMs: 1240,
      outputPath,
      outputPreview: "compiling dot-code",
    }),
    event("assistant", { text: "FULL OUTPUT LINE 3 reviewed" }),
  ];
  const app = await openHarness(
    activeFixture(
      { events, checkpoints: [checkpoint("cp-1", 1, { current: true })] },
      { outputs: { [outputPath]: fullOutput } },
    ),
  );
  await app.waitFor("id:work-fold");
  await app.press("id:work-fold-toggle");
  await app.waitFor("text:Run tests");
  await app.press("Run tests");
  await app.waitFor("text:Show full output");
  await app.press("Show full output");
  await app.waitFor("text:Hide output");
  await app.press("id:work-fold-toggle");
  await app.waitUntil(() => app.texts().includes("Run tests") === false);

  await app.keyboard.press("mod+f");
  await app.waitFor("id:find-bar");
  await app.type("label:Find in this conversation", "FULL OUTPUT LINE 3");
  await app.waitFor("text:1 of 2");
  await app.waitFor("text:$ cargo test");
  await app.waitFor("text:Hide output");
  expect(app.texts().some((text) => text.includes("FULL OUTPUT LINE 1"))).toBe(true);
  await app.keyboard.press("mod+g");
  await app.waitFor("text:2 of 2");
  await app.keyboard.press("mod+shift+g");
  await app.waitFor("text:1 of 2");
  await app.press("Close find");
  await app.waitUntil(() => app.shows("id:find-bar") === false);
}, 90000);

test("background turns notify only when away and pressing opens the session", async () => {
  const shown: { id: string; title: string; body?: string | null }[] = [];
  const modules = {
    nsh: {
      "Notifications.permission": () => "granted",
      "Notifications.requestPermission": () => "granted",
      "Notifications.show": (options: { id: string; title: string; body?: string | null }) => {
        shown.push(options);
        return true;
      },
      "Notifications.on": () => () => {},
    },
  };
  const eventsBySession = {
    s1: [event("assistant", { text: "First session content" })],
    s2: [event("assistant", { text: "Session B content" })],
  };
  let app: App;
  try {
    app = await openHarness(
      activeFixture(
        { events: eventsBySession.s1 },
        {
          eventsBySession,
          holdRun: true,
          autoFinish: { delayMs: 1200, status: "completed" },
        },
      ),
      { width: 1280, height: 800 },
      { storage: { "dotcode.notify": "true" }, modules },
    );
  } catch (error) {
    if (String(error).includes("`modules` is unsupported")) {
      return;
    }
    throw error;
  }
  await app.waitFor("id:composer-input");
  await app.type("id:composer-input", "foreground turn");
  await app.press("Send");
  await app.waitFor("text:Stop");
  await app.wait(1350);
  expect(shown.length).toBe(0);

  await app.type("id:composer-input", "background turn");
  await app.press("Send");
  await app.waitFor("text:Stop");
  await app.press("New conversation");
  await app.waitUntil(() => shown.length === 1);
  expect(shown[0].id).toBe("dot-code:s1");
  expect(shown[0].body).toContain("Fix login");
  const opened: string[] = [];
  expect(
    openNotificationSession("dot-code:s1", (sessionId) => {
      opened.push(sessionId);
      return true;
    }),
  ).toBe("s1");
  expect(opened).toEqual(["s1"]);
  expect(openNotificationSession("other:s1", () => true)).toBeNull();

  await app.press("label:Fix login");
  await app.waitFor("text:background turn");
  await app.setLifecycle("background");
  await app.type("id:composer-input", "lifecycle turn");
  await app.press("Send");
  await app.waitFor("text:Stop");
  await app.waitUntil(() => shown.length === 2);
  expect(shown[1].id).toBe("dot-code:s1");
  await app.setLifecycle("active");
});

test("disabled notifications are not shown for background turns", async () => {
  const shown: unknown[] = [];
  const modules = {
    nsh: {
      "Notifications.permission": () => "granted",
      "Notifications.requestPermission": () => "granted",
      "Notifications.show": (options: unknown) => {
        shown.push(options);
        return true;
      },
      "Notifications.on": () => () => {},
    },
  };
  let app: App;
  try {
    app = await openHarness(
      activeFixture(
        {},
        {
          holdRun: true,
          autoFinish: { delayMs: 1200, status: "completed" },
        },
      ),
      { width: 1280, height: 800 },
      { modules },
    );
  } catch (error) {
    if (String(error).includes("`modules` is unsupported")) {
      return;
    }
    throw error;
  }
  await app.waitFor("id:composer-input");
  await app.type("id:composer-input", "muted turn");
  await app.press("Send");
  await app.waitFor("text:Stop");
  await app.press("New conversation");
  await app.wait(1350);
  expect(shown.length).toBe(0);
});

test("assistant local markdown images render and open the lightbox", async () => {
  const app = await openHarness(
    activeFixture(
      {
        events: [
          event("user", { turn: 1, text: "show image" }),
          event("assistant", { text: "![shot](shot.png)" }),
        ],
      },
      {
        fileContents: {
          "work:shot.png": {
            ok: true,
            root: "work",
            path: "shot.png",
            absPath: "/work/dot-code/shot.png",
            name: "shot.png",
            kind: "image",
            size: 8,
            mime: "image/png",
            dataUrl:
              "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAusB9Y9Zl1sAAAAASUVORK5CYII=",
            truncated: false,
          },
        },
      },
    ),
  );
  await app.waitFor("label:shot");
  await app.press("label:shot");
  await app.waitFor("id:image-lightbox");
  await app.press("Close image preview");
  await app.waitUntil(() => app.shows("id:image-lightbox") === false);
});

test("folded sidebar sections restore from storage", async () => {
  const app = await openHarness(
    activeFixture(),
    { width: 1280, height: 800 },
    {
      storage: {
        "dotcode.sidebar.folds": JSON.stringify({ sections: { projects: true } }),
      },
    },
  );
  await app.waitFor("id:sidebar");
  await app.waitFor("id:section-projects");
  expect(app.shows("id:project-row-/work/dot-code")).toBe(false);
  await app.press("label:Projects");
  await app.waitFor("id:project-row-/work/dot-code");
});

test("stop ignores an immediate press right after sending", async () => {
  const app = await openHarness(activeFixture({}, { holdRun: true }));
  await app.waitFor("id:composer-input");
  if (app.shows("id:terminal-shell")) {
    return;
  }
  await app.type("id:composer-input", "first task");
  await app.press("Send");
  await app.waitFor("text:Stop");
  await app.press("Stop");
  await app.waitFor("text:The turn just started. Try stopping again in a moment.");
  expect(app.texts()).toContain("Stop");
  expect(app.texts()).not.toContain("STOPPED");
  await app.wait(750);
  await app.press("Stop");
  await app.waitFor("text:STOPPED");
});

test("markdown renders math, bad LaTeX, streaming and code blocks with copy and wrap", async () => {
  const assistantText = [
    "Inline $e^{i\\pi}+1=0$ and \\(a^2+b^2=c^2\\).",
    "",
    "$$\\int_0^1 x^2 dx$$",
    "",
    "\\begin{aligned}x &= 1 \\\\ y &= 2\\end{aligned}",
    "",
    "Bad TeX: $\\frac{1}{$ stays",
    "",
    "```rust",
    "fn main() {",
    "    let wrapped = 1;",
    "}",
    "```",
  ].join("\n");
  const app = await openHarness(
    activeFixture({
      events: [
        event("user", { turn: 1, text: "Show math" }),
        event("assistant", { text: assistantText, streaming: true }),
      ],
    }),
  );
  await app.waitFor("id:markdown-code-block");
  const joined = app.texts().join("\n");
  expect(joined).toContain("Bad TeX:");
  expect(joined).toContain("stays");
  expect(joined).toContain("wrapped = 1");
  if (!app.shows("id:terminal-shell")) {
    const tree = JSON.stringify(app.accessibility());
    expect(tree).toContain("e^{i\\\\pi}+1=0");
    expect(tree).toContain("\\\\int_0^1 x^2 dx");
  }
  await app.waitFor("label:Copy rust");
  await app.press("label:Copy rust");
  await app.waitFor("label:Unwrap long lines in rust");
  await app.press("label:Unwrap long lines in rust");
  await app.waitFor("label:Wrap long lines in rust");
});

test("streaming thinking shows live content and auto-collapses on completion", async () => {
  const app = await openHarness(
    activeFixture({ events: [] }, { holdRun: true }),
  );
  await app.waitFor("id:composer-input");
  await app.type("id:composer-input", "Think");
  await app.press("Send");
  await app.waitFor("id:work-fold");
  await app.host.send("fixture:push", { kind: "thinking", text: "First " });
  await app.waitFor("label:Thinking");
  await app.press("id:work-fold-toggle");
  await app.host.send("fixture:push", { kind: "thinking", text: "Second" });
  await app.waitFor("text:First Second");
  expect(app.shows("id:thinking-text")).toBe(true);
  expect(app.accessibility("id:thinking-toggle")?.expanded).toBe(true);
  expect(app.count("id:transcript-thinking")).toBe(1);
  expect(app.count("id:thinking-block")).toBe(1);
  await app.host.send("fixture:push", { kind: "finish", status: "completed" });
  await app.waitFor("label:Worked");
  await app.waitUntil(() => !app.shows("id:thinking-text"));
  expect(app.accessibility("id:thinking-toggle")?.expanded).toBe(false);
  await app.press("id:thinking-toggle");
  await app.waitFor("text:First Second");
  expect(app.shows("id:thinking-text")).toBe(true);
  expect(app.accessibility("id:thinking-toggle")?.expanded).toBe(true);
  await app.press("id:thinking-toggle");
  await app.waitUntil(() => !app.shows("id:thinking-text"));
  expect(app.accessibility("id:thinking-toggle")?.expanded).toBe(false);
}, 90000);

test("live thinking stays stable across tools, chunks and completion", async () => {
  const app = await openHarness(
    activeFixture({ events: [] }, { holdRun: true }),
  );
  await app.waitFor("id:composer-input");
  await app.type("id:composer-input", "Think");
  await app.press("Send");
  await app.waitFor("id:work-fold");
  await app.host.send("fixture:push", { kind: "thinking", text: "First " });
  await app.waitFor("label:Thinking");
  await app.press("id:work-fold-toggle");
  await app.host.send("fixture:push", { kind: "thinking", text: "Second" });
  await app.waitFor("text:First Second");
  expect(app.shows("id:thinking-text")).toBe(true);
  await app.press("id:thinking-toggle >> nth=0");
  await app.waitUntil(() => !app.shows("id:thinking-text"));
  expect(app.accessibility("id:thinking-toggle >> nth=0")?.expanded).toBe(false);
  await app.host.send("fixture:push", { kind: "thinking", text: " Late" });
  const middleOne = event("tool", {
    callId: "call-mid-1",
    command: "echo mid-1",
    description: "Middle command one",
    running: true,
    status: "running",
    step: 2,
  });
  await app.host.send("fixture:push", { kind: "event", event: middleOne });
  const middleTwo = event("tool", {
    callId: "call-mid-2",
    command: "echo mid-2",
    description: "Middle command two",
    running: true,
    status: "running",
    step: 3,
  });
  await app.host.send("fixture:push", { kind: "event", event: middleTwo });
  await app.waitFor("text:Middle command one");
  await app.waitFor("text:Middle command two");
  expect(app.shows("id:thinking-text")).toBe(false);
  await app.host.send("fixture:push", { kind: "thinking", text: "Third thought " });
  await app.host.send("fixture:push", { kind: "thinking", text: "continued" });
  await app.waitFor("text:Third thought continued");
  expect(app.count("id:thinking-block")).toBe(2);
  expect(app.accessibility("id:thinking-toggle >> nth=1")?.expanded).toBe(true);
  expect(app.shows("id:thinking-text")).toBe(true);
  await app.host.send("fixture:push", {
    kind: "event",
    event: event("tool", {
      callId: "call-mid-3",
      command: "echo mid-3",
      description: "Middle command three",
      running: true,
      status: "running",
      step: 4,
    }),
  });
  await app.host.send("fixture:push", { kind: "finish", status: "completed" });
  await app.waitFor("label:Worked");
  expect(app.shows("id:work-fold-body")).toBe(true);
  await app.waitUntil(() => !app.shows("id:thinking-text"));
  expect(app.count("id:thinking-block")).toBe(2);
  expect(app.accessibility("id:thinking-toggle >> nth=0")?.expanded).toBe(false);
  expect(app.accessibility("id:thinking-toggle >> nth=1")?.expanded).toBe(false);
  await app.press("id:thinking-toggle >> nth=0");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("First Second Late")),
  );
  await app.press("id:thinking-toggle >> nth=1");
  await app.waitFor("text:Third thought continued");
  expect(app.accessibility("id:thinking-toggle >> nth=0")?.expanded).toBe(true);
  expect(app.accessibility("id:thinking-toggle >> nth=1")?.expanded).toBe(true);
  await app.press("id:thinking-toggle >> nth=1");
  await app.waitUntil(
    () =>
      !app.texts().some((text) => text.includes("Third thought continued")),
  );
  expect(app.accessibility("id:thinking-toggle >> nth=0")?.expanded).toBe(true);
  expect(app.accessibility("id:thinking-toggle >> nth=1")?.expanded).toBe(false);
  expect(app.texts()).toContain("First Second Late");
}, 90000);

test("historical and stopped thinking blocks render multiple segments", async () => {
  const app = await openHarness(
    activeFixture({
      events: [
        event("user", { turn: 1, text: "Plan" }),
        event("thinking", { text: "First thought", streaming: false }),
        event("assistant", { text: "Intermediate answer", streaming: false }),
        event("thinking", { text: "Second thought", streaming: false }),
        event("assistant", { text: "Final answer", streaming: false }),
        event("user", { turn: 2, text: "Run" }),
        event("thinking", { text: "Interrupted thought", streaming: false }),
        event("cancelled", { text: "Turn cancelled" }),
      ],
    }),
  );
  await app.waitFor("id:work-fold");
  expect(app.count("id:work-fold-toggle")).toBe(2);
  await app.press("id:work-fold-toggle >> nth=0");
  await app.waitFor("id:transcript-thinking >> nth=1");
  expect(app.count("id:transcript-thinking")).toBe(2);
  expect(app.shows("id:thinking-text")).toBe(false);
  await app.press("id:thinking-toggle >> nth=0");
  await app.waitFor("text:First thought");
  await app.press("id:thinking-toggle >> nth=1");
  await app.waitFor("text:Second thought");
  expect(JSON.stringify(app.accessibility())).not.toContain("Thought stopped");
  await app.press("id:work-fold-toggle >> nth=1");
  await app.waitFor("id:transcript-thinking >> nth=2");
  expect(JSON.stringify(app.accessibility())).toContain("Thought stopped");
  await app.press("id:thinking-toggle >> nth=2");
  await app.waitFor("text:Interrupted thought");
  expect(app.texts()).toContain("[stopped]");
  expect(app.count("id:thinking-block")).toBe(3);
});

test("thinking history renders from loaded session events", async () => {
  const history = [
    event("user", { turn: 1, text: "Old plan" }),
    event("thinking", { text: "Reloaded thought", streaming: false }),
    event("assistant", { text: "Reloaded answer", streaming: false }),
  ];
  const app = await openHarness(
    activeFixture({ activeId: "s2", events: [] }, { eventsBySession: { s1: history } }),
  );
  await app.waitFor("id:sidebar");
  await app.press("id:session-row-s1 >> role:button >> nth=0");
  await app.waitFor("id:work-fold");
  await app.press("id:work-fold-toggle >> nth=0");
  await app.waitFor("id:thinking-toggle");
  expect(app.shows("id:thinking-text")).toBe(false);
  await app.press("id:thinking-toggle");
  await app.waitFor("text:Reloaded thought");
});

test("thinking after an assistant answer renders in trailing events", async () => {
  const app = await openHarness(
    activeFixture({
      events: [
        event("user", { turn: 1, text: "Done?" }),
        event("assistant", { text: "Done.", streaming: false }),
        event("thinking", { text: "Trailing reflection", streaming: false }),
      ],
    }),
  );
  await app.waitFor("id:transcript-thinking");
  await app.waitFor("id:thinking-toggle");
  expect(app.shows("id:thinking-text")).toBe(false);
  await app.press("id:thinking-toggle");
  await app.waitFor("text:Trailing reflection");
});

test("streaming thinking keeps its toggle state and allows session switches", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        holdRun: true,
        eventsBySession: {
          s2: [event("assistant", { text: "Session B history", streaming: false })],
        },
        thinkingStream: [
          { afterMs: 40, text: "First " },
          { afterMs: 120, text: "Second" },
          { afterMs: 2600, text: " Third" },
          { afterMs: 3000, text: " Fourth" },
        ],
      },
    ),
  );
  await app.waitFor("id:composer-input");
  await app.type("id:composer-input", "Think");
  await app.press("Send");
  const sentAt = Date.now();
  await app.waitFor("id:work-fold");
  await app.waitFor("label:Thinking");
  await app.press("id:work-fold-toggle");
  await app.waitFor("id:work-fold-body");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("First Second")),
  );
  expect(app.shows("id:thinking-text")).toBe(true);
  expect(app.accessibility("id:thinking-toggle")?.expanded).toBe(true);
  await app.press("id:thinking-toggle");
  await app.waitUntil(() => !app.shows("id:thinking-text"));
  expect(app.accessibility("id:thinking-toggle")?.expanded).toBe(false);
  const remaining = sentAt + 3400 - Date.now();
  if (remaining > 0) {
    await app.wait(remaining);
  }
  expect(app.shows("id:thinking-text")).toBe(false);
  expect(app.accessibility("id:thinking-toggle")?.expanded).toBe(false);
  await app.press("id:thinking-toggle");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("First Second Third Fourth")),
  );

  await app.press("id:session-row-s2 >> role:button >> nth=0");
  await app.waitFor("text:Session B history");
  expect(
    app.texts().some((text) => text.includes("First Second Third Fourth")),
  ).toBe(false);

  await app.press("New conversation");
  await app.waitUntil(() => app.texts().includes("No project"));
  expect(app.texts()).not.toContain("Session B history");
  expect(
    app.texts().some((text) => text.includes("First Second Third Fourth")),
  ).toBe(false);

  await app.press("label:Fix login");
  await app.waitFor("text:Stop");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("First Second Third Fourth")),
  );
  expect(app.shows("id:thinking-text")).toBe(true);
  expect(app.shows("id:thinking-block")).toBe(true);
}, 90000);

test("hovered thinking toggle clicks reliably through continuous pushes", async () => {
  const app = await openHarness(
    activeFixture({ events: [] }, { holdRun: true }),
  );
  await app.waitFor("id:composer-input");
  await app.type("id:composer-input", "Think");
  await app.press("Send");
  await app.waitFor("id:work-fold");
  await app.host.send("fixture:push", { kind: "thinking", text: "Push one " });
  await app.waitFor("label:Thinking");
  await app.press("id:work-fold-toggle");
  await app.host.send("fixture:push", { kind: "thinking", text: "two" });
  await app.waitFor("text:Push one two");
  await app.hover("id:thinking-toggle >> nth=0");
  await app.host.send("fixture:push", { kind: "thinking", text: " more" });
  await app.waitFor("text:Push one two more");
  await app.host.send("fixture:push", {
    kind: "event",
    event: event("tool", {
      callId: "call-push-1",
      command: "echo push",
      description: "Push tool",
      running: true,
      status: "running",
      step: 2,
    }),
  });
  await app.waitFor("text:Push tool");
  expect(app.accessibility("id:thinking-toggle >> nth=0")?.expanded).toBe(true);
  await app.press("id:thinking-toggle >> nth=0");
  await app.waitUntil(() => app.accessibility("id:thinking-toggle >> nth=0")?.expanded === false);
  await app.host.send("fixture:push", { kind: "thinking", text: "Push three " });
  await app.host.send("fixture:push", { kind: "thinking", text: "four" });
  await app.waitFor("text:Push three four");
  expect(app.accessibility("id:thinking-toggle >> nth=0")?.expanded).toBe(false);
  await app.hover("id:thinking-toggle >> nth=0");
  await app.press("id:thinking-toggle >> nth=0");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("Push one two more")),
  );
  expect(app.accessibility("id:thinking-toggle >> nth=0")?.expanded).toBe(true);
  await app.press("id:thinking-toggle >> nth=0");
  await app.waitUntil(() => app.accessibility("id:thinking-toggle >> nth=0")?.expanded === false);
  await app.host.send("fixture:push", { kind: "finish", status: "completed" });
  await app.waitFor("label:Worked");
  expect(app.accessibility("id:thinking-toggle >> nth=0")?.expanded).toBe(false);
  expect(app.accessibility("id:thinking-toggle >> nth=1")?.expanded).toBe(false);
}, 90000);

test("thinking streams and toggles in an 80x24 window", async () => {
  const app = await openHarness(
    activeFixture({ events: [] }, { holdRun: true }),
    { width: 640, height: 384 },
  );
  await app.waitFor("id:composer-input");
  await app.type("id:composer-input", "Think");
  await app.press("Send");
  await app.waitFor("id:work-fold");
  await app.host.send("fixture:push", { kind: "thinking", text: "Small " });
  await app.waitFor("label:Thinking");
  await app.press("id:work-fold-toggle");
  await app.host.send("fixture:push", { kind: "thinking", text: "live thought" });
  await app.waitFor("text:Small live thought");
  expect(app.shows("id:thinking-text")).toBe(true);
  expect(app.accessibility("id:thinking-toggle")?.expanded).toBe(true);
  const scroll = app.layout("id:thinking-scroll")!;
  expect(scroll.height).toBeGreaterThan(0);
  expect(scroll.height).toBeLessThanOrEqual(220);
  await app.press("id:thinking-toggle");
  await app.waitUntil(() => !app.shows("id:thinking-text"));
  expect(app.accessibility("id:thinking-toggle")?.expanded).toBe(false);
  await app.press("id:thinking-toggle");
  await app.waitFor("text:Small live thought");
  expect(app.accessibility("id:thinking-toggle")?.expanded).toBe(true);
}, 90000);

test("streaming thinking scrolls to the latest tail text", async () => {
  const lines = Array.from({ length: 60 }, (_, index) => `stream line ${index + 2}`);
  const app = await openHarness(
    activeFixture({ events: [] }, { holdRun: true }),
  );
  await app.waitFor("id:composer-input");
  await app.type("id:composer-input", "Think");
  await app.press("Send");
  await app.waitFor("id:work-fold");
  await app.host.send("fixture:push", { kind: "thinking", text: "stream line 1" });
  await app.waitFor("label:Thinking");
  await app.press("id:work-fold-toggle");
  await app.waitFor("text:stream line 1");
  const before = app.layout("id:thinking-text")!;
  await app.host.send("fixture:push", {
    kind: "thinking",
    text: `\n${lines.join("\n")}`,
  });
  await app.waitUntil(() => {
    const after = app.layout("id:thinking-text");
    return after !== null && after.y < before.y;
  });
  expect(app.texts().some((text) => text.includes("stream line 61"))).toBe(true);
}, 90000);

test("thinking toggle activates with Enter and Space on keyboard focus", async () => {
  const app = await openHarness(
    activeFixture({
      events: [
        event("user", { turn: 1, text: "Keyboard" }),
        event("thinking", { text: "Keyboard thought", streaming: false }),
        event("assistant", { text: "Done.", streaming: false }),
      ],
    }),
  );
  await app.waitFor("id:work-fold");
  await app.press("id:work-fold-toggle");
  await app.waitFor("id:thinking-toggle");
  expect(app.shows("id:thinking-text")).toBe(false);
  expect(app.accessibility("id:thinking-toggle")?.expanded).toBe(false);
  if (app.shows("id:terminal-shell")) {
    await app.keyboard.press("tab");
  } else {
    let tabs = 0;
    while (!app.viewStyle("id:thinking-toggle")?.boxShadow && tabs < 80) {
      await app.keyboard.press("tab");
      tabs += 1;
    }
    expect(Boolean(app.viewStyle("id:thinking-toggle")?.boxShadow)).toBe(true);
  }
  await app.keyboard.press("enter");
  await app.waitFor("text:Keyboard thought");
  expect(app.accessibility("id:thinking-toggle")?.expanded).toBe(true);
  await app.keyboard.press("space");
  await app.waitUntil(() => !app.shows("id:thinking-text"));
  expect(app.accessibility("id:thinking-toggle")?.expanded).toBe(false);
  await app.keyboard.press("enter");
  await app.waitFor("text:Keyboard thought");
  expect(app.accessibility("id:thinking-toggle")?.expanded).toBe(true);
}, 90000);

test("expanded thinking bounds huge unbroken text inside a scroll", async () => {
  const huge = `HEAD_MARKER ${"x".repeat(80000)} TAIL_MARKER`;
  const app = await openHarness(
    activeFixture({
      events: [
        event("user", { turn: 1, text: "Huge thought" }),
        event("thinking", { text: huge, streaming: false }),
        event("assistant", { text: "Done.", streaming: false }),
      ],
    }),
  );
  await app.waitFor("id:work-fold");
  await app.press("id:work-fold-toggle");
  await app.waitFor("id:thinking-toggle");
  expect(app.shows("id:thinking-text")).toBe(false);
  await app.press("id:thinking-toggle");
  await app.waitFor("id:thinking-scroll");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("TAIL_MARKER")),
  );
  const rendered = app.texts().find((text) => text.includes("TAIL_MARKER")) ?? "";
  expect(rendered).not.toContain("HEAD_MARKER");
  expect(rendered.length).toBeLessThanOrEqual(4200);
  expect(app.shows("id:thinking-truncated")).toBe(true);
  expect(
    app.texts().some((text) => text.includes("characters omitted")),
  ).toBe(true);
  const scroll = app.layout("id:thinking-scroll")!;
  expect(scroll.height).toBeGreaterThan(0);
  expect(scroll.height).toBeLessThanOrEqual(240);
  const textBox = app.layout("id:thinking-text")!;
  expect(textBox.height).toBeGreaterThan(scroll.height);
  const composer = app.layout("id:composer-dock")!;
  expect(composer.y + composer.height).toBeLessThanOrEqual(800);
  await app.scroll("id:thinking-scroll", 5000);
  await app.waitUntil(() => {
    const after = app.layout("id:thinking-text");
    return after !== null && after.y < textBox.y;
  });
}, 90000);

test("expanded thinking windows many lines and shows truncation", async () => {
  const lines = Array.from(
    { length: 200 },
    (_, index) =>
      `L${index + 1}${index === 0 ? "_HEAD" : ""}${index === 199 ? "_TAIL" : ""}`,
  );
  const app = await openHarness(
    activeFixture({
      events: [
        event("user", { turn: 1, text: "Many lines" }),
        event("thinking", { text: lines.join("\n"), streaming: false }),
        event("assistant", { text: "Done.", streaming: false }),
      ],
    }),
  );
  await app.waitFor("id:work-fold");
  await app.press("id:work-fold-toggle");
  await app.waitFor("id:thinking-toggle");
  expect(app.shows("id:thinking-text")).toBe(false);
  await app.press("id:thinking-toggle");
  await app.waitFor("id:thinking-scroll");
  await app.waitUntil(() =>
    app.texts().some((text) => text.includes("L200_TAIL")),
  );
  const rendered = app.texts().find((text) => text.includes("L200_TAIL")) ?? "";
  expect(rendered).not.toContain("L1_HEAD");
  expect(rendered.split("\n").length).toBeLessThanOrEqual(40);
  expect(app.shows("id:thinking-truncated")).toBe(true);
  expect(app.texts().some((text) => text.includes("earlier 160 lines"))).toBe(true);
  const scroll = app.layout("id:thinking-scroll")!;
  expect(scroll.height).toBeLessThanOrEqual(240);
  const textBox = app.layout("id:thinking-text")!;
  expect(textBox.height).toBeGreaterThan(scroll.height);
}, 90000);

test("find expands a folded thinking block automatically", async () => {
  const app = await openHarness(
    activeFixture({
      events: [
        event("user", { turn: 1, text: "Search me" }),
        event("thinking", {
          text: "The needle is hidden in thinking",
          streaming: false,
        }),
        event("assistant", { text: "Final.", streaming: false }),
      ],
    }),
  );
  await app.waitFor("id:work-fold");
  expect(app.shows("id:work-fold-body")).toBe(false);
  expect(app.shows("id:thinking-text")).toBe(false);
  await app.keyboard.press("mod+f");
  await app.waitFor("id:find-bar");
  await app.type("label:Find in this conversation", "needle");
  await app.waitFor("id:work-fold-body");
  await app.waitFor("id:thinking-text");
  expect(app.texts()).toContain("The needle is hidden in thinking");
  expect(app.accessibility("id:thinking-toggle")?.expanded).toBe(true);
});

test("resize handle readout tracks live width through drag, clamp and reopen", async () => {
  const app = await openHarness(activeFixture());
  await app.waitFor("id:sidebar");
  const isTerminal = app.shows("id:terminal-shell");
  const labelFor = (width: number) => `⟨ ${Math.round(width)}px ⟩`;
  const dragWidth = async (selector: string, x: number, layoutID: string) => {
    if (isTerminal) {
      await app.drag(selector, { x, y: 0 });
      return app.layout(layoutID)!.width;
    }
    await app.dragAndHold(selector, { x, y: 0 });
    const width = app.layout(layoutID)!.width;
    await app.waitUntil(() => app.texts().includes(labelFor(width)));
    await app.drop();
    return width;
  };

  const initialSidebar = app.layout("id:sidebar")!.width;
  const grownSidebar = await dragWidth(
    "role:adjustable[Resize sidebar]",
    48,
    "id:sidebar",
  );
  expect(grownSidebar).toBeGreaterThan(initialSidebar + 20);
  await app.waitUntil(() =>
    Math.abs(Number(app.storage()["dotcode.sidebar.width"]) - grownSidebar) <= 1,
  );

  const maxSidebar = await dragWidth(
    "role:adjustable[Resize sidebar]",
    500,
    "id:sidebar",
  );
  if (isTerminal) {
    expect(maxSidebar).toBeLessThanOrEqual(420);
    expect(Number(app.storage()["dotcode.sidebar.width"])).toBeLessThanOrEqual(420);
  } else {
    expect(maxSidebar).toBe(420);
    await app.waitUntil(() =>
      Math.abs(Number(app.storage()["dotcode.sidebar.width"]) - maxSidebar) <= 1,
    );
  }

  const minSidebar = await dragWidth(
    "role:adjustable[Resize sidebar]",
    -500,
    "id:sidebar",
  );
  if (isTerminal) {
    expect(minSidebar).toBeGreaterThanOrEqual(200);
  } else {
    expect(minSidebar).toBe(200);
  }
  await app.waitUntil(() =>
    Math.abs(Number(app.storage()["dotcode.sidebar.width"]) - minSidebar) <= 1,
  );

  await app.keyboard.press("mod+b");
  await app.waitUntil(() => app.shows("id:sidebar") === false);
  await app.keyboard.press("mod+b");
  await app.waitFor("id:sidebar");
  await app.waitUntil(() =>
    Math.abs(app.layout("id:sidebar")!.width - minSidebar) <= 1,
  );
  const reopenedSidebar = await dragWidth(
    "role:adjustable[Resize sidebar]",
    40,
    "id:sidebar",
  );
  expect(reopenedSidebar).toBeGreaterThan(minSidebar);
  await app.waitUntil(() =>
    Math.abs(Number(app.storage()["dotcode.sidebar.width"]) - reopenedSidebar) <= 1,
  );

  await app.press("label:Show the side panel");
  await app.waitFor("id:side-drawer");
  const initialDrawer = app.layout("id:side-drawer")!.width;
  const grownDrawer = await dragWidth(
    "role:adjustable[Resize side panel]",
    -40,
    "id:side-drawer",
  );
  expect(grownDrawer).toBeGreaterThan(initialDrawer + 20);
  await app.waitUntil(() =>
    Math.abs(Number(app.storage()["dotcode.drawer.width"]) - grownDrawer) <= 1,
  );

  const maxDrawer = await dragWidth(
    "role:adjustable[Resize side panel]",
    -500,
    "id:side-drawer",
  );
  if (isTerminal) {
    expect(maxDrawer).toBeLessThanOrEqual(520);
    expect(Number(app.storage()["dotcode.drawer.width"])).toBeLessThanOrEqual(520);
  } else {
    expect(maxDrawer).toBe(720);
    await app.waitUntil(() =>
      Math.abs(Number(app.storage()["dotcode.drawer.width"]) - maxDrawer) <= 1,
    );
  }

  await app.press("label:Hide the side panel");
  await app.waitUntil(() => app.shows("id:side-drawer") === false);
  await app.press("label:Show the side panel");
  await app.waitFor("id:side-drawer");
  await app.waitUntil(() =>
    Math.abs(app.layout("id:side-drawer")!.width - maxDrawer) <= 1,
  );
  const shrunkDrawer = await dragWidth(
    "role:adjustable[Resize side panel]",
    40,
    "id:side-drawer",
  );
  expect(shrunkDrawer).toBeLessThan(maxDrawer);
});

test("side panel handle readout follows keyboard steps", async () => {
  const app = await openHarness(activeFixture(), { width: 1280, height: 800 }, {
    platform: "linux",
  });
  await app.waitFor("id:sidebar");
  if (app.shows("id:terminal-shell")) {
    return;
  }
  await app.press("label:Show the side panel");
  await app.waitFor("id:side-drawer");
  await app.drag("role:adjustable[Resize side panel]", { x: -40, y: 0 });
  await app.waitUntil(() => app.layout("id:side-drawer")!.width > 440);
  const start = Math.round(app.layout("id:side-drawer")!.width);
  expect(app.texts()).not.toContain(`⟨ ${start}px ⟩`);

  let focused = false;
  for (let index = 0; index < 80; index += 1) {
    await app.keyboard.press("tab");
    if (app.texts().includes(`⟨ ${start}px ⟩`)) {
      focused = true;
      break;
    }
  }
  expect(focused).toBe(true);

  await app.keyboard.press("left");
  await app.waitUntil(() =>
    Math.round(app.layout("id:side-drawer")!.width) === start + 20,
  );
  await app.waitUntil(() => app.texts().includes(`⟨ ${start + 20}px ⟩`));

  await app.keyboard.press("right");
  await app.waitUntil(() =>
    Math.round(app.layout("id:side-drawer")!.width) === start,
  );
  await app.waitUntil(() => app.texts().includes(`⟨ ${start}px ⟩`));

  await app.keyboard.press("end");
  await app.waitUntil(() =>
    Math.round(app.layout("id:side-drawer")!.width) === 300,
  );
  await app.waitUntil(() => app.texts().includes("⟨ 300px ⟩"));

  await app.keyboard.press("home");
  await app.waitUntil(() =>
    Math.round(app.layout("id:side-drawer")!.width) === 720,
  );
  await app.waitUntil(() => app.texts().includes("⟨ 720px ⟩"));
});

test("resize handle readout follows keyboard steps and stays correct after reset", async () => {
  const app = await openHarness(activeFixture(), { width: 1280, height: 800 }, {
    platform: "linux",
  });
  await app.waitFor("id:sidebar");
  const isTerminal = app.shows("id:terminal-shell");
  const labelFor = (width: number) => `⟨ ${Math.round(width)}px ⟩`;
  const start = app.layout("id:sidebar")!.width;

  await app.keyboard.press("tab");
  await app.keyboard.press("right");
  await app.waitUntil(() => {
    const width = app.layout("id:sidebar")!.width;
    return isTerminal ? width > start : width === start + 20;
  });
  const stepped = app.layout("id:sidebar")!.width;
  if (!isTerminal) {
    await app.waitUntil(() => app.texts().includes(labelFor(stepped)));
  }

  await app.keyboard.press("end");
  await app.waitUntil(() => {
    const width = app.layout("id:sidebar")!.width;
    return isTerminal ? width > stepped : width === 420;
  });
  const widened = app.layout("id:sidebar")!.width;
  if (!isTerminal) {
    await app.waitUntil(() => app.texts().includes(labelFor(widened)));
  }

  await app.keyboard.press("home");
  await app.waitUntil(() => {
    const width = app.layout("id:sidebar")!.width;
    return isTerminal ? width < start : width === 200;
  });
  const narrowed = app.layout("id:sidebar")!.width;
  if (!isTerminal) {
    await app.waitUntil(() => app.texts().includes(labelFor(narrowed)));
  }

  if (isTerminal) {
    await app.drag("role:adjustable[Resize sidebar]", { x: 60, y: 0 });
  } else {
    await app.dragAndHold("role:adjustable[Resize sidebar]", { x: 60, y: 0 });
    await app.waitUntil(() =>
      app.texts().includes(labelFor(app.layout("id:sidebar")!.width)),
    );
    await app.drop();
  }
  const dragged = app.layout("id:sidebar")!.width;
  expect(dragged).toBeGreaterThan(narrowed);
  await app.waitUntil(() =>
    Math.abs(Number(app.storage()["dotcode.sidebar.width"]) - dragged) <= 1,
  );

  const handle = "role:adjustable[Resize sidebar]";
  await app.press(handle);
  await app.press(handle);
  await app.waitUntil(() => Math.abs(app.layout("id:sidebar")!.width - dragged) <= 1);

  if (isTerminal) {
    await app.drag(handle, { x: -20, y: 0 });
  } else {
    await app.dragAndHold(handle, { x: -20, y: 0 });
    const resetDrag = app.layout("id:sidebar")!.width;
    await app.waitUntil(() => app.texts().includes(labelFor(resetDrag)));
    await app.drop();
  }
  expect(app.layout("id:sidebar")!.width).toBeLessThan(dragged);
});

test("resizable separators step with the keyboard", async () => {
  const app = await openHarness(
    activeFixture(),
    { width: 1280, height: 800 },
    { platform: "linux" },
  );
  await app.waitFor("id:sidebar");
  const terminal = app.shows("id:terminal-shell");
  const start = app.layout("id:sidebar")!.width;
  await app.keyboard.press("tab");
  await app.keyboard.press("right");
  await app.waitUntil(() => {
    const width = app.layout("id:sidebar")!.width;
    return terminal ? width > start : width === start + 20;
  });
  const stepped = app.layout("id:sidebar")!.width;
  await app.keyboard.press("left");
  await app.waitUntil(() => app.layout("id:sidebar")!.width === start);
  await app.keyboard.press("end");
  await app.waitUntil(() => app.layout("id:sidebar")!.width > stepped);
  const widened = app.layout("id:sidebar")!.width;
  await app.keyboard.press("home");
  await app.waitUntil(() => {
    const width = app.layout("id:sidebar")!.width;
    return terminal ? width < start : width === 200;
  });
  expect(widened).toBeGreaterThan(start);
});

test("markdown tables fit long multilingual cells and code paths inside the chat column", async () => {
  const assistantText = [
    "| 中文说明 | English detail | Code path |",
    "| --- | --- | --- |",
    "| 这是一个非常长的中文单元格内容用于验证表格在聊天栏中自动换行而不会在右侧被截断 | A long English explanation that should wrap inside the chat column instead of clipping on the right | `src/features/transcript/components/very/long/path/to/component.tsx` |",
    "| 第二行中文 | Another English row with enough words to wrap onto more than one line | `packages/server/src/model.rs` |",
  ].join("\n");
  const tableCells = [
    "中文说明",
    "English detail",
    "Code path",
    "非常长的中文单元格内容",
    "very/long/path/to/component.tsx",
    "第二行中文",
    "packages/server/src/model.rs",
  ];
  const assertTable = async (app: App) => {
    const visible = `${app.texts().join("\n")}\n${JSON.stringify(app.accessibility())}`;
    for (const text of tableCells) {
      expect(visible.includes(text)).toBe(true);
    }
    if (app.shows("id:terminal-shell")) {
      expect(visible).toMatch(/[┌┬┐]/);
      return;
    }
    const box = app.layout("id:assistant-message") ?? app.layout("id:turn");
    expect(box).not.toBeNull();
    const right = box!.x + box!.width;
    let overflowing = false;
    const walk = (nodes: LayoutTreeNode[]) => {
      for (const node of nodes) {
        const overlapsY =
          node.frame.y < box!.y + box!.height &&
          node.frame.y + node.frame.height > box!.y;
        if (
          overlapsY &&
          node.frame.x >= box!.x &&
          node.frame.x + node.frame.width > right + 1
        ) {
          overflowing = true;
        }
        walk(node.children);
      }
    };
    walk(app.layoutTree());
    expect(overflowing).toBe(false);
  };
  for (const width of [880, 760]) {
    const app = await openHarness(
      activeFixture({
        events: [
          event("user", { turn: 1, text: "Table" }),
          event("assistant", { text: assistantText }),
        ],
      }),
      { width, height: 800 },
    );
    await app.waitFor("id:assistant-message");
    await assertTable(app);
  }
  const streamed = await openHarness(
    activeFixture(
      {
        events: [
          event("user", { turn: 1, text: "Stream table" }),
          event("assistant", { text: "", streaming: true }),
        ],
        sessions: [session("s1", "Fix login", true), session("s2", "Session B")],
        busy: true,
        running: true,
        status: "running",
      },
      {
        pushTimeline: [
          {
            afterMs: 0,
            kind: "assistant",
            text: "| 中文说明 | English detail | Code path |\n| --- | --- | --- |\n",
          },
          {
            afterMs: 600,
            kind: "assistant",
            text: [
              "| 这是一个非常长的中文单元格内容用于验证表格在聊天栏中自动换行而不会在右侧被截断 | A long English explanation that should wrap inside the chat column instead of clipping on the right | `src/features/transcript/components/very/long/path/to/component.tsx` |",
              "| 第二行中文 | Another English row with enough words to wrap onto more than one line | `packages/server/src/model.rs` |",
              "",
            ].join("\n"),
          },
        ],
      },
    ),
    { width: 880, height: 800 },
  );
  await streamed.waitFor("text:中文说明");
  await streamed.waitFor("text:src/features/transcript/components/very/long/path/to/component.tsx");
  await assertTable(streamed);
});

test("timeline preview follows hovered and focused dots across sizes and turn counts", async () => {
  const turnEvents = (count: number) => {
    const events: EventRow[] = [];
    for (let turn = 1; turn <= count; turn += 1) {
      events.push(event("user", { turn, text: `Task ${turn}` }));
      events.push(event("assistant", { text: `Answer ${turn}` }));
    }
    return events;
  };
  const assertPreview = async (app: App, index: number) => {
    await app.waitFor("id:timeline-preview");
    await app.waitUntil(() => {
      const dot = app.layout(`id:timeline-dot-${index}`);
      const preview = app.layout("id:timeline-preview");
      const view = app.layout("id:transcript-list");
      if (!dot || !preview || !view) {
        return false;
      }
      const diff = Math.abs(
        preview.y + preview.height / 2 - (dot.y + dot.height / 2),
      );
      const topBoundary = Math.abs(preview.y - (view.y + 8)) <= 4;
      const bottomBoundary =
        Math.abs(preview.y + preview.height - (view.y + view.height - 8)) <= 4;
      return diff <= 8 || topBoundary || bottomBoundary;
    });
    const dot = app.layout(`id:timeline-dot-${index}`)!;
    const preview = app.layout("id:timeline-preview")!;
    const rail = app.layout("id:timeline-rail")!;
    const view = app.layout("id:transcript-list")!;
    const topBoundary = Math.abs(preview.y - (view.y + 8)) <= 4;
    const bottomBoundary =
      Math.abs(preview.y + preview.height - (view.y + view.height - 8)) <= 4;
    const centerDiff = Math.abs(
      preview.y + preview.height / 2 - (dot.y + dot.height / 2),
    );
    expect(centerDiff <= 8 || topBoundary || bottomBoundary).toBe(true);
    expect(preview.y).toBeGreaterThanOrEqual(view.y + 4);
    expect(preview.y + preview.height).toBeLessThanOrEqual(view.y + view.height - 4);
    const gap = rail.x - (preview.x + preview.width);
    expect(gap).toBeGreaterThanOrEqual(4);
    expect(gap).toBeLessThanOrEqual(20);
    expect(preview.x).toBeGreaterThanOrEqual(view.x - 1);
    expect(preview.x + preview.width).toBeLessThanOrEqual(view.x + view.width + 1);
  };
  const first = await openHarness(
    activeFixture({ events: turnEvents(2) }),
    { width: 1280, height: 800 },
  );
  if (first.shows("id:terminal-shell")) {
    expect(first.shows("id:timeline-rail")).toBe(false);
    return;
  }
  for (const [width, height] of [
    [1280, 800],
    [900, 640],
  ] as const) {
    for (const count of [2, 12, 30]) {
      const app =
        width === 1280 && count === 2
          ? first
          : await openHarness(
              activeFixture({ events: turnEvents(count) }),
              { width, height },
            );
      await app.waitFor("id:timeline-rail");
      let tabs = 0;
      while (!app.shows("id:timeline-preview") && tabs < 120) {
        await app.keyboard.press("tab");
        tabs += 1;
      }
      expect(app.shows("id:timeline-preview")).toBe(true);
      await app.keyboard.press("home");
      await assertPreview(app, 0);
      for (let index = 1; index < count; index += 1) {
        await app.keyboard.press("down");
        await assertPreview(app, index);
      }
      await app.keyboard.press("up");
      await assertPreview(app, count - 2);
      await app.keyboard.press("end");
      await assertPreview(app, count - 1);
      for (let index = 0; index < count; index += 1) {
        await app.hover(`id:timeline-dot-${index}`);
        await assertPreview(app, index);
      }
      if (width === 1280) {
        await app.setViewport(900, 640);
        await app.hover(`id:timeline-dot-${count - 1}`);
        await assertPreview(app, count - 1);
      }
    }
  }
}, 120000);

test("rapid snapshot pushes coalesce without freezing workspace actions", async () => {
  const pushTimeline: NonNullable<Fixture["pushTimeline"]> = [];
  for (let index = 0; index < 220; index += 1) {
    const assistant = index % 20 === 19;
    pushTimeline.push({
      afterMs: index * 5,
      kind: assistant ? "assistant" : "thinking",
      text: `${assistant ? "answer" : "thinking"} ${index} ${"x".repeat(120)}${assistant ? " FINAL_MARKER" : ""}\n`,
    });
  }
  pushTimeline.push({ afterMs: 1160, kind: "finish", status: "completed" });
  const app = await openHarness(
    activeFixture(
      {
        events: [
          event("user", { turn: 1, text: "Start" }),
          event("assistant", { text: "", streaming: true }),
        ],
        sessions: [session("s1", "Fix login", true, "gpt-test", "running"), session("s2", "Session B")],
        busy: true,
        running: true,
        status: "running",
      },
      {
        eventsBySession: {
          s2: [event("assistant", { text: "Session B history", streaming: false })],
        },
        pushTimeline,
        uiPreferences: { notify: "true", editor: "vim", sidebarWidth: "300" },
        drafts: { s1: { seq: 1, text: "server draft", attachments: [] } },
        debugProbe: true,
      },
    ),
  );
  await app.waitFor("id:composer-input");
  await app.waitUntil(() => app.value("id:composer-input") === "server draft");
  await app.waitUntil(() => app.storage()["dotcode.editor"] === "vim");
  await app.type("id:composer-input", " local");
  await app.wait(120);
  const switchStart = Date.now();
  await app.press("id:session-row-s2 >> role:button >> nth=0");
  const switchElapsed = Date.now() - switchStart;
  expect(switchElapsed).toBeLessThan(1000);
  await app.waitFor("text:Session B history");
  const newChatStart = Date.now();
  await app.press("New conversation");
  const newChatElapsed = Date.now() - newChatStart;
  expect(newChatElapsed).toBeLessThan(1000);
  await app.waitUntil(() => app.texts().includes("No project"));
  const typeStart = Date.now();
  await app.type("id:composer-input", "fresh draft");
  const typeElapsed = Date.now() - typeStart;
  expect(typeElapsed).toBeLessThan(1000);
  expect(app.value("id:composer-input")).toBe("fresh draft");
  await app.wait(1500);
  expect(app.storage()["dotcode.editor"]).toBe("vim");
  expect(app.storage()["dotcode.notify"]).toBe("true");
  expect(Number(app.storage()["dotcode.sidebar.width"])).toBe(300);
  const backStart = Date.now();
  await app.press("id:session-row-s1 >> role:button >> nth=0");
  const backElapsed = Date.now() - backStart;
  expect(backElapsed).toBeLessThan(1000);
  await app.waitUntil(() => app.texts().some((text) => text.includes("FINAL_MARKER")));
  await app.waitUntil(() => app.value("id:composer-input") === "server draft local");
}, 60000);

test("stale subscription pushes do not override a refreshed selection", async () => {
  const app = await openHarness(
    activeFixture(
      {},
      {
        eventsBySession: {
          s2: [event("assistant", { text: "Session B history", streaming: false })],
        },
        externalPush: {
          delayMs: 320,
          revision: 1,
          sessions: [...sessions, session("stale", "Stale external")],
          settings: { configPath: "/tmp/stale-config.json" },
          preferences: { notify: "true", editor: "stale-editor" },
        },
        debugProbe: true,
      },
    ),
  );
  await app.waitFor("id:composer-input");
  await app.press("id:session-row-s2 >> role:button >> nth=0");
  await app.waitFor("text:Session B history");
  await app.wait(500);
  expect(app.texts()).toContain("Session B history");
  expect(app.texts()).not.toContain("Stale external");
  expect(app.storage()["dotcode.notify"]).toBeUndefined();
  expect(app.storage()["dotcode.editor"]).toBeUndefined();
}, 60000);



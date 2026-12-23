import { effect, host, mount, signal, Text, View } from "nsh";
import { Window } from "nsh/desktop";
import { Button } from "nsh-glyph";
import {
  type AttachmentInspectRow,
  type EventRow,
  type FileBrowseRow,
  type FileContentRow,
  type GitBranchRow,
  type GitCommitDetailRow,
  type GitCommitFileRow,
  type GitFileRow,
  type GitLogEntryRow,
  type McpServerRow,
  type McpToolRow,
  type ModelInfo,
  type ModelProbe,
  type PreparedImage,
  type ProfileInfo,
  type ProjectRow,
  type ProjectScriptRow,
  type ServiceHealthRow,
  type SessionRow,
  type SettingsInfoRow,
  type Snapshot,
  type TerminalReadRow,
  type TrashEntryRow,
  type UsageHistoryItemRow,
  type UserCommandRow,
  type WorkbenchClient,
  type WorkspaceRow,
  WorkspaceView,
} from "../src/workspace";
import { EMPTY_SNAPSHOT } from "../src/workspace-state";
import { clampEffort } from "../src/reasoning";
import {
  normalizeAttachmentPath,
  stagedNameFor,
} from "../src/attachment-staging";

const TINY_PNG_DATA_URL =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAusB9Y9Zl1sAAAAASUVORK5CYII=";
const IMAGE_FILE_EXTENSION = /\.(png|jpe?g|gif|webp)$/i;
const TEXT_FILE_EXTENSION =
  /\.(txt|md|markdown|json|jsonc|toml|yaml|yml|ts|tsx|js|jsx|rs|go|py|css|scss|html|sh|sql|csv|log|xml|ini|cfg|conf)$/i;

interface StreamChunk {
  afterPolls: number;
  text: string;
}

interface DirectoryState {
  exists?: boolean;
  trusted?: boolean;
  root?: string;
  branch?: string;
}

interface SessionMetaFixture {
  cwd?: string;
  projectRoot?: string;
  trusted?: boolean;
  connection?: string;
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
  contextFailures?: number;
  holdRun?: boolean;
  autoFinish?: { delayMs: number; status: string };
  stream?: StreamChunk[];
  thinkingStream?: { afterMs: number; text: string }[];
  pushTimeline?: {
    afterMs: number;
    kind: "thinking" | "assistant" | "event" | "finish";
    text?: string;
    status?: string;
    event?: EventRow;
  }[];
  directories?: Record<string, DirectoryState>;
  modelCatalog?: Record<string, ModelCatalogEntry>;
  modelCatalogAfterSave?: Record<string, ModelCatalogEntry>;
  applyModelEffortError?: string;
  modelProbes?: Record<string, ModelCatalogEntry>;
  modelProbeDefault?: ModelCatalogEntry;
  draftProbeByBase?: Record<string, ModelCatalogEntry>;
  actionErrors?: Partial<
    Record<
      "trustProject" | "selectProject" | "forgetProject" | "renameSession" | "deleteSession",
      string
    >
  >;
  newSessionEvents?: EventRow[];
  sessionMeta?: Record<string, SessionMetaFixture>;
  oauthStartError?: string;
  testUnmount?: boolean;
  pickedFolder?: string;
  pickedImages?: string[];
  pickedSavePath?: string | null;
  images?: Record<
    string,
    Partial<PreparedImage> & { error?: string }
  >;
  reverts?: Record<string, unknown>;
  rewinds?: Record<string, RewindFixture>;
  reviewOnLoad?: Snapshot["review"];
  fileListings?: Record<string, FileBrowseRow>;
  fileContents?: Record<string, FileContentRow>;
  settings?: Partial<SettingsInfoRow>;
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
        files?: GitCommitFileRow[];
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
  attachments?: Record<string, AttachmentInspectRow>;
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
  drafts?: Record<string, { seq?: number; text?: string; attachments?: unknown[] }>;
  uiPreferences?: Record<string, string | null>;
  draftSaveError?: string;
  externalPush?: {
    delayMs?: number;
    revision?: number;
    sessions?: SessionRow[];
    settings?: Partial<SettingsInfoRow>;
    preferences?: Record<string, string | null>;
    drafts?: Record<string, { seq?: number; text?: string; attachments?: unknown[] }>;
  };
}

const fallback: Fixture = {
  snapshot: {
    revision: 1,
    loading: false,
    error: null,
    busy: false,
    running: false,
    cancelling: false,
    sessions: [],
    conversations: [],
    totalSessions: 0,
    query: "",
    activeId: null,
    activeArchived: false,
    connection: "",
    cwd: "",
    projectRoot: "",
    trusted: false,
    recentDirs: [],
    currentProject: {
      cwd: "",
      name: "",
      root: "",
      branch: "",
      trusted: false,
      exists: false,
      sessions: [],
    },
    projects: [],
    projectCatalog: [],
    allSessions: false,
    archivedView: false,
    profiles: [],
    skills: EMPTY_SNAPSHOT.skills,
    models: {
      connection: "",
      loading: false,
      models: [],
      error: null,
    },
    modelCatalogs: {},
    pending: null,
    modelProbes: {},
    oauth: {
      pending: false,
      url: null,
      message: null,
      error: null,
    },
    retryText: null,
    title: "NEW CHAT",
    model: "NO MODEL",
    status: "idle",
    contextTokens: 0,
    costUsd: null,
    approvalPolicy: "allow_all",
    reasoningEffort: null,
    reasoningEfforts: [],
    approvals: [],
    questions: [],
    tasks: null,
    plans: [],
    contextDetails: null,
    checkpoints: [],
    reconnect: null,
    events: [],
    git: EMPTY_SNAPSHOT.git,
    commit: EMPTY_SNAPSHOT.commit,
    worktrees: EMPTY_SNAPSHOT.worktrees,
    review: EMPTY_SNAPSHOT.review,
    toolPermissions: EMPTY_SNAPSHOT.toolPermissions,
    recovery: EMPTY_SNAPSHOT.recovery,
    highlights: EMPTY_SNAPSHOT.highlights,
    inbox: EMPTY_SNAPSHOT.inbox,
    usage: EMPTY_SNAPSHOT.usage,
    usageLimit: EMPTY_SNAPSHOT.usageLimit,
    turnStats: EMPTY_SNAPSHOT.turnStats,
    recap: EMPTY_SNAPSHOT.recap,
  },
};

function readFixture(): Fixture {
  const raw = host.params.fixture;
  if (typeof raw !== "string") {
    return fallback;
  }
  try {
    return JSON.parse(raw) as Fixture;
  } catch {
    return fallback;
  }
}

function blankEvent(kind: EventRow["kind"]): EventRow {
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
  };
}

function copyEvent(event: EventRow): EventRow {
  return {
    ...event,
    images: event.images.map((image) => ({ ...image })),
    files: event.files.map((file) => ({ ...file })),
  };
}

function filterSessions(sessions: SessionRow[], query: string): SessionRow[] {
  const needle = query.trim().toLowerCase();
  if (!needle) {
    return sessions;
  }
  return sessions.filter((session) =>
    [
      session.title,
      session.model,
      session.status,
      session.id,
      session.cwd,
      session.branch,
    ].some((value) => value.toLowerCase().includes(needle)),
  );
}

function projectName(cwd: string): string {
  const trimmed = cwd.replace(/\/+$/, "");
  const parts = trimmed.split("/");
  return parts[parts.length - 1] || cwd;
}

function cleanTitle(text: string): string {
  const line =
    text
      .split(/\r?\n/)
      .map((value) => value.trim())
      .find((value) => value.length > 0) ?? "New chat";
  return line.slice(0, 60);
}

type ProjectMeta = Omit<ProjectRow, "sessions">;

function retryFromEvents(events: EventRow[], status: string): string | null {
  let end = events.length;
  if (status === "cancelled") {
    end = -1;
    for (let index = events.length - 1; index >= 0; index -= 1) {
      if (events[index].kind === "cancelled") {
        end = index;
        break;
      }
    }
    if (end < 0) {
      return null;
    }
  }
  for (let index = end - 1; index >= 0; index -= 1) {
    if (events[index].kind === "user") {
      return events[index].text;
    }
  }
  return null;
}

function computeRetry(events: EventRow[], status: string): string | null {
  return ["cancelled", "error", "failed"].includes(status)
    ? retryFromEvents(events, status)
    : null;
}

function catalogModelEfforts(
  modelId: string,
  connection: string,
  catalog: Record<string, ModelCatalogEntry>,
  loaded: ModelInfo[],
): string[] {
  const direct = loaded.find((item) => item.id === modelId);
  const entry = catalog[connection];
  const fromCatalog =
    Array.isArray(entry)
      ? entry.find((item) => item.id === modelId)
      : entry && Array.isArray(entry.models)
        ? entry.models.find((item) => item.id === modelId)
        : undefined;
  const info = direct ?? fromCatalog;
  if (Array.isArray(info?.reasoning_efforts)) {
    return info.reasoning_efforts;
  }
  return ["low", "medium", "high"];
}

class FakeWorkbench implements WorkbenchClient {
  current: Snapshot;
  allSessions: SessionRow[];
  projectMeta: Record<string, ProjectMeta>;
  sessionConnections: Record<string, string>;
  sessionReasoningEfforts: Record<string, string | null>;
  currentProjectCwd: string;
  showAllSessions: boolean;
  archivedView: boolean;
  eventsBySession: Record<string, EventRow[]>;
  outputs: Record<string, string>;
  outputChunkSize?: number;
  patches: Record<string, string>;
  patchChunkSize?: number;
  contexts: Record<string, string>;
  contextChunkSize?: number;
  contextFailuresLeft: number;
  holdRun: boolean;
  autoFinish: { delayMs: number; status: string } | null;
  stream: StreamChunk[];
  thinkingStream: { afterMs: number; text: string }[];
  pushTimeline: {
    afterMs: number;
    kind: "thinking" | "assistant" | "event" | "finish";
    text?: string;
    status?: string;
    event?: EventRow;
  }[];
  pushTimelineScheduled = false;
  streamIndex = 0;
  runningSession: string | null;
  revision: number;
  ignoredProjects = new Set<string>();
  directories: Record<string, DirectoryState>;
  modelCatalog: Record<string, ModelCatalogEntry>;
  modelCatalogAfterSave: Record<string, ModelCatalogEntry>;
  applyModelEffortError?: string;
  modelProbes: Record<string, ModelCatalogEntry>;
  modelProbeDefault?: ModelCatalogEntry;
  draftProbeByBase: Record<string, ModelCatalogEntry>;
  probeSeq = 0;
  probeLatest: Record<string, number> = {};
  probeCalls: Array<{ key: string; draft: Record<string, unknown> }> = [];
  actionErrors: Partial<
    Record<
      "trustProject" | "selectProject" | "forgetProject" | "renameSession" | "deleteSession",
      string
    >
  >;
  newSessionEvents: EventRow[];
  sessionMeta: Record<string, SessionMetaFixture>;
  oauthStartError?: string;
  pickedFolder?: string;
  pickedImages?: string[];
  pickedSavePath?: string | null;
  imageFiles: Record<string, Partial<PreparedImage> & { error?: string }>;
  stagedFiles = new Map<
    string,
    { name: string; mime: string; bytes: Uint8Array; dataBase64: string }
  >();
  reverts: Record<string, unknown>;
  rewinds: Record<string, RewindFixture>;
  pendingRewind: {
    sessionId: string;
    checkpointId: string;
    overwriteConfirmed: boolean;
    revertFiles: boolean;
  } | null = null;
  reviewOnLoad?: Snapshot["review"];
  fileListings: Record<string, FileBrowseRow>;
  fileContents: Record<string, FileContentRow>;
  settingsInfo: SettingsInfoRow;
  trashItems: TrashEntryRow[];
  workspaceRows: WorkspaceRow[];
  serviceHealthInfo?: Partial<ServiceHealthRow>;
  lastWorkspaceCleanup: string | null = null;
  lastWorkspaceTransfer: {
    id: string;
    destination: string;
    mode: string;
    confirmMove: boolean;
  } | null = null;
  gitFixture: NonNullable<Fixture["git"]>;
  createPrFixture?: Fixture["createPr"];
  requireEditorLine: boolean;
  stagePathsError?: string;
  commitChunkSize?: number;
  attachments: Record<string, AttachmentInspectRow>;
  terminals: TerminalReadRow[];
  searchableFiles: string[];
  suggestions: Record<string, string>;
  usageHistoryItems: UsageHistoryItemRow[];
  mcpServers: McpServerRow[];
  mcpTools: Record<string, { ok?: boolean; tools?: McpToolRow[]; error?: string }>;
  projectScripts: Record<string, ProjectScriptRow[]>;
  commands: UserCommandRow[];
  holdSuggestions: boolean;
  drafts: Record<string, { seq?: number; text?: string; attachments?: unknown[] }>;
  draftSaveError?: string;
  uiPreferences: Record<string, string | null>;
  preferenceWrites: Array<{ key: string; value: string | null }> = [];
  suggestionRequests: Array<{ sessionId: string; turn: number }> = [];
  suggestionCancels: Array<{ sessionId: string; turn: number }> = [];
  probeTick = signal(0);
  suggestion: Snapshot["suggestion"] = null;
  shellRunning: Snapshot["shellRunning"] = null;
  lastRevertedFiles: string[] = [];
  lastBranchTurn: number | null = null;
  lastRewindRevertFiles: boolean | null = null;
  lastShellCommand: string | null = null;
  lastSuggestRequest: { sessionId: string; turn: number } | null = null;
  lastSavedConnection: { name: string; config: unknown; apiKey: string | null } | null = null;
  lastAdvanced: unknown = null;
  lastSavedSkill: { name: string; text: string; replace: boolean } | null = null;
  lastRemovedSkill: string | null = null;
  lastSavedScripts: Record<string, ProjectScriptRow[]> = {};
  lastSentImages: string[] = [];
  lastSteeredImages: string[] = [];
  shutdownCount = 0;
  subscribes = 0;
  unsubscribes = 0;
  listenerActive = false;
  lifecycle: string[] = [];
  onChange?: () => void;
  private listener?: (message: string) => void;
  private externalPush?: Fixture["externalPush"];
  private externalScheduled = false;

  constructor(fixture: Fixture) {
    this.externalPush = fixture.externalPush;
    this.directories = Object.fromEntries(
      Object.entries(fixture.directories ?? {}).map(([path, value]) => [path, { ...value }]),
    );
    this.projectMeta = {};
    this.sessionConnections = {};
    this.sessionReasoningEfforts = {};
    if (fixture.snapshot.activeId) {
      this.sessionReasoningEfforts[fixture.snapshot.activeId] =
        fixture.snapshot.reasoningEffort ?? null;
    }
    this.showAllSessions = fixture.snapshot.allSessions ?? false;
    this.archivedView = fixture.snapshot.archivedView ?? false;

    const rememberProject = (cwd: string, values: Partial<ProjectMeta> = {}) => {
      if (!cwd) {
        return;
      }
      const existing = this.projectMeta[cwd];
      const directory = this.directories[cwd];
      this.projectMeta[cwd] = {
        cwd,
        name: projectName(cwd),
        root: directory?.root ?? existing?.root ?? cwd,
        branch: directory?.branch ?? existing?.branch ?? "",
        trusted: directory?.trusted ?? existing?.trusted ?? false,
        exists: directory?.exists ?? existing?.exists ?? true,
        ...values,
      };
    };

    for (const project of [
      ...(fixture.snapshot.projects ?? []),
      fixture.snapshot.currentProject,
    ]) {
      if (project?.cwd) {
        rememberProject(project.cwd, {
          name: project.name || projectName(project.cwd),
          root: project.root || project.cwd,
          branch: project.branch ?? "",
          trusted: project.trusted ?? false,
          exists: project.exists ?? true,
        });
      }
    }
    for (const [cwd, directory] of Object.entries(this.directories)) {
      rememberProject(cwd, {
        root: directory.root ?? cwd,
        branch: directory.branch ?? "",
        trusted: directory.trusted ?? false,
        exists: directory.exists ?? true,
      });
    }

    const recentDirs = [...(fixture.snapshot.recentDirs ?? [])];
    const conversationIds = new Set<string>([
      ...(fixture.snapshot.conversations ?? []).map((item) => item.id),
      ...fixture.snapshot.sessions
        .filter((item) => item.noProject)
        .map((item) => item.id),
    ]);
    const fixtureCwd =
      fixture.snapshot.currentProject?.cwd ||
      fixture.snapshot.sessions.find((item) => !conversationIds.has(item.id))?.cwd ||
      recentDirs[0] ||
      "";
    for (const cwd of recentDirs) {
      rememberProject(cwd, fixture.snapshot.currentProject?.cwd === cwd
        ? {
            name: fixture.snapshot.currentProject.name || projectName(cwd),
            root: fixture.snapshot.currentProject.root || cwd,
            branch: fixture.snapshot.currentProject.branch ?? "",
            trusted: fixture.snapshot.trusted,
          }
        : {});
    }

    const fixtureSessions = [...fixture.snapshot.sessions];
    for (const conversation of fixture.snapshot.conversations ?? []) {
      conversationIds.add(conversation.id);
      if (!fixtureSessions.some((item) => item.id === conversation.id)) {
        fixtureSessions.push(conversation);
      }
    }
    this.allSessions = fixtureSessions.map((session) => {
      const meta = fixture.sessionMeta?.[session.id] ?? {};
      const noProject = session.noProject === true || conversationIds.has(session.id);
      const cwd =
        session.cwd ||
        meta.cwd ||
        (noProject ? `/tmp/dot-code/workspaces/${session.id}` : fixtureCwd || "/work/current");
      const existing = this.projectMeta[cwd];
      const branch = noProject
        ? ""
        : session.branch ||
          (meta.cwd ? this.projectMeta[meta.cwd]?.branch : "") ||
          existing?.branch ||
          (fixture.snapshot.currentProject?.cwd === cwd
            ? fixture.snapshot.currentProject.branch
            : "") ||
          "";
      const row: SessionRow = {
        ...session,
        model:
          fixture.snapshot.activeId === session.id &&
          fixture.snapshot.model &&
          fixture.snapshot.model !== "NO MODEL"
            ? fixture.snapshot.model
            : session.model,
        title:
          fixture.snapshot.activeId === session.id &&
          fixture.snapshot.title &&
          fixture.snapshot.title !== "NO SESSION" &&
          fixture.snapshot.title !== "NEW CHAT"
            ? fixture.snapshot.title
            : session.title,
        cwd,
        branch,
        archived: session.archived ?? false,
        noProject,
      };
      if (!noProject) {
        rememberProject(cwd, {
          root: meta.projectRoot || existing?.root || cwd,
          branch,
          trusted: meta.trusted ?? existing?.trusted ?? fixture.snapshot.trusted,
          exists: existing?.exists ?? true,
        });
      }
      this.sessionConnections[session.id] =
        meta.connection ??
        (fixture.snapshot.activeId === session.id ? fixture.snapshot.connection : "");
      return row;
    });
    if (fixtureCwd) {
      const currentMeta = this.projectMeta[fixtureCwd];
      rememberProject(fixtureCwd, {
        name:
          fixture.snapshot.currentProject?.cwd === fixtureCwd
            ? fixture.snapshot.currentProject.name || projectName(fixtureCwd)
            : currentMeta?.name ?? projectName(fixtureCwd),
        root:
          fixture.snapshot.currentProject?.root ||
          fixture.snapshot.projectRoot ||
          currentMeta?.root ||
          fixtureCwd,
        branch:
          fixture.snapshot.currentProject?.branch ||
          currentMeta?.branch ||
          "",
        trusted:
          fixture.snapshot.currentProject?.cwd === fixtureCwd
            ? fixture.snapshot.currentProject.trusted
            : currentMeta?.trusted ?? fixture.snapshot.trusted,
      });
    }
    this.currentProjectCwd = fixtureCwd;
    const fixtureTotal =
      fixture.snapshot.sessions.length +
      (fixture.snapshot.conversations ?? []).filter(
        (item) => !fixture.snapshot.sessions.some((session) => session.id === item.id),
      ).length;
    this.current = {
      ...fallback.snapshot,
      ...fixture.snapshot,
      query: fixture.snapshot.query ?? "",
      totalSessions: fixtureTotal,
      recentDirs,
      profiles: (fixture.snapshot.profiles ?? []).map((profile) => ({ ...profile })),
      models: {
        ...fallback.snapshot.models,
        ...(fixture.snapshot.models ?? {}),
        models: (fixture.snapshot.models?.models ?? []).map((model) => ({ ...model })),
      },
      oauth: {
        ...fallback.snapshot.oauth,
        ...(fixture.snapshot.oauth ?? {}),
      },
    };
    this.eventsBySession = {};
    for (const [id, events] of Object.entries(fixture.eventsBySession ?? {})) {
      this.eventsBySession[id] = events.map(copyEvent);
    }
    if (this.current.activeId) {
      this.eventsBySession[this.current.activeId] = this.current.events.map(copyEvent);
    }
    this.outputs = fixture.outputs ?? {};
    this.outputChunkSize = fixture.outputChunkSize;
    this.patches = fixture.patches ?? {};
    this.patchChunkSize = fixture.patchChunkSize;
    this.contexts = fixture.contexts ?? {};
    this.contextChunkSize = fixture.contextChunkSize;
    this.contextFailuresLeft = fixture.contextFailures ?? 0;
    this.holdRun = fixture.holdRun ?? false;
    this.autoFinish = fixture.autoFinish ?? null;
    this.stream = fixture.stream ?? [];
    this.thinkingStream = fixture.thinkingStream ?? [];
    this.pushTimeline = fixture.pushTimeline ?? [];
    this.revision = fixture.snapshot.revision;
    this.runningSession =
      this.allSessions.find((session) => session.running)?.id ??
      (fixture.snapshot.busy && fixture.snapshot.activeId
        ? fixture.snapshot.activeId
        : null);
    this.modelCatalog = fixture.modelCatalog ?? {};
    this.modelCatalogAfterSave = fixture.modelCatalogAfterSave ?? {};
    this.applyModelEffortError = fixture.applyModelEffortError;
    this.modelProbes = fixture.modelProbes ?? {};
    this.modelProbeDefault = fixture.modelProbeDefault;
    this.draftProbeByBase = fixture.draftProbeByBase ?? {};
    this.actionErrors = fixture.actionErrors ?? {};
    this.newSessionEvents = (fixture.newSessionEvents ?? []).map(copyEvent);
    this.sessionMeta = fixture.sessionMeta ?? {};
    this.oauthStartError = fixture.oauthStartError;
    this.pickedFolder = fixture.pickedFolder;
    this.pickedImages = fixture.pickedImages;
    this.pickedSavePath = fixture.pickedSavePath ?? null;
    this.imageFiles = fixture.images ?? {};
    this.reverts = fixture.reverts ?? {};
    this.rewinds = fixture.rewinds ?? {};
    this.reviewOnLoad = fixture.reviewOnLoad;
    this.fileListings = fixture.fileListings ?? {};
    this.fileContents = fixture.fileContents ?? {};
    this.settingsInfo = {
      ok: true,
      approvalPolicy: fixture.snapshot.approvalPolicy ?? "allow_all",
      progressUpdates: true,
      maxCostUsd: null,
      defaultConnection: null,
      defaultModel: null,
      dataDir: "/tmp/dot-code/data",
      configPath: "/tmp/dot-code/config.json",
      sessionsPath: "/tmp/dot-code/data/sessions",
      trashPath: "/tmp/dot-code/data/trash",
      home: "/tmp/dot-code/data",
      ...fixture.settings,
    };
    this.trashItems = fixture.trash ?? [];
    this.workspaceRows = (fixture.workspaces ?? []).map((item) => ({
      ...item,
      owners: item.owners.map((owner) => ({ ...owner })),
    }));
    this.serviceHealthInfo = fixture.serviceHealth;
    this.gitFixture = fixture.git ?? {};
    this.createPrFixture = fixture.createPr;
    this.requireEditorLine = fixture.requireEditorLine ?? false;
    this.stagePathsError = fixture.stagePathsError;
    this.commitChunkSize = fixture.commitChunkSize;
    this.attachments = fixture.attachments ?? {};
    this.terminals = (fixture.terminals ?? []).map((item) => ({ ...item }));
    this.searchableFiles = fixture.searchFiles ?? [];
    this.suggestions = fixture.suggestions ?? {};
    this.usageHistoryItems = fixture.usageHistory ?? [];
    this.mcpServers = (fixture.mcpServers ?? []).map((item) => ({ ...item }));
    this.mcpTools = { ...(fixture.mcpTools ?? {}) };
    this.projectScripts = Object.fromEntries(
      Object.entries(fixture.projectScripts ?? {}).map(([cwd, items]) => [
        cwd,
        items.map((item) => ({ ...item })),
      ]),
    );
    this.commands = (fixture.commands ?? []).map((item) => ({ ...item }));
    this.holdSuggestions = fixture.holdSuggestions ?? false;
    this.drafts = Object.fromEntries(
      Object.entries(fixture.drafts ?? {}).map(([key, value]) => [key, { ...value }]),
    );
    this.draftSaveError = fixture.draftSaveError;
    this.uiPreferences = { ...(fixture.uiPreferences ?? {}) };
    this.suggestion = fixture.snapshot.suggestion ?? null;
    this.shellRunning = fixture.snapshot.shellRunning ?? null;
    this.publish();
  }

  refresh(): string {
    if (this.pendingRewind) {
      const pending = this.pendingRewind;
      this.pendingRewind = null;
      this.applyPendingRewind(pending);
    }
    return JSON.stringify(this.current);
  }

  subscribe(listener: (message: string) => void): boolean {
    this.subscribes += 1;
    this.listenerActive = true;
    this.lifecycle.push("subscribe");
    this.listener = listener;
    this.notifyPush();
    if (this.pushTimeline.length > 0 && !this.pushTimelineScheduled) {
      this.pushTimelineScheduled = true;
      for (const step of this.pushTimeline) {
        setTimeout(() => this.applyPushTimeline(step), step.afterMs);
      }
    }
    if (this.externalPush && !this.externalScheduled) {
      this.externalScheduled = true;
      const push = this.externalPush;
      setTimeout(() => {
        if (push.sessions) {
          const projects = this.current.projects.map((project) => ({
            ...project,
            sessions: push.sessions!.filter(
              (session) =>
                session.cwd === project.cwd ||
                project.sessions.some((existing) => existing.id === session.id),
            ),
          }));
          this.current = {
            ...this.current,
            sessions: push.sessions,
            totalSessions: push.sessions.length,
            projects,
          };
        }
        if (push.settings) {
          this.settingsInfo = { ...this.settingsInfo, ...push.settings } as SettingsInfoRow;
        }
        if (push.drafts) {
          for (const [key, value] of Object.entries(push.drafts)) {
            const previous = this.drafts[key]?.seq ?? 0;
            const incoming = value.seq ?? 0;
            if (incoming >= previous) {
              this.drafts[key] = { ...value };
            }
          }
        }
        this.notifyPush(push.preferences, push.drafts, push.revision);
      }, push.delayMs ?? 150);
    }
    return true;
  }

  unsubscribe(): boolean {
    this.unsubscribes += 1;
    this.listenerActive = false;
    this.lifecycle.push("unsubscribe");
    this.listener = undefined;
    return true;
  }

  private bumpProbe() {
    this.probeTick.update((value) => value + 1);
  }

  getUiPreferences(): string {
    return JSON.stringify(this.uiPreferences);
  }

  setUiPreference(key: string, value: string | null): string {
    this.preferenceWrites.push({ key, value });
    this.uiPreferences = { ...this.uiPreferences, [key]: value };
    this.bumpProbe();
    return JSON.stringify({ ok: true });
  }

  getDrafts(): string {
    return JSON.stringify(this.drafts);
  }

  setDraft(key: string, text: string, attachmentsJson: string, seq: number): string {
    if (this.draftSaveError) {
      return JSON.stringify({ ok: false, error: this.draftSaveError });
    }
    const previous = this.drafts[key]?.seq ?? 0;
    if (seq <= previous) {
      return JSON.stringify({ ok: true, stale: true, seq: previous });
    }
    let attachments: unknown[] = [];
    try {
      const parsed = JSON.parse(attachmentsJson);
      attachments = Array.isArray(parsed) ? parsed : [];
    } catch {
      return JSON.stringify({ ok: false, error: "invalid draft attachments" });
    }
    this.drafts = { ...this.drafts, [key]: { seq, text, attachments } };
    this.bumpProbe();
    return JSON.stringify({ ok: true, seq });
  }

  notifyPush(
    preferences?: Record<string, string | null>,
    drafts?: Record<string, { seq?: number; text?: string; attachments?: unknown[] }>,
    revision?: number,
  ) {
    if (!this.listener) {
      return;
    }
    let settings: unknown = null;
    try {
      settings = JSON.parse(this.getSettings());
    } catch {
      settings = null;
    }
    this.listener(
      JSON.stringify({
        type: "snapshot",
        revision,
        snapshot:
          revision !== undefined ? { ...this.current, revision } : this.current,
        settings,
        preferences:
          preferences ?? { appearance: null, shortcuts: null, ...this.uiPreferences },
        drafts: drafts ?? this.drafts,
      }),
    );
  }

  select(id: string): boolean {
    const session = this.allSessions.find((item) => item.id === id);
    if (!session) {
      return false;
    }
    const events = this.copyEvents(id);
    const meta = this.sessionMeta[id];
    this.currentProjectCwd = session.noProject ? "" : session.cwd;
    if (meta?.connection) {
      this.sessionConnections[id] = meta.connection;
    }
    this.current = {
      ...this.current,
      activeId: id,
      title: session.title,
      model: session.model,
      events,
      loading: false,
      error: null,
      retryText: computeRetry(events, session.status),
      cwd: session.cwd,
      projectRoot: session.noProject ? "" : this.current.projectRoot,
      trusted: session.noProject ? false : this.current.trusted,
      contextTokens: 0,
      costUsd: null,
      cancelling: this.runningSession === id && this.current.cancelling,
      connection: this.sessionConnections[id] ?? this.current.connection,
      reasoningEffort: this.sessionReasoningEfforts[id] ?? null,
    };
    this.publish();
    return true;
  }

  defaultProfile(): ProfileInfo | null {
    return this.current.profiles.find((item) => item.default) ?? this.current.profiles[0] ?? null;
  }

  rememberDir(cwd: string) {
    if (!cwd) {
      return;
    }
    this.ignoredProjects.delete(cwd);
    if (this.current.recentDirs.includes(cwd)) {
      return;
    }
    this.current = {
      ...this.current,
      recentDirs: [cwd, ...this.current.recentDirs].slice(0, 8),
    };
  }

  updateProject(cwd: string, values: Partial<ProjectMeta>) {
    const directory = this.directories[cwd];
    const existing = this.projectMeta[cwd] ?? {
      cwd,
      name: projectName(cwd),
      root: cwd,
      branch: "",
      trusted: false,
      exists: true,
    };
    this.projectMeta[cwd] = {
      ...existing,
      ...values,
      cwd,
      name: values.name ?? existing.name,
      root: directory?.root ?? values.root ?? existing.root,
      branch: directory?.branch ?? values.branch ?? existing.branch,
      trusted: values.trusted ?? existing.trusted,
      exists: directory?.exists ?? values.exists ?? existing.exists,
    };
  }

  projectRow(cwd: string, sessions: SessionRow[]): ProjectRow {
    const meta = this.projectMeta[cwd];
    const directory = this.directories[cwd];
    return {
      cwd,
      name: meta?.name ?? projectName(cwd),
      root: directory?.root ?? meta?.root ?? cwd,
      branch: directory?.branch ?? meta?.branch ?? "",
      trusted: directory?.trusted ?? meta?.trusted ?? false,
      exists: directory?.exists ?? meta?.exists ?? true,
      sessions,
      archivedCount: this.allSessions.filter(
        (session) => !session.noProject && session.cwd === cwd && session.archived,
      ).length,
    };
  }

  resolveDir(raw: string) {
    const path = raw.trim();
    const configured = this.directories[path];
    const meta = this.projectMeta[path];
    const exists = configured?.exists ?? meta?.exists ?? true;
    const root = configured?.root ?? meta?.root ?? path;
    const rootEntry = this.directories[root];
    const rootMeta = this.projectMeta[root];
    const trusted =
      exists &&
      (configured?.trusted ??
        rootEntry?.trusted ??
        meta?.trusted ??
        rootMeta?.trusted ??
        (this.current.trusted &&
          (this.currentProjectCwd === path || this.current.cwd === path)));
    const branch = configured?.branch ?? meta?.branch ?? "";
    return { exists, cwd: path, root, branch, trusted };
  }

  inspectDir(path: string): string {
    const target = path.trim();
    if (!target) {
      return JSON.stringify({ ok: false, error: "working directory is required" });
    }
    const info = this.resolveDir(target);
    return JSON.stringify({ ok: true, ...info });
  }

  trustProject(path: string): string {
    const target = path.trim();
    if (!target) {
      return JSON.stringify({ ok: false, error: "working directory is required" });
    }
    if (this.actionErrors.trustProject) {
      return JSON.stringify({ ok: false, error: this.actionErrors.trustProject });
    }
    const info = this.resolveDir(target);
    if (!info.exists) {
      return JSON.stringify({
        ok: false,
        error: `working directory not found: ${info.cwd}`,
      });
    }
    this.directories[target] = {
      ...(this.directories[target] ?? {}),
      exists: true,
      root: info.root,
      trusted: true,
      branch: info.branch,
    };
    this.directories[info.cwd] = {
      ...(this.directories[info.cwd] ?? {}),
      exists: true,
      root: info.root,
      trusted: true,
      branch: info.branch,
    };
    for (const [dir, state] of Object.entries(this.directories)) {
      if ((state.root ?? dir) === info.root && state.exists !== false) {
        this.directories[dir] = { ...state, trusted: true, root: info.root };
      }
    }
    this.updateProject(target, { root: info.root, trusted: true, exists: true, branch: info.branch });
    this.updateProject(info.cwd, {
      root: info.root,
      trusted: true,
      exists: true,
      branch: info.branch,
    });
    for (const [cwd, project] of Object.entries(this.projectMeta)) {
      if (project.root === info.root) {
        this.projectMeta[cwd] = { ...project, trusted: true };
      }
    }
    if (
      this.currentProjectCwd === info.cwd ||
      this.current.projectRoot === info.root ||
      this.current.cwd === info.cwd ||
      this.current.cwd === target
    ) {
      this.current = { ...this.current, trusted: true };
    }
    this.publish();
    return JSON.stringify({ ok: true, root: info.root });
  }

  setAllSessions(enabled: boolean): boolean {
    this.showAllSessions = enabled;
    this.publish();
    return true;
  }

  setArchivedView(enabled: boolean): boolean {
    this.archivedView = enabled;
    this.publish();
    return true;
  }

  newChat(cwd: string): boolean {
    const target = cwd.trim();
    if (!target) {
      this.currentProjectCwd = "";
      this.archivedView = false;
      const profile = this.defaultProfile();
      this.current = {
        ...this.current,
        activeId: null,
        title: "NEW CHAT",
        model: profile?.model || this.current.model,
        connection: profile?.name ?? this.current.connection,
        events: [],
        retryText: null,
        cwd: "",
        projectRoot: "",
        trusted: false,
        contextTokens: 0,
        costUsd: null,
        loading: false,
        cancelling: this.runningSession !== null ? this.current.cancelling : false,
        error: null,
      };
      this.publish();
      return true;
    }
    const info = this.resolveDir(target);
    if (!info.exists) {
      return false;
    }
    this.directories[info.cwd] = {
      ...(this.directories[info.cwd] ?? {}),
      exists: true,
      root: info.root,
      trusted: info.trusted,
      branch: info.branch,
    };
    this.updateProject(info.cwd, {
      root: info.root,
      branch: info.branch,
      trusted: info.trusted,
      exists: true,
    });
    this.rememberDir(info.cwd);
    this.currentProjectCwd = info.cwd;
    this.archivedView = false;
    const profile = this.defaultProfile();
    this.current = {
      ...this.current,
      activeId: null,
      title: "NEW CHAT",
      model: profile?.model || this.current.model,
      connection: profile?.name ?? this.current.connection,
      events: [],
      retryText: null,
      cwd: info.cwd,
      projectRoot: info.root,
      trusted: info.trusted,
      contextTokens: 0,
      costUsd: null,
      loading: false,
      cancelling: this.runningSession !== null ? this.current.cancelling : false,
      error: null,
    };
    this.publish();
    return true;
  }

  addProject(path: string): string {
    const target = path.trim();
    if (!target) {
      return JSON.stringify({ ok: false, error: "project directory is required" });
    }
    const info = this.resolveDir(target);
    if (!info.exists) {
      return JSON.stringify({
        ok: false,
        error: `working directory not found: ${info.cwd}`,
      });
    }
    this.directories[info.cwd] = {
      ...(this.directories[info.cwd] ?? {}),
      exists: true,
      root: info.root,
      trusted: info.trusted,
      branch: info.branch,
    };
    this.updateProject(info.cwd, {
      root: info.root,
      branch: info.branch,
      trusted: info.trusted,
      exists: true,
    });
    this.rememberDir(info.cwd);
    this.currentProjectCwd = info.cwd;
    this.archivedView = false;
    const next = this.allSessions.find(
      (session) => session.cwd === info.cwd && !session.archived,
    );
    if (next) {
      this.current = {
        ...this.current,
        activeId: next.id,
        title: next.title,
        model: next.model,
        events: this.copyEvents(next.id),
        retryText: computeRetry(this.copyEvents(next.id), next.status),
        cwd: info.cwd,
        projectRoot: info.root,
        trusted: info.trusted,
        connection: this.sessionConnections[next.id] ?? this.current.connection,
        contextTokens: 0,
        costUsd: null,
      };
    } else {
      const profile = this.defaultProfile();
      this.current = {
        ...this.current,
        activeId: null,
        title: "NEW CHAT",
        model: profile?.model || this.current.model,
        connection: profile?.name ?? this.current.connection,
        events: [],
        retryText: null,
        cwd: info.cwd,
        projectRoot: info.root,
        trusted: info.trusted,
        contextTokens: 0,
        costUsd: null,
        loading: false,
        error: null,
      };
    }
    this.publish();
    return JSON.stringify({ ok: true, cwd: info.cwd });
  }

  selectProject(cwd: string): string {
    const target = cwd.trim();
    if (!target) {
      return JSON.stringify({ ok: false, error: "project directory is required" });
    }
    if (this.actionErrors.selectProject) {
      return JSON.stringify({ ok: false, error: this.actionErrors.selectProject });
    }
    const info = this.resolveDir(target);
    if (!info.exists) {
      return JSON.stringify({
        ok: false,
        error: `working directory not found: ${info.cwd}`,
      });
    }
    this.directories[info.cwd] = {
      ...(this.directories[info.cwd] ?? {}),
      exists: true,
      root: info.root,
      trusted: info.trusted,
      branch: info.branch,
    };
    this.updateProject(info.cwd, {
      root: info.root,
      branch: info.branch,
      trusted: info.trusted,
      exists: true,
    });
    this.currentProjectCwd = info.cwd;
    this.showAllSessions = false;
    const active = this.allSessions.find((session) => session.id === this.current.activeId);
    if (!active || active.cwd !== info.cwd) {
      const next = this.allSessions.find(
        (session) => session.cwd === info.cwd && session.archived === this.archivedView,
      );
      if (next) {
        const events = this.copyEvents(next.id);
        this.current = {
          ...this.current,
          activeId: next.id,
          title: next.title,
          model: next.model,
          events,
          retryText: computeRetry(events, next.status),
          cwd: info.cwd,
          connection: this.sessionConnections[next.id] ?? this.current.connection,
          contextTokens: 0,
          costUsd: null,
          error: null,
          cancelling: this.runningSession === next.id && this.current.cancelling,
        };
      } else {
        const profile = this.defaultProfile();
        this.current = {
          ...this.current,
          activeId: null,
          title: "NEW CHAT",
          model: profile?.model || this.current.model,
          connection: this.current.connection || profile?.name || "",
          events: [],
          retryText: null,
          cwd: info.cwd,
          contextTokens: 0,
          costUsd: null,
          error: null,
          cancelling: false,
        };
      }
    } else {
      this.current = { ...this.current, cwd: info.cwd, error: null };
    }
    this.publish();
    return JSON.stringify({ ok: true, cwd: info.cwd, branch: info.branch });
  }

  forgetProject(cwd: string): string {
    const target = cwd.trim();
    if (!target) {
      return JSON.stringify({ ok: false, error: "project directory is required" });
    }
    if (this.actionErrors.forgetProject) {
      return JSON.stringify({ ok: false, error: this.actionErrors.forgetProject });
    }
    const info = this.resolveDir(target);
    const missing = !info.exists;
    const key = info.exists ? info.cwd : target;
    if (missing) {
      this.ignoredProjects.add(key);
      this.ignoredProjects.add(target);
    }
    this.current = {
      ...this.current,
      recentDirs: this.current.recentDirs.filter(
        (dir) => dir !== key && dir !== target,
      ),
    };
    if (this.currentProjectCwd === key) {
      const hasSessions = this.allSessions.some((session) => session.cwd === key);
      if (!hasSessions || missing) {
        const active = this.allSessions.find(
          (session) => session.id === this.current.activeId && !session.noProject,
        );
        const replacement =
          (active && active.cwd !== key ? active.cwd : "") ||
          this.current.recentDirs.find((dir) => this.resolveDir(dir).exists) ||
          this.allSessions.find(
            (session) => !session.noProject && !session.archived && session.cwd !== key,
          )?.cwd ||
          this.allSessions.find((session) => !session.noProject && session.cwd !== key)?.cwd ||
          "";
        this.currentProjectCwd = replacement;
      }
    }
    this.publish();
    return JSON.stringify({ ok: true, cwd: this.currentProjectCwd });
  }

  chooseFolder(_initial: string): string {
    if (this.pickedFolder) {
      return JSON.stringify({ ok: true, cwd: this.pickedFolder });
    }
    return JSON.stringify({ ok: true, cancelled: true });
  }

  chooseImages(_initial: string): string {
    if (!this.pickedImages || this.pickedImages.length === 0) {
      return JSON.stringify({ ok: true, cancelled: true });
    }
    return JSON.stringify({ ok: true, paths: [...this.pickedImages] });
  }

  chooseSavePath(
    _fileName: string,
    _title: string,
    _buttonLabel: string,
    _initial: string,
  ): string {
    if (!this.pickedSavePath) {
      return JSON.stringify({ ok: true, cancelled: true });
    }
    return JSON.stringify({ ok: true, path: this.pickedSavePath });
  }

  saveFileAs(root: "work" | "session", path: string, destination: string): string {
    const source = this.fileContents[`${root}:${path}`];
    if (!source) {
      return JSON.stringify({ ok: false, error: "file not available" });
    }
    return JSON.stringify({
      ok: true,
      message: `Saved a copy to ${destination}`,
      path: destination,
    });
  }

  promoteWorkspace(
    _sessionId: string,
    destination: string,
    moveFiles: boolean,
  ): string {
    this.rememberDir(destination);
    this.current = {
      ...this.current,
      recentDirs: [
        destination,
        ...this.current.recentDirs.filter((dir) => dir !== destination),
      ].slice(0, 8),
      projectCatalog: [
        ...this.current.projectCatalog.filter(
          (project) => project.cwd !== destination,
        ),
        {
          cwd: destination,
          name: destination.split("/").filter(Boolean).pop() ?? destination,
          root: destination,
          branch: "",
          trusted: false,
          exists: true,
          sessions: [],
        },
      ],
    };
    this.publish();
    return JSON.stringify({
      ok: true,
      path: destination,
      originalKept: !moveFiles,
    });
  }

  inspectImage(path: string): string {
    const trimmed = path.trim();
    if (!trimmed) {
      return JSON.stringify({ ok: false, error: "Image path is required." });
    }
    const name = trimmed.split("/").filter(Boolean).pop() ?? "image";
    const staged = this.stagedFiles.get(normalizeAttachmentPath(trimmed));
    if (staged && staged.mime.startsWith("image/")) {
      const image: PreparedImage = {
        name: staged.name,
        path: trimmed,
        mime: staged.mime,
        bytes: staged.bytes.byteLength,
        originalBytes: staged.bytes.byteLength,
        width: 64,
        height: 48,
        resized: false,
        dataUrl: `data:${staged.mime};base64,${staged.dataBase64}`,
      };
      return JSON.stringify({ ok: true, image });
    }
    const override = this.imageFiles[trimmed] ?? this.imageFiles[name];
    if (override?.error) {
      return JSON.stringify({ ok: false, error: override.error });
    }
    const lower = name.toLowerCase();
    const extension = IMAGE_FILE_EXTENSION.exec(lower)?.[1];
    if (!extension && !override) {
      return JSON.stringify({
        ok: false,
        error: `${name}: not a supported PNG, JPEG, GIF, or WEBP image`,
      });
    }
    const mime =
      override?.mime ??
      (extension === "jpg" || extension === "jpeg"
        ? "image/jpeg"
        : extension === "gif"
          ? "image/gif"
          : extension === "webp"
            ? "image/webp"
            : "image/png");
    const bytes = override?.bytes ?? 2048;
    const dataUrl =
      override && "dataUrl" in override
        ? override.dataUrl ?? null
        : extension
          ? TINY_PNG_DATA_URL
          : null;
    const image: PreparedImage = {
      name: override?.name ?? name,
      path: override?.path ?? (trimmed.startsWith("/") ? trimmed : `/work/current/${trimmed}`),
      mime,
      bytes,
      originalBytes: override?.originalBytes ?? bytes,
      width: override?.width ?? 64,
      height: override?.height ?? 48,
      resized: override?.resized ?? false,
      dataUrl,
    };
    return JSON.stringify({ ok: true, image });
  }

  createSessionForSend(text: string): string | null {
    const target = this.currentProjectCwd;
    let cwd = "";
    let root = "";
    let branch = "";
    let trusted = false;
    let projectInfo: {
      exists: boolean;
      cwd: string;
      root: string;
      branch: string;
      trusted: boolean;
    } | null = null;
    if (target) {
      const info = this.resolveDir(target);
      if (!info.exists) {
        return null;
      }
      projectInfo = info;
      cwd = info.cwd;
      root = info.root;
      branch = info.branch;
      trusted = info.trusted;
    }
    let index = 1;
    while (this.allSessions.some((item) => item.id === `session-new-${index}`)) {
      index += 1;
    }
    const id = `session-new-${index}`;
    const noProject = !projectInfo;
    if (noProject) {
      cwd = `/tmp/dot-code/workspaces/${id}`;
    }
    const profile = this.defaultProfile();
    const model =
      this.current.model && this.current.model !== "NO MODEL"
        ? this.current.model
        : profile?.model || "test-model";
    const row: SessionRow = {
      id,
      title: cleanTitle(text),
      model,
      status: "idle",
      updatedAt: "now",
      running: false,
      cwd,
      branch,
      archived: false,
      noProject,
    };
    const events = this.newSessionEvents.map(copyEvent);
    this.allSessions = [row, ...this.allSessions];
    this.eventsBySession[id] = events;
    this.sessionConnections[id] = profile?.name ?? this.current.connection;
    if (projectInfo) {
      this.directories[projectInfo.cwd] = {
        ...(this.directories[projectInfo.cwd] ?? {}),
        exists: true,
        root: projectInfo.root,
        trusted: projectInfo.trusted,
        branch: projectInfo.branch,
      };
      this.updateProject(projectInfo.cwd, {
        root: projectInfo.root,
        branch: projectInfo.branch,
        trusted: projectInfo.trusted,
        exists: true,
      });
      this.rememberDir(projectInfo.cwd);
    }
    this.current = {
      ...this.current,
      activeId: id,
      title: row.title,
      model,
      events,
      cwd,
      projectRoot: root,
      trusted,
      connection: this.sessionConnections[id] ?? this.current.connection,
      retryText: computeRetry(events, row.status),
      contextTokens: 0,
      costUsd: null,
      loading: false,
      error: null,
    };
    return id;
  }

  loadModels(connection: string): boolean {
    const name = connection.trim();
    if (!name) {
      return false;
    }
    const entry = this.modelCatalog[name];
    const profile = this.current.profiles.find((item) => item.name === name);
    const withoutProbe = (): Record<string, ModelProbe> => {
      const next = { ...this.current.modelProbes };
      delete next[name];
      return next;
    };
    const finish = (models: ModelInfo[], error: string | null) => {
      this.current = {
        ...this.current,
        modelProbes: withoutProbe(),
        models: {
          connection: name,
          loading: false,
          models: models.map((model) => ({ ...model })),
          error,
        },
      };
      this.publish();
    };
    if (entry && !Array.isArray(entry)) {
      if (typeof entry.delayMs === "number" && entry.delayMs > 0) {
        this.current = {
          ...this.current,
          modelProbes: withoutProbe(),
          models: { connection: name, loading: true, models: [], error: null },
        };
        this.publish();
        setTimeout(() => {
          finish(Array.isArray(entry.models) ? entry.models : [], entry.error ?? null);
        }, entry.delayMs);
        return true;
      }
      finish(Array.isArray(entry.models) ? entry.models : [], entry.error ?? null);
      return true;
    }
    const models = entry ?? (profile ? [{ id: profile.model }] : []);
    finish(models, profile || entry ? null : `unknown connection: ${name}`);
    return true;
  }

  loadConnectionModels(connection: string): boolean {
    const name = connection.trim();
    if (!name) {
      return false;
    }
    const entry = this.modelCatalog[name];
    const profile = this.current.profiles.find((item) => item.name === name);
    const finish = (models: ModelInfo[], error: string | null) => {
      this.current = {
        ...this.current,
        modelCatalogs: {
          ...this.current.modelCatalogs,
          [name]: {
            connection: name,
            loading: false,
            models: models.map((model) => ({ ...model })),
            error,
          },
        },
      };
      this.publish();
    };
    if (entry && !Array.isArray(entry)) {
      if (typeof entry.delayMs === "number" && entry.delayMs > 0) {
        this.current = {
          ...this.current,
          modelCatalogs: {
            ...this.current.modelCatalogs,
            [name]: { connection: name, loading: true, models: [], error: null },
          },
        };
        this.publish();
        setTimeout(() => {
          finish(Array.isArray(entry.models) ? entry.models : [], entry.error ?? null);
        }, entry.delayMs);
        return true;
      }
      finish(Array.isArray(entry.models) ? entry.models : [], entry.error ?? null);
      return true;
    }
    const models = entry ?? (profile ? [{ id: profile.model }] : []);
    finish(models, profile || entry ? null : `unknown connection: ${name}`);
    return true;
  }

  probeModels(key: string, draftJson: string): string {
    const trimmedKey = key.trim();
    if (!trimmedKey) {
      return "0";
    }
    let draft: Record<string, unknown>;
    try {
      draft = JSON.parse(draftJson) as Record<string, unknown>;
    } catch {
      return "0";
    }
    this.probeCalls.push({ key: trimmedKey, draft });
    const request = ++this.probeSeq;
    this.probeLatest[trimmedKey] = request;
    const base = typeof draft.apiBase === "string" ? draft.apiBase.trim() : "";
    const entry =
      this.draftProbeByBase[base] ??
      this.modelProbes[trimmedKey] ??
      this.modelProbeDefault;
    const resolved = (() => {
      if (!entry) {
        return { models: [] as ModelInfo[], error: null as string | null, delayMs: 0 };
      }
      if (Array.isArray(entry)) {
        return { models: entry, error: null as string | null, delayMs: 0 };
      }
      return {
        models: Array.isArray(entry.models) ? entry.models : [],
        error: entry.error ?? null,
        delayMs: entry.delayMs ?? 0,
      };
    })();
    const loading = {
      key: trimmedKey,
      request,
      loading: true,
      models: [],
      error: null,
    };
    this.current = {
      ...this.current,
      modelProbes: { ...this.current.modelProbes, [trimmedKey]: loading },
    };
    this.publish();
    const finish = () => {
      if (this.probeLatest[trimmedKey] !== request) {
        return;
      }
      this.current = {
        ...this.current,
        modelProbes: {
          ...this.current.modelProbes,
          [trimmedKey]: {
            key: trimmedKey,
            request,
            loading: false,
            models: resolved.models.map((model) => ({ ...model })),
            error: resolved.error,
          },
        },
      };
      this.publish();
    };
    if (resolved.delayMs > 0) {
      setTimeout(finish, resolved.delayMs);
    } else {
      finish();
    }
    return String(request);
  }

  saveApiKey(service: string, key: string): string {
    const trimmed = key.trim();
    if (!trimmed) {
      return JSON.stringify({ ok: false, error: "API key is empty" });
    }
    const index = this.current.profiles.findIndex((item) => item.name === service);
    if (index < 0) {
      return JSON.stringify({ ok: false, error: `unknown connection or profile: ${service}` });
    }
    const profile = this.current.profiles[index];
    if (profile.oauth) {
      return JSON.stringify({
        ok: false,
        error: `${service} uses OAuth; sign in instead of saving an API key`,
      });
    }
    const envName = profile.apiKeyEnv ?? `${service.toUpperCase()}_API_KEY`;
    const updated: ProfileInfo = {
      ...profile,
      saved: true,
      credential: `saved ${envName}`,
      credentialKind: "saved",
      credentialReady: true,
      guidance: null,
    };
    const profiles = this.current.profiles.map((item, itemIndex) =>
      itemIndex === index ? updated : item,
    );
    this.current = { ...this.current, profiles };
    this.publish();
    return JSON.stringify({
      ok: true,
      message: `Saved API key for ${service} (${envName}).`,
    });
  }

  selectModel(connection: string, model: string): string {
    const running = this.runningSession !== null || this.current.running;
    const activeId = this.current.activeId;
    if (!activeId) {
      return JSON.stringify({
        ok: false,
        error: "select a session before choosing a model",
      });
    }
    const trimmed = model.trim();
    if (!trimmed) {
      return JSON.stringify({ ok: false, error: "model is empty" });
    }
    if (!this.current.profiles.some((item) => item.name === connection)) {
      return JSON.stringify({
        ok: false,
        error: `unknown connection: ${connection}`,
      });
    }
    const loaded =
      this.current.models.connection === connection ? this.current.models.models : [];
    const supported = catalogModelEfforts(
      trimmed,
      connection,
      this.modelCatalog,
      loaded,
    );
    const previous =
      this.current.pending?.reasoningEffort ??
      this.sessionReasoningEfforts[activeId] ??
      this.current.reasoningEffort;
    const nextEffort = previous === null ? null : clampEffort(previous, supported);
    if (running) {
      this.current = {
        ...this.current,
        connection,
        model: trimmed,
        reasoningEffort: nextEffort,
        reasoningEfforts: supported,
        pending: {
          connection,
          model: trimmed,
          reasoningEffort: nextEffort,
        },
      };
      this.publish();
      return JSON.stringify({
        ok: true,
        pending: true,
        model: trimmed,
        connection,
        reasoningEffort: nextEffort,
        previousEffort: previous,
        message: `Model set to ${trimmed} for the next message on ${connection}.`,
      });
    }
    this.sessionReasoningEfforts[activeId] = nextEffort;
    this.sessionConnections[activeId] = connection;
    this.setSession(activeId, { model: trimmed });
    this.current = {
      ...this.current,
      connection,
      model: trimmed,
      reasoningEffort: nextEffort,
      reasoningEfforts: supported,
      pending: null,
    };
    this.publish();
    return JSON.stringify({
      ok: true,
      message: `Model set to ${trimmed} for this session on ${connection}.`,
      model: trimmed,
      connection,
      reasoningEffort: nextEffort,
      previousEffort: previous,
    });
  }

  applyModelEffort(
    connection: string,
    model: string,
    effort: string | null,
    clampPrevious: boolean,
  ): string {
    const conn = connection.trim();
    const trimmed = model.trim();
    if (this.applyModelEffortError) {
      return JSON.stringify({ ok: false, error: this.applyModelEffortError });
    }
    if (!conn) {
      return JSON.stringify({ ok: false, error: "connection name is required" });
    }
    if (!trimmed) {
      return JSON.stringify({ ok: false, error: "model is empty" });
    }
    const profile = this.current.profiles.find((item) => item.name === conn);
    if (!profile) {
      return JSON.stringify({
        ok: false,
        error: `unknown connection: ${conn}`,
      });
    }
    const loaded =
      this.current.models.connection === conn ? this.current.models.models : [];
    const supported = catalogModelEfforts(
      trimmed,
      conn,
      this.modelCatalog,
      loaded,
    );
    const running = this.runningSession !== null || this.current.running;
    const activeId = this.current.activeId;
    const previous =
      activeId !== null
        ? (this.current.pending?.reasoningEffort ??
          this.sessionReasoningEfforts[activeId] ??
          null)
        : (profile.reasoningEffort ?? this.current.reasoningEffort ?? null);
    const base =
      activeId !== null
        ? (this.current.pending?.reasoningEffort ??
          this.sessionReasoningEfforts[activeId] ??
          profile.reasoningEffort ??
          null)
        : (profile.reasoningEffort ?? null);
    let next: string | null;
    if (clampPrevious) {
      next = base === null ? null : clampEffort(base, supported);
    } else {
      if (effort !== null && !supported.includes(effort)) {
        return JSON.stringify({
          ok: false,
          error: `reasoning effort ${effort} is not supported by model ${trimmed}; supported: ${supported.length > 0 ? supported.join(", ") : "none"}`,
        });
      }
      next = effort;
    }
    const previousModel = activeId !== null ? this.current.model : profile.model;
    const previousConnection = activeId !== null ? this.current.connection : profile.name;
    const clamped = clampPrevious && previous !== null && next !== previous;
    if (activeId !== null && running) {
      this.current = {
        ...this.current,
        connection: conn,
        model: trimmed,
        reasoningEffort: next,
        reasoningEfforts: supported,
        pending: {
          connection: conn,
          model: trimmed,
          reasoningEffort: next,
        },
      };
      this.publish();
      return JSON.stringify({
        ok: true,
        pending: true,
        message: `Model set to ${trimmed} for the next message on ${conn}.`,
        model: trimmed,
        connection: conn,
        reasoningEffort: next,
        previousEffort: previous,
        previousModel,
        previousConnection,
        clamped,
      });
    }
    if (activeId !== null) {
      this.sessionConnections[activeId] = conn;
      this.sessionReasoningEfforts[activeId] = next;
      this.setSession(activeId, { model: trimmed });
      this.current = {
        ...this.current,
        connection: conn,
        model: trimmed,
        reasoningEffort: next,
        reasoningEfforts: supported,
        pending: null,
      };
      this.publish();
      return JSON.stringify({
        ok: true,
        message: `Model set to ${trimmed} for this session on ${conn}.`,
        model: trimmed,
        connection: conn,
        reasoningEffort: next,
        previousEffort: previous,
        previousModel,
        previousConnection,
        clamped,
      });
    }
    this.current = {
      ...this.current,
      connection: conn,
      model: trimmed,
      reasoningEffort: next,
      reasoningEfforts: supported,
      profiles: this.current.profiles.map((item) =>
        item.name === conn
          ? {
              ...item,
              default: true,
              model: trimmed,
              reasoningEffort: next,
            }
          : { ...item, default: false },
      ),
      pending: null,
    };
    this.publish();
    return JSON.stringify({
      ok: true,
      message: `Default model set to ${trimmed} for new sessions on ${conn}.`,
      model: trimmed,
      connection: conn,
      reasoningEffort: next,
      previousEffort: previous,
      previousModel,
      previousConnection,
      clamped,
    });
  }

  setDefaultConnection(connection: string): string {
    const profile = this.current.profiles.find((item) => item.name === connection);
    if (!profile) {
      return JSON.stringify({
        ok: false,
        error: `unknown connection: ${connection}`,
      });
    }
    const profiles = this.current.profiles.map((item) => ({
      ...item,
      default: item.name === connection,
    }));
    this.current = {
      ...this.current,
      profiles,
      ...(this.current.activeId === null
        ? { connection, model: profile.model || this.current.model }
        : {}),
    };
    this.publish();
    return JSON.stringify({
      ok: true,
      message: `Default connection set to ${connection}.`,
    });
  }

  setDefaultModel(connection: string, model: string): string {
    const trimmedModel = model.trim();
    if (!trimmedModel) {
      return JSON.stringify({ ok: false, error: "model is empty" });
    }
    const existing = this.current.profiles.find((item) => item.name === connection);
    if (!existing) {
      return JSON.stringify({
        ok: false,
        error: `unknown connection: ${connection}`,
      });
    }
    this.current = {
      ...this.current,
      profiles: this.current.profiles.map((profile) =>
        profile.name === connection ? { ...profile, model: trimmedModel } : profile,
      ),
    };
    this.publish();
    return JSON.stringify({
      ok: true,
      message: `Default model set to ${trimmedModel} for new sessions on ${connection}.`,
    });
  }

  saveCustomConnection(name: string, apiBase: string, apiKeyEnv: string): string {
    const trimmedName = name.trim();
    const trimmedBase = apiBase.trim();
    const trimmedEnv = apiKeyEnv.trim();
    if (!trimmedName) {
      return JSON.stringify({ ok: false, error: "connection name is required" });
    }
    if (!/^[A-Za-z0-9_-]+$/.test(trimmedName)) {
      return JSON.stringify({
        ok: false,
        error: "connection name may contain only letters, digits, '-' and '_'",
      });
    }
    if (this.current.profiles.some((item) => item.name === trimmedName)) {
      return JSON.stringify({
        ok: false,
        error: `connection ${trimmedName} already exists`,
      });
    }
    if (!/^https?:\/\/\S+/i.test(trimmedBase)) {
      return JSON.stringify({
        ok: false,
        error: "base URL must be a valid http:// or https:// URL",
      });
    }
    if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(trimmedEnv)) {
      return JSON.stringify({
        ok: false,
        error:
          "API key environment variable may contain only ASCII letters, digits, and '_' and cannot start with a digit",
      });
    }
    const created: ProfileInfo = {
      name: trimmedName,
      label: trimmedName,
      builtIn: false,
      saved: true,
      default: false,
      provider: "openai-chat",
      apiBase: trimmedBase,
      model: "",
      defaultModel: null,
      apiKeyEnv: trimmedEnv,
      credential: `missing ${trimmedEnv}`,
      credentialKind: "missing",
      credentialReady: false,
      oauth: false,
      oauthAccount: null,
      oauthExpiresAt: null,
      guidance: `Missing ${trimmedEnv}. Export ${trimmedEnv} in your shell or save an API key for ${trimmedName}.`,
    };
    this.current = {
      ...this.current,
      profiles: [...this.current.profiles, created],
    };
    this.publish();
    return JSON.stringify({
      ok: true,
      message: `Added custom connection ${trimmedName} (openai-chat, ${trimmedEnv}).`,
    });
  }

  signOut(service: string): string {
    const existing = this.current.profiles.find((item) => item.name === service);
    if (!existing) {
      return JSON.stringify({
        ok: true,
        message: `No saved credentials found for ${service}.`,
      });
    }
    const envName =
      existing.apiKeyEnv ?? `${service.toUpperCase().replace(/[^A-Z0-9]/g, "_")}_API_KEY`;
    const updated: ProfileInfo = existing.oauth
      ? {
          ...existing,
          oauthAccount: null,
          oauthExpiresAt: null,
          credential: `oauth (${service}, missing)`,
          credentialKind: "missing",
          credentialReady: false,
          guidance: "Sign in with ChatGPT to connect an OpenAI account.",
        }
      : {
          ...existing,
          credential: `missing ${envName}`,
          credentialKind: "missing",
          credentialReady: false,
          guidance: `Missing ${envName}. Export ${envName} in your shell or save an API key for ${service}.`,
        };
    const profiles = this.current.profiles.map((item) =>
      item.name === service ? updated : item,
    );
    const models =
      this.current.models.connection === service
        ? { connection: "", loading: false, models: [], error: null }
        : this.current.models;
    this.current = {
      ...this.current,
      profiles,
      models,
    };
    this.publish();
    return JSON.stringify({
      ok: true,
      message: `Removed saved credentials for ${service}.`,
    });
  }

  startOauth(noBrowser: boolean): boolean {
    if (this.current.oauth.pending) {
      return false;
    }
    if (this.oauthStartError) {
      this.current = {
        ...this.current,
        oauth: {
          pending: false,
          url: null,
          message: null,
          error: this.oauthStartError,
        },
      };
      this.publish();
      return false;
    }
    const url = "https://auth.example.test/api/accounts/authorize?client_id=offline";
    this.current = {
      ...this.current,
      oauth: {
        pending: true,
        url,
        message: noBrowser ? `Open this URL to sign in with ChatGPT:\n${url}` : "Opening browser...",
        error: null,
      },
    };
    this.publish();
    return true;
  }

  resolveApproval(
    sessionId: string,
    requestId: string,
    optionId: string,
    note: string | null,
  ): string {
    if (this.current.activeId !== sessionId) {
      return JSON.stringify({ ok: false, error: "session is not active" });
    }
    const approval = this.current.approvals.find(
      (item) => item.request.id === requestId && item.resolution === null,
    );
    if (!approval) {
      return JSON.stringify({ ok: false, error: "approval is no longer pending" });
    }
    const option = approval.request.options.find((item) => item.id === optionId);
    if (!option) {
      return JSON.stringify({ ok: false, error: "approval option is unavailable" });
    }
    const outcome =
      option.action === "allow_once"
        ? "allowed_once"
        : option.action === "allow_session"
          ? "allowed_session"
          : option.action === "allow_always"
            ? "allowed_always"
            : "denied";
    this.current = {
      ...this.current,
      approvals: this.current.approvals.map((item) =>
        item.request.id === requestId
          ? {
              ...item,
              resolution: {
                outcome,
                optionId,
                note: note && note.trim().length > 0 ? note : null,
              },
            }
          : item,
      ),
    };
    this.publish();
    return JSON.stringify({ ok: true });
  }

  resolveQuestion(sessionId: string, responseJson: string): string {
    if (this.current.activeId !== sessionId) {
      return JSON.stringify({ ok: false, error: "session is not active" });
    }
    let parsed: {
      requestId?: string;
      outcome?: "answered" | "skipped" | "cancelled";
      answers?: {
        questionId: string;
        selected?: string[];
        text?: string | null;
        boolean?: boolean | null;
        other?: string | null;
        skipped?: boolean;
      }[];
    };
    try {
      parsed = JSON.parse(responseJson);
    } catch {
      return JSON.stringify({ ok: false, error: "invalid question response" });
    }
    if (!parsed.requestId || !parsed.outcome) {
      return JSON.stringify({ ok: false, error: "question response is incomplete" });
    }
    const pending = this.current.questions.find(
      (item) =>
        item.request.id === parsed.requestId && item.response === null,
    );
    if (!pending) {
      return JSON.stringify({ ok: false, error: "question is no longer pending" });
    }
    this.current = {
      ...this.current,
      questions: this.current.questions.map((item) =>
        item.request.id === parsed.requestId
          ? {
              ...item,
              response: {
                outcome: parsed.outcome!,
                answers: (parsed.answers ?? []).map((answer) => ({
                  questionId: answer.questionId,
                  selected: answer.selected ?? [],
                  text: answer.text ?? null,
                  boolean: answer.boolean ?? null,
                  other: answer.other ?? null,
                  skipped: answer.skipped ?? false,
                })),
              },
            }
          : item,
      ),
    };
    this.publish();
    return JSON.stringify({ ok: true });
  }

  previewRevert(sessionId: string, step: number): string {
    const preview = this.reverts[`${sessionId}:${step}`];
    if (preview === undefined) {
      return JSON.stringify({
        ok: false,
        error: `step ${step} has no recorded changes`,
      });
    }
    return JSON.stringify({ ok: true, preview });
  }

  revertStep(_sessionId: string, _step: number): string {
    return JSON.stringify({ ok: true });
  }

  previewRewindToCheckpoint(sessionId: string, checkpointId: string): string {
    const entry = this.rewinds[`${sessionId}:${checkpointId}`];
    if (!entry) {
      return JSON.stringify({
        ok: false,
        error: `checkpoint ${checkpointId} has no preview`,
        code: "checkpoint_not_found",
      });
    }
    if (entry.previewError) {
      return JSON.stringify({
        ok: false,
        error: entry.previewError,
        code: entry.previewCode ?? "checkpoint_not_found",
        details: entry.previewDetails,
      });
    }
    const checkpoint = this.current.checkpoints.find(
      (item) => item.id === checkpointId,
    );
    if (!checkpoint) {
      return JSON.stringify({
        ok: false,
        error: `checkpoint ${checkpointId} is not in the active snapshot`,
        code: "checkpoint_not_found",
      });
    }
    return JSON.stringify({
      ok: true,
      preview: {
        sessionId,
        checkpointId,
        turn: checkpoint.turn,
        checkpointIds: [checkpointId],
        stepIds: [],
        files: [],
        canRewind: true,
        overwriteCount: 0,
        reason: null,
        contextAvailable: true,
        ...(entry.preview ?? {}),
      },
    });
  }

  createSession(cwd: string): string {
    const target = cwd.trim();
    let info: {
      exists: boolean;
      cwd: string;
      root: string;
      branch: string;
      trusted: boolean;
    } | null = null;
    if (target) {
      const resolved = this.resolveDir(target);
      if (!resolved.exists) {
        return JSON.stringify({ ok: false, error: "project does not exist" });
      }
      info = resolved;
    }
    let index = 1;
    while (this.allSessions.some((item) => item.id === `session-new-${index}`)) {
      index += 1;
    }
    const id = `session-new-${index}`;
    const noProject = !info;
    const sessionCwd = info ? info.cwd : `/tmp/dot-code/workspaces/${id}`;
    const row: SessionRow = {
      id,
      title: "New chat",
      model: this.defaultProfile()?.model || "test-model",
      status: "idle",
      updatedAt: "now",
      running: false,
      cwd: sessionCwd,
      branch: info?.branch ?? "",
      archived: false,
      noProject,
    };
    this.allSessions = [row, ...this.allSessions];
    this.eventsBySession[id] = [];
    this.currentProjectCwd = info ? info.cwd : "";
    if (info) {
      this.updateProject(info.cwd, {
        root: info.root,
        branch: info.branch,
        trusted: info.trusted,
        exists: true,
      });
    }
    this.current = {
      ...this.current,
      activeId: id,
      title: row.title,
      model: row.model,
      events: [],
      cwd: sessionCwd,
      projectRoot: info?.root ?? "",
      trusted: info?.trusted ?? false,
      loading: false,
      error: null,
    };
    this.publish();
    return JSON.stringify({ ok: true, id, title: row.title, cwd: sessionCwd });
  }

  rewindToCheckpoint(
    sessionId: string,
    checkpointId: string,
    overwriteConfirmed: boolean,
  ): string {
    return this.rewindToCheckpointMode(sessionId, checkpointId, overwriteConfirmed, true);
  }

  rewindToCheckpointMode(
    sessionId: string,
    checkpointId: string,
    overwriteConfirmed: boolean,
    revertFiles: boolean,
  ): string {
    this.lastRewindRevertFiles = revertFiles;
    const entry = this.rewinds[`${sessionId}:${checkpointId}`];
    if (!entry) {
      return JSON.stringify({
        ok: false,
        error: `checkpoint ${checkpointId} has no rewind fixture`,
        code: "checkpoint_not_found",
      });
    }
    if (entry.resultError) {
      return JSON.stringify({
        ok: false,
        error: entry.resultError,
        code: entry.resultCode ?? "apply_failed",
        details: entry.resultDetails,
      });
    }
    const preview = (entry.preview ?? {}) as { overwriteCount?: number };
    const requiresOverwrite =
      revertFiles && (entry.requireOverwrite ?? (preview.overwriteCount ?? 0) > 0);
    if (requiresOverwrite && !overwriteConfirmed) {
      return JSON.stringify({
        ok: false,
        error: "Conflicting files need explicit overwrite confirmation.",
        code: "conflict",
        details: { paths: ["conflict.txt"] },
      });
    }
    const index = this.current.checkpoints.findIndex(
      (item) => item.id === checkpointId,
    );
    if (index < 0) {
      return JSON.stringify({
        ok: false,
        error: `checkpoint ${checkpointId} is not in the active snapshot`,
        code: "checkpoint_not_found",
      });
    }
    const target = this.current.checkpoints[index];
    this.pendingRewind = { sessionId, checkpointId, overwriteConfirmed, revertFiles };
    return JSON.stringify({
      ok: true,
      result: {
        sessionId,
        checkpointId,
        turn: target.turn,
        revertedCheckpointIds: this.current.checkpoints
          .slice(index)
          .map((item) => item.id),
        restoredContext: true,
        overwriteApplied: overwriteConfirmed,
      },
    });
  }

  rewindToTurn(
    _sessionId: string,
    _turn: number,
    overwriteConfirmed: boolean,
  ): string {
    return this.rewindToTurnMode(_sessionId, _turn, overwriteConfirmed, true);
  }

  rewindToTurnMode(
    _sessionId: string,
    _turn: number,
    _overwriteConfirmed: boolean,
    revertFiles: boolean,
  ): string {
    this.lastRewindRevertFiles = revertFiles;
    return JSON.stringify({
      ok: false,
      error: "rewind_to_turn is not wired in the checkpoint timeline",
      code: "turn_not_found",
    });
  }

  putBackRewind(_sessionId: string): string {
    return JSON.stringify({ ok: true, restored: [], message: "Nothing to put back" });
  }

  revertFiles(sessionId: string, paths: string[]): string {
    this.lastRevertedFiles = [...paths];
    const checkpoints = this.current.checkpoints.map((checkpoint) => {
      if (!checkpoint.current) return checkpoint;
      return {
        ...checkpoint,
        files: checkpoint.files.filter((file) => !paths.includes(file.path)),
        fileCount: Math.max(0, checkpoint.fileCount - paths.length),
      };
    });
    const note = {
      ...blankEvent("note"),
      text: `reverted ${paths.length} file${paths.length === 1 ? "" : "s"}`,
    };
    this.eventsBySession[sessionId] = [...this.copyEvents(sessionId), note];
    this.current = {
      ...this.current,
      checkpoints,
      events: [...this.current.events, note],
    };
    this.publish();
    return JSON.stringify({ ok: true, reverted: paths });
  }

  branchSession(sessionId: string, turn: number, name: string | null): string {
    const source = this.allSessions.find((item) => item.id === sessionId);
    if (!source) {
      return JSON.stringify({ ok: false, error: "session not found" });
    }
    let index = 1;
    while (this.allSessions.some((item) => item.id === `session-branch-${index}`)) {
      index += 1;
    }
    const id = `session-branch-${index}`;
    this.lastBranchTurn = turn;
    const events: EventRow[] = [];
    let currentTurn = 0;
    for (const item of this.copyEvents(sessionId)) {
      if (item.kind === "user" && typeof item.turn === "number") {
        currentTurn = item.turn;
      }
      if (currentTurn === 0 || currentTurn <= turn) {
        events.push(item);
      }
    }
    const row: SessionRow = {
      ...source,
      id,
      title: name || `${source.title} (branch)`,
      status: "idle",
      running: false,
      updatedAt: "now",
    };
    this.allSessions = [row, ...this.allSessions];
    this.eventsBySession[id] = events;
    this.publish();
    return JSON.stringify({ ok: true, id, title: row.title, cwd: row.cwd });
  }

  searchFiles(_cwd: string, query: string): string {
    const needle = query.trim().toLowerCase();
    const files = this.searchableFiles
      .filter((file) => file.toLowerCase().includes(needle))
      .slice(0, 30);
    return JSON.stringify({ ok: true, files });
  }

  runShell(sessionId: string, command: string, share: boolean): boolean {
    if (this.runningSession !== null || this.shellRunning) {
      return false;
    }
    if (!sessionId) {
      const created = JSON.parse(this.createSession(this.currentProjectCwd)) as {
        ok?: boolean;
        id?: string;
      };
      if (!created.ok || !created.id) {
        return false;
      }
      sessionId = created.id;
    }
    this.lastShellCommand = command;
    const events = this.copyEvents(sessionId);
    const callId = `shell-${share ? "shared" : "local"}-${events.length + 1}`;
    const started = {
      ...blankEvent("tool"),
      callId,
      command,
      description: command,
      running: true,
    };
    const finished = {
      ...blankEvent("tool"),
      callId,
      command,
      description: command,
      running: false,
      exitCode: 0,
      status: "you ran this",
      outputPath: "/tmp/outputs/shell.txt",
      outputPreview: "shell output",
    };
    this.eventsBySession[sessionId] = [...events, started, finished];
    this.current = {
      ...this.current,
      events: [...events, started, finished],
    };
    this.publish();
    return true;
  }

  steer(text: string, images: string[]): boolean {
    if (this.runningSession === null || (!text.trim() && images.length === 0)) {
      return false;
    }
    const events = this.copyEvents(this.runningSession);
    const user = { ...blankEvent("user"), text: text.trim() || "(see the image)" };
    user.images = images.map((path) => {
      const inspected = JSON.parse(this.inspectImage(path)) as {
        ok: boolean;
        image?: PreparedImage;
      };
      if (!inspected.ok || !inspected.image) {
        return {
          name: path.split("/").filter(Boolean).pop() ?? "image",
          mime: "image/png",
          bytes: 0,
          originalBytes: 0,
          resized: false,
        };
      }
      return {
        name: inspected.image.name,
        mime: inspected.image.mime,
        bytes: inspected.image.bytes,
        originalBytes: inspected.image.originalBytes,
        resized: inspected.image.resized,
        dataUrl: inspected.image.dataUrl ?? null,
      };
    });
    this.lastSteeredImages = [...images];
    this.eventsBySession[this.runningSession] = [...events, user];
    if (this.current.activeId === this.runningSession) {
      this.current = {
        ...this.current,
        events: [...events, user],
      };
    }
    this.publish();
    return true;
  }

  requestSuggestion(sessionId: string, turn: number): boolean {
    this.lastSuggestRequest = { sessionId, turn };
    this.suggestionRequests.push({ sessionId, turn });
    this.suggestion = {
      sessionId,
      turn,
      status:
        this.current.running || this.holdSuggestions ? "pending" : "ready",
      text:
        this.current.running || this.holdSuggestions
          ? ""
          : this.suggestions[String(turn)] ?? "Continue with the next step",
    };
    this.publish();
    this.bumpProbe();
    return true;
  }

  cancelSuggestion(sessionId: string, turn: number): boolean {
    this.suggestionCancels.push({ sessionId, turn });
    if (
      this.suggestion &&
      this.suggestion.sessionId === sessionId &&
      this.suggestion.turn === turn
    ) {
      this.suggestion = { ...this.suggestion, status: "cancelled", text: "" };
    }
    this.publish();
    this.bumpProbe();
    return true;
  }

  saveSkill(name: string, text: string, replace: boolean): string {
    this.lastSavedSkill = { name, text, replace };
    if (!replace && this.current.skills.some((skill) => skill.name === name && skill.scope === "user")) {
      return JSON.stringify({ ok: false, error: `${name} already exists` });
    }
    const existing = this.current.skills.filter((skill) => !(skill.name === name && skill.scope === "user"));
    const description = text.match(/^description:\s*["']?(.+?)["']?\s*$/m)?.[1] ?? "";
    this.current = {
      ...this.current,
      skills: [
        ...existing,
        {
          name,
          description,
          path: `/tmp/dot-code/data/skills/${name}/SKILL.md`,
          scope: "user",
          modelInvocation: true,
          content: text,
        },
      ],
    };
    this.publish();
    return JSON.stringify({ ok: true, message: "Skill saved" });
  }

  removeSkill(path: string): string {
    this.lastRemovedSkill = path;
    this.current = {
      ...this.current,
      skills: this.current.skills.filter((skill) => skill.path !== path),
    };
    this.publish();
    return JSON.stringify({ ok: true, message: "Skill removed" });
  }

  usageHistory(): string {
    return JSON.stringify({ ok: true, items: this.usageHistoryItems });
  }

  saveConnection(
    name: string,
    configJson: string,
    apiKey: string | null,
    removeKey: boolean,
    makeDefault: boolean,
  ): string {
    let config: Record<string, unknown>;
    try {
      config = JSON.parse(configJson) as Record<string, unknown>;
    } catch {
      return JSON.stringify({ ok: false, error: "invalid connection config JSON" });
    }
    this.lastSavedConnection = { name, config, apiKey };
    const existing = this.current.profiles.find((profile) => profile.name === name);
    const apiKeyEnv =
      typeof config.apiKeyEnv === "string" ? config.apiKeyEnv : existing?.apiKeyEnv ?? null;
    const profile: ProfileInfo = {
      name,
      label: existing?.label ?? name,
      builtIn: existing?.builtIn ?? false,
      saved: true,
      default: makeDefault || existing?.default || false,
      provider: typeof config.provider === "string" ? config.provider : existing?.provider ?? "openai-chat",
      apiBase: typeof config.apiBase === "string" ? config.apiBase : existing?.apiBase ?? "",
      model: typeof config.model === "string" ? config.model : existing?.model ?? "",
      defaultModel: existing?.defaultModel ?? (typeof config.model === "string" ? config.model : null),
      apiKeyEnv,
      credential: apiKey || existing?.credentialReady || !apiKeyEnv ? "saved" : "missing",
      credentialKind: apiKeyEnv ? "api_key" : "none",
      credentialReady: Boolean(apiKey || existing?.credentialReady || !apiKeyEnv) && !removeKey,
      oauth: existing?.oauth ?? false,
      oauthAccount: existing?.oauthAccount ?? null,
      oauthExpiresAt: existing?.oauthExpiresAt ?? null,
      guidance: existing?.guidance ?? null,
      models: Array.isArray(config.models)
        ? (config.models as string[])
        : existing?.models ?? [],
      reasoningEffort:
        typeof config.reasoningEffort === "string"
          ? config.reasoningEffort
          : existing?.reasoningEffort ?? null,
      contextWindow:
        typeof config.contextWindow === "number"
          ? config.contextWindow
          : existing?.contextWindow ?? null,
      maxOutputTokens:
        typeof config.maxOutputTokens === "number"
          ? config.maxOutputTokens
          : existing?.maxOutputTokens ?? null,
      requestTimeoutS:
        typeof config.requestTimeoutS === "number"
          ? config.requestTimeoutS
          : existing?.requestTimeoutS ?? null,
      streamTimeoutS:
        typeof config.streamTimeoutS === "number"
          ? config.streamTimeoutS
          : existing?.streamTimeoutS ?? null,
      streamIdleTimeoutMs:
        typeof config.streamIdleTimeoutMs === "number"
          ? config.streamIdleTimeoutMs
          : existing?.streamIdleTimeoutMs ?? null,
      requestMaxRetries:
        typeof config.requestMaxRetries === "number"
          ? config.requestMaxRetries
          : existing?.requestMaxRetries ?? null,
      streamMaxRetries:
        typeof config.streamMaxRetries === "number"
          ? config.streamMaxRetries
          : existing?.streamMaxRetries ?? null,
      headers:
        config.headers && typeof config.headers === "object"
          ? (config.headers as Record<string, string>)
          : existing?.headers ?? {},
      requestExtra: config.requestExtra ?? existing?.requestExtra ?? null,
    };
    const profiles = makeDefault
      ? this.current.profiles.map((item) => ({ ...item, default: false }))
      : [...this.current.profiles];
    const index = profiles.findIndex((item) => item.name === name);
    if (index >= 0) profiles[index] = profile;
    else profiles.push(profile);
    this.current = {
      ...this.current,
      profiles,
      connection: makeDefault ? name : this.current.connection,
    };
    if (this.modelCatalogAfterSave[name] !== undefined) {
      this.modelCatalog[name] = this.modelCatalogAfterSave[name];
    }
    this.publish();
    return JSON.stringify({ ok: true, message: "Connection saved" });
  }

  deleteConnection(name: string, confirm: boolean): string {
    if (!confirm) {
      return JSON.stringify({ ok: false, error: "confirmation required" });
    }
    const profile = this.current.profiles.find((item) => item.name === name);
    if (!profile) return JSON.stringify({ ok: false, error: "unknown connection" });
    if (profile.default) return JSON.stringify({ ok: false, error: "cannot delete the default connection" });
    this.current = {
      ...this.current,
      profiles: this.current.profiles.filter((item) => item.name !== name),
    };
    this.publish();
    return JSON.stringify({ ok: true, message: "Connection deleted" });
  }

  setConnectionModels(name: string, models: string[]): string {
    this.current = {
      ...this.current,
      profiles: this.current.profiles.map((profile) =>
        profile.name === name ? { ...profile, models: [...models] } : profile,
      ),
    };
    this.publish();
    return JSON.stringify({ ok: true, message: "Model list saved" });
  }

  setAdvanced(valuesJson: string): string {
    let values: Record<string, unknown> = {};
    try {
      values = JSON.parse(valuesJson) as Record<string, unknown>;
    } catch {
      return JSON.stringify({ ok: false, error: "invalid advanced settings JSON" });
    }
    this.lastAdvanced = values;
    this.settingsInfo = {
      ...this.settingsInfo,
      bashTimeoutS:
        values.bashTimeoutS === null || typeof values.bashTimeoutS === "number"
          ? (values.bashTimeoutS as number | null)
          : this.settingsInfo.bashTimeoutS,
      requestMaxRetries:
        values.requestMaxRetries === null || typeof values.requestMaxRetries === "number"
          ? (values.requestMaxRetries as number | null)
          : this.settingsInfo.requestMaxRetries,
      streamMaxRetries:
        values.streamMaxRetries === null || typeof values.streamMaxRetries === "number"
          ? (values.streamMaxRetries as number | null)
          : this.settingsInfo.streamMaxRetries,
      streamIdleTimeoutMs:
        values.streamIdleTimeoutMs === null || typeof values.streamIdleTimeoutMs === "number"
          ? (values.streamIdleTimeoutMs as number | null)
          : this.settingsInfo.streamIdleTimeoutMs,
      retryBudgetS:
        values.retryBudgetS === null || typeof values.retryBudgetS === "number"
          ? (values.retryBudgetS as number | null)
          : this.settingsInfo.retryBudgetS,
      unboundedConnectionRetries:
        typeof values.unboundedConnectionRetries === "boolean"
          ? values.unboundedConnectionRetries
          : this.settingsInfo.unboundedConnectionRetries,
      shellEnvironmentPolicy:
        values.shellEnvironmentPolicy !== undefined
          ? values.shellEnvironmentPolicy
          : this.settingsInfo.shellEnvironmentPolicy,
    };
    return JSON.stringify({ ok: true });
  }

  setSessionProgressUpdates(_sessionId: string, enabled: boolean | null): string {
    void enabled;
    return JSON.stringify({ ok: true });
  }

  getMcpServers(): string {
    return JSON.stringify({ ok: true, items: this.mcpServers });
  }

  addMcpServer(name: string, target: string, _pairs: string, replace: boolean): string {
    const trimmed = name.trim();
    if (!trimmed || !target.trim()) {
      return JSON.stringify({ ok: false, error: "server name and target are required" });
    }
    if (this.mcpServers.some((item) => item.name === trimmed) && !replace) {
      return JSON.stringify({ ok: false, error: "server already exists" });
    }
    this.mcpServers = [
      ...this.mcpServers.filter((item) => item.name !== trimmed),
      { name: trimmed, target: target.trim() },
    ];
    return JSON.stringify({ ok: true, message: `${trimmed} added` });
  }

  removeMcpServer(name: string): string {
    this.mcpServers = this.mcpServers.filter((item) => item.name !== name);
    return JSON.stringify({ ok: true, message: `${name} removed` });
  }

  checkMcpServer(name: string): string {
    const result = this.mcpTools[name] ?? { ok: true, tools: [] };
    return JSON.stringify(result);
  }

  getProjectScripts(cwd: string): string {
    const items = this.projectScripts[cwd] ?? this.projectScripts["*"] ?? [];
    return JSON.stringify({ ok: true, items });
  }

  saveProjectScripts(cwd: string, itemsJson: string): string {
    let items: ProjectScriptRow[] = [];
    try {
      items = JSON.parse(itemsJson) as ProjectScriptRow[];
    } catch {
      return JSON.stringify({ ok: false, error: "invalid scripts JSON" });
    }
    if (!Array.isArray(items)) {
      return JSON.stringify({ ok: false, error: "project scripts must be an array" });
    }
    if (items.length > 30) {
      return JSON.stringify({
        ok: false,
        error: "too many project scripts; limit 30",
      });
    }
    for (const item of items) {
      const name = item.name.trim();
      const command = item.command.trim();
      if (!name) {
        return JSON.stringify({ ok: false, error: "script name is required" });
      }
      if (name.length > 60 || /[\x00-\x1f\x7f]/.test(name)) {
        return JSON.stringify({ ok: false, error: "script name is invalid" });
      }
      if (!command) {
        return JSON.stringify({
          ok: false,
          error: `script command is required for ${name}`,
        });
      }
      if (command.length > 4000 || /[\n\r\0]/.test(command)) {
        return JSON.stringify({
          ok: false,
          error: `script command is invalid for ${name}`,
        });
      }
    }
    this.projectScripts[cwd] = items.map((item) => ({ ...item }));
    this.lastSavedScripts[cwd] = items.map((item) => ({ ...item }));
    return JSON.stringify({ ok: true, items: this.projectScripts[cwd] });
  }

  getCommands(_cwd: string): string {
    return JSON.stringify({ ok: true, commands: this.commands });
  }

  private applyPendingRewind(pending: {
    sessionId: string;
    checkpointId: string;
    overwriteConfirmed: boolean;
    revertFiles: boolean;
  }) {
    const index = this.current.checkpoints.findIndex(
      (item) => item.id === pending.checkpointId,
    );
    if (index < 0) {
      return;
    }
    const checkpoints = this.current.checkpoints.map((checkpoint, position) => ({
      ...checkpoint,
      reverted: position >= index ? true : checkpoint.reverted,
      current: false,
    }));
    let currentIndex = -1;
    for (let position = checkpoints.length - 1; position >= 0; position -= 1) {
      if (!checkpoints[position].reverted) {
        currentIndex = position;
        break;
      }
    }
    if (currentIndex >= 0) {
      checkpoints[currentIndex] = {
        ...checkpoints[currentIndex],
        current: true,
      };
    }
    const target = this.current.checkpoints[index];
    const userIndex = this.current.events.findIndex(
      (item) => item.kind === "user" && item.turn === target.turn,
    );
    this.current = {
      ...this.current,
      checkpoints,
      events:
        userIndex >= 0 ? this.current.events.slice(0, userIndex) : this.current.events,
      revision: this.current.revision + 1,
    };
  }

  setApprovalPolicy(policy: string): string {
    if (!["allow_all", "dangerous", "ask"].includes(policy)) {
      return JSON.stringify({
        ok: false,
        error: `unsupported approval policy: ${policy}`,
      });
    }
    this.current = { ...this.current, approvalPolicy: policy };
    this.publish();
    return JSON.stringify({ ok: true, message: `Approval policy set to ${policy}.` });
  }

  gitAction(_cwd: string, action: string): string {
    const git = this.current.git;
    if (!git.available || !git.isRepo) {
      return JSON.stringify({
        ok: false,
        error: git.reason ?? "Current directory is not a Git repository.",
      });
    }
    if (this.current.busy) {
      return JSON.stringify({
        ok: false,
        error: "Cannot run git actions while a session is running.",
      });
    }
    if (action === "fetch" && !git.hasRemote) {
      return JSON.stringify({ ok: false, error: "No git remote is configured." });
    }
    if (action === "pull" && git.canFastForwardPull === false) {
      return JSON.stringify({
        ok: false,
        error: git.pullReason ?? "Fast-forward pull is unavailable.",
      });
    }
    if (action === "stash" && !git.dirty) {
      return JSON.stringify({ ok: false, error: "There are no changes to stash." });
    }
    this.current = {
      ...this.current,
      git: {
        ...git,
        ahead: action === "push" ? git.ahead + 1 : git.ahead,
        behind: action === "pull" ? 0 : git.behind,
        dirty: action === "stash" ? false : git.dirty,
        stashCount: action === "stash" ? git.stashCount + 1 : git.stashCount,
      },
    };
    this.publish();
    const message =
      action === "fetch"
        ? `Fetched from ${git.remote ?? "origin"}.`
        : action === "pull"
          ? "Pulled with fast-forward only."
          : action === "push"
            ? `Pushed ${git.branch ?? "branch"} to ${git.remote ?? "origin"}.`
            : "Stashed changes.";
    return JSON.stringify({ ok: true, message });
  }

  commit(_cwd: string, message: string): string {
    const commit = this.current.commit;
    if (!commit.available || !commit.isRepo) {
      return JSON.stringify({
        ok: false,
        error: commit.reason ?? "Current directory is not a Git repository.",
      });
    }
    const trimmed = message.trim();
    if (!trimmed) {
      return JSON.stringify({ ok: false, error: "Commit message cannot be empty." });
    }
    if (!commit.canCommit || commit.conflict || commit.stagedCount <= 0) {
      return JSON.stringify({
        ok: false,
        error: commit.commitReason ?? "No staged changes to commit.",
      });
    }
    const subject = trimmed.split(/\r?\n/)[0] ?? trimmed;
    this.current = {
      ...this.current,
      commit: {
        ...commit,
        stagedCount: 0,
        additions: 0,
        deletions: 0,
        binaryCount: 0,
        canCommit: false,
        commitReason: "No staged changes to commit.",
        canUndo: true,
        undoExpired: false,
        undoReason: null,
        lastCommit: {
          hash: "0123456789abcdef",
          shortHash: "0123456",
          subject,
          author: "Test User",
          timestamp: "2026-12-21T10:00:00Z",
        },
      },
    };
    this.publish();
    return JSON.stringify({
      ok: true,
      message: `Committed 0123456: ${subject}`,
    });
  }

  unstage(_cwd: string, _paths: string[]): string {
    const commit = this.current.commit;
    if (!commit.available || commit.stagedCount <= 0) {
      return JSON.stringify({
        ok: false,
        error: "There are no staged changes to unstage.",
      });
    }
    this.current = {
      ...this.current,
      commit: {
        ...commit,
        stagedCount: 0,
        additions: 0,
        deletions: 0,
        binaryCount: 0,
        canCommit: false,
        commitReason: "No staged changes to commit.",
      },
    };
    this.publish();
    return JSON.stringify({
      ok: true,
      message: `Unstaged ${commit.stagedCount} path(s).`,
    });
  }

  undoCommit(_cwd: string): string {
    const commit = this.current.commit;
    if (!commit.canUndo) {
      return JSON.stringify({
        ok: false,
        error: commit.undoReason ?? "The last commit cannot be undone.",
      });
    }
    const short = commit.lastCommit?.shortHash ?? "HEAD";
    this.current = {
      ...this.current,
      commit: {
        ...commit,
        stagedCount: 1,
        additions: 1,
        canCommit: true,
        commitReason: null,
        canUndo: false,
        undoExpired: false,
        undoReason: "The undo window has already been used.",
      },
    };
    this.publish();
    return JSON.stringify({
      ok: true,
      message: `Undid commit ${short}; its changes remain staged.`,
    });
  }

  createWorktree(_cwd: string, branch: string, path: string | null): string {
    const list = this.current.worktrees;
    if (!list.available) {
      return JSON.stringify({
        ok: false,
        error: list.reason ?? "Worktrees are unavailable.",
      });
    }
    const trimmed = branch.trim();
    if (!trimmed) {
      return JSON.stringify({ ok: false, error: "A valid branch name is required." });
    }
    const target = path?.trim() || `/tmp/dot-code-worktrees/${trimmed}`;
    if (list.worktrees.some((item) => item.path === target)) {
      return JSON.stringify({
        ok: false,
        error: `Worktree path already exists: ${target}`,
      });
    }
    const main = list.worktrees.find((item) => item.isMain);
    const mergeBlocked = main?.dirty === true;
    const created = {
      path: target,
      shortPath: target.split("/").filter(Boolean).pop() ?? target,
      head: "abcdef1",
      branch: trimmed,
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
      canMerge: !mergeBlocked,
      mergeReason: mergeBlocked
        ? "The main worktree has uncommitted changes."
        : null,
      canRemove: true,
      removeReason: null,
    };
    this.directories[target] = {
      ...(this.directories[target] ?? {}),
      exists: true,
      root: this.current.projectRoot || this.current.cwd || target,
      branch: trimmed,
      trusted: this.current.trusted,
    };
    this.updateProject(target, {
      branch: trimmed,
      exists: true,
      trusted: this.current.trusted,
      root: this.current.projectRoot || this.current.cwd || target,
    });
    this.rememberDir(target);
    this.current = {
      ...this.current,
      worktrees: {
        ...list,
        worktrees: [...list.worktrees, created],
      },
    };
    this.publish();
    return JSON.stringify({
      ok: true,
      message: `Created worktree at ${target}`,
      worktree: created,
    });
  }

  mergeWorktree(_cwd: string, worktreePath: string): string {
    const list = this.current.worktrees;
    if (!list.available) {
      return JSON.stringify({
        ok: false,
        error: list.reason ?? "Worktrees are unavailable.",
      });
    }
    const target = list.worktrees.find((item) => item.path === worktreePath);
    if (!target) {
      return JSON.stringify({ ok: false, error: "Worktree not found." });
    }
    if (!target.canMerge) {
      return JSON.stringify({
        ok: false,
        error: target.mergeReason ?? "Worktree cannot be merged.",
      });
    }
    this.current = {
      ...this.current,
      worktrees: {
        ...list,
        worktrees: list.worktrees.map((item) =>
          item.path === worktreePath
            ? {
                ...item,
                canMerge: false,
                mergeReason:
                  "The worktree branch is already checked out in the main worktree.",
              }
            : item,
        ),
      },
    };
    this.publish();
    return JSON.stringify({
      ok: true,
      message: `Merged ${target.branch ?? "worktree"} into main.`,
    });
  }

  removeWorktree(_cwd: string, worktreePath: string): string {
    const list = this.current.worktrees;
    if (!list.available) {
      return JSON.stringify({
        ok: false,
        error: list.reason ?? "Worktrees are unavailable.",
      });
    }
    const target = list.worktrees.find((item) => item.path === worktreePath);
    if (!target) {
      return JSON.stringify({ ok: false, error: "Worktree not found." });
    }
    if (!target.canRemove) {
      return JSON.stringify({
        ok: false,
        error: target.removeReason ?? "Worktree cannot be removed.",
      });
    }
    this.current = {
      ...this.current,
      worktrees: {
        ...list,
        worktrees: list.worktrees.filter((item) => item.path !== worktreePath),
      },
    };
    this.publish();
    return JSON.stringify({
      ok: true,
      message: `Removed worktree ${worktreePath}.`,
    });
  }

  loadReview(_cwd: string): boolean {
    if (this.reviewOnLoad) {
      this.current = { ...this.current, review: this.reviewOnLoad };
      this.reviewOnLoad = undefined;
      this.publish();
      return true;
    }
    if (this.current.review.status.pr !== null) {
      this.current = {
        ...this.current,
        review: { ...this.current.review, loading: false },
      };
      this.publish();
      return true;
    }
    return false;
  }

  setToolPermission(tool: string, effect: string): string {
    const matrix = this.current.toolPermissions;
    if (!matrix.available) {
      return JSON.stringify({
        ok: false,
        error: matrix.reason ?? "Tool permissions are unavailable.",
      });
    }
    const row = matrix.rows.find((item) => item.tool === tool);
    if (!row) {
      return JSON.stringify({
        ok: false,
        error: `unknown tool domain: ${tool}`,
      });
    }
    if (row.locked) {
      return JSON.stringify({
        ok: false,
        error: row.lockedReason ?? "Tool permission is locked.",
      });
    }
    if (!["allow", "ask", "deny"].includes(effect)) {
      return JSON.stringify({
        ok: false,
        error: `unknown permission effect ${effect}`,
      });
    }
    const rows = matrix.rows.map((item) =>
      item.tool === tool
        ? { ...item, effect: effect as "allow" | "ask" | "deny" }
        : item,
    );
    this.current = {
      ...this.current,
      approvalPolicy: effect === "allow" ? "allow_all" : "ask",
      toolPermissions: { ...matrix, rows },
    };
    this.publish();
    return JSON.stringify({
      ok: true,
      message: `Permission for ${tool} set to ${effect}.`,
    });
  }

  markMessageRead(sessionId: string): string {
    const inbox = this.current.inbox;
    if (!inbox.available) {
      return JSON.stringify({
        ok: false,
        error: inbox.reason ?? "Cross-session read state is unavailable.",
      });
    }
    const messages = inbox.messages.map((message) =>
      message.sessionId === sessionId
        ? { ...message, unread: false }
        : message,
    );
    this.current = {
      ...this.current,
      inbox: {
        ...inbox,
        messages,
        unreadCount: messages.filter((message) => message.unread).length,
      },
    };
    this.publish();
    return JSON.stringify({ ok: true });
  }

  recoverFromBackup(): string {
    const recovery = this.current.recovery;
    if (!recovery.available || !recovery.needsRecovery) {
      return JSON.stringify({
        ok: false,
        error: "No recovery is needed.",
      });
    }
    if (!recovery.backupAvailable) {
      return JSON.stringify({
        ok: false,
        error: recovery.backupReason ?? "No valid backup is available to restore.",
      });
    }
    this.current = {
      ...this.current,
      recovery: {
        ...recovery,
        needsRecovery: false,
        state: "idle",
        title: "",
        detail: "",
        error: null,
      },
    };
    this.publish();
    return JSON.stringify({
      ok: true,
      message: "Restored 1 file(s) from backup: config.json",
    });
  }

  resetConfig(): string {
    const recovery = this.current.recovery;
    this.current = {
      ...this.current,
      recovery: {
        ...recovery,
        needsRecovery: false,
        state: "idle",
        title: "",
        detail: "",
        error: null,
      },
    };
    this.publish();
    return JSON.stringify({
      ok: true,
      message: "Reset config.json to defaults.",
    });
  }

  exportDiagnostics(): string {
    if (!this.current.recovery.diagnosticsAvailable) {
      return JSON.stringify({
        ok: false,
        error: "Diagnostics export is unavailable.",
      });
    }
    return JSON.stringify({
      ok: true,
      message: "Exported diagnostics to /tmp/dot-code/diagnostics/report.json",
    });
  }

  openDataDir(): boolean {
    return this.current.recovery.dataDirAvailable;
  }

  setHighlightsHidden(version: string, hidden: boolean): string {
    const trimmed = version.trim();
    if (!trimmed) {
      return JSON.stringify({ ok: false, error: "Release version is required." });
    }
    const highlights = this.current.highlights;
    const hiddenVersions = hidden
      ? Array.from(new Set([...highlights.hiddenVersions, trimmed]))
      : highlights.hiddenVersions.filter((value) => value !== trimmed);
    this.current = {
      ...this.current,
      highlights: {
        ...highlights,
        hiddenVersions,
        hideCurrent: hiddenVersions.includes(highlights.currentVersion),
      },
    };
    this.publish();
    return JSON.stringify({ ok: true });
  }

  send(text: string, images: string[] = []): boolean {
    if (this.runningSession !== null) {
      return false;
    }
    const prompt = text.trim() || (images.length > 0 ? "(see the image)" : "");
    if (!prompt) {
      return false;
    }
    if (!this.current.activeId) {
      const created = this.createSessionForSend(prompt);
      if (!created) {
        return false;
      }
    }
    const activeId = this.current.activeId;
    if (!activeId) {
      return false;
    }
    const session = this.allSessions.find((item) => item.id === activeId);
    if (!session) {
      return false;
    }
    if (this.current.pending) {
      const pending = this.current.pending;
      this.sessionConnections[activeId] = pending.connection;
      this.sessionReasoningEfforts[activeId] = pending.reasoningEffort;
      this.setSession(activeId, { model: pending.model });
      this.current = { ...this.current, pending: null };
    }
    const user = blankEvent("user");
    user.text = prompt;
    user.images = images.map((path) => {
      const inspected = JSON.parse(this.inspectImage(path)) as {
        ok: boolean;
        image?: PreparedImage;
      };
      if (!inspected.ok || !inspected.image) {
        return {
          name: path.split("/").filter(Boolean).pop() ?? "image",
          mime: "image/png",
          bytes: 0,
          originalBytes: 0,
          resized: false,
        };
      }
      return {
        name: inspected.image.name,
        mime: inspected.image.mime,
        bytes: inspected.image.bytes,
        originalBytes: inspected.image.originalBytes,
        resized: inspected.image.resized,
      };
    });
    this.lastSentImages = [...images];
    const assistant = blankEvent("assistant");
    assistant.text = this.holdRun ? "" : `ECHO ${prompt}`;
    assistant.streaming = this.holdRun;
    const events = [...this.copyEvents(activeId), user, assistant];
    const title =
      session.title === "New chat" || session.title === "NEW CHAT"
        ? cleanTitle(prompt)
        : session.title;
    this.eventsBySession[activeId] = events;
    this.setSession(activeId, {
      title,
      status: this.holdRun ? "running" : "completed",
    });
    if (this.holdRun) {
      this.runningSession = activeId;
    }
    this.current = {
      ...this.current,
      events,
      title,
      retryText: null,
      loading: false,
      error: null,
    };
    this.publish();
    if (this.holdRun) {
      for (const chunk of this.thinkingStream) {
        setTimeout(() => {
          this.appendThinkingChunk(activeId, chunk.text);
        }, chunk.afterMs);
      }
    }
    if (this.holdRun && this.autoFinish) {
      const finish = this.autoFinish;
      setTimeout(() => {
        if (this.runningSession === activeId) {
          this.finishRun(finish.status);
        }
      }, finish.delayMs);
    }
    return true;
  }

  appendThinkingChunk(sessionId: string, text: string) {
    if (this.runningSession !== sessionId) {
      return;
    }
    const events = this.copyEvents(sessionId);
    const last = events[events.length - 1];
    if (last?.kind === "thinking" && last.streaming) {
      events[events.length - 1] = { ...last, text: last.text + text };
    } else {
      const thinking = blankEvent("thinking");
      thinking.text = text;
      thinking.streaming = true;
      events.push(thinking);
    }
    this.eventsBySession[sessionId] = events;
    if (this.current.activeId === sessionId) {
      this.current = { ...this.current, events };
    }
    this.publish();
  }

  finishRun(status: string) {
    const targetId = this.runningSession ?? this.current.activeId;
    if (!targetId) {
      return;
    }
    const events = this.copyEvents(targetId).map((event) =>
      (event.kind === "assistant" || event.kind === "thinking") && event.streaming
        ? { ...event, streaming: false }
        : event,
    );
    this.eventsBySession[targetId] = events;
    this.setSession(targetId, { status });
    this.runningSession = null;
    if (this.current.activeId === targetId) {
      this.current = {
        ...this.current,
        events,
        error: status === "completed" ? null : "Turn failed",
      };
    }
    this.publish();
  }

  retry(): boolean {
    const text = this.current.retryText;
    if (!text || this.runningSession !== null) {
      return false;
    }
    const activeId = this.current.activeId;
    if (activeId) {
      const events = this.copyEvents(activeId);
      let index = -1;
      for (let position = events.length - 1; position >= 0; position -= 1) {
        if (events[position].kind === "user" && events[position].text === text) {
          index = position;
          break;
        }
      }
      if (index >= 0) {
        const kept = events.slice(0, index);
        this.eventsBySession[activeId] = kept;
        this.current = { ...this.current, events: kept, retryText: null };
      }
    }
    return this.send(text, []);
  }

  cancel(): boolean {
    if (this.runningSession === null) {
      return false;
    }
    const id = this.runningSession;
    const events = this.copyEvents(id).map((event) => {
      if ((event.kind === "assistant" || event.kind === "thinking") && event.streaming) {
        return { ...event, streaming: false };
      }
      if (event.kind === "tool" && event.running) {
        return { ...event, running: false, status: "cancelled" };
      }
      return event;
    });
    const divider = blankEvent("cancelled");
    divider.text = "Turn cancelled";
    const withDivider = [...events, divider];
    this.eventsBySession[id] = withDivider;
    this.setSession(id, { status: "cancelled" });
    this.runningSession = null;
    if (this.current.activeId === id) {
      this.current = {
        ...this.current,
        events: withDivider,
        cancelling: false,
        error: null,
        retryText: retryFromEvents(withDivider, "cancelled"),
      };
    } else {
      this.current = { ...this.current, cancelling: false };
    }
    this.publish();
    return true;
  }

  cancelSession(sessionId: string): boolean {
    if (this.runningSession !== sessionId) {
      return false;
    }
    return this.cancel();
  }

  shutdown(): boolean {
    this.shutdownCount += 1;
    this.lifecycle.push("shutdown");
    const hadRun = this.runningSession !== null;
    if (hadRun) {
      this.cancel();
    }
    this.onChange?.();
    return hadRun;
  }

  setQuery(query: string): boolean {
    this.current = { ...this.current, query };
    this.publish();
    return true;
  }

  renameSession(id: string, title: string): boolean {
    if (this.actionErrors.renameSession) {
      return false;
    }
    const trimmed = title.trim();
    if (!trimmed || this.runningSession === id) {
      return false;
    }
    this.setSession(id, { title: trimmed });
    if (this.current.activeId === id) {
      this.current = { ...this.current, title: trimmed };
    }
    this.publish();
    return true;
  }

  deleteSession(id: string): boolean {
    if (this.actionErrors.deleteSession) {
      return false;
    }
    if (this.runningSession === id) {
      return false;
    }
    this.allSessions = this.allSessions.filter((session) => session.id !== id);
    delete this.eventsBySession[id];
    delete this.sessionConnections[id];
    if (this.current.activeId === id) {
      const next =
        this.allSessions.find(
          (session) => session.cwd === this.currentProjectCwd && !session.archived,
        ) ??
        this.allSessions.find((session) => !session.archived) ??
        null;
      const events = next ? this.copyEvents(next.id) : [];
      if (next) {
        this.currentProjectCwd = next.noProject ? "" : next.cwd;
      }
      this.current = {
        ...this.current,
        activeId: next?.id ?? null,
        title: next?.title ?? "NEW CHAT",
        model: next?.model ?? this.defaultProfile()?.model ?? this.current.model,
        events,
        connection: next
          ? (this.sessionConnections[next.id] ?? this.current.connection)
          : this.current.connection,
        contextTokens: 0,
        costUsd: null,
        retryText: next ? computeRetry(events, next.status) : null,
      };
    }
    this.publish();
    return true;
  }

  archiveSession(id: string): boolean {
    if (this.runningSession === id) {
      return false;
    }
    const session = this.allSessions.find((item) => item.id === id);
    if (!session) {
      return false;
    }
    this.setSession(id, { archived: true });
    if (this.current.activeId === id) {
      this.current = {
        ...this.current,
        activeId: null,
        title: "NEW CHAT",
        events: [],
        retryText: null,
        contextTokens: 0,
        costUsd: null,
      };
    }
    this.publish();
    return true;
  }

  restoreSession(id: string): boolean {
    if (!this.allSessions.some((item) => item.id === id)) {
      return false;
    }
    this.setSession(id, { archived: false });
    this.archivedView = false;
    this.publish();
    return true;
  }

  loadOutput(path: string, offset: number, limit: number): string {
    const output = this.outputs[path];
    if (output === undefined) {
      return JSON.stringify({ ok: false, error: "output file unavailable" });
    }
    const chunkSize = Math.min(limit, this.outputChunkSize ?? limit);
    const end = Math.min(output.length, offset + Math.max(1, chunkSize));
    return JSON.stringify({
      ok: true,
      text: output.slice(offset, end),
      nextOffset: end,
      eof: end >= output.length,
      size: output.length,
    });
  }

  openOutput(path: string): boolean {
    return this.outputs[path] !== undefined;
  }

  loadPatch(sessionId: string, step: number, offset: number, limit: number): string {
    const patch = this.patches[`${sessionId}:${step}`];
    if (patch === undefined) {
      return JSON.stringify({ ok: false, error: `step ${step} has no recorded changes` });
    }
    const chunkSize = Math.min(limit, this.patchChunkSize ?? limit);
    const end = Math.min(patch.length, offset + Math.max(1, chunkSize));
    return JSON.stringify({
      ok: true,
      text: patch.slice(offset, end),
      nextOffset: end,
      eof: end >= patch.length,
      size: patch.length,
    });
  }

  openPatch(sessionId: string, step: number): boolean {
    return this.patches[`${sessionId}:${step}`] !== undefined;
  }

  loadContext(sessionId: string, offset: number, limit: number): string {
    if (this.contextFailuresLeft > 0) {
      this.contextFailuresLeft -= 1;
      return JSON.stringify({ ok: false, error: "context temporarily unavailable" });
    }
    const context = this.contexts[sessionId];
    if (context === undefined) {
      return JSON.stringify({ ok: false, error: "context file unavailable" });
    }
    const chunkSize = Math.min(limit, this.contextChunkSize ?? limit);
    const end = Math.min(context.length, offset + Math.max(1, chunkSize));
    return JSON.stringify({
      ok: true,
      path: `/tmp/dot-code/${sessionId}/context.json`,
      text: context.slice(offset, end),
      nextOffset: end,
      eof: end >= context.length,
      size: context.length,
    });
  }

  setSessionPinned(id: string, pinned: boolean): boolean {
    const session = this.allSessions.find((item) => item.id === id);
    if (!session) {
      return false;
    }
    session.pinned = pinned;
    this.publish();
    return true;
  }

  searchSessions(query: string): string {
    const needle = query.trim().toLowerCase();
    if (!needle) {
      return JSON.stringify({ ok: true, query, hits: [], projects: [] });
    }
    const hits = this.allSessions
      .map((session) => {
        const titleMatch = session.title.toLowerCase().includes(needle);
        const events = this.copyEvents(session.id);
        const contentMatch = events.find((event) =>
          `${event.text} ${event.description} ${event.command}`
            .toLowerCase()
            .includes(needle),
        );
        if (!titleMatch && !contentMatch) {
          return null;
        }
        return {
          id: session.id,
          title: session.title,
          cwd: session.cwd,
          project: session.noProject ? "" : projectName(session.cwd),
          archived: session.archived,
          updatedAt: session.updatedAt,
          line: contentMatch
            ? `${contentMatch.kind}: ${contentMatch.text || contentMatch.description || contentMatch.command}`.slice(0, 90)
            : `matched ${query.trim()}`,
        };
      })
      .filter((hit): hit is NonNullable<typeof hit> => hit !== null);
    return JSON.stringify({
      ok: true,
      query,
      hits,
      projects: [],
    });
  }

  exportSession(id: string, format: string, destination: string | null): string {
    const session = this.allSessions.find((item) => item.id === id);
    const title = session?.title ?? "conversation";
    if (destination === null) {
      return JSON.stringify({ ok: true, text: `# ${title} (${format})` });
    }
    return JSON.stringify({ ok: true, path: destination });
  }

  browseFiles(root: "work" | "session", path: string): string {
    const key = `${root}:${path || "."}`;
    const listing = this.fileListings[key];
    if (listing) {
      return JSON.stringify(listing);
    }
    const rootPath = root === "work" ? this.current.cwd : this.settingsInfo.sessionsPath;
    return JSON.stringify({
      ok: true,
      root,
      rootPath,
      folder: path || ".",
      relative: path === "." ? "" : path,
      items: [],
    });
  }

  readFile(root: "work" | "session", path: string): string {
    const content = this.fileContents[`${root}:${path}`];
    if (content) {
      return JSON.stringify(content);
    }
    return JSON.stringify({ ok: false, error: "file not available" });
  }

  stageAttachment(name: string, dataBase64: string): string {
    const safeName = stagedNameFor(name);
    let hash = 2166136261;
    for (let index = 0; index < dataBase64.length; index += 1) {
      hash = Math.imul(hash ^ dataBase64.charCodeAt(index), 0x01000193);
    }
    const key = `${(hash >>> 0).toString(16).padStart(8, "0")}-${dataBase64.length.toString(36)}`;
    const path = `/tmp/dot-code/data/attachments/${key}/${safeName}`;
    const lower = safeName.toLowerCase();
    const extension = IMAGE_FILE_EXTENSION.exec(lower)?.[1];
    const mime = extension
      ? extension === "jpg" || extension === "jpeg"
        ? "image/jpeg"
        : extension === "gif"
          ? "image/gif"
          : extension === "webp"
            ? "image/webp"
            : "image/png"
      : TEXT_FILE_EXTENSION.test(lower)
        ? "text/plain"
        : "application/octet-stream";
    const bytes = new Uint8Array(Buffer.from(dataBase64, "base64"));
    this.stagedFiles.set(normalizeAttachmentPath(path), {
      name: safeName,
      mime,
      bytes,
      dataBase64,
    });
    return JSON.stringify({ ok: true, path });
  }

  discardAttachment(path: string): string {
    this.stagedFiles.delete(normalizeAttachmentPath(path));
    return JSON.stringify({ ok: true });
  }

  inspectAttachment(path: string): string {
    const trimmed = path.trim();
    const name = trimmed.split("/").filter(Boolean).pop() ?? trimmed;
    const staged = this.stagedFiles.get(normalizeAttachmentPath(trimmed));
    if (staged) {
      if (staged.mime.startsWith("image/")) {
        return JSON.stringify({
          ok: true,
          attachment: {
            name: staged.name,
            path: trimmed,
            mime: staged.mime,
            kind: "image",
            size: staged.bytes.byteLength,
          },
        });
      }
      if (TEXT_FILE_EXTENSION.test(staged.name.toLowerCase())) {
        const text = Buffer.from(staged.bytes).toString("utf8");
        return JSON.stringify({
          ok: true,
          attachment: {
            name: staged.name,
            path: trimmed,
            mime: "text/plain",
            kind: "text",
            size: staged.bytes.byteLength,
            text,
            truncated: false,
          },
        });
      }
      return JSON.stringify({
        ok: true,
        attachment: {
          name: staged.name,
          path: trimmed,
          mime: staged.mime,
          kind: "file",
          size: staged.bytes.byteLength,
        },
      });
    }
    const attachment = this.attachments[trimmed] ?? this.attachments[name];
    if (attachment) {
      const copy = JSON.parse(JSON.stringify(attachment)) as {
        ok: boolean;
        attachment?: { path: string; [key: string]: unknown };
        error?: string;
      };
      if (copy.ok && copy.attachment) {
        copy.attachment.path = trimmed;
      }
      return JSON.stringify(copy);
    }
    const image = this.imageFiles[trimmed] ?? this.imageFiles[name];
    if (image && !("error" in image && image.error)) {
      return JSON.stringify({
        ok: true,
        attachment: {
          name: image.name || name,
          path: trimmed,
          mime: image.mime || "image/png",
          kind: "image",
          size: image.bytes || 0,
        },
      });
    }
    if (IMAGE_FILE_EXTENSION.test(name)) {
      const extension = IMAGE_FILE_EXTENSION.exec(name)?.[1]?.toLowerCase();
      const mime =
        extension === "jpg" || extension === "jpeg"
          ? "image/jpeg"
          : extension === "gif"
            ? "image/gif"
            : extension === "webp"
              ? "image/webp"
              : "image/png";
      return JSON.stringify({
        ok: true,
        attachment: {
          name,
          path: trimmed,
          mime,
          kind: "image",
          size: 2048,
        },
      });
    }
    if (TEXT_FILE_EXTENSION.test(name)) {
      return JSON.stringify({
        ok: true,
        attachment: {
          name,
          path: trimmed,
          mime: "text/plain",
          kind: "text",
          size: `pasted ${name}`.length,
          text: `pasted ${name}`,
          truncated: false,
        },
      });
    }
    return JSON.stringify({ ok: false, error: "attachment not available" });
  }

  fileAction(
    _root: "work" | "session",
    _path: string,
    action: string,
    _editor: string | null,
    line?: number | null,
  ): string {
    if (this.requireEditorLine && action === "editor" && (line === null || line === undefined)) {
      return JSON.stringify({ ok: false, error: "editor line missing" });
    }
    return JSON.stringify({ ok: true });
  }

  listTrash(): string {
    return JSON.stringify({ ok: true, items: this.trashItems });
  }

  restoreTrash(id: string): string {
    const entry = this.trashItems.find((item) => item.id === id);
    if (!entry) {
      return JSON.stringify({ ok: false, error: "trash entry not found" });
    }
    this.trashItems = this.trashItems.filter((item) => item.id !== id);
    const row: SessionRow = {
      id: entry.id,
      title: entry.title,
      model: this.current.model,
      status: "idle",
      updatedAt: entry.deletedAt ?? "2026-12-20T09:00:00Z",
      running: false,
      cwd: entry.cwd,
      branch: "",
      archived: false,
      pinned: false,
      noProject: entry.cwd.length === 0,
    };
    if (!this.allSessions.some((session) => session.id === row.id)) {
      this.allSessions = [row, ...this.allSessions];
      this.eventsBySession[entry.id] = [];
      this.sessionMeta[entry.id] = { cwd: entry.cwd };
    }
    return JSON.stringify({ ok: true, id: entry.id, message: `restored ${entry.title}` });
  }

  purgeTrash(id: string): string {
    this.trashItems = this.trashItems.filter((item) => item.id !== id);
    return JSON.stringify({ ok: true, message: "permanently deleted" });
  }

  workspaceInventory(): string {
    const items = this.workspaceRows.map((item) => ({
      ...item,
      owners: item.owners.map((owner) => ({ ...owner })),
    }));
    return JSON.stringify({
      ok: true,
      items,
      totalBytes: items.reduce((sum, item) => sum + item.bytes, 0),
    });
  }

  removeWorkspace(id: string, confirm: string): string {
    const item = this.workspaceRows.find((row) => row.id === id);
    if (!item) {
      return JSON.stringify({ ok: false, error: "That workspace no longer exists." });
    }
    if (confirm !== id) {
      return JSON.stringify({
        ok: false,
        error: "Type the workspace ID to confirm removal.",
      });
    }
    if (!item.removable) {
      return JSON.stringify({
        ok: false,
        error:
          "This workspace is still owned by sessions (including Trash). Restore or remove them first.",
      });
    }
    this.workspaceRows = this.workspaceRows.filter((row) => row.id !== id);
    this.lastWorkspaceCleanup = id;
    return JSON.stringify({ ok: true, message: `Removed workspace ${id}.` });
  }

  transferWorkspace(
    id: string,
    destination: string,
    mode: "copy" | "move",
    confirmMove: boolean,
  ): string {
    const item = this.workspaceRows.find((row) => row.id === id);
    if (!item) {
      return JSON.stringify({ ok: false, error: "That workspace no longer exists." });
    }
    if (mode === "move" && !item.canMove) {
      return JSON.stringify({
        ok: false,
        error:
          "This workspace is shared with another conversation or Trash entry. Copy it instead, so the other conversation keeps its files.",
      });
    }
    if (mode === "move" && !confirmMove) {
      return JSON.stringify({
        ok: false,
        error: "Confirm moving the files; the old conversation stays in place.",
      });
    }
    this.lastWorkspaceTransfer = { id, destination, mode, confirmMove };
    return JSON.stringify({
      ok: true,
      id,
      path: destination,
      originalKept: mode === "copy",
      moved: mode === "move",
    });
  }

  serviceHealth(): string {
    const workspaceBytes = this.workspaceRows.reduce((sum, item) => sum + item.bytes, 0);
    const workspaceFiles = this.workspaceRows.reduce((sum, item) => sum + item.files, 0);
    const busy = this.runningSession !== null;
    const defaults: ServiceHealthRow = {
      ok: true,
      version: "0.1.0",
      dataDir: this.settingsInfo.dataDir,
      configPath: this.settingsInfo.configPath,
      configValid: true,
      configError: null,
      sessionCount: this.allSessions.length,
      trashedCount: this.trashItems.length,
      workspaceCount: this.workspaceRows.length,
      workspaceBytes,
      workspaceFiles,
      storageBytes: 2048 + workspaceBytes,
      storageFiles: 12 + workspaceFiles,
      storagePartial: false,
      diskFreeBytes: 500_000_000,
      diskTotalBytes: 1_000_000_000,
      gitAvailable: true,
      gitRepo: this.current.projectRoot || "/work/dot-code",
      gitBranch: "main",
      gitDirty: false,
      mcpServerCount: this.mcpServers.length,
      recoveryNeeded: this.current.recovery.needsRecovery,
      terminals: this.terminals.length,
      server: {
        version: "0.1.0",
        started: 1766400000,
        status: busy ? "busy" : "idle",
        busy,
        runningSession: this.runningSession,
        shellRunning: false,
        connections: 2,
        subscribers: 1,
        clients: 2,
      },
    };
    return JSON.stringify({
      ...defaults,
      ...this.serviceHealthInfo,
      server: {
        ...defaults.server,
        ...(this.serviceHealthInfo?.server ?? {}),
      },
    });
  }

  getSettings(): string {
    return JSON.stringify({
      ...this.settingsInfo,
      approvalPolicy: this.current.approvalPolicy,
    });
  }

  setProgressUpdates(enabled: boolean): string {
    this.settingsInfo.progressUpdates = enabled;
    return JSON.stringify({ ok: true, message: enabled ? "progress updates on" : "progress updates off" });
  }

  setMaxCostUsd(value: number | null): string {
    this.settingsInfo.maxCostUsd = value;
    return JSON.stringify({ ok: true, message: "max cost saved" });
  }

  setReasoningEffort(effort: string | null): string {
    if (effort !== null && !this.current.reasoningEfforts.includes(effort)) {
      const supported = this.current.reasoningEfforts;
      return JSON.stringify({
        ok: false,
        error: `reasoning effort ${effort} is not supported by model ${this.current.model}; supported: ${supported.length > 0 ? supported.join(", ") : "none"}`,
      });
    }
    const running = this.runningSession !== null || this.current.running;
    if (running) {
      this.current = {
        ...this.current,
        reasoningEffort: effort,
        pending: {
          connection: this.current.connection,
          model: this.current.model,
          reasoningEffort: effort,
        },
      };
      this.publish();
      return JSON.stringify({ ok: true, pending: true, reasoningEffort: effort });
    }
    if (this.current.activeId) {
      this.sessionReasoningEfforts[this.current.activeId] = effort;
    }
    this.current = { ...this.current, reasoningEffort: effort, pending: null };
    this.publish();
    return JSON.stringify({ ok: true, reasoningEffort: effort });
  }

  gitFiles(_cwd: string): string {
    return JSON.stringify({ ok: true, files: this.gitFixture.files ?? [] });
  }

  gitDiff(_cwd: string, path: string, staged: boolean): string {
    const patch =
      this.gitFixture.diff?.[`${staged ? "staged:" : ""}${path}`] ??
      this.gitFixture.diff?.[path] ??
      "";
    return JSON.stringify({ ok: true, patch, cut: false });
  }

  stagePaths(_cwd: string, paths: string[]): string {
    if (this.stagePathsError) {
      return JSON.stringify({ ok: false, error: this.stagePathsError });
    }
    if (this.gitFixture.files) {
      const wanted = new Set(paths);
      this.gitFixture.files = this.gitFixture.files.map((file) =>
        wanted.has(file.path)
          ? {
              ...file,
              staged: true,
              index: file.untracked ? "A" : file.index === " " ? "M" : file.index,
            }
          : file,
      );
      const stagedCount = this.gitFixture.files.filter((file) => file.staged).length;
      this.current = {
        ...this.current,
        commit: {
          ...this.current.commit,
          stagedCount,
          canCommit: stagedCount > 0 && !this.current.commit.conflict,
          commitReason: stagedCount > 0 ? null : "No staged changes to commit.",
        },
      };
      this.publish();
    }
    return JSON.stringify({ ok: true, message: `staged ${paths.length}` });
  }

  discardPaths(_cwd: string, paths: string[], confirmed: boolean): string {
    if (!confirmed) {
      return JSON.stringify({ ok: false, code: "conflict", error: "overwrite not confirmed", details: { paths } });
    }
    return JSON.stringify({ ok: true, message: `discarded ${paths.length}` });
  }

  gitLog(_cwd: string, _limit: number): string {
    return JSON.stringify({ ok: true, entries: this.gitFixture.log ?? [] });
  }

  gitCommit(_cwd: string, revision: string, offset: number, limit: number): string {
    const entry = (this.gitFixture.log ?? []).find((item) => item.hash === revision);
    const detail = this.gitFixture.commit?.[revision];
    if (!entry && !detail) {
      return JSON.stringify({ ok: false, error: "commit unavailable" });
    }
    const patch = detail?.patch ?? "";
    const chunk = Math.min(limit, this.commitChunkSize ?? limit);
    const end = Math.min(patch.length, offset + Math.max(1, chunk));
    const result: GitCommitDetailRow = {
      ok: true,
      hash: entry?.hash ?? revision,
      shortHash: entry?.shortHash ?? revision.slice(0, 7),
      subject: detail?.subject ?? entry?.subject ?? "",
      author: detail?.author ?? entry?.author ?? "",
      date: detail?.date ?? entry?.date ?? "",
      files: detail?.files ?? [],
      patch: patch.slice(offset, end),
      nextOffset: end,
      eof: end >= patch.length,
      size: patch.length,
    };
    return JSON.stringify(result);
  }

  createPr(_cwd: string, _title: string, _body: string): string {
    const fixture = this.createPrFixture ?? {};
    return JSON.stringify({
      ok: fixture.ok ?? true,
      error: fixture.error,
      url: fixture.url ?? "https://example.test/pull/1",
      created: fixture.created ?? true,
      output: "",
    });
  }

  gitBranches(_cwd: string): string {
    return JSON.stringify({ ok: true, branches: this.gitFixture.branches ?? [] });
  }

  gitBranchAction(_cwd: string, action: string, branch: string): string {
    if (action === "switch" || action === "create") {
      const branches = this.gitFixture.branches ?? [];
      const known = branches.some((item) => item.name === branch);
      const nextBranches: GitBranchRow[] =
        action === "create" && !known
          ? [...branches.map((item) => ({ ...item, current: false })), { name: branch, current: true, merged: false }]
          : branches.map((item) => ({ ...item, current: item.name === branch }));
      this.gitFixture.branches = nextBranches;
      this.current = {
        ...this.current,
        git: {
          ...this.current.git,
          branch,
          hasRemote: this.current.git.hasRemote || Boolean(this.gitFixture.remotes?.length),
        },
      };
      this.publish();
    }
    return JSON.stringify({ ok: true, message: `${action} ${branch}` });
  }

  gitRemotes(_cwd: string): string {
    return JSON.stringify({ ok: true, remotes: this.gitFixture.remotes ?? [] });
  }

  gitRemoteAction(_cwd: string, action: string, name: string, _url: string | null): string {
    return JSON.stringify({ ok: true, message: `${action} ${name}` });
  }

  terminalList(sessionId: string): string {
    return JSON.stringify({
      ok: true,
      items: this.terminals
        .filter((item) => item.sessionId === sessionId)
        .map(({ output: _output, cursor: _cursor, reset: _reset, ...info }) => info),
    });
  }

  terminalStart(
    sessionId: string,
    cols: number,
    rows: number,
    command: string | null = null,
    name: string | null = null,
  ): string {
    const id = `term-${this.terminals.length + 1}`;
    const terminal: TerminalReadRow = {
      id,
      sessionId,
      name: name ?? "Terminal",
      cwd: this.current.cwd || "/work/current",
      cols,
      rows,
      started: 1,
      running: true,
      exit: null,
      output: command ? `$ ${command}\r\n` : "$ ",
      cursor: command ? command.length + 4 : 2,
      reset: false,
    };
    this.terminals.push(terminal);
    return JSON.stringify({ ok: true, terminal });
  }

  terminalRead(sessionId: string, id: string, after: number): string {
    const terminal = this.terminals.find((item) => item.id === id && item.sessionId === sessionId);
    if (!terminal) {
      return JSON.stringify({ ok: false, error: "terminal not found" });
    }
    const reset = after > terminal.output.length;
    const start = reset ? 0 : after;
    return JSON.stringify({
      ok: true,
      item: {
        ...terminal,
        output: terminal.output.slice(start),
        cursor: terminal.output.length,
        reset,
      },
    });
  }

  terminalWrite(sessionId: string, id: string, data: string): string {
    const terminal = this.terminals.find((item) => item.id === id && item.sessionId === sessionId);
    if (!terminal) {
      return JSON.stringify({ ok: false, error: "terminal not found" });
    }
    terminal.output += data;
    return JSON.stringify({ ok: true });
  }

  terminalResize(sessionId: string, id: string, cols: number, rows: number): boolean {
    const terminal = this.terminals.find((item) => item.id === id && item.sessionId === sessionId);
    if (!terminal) {
      return false;
    }
    terminal.cols = cols;
    terminal.rows = rows;
    return true;
  }

  terminalClose(sessionId: string, id: string): boolean {
    const before = this.terminals.length;
    this.terminals = this.terminals.filter((item) => !(item.id === id && item.sessionId === sessionId));
    return this.terminals.length !== before;
  }

  terminalCloseSession(sessionId: string): boolean {
    const before = this.terminals.length;
    this.terminals = this.terminals.filter((item) => item.sessionId !== sessionId);
    return this.terminals.length !== before;
  }

  copyEvents(id: string): EventRow[] {
    return (this.eventsBySession[id] ?? []).map(copyEvent);
  }

  setSession(id: string, patch: Partial<SessionRow>) {
    this.allSessions = this.allSessions.map((session) =>
      session.id === id ? { ...session, ...patch } : session,
    );
  }

  appendEventToSession(sessionId: string, event: EventRow) {
    const events = [...this.copyEvents(sessionId), copyEvent(event)];
    this.eventsBySession[sessionId] = events;
    if (this.current.activeId === sessionId) {
      this.current = { ...this.current, events };
    }
    this.publish();
  }

  applyPushTimeline(step: {
    kind: "thinking" | "assistant" | "event" | "finish";
    text?: string;
    status?: string;
    event?: EventRow;
  }) {
    const targetId = this.runningSession ?? this.current.activeId;
    if (!targetId) {
      return;
    }
    if (step.kind === "thinking") {
      this.appendThinkingChunk(targetId, step.text ?? "");
    } else if (step.kind === "assistant") {
      this.appendStreamChunk(step.text ?? "");
    } else if (step.kind === "event") {
      if (step.event) {
        this.appendEventToSession(targetId, step.event);
      }
    } else {
      this.finishRun(step.status ?? "completed");
    }
  }

  appendStreamChunk(chunk: string) {
    const targetId = this.runningSession ?? this.current.activeId;
    if (!targetId) {
      return;
    }
    let events = this.copyEvents(targetId);
    const last = events[events.length - 1];
    if (last && last.kind === "assistant" && last.streaming) {
      events = [
        ...events.slice(0, -1),
        { ...last, text: `${last.text}${chunk}` },
      ];
    } else {
      const assistant = blankEvent("assistant");
      assistant.text = chunk;
      assistant.streaming = true;
      events = [...events, assistant];
    }
    this.eventsBySession[targetId] = events;
    if (this.current.activeId === targetId) {
      this.current = { ...this.current, events, error: null };
    } else {
      this.current = { ...this.current, error: null };
    }
    this.publish();
  }

  finishStream() {
    this.finishRun("completed");
  }

  publish() {
    this.revision += 1;
    this.bumpProbe();
    const active =
      this.allSessions.find((session) => session.id === this.current.activeId) ?? null;
    const activeRunning =
      this.runningSession !== null && this.runningSession === this.current.activeId;
    if (this.currentProjectCwd && !this.projectMeta[this.currentProjectCwd]) {
      this.updateProject(this.currentProjectCwd, {});
    }
    const query = this.current.query ?? "";
    const queryEmpty = query.trim().length === 0;
    const ignoredDir = (cwd: string) => this.ignoredProjects.has(cwd);
    const conversationCwds = new Set(
      this.allSessions
        .filter((session) => session.noProject)
        .map((session) => session.cwd),
    );
    const projectSessions = (cwd: string) =>
      this.allSessions
        .filter(
          (session) =>
            !session.noProject &&
            session.cwd === cwd &&
            session.archived === this.archivedView,
        )
        .filter((session) => filterSessions([session], query).length > 0)
        .map((session) => ({
          ...session,
          running: this.runningSession === session.id,
        }));
    const scope: string[] = [];
    const pushScope = (cwd: string) => {
      if (cwd && !conversationCwds.has(cwd) && !ignoredDir(cwd) && !scope.includes(cwd)) {
        scope.push(cwd);
      }
    };
    if (this.showAllSessions) {
      this.current.recentDirs.forEach(pushScope);
      this.allSessions
        .filter((session) => !session.noProject && session.archived === this.archivedView)
        .forEach((session) => pushScope(session.cwd));
      pushScope(this.currentProjectCwd);
    } else {
      pushScope(this.currentProjectCwd);
    }
    const projects: ProjectRow[] = [];
    for (const cwd of scope) {
      const projectRows = projectSessions(cwd);
      if ((queryEmpty && !this.archivedView) || projectRows.length > 0) {
        projects.push(this.projectRow(cwd, projectRows));
      }
    }
    const conversations = this.allSessions
      .filter(
        (session) =>
          session.noProject &&
          session.archived === this.archivedView &&
          filterSessions([session], query).length > 0,
      )
      .map((session) => ({
        ...session,
        running: this.runningSession === session.id,
      }));
    const sessions = [
      ...projects.flatMap((project) => project.sessions),
      ...conversations,
    ];
    const currentProject = this.currentProjectCwd && !ignoredDir(this.currentProjectCwd)
      ? this.projectRow(this.currentProjectCwd, [])
      : {
          cwd: "",
          name: "",
          root: "",
          branch: "",
          trusted: false,
          exists: false,
          sessions: [],
        };
    const catalogCwds: string[] = [];
    const pushCatalog = (cwd: string) => {
      if (cwd && !conversationCwds.has(cwd) && !ignoredDir(cwd) && !catalogCwds.includes(cwd)) {
        catalogCwds.push(cwd);
      }
    };
    this.current.recentDirs.forEach(pushCatalog);
    this.allSessions
      .filter((session) => !session.noProject)
      .forEach((session) => pushCatalog(session.cwd));
    pushCatalog(this.currentProjectCwd);
    const projectCatalog = catalogCwds.map((cwd) => this.projectRow(cwd, []));
    const profile = this.defaultProfile();
    const events = active ? this.copyEvents(active.id) : [];
    const pendingInteraction =
      this.current.approvals.some((item) => item.resolution === null) ||
      this.current.questions.some((item) => item.response === null);
    const status = activeRunning
      ? this.current.cancelling
        ? "cancelling"
        : pendingInteraction
          ? "waiting"
          : "running"
      : active?.status ?? "idle";
    const pending = this.current.pending;
    const model = active
      ? pending?.model || active.model
      : profile?.credentialReady && profile.model
        ? profile.model
        : this.current.model && this.current.model !== "NO MODEL"
          ? this.current.model
          : "NO MODEL";
    const connection = active
      ? pending?.connection ||
        this.sessionConnections[active.id] ||
        this.current.connection ||
        profile?.name ||
        ""
      : this.current.connection || profile?.name || "";
    const reasoningEffort = active
      ? (pending?.reasoningEffort ?? this.sessionReasoningEfforts[active.id] ?? null)
      : this.current.reasoningEffort;
    const reasoningEfforts =
      model === "NO MODEL"
        ? []
        : catalogModelEfforts(
            model,
            connection,
            this.modelCatalog,
            this.current.models.connection === connection ? this.current.models.models : [],
          );
    this.current = {
      ...this.current,
      revision: this.revision,
      sessions,
      conversations,
      totalSessions: this.allSessions.length,
      projects,
      projectCatalog,
      currentProject,
      allSessions: this.showAllSessions,
      archivedView: this.archivedView,
      activeId: active?.id ?? null,
      activeArchived: active?.archived ?? false,
      title: active?.title ?? "NEW CHAT",
      model,
      connection,
      reasoningEffort,
      reasoningEfforts,
      cwd: active?.cwd ?? currentProject.cwd,
      projectRoot: currentProject.root,
      trusted: currentProject.trusted,
      events,
      retryText: active && !activeRunning ? computeRetry(events, active.status) : null,
      contextTokens: active ? this.current.contextTokens : 0,
      costUsd: active ? this.current.costUsd : null,
      loading: activeRunning && this.current.loading,
      busy: this.runningSession !== null,
      running: activeRunning,
      cancelling: this.current.cancelling,
      status,
      suggestion: this.suggestion,
      shellRunning: this.shellRunning,
    };
    this.onChange?.();
    this.notifyPush();
  }
}

const fixture = readFixture();
const client = new FakeWorkbench(fixture);
host.on("fixture:push", (payload) => {
  client.applyPushTimeline(
    payload as unknown as Parameters<FakeWorkbench["applyPushTimeline"]>[0],
  );
});

function UnmountProbe() {
  const mounted = signal(true);
  const probe = signal(0);
  client.onChange = () => probe.update((value) => value + 1);
  const statusLine = () => {
    probe();
    return `SUBSCRIBES ${client.subscribes} UNSUBSCRIBES ${client.unsubscribes} LISTENING ${client.listenerActive ? 1 : 0} SHUTDOWNS ${client.shutdownCount} LIFECYCLE ${client.lifecycle.join(",")} STATUS ${client.current.status}`;
  };
  return (
    <View class="flex h-full min-h-0 w-full flex-1 flex-col">
      <If when={mounted()} else={<Text testID="unmounted">WORKSPACE UNMOUNTED</Text>}>
        <WorkspaceView client={client} />
      </If>
      <View class="flex w-full shrink-0 flex-row items-center gap-2 p-2">
        <Button
          label="UNMOUNT"
          accessibilityLabel="Unmount workspace"
          onPress={() => mounted.set(false)}
        />
        <Text testID="shutdown-status" class="font-mono text-meta">
          {statusLine()}
        </Text>
      </View>
    </View>
  );
}

function DebugProbe() {
  const text = signal("");
  effect(() => {
    client.probeTick();
    const draftText = (key: string) => client.drafts[key]?.text ?? "";
    text.set(
      `PROBE suggests=${JSON.stringify(client.suggestionRequests)} cancels=${JSON.stringify(client.suggestionCancels)} draft_s1=${draftText("s1")} draft_s2=${draftText("s2")} attach_s1=${client.drafts["s1"]?.attachments?.length ?? 0} prefs=${client.preferenceWrites.map((item) => item.key).join(",")} appearance=${client.uiPreferences["appearance"] ?? ""} shell=${client.lastShellCommand ?? ""}`,
    );
  });
  return (
    <Text testID="client-probe" class="font-mono text-meta">
      {text()}
    </Text>
  );
}

function Harness() {
  if (fixture.testUnmount) {
    return <UnmountProbe />;
  }
  if (fixture.debugProbe) {
    return (
      <View class="flex h-full min-h-0 w-full flex-1 flex-col">
        <View class="flex min-h-0 flex-1 flex-col">
          <WorkspaceView client={client} />
        </View>
        <DebugProbe />
      </View>
    );
  }
  return <WorkspaceView client={client} />;
}

mount(() => (
  <Window id="main">
    <Harness />
  </Window>
));

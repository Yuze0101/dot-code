import type {
  ActionResult,
  ContextView,
  OutputChunk,
  ProjectRow,
  Snapshot,
  ToolDiffView,
  ToolOutputView,
} from "./workspace-types";

export const OUTPUT_CHUNK_BYTES = 65_536;
export const DIFF_FULL_CHUNK_BYTES = 65_536;
export const CONTEXT_CHUNK_BYTES = 65_536;
export const DIFF_PREVIEW_HEIGHT = 220;
export const DIFF_EXPANDED_HEIGHT = 480;

export const EMPTY_PROJECT: ProjectRow = {
  cwd: "",
  name: "",
  root: "",
  branch: "",
  trusted: false,
  exists: false,
  sessions: [],
};

export const EMPTY_SNAPSHOT: Snapshot = {
  revision: 0,
  loading: true,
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
  currentProject: EMPTY_PROJECT,
  projects: [],
  projectCatalog: [],
  allSessions: false,
  archivedView: false,
  profiles: [],
  skills: [],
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
  model: "NO MODEL",
  status: "idle",
  contextTokens: 0,
  contextWindow: null,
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
  git: {
    available: false,
    reason: "Git status has not been loaded.",
    isRepo: false,
    root: null,
    branch: null,
    detached: false,
    head: null,
    ahead: 0,
    behind: 0,
    dirty: false,
    stagedCount: 0,
    unstagedCount: 0,
    untrackedCount: 0,
    conflictCount: 0,
    hasRemote: false,
    remote: null,
    remoteUrl: null,
    upstream: null,
    canFastForwardPull: null,
    pullReason: null,
    stashCount: 0,
  },
  commit: {
    available: false,
    reason: "Commit status has not been loaded.",
    isRepo: false,
    stagedCount: 0,
    unstagedCount: 0,
    untrackedCount: 0,
    additions: 0,
    deletions: 0,
    binaryCount: 0,
    conflict: false,
    canCommit: false,
    commitReason: null,
    canUndo: false,
    undoExpired: false,
    undoReason: null,
    lastCommit: null,
  },
  worktrees: {
    available: false,
    reason: "Worktrees have not been loaded.",
    repositoryRoot: null,
    mainPath: null,
    currentPath: null,
    worktrees: [],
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
    available: false,
    reason: "Tool permissions have not been loaded.",
    rows: [],
  },
  recovery: {
    available: false,
    reason: "Recovery status has not been loaded.",
    needsRecovery: false,
    state: "idle",
    tone: null,
    title: "",
    detail: "",
    summary: [],
    backupAvailable: false,
    backupReason: null,
    backupPath: null,
    configBackupAvailable: false,
    configBackupPath: null,
    dataDirAvailable: false,
    diagnosticsAvailable: false,
    recoveredLabel: null,
    error: null,
    issues: [],
  },
  highlights: {
    available: false,
    reason: "Release highlights have not been loaded.",
    currentVersion: "",
    source: null,
    releases: [],
    hiddenVersions: [],
    hideCurrent: false,
  },
  inbox: {
    available: false,
    reason: "Cross-session messages have not been loaded.",
    unreadCount: 0,
    messages: [],
  },
  usage: {
    available: false,
    reason: "No active session.",
    sessionId: null,
    model: null,
    userTurns: 0,
    inputTokens: 0,
    outputTokens: 0,
    cachedTokens: 0,
    cacheHitPercent: null,
    costUsd: null,
    contextTokens: 0,
    contextWindow: null,
    lastElapsedMs: 0,
    maxCostUsd: null,
  },
  usageLimit: {
    available: false,
    reason: "Usage limits are unavailable.",
    state: "unsupported",
    source: null,
    modelLabel: null,
    costUsd: null,
    limitUsd: null,
    remainingUsd: null,
    remainingLabel: null,
    remainingPercent: null,
    resetAt: null,
    remainingSeconds: null,
    autoResumeSupported: false,
    autoResumeReason: null,
    canSwitchModel: false,
    switchModelReason: null,
    extraTimeSupported: false,
    message: null,
  },
  suggestion: null,
  shellRunning: null,
  turnStats: {
    available: false,
    reason: "No turn has been recorded.",
    state: "done",
    elapsedMs: null,
    steps: null,
    failedSteps: null,
    inputTokens: null,
    outputTokens: null,
    cacheHitPercent: null,
    costUsd: null,
    testsPassed: null,
    testsFailed: null,
    toolCalls: null,
    hasData: false,
  },
  recap: {
    available: false,
    reason: "Session recaps are unavailable.",
    eligible: false,
    state: "unavailable",
    agoLabel: "",
    summary: "",
    detail: null,
    notificationWake: false,
    regenerating: false,
    userTurns: 0,
    requiredTurns: 3,
  },
};

export function emptyToolOutput(): ToolOutputView {
  return {
    expanded: false,
    loaded: false,
    loading: false,
    text: "",
    nextOffset: 0,
    eof: false,
    size: 0,
    error: null,
    openState: "idle",
  };
}

export function emptyToolDiff(): ToolDiffView {
  return {
    expanded: false,
    loaded: false,
    loading: false,
    text: "",
    eof: false,
    size: 0,
    tall: false,
    loadError: null,
    parseError: null,
    openState: "idle",
  };
}

export function emptyContextView(): ContextView {
  return {
    loading: false,
    loaded: false,
    path: "",
    text: "",
    nextOffset: 0,
    eof: false,
    size: 0,
    error: null,
  };
}

export function parseSnapshot(raw: string | unknown): Snapshot {
  try {
    const value = (typeof raw === "string" ? JSON.parse(raw) : raw) as Partial<Snapshot>;
    if (!value || !Array.isArray(value.sessions) || !Array.isArray(value.events)) {
      return EMPTY_SNAPSHOT;
    }
    return {
      ...EMPTY_SNAPSHOT,
      ...value,
      totalSessions: value.totalSessions ?? value.sessions.length,
      query: value.query ?? "",
      cancelling: value.cancelling ?? false,
      activeArchived: value.activeArchived ?? false,
      allSessions: value.allSessions ?? false,
      archivedView: value.archivedView ?? false,
      status: value.status ?? "idle",
      connection: value.connection ?? "",
      cwd: value.cwd ?? "",
      projectRoot: value.projectRoot ?? "",
      trusted: value.trusted ?? false,
      recentDirs: Array.isArray(value.recentDirs) ? value.recentDirs : [],
      currentProject: value.currentProject ?? EMPTY_PROJECT,
      projects: Array.isArray(value.projects) ? value.projects : [],
      conversations: Array.isArray(value.conversations)
        ? value.conversations.map((session) => ({
            ...session,
            cwd: session.cwd ?? "",
            branch: session.branch ?? "",
            archived: session.archived ?? false,
            pinned: session.pinned ?? false,
            noProject: session.noProject ?? true,
          }))
        : [],
      projectCatalog: Array.isArray(value.projectCatalog) ? value.projectCatalog : [],
      profiles: Array.isArray(value.profiles) ? value.profiles : [],
      skills: Array.isArray(value.skills)
        ? value.skills.map((skill) => ({
            name: skill.name ?? "",
            description: skill.description ?? "",
            path: skill.path ?? "",
            scope: skill.scope ?? "",
            modelInvocation: skill.modelInvocation ?? true,
            content: typeof skill.content === "string" ? skill.content : "",
          }))
        : [],
      suggestion: value.suggestion ?? null,
      shellRunning: value.shellRunning ?? null,
      models: value.models ?? EMPTY_SNAPSHOT.models,
      oauth: value.oauth ?? EMPTY_SNAPSHOT.oauth,
      approvalPolicy: value.approvalPolicy ?? "allow_all",
      reasoningEffort: value.reasoningEffort ?? null,
      reasoningEfforts: Array.isArray(value.reasoningEfforts)
        ? value.reasoningEfforts.filter(
            (level): level is string => typeof level === "string",
          )
        : [],
      approvals: Array.isArray(value.approvals) ? value.approvals : [],
      questions: Array.isArray(value.questions) ? value.questions : [],
      tasks: value.tasks ?? null,
      plans: Array.isArray(value.plans) ? value.plans : [],
      contextDetails: value.contextDetails ?? null,
      checkpoints: Array.isArray(value.checkpoints)
        ? value.checkpoints.map((checkpoint) => ({
            id: checkpoint.id ?? "",
            turn: checkpoint.turn ?? 0,
            title: checkpoint.title ?? "",
            createdAt: checkpoint.createdAt ?? "",
            turnStatus: checkpoint.turnStatus ?? "",
            steps: Array.isArray(checkpoint.steps) ? checkpoint.steps : [],
            files: Array.isArray(checkpoint.files) ? checkpoint.files : [],
            fileCount: checkpoint.fileCount ?? 0,
            contextAvailable: checkpoint.contextAvailable ?? false,
            reverted: checkpoint.reverted ?? false,
            current: checkpoint.current ?? false,
          }))
        : [],
      reconnect: value.reconnect ?? null,
      retryText: value.retryText ?? null,
      sessions: value.sessions.map((session) => ({
        ...session,
        cwd: session.cwd ?? value.cwd ?? "",
        branch: session.branch ?? "",
        archived: session.archived ?? false,
        pinned: session.pinned ?? false,
        noProject: session.noProject ?? false,
      })),
      events: value.events.map((event) => ({
        ...event,
        turn: event.turn ?? null,
        images: Array.isArray(event.images) ? event.images : [],
        step: event.step ?? 0,
        patchPath: event.patchPath ?? "",
        files: Array.isArray(event.files) ? event.files : [],
      })),
      git: {
        ...EMPTY_SNAPSHOT.git,
        ...(value.git ?? {}),
      },
      commit: {
        ...EMPTY_SNAPSHOT.commit,
        ...(value.commit ?? {}),
      },
      worktrees: {
        ...EMPTY_SNAPSHOT.worktrees,
        ...(value.worktrees ?? {}),
        worktrees: Array.isArray(value.worktrees?.worktrees)
          ? value.worktrees.worktrees
          : [],
      },
      review: {
        ...EMPTY_SNAPSHOT.review,
        ...(value.review ?? {}),
        status: {
          ...EMPTY_SNAPSHOT.review.status,
          ...(value.review?.status ?? {}),
        },
      },
      toolPermissions: {
        ...EMPTY_SNAPSHOT.toolPermissions,
        ...(value.toolPermissions ?? {}),
        rows: Array.isArray(value.toolPermissions?.rows)
          ? value.toolPermissions.rows
          : [],
      },
      recovery: {
        ...EMPTY_SNAPSHOT.recovery,
        ...(value.recovery ?? {}),
        summary: Array.isArray(value.recovery?.summary)
          ? value.recovery.summary
          : [],
        issues: Array.isArray(value.recovery?.issues)
          ? value.recovery.issues
          : [],
      },
      highlights: {
        ...EMPTY_SNAPSHOT.highlights,
        ...(value.highlights ?? {}),
        releases: Array.isArray(value.highlights?.releases)
          ? value.highlights.releases
          : [],
        hiddenVersions: Array.isArray(value.highlights?.hiddenVersions)
          ? value.highlights.hiddenVersions
          : [],
      },
      inbox: {
        ...EMPTY_SNAPSHOT.inbox,
        ...(value.inbox ?? {}),
        messages: Array.isArray(value.inbox?.messages)
          ? value.inbox.messages
          : [],
      },
      usage: {
        ...EMPTY_SNAPSHOT.usage,
        ...(value.usage ?? {}),
      },
      usageLimit: {
        ...EMPTY_SNAPSHOT.usageLimit,
        ...(value.usageLimit ?? {}),
      },
      turnStats: {
        ...EMPTY_SNAPSHOT.turnStats,
        ...(value.turnStats ?? {}),
      },
      recap: {
        ...EMPTY_SNAPSHOT.recap,
        ...(value.recap ?? {}),
      },
    };
  } catch {
    return EMPTY_SNAPSHOT;
  }
}

export function parseJson<T>(raw: string, fallback: T): T {
  try {
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

export function parseOutputChunk(raw: string): OutputChunk {
  try {
    return JSON.parse(raw) as OutputChunk;
  } catch {
    return { ok: false, error: "invalid output response" };
  }
}

export function parseActionResult(raw: string): ActionResult {
  try {
    const value = JSON.parse(raw) as ActionResult;
    if (!value || typeof value.ok !== "boolean") {
      return { ok: false, error: "invalid host response" };
    }
    return value;
  } catch {
    return { ok: false, error: "invalid host response" };
  }
}

export function parseDirInfo(raw: string): ActionResult {
  return parseActionResult(raw);
}

export function formatExpiry(value: number | null): string {
  if (value === null || value <= 0) {
    return "";
  }
  try {
    return `${new Date(value * 1000).toISOString().slice(0, 16).replace("T", " ")} UTC`;
  } catch {
    return "";
  }
}

export function formatTokens(value: number): string {
  if (value >= 1_000_000) {
    return `${(value / 1_000_000).toFixed(1)}M`;
  }
  if (value >= 1_000) {
    return `${(value / 1_000).toFixed(1)}K`;
  }
  return String(value);
}

export function formatCost(value: number | null): string {
  return value === null ? "$--" : `$${value.toFixed(4)}`;
}

export function formatBytes(value: number): string {
  if (value >= 1_000_000) {
    return `${(value / 1_000_000).toFixed(1)} MB`;
  }
  if (value >= 1_000) {
    return `${Math.round(value / 1_000)} KB`;
  }
  return `${value} B`;
}

export function imageAttachmentMeta(image: {
  mime: string;
  bytes: number;
  originalBytes?: number;
  resized?: boolean;
}): string {
  const size =
    image.resized && image.originalBytes && image.originalBytes > image.bytes
      ? `${formatBytes(image.originalBytes)} -> ${formatBytes(image.bytes)}`
      : formatBytes(image.bytes);
  return `${image.mime} · ${size}${image.resized ? " · resized" : ""}`;
}

export function shortId(id: string): string {
  return id.length > 10 ? id.slice(-8) : id;
}

export function toolCallStatus(
  status: string,
  running: boolean,
): "queued" | "running" | "ok" | "error" | "cancelled" {
  if (running) {
    return "running";
  }
  if (status === "ok" || status === "changed") {
    return "ok";
  }
  if (status === "cancelled" || status === "stopped") {
    return "cancelled";
  }
  if (status === "" || status === "queued") {
    return "queued";
  }
  return "error";
}

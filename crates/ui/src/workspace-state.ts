import { t } from "nsh/i18n";
import {
  localizeCredential,
  localizeGuidance,
  localizeHostMessage,
} from "./host-messages";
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
  attentionSessions: [],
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
    get reason() {
      return t("workspace.defaults.reason.git_unloaded");
    },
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
    get reason() {
      return t("workspace.defaults.reason.commit_unloaded");
    },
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
    get reason() {
      return t("workspace.defaults.reason.worktrees_unloaded");
    },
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
      get reason() {
        return t("workspace.defaults.reason.pr_unloaded");
      },
      noPrReason: null,
      repository: null,
      pr: null,
    },
    error: null,
  },
  toolPermissions: {
    available: false,
    get reason() {
      return t("workspace.defaults.reason.tool_permissions_unloaded");
    },
    rows: [],
  },
  recovery: {
    available: false,
    get reason() {
      return t("workspace.defaults.reason.recovery_unloaded");
    },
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
    get reason() {
      return t("workspace.defaults.reason.highlights_unloaded");
    },
    currentVersion: "",
    source: null,
    releases: [],
    hiddenVersions: [],
    hideCurrent: false,
  },
  inbox: {
    available: false,
    get reason() {
      return t("workspace.defaults.reason.inbox_unloaded");
    },
    unreadCount: 0,
    messages: [],
  },
  usage: {
    available: false,
    get reason() {
      return t("workspace.defaults.reason.no_active_session");
    },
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
    get reason() {
      return t("workspace.defaults.reason.usage_limits_unavailable");
    },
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
    get reason() {
      return t("workspace.defaults.reason.no_turn_recorded");
    },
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
    get reason() {
      return t("workspace.defaults.reason.recaps_unavailable");
    },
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

function localizeNullable(value: string | null | undefined): string | null {
  return value === null || value === undefined || value.length === 0
    ? null
    : localizeHostMessage(value);
}

function localizeReasonFields<T extends object>(value: T): T {
  const next: Record<string, unknown> = { ...(value as Record<string, unknown>) };
  for (const key of Object.keys(next)) {
    if (
      (key === "reason" || key.endsWith("Reason")) &&
      typeof next[key] === "string"
    ) {
      next[key] = localizeHostMessage(next[key] as string);
    }
  }
  return next as T;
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
      error: localizeNullable(value.error),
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
      attentionSessions: Array.isArray(value.attentionSessions)
        ? value.attentionSessions.map((session) => ({
            ...session,
            cwd: session.cwd ?? "",
            branch: session.branch ?? "",
            archived: session.archived ?? false,
            pinned: session.pinned ?? false,
            noProject: session.noProject ?? false,
          }))
        : [],
      projectCatalog: Array.isArray(value.projectCatalog) ? value.projectCatalog : [],
      profiles: Array.isArray(value.profiles)
        ? value.profiles.map((profile) => ({
            ...profile,
            credential: profile.credential
              ? localizeCredential(profile.credential)
              : profile.credential,
            guidance: localizeGuidance(profile.guidance),
          }))
        : [],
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
      suggestion: value.suggestion
        ? {
            ...value.suggestion,
            error: localizeNullable(value.suggestion.error),
          }
        : null,
      shellRunning: value.shellRunning ?? null,
      models: value.models
        ? {
            ...value.models,
            error: localizeNullable(value.models.error),
          }
        : EMPTY_SNAPSHOT.models,
      modelCatalogs:
        value.modelCatalogs && typeof value.modelCatalogs === "object"
          ? Object.fromEntries(
              Object.entries(value.modelCatalogs).map(([key, catalog]) => [
                key,
                {
                  connection:
                    typeof catalog?.connection === "string" ? catalog.connection : key,
                  loading: catalog?.loading === true,
                  models: Array.isArray(catalog?.models) ? catalog.models : [],
                  error: localizeNullable(catalog?.error),
                },
              ]),
            )
          : {},
      pending: value.pending
        ? {
            connection: value.pending.connection ?? "",
            model: value.pending.model ?? "",
            reasoningEffort: value.pending.reasoningEffort ?? null,
          }
        : null,
      modelProbes:
        value.modelProbes && typeof value.modelProbes === "object"
          ? Object.fromEntries(
              Object.entries(value.modelProbes).map(([key, probe]) => [
                key,
                {
                  key: typeof probe?.key === "string" ? probe.key : key,
                  request: typeof probe?.request === "number" ? probe.request : 0,
                  loading: probe?.loading === true,
                  models: Array.isArray(probe?.models) ? probe.models : [],
                  error: localizeNullable(probe?.error),
                },
              ]),
            )
          : {},
      oauth: value.oauth
        ? {
            ...value.oauth,
            message: localizeNullable(value.oauth.message),
            error: localizeNullable(value.oauth.error),
          }
        : EMPTY_SNAPSHOT.oauth,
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
      reconnect: value.reconnect
        ? {
            ...value.reconnect,
            message: localizeHostMessage(value.reconnect.message),
          }
        : null,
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
      git: localizeReasonFields({
        ...EMPTY_SNAPSHOT.git,
        ...(value.git ?? {}),
      }),
      commit: localizeReasonFields({
        ...EMPTY_SNAPSHOT.commit,
        ...(value.commit ?? {}),
      }),
      worktrees: localizeReasonFields({
        ...EMPTY_SNAPSHOT.worktrees,
        ...(value.worktrees ?? {}),
        worktrees: Array.isArray(value.worktrees?.worktrees)
          ? value.worktrees.worktrees
          : [],
      }),
      review: {
        ...EMPTY_SNAPSHOT.review,
        ...(value.review ?? {}),
        error: localizeNullable(value.review?.error),
        status: localizeReasonFields({
          ...EMPTY_SNAPSHOT.review.status,
          ...(value.review?.status ?? {}),
        }),
      },
      toolPermissions: localizeReasonFields({
        ...EMPTY_SNAPSHOT.toolPermissions,
        ...(value.toolPermissions ?? {}),
        rows: Array.isArray(value.toolPermissions?.rows)
          ? value.toolPermissions.rows
          : [],
      }),
      recovery: localizeReasonFields({
        ...EMPTY_SNAPSHOT.recovery,
        ...(value.recovery ?? {}),
        error: localizeNullable(value.recovery?.error),
        summary: Array.isArray(value.recovery?.summary)
          ? value.recovery.summary
          : [],
        issues: Array.isArray(value.recovery?.issues)
          ? value.recovery.issues
          : [],
      }),
      highlights: localizeReasonFields({
        ...EMPTY_SNAPSHOT.highlights,
        ...(value.highlights ?? {}),
        releases: Array.isArray(value.highlights?.releases)
          ? value.highlights.releases
          : [],
        hiddenVersions: Array.isArray(value.highlights?.hiddenVersions)
          ? value.highlights.hiddenVersions
          : [],
      }),
      inbox: localizeReasonFields({
        ...EMPTY_SNAPSHOT.inbox,
        ...(value.inbox ?? {}),
        messages: Array.isArray(value.inbox?.messages)
          ? value.inbox.messages
          : [],
      }),
      usage: localizeReasonFields({
        ...EMPTY_SNAPSHOT.usage,
        ...(value.usage ?? {}),
      }),
      usageLimit: localizeReasonFields({
        ...EMPTY_SNAPSHOT.usageLimit,
        ...(value.usageLimit ?? {}),
        message: localizeNullable(value.usageLimit?.message),
      }),
      turnStats: localizeReasonFields({
        ...EMPTY_SNAPSHOT.turnStats,
        ...(value.turnStats ?? {}),
      }),
      recap: localizeReasonFields({
        ...EMPTY_SNAPSHOT.recap,
        ...(value.recap ?? {}),
      }),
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
    const value = JSON.parse(raw) as OutputChunk;
    if (value && typeof value.error === "string") {
      value.error = localizeHostMessage(value.error);
    }
    return value;
  } catch {
    return { ok: false, error: t("workspace.coordinator.error.invalid_output_response") };
  }
}

export function parseActionResult(raw: string): ActionResult {
  try {
    const value = JSON.parse(raw) as ActionResult;
    if (!value || typeof value.ok !== "boolean") {
      return { ok: false, error: t("workspace.coordinator.error.invalid_host_response") };
    }
    if (typeof value.error === "string") {
      value.error = localizeHostMessage(value.error);
    }
    if (typeof value.message === "string") {
      value.message = localizeHostMessage(value.message);
    }
    return value;
  } catch {
    return { ok: false, error: t("workspace.coordinator.error.invalid_host_response") };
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
  const meta = `${image.mime} · ${size}`;
  return image.resized
    ? t("workspace.coordinator.image_meta_resized", { meta })
    : meta;
}

export function shortId(id: string): string {
  return id.length > 10 ? id.slice(-8) : id;
}

export function localizedSessionTitle(title: string): string {
  if (title === "NO SESSION") {
    return t("workspace.parts.status_bar.no_session");
  }
  if (title === "NEW CHAT") {
    return t("workspace.parts.composer.new_chat");
  }
  return title;
}

export function localizedModelName(model: string): string {
  return model === "NO MODEL" ? t("workspace.parts.status_bar.no_model") : model;
}

export function localizedStatus(status: string): string {
  switch (status) {
    case "idle":
      return t("workspace.parts.status.idle");
    case "running":
      return t("workspace.parts.status.running");
    case "waiting":
      return t("workspace.parts.status.waiting");
    case "cancelling":
      return t("workspace.parts.status.cancelling");
    case "error":
      return t("workspace.parts.status.error");
    case "interrupted":
      return t("workspace.parts.status.interrupted");
    case "completed":
      return t("workspace.parts.status.completed");
    case "cancelled":
      return t("workspace.parts.status.cancelled");
    case "max_turns":
      return t("workspace.parts.status.max_turns");
    case "refused":
      return t("workspace.parts.status.refused");
    case "context_full":
      return t("workspace.parts.status.context_full");
    case "stopped_max_cost":
      return t("workspace.parts.status.stopped_max_cost");
    default:
      return status.toUpperCase();
  }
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

export function notificationSessionId(notificationId: string): string | null {
  const prefix = "dot-code:";
  if (!notificationId.startsWith(prefix)) {
    return null;
  }
  const id = notificationId.slice(prefix.length);
  return id.length > 0 ? id : null;
}

export function openNotificationSession(
  notificationId: string,
  select: (sessionId: string) => boolean,
): string | null {
  const id = notificationSessionId(notificationId);
  if (!id) {
    return null;
  }
  return select(id) ? id : null;
}


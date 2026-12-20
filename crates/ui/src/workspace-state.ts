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
  approvals: [],
  questions: [],
  tasks: null,
  plans: [],
  contextDetails: null,
  checkpoints: [],
  reconnect: null,
  events: [],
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

export function parseSnapshot(raw: string): Snapshot {
  try {
    const value = JSON.parse(raw) as Partial<Snapshot>;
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
      projectCatalog: Array.isArray(value.projectCatalog) ? value.projectCatalog : [],
      profiles: Array.isArray(value.profiles) ? value.profiles : [],
      models: value.models ?? EMPTY_SNAPSHOT.models,
      oauth: value.oauth ?? EMPTY_SNAPSHOT.oauth,
      approvalPolicy: value.approvalPolicy ?? "allow_all",
      reasoningEffort: value.reasoningEffort ?? null,
      approvals: Array.isArray(value.approvals) ? value.approvals : [],
      questions: Array.isArray(value.questions) ? value.questions : [],
      tasks: value.tasks ?? null,
      plans: Array.isArray(value.plans) ? value.plans : [],
      contextDetails: value.contextDetails ?? null,
      checkpoints: Array.isArray(value.checkpoints) ? value.checkpoints : [],
      reconnect: value.reconnect ?? null,
      retryText: value.retryText ?? null,
      sessions: value.sessions.map((session) => ({
        ...session,
        cwd: session.cwd ?? value.cwd ?? "",
        branch: session.branch ?? "",
        archived: session.archived ?? false,
      })),
      events: value.events.map((event) => ({
        ...event,
        images: Array.isArray(event.images) ? event.images : [],
        step: event.step ?? 0,
        patchPath: event.patchPath ?? "",
        files: Array.isArray(event.files) ? event.files : [],
      })),
    };
  } catch {
    return EMPTY_SNAPSHOT;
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

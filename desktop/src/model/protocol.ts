import type {
  AttachResponse,
  ContextItem,
  ContextSnapshot,
  EditFile,
  JobOutput,
  EventEnvelope,
  ModelInfo,
  Project,
  WorkspaceFileNode,
  RestoredUsage,
  SessionHistory,
  SessionMeta,
  SessionSnapshot,
  StatsSummary,
  ToolTable,
  WireJob,
} from "./types";

const MAX_DIFF_CHARS = 20_000;
const MAX_EDIT_FILES = 30;
const MAX_TOOL_OUTPUT = 4_000;
const MAX_TOOL_CODE = 2_000;

export const payloadLimits = {
  diff: MAX_DIFF_CHARS,
  editFiles: MAX_EDIT_FILES,
  toolOutput: MAX_TOOL_OUTPUT,
  toolCode: MAX_TOOL_CODE,
};

/** Bound a large wire payload before it reaches UI state. */
export function clip(text: string, max: number): string {
  if (text.length <= max) return text;
  return text.slice(0, max) + "\n… [" + (text.length - max) + " chars truncated]";
}

export function messageOf(error: unknown): string {
  if (error instanceof Error) return error.message;
  return String(error ?? "unknown error");
}

function parseJson<T>(raw: string, fallback: T): T {
  try {
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

export function parseSessions(raw: string): SessionMeta[] {
  const value = parseJson<unknown>(raw, []);
  return Array.isArray(value) ? (value as SessionMeta[]) : [];
}

export function parseProjects(raw: unknown): Project[] {
  if (!Array.isArray(raw)) return [];
  const projects: Project[] = [];
  for (const item of raw) {
    if (!item || typeof item !== "object") continue;
    const record = item as Record<string, any>;
    if (typeof record.id !== "string" || typeof record.path !== "string") continue;
    const path = record.path;
    projects.push({
      id: record.id,
      path,
      name: typeof record.name === "string" && record.name.trim() ? record.name : path,
      created_at_ms: normalizeNumber(record.created_at_ms),
    });
  }
  return projects;
}

/** Parse one project returned by add_project / rename_project. */
export function parseProject(raw: unknown): Project {
  const projects = parseProjects([raw]);
  if (!projects.length) throw new Error("daemon returned an invalid project");
  return projects[0]!;
}

export function parseModels(raw: string): ModelInfo[] {
  const value = parseJson<unknown>(raw, []);
  return Array.isArray(value) ? (value as ModelInfo[]) : [];
}

export function parseSnapshot(raw: string): SessionSnapshot {
  const value = parseJson<SessionSnapshot | null>(raw, null);
  if (!value || typeof value !== "object") {
    throw new Error("daemon returned an invalid session snapshot");
  }
  return value;
}

export function parseAttach(raw: string): AttachResponse {
  const value = parseJson<AttachResponse | null>(raw, null);
  if (!value || typeof value !== "object" || !value.snapshot) {
    throw new Error("daemon returned an invalid attach response");
  }
  return value;
}

export function parseEvents(raw: string): EventEnvelope[] {
  const value = parseJson<unknown>(raw, []);
  return Array.isArray(value) ? (value as EventEnvelope[]) : [];
}

export interface ParsedStats {
  summary: StatsSummary | null;
  usage: RestoredUsage | null;
}

/** Parse the stats RPC summary and restore the last context usage from its
 * turn records (mirroring the daemon's `restore_session_usage` fallback). */
export function parseStats(raw: string): ParsedStats {
  const value = parseJson<Record<string, any> | null>(raw, null);
  if (!value || typeof value !== "object") return { summary: null, usage: null };
  const summary =
    value.summary && typeof value.summary === "object"
      ? (value.summary as StatsSummary)
      : null;
  const records = Array.isArray(value.records)
    ? (value.records as Array<Record<string, any>>)
    : [];
  if (records.length === 0) return { summary, usage: null };
  const last = records[records.length - 1] ?? {};
  const lastUsage = last.usage && typeof last.usage === "object" ? last.usage : {};
  let inputTokens = Number(lastUsage.input_tokens ?? 0);
  let outputTokens = Number(lastUsage.output_tokens ?? 0);
  let cachedTokens = Number(lastUsage.cached_tokens ?? 0);
  let costUsd =
    last.cost_usd === null || last.cost_usd === undefined ? null : Number(last.cost_usd);
  if (inputTokens === 0) {
    for (let i = records.length - 1; i >= 0; i -= 1) {
      const record = records[i] ?? {};
      const usage = record.usage && typeof record.usage === "object" ? record.usage : {};
      const input = Number(usage.input_tokens ?? 0);
      if (input > 0) {
        inputTokens = input;
        outputTokens = Number(usage.output_tokens ?? 0);
        cachedTokens = Number(usage.cached_tokens ?? 0);
        costUsd =
          record.cost_usd === null || record.cost_usd === undefined
            ? null
            : Number(record.cost_usd);
        break;
      }
    }
  }
  const contextWindow =
    last.context_window === null || last.context_window === undefined
      ? null
      : Number(last.context_window);
  return {
    summary,
    usage: {
      contextTokens: Number(last.context_tokens ?? 0),
      contextWindow: contextWindow && Number.isFinite(contextWindow) ? contextWindow : null,
      inputTokens: Number.isFinite(inputTokens) ? inputTokens : 0,
      outputTokens: Number.isFinite(outputTokens) ? outputTokens : 0,
      cachedTokens: Number.isFinite(cachedTokens) ? cachedTokens : 0,
      costUsd: costUsd !== null && Number.isFinite(costUsd) ? costUsd : null,
    },
  };
}

export function parseJobs(raw: unknown): WireJob[] {
  if (!Array.isArray(raw)) return [];
  return raw
    .filter((item) => item && typeof item === "object")
    .map((item) => item as WireJob);
}

export function textFromContent(content: unknown): string {
  if (typeof content === "string") return content;
  if (!Array.isArray(content)) return "";
  const parts: string[] = [];
  for (const part of content) {
    if (!part || typeof part !== "object") continue;
    const record = part as Record<string, unknown>;
    const type = record.type;
    if (
      (type === "input_text" || type === "output_text" || type === "text") &&
      typeof record.text === "string"
    ) {
      parts.push(record.text);
    }
  }
  return parts.join("\n");
}

export function parseArgs(raw: unknown): Record<string, any> {
  if (!raw) return {};
  if (typeof raw === "object") return raw as Record<string, any>;
  try {
    const parsed = JSON.parse(String(raw));
    return parsed && typeof parsed === "object" ? (parsed as Record<string, any>) : {};
  } catch {
    return {};
  }
}

export function normalizeEdits(list: unknown): EditFile[] {
  if (!Array.isArray(list)) return [];
  const out: EditFile[] = [];
  for (const item of list) {
    if (!item || typeof item !== "object") continue;
    const record = item as Record<string, unknown>;
    if (typeof record.path !== "string") continue;
    out.push({
      path: record.path,
      status: String(record.status ?? "modified"),
      added: Number(record.added ?? 0),
      removed: Number(record.removed ?? 0),
      diff: clip(String(record.diff ?? ""), MAX_DIFF_CHARS),
    });
    if (out.length >= MAX_EDIT_FILES) break;
  }
  return out;
}

export function editsFromHistory(raw: SessionHistory["edits"]): EditFile[] {
  if (!raw || typeof raw !== "object") return [];
  const byPath = new Map<string, EditFile>();
  for (const key of Object.keys(raw)) {
    for (const edit of normalizeEdits(raw[key])) {
      byPath.set(edit.path, edit);
    }
    if (byPath.size >= MAX_EDIT_FILES) break;
  }
  return Array.from(byPath.values()).slice(0, MAX_EDIT_FILES);
}

export function normalizeTable(raw: unknown): ToolTable | undefined {
  if (!raw || typeof raw !== "object") return undefined;
  const record = raw as Record<string, unknown>;
  const columns = Array.isArray(record.columns) ? record.columns.map(String) : [];
  const rows = Array.isArray(record.rows)
    ? record.rows.map((row) =>
        Array.isArray(row)
          ? row.map((cell) => (cell === null || cell === undefined ? "" : String(cell)))
          : [],
      )
    : [];
  return { columns, rows };
}

export function normalizeNumber(raw: unknown): number {
  const value = Number(raw ?? 0);
  return Number.isFinite(value) ? value : 0;
}

const MAX_CONTEXT_ITEMS = 200;
const MAX_CONTEXT_TEXT = 600;
const MAX_JOB_OUTPUT = 20_000;

function textOfContent(content: unknown): { text: string; images: number } {
  if (typeof content === "string") return { text: content, images: 0 };
  if (!Array.isArray(content)) return { text: "", images: 0 };
  let text = "";
  let images = 0;
  for (const part of content) {
    if (!part || typeof part !== "object") continue;
    const record = part as Record<string, unknown>;
    if (record.type === "input_image") images += 1;
    if (typeof record.text === "string") {
      text += (text ? " " : "") + record.text;
    }
  }
  return { text, images };
}

/** Normalize the daemon's transcript context items into a bounded, displayable
 * list whose `index` is the exact index required by drop_context_item. */
export function parseContextSnapshot(raw: unknown): ContextSnapshot {
  const record = raw && typeof raw === "object" ? (raw as Record<string, any>) : {};
  const list = Array.isArray(record.items) ? record.items : [];
  const items: ContextItem[] = [];
  for (let index = 0; index < list.length && items.length < MAX_CONTEXT_ITEMS; index += 1) {
    const item = list[index];
    if (!item || typeof item !== "object") continue;
    const data = item as Record<string, any>;
    const type = typeof data.type === "string" ? data.type : "unknown";
    const content = textOfContent(data.content);
    let text = "";
    if (type === "message") text = content.text;
    else if (type === "function_call") text = typeof data.name === "string" ? data.name : "";
    else if (type === "function_call_output") text = typeof data.output === "string" ? data.output : "";
    items.push({
      index,
      type,
      role: typeof data.role === "string" ? data.role : undefined,
      name: typeof data.name === "string" ? data.name : undefined,
      callId: typeof data.call_id === "string" ? data.call_id : undefined,
      text: clip(text.replace(/\s+/g, " ").trim(), MAX_CONTEXT_TEXT),
      images: content.images,
      tokens: 0,
    });
  }
  return { items, tokens: normalizeNumber(record.tokens) };
}

export function parseJobOutput(raw: unknown): JobOutput {
  const record = raw && typeof raw === "object" ? (raw as Record<string, any>) : {};
  return {
    text: typeof record.text === "string" ? clip(record.text, MAX_JOB_OUTPUT) : "",
    truncated: record.truncated === true,
  };
}

/** Normalize the daemon's workspace file listing into a bounded, displayable tree. */
export function parseWorkspaceFiles(raw: unknown): import("./types").WorkspaceFiles {
  const record = raw && typeof raw === "object" ? (raw as Record<string, any>) : {};
  const list = Array.isArray(record.entries) ? record.entries : [];
  const entries: WorkspaceFileNode[] = [];
  for (const item of list) {
    if (!item || typeof item !== "object") continue;
    const data = item as Record<string, any>;
    if (typeof data.path !== "string" || typeof data.name !== "string") continue;
    entries.push({
      path: data.path,
      name: data.name,
      dir: data.dir === true,
      truncated: data.truncated === true,
    });
  }
  return {
    cwd: typeof record.cwd === "string" ? record.cwd : "",
    entries,
    truncated: record.truncated === true,
    depth: typeof record.depth === "number" && Number.isFinite(record.depth) ? record.depth : 2,
  };
}

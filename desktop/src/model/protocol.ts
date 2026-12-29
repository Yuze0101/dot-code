import type {
  AttachResponse,
  EditFile,
  EventEnvelope,
  ModelOption,
  SessionHistory,
  SessionMeta,
  SessionSnapshot,
  ToolTable,
} from "./types";

const MAX_DIFF_CHARS = 20_000;
const MAX_EDIT_FILES = 30;
const MAX_TOOL_OUTPUT = 4_000;
const MAX_TOOL_CODE = 2_000;

/** Bound a large wire payload before it reaches UI state. */
export function clip(text: string, max: number): string {
  if (text.length <= max) return text;
  return text.slice(0, max) + "\n… [" + (text.length - max) + " chars truncated]";
}

export const payloadLimits = {
  diff: MAX_DIFF_CHARS,
  editFiles: MAX_EDIT_FILES,
  toolOutput: MAX_TOOL_OUTPUT,
  toolCode: MAX_TOOL_CODE,
};

export function messageOf(error: unknown): string {
  if (error instanceof Error) return error.message;
  return String(error ?? "unknown error");
}

export function parseJson<T>(raw: string, fallback: T): T {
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

export function parseModels(raw: string): ModelOption[] {
  const value = parseJson<unknown>(raw, []);
  if (!Array.isArray(value)) return [];
  const out: ModelOption[] = [];
  for (const item of value) {
    const record = (item ?? {}) as Record<string, unknown>;
    const id = String(record.id ?? record.value ?? "").trim();
    if (!id) continue;
    const contextWindow =
      typeof record.context_window === "number" ? record.context_window : null;
    const efforts = Array.isArray(record.reasoning_efforts)
      ? record.reasoning_efforts.map(String)
      : null;
    out.push({
      value: id,
      label: String(record.display_name ?? id),
      description: contextWindow ? compactNumber(contextWindow) + " context" : undefined,
      contextWindow,
      reasoningEfforts: efforts,
    });
  }
  return out;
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
    ? record.rows.map((row) => {
        if (!Array.isArray(row)) return [];
        return row.map((cell) =>
          cell === null || cell === undefined ? null : String(cell),
        );
      })
    : [];
  return { columns, rows };
}

export function compactNumber(value: number): string {
  if (!Number.isFinite(value)) return "0";
  if (value >= 1_000_000) return (value / 1_000_000).toFixed(value % 1_000_000 === 0 ? 0 : 1) + "M";
  if (value >= 1_000) return (value / 1_000).toFixed(value % 1_000 === 0 ? 0 : 1) + "K";
  return String(Math.round(value));
}

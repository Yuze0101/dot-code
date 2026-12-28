import { signal } from "nsh";
import { Daemon } from "dot-code-native";

export type SessionMeta = {
  id: string;
  title: string;
  cwd: string;
  tool?: string;
  model?: string | null;
  reasoning_effort?: string | null;
  archived?: boolean;
  created_at_ms?: number;
  updated_at_ms?: number;
  turns?: number;
  calls?: number;
  name?: string | null;
  role?: string | null;
};

export type WireJob = {
  id: number;
  command: string;
  state: string;
  lifetime?: string;
  exit_code?: number | null;
  pid?: number;
  elapsed_s?: number;
  finished_at_ms?: number | null;
  output_path?: string;
};

export type EditFile = {
  path: string;
  status: string;
  added: number;
  removed: number;
  diff: string;
};

export type ToolTable = {
  columns: string[];
  rows: (string | number | boolean | null)[][];
};

export type ToolStatus = "queued" | "running" | "success" | "error" | "cancelled";

export type ToolRow = {
  kind: "tool";
  id: string;
  callId: string;
  tool: string;
  action: string;
  description: string;
  code: string;
  editing: string[];
  status: ToolStatus;
  durationMs?: number;
  exitCode?: number;
  outputPreview?: string;
  outputPath?: string;
  conflict?: boolean;
  table?: ToolTable;
  edits: EditFile[];
};

export type UiRow =
  | { kind: "user"; id: string; text: string; local?: boolean }
  | { kind: "assistant"; id: string; text: string; streaming?: boolean }
  | { kind: "reasoning"; id: string; text: string; streaming?: boolean }
  | { kind: "error"; id: string; message: string }
  | { kind: "notice"; id: string; message: string }
  | { kind: "queued"; id: string; text: string }
  | ToolRow;

export type ModelOption = {
  value: string;
  label: string;
  description?: string;
};

export const daemon = new Daemon();

export const status = signal<"connecting" | "ready" | "error">("connecting");
export const statusError = signal("");
export const homePath = signal("");
export const sessions = signal<SessionMeta[]>([]);
export const sessionsQuery = signal("");
export const activeId = signal<string | null>(null);
export const activeTitle = signal("dot-code");
export const activeCwd = signal("");
export const activeModel = signal("");
export const activeEffort = signal<string | null>(null);
export const activeTool = signal("auto");
export const running = signal(false);
export const streaming = signal(false);
export const rows = signal<UiRow[]>([]);
export const input = signal("");
export const models = signal<ModelOption[]>([]);
export const contextPercent = signal<number | undefined>(undefined);
export const contextTokens = signal<number | undefined>(undefined);
export const jobs = signal<WireJob[]>([]);
export const edits = signal<EditFile[]>([]);
export const peerAlerts = signal<string[]>([]);
export const inspectorOpen = signal(true);
export const inspectorTab = signal("changes");
export const paletteOpen = signal(false);
export const activeEditFile = signal<string | null>(null);

let nextId = 1;
function newId(prefix: string): string {
  return prefix + "-" + nextId++;
}

function textFromContent(content: any): string {
  if (typeof content === "string") return content;
  if (!Array.isArray(content)) return "";
  const parts: string[] = [];
  for (const part of content) {
    if (!part) continue;
    const type = part.type;
    if ((type === "input_text" || type === "output_text" || type === "text") && typeof part.text === "string") {
      parts.push(part.text);
    }
  }
  return parts.join("\n");
}

function parseArgs(raw: any): any {
  if (!raw) return {};
  if (typeof raw === "object") return raw;
  try {
    return JSON.parse(String(raw));
  } catch {
    return {};
  }
}

function normalizeEdits(list: any[]): EditFile[] {
  const out: EditFile[] = [];
  for (const item of list ?? []) {
    if (!item || typeof item.path !== "string") continue;
    out.push({
      path: item.path,
      status: String(item.status ?? "modified"),
      added: Number(item.added ?? 0),
      removed: Number(item.removed ?? 0),
      diff: String(item.diff ?? ""),
    });
  }
  return out;
}

function rowsFromHistory(snapshot: any): UiRow[] {
  const items: any[] = snapshot?.history?.transcript_items ?? [];
  const out: UiRow[] = [];
  const tools = new Map<string, ToolRow>();
  for (const item of items) {
    if (!item) continue;
    if (item.type === "function_call") {
      const args = parseArgs(item.arguments);
      const callId = String(item.call_id ?? newId("call"));
      const row: ToolRow = {
        kind: "tool",
        id: newId("tool"),
        callId,
        tool: String(item.name ?? args.tool ?? "tool"),
        action: String(args.action ?? ""),
        description: String(args.description ?? ""),
        code: String(args.code ?? ""),
        editing: Array.isArray(args.editing) ? args.editing.map(String) : [],
        status: "success",
        edits: [],
      };
      out.push(row);
      tools.set(callId, row);
      continue;
    }
    if (item.type === "function_call_output") {
      const row = tools.get(String(item.call_id ?? ""));
      if (row) row.outputPreview = String(item.output ?? "");
      continue;
    }
    if (item.type === "message" && (item.role === "user" || item.role === "assistant")) {
      const text = textFromContent(item.content).trim();
      if (!text) continue;
      if (item.role === "user") out.push({ kind: "user", id: newId("user"), text });
      else out.push({ kind: "assistant", id: newId("assistant"), text });
    }
  }
  return out;
}

function editsFromHistory(raw: any): EditFile[] {
  if (!raw || typeof raw !== "object") return [];
  const out: EditFile[] = [];
  for (const key of Object.keys(raw)) {
    out.push(...normalizeEdits(raw[key]));
  }
  return out;
}

function mergeEdits(incoming: EditFile[]) {
  if (!incoming.length) return;
  const current = edits().slice();
  for (const edit of incoming) {
    const index = current.findIndex((item) => item.path === edit.path);
    if (index >= 0) current[index] = edit;
    else current.push(edit);
  }
  edits.set(current);
  if (!activeEditFile() && current.length) activeEditFile.set(current[0].path);
}

function finishStreamingRows(list: UiRow[]): UiRow[] {
  return list.map((row) => {
    if ((row.kind === "assistant" || row.kind === "reasoning") && row.streaming) {
      return { ...row, streaming: false };
    }
    return row;
  });
}

function applySnapshot(snapshot: any) {
  activeTitle.set(snapshot?.title || "dot-code");
  activeCwd.set(snapshot?.cwd || "");
  activeModel.set(snapshot?.model || "");
  activeEffort.set(snapshot?.effort ?? null);
  activeTool.set(snapshot?.tool || "auto");
  running.set(!!snapshot?.running);
  streaming.set(!!snapshot?.running);
  rows.set(rowsFromHistory(snapshot));
  edits.set(editsFromHistory(snapshot?.history?.edits));
  activeEditFile.set(edits()[0]?.path ?? null);
  jobs.set(snapshot?.jobs_running ?? []);
  peerAlerts.set(snapshot?.peer_alerts ?? []);
  contextPercent.set(undefined);
  contextTokens.set(undefined);
}

function appendRow(row: UiRow) {
  rows.set([...rows(), row]);
}

function updateLastAssistant(delta: string) {
  const current = rows();
  const last = current[current.length - 1];
  if (last && last.kind === "assistant" && last.streaming) {
    rows.set([...current.slice(0, -1), { ...last, text: last.text + delta }]);
    return;
  }
  const finalized = current.map((row) =>
    row.kind === "reasoning" && row.streaming ? { ...row, streaming: false } : row,
  );
  rows.set([...finalized, { kind: "assistant", id: newId("assistant"), text: delta, streaming: true }]);
}

function updateLastReasoning(delta: string) {
  const current = rows();
  const last = current[current.length - 1];
  if (last && last.kind === "reasoning" && last.streaming) {
    rows.set([...current.slice(0, -1), { ...last, text: last.text + delta }]);
    return;
  }
  const finalized = current.map((row) =>
    row.kind === "assistant" && row.streaming ? { ...row, streaming: false } : row,
  );
  rows.set([...finalized, { kind: "reasoning", id: newId("reasoning"), text: delta, streaming: true }]);
}

function finalizeAssistant(text: string) {
  const current = rows();
  const last = current[current.length - 1];
  if (last && last.kind === "assistant" && last.streaming) {
    rows.set([...current.slice(0, -1), { ...last, text, streaming: false }]);
    return;
  }
  rows.set([...finishStreamingRows(current), { kind: "assistant", id: newId("assistant"), text }]);
}

function applyToolStarted(data: any) {
  const row: ToolRow = {
    kind: "tool",
    id: newId("tool"),
    callId: String(data.call_id ?? ""),
    tool: String(data.tool ?? "tool"),
    action: String(data.action ?? ""),
    description: String(data.description ?? ""),
    code: String(data.code ?? ""),
    editing: Array.isArray(data.editing) ? data.editing.map(String) : [],
    status: "running",
    edits: [],
  };
  rows.set([...finishStreamingRows(rows()), row]);
  running.set(true);
  streaming.set(true);
}

function applyToolFinished(data: any) {
  const callId = String(data.call_id ?? "");
  const statusCode = Number(data.status ?? 0);
  const incoming = normalizeEdits(data.edits ?? []);
  const patch = (row: ToolRow): ToolRow => ({
    ...row,
    tool: row.tool || String(data.tool ?? "tool"),
    action: row.action || String(data.action ?? ""),
    status: statusCode === 0 ? "success" : "error",
    exitCode: statusCode,
    durationMs: Number(data.duration_ms ?? 0),
    outputPreview: String(data.output_preview ?? ""),
    outputPath: String(data.output_path ?? ""),
    conflict: !!data.conflict,
    table: data.table ? { columns: data.table.columns ?? [], rows: data.table.rows ?? [] } : row.table,
    edits: incoming,
  });
  const current = rows();
  const index = current.findIndex((row) => row.kind === "tool" && row.callId === callId);
  if (index >= 0) {
    const copy = current.slice();
    copy[index] = patch(copy[index] as ToolRow);
    rows.set(copy);
  } else {
    appendRow(
      patch({
        kind: "tool",
        id: newId("tool"),
        callId,
        tool: String(data.tool ?? "tool"),
        action: String(data.action ?? ""),
        description: "",
        code: "",
        editing: [],
        status: "success",
        edits: [],
      }),
    );
  }
  mergeEdits(incoming);
}

function applyAgentEvent(event: any) {
  if (!event || typeof event !== "object") return;
  const key = Object.keys(event)[0];
  const data = (event as any)[key] ?? {};
  switch (key) {
    case "TurnStarted":
      running.set(true);
      streaming.set(true);
      break;
    case "UserMessage": {
      const text = String(data.text ?? "");
      if (!text) break;
      // A submission echoes the user message optimistically; adopt the wire
      // event instead of rendering the same message twice.
      const current = rows();
      const localIndex = current.findIndex(
        (row) => row.kind === "user" && row.local && row.text === text,
      );
      if (localIndex >= 0) {
        const copy = current.slice();
        copy[localIndex] = { kind: "user", id: current[localIndex].id, text };
        rows.set(copy);
      } else {
        appendRow({ kind: "user", id: newId("user"), text });
      }
      break;
    }
    case "Steer": {
      const text = String(data.text ?? "");
      if (text) appendRow({ kind: "user", id: newId("user"), text });
      break;
    }
    case "Queued": {
      const text = String(data.text ?? "");
      if (text) appendRow({ kind: "queued", id: newId("queued"), text });
      break;
    }
    case "TextDelta":
      updateLastAssistant(String(data.delta ?? ""));
      break;
    case "ReasoningDelta":
      updateLastReasoning(String(data.delta ?? ""));
      break;
    case "AssistantMessage":
      finalizeAssistant(String(data.text ?? ""));
      break;
    case "ToolStarted":
      applyToolStarted(data);
      break;
    case "ToolFinished":
      applyToolFinished(data);
      break;
    case "UsageUpdated": {
      const tokens = Number(data.context_tokens ?? 0);
      const window = Number(data.context_window ?? 0);
      contextTokens.set(tokens);
      if (window > 0) contextPercent.set(Math.max(0, Math.min(100, Math.round((tokens / window) * 100))));
      break;
    }
    case "ContextEdited":
      appendRow({
        kind: "notice",
        id: newId("notice"),
        message: data.accepted ? "Context updated" : "Context update failed" + (data.error ? ": " + data.error : ""),
      });
      break;
    case "PeerConflict":
      appendRow({ kind: "error", id: newId("error"), message: String(data.message ?? "Peer conflict") });
      break;
    case "Notice":
      appendRow({ kind: "notice", id: newId("notice"), message: String(data.message ?? "") });
      break;
    case "EffortChanged":
      activeEffort.set(data.effort ?? null);
      break;
    case "Error":
      appendRow({ kind: "error", id: newId("error"), message: String(data.message ?? "error") });
      streaming.set(false);
      running.set(false);
      break;
    case "TurnFinished":
      streaming.set(false);
      running.set(false);
      rows.set(finishStreamingRows(rows()));
      break;
  }
}

function applyEnvelope(envelope: any) {
  const event = envelope?.event;
  if (!event) return;
  switch (event.type) {
    case "agent":
      applyAgentEvent(event.event);
      break;
    case "turn_finished":
      streaming.set(false);
      running.set(false);
      rows.set(finishStreamingRows(rows()));
      if (event.error) appendRow({ kind: "error", id: newId("error"), message: String(event.error) });
      break;
    case "jobs_changed":
      jobs.set(event.running ?? []);
      break;
    case "peers_changed":
      break;
    case "user_cell":
      break;
  }
}

let pumping = false;

async function pumpEvents() {
  if (pumping) return;
  pumping = true;
  try {
    while (activeId()) {
      const current = activeId();
      const raw = await daemon.events(400);
      if (!activeId()) break;
      const batch = JSON.parse(raw) as any[];
      for (const envelope of batch) {
        if (envelope?.session_id === activeId()) applyEnvelope(envelope);
      }
      if (current !== activeId()) continue;
    }
  } catch (error) {
    if (activeId()) statusError.set(String(error));
  } finally {
    pumping = false;
  }
}

export async function refreshSessions() {
  try {
    const raw = await daemon.listSessions();
    sessions.set(JSON.parse(raw));
  } catch (error) {
    statusError.set(String(error));
  }
}

export async function refreshModels() {
  try {
    const raw = await daemon.listModels();
    const parsed = JSON.parse(raw) as any[];
    models.set(
      parsed.map((item) => ({
        value: String(item.id ?? item.value ?? ""),
        label: String(item.display_name ?? item.id ?? item.value ?? ""),
        description: item.context_window ? String(item.context_window) + " ctx" : undefined,
      })),
    );
  } catch {
    // Model catalog is optional for the first screen.
  }
}

export async function openSession(sessionId: string) {
  activeId.set(sessionId);
  rows.set([]);
  edits.set([]);
  activeEditFile.set(null);
  jobs.set([]);
  streaming.set(false);
  statusError.set("");
  try {
    const raw = await daemon.attach(sessionId);
    if (activeId() !== sessionId) return;
    const attach = JSON.parse(raw).attach;
    applySnapshot(attach?.snapshot);
    void refreshSessions();
    void pumpEvents();
  } catch (error) {
    statusError.set(String(error));
  }
}

export async function newSession() {
  try {
    const cwd = activeCwd() || daemon.workingDir();
    const raw = await daemon.openOrCreate(cwd, null);
    const snapshot = JSON.parse(raw);
    await refreshSessions();
    if (snapshot?.session_id) await openSession(snapshot.session_id);
  } catch (error) {
    statusError.set(String(error));
  }
}

export async function submit() {
  const text = input().trim();
  if (!text) return;
  // The composer is usable as soon as the daemon connects, which can be
  // before the first session finished opening; wait for it (and create one
  // when the workspace still has none) so the first message is not dropped.
  await bootstrap();
  let sessionId = activeId();
  if (!sessionId) {
    await newSession();
    sessionId = activeId();
  }
  if (!sessionId) return;
  input.set("");
  const localId = newId("user-local");
  appendRow({ kind: "user", id: localId, text, local: true });
  try {
    if (streaming() || running()) await daemon.queueMessage(sessionId, text);
    else await daemon.submit(sessionId, text);
  } catch (error) {
    statusError.set(String(error));
    rows.set(rows().filter((row) => row.id !== localId));
  }
}

export async function stop() {
  const sessionId = activeId();
  if (!sessionId) return;
  try {
    await daemon.cancelTurn(sessionId);
  } catch (error) {
    statusError.set(String(error));
  }
}

export async function changeModel(next: string) {
  const sessionId = activeId();
  activeModel.set(next);
  if (!sessionId) return;
  try {
    await daemon.setModel(sessionId, next);
  } catch (error) {
    statusError.set(String(error));
  }
}

export async function changeEffort(next: string) {
  const sessionId = activeId();
  activeEffort.set(next);
  if (!sessionId) return;
  try {
    await daemon.setEffort(sessionId, next);
  } catch (error) {
    statusError.set(String(error));
  }
}

export async function clearContext() {
  const sessionId = activeId();
  if (!sessionId) return;
  try {
    await daemon.clearContext(sessionId);
  } catch (error) {
    statusError.set(String(error));
  }
}

let bootPromise: Promise<void> | null = null;

async function runBootstrap(): Promise<void> {
  status.set("connecting");
  statusError.set("");
  try {
    const home = await daemon.connect();
    homePath.set(home);
    await refreshSessions();
    void refreshModels();
    const list = sessions();
    const pick = list.find((session) => !session.archived) ?? list[0];
    if (pick?.id) await openSession(pick.id);
    else await newSession();
    status.set("ready");
  } catch (error) {
    status.set("error");
    statusError.set(String(error));
    bootPromise = null;
  }
}

export function bootstrap(): Promise<void> {
  if (!bootPromise) bootPromise = runBootstrap();
  return bootPromise;
}

export function retryBootstrap() {
  bootPromise = null;
  void bootstrap();
}

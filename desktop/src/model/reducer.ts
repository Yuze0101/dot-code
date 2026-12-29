import type {
  EditFile,
  EventEnvelope,
  SessionSnapshot,
  SessionState,
  ToolRow,
  ToolStatus,
  UiRow,
} from "./types";
import {
  clip,
  editsFromHistory,
  normalizeEdits,
  normalizeTable,
  parseArgs,
  payloadLimits,
  textFromContent,
} from "./protocol";

/** Cap rendered history rows; older rows stay on disk and in transcript.json. */
const MAX_HISTORY_ROWS = 200;

export function initialSessionState(): SessionState {
  return {
    sessionId: null,
    title: "New thread",
    cwd: "",
    tool: "auto",
    model: "",
    effort: null,
    running: false,
    streaming: false,
    rows: [],
    edits: [],
    jobs: [],
    peerAlerts: [],
    contextTokens: undefined,
    contextWindow: undefined,
    contextPercent: undefined,
    costUsd: undefined,
    lastSeq: 0,
    nextRowId: 1,
  };
}

function finishStreamingRows(rows: UiRow[]): UiRow[] {
  return rows.map((row) => {
    if ((row.kind === "assistant" || row.kind === "reasoning") && row.streaming) {
      return { ...row, streaming: false };
    }
    return row;
  });
}

function nextId(state: SessionState, prefix: string): { id: string; nextRowId: number } {
  return { id: prefix + "-" + state.nextRowId, nextRowId: state.nextRowId + 1 };
}

function appendRow(state: SessionState, prefix: string, build: (id: string) => UiRow): SessionState {
  const { id, nextRowId } = nextId(state, prefix);
  return { ...state, rows: [...state.rows, build(id)], nextRowId };
}

function appendNotice(state: SessionState, message: string): SessionState {
  return appendRow(state, "notice", (id) => ({ kind: "notice", id, message }));
}

function appendError(state: SessionState, message: string): SessionState {
  return appendRow(state, "error", (id) => ({ kind: "error", id, message }));
}

function appendUser(state: SessionState, text: string, local = false): SessionState {
  return appendRow(state, local ? "user-local" : "user", (id) => ({
    kind: "user",
    id,
    text,
    local,
  }));
}

export function addOptimisticUser(state: SessionState, text: string): { state: SessionState; id: string } {
  const { id, nextRowId } = nextId(state, "user-local");
  return {
    id,
    state: {
      ...state,
      nextRowId,
      rows: [...state.rows, { kind: "user", id, text, local: true }],
    },
  };
}

export function removeRow(state: SessionState, id: string): SessionState {
  return { ...state, rows: state.rows.filter((row) => row.id !== id) };
}

function updateLastAssistant(state: SessionState, delta: string): SessionState {
  const rows = state.rows;
  const last = rows[rows.length - 1];
  if (last && last.kind === "assistant" && last.streaming) {
    const next = rows.slice();
    next[next.length - 1] = { ...last, text: last.text + delta };
    return { ...state, rows: next, streaming: true, running: true };
  }
  return {
    ...state,
    rows: [
      ...finishStreamingRows(rows),
      { kind: "assistant", id: "assistant-" + state.nextRowId, text: delta, streaming: true },
    ],
    nextRowId: state.nextRowId + 1,
    streaming: true,
    running: true,
  };
}

function updateLastReasoning(state: SessionState, delta: string): SessionState {
  const rows = state.rows;
  const last = rows[rows.length - 1];
  if (last && last.kind === "reasoning" && last.streaming) {
    const next = rows.slice();
    next[next.length - 1] = { ...last, text: last.text + delta };
    return { ...state, rows: next, streaming: true, running: true };
  }
  return {
    ...state,
    rows: [
      ...finishStreamingRows(rows),
      { kind: "reasoning", id: "reasoning-" + state.nextRowId, text: delta, streaming: true },
    ],
    nextRowId: state.nextRowId + 1,
    streaming: true,
    running: true,
  };
}

function finalizeAssistant(state: SessionState, text: string): SessionState {
  const rows = state.rows;
  const last = rows[rows.length - 1];
  if (last && last.kind === "assistant" && last.streaming) {
    const next = rows.slice();
    next[next.length - 1] = {
      ...last,
      text: text || last.text,
      streaming: false,
    };
    return { ...state, rows: next };
  }
  if (!text) return { ...state, rows: finishStreamingRows(rows) };
  return {
    ...state,
    rows: [
      ...finishStreamingRows(rows),
      { kind: "assistant", id: "assistant-" + state.nextRowId, text },
    ],
    nextRowId: state.nextRowId + 1,
  };
}

function applyToolStarted(state: SessionState, data: Record<string, any>): SessionState {
  const row: ToolRow = {
    kind: "tool",
    id: "tool-" + state.nextRowId,
    callId: String(data.call_id ?? ""),
    tool: String(data.tool ?? "tool"),
    action: String(data.action ?? ""),
    description: String(data.description ?? ""),
    code: clip(String(data.code ?? ""), payloadLimits.toolCode),
    editing: Array.isArray(data.editing) ? data.editing.map(String) : [],
    status: "running",
    edits: [],
  };
  return {
    ...state,
    rows: [...finishStreamingRows(state.rows), row],
    nextRowId: state.nextRowId + 1,
    running: true,
    streaming: true,
  };
}

export function mergeEdits(state: SessionState, incoming: EditFile[]): SessionState {
  if (!incoming.length) return state;
  const current = state.edits.slice();
  for (const edit of incoming) {
    const index = current.findIndex((item) => item.path === edit.path);
    if (index >= 0) current[index] = edit;
    else current.push(edit);
  }
  return { ...state, edits: current };
}

function applyToolFinished(state: SessionState, data: Record<string, any>): SessionState {
  const callId = String(data.call_id ?? "");
  const statusCode = Number(data.status ?? 0);
  const incoming = normalizeEdits(data.edits);
  const nextStatus: ToolStatus = statusCode === 0 ? "success" : "error";
  const patch = (row: ToolRow): ToolRow => ({
    ...row,
    tool: row.tool || String(data.tool ?? "tool"),
    action: row.action || String(data.action ?? ""),
    status: nextStatus,
    exitCode: statusCode,
    durationMs: Number(data.duration_ms ?? 0),
    outputPreview: clip(String(data.output_preview ?? ""), payloadLimits.toolOutput),
    outputPath: String(data.output_path ?? ""),
    conflict: !!data.conflict,
    table: normalizeTable(data.table) ?? row.table,
    edits: incoming,
  });
  const index = state.rows.findIndex((row) => row.kind === "tool" && row.callId === callId);
  let rows = state.rows;
  if (index >= 0) {
    const copy = state.rows.slice();
    copy[index] = patch(copy[index] as ToolRow);
    rows = copy;
  } else {
    const row = patch({
      kind: "tool",
      id: "tool-" + state.nextRowId,
      callId,
      tool: String(data.tool ?? "tool"),
      action: String(data.action ?? ""),
      description: "",
      code: "",
      editing: [],
      status: nextStatus,
      edits: [],
    });
    rows = [...state.rows, row];
  }
  const withRows = {
    ...state,
    rows,
    nextRowId: index >= 0 ? state.nextRowId : state.nextRowId + 1,
  };
  return mergeEdits(withRows, incoming);
}

function historyRows(snapshot: SessionSnapshot): { rows: UiRow[]; nextRowId: number } {
  const items = snapshot.history?.transcript_items ?? [];
  const rows: UiRow[] = [];
  const tools = new Map<string, number>();
  let nextRowId = 1;
  let historyIndex = 0;
  for (const raw of items) {
    if (!raw || typeof raw !== "object") continue;
    const item = raw as Record<string, any>;
    if (item.type === "function_call") {
      const args = parseArgs(item.arguments);
      const callId = String(item.call_id ?? "call-" + historyIndex);
      const row: ToolRow = {
        kind: "tool",
        id: "history-tool-" + historyIndex++,
        callId,
        tool: String(item.name ?? args.tool ?? "tool"),
        action: String(args.action ?? ""),
        description: String(args.description ?? ""),
        code: clip(String(args.code ?? ""), payloadLimits.toolCode),
        editing: Array.isArray(args.editing) ? args.editing.map(String) : [],
        status: "success",
        edits: [],
      };
      tools.set(callId, rows.length);
      rows.push(row);
      continue;
    }
    if (item.type === "function_call_output") {
      const index = tools.get(String(item.call_id ?? ""));
      if (index !== undefined) {
        const row = rows[index];
        if (row && row.kind === "tool") {
          rows[index] = {
            ...row,
            outputPreview: clip(String(item.output ?? ""), payloadLimits.toolOutput),
          };
        }
      }
      continue;
    }
    if (item.type === "message" && (item.role === "user" || item.role === "assistant")) {
      const text = textFromContent(item.content).trim();
      if (!text) continue;
      rows.push({
        kind: item.role === "user" ? "user" : "assistant",
        id: "history-" + historyIndex++,
        text,
      });
    }
  }
  if (rows.length > MAX_HISTORY_ROWS) {
    const hidden = rows.length - MAX_HISTORY_ROWS;
    return {
      rows: [
        {
          kind: "notice",
          id: "history-hidden",
          message: hidden + " earlier rows hidden (latest " + MAX_HISTORY_ROWS + " shown)",
        },
        ...rows.slice(-MAX_HISTORY_ROWS),
      ],
      nextRowId,
    };
  }
  return { rows, nextRowId };
}

function latestMetrics(snapshot: SessionSnapshot): {
  contextTokens?: number;
  contextWindow?: number;
  costUsd?: number;
} {
  const metrics = snapshot.history?.metrics ?? [];
  for (let index = metrics.length - 1; index >= 0; index -= 1) {
    const metric = metrics[index] as Record<string, any>;
    const contextTokens = Number(metric.context_tokens ?? 0);
    const contextWindow =
      snapshot.context_window_override ??
      (typeof metric.context_window === "number" ? metric.context_window : undefined);
    const costUsd = typeof metric.cost_usd === "number" ? metric.cost_usd : undefined;
    if (contextTokens || contextWindow || costUsd !== undefined) {
      return { contextTokens: contextTokens || undefined, contextWindow, costUsd };
    }
  }
  return {
    contextWindow: snapshot.context_window_override ?? undefined,
  };
}

function contextPercentOf(tokens?: number, window?: number): number | undefined {
  if (tokens === undefined || !window || window <= 0) return undefined;
  return Math.max(0, Math.min(100, Math.round((tokens / window) * 100)));
}

export function stateFromSnapshot(snapshot: SessionSnapshot, cursor: number): SessionState {
  const { rows, nextRowId } = historyRows(snapshot);
  const edits = editsFromHistory(snapshot.history?.edits);
  const metrics = latestMetrics(snapshot);
  return {
    sessionId: snapshot.session_id,
    title: snapshot.title || "New thread",
    cwd: snapshot.cwd || "",
    tool: snapshot.tool || "auto",
    model: snapshot.model ?? "",
    effort: snapshot.effort ?? null,
    running: !!snapshot.running,
    streaming: !!snapshot.running,
    rows,
    edits,
    jobs: snapshot.jobs_running ?? [],
    peerAlerts: snapshot.peer_alerts ?? [],
    contextTokens: metrics.contextTokens,
    contextWindow: metrics.contextWindow,
    contextPercent: contextPercentOf(metrics.contextTokens, metrics.contextWindow),
    costUsd: metrics.costUsd,
    lastSeq: cursor || 0,
    nextRowId,
  };
}

/** Merge metadata from command responses (set model/effort/rename/clear)
 * without rebuilding the live transcript rows. */
export function applySnapshotMeta(state: SessionState, snapshot: SessionSnapshot): SessionState {
  return {
    ...state,
    title: snapshot.title || state.title,
    cwd: snapshot.cwd || state.cwd,
    tool: snapshot.tool || state.tool,
    model: snapshot.model ?? "",
    effort: snapshot.effort ?? null,
    running: !!snapshot.running,
    streaming: !!snapshot.running,
    jobs: snapshot.jobs_running ?? state.jobs,
    peerAlerts: snapshot.peer_alerts ?? state.peerAlerts,
    contextWindow: snapshot.context_window_override ?? state.contextWindow,
  };
}

function reduceAgent(state: SessionState, event: Record<string, any>): SessionState {
  if (!event || typeof event !== "object") return state;
  const key = Object.keys(event)[0];
  const data = (event as Record<string, any>)[key] ?? {};
  switch (key) {
    case "TurnStarted":
      return { ...state, running: true, streaming: true };
    case "UserMessage": {
      const text = String(data.text ?? "");
      if (!text) return state;
      const rows = state.rows;
      const localIndex = rows.findIndex(
        (row) => row.kind === "user" && row.local && row.text === text,
      );
      if (localIndex >= 0) {
        const copy = rows.slice();
        const row = copy[localIndex];
        if (row.kind === "user") copy[localIndex] = { ...row, text, local: false };
        return { ...state, rows: copy };
      }
      return appendUser(state, text);
    }
    case "Steer": {
      const text = String(data.text ?? "");
      return text ? appendUser(state, text) : state;
    }
    case "Queued": {
      const text = String(data.text ?? "");
      return text
        ? appendRow(state, "queued", (id) => ({ kind: "queued", id, text }))
        : state;
    }
    case "TextDelta":
      return updateLastAssistant(state, String(data.delta ?? ""));
    case "ReasoningDelta":
      return updateLastReasoning(state, String(data.delta ?? ""));
    case "AssistantMessage":
      return finalizeAssistant(state, String(data.text ?? ""));
    case "ToolStarted":
      return applyToolStarted(state, data);
    case "ToolFinished":
      return applyToolFinished(state, data);
    case "UsageUpdated": {
      const contextTokens = Number(data.context_tokens ?? 0);
      const contextWindow =
        typeof data.context_window === "number" && data.context_window > 0
          ? data.context_window
          : state.contextWindow;
      const costUsd = typeof data.cost_usd === "number" ? data.cost_usd : state.costUsd;
      return {
        ...state,
        contextTokens: contextTokens || state.contextTokens,
        contextWindow,
        contextPercent: contextPercentOf(
          contextTokens || state.contextTokens,
          contextWindow,
        ),
        costUsd,
      };
    }
    case "ContextEdited":
      return appendNotice(
        state,
        data.accepted
          ? "Context updated"
          : "Context update failed" + (data.error ? ": " + String(data.error) : ""),
      );
    case "PeerConflict":
      return appendError(state, String(data.message ?? "Peer conflict"));
    case "Notice":
      return appendNotice(state, String(data.message ?? ""));
    case "EffortChanged":
      return { ...state, effort: data.effort ?? null };
    case "Error": {
      const withError = appendError(state, String(data.message ?? "error"));
      return {
        ...withError,
        running: false,
        streaming: false,
        rows: finishStreamingRows(withError.rows),
      };
    }
    case "TurnFinished":
      return {
        ...state,
        running: false,
        streaming: false,
        rows: finishStreamingRows(state.rows),
      };
    default:
      return state;
  }
}

export function reduceEnvelope(state: SessionState, envelope: EventEnvelope): SessionState {
  const seq = Number(envelope.seq ?? 0);
  if (seq && seq <= state.lastSeq) return state;
  const event = envelope.event;
  if (!event || typeof event !== "object") {
    return { ...state, lastSeq: Math.max(state.lastSeq, seq) };
  }
  const withSeq = (next: SessionState): SessionState => ({
    ...next,
    lastSeq: Math.max(next.lastSeq, seq),
  });
  switch (event.type) {
    case "agent":
      return withSeq(reduceAgent(state, event.event));
    case "turn_finished": {
      const rows = finishStreamingRows(
        event.error
          ? appendError(state, String(event.error)).rows
          : state.rows,
      );
      return withSeq({
        ...state,
        rows,
        running: false,
        streaming: false,
      });
    }
    case "jobs_changed":
      return withSeq({
        ...state,
        jobs: Array.isArray(event.running) ? event.running : [],
      });
    case "peers_changed":
      return withSeq({ ...state });
    case "user_cell":
      return withSeq({ ...state });
    default:
      return state;
  }
}

function applyAssistantBatch(state: SessionState, text: string): SessionState {
  if (!text) return state;
  const rows = state.rows;
  const last = rows[rows.length - 1];
  if (last && last.kind === "assistant" && last.streaming) {
    const next = rows.slice();
    next[next.length - 1] = { ...last, text: last.text + text };
    return { ...state, rows: next, running: true, streaming: true };
  }
  return {
    ...state,
    rows: [
      ...finishStreamingRows(rows),
      { kind: "assistant", id: "assistant-" + state.nextRowId, text, streaming: true },
    ],
    nextRowId: state.nextRowId + 1,
    running: true,
    streaming: true,
  };
}

function applyReasoningBatch(state: SessionState, text: string): SessionState {
  if (!text) return state;
  const rows = state.rows;
  const last = rows[rows.length - 1];
  if (last && last.kind === "reasoning" && last.streaming) {
    const next = rows.slice();
    next[next.length - 1] = { ...last, text: last.text + text };
    return { ...state, rows: next, running: true, streaming: true };
  }
  return {
    ...state,
    rows: [
      ...finishStreamingRows(rows),
      { kind: "reasoning", id: "reasoning-" + state.nextRowId, text, streaming: true },
    ],
    nextRowId: state.nextRowId + 1,
    running: true,
    streaming: true,
  };
}

/**
 * Fold a whole event batch into state. Streaming text/reasoning deltas are
 * accumulated per contiguous run and applied once, so a 200-delta frame copies
 * the row array once instead of once per token.
 */
export function reduceEnvelopes(
  state: SessionState,
  envelopes: ReadonlyArray<EventEnvelope>,
): SessionState {
  let current = state;
  let pendingKind: "assistant" | "reasoning" | null = null;
  let pendingText = "";
  let pendingSeq = current.lastSeq;
  let lastSeq = current.lastSeq;

  const flush = () => {
    if (!pendingKind || !pendingText) {
      pendingKind = null;
      pendingText = "";
      return;
    }
    const withText =
      pendingKind === "assistant"
        ? applyAssistantBatch(current, pendingText)
        : applyReasoningBatch(current, pendingText);
    current = { ...withText, lastSeq: Math.max(withText.lastSeq, pendingSeq) };
    pendingKind = null;
    pendingText = "";
  };

  for (const envelope of envelopes) {
    const seq = Number(envelope.seq ?? 0);
    if (seq && seq <= lastSeq) continue;
    const event = envelope.event;
    const agent = event && event.type === "agent" ? event.event : null;
    const key = agent && typeof agent === "object" ? Object.keys(agent)[0] : "";
    if (key === "TextDelta" || key === "ReasoningDelta") {
      const kind = key === "TextDelta" ? "assistant" : "reasoning";
      if (pendingKind && pendingKind !== kind) flush();
      const data = (agent as Record<string, any>)[key] ?? {};
      pendingKind = kind;
      pendingText += String(data.delta ?? "");
      pendingSeq = seq;
      lastSeq = seq;
      continue;
    }
    flush();
    if (current.lastSeq < lastSeq) current = { ...current, lastSeq };
    current = reduceEnvelope(current, envelope);
    lastSeq = Math.max(lastSeq, seq);
  }
  flush();
  if (current.lastSeq < lastSeq) current = { ...current, lastSeq };
  return current;
}

import type {
  EditFile,
  EventEnvelope,
  Row,
  SessionSnapshot,
  SessionState,
  ToolRow,
  ToolStatus,
  WireJob,
} from "./types";
import {
  clip,
  editsFromHistory,
  normalizeEdits,
  normalizeTable,
  parseArgs,
  parseJobs,
  payloadLimits,
  textFromContent,
} from "./protocol";

/** Cap rendered history rows; older rows stay in transcript.json on disk. */
const MAX_HISTORY_ROWS = 200;

export function initialState(): SessionState {
  return {
    sessionId: null,
    title: "New session",
    cwd: "",
    running: false,
    streaming: false,
    rows: [],
    edits: [],
    lastSeq: 0,
    nextRowId: 1,
    model: null,
    effort: null,
    tool: "auto",
    tools: [],
    contextTokens: 0,
    contextWindow: null,
    costUsd: null,
    inputTokens: 0,
    outputTokens: 0,
    cachedTokens: 0,
    jobs: [],
    peerAlerts: [],
    shownPeerIds: [],
  };
}

function finishStreaming(rows: Row[]): Row[] {
  let changed = false;
  const next = rows.map((row) => {
    if ((row.kind === "assistant" || row.kind === "reasoning") && row.streaming) {
      changed = true;
      return { ...row, streaming: false };
    }
    return row;
  });
  return changed ? next : rows;
}

function appendRow(
  state: SessionState,
  prefix: string,
  build: (id: string) => Row,
): SessionState {
  const id = prefix + "-" + state.nextRowId;
  return { ...state, rows: [...state.rows, build(id)], nextRowId: state.nextRowId + 1 };
}

function appendNotice(state: SessionState, message: string): SessionState {
  return appendRow(state, "notice", (id) => ({ kind: "notice", id, message }));
}

function appendError(state: SessionState, message: string): SessionState {
  return appendRow(state, "error", (id) => ({ kind: "error", id, message }));
}

/** Append a local notice row (used for client-side confirmations). */
export function addNotice(state: SessionState, message: string): SessionState {
  return appendNotice(state, message);
}

function appendUser(state: SessionState, text: string, local = false): SessionState {
  return appendRow(state, local ? "user-local" : "user", (id) => ({
    kind: "user",
    id,
    text,
    local,
  }));
}

export function addOptimisticUser(
  state: SessionState,
  text: string,
): { state: SessionState; id: string } {
  const id = "user-local-" + state.nextRowId;
  return {
    id,
    state: {
      ...state,
      nextRowId: state.nextRowId + 1,
      rows: [...state.rows, { kind: "user", id, text, local: true }],
    },
  };
}

export function removeRow(state: SessionState, id: string): SessionState {
  const rows = state.rows.filter((row) => row.id !== id);
  return rows.length === state.rows.length ? state : { ...state, rows };
}

function appendDelta(
  state: SessionState,
  kind: "assistant" | "reasoning",
  delta: string,
): SessionState {
  if (!delta) return state;
  const rows = state.rows;
  const last = rows[rows.length - 1];
  if (last && last.kind === kind && last.streaming) {
    const next = rows.slice();
    next[next.length - 1] = { ...last, text: last.text + delta };
    return { ...state, rows: next, streaming: true, running: true };
  }
  const id = kind + "-" + state.nextRowId;
  const row: Row =
    kind === "assistant"
      ? { kind: "assistant", id, text: delta, streaming: true }
      : { kind: "reasoning", id, text: delta, streaming: true };
  return {
    ...state,
    rows: [...finishStreaming(rows), row],
    nextRowId: state.nextRowId + 1,
    streaming: true,
    running: true,
  };
}

function finalizeAssistant(state: SessionState, text: string): SessionState {
  const rows = state.rows;
  const last = rows[rows.length - 1];
  if (last && last.kind === "assistant" && last.streaming) {
    if (!text) return { ...state, rows: finishStreaming(rows) };
    const next = rows.slice();
    next[next.length - 1] = { ...last, text, streaming: false };
    return { ...state, rows: next };
  }
  if (!text) return { ...state, rows: finishStreaming(rows) };
  return {
    ...state,
    rows: [
      ...finishStreaming(rows),
      { kind: "assistant", id: "assistant-" + state.nextRowId, text },
    ],
    nextRowId: state.nextRowId + 1,
  };
}

function mergeEdits(state: SessionState, incoming: EditFile[]): SessionState {
  if (!incoming.length) return state;
  const current = state.edits.slice();
  for (const edit of incoming) {
    const index = current.findIndex((item) => item.path === edit.path);
    if (index >= 0) current[index] = edit;
    else current.push(edit);
  }
  return { ...state, edits: current };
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
    status: "running",
    edits: [],
  };
  return {
    ...state,
    rows: [...finishStreaming(state.rows), row],
    nextRowId: state.nextRowId + 1,
    running: true,
    streaming: true,
  };
}

function applyToolFinished(state: SessionState, data: Record<string, any>): SessionState {
  const callId = String(data.call_id ?? "");
  const statusCode = Number(data.status ?? 0);
  const incoming = normalizeEdits(data.edits);
  const status: ToolStatus = statusCode === 0 ? "success" : "error";
  const patch = (row: ToolRow): ToolRow => ({
    ...row,
    tool: row.tool || String(data.tool ?? "tool"),
    action: row.action || String(data.action ?? ""),
    status,
    exitCode: statusCode,
    durationMs: Number(data.duration_ms ?? 0),
    outputPreview: clip(String(data.output_preview ?? ""), payloadLimits.toolOutput),
    conflict: !!data.conflict,
    table: normalizeTable(data.table) ?? row.table,
    edits: incoming,
  });
  const index = state.rows.findIndex((row) => row.kind === "tool" && row.callId === callId);
  let rows = state.rows;
  let nextRowId = state.nextRowId;
  if (index >= 0) {
    const copy = state.rows.slice();
    copy[index] = patch(copy[index] as ToolRow);
    rows = copy;
  } else {
    rows = [
      ...state.rows,
      patch({
        kind: "tool",
        id: "tool-" + state.nextRowId,
        callId,
        tool: String(data.tool ?? "tool"),
        action: String(data.action ?? ""),
        description: "",
        code: "",
        status,
        edits: [],
      }),
    ];
    nextRowId += 1;
  }
  return mergeEdits({ ...state, rows, nextRowId }, incoming);
}

function applyUserCell(state: SessionState, data: Record<string, any>): SessionState {
  const statusCode = Number(data.status ?? 0);
  const row: ToolRow = {
    kind: "tool",
    id: "cell-" + state.nextRowId,
    callId: String(data.call_id ?? "cell-" + state.nextRowId),
    tool: String(data.tool ?? "tool"),
    action: "run",
    description: "Run cell",
    code: clip(String(data.code ?? ""), payloadLimits.toolCode),
    status: statusCode === 0 ? "success" : "error",
    exitCode: statusCode,
    durationMs: Number(data.duration_ms ?? 0),
    outputPreview: clip(String(data.output ?? ""), payloadLimits.toolOutput),
    table: normalizeTable(data.table),
    edits: [],
  };
  return {
    ...state,
    rows: [...finishStreaming(state.rows), row],
    nextRowId: state.nextRowId + 1,
  };
}

const PEER_PROMPT_PREFIX = "[peer message from ";

/** Parse the `[peer message from X]\n...` user prompt written when a peer
 * message wakes a turn; returns the sender label and body. */
function parsePeerPrompt(text: string): { from: string; text: string } | null {
  if (!text.startsWith(PEER_PROMPT_PREFIX)) return null;
  const rest = text.slice(PEER_PROMPT_PREFIX.length);
  const split = rest.indexOf("]\n");
  if (split < 0) return null;
  const from = rest.slice(0, split).trim();
  if (!from) return null;
  return { from, text: rest.slice(split + 2) };
}

/** Sender label for a peer message, matching the TUI's presenter. */
function peerLabel(message: Record<string, any>): string {
  const name = String(message.from_name ?? "").trim();
  if (name) return name;
  const from = String(message.from ?? "");
  return from.slice(0, 8);
}

function historyRows(snapshot: SessionSnapshot): { rows: Row[]; nextRowId: number } {
  const items = snapshot.history?.transcript_items ?? [];
  const rows: Row[] = [];
  const tools = new Map<string, number>();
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
    if (item.type === "reasoning") {
      const summary = Array.isArray(item.summary)
        ? item.summary
            .map((part: any) => (part && typeof part === "object" ? String(part.text ?? "") : String(part ?? "")))
            .filter(Boolean)
            .join("\n")
        : "";
      const text = (summary || textFromContent(item.content)).trim();
      if (text) {
        rows.push({ kind: "reasoning", id: "history-" + historyIndex++, text });
      }
      continue;
    }
    if (item.type === "message" && (item.role === "user" || item.role === "assistant")) {
      const text = textFromContent(item.content).trim();
      if (!text) continue;
      const peer = item.role === "user" ? parsePeerPrompt(text) : null;
      if (peer) {
        rows.push({
          kind: "peer",
          id: "history-" + historyIndex++,
          from: peer.from,
          text: peer.text,
        });
        continue;
      }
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
      nextRowId: 1,
    };
  }
  return { rows, nextRowId: 1 };
}

export function stateFromSnapshot(snapshot: SessionSnapshot, cursor: number): SessionState {
  const { rows, nextRowId } = historyRows(snapshot);
  const jobs: WireJob[] = parseJobs(snapshot.jobs_running);
  return {
    sessionId: snapshot.session_id,
    title: snapshot.title || "New session",
    cwd: snapshot.cwd || "",
    running: !!snapshot.running,
    streaming: !!snapshot.running,
    rows,
    edits: editsFromHistory(snapshot.history?.edits),
    lastSeq: cursor || 0,
    nextRowId,
    model: snapshot.model ?? null,
    effort: snapshot.effort ?? null,
    tool: snapshot.tool || "auto",
    tools: Array.isArray(snapshot.tools) ? snapshot.tools.map(String) : [],
    contextTokens: 0,
    contextWindow: snapshot.context_window_override ?? null,
    costUsd: null,
    inputTokens: 0,
    outputTokens: 0,
    cachedTokens: 0,
    jobs,
    peerAlerts: Array.isArray(snapshot.peer_alerts) ? snapshot.peer_alerts.map(String) : [],
    shownPeerIds: [],
  };
}

function applyAgent(state: SessionState, event: Record<string, any>): SessionState {
  if (!event || typeof event !== "object") return state;
  const key = Object.keys(event)[0] ?? "";
  const data = (event as Record<string, any>)[key] ?? {};
  switch (key) {
    case "TurnStarted":
      return { ...state, running: true, streaming: true };
    case "UserMessage": {
      const text = String(data.text ?? "");
      if (!text) return state;
      const peer = parsePeerPrompt(text);
      if (peer) {
        const duplicate = state.rows.some(
          (row) => row.kind === "peer" && row.from === peer.from && row.text === peer.text,
        );
        if (duplicate) return state;
        return appendRow(state, "peer", (id) => ({
          kind: "peer",
          id,
          from: peer.from,
          text: peer.text,
        }));
      }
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
      return appendDelta(state, "assistant", String(data.delta ?? ""));
    case "ReasoningDelta":
      return appendDelta(state, "reasoning", String(data.delta ?? ""));
    case "AssistantMessage":
      return finalizeAssistant(state, String(data.text ?? ""));
    case "ToolStarted":
      return applyToolStarted(state, data);
    case "ToolFinished":
      return applyToolFinished(state, data);
    case "UsageUpdated": {
      const usage = data.usage && typeof data.usage === "object" ? data.usage : {};
      const window = Number(data.context_window ?? 0);
      const cost = data.cost_usd === null || data.cost_usd === undefined
        ? state.costUsd
        : Number(data.cost_usd);
      return {
        ...state,
        contextTokens: Number(data.context_tokens ?? state.contextTokens),
        contextWindow: window > 0 ? window : state.contextWindow,
        costUsd: Number.isFinite(cost as number) ? (cost as number) : state.costUsd,
        inputTokens: Number(usage.input_tokens ?? state.inputTokens),
        outputTokens: Number(usage.output_tokens ?? state.outputTokens),
        cachedTokens: Number(usage.cached_tokens ?? state.cachedTokens),
      };
    }
    case "EffortChanged":
      return { ...state, effort: data.effort === null || data.effort === undefined ? null : String(data.effort) };
    case "ContextEdited": {
      if (data.error) {
        return appendError(state, String(data.error));
      }
      const before = Number(data.before_items ?? 0);
      const after = Number(data.after_items ?? 0);
      const beforeTokens = Number(data.before_tokens ?? 0);
      const afterTokens = Number(data.after_tokens ?? 0);
      const message =
        "Context " +
        (data.accepted === false ? "edit rejected" : "edited") +
        " (" + before + " → " + after + " items, " +
        beforeTokens + " → " + afterTokens + " tokens)";
      return appendNotice(state, message);
    }
    case "Notice":
      return data.message ? appendNotice(state, String(data.message)) : state;
    case "PeerConflict":
      return appendError(state, String(data.message ?? "Peer conflict"));
    case "Error": {
      const withError = appendError(state, String(data.message ?? "error"));
      return {
        ...withError,
        running: false,
        streaming: false,
        rows: finishStreaming(withError.rows),
      };
    }
    case "TurnFinished":
      return { ...state, running: false, streaming: false, rows: finishStreaming(state.rows) };
    default:
      return state;
  }
}

function applyEvent(state: SessionState, event: Record<string, any>): SessionState {
  if (!event || typeof event !== "object") return state;
  switch (event.type) {
    case "agent":
      return applyAgent(state, event.event);
    case "user_cell":
      return event.cell ? applyUserCell(state, event.cell) : state;
    case "jobs_changed":
      return { ...state, jobs: parseJobs(event.running) };
    case "peers_changed": {
      const messages = Array.isArray(event.messages) ? event.messages : [];
      const alerts = messages.slice(-5).map((message: any) => {
        const from = String(message.from_name || message.from || "peer");
        return from + ": " + String(message.text ?? "");
      });
      // Project newly arrived peer messages into the thread like user
      // messages, skipping ids already shown and duplicates of history rows
      // parsed from the transcript.
      const shown = new Set(state.shownPeerIds);
      let rows = state.rows;
      let nextRowId = state.nextRowId;
      for (const message of messages) {
        if (!message || typeof message !== "object") continue;
        const id = String(message.id ?? "");
        if (!id || shown.has(id)) continue;
        shown.add(id);
        const from = peerLabel(message);
        const text = String(message.text ?? "");
        const already = rows.some(
          (row) => row.kind === "peer" && row.from === from && row.text === text,
        );
        if (already) continue;
        rows = [...rows, { kind: "peer", id: "peer-" + nextRowId++, from, text }];
      }
      return {
        ...state,
        rows,
        nextRowId,
        peerAlerts: alerts,
        shownPeerIds: [...shown],
      };
    }
    case "turn_finished": {
      if (event.error) {
        const withError = appendError(state, String(event.error));
        return {
          ...withError,
          running: false,
          streaming: false,
          rows: finishStreaming(withError.rows),
        };
      }
      return { ...state, running: false, streaming: false, rows: finishStreaming(state.rows) };
    }
    default:
      return state;
  }
}

export function reduceEnvelope(state: SessionState, envelope: EventEnvelope): SessionState {
  const seq = Number(envelope.seq ?? 0);
  if (seq && seq <= state.lastSeq) return state;
  const next = applyEvent(state, envelope.event);
  const lastSeq = Math.max(state.lastSeq, seq);
  if (next === state) return lastSeq === state.lastSeq ? state : { ...state, lastSeq };
  return next.lastSeq === lastSeq ? next : { ...next, lastSeq };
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
  let lastSeq = current.lastSeq;

  const flush = () => {
    if (pendingKind && pendingText) {
      current = appendDelta(current, pendingKind, pendingText);
    }
    pendingKind = null;
    pendingText = "";
  };

  for (const envelope of envelopes) {
    const seq = Number(envelope.seq ?? 0);
    if (seq && seq <= lastSeq) continue;
    const event = envelope.event;
    const agent = event && event.type === "agent" ? event.event : null;
    const key = agent && typeof agent === "object" ? (Object.keys(agent)[0] ?? "") : "";
    if (key === "TextDelta" || key === "ReasoningDelta") {
      const kind = key === "TextDelta" ? "assistant" : "reasoning";
      if (pendingKind && pendingKind !== kind) flush();
      const data = (agent as Record<string, any>)[key] ?? {};
      pendingKind = kind;
      pendingText += String(data.delta ?? "");
      lastSeq = Math.max(lastSeq, seq);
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

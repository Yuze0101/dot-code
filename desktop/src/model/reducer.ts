import type {
  EditFile,
  EventEnvelope,
  Row,
  SessionSnapshot,
  SessionState,
  ThinkingBlockInfo,
  ToolRow,
  ToolStatus,
  TurnMeta,
  TurnMetric,
  TurnThinkingInfo,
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
    title: "New thread",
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
    turnMeta: {},
    currentTurnKey: null,
    pendingTurnStartMs: null,
  };
}

function setTurnMeta(
  state: SessionState,
  key: string,
  patch: Partial<TurnMeta>,
): SessionState {
  const previous = state.turnMeta[key] ?? {};
  return {
    ...state,
    turnMeta: {
      ...state.turnMeta,
      [key]: { ...previous, ...patch },
    },
  };
}

function beginTurnAnchor(
  state: SessionState,
  key: string,
  startedAtMs?: number,
): SessionState {
  const start =
    startedAtMs !== undefined
      ? startedAtMs
      : state.pendingTurnStartMs !== null
        ? state.pendingTurnStartMs
        : undefined;
  const next: SessionState = {
    ...state,
    currentTurnKey: key,
    pendingTurnStartMs: null,
  };
  if (start === undefined || start === null) return next;
  return setTurnMeta(next, key, {
    startedAtMs: start,
    durationMs: undefined,
    status: "running",
  });
}

function finishTurnMeta(
  state: SessionState,
  timestampMs: number,
  status: string,
  showWorkedHeader = false,
): SessionState {
  const key = state.currentTurnKey ?? "__start";
  const previous = state.turnMeta[key] ?? {};
  let duration = previous.durationMs ?? 0;
  if (
    timestampMs > 0 &&
    previous.startedAtMs !== undefined &&
    timestampMs >= previous.startedAtMs
  ) {
    duration = timestampMs - previous.startedAtMs;
  }
  const patch: Partial<TurnMeta> = {
    durationMs: duration,
    status,
  };
  if (showWorkedHeader || previous.showWorkedHeader) {
    patch.showWorkedHeader = true;
  }
  return setTurnMeta(state, key, patch);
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
  const next = appendRow(state, local ? "user-local" : "user", (id) => ({
    kind: "user",
    id,
    text,
    local,
  }));
  const anchor = next.rows[next.rows.length - 1]?.id;
  return anchor ? beginTurnAnchor(next, anchor) : next;
}

export function addOptimisticUser(
  state: SessionState,
  text: string,
): { state: SessionState; id: string } {
  const id = "user-local-" + state.nextRowId;
  const appended: SessionState = {
    ...state,
    nextRowId: state.nextRowId + 1,
    rows: [...state.rows, { kind: "user", id, text, local: true }],
  };
  return { id, state: beginTurnAnchor(appended, id) };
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
  const callId = String(data.call_id ?? "");
  const row: ToolRow = {
    kind: "tool",
    id: callId ? "tool-" + callId : "tool-" + state.nextRowId,
    callId,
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
        id: callId ? "tool-" + callId : "tool-" + state.nextRowId,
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
  const callId = String(data.call_id ?? "");
  const row: ToolRow = {
    kind: "tool",
    id: callId ? "cell-" + callId : "cell-" + state.nextRowId,
    callId: callId || "cell-" + state.nextRowId,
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

interface HistoryProjection {
  rows: Row[];
  nextRowId: number;
  turnMeta: Record<string, TurnMeta>;
  currentTurnKey: string | null;
}

function isHistoryBoundary(row: Row): boolean {
  return row.kind === "user" || row.kind === "peer";
}

function injectThinking(
  segment: Row[],
  blocks: ThinkingBlockInfo[],
  turnIndex: number,
): Row[] {
  if (!blocks.length) return segment;
  const out: Row[] = [];
  let cellsSeen = 0;
  let blockIndex = 0;
  const pushBlocks = () => {
    while (
      blockIndex < blocks.length &&
      Number(blocks[blockIndex]?.after_calls ?? 0) <= cellsSeen
    ) {
      const text = String(blocks[blockIndex]?.text ?? "").trim();
      if (text) {
        out.push({
          kind: "reasoning",
          id: "history-thinking-" + turnIndex + "-" + blockIndex,
          text,
        });
      }
      blockIndex += 1;
    }
  };
  for (const row of segment) {
    pushBlocks();
    out.push(row);
    if (row.kind === "tool") cellsSeen += 1;
  }
  while (blockIndex < blocks.length) {
    const text = String(blocks[blockIndex]?.text ?? "").trim();
    if (text) {
      out.push({
        kind: "reasoning",
        id: "history-thinking-" + turnIndex + "-" + blockIndex,
        text,
      });
    }
    blockIndex += 1;
  }
  return out;
}

function historyRows(snapshot: SessionSnapshot): HistoryProjection {
  const items = snapshot.history?.transcript_items ?? [];
  const editsMap = snapshot.history?.edits ?? {};
  const metrics: TurnMetric[] = Array.isArray(snapshot.history?.metrics)
    ? snapshot.history!.metrics
    : [];
  const thinking: TurnThinkingInfo[] = Array.isArray(snapshot.history?.thinking)
    ? snapshot.history!.thinking
    : [];
  const parsed: Row[] = [];
  const tools = new Map<string, number>();
  let transcriptIndex = 0;
  for (const raw of items) {
    const itemIndex = transcriptIndex++;
    if (!raw || typeof raw !== "object") continue;
    const item = raw as Record<string, any>;
    if (item.type === "function_call") {
      const args = parseArgs(item.arguments);
      const callId = String(item.call_id ?? "call-" + itemIndex);
      const action = String(args.action ?? "");
      const editList =
        action === "inspect" ? [] : normalizeEdits((editsMap as Record<string, unknown>)[callId]);
      const row: ToolRow = {
        kind: "tool",
        id: "tool-" + callId,
        callId,
        tool: String(item.name ?? args.tool ?? "tool"),
        action,
        description: String(args.description ?? ""),
        code: clip(String(args.code ?? ""), payloadLimits.toolCode),
        status: "success",
        exitCode: 0,
        edits: editList,
      };
      tools.set(callId, parsed.length);
      parsed.push(row);
      continue;
    }
    if (item.type === "function_call_output") {
      const callId = String(item.call_id ?? "");
      const index = tools.get(callId);
      if (index !== undefined) {
        const row = parsed[index];
        if (row && row.kind === "tool") {
          const output = String(item.output ?? "");
          const conflict = output.startsWith("[conflict]");
          const failed =
            output.startsWith("[exit status") ||
            conflict ||
            output.startsWith("[worker error]") ||
            output.startsWith("[invalid editing paths]");
          let edits = row.edits;
          if (row.action !== "inspect" && edits.length === 0) {
            edits = normalizeEdits((editsMap as Record<string, unknown>)[callId]);
          }
          parsed[index] = {
            ...row,
            status: failed ? "error" : "success",
            exitCode: failed ? 1 : 0,
            conflict,
            outputPreview: clip(
              conflict
                ? output
                    .split("\n")
                    .slice(1)
                    .join("\n")
                    .trim()
                : output,
              payloadLimits.toolOutput,
            ),
            edits,
          };
        }
      }
      continue;
    }
    if (item.type === "reasoning") {
      const summary = Array.isArray(item.summary)
        ? item.summary
            .map((part: any) =>
              part && typeof part === "object" ? String(part.text ?? "") : String(part ?? ""),
            )
            .filter(Boolean)
            .join("\n")
        : "";
      const text = (summary || textFromContent(item.content)).trim();
      if (text) {
        parsed.push({ kind: "reasoning", id: "history-reasoning-" + itemIndex, text });
      }
      continue;
    }
    if (item.type === "message" && (item.role === "user" || item.role === "assistant")) {
      const text = textFromContent(item.content).trim();
      if (!text) continue;
      const peer = item.role === "user" ? parsePeerPrompt(text) : null;
      if (peer) {
        parsed.push({
          kind: "peer",
          id: "history-peer-" + itemIndex,
          from: peer.from,
          text: peer.text,
        });
        continue;
      }
      if (item.role === "assistant") {
        const previous = parsed[parsed.length - 1];
        if (previous && previous.kind === "assistant") {
          parsed[parsed.length - 1] = { ...previous, text: previous.text + text };
          continue;
        }
      }
      parsed.push({
        kind: item.role === "user" ? "user" : "assistant",
        id: (item.role === "user" ? "history-user-" : "history-assistant-") + itemIndex,
        text,
      });
    }
  }

  const rows: Row[] = [];
  const turnMeta: Record<string, TurnMeta> = {};
  let anchor = "__start";
  let lastBoundary: string | null = null;
  let metricIndex = 0;
  let turnIndex = 0;
  let segment: Row[] = [];

  const flushSegment = () => {
    if (segment.length === 0) return;
    const metric = metrics[metricIndex];
    const startedAt = metric?.started_at_ms;
    const blocks =
      startedAt !== undefined
        ? (thinking.find((entry) => entry.started_at_ms === startedAt)?.blocks ?? [])
        : [];
    const withThinking = injectThinking(segment, blocks, turnIndex);
    rows.push(...withThinking);
    if (metric) {
      turnMeta[anchor] = {
        startedAtMs: startedAt,
        durationMs: metric.duration_ms,
        status: metric.status || "completed",
      };
    }
    metricIndex += 1;
    turnIndex += 1;
    segment = [];
  };

  for (const row of parsed) {
    if (isHistoryBoundary(row)) {
      flushSegment();
      rows.push(row);
      anchor = row.id;
      lastBoundary = row.id;
    } else {
      segment.push(row);
    }
  }
  flushSegment();

  let visible = rows;
  if (rows.length > MAX_HISTORY_ROWS) {
    let start = rows.length - MAX_HISTORY_ROWS;
    const nextBoundary = rows.findIndex(
      (row, index) => index >= start && isHistoryBoundary(row),
    );
    if (nextBoundary >= 0 && rows.length - nextBoundary <= MAX_HISTORY_ROWS * 2) {
      start = nextBoundary;
    }
    const hidden = start;
    visible = [
      {
        kind: "notice",
        id: "history-hidden",
        message: hidden + " earlier rows hidden (latest " + MAX_HISTORY_ROWS + " shown)",
      },
      ...rows.slice(start),
    ];
  }
  return {
    rows: visible,
    nextRowId: 1,
    turnMeta,
    currentTurnKey: lastBoundary,
  };
}

/** Stable logical identity of a timeline row independent of its temporary id.
 * Used to keep previously mounted rows (and their expand/scroll state) keyed
 * to the same element when a snapshot refresh replaces history rows. */
function rowIdentity(row: Row): string {
  switch (row.kind) {
    case "tool":
      return "tool\0" + row.callId;
    case "user":
      return "user\0" + row.text;
    case "peer":
      return "peer\0" + row.from + "\0" + row.text.trim();
    case "assistant":
      return "assistant\0" + row.text;
    case "reasoning":
      return "reasoning\0" + row.text.trim();
    case "error":
      return "error\0" + row.message;
    case "notice":
      return "notice\0" + row.message;
    case "queued":
      return "queued\0" + row.text;
  }
}

/** Adopt the ids of matching rows from the previous state so a snapshot
 * refresh (reconnect) does not remount unchanged thread elements. Returns the
 * old-id -> adopted-id map for remapping turn metadata anchored on row ids. */
function adoptPreviousRowIds(
  rows: Row[],
  previous: SessionState,
): { rows: Row[]; ids: Map<string, string> } {
  const queues = new Map<string, Row[]>();
  for (const row of previous.rows) {
    if (row.kind === "queued") continue;
    const key = rowIdentity(row);
    const queue = queues.get(key);
    if (queue) queue.push(row);
    else queues.set(key, [row]);
  }
  const ids = new Map<string, string>();
  let changed = false;
  const next = rows.map((row) => {
    if (row.kind === "queued") return row;
    const prev = queues.get(rowIdentity(row))?.shift();
    if (!prev || prev.id === row.id) return row;
    ids.set(row.id, prev.id);
    changed = true;
    return { ...row, id: prev.id } as Row;
  });
  return { rows: changed ? next : rows, ids };
}

export function stateFromSnapshot(
  snapshot: SessionSnapshot,
  cursor: number,
  previous?: SessionState,
): SessionState {
  const projection = historyRows(snapshot);
  const jobs: WireJob[] = parseJobs(snapshot.jobs_running);
  let rows = projection.rows;
  let turnMeta = projection.turnMeta;
  let currentTurnKey = projection.currentTurnKey;
  let nextRowId = projection.nextRowId;
  if (previous && previous.sessionId === snapshot.session_id) {
    // A snapshot refresh can omit peer wake rows that arrived live (recent
    // transcript history is capped). Keep their relative order ahead of the new
    // history rows instead of letting them reappear at the bottom.
    const adopted = adoptPreviousRowIds(rows, previous);
    rows = adopted.rows;
    if (adopted.ids.size > 0) {
      const remapped: Record<string, TurnMeta> = {};
      for (const [key, meta] of Object.entries(turnMeta)) {
        remapped[adopted.ids.get(key) ?? key] = meta;
      }
      turnMeta = remapped;
      if (currentTurnKey) {
        currentTurnKey = adopted.ids.get(currentTurnKey) ?? currentTurnKey;
      }
    }
    const historyPeerKeys = new Set(
      rows
        .filter((row): row is Extract<Row, { kind: "peer" }> => row.kind === "peer")
        .map((row) => row.from + "\0" + row.text.trim()),
    );
    const missing: Row[] = [];
    for (const row of previous.rows) {
      if (row.kind !== "peer") continue;
      const key = row.from + "\0" + row.text.trim();
      if (!historyPeerKeys.has(key)) {
        missing.push(row);
        historyPeerKeys.add(key);
      }
    }
    if (missing.length) rows = [...missing, ...rows];
    // Never hand out an id that was already used earlier in this session: a
    // cached message element must not be adopted by a different row.
    nextRowId = Math.max(previous.nextRowId, projection.nextRowId);
  }
  return {
    sessionId: snapshot.session_id,
    title: snapshot.title || "New thread",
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
    turnMeta,
    currentTurnKey,
    pendingTurnStartMs: null,
  };
}

function appendPeer(
  state: SessionState,
  from: string,
  text: string,
  startedAtMs?: number,
): SessionState {
  const next = appendRow(state, "peer", (id) => ({
    kind: "peer",
    id,
    from,
    text,
  }));
  const anchor = next.rows[next.rows.length - 1]?.id;
  return anchor ? beginTurnAnchor(next, anchor, startedAtMs) : next;
}

function applyAgent(
  state: SessionState,
  event: Record<string, any>,
  timestampMs = 0,
): SessionState {
  if (!event || typeof event !== "object") return state;
  const key = Object.keys(event)[0] ?? "";
  const data = (event as Record<string, any>)[key] ?? {};
  switch (key) {
    case "TurnStarted": {
      const startedAt = Number(data.started_at_ms ?? 0) || timestampMs || Date.now();
      const base: SessionState = { ...state, running: true, streaming: true };
      const currentKey = state.currentTurnKey;
      const current = currentKey ? state.turnMeta[currentKey] : undefined;
      if (currentKey && (!current || current.status === "running")) {
        return setTurnMeta(base, currentKey, {
          startedAtMs: startedAt,
          durationMs: undefined,
          status: "running",
        });
      }
      return { ...base, pendingTurnStartMs: startedAt };
    }
    case "UserMessage": {
      const text = String(data.text ?? "");
      if (!text) return state;
      const peer = parsePeerPrompt(text);
      if (peer) {
        const duplicate = state.rows.some(
          (row) => row.kind === "peer" && row.from === peer.from && row.text === peer.text,
        );
        if (duplicate) return state;
        // Like the TUI's push_peer_message: a peer wake closes the current
        // work block and starts a fresh turn below the peer row.
        const now = timestampMs || Date.now();
        const prior = state.running
          ? finishTurnMeta(state, now, "completed", true)
          : state;
        return reconcilePeerRows(appendPeer(prior, peer.from, peer.text, now));
      }
      const rows = state.rows;
      const localIndex = rows.findIndex(
        (row) => row.kind === "user" && row.local && row.text === text,
      );
      if (localIndex >= 0) {
        const copy = rows.slice();
        const row = copy[localIndex];
        if (row.kind === "user") copy[localIndex] = { ...row, text, local: false };
        return {
          ...state,
          rows: copy,
          currentTurnKey: row.id,
          ...(state.pendingTurnStartMs !== null
            ? {
                pendingTurnStartMs: null,
                turnMeta: {
                  ...state.turnMeta,
                  [row.id]: {
                    ...(state.turnMeta[row.id] ?? {}),
                    startedAtMs: state.pendingTurnStartMs,
                    durationMs: undefined,
                    status: "running",
                  },
                },
              }
            : {}),
        };
      }
      return appendUser(state, text);
    }
    case "Steer": {
      const text = String(data.text ?? "");
      if (!text) return state;
      const now = timestampMs || Date.now();
      const prior = finishTurnMeta(state, now, "completed", true);
      const appended = appendUser(prior, text);
      const anchor = appended.currentTurnKey;
      return anchor ? beginTurnAnchor(appended, anchor, now) : appended;
    }
    case "Queued": {
      const text = String(data.text ?? "");
      if (!text) return state;
      const now = timestampMs || Date.now();
      const prior = finishTurnMeta(state, now, "completed", true);
      const appended = appendRow(prior, "queued", (id) => ({ kind: "queued", id, text }));
      const anchor = appended.rows[appended.rows.length - 1]?.id;
      return anchor ? beginTurnAnchor(appended, anchor, now) : appended;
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
      const stopped: SessionState = {
        ...withError,
        running: false,
        streaming: false,
        rows: finishStreaming(withError.rows),
      };
      return finishTurnMeta(stopped, timestampMs, "error");
    }
    case "TurnFinished": {
      const stopped: SessionState = {
        ...state,
        running: false,
        streaming: false,
        rows: finishStreaming(state.rows),
      };
      return finishTurnMeta(
        stopped,
        timestampMs,
        String(data.status ?? "completed"),
      );
    }
    default:
      return state;
  }
}

function applyEvent(
  state: SessionState,
  event: Record<string, any>,
  timestampMs = 0,
): SessionState {
  if (!event || typeof event !== "object") return state;
  switch (event.type) {
    case "agent":
      return applyAgent(state, event.event, timestampMs);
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
      // Peer wake turns arrive in transcript.json in chronological order as
      // `[peer message from X]` user prompts; historyRows projects them into
      // in-place peer rows. peers_changed only records the message ids so we
      // do not append duplicates at the bottom of the thread.
      const shown = new Set(state.shownPeerIds);
      for (const message of messages) {
        if (!message || typeof message !== "object") continue;
        const id = String(message.id ?? "");
        if (id) shown.add(id);
      }
      return {
        ...reconcilePeerRows(state),
        peerAlerts: alerts,
        shownPeerIds: [...shown],
      };
    }
    case "turn_finished": {
      let next = state;
      if (event.error) next = appendError(next, String(event.error));
      const stopped: SessionState = {
        ...next,
        running: false,
        streaming: false,
        rows: finishStreaming(next.rows),
      };
      const status = String(
        event.status ?? (event.error ? "error" : "completed"),
      );
      return finishTurnMeta(stopped, timestampMs, status);
    }
    default:
      return state;
  }
}

export function reduceEnvelope(state: SessionState, envelope: EventEnvelope): SessionState {
  const seq = Number(envelope.seq ?? 0);
  if (seq && seq <= state.lastSeq) return state;
  const next = applyEvent(state, envelope.event, Number(envelope.timestamp_ms ?? 0));
  const lastSeq = Math.max(state.lastSeq, seq);
  if (next === state) return lastSeq === state.lastSeq ? state : { ...state, lastSeq };
  return next.lastSeq === lastSeq ? next : { ...next, lastSeq };
}

/** Peers wake turns can arrive twice: once from peers_changed and once as a
 * `[peer message from X]` UserMessage. The canonical chronological order comes
 * from the transcript snapshot; this removes duplicates and keeps peer rows in
 * their transcript order when a snapshot refresh brings them in. */
function reconcilePeerRows(state: SessionState): SessionState {
  const rows = state.rows;
  const seen = new Set<string>();
  let changed = false;
  const deduped: Row[] = [];
  for (const row of rows) {
    if (row.kind === "peer") {
      const key = row.from + "\0" + row.text.trim();
      if (seen.has(key)) {
        changed = true;
        continue;
      }
      seen.add(key);
    }
    deduped.push(row);
  }
  return changed ? { ...state, rows: deduped } : state;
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

import { computed, signal } from "nsh";
import { currentWindow } from "nsh/desktop";
import type {
  ConnectionState,
  EventEnvelope,
  RestoredUsage,
  Row,
  SessionMeta,
  SessionSnapshot,
  SessionState,
} from "../model/types";
import {
  addNotice,
  addOptimisticUser,
  initialState,
  reduceEnvelopes,
  removeRow,
  stateFromSnapshot,
} from "../model/reducer";
import { messageOf } from "../model/protocol";
import * as daemon from "./daemon";
import {
  clearContext,
  clearJobs,
  clearStats,
  clearWorkspaceFiles,
  loadContext,
  loadJobTail,
  loadJobs,
  loadModels,
  loadStats,
  loadWorkspaceFiles,
  models,
  modelsError,
  stats,
} from "./catalog";
import {
  composerAttachments,
  input,
  openPalette,
  resetSessionUi,
  setPanelOpen,
  setRightTab,
} from "./ui";
import { composeTextWithAttachments, wireImages } from "../model/composer";
import { draftPicks, loadDraftPicks, rememberDraftPick } from "./settings";
import { DEFAULT_TOOL_MODES, effortForModel, effortLevels, resolveDraftPicks } from "../model/models";
import { sameSessionList } from "../model/sessions";
import { loadProjects } from "./projects";
import {
  commandHelpText,
  parseSlashCommand,
  parseWindowSize,
  swarmTaskPrompt,
  unknownSlashNotice,
} from "../model/slashCommands";

export const connection = signal<ConnectionState>({
  status: "connecting",
  error: "",
  home: "",
});
export const sessions = signal<SessionMeta[]>([]);
export const activeSessionId = signal<string | null>(null);
/** True while the user is on an unsaved local draft thread. */
export const draftActive = signal(false);
export const session = signal<SessionState>(initialState());
export const sessionLoading = signal(false);
export const sessionError = signal("");

/** Surface a client-side input/attachment error in the existing error line. */
export function addSessionError(message: string): void {
  sessionError.set(message);
}

// Fine-grained selectors keep streaming deltas from re-rendering the sidebar,
// chrome or workbench.
export const sessionTitle = computed(() => session().title);
export const sessionCwd = computed(() => session().cwd);
export const sessionRows = computed(() => session().rows);
/** Whether the active thread has any rows; flips far less often than rows change. */
export const sessionHasRows = computed(() => session().rows.length > 0);
export const sessionEdits = computed(() => session().edits);
export const sessionRunning = computed(() => session().running);
export const sessionTurnMeta = computed(() => session().turnMeta);
export const sessionStreaming = computed(() => session().streaming);
export const sessionBusy = computed(() => session().running || session().streaming);
export const sessionModel = computed(() => session().model);
export const sessionEffort = computed(() => session().effort);
export const sessionTool = computed(() => session().tool);
export const sessionTools = computed(() => session().tools);
export const sessionJobs = computed(() => session().jobs);
type QueuedRow = Extract<Row, { kind: "queued" }>;
let queuedCache: QueuedRow[] = [];
/** Queued follow-ups, kept reference-stable while the queue is unchanged so the
 * composer does not re-render on every streaming delta. */
export const sessionQueued = computed(() => {
  let next: QueuedRow[] | null = null;
  for (const row of session().rows) {
    if (row.kind !== "queued") continue;
    if (!next) next = [];
    next.push(row);
  }
  const result = next ?? [];
  if (
    result.length === queuedCache.length &&
    result.every((row, index) => row === queuedCache[index])
  ) {
    return queuedCache;
  }
  queuedCache = result;
  return result;
});
export const sessionPeerAlerts = computed(() => session().peerAlerts);
export const sessionContextTokens = computed(() => session().contextTokens);
export const sessionContextWindow = computed(() => session().contextWindow);
export const sessionCostUsd = computed(() => session().costUsd);
export const sessionContextPercent = computed(() => {
  const state = session();
  if (!state.contextWindow || state.contextWindow <= 0) return 0;
  return Math.min(100, Math.round((state.contextTokens / state.contextWindow) * 100));
});

const IDLE_WAIT_MS = 100;
const FRAME_WINDOW_MS = 16;
const MAX_EVENTS_PER_FRAME = 1_000;
const RECONNECT_DELAYS_MS = [250, 500, 1_000, 2_000, 4_000];

const CONNECT_RETRY_DELAYS_MS = [500, 1_000, 2_000, 4_000, 8_000];

let bootPromise: Promise<void> | null = null;
let generation = 0;
let connectRetryTimer: ReturnType<typeof setTimeout> | undefined;
let connectRetryAttempt = 0;

/** Errors that mean the daemon transport itself went away and needs a fresh
 * native connection rather than a logical retry. */
function isTransportError(error: unknown): boolean {
  const message = messageOf(error);
  return /daemon (write|read) failed|daemon closed the connection|not connected to the dot-code daemon|Broken pipe|os error (32|104|107|111)|ECONN/i.test(
    message,
  );
}

function clearConnectRetry(): void {
  if (connectRetryTimer !== undefined) {
    clearTimeout(connectRetryTimer);
    connectRetryTimer = undefined;
  }
  connectRetryAttempt = 0;
}

function scheduleConnectRetry(): void {
  if (connectRetryTimer !== undefined) return;
  const delay =
    CONNECT_RETRY_DELAYS_MS[Math.min(connectRetryAttempt, CONNECT_RETRY_DELAYS_MS.length - 1)];
  connectRetryAttempt += 1;
  connectRetryTimer = setTimeout(() => {
    connectRetryTimer = undefined;
    bootPromise = null;
    void bootstrap();
  }, delay);
}

/** Surface a broken transport and schedule a fresh connection attempt. */
function reportTransportFailure(error: unknown): string {
  const message = messageOf(error);
  sessionError.set(message);
  connection.update((current) => ({ ...current, status: "error", error: message }));
  bootPromise = null;
  scheduleConnectRetry();
  return message;
}

const usageBySession = new Map<string, RestoredUsage>();

function applyRestoredUsage(current: SessionState, usage: RestoredUsage): SessionState {
  return {
    ...current,
    contextTokens: usage.contextTokens,
    contextWindow: current.contextWindow ?? usage.contextWindow,
    costUsd: usage.costUsd ?? current.costUsd,
    inputTokens: usage.inputTokens,
    outputTokens: usage.outputTokens,
    cachedTokens: usage.cachedTokens,
  };
}

/** Replace the active session view from an authoritative snapshot. The meter
 * restores the last persisted turn usage from the daemon's stats records so
 * opening or switching sessions does not reset it to zero. */
function applySnapshot(snapshot: SessionSnapshot, cursor: number): void {
  const base = stateFromSnapshot(snapshot, cursor, session());
  const cached = usageBySession.get(snapshot.session_id);
  session.set(cached ? applyRestoredUsage(base, cached) : base);
  resetSessionUi();
  void loadStats(snapshot.session_id, (usage) => {
    usageBySession.set(snapshot.session_id, usage);
    if (session().sessionId !== snapshot.session_id) return;
    session.update((current) =>
      current.sessionId === snapshot.session_id ? applyRestoredUsage(current, usage) : current,
    );
  });
}

/** Adopt metadata-only snapshot fields (rename, model/effort/tool changes)
 * without discarding live rows or the event cursor. */
function adoptMetadata(snapshot: SessionSnapshot): void {
  session.update((current) => ({
    ...current,
    title: snapshot.title || current.title,
    cwd: snapshot.cwd || current.cwd,
    model: snapshot.model ?? null,
    effort: snapshot.effort ?? null,
    tool: snapshot.tool || current.tool,
    tools:
      Array.isArray(snapshot.tools) && snapshot.tools.length > 0
        ? snapshot.tools.map(String)
        : current.tools,
    contextWindow: snapshot.context_window_override ?? current.contextWindow,
  }));
  void refreshSessions();
}

/** Reconnect after the daemon socket drops: reconnect, refresh sessions, then
 * reattach to the active session and resume the event pump. */
async function recoverConnection(
  sessionId: string,
  gen: number,
  reason: string,
): Promise<boolean> {
  let attempt = 0;
  let lastError = reason;
  while (gen === generation && activeSessionId() === sessionId) {
    const delay = RECONNECT_DELAYS_MS[Math.min(attempt, RECONNECT_DELAYS_MS.length - 1)];
    attempt += 1;
    connection.update((current) => ({ ...current, status: "connecting", error: lastError }));
    try {
      await daemon.pause(delay);
    } catch {
      // best-effort backoff
    }
    if (gen !== generation || activeSessionId() !== sessionId) return false;
    try {
      const home = await daemon.connectDaemon();
      if (gen !== generation || activeSessionId() !== sessionId) return false;
      await refreshSessions();
      await loadProjects();
      await loadModels();
      if (gen !== generation || activeSessionId() !== sessionId) return false;
      const attach = await daemon.attachSession(sessionId);
      if (gen !== generation || activeSessionId() !== sessionId) return false;
      const actualId = attach.session_id || sessionId;
      if (actualId !== sessionId) activeSessionId.set(actualId);
      applySnapshot(attach.snapshot, attach.cursor);
      sessionError.set("");
      sessionLoading.set(false);
      clearConnectRetry();
      connection.update((current) => ({ ...current, home, status: "ready", error: "" }));
      return true;
    } catch (error) {
      lastError = messageOf(error);
      if (gen !== generation) return false;
    }
  }
  return false;
}

async function pumpEvents(sessionId: string, gen: number): Promise<void> {
  while (gen === generation && activeSessionId() === sessionId) {
    let first: EventEnvelope[];
    try {
      first = await daemon.readEvents(IDLE_WAIT_MS);
    } catch (error) {
      if (gen !== generation) return;
      const message = messageOf(error);
      connection.update((current) => ({ ...current, status: "error", error: message }));
      const recovered = await recoverConnection(sessionId, gen, message);
      if (!recovered || gen !== generation || activeSessionId() !== sessionId) return;
      continue;
    }
    if (gen !== generation || activeSessionId() !== sessionId) return;
    if (!first.length) continue;

    // Coalesce a frame's worth of events into one state commit: model streams
    // emit many tiny deltas, so one signal write per frame keeps layout work
    // bounded at ~60fps instead of one render per token.
    const batch = first.slice();
    const deadline = Date.now() + FRAME_WINDOW_MS;
    let transportError: unknown = null;
    while (batch.length < MAX_EVENTS_PER_FRAME) {
      const remaining = deadline - Date.now();
      if (remaining <= 1) break;
      let more: EventEnvelope[];
      try {
        more = await daemon.readEvents(remaining);
      } catch (error) {
        // The connection can also drop between reads in the coalescing loop;
        // keep it on the same recovery path as the first read instead of
        // letting an unhandled rejection kill the event pump.
        transportError = error;
        break;
      }
      if (gen !== generation || activeSessionId() !== sessionId) return;
      if (!more.length) break;
      batch.push(...more);
    }

    const relevant: EventEnvelope[] = [];
    let finished = false;
    let jobsChanged = false;
    let contextChanged = false;
    for (const envelope of batch) {
      if (envelope.session_id !== sessionId) continue;
      relevant.push(envelope);
      const event = envelope.event;
      if (event?.type === "turn_finished") finished = true;
      else if (event?.type === "jobs_changed") jobsChanged = true;
      else if (event?.type === "user_cell") contextChanged = true;
      else if (event?.type === "agent") {
        const kind = event.event && typeof event.event === "object"
          ? Object.keys(event.event)[0]
          : "";
        if (kind === "ContextEdited") contextChanged = true;
      }
    }
    if (!relevant.length) continue;

    const current = session();
    const next = reduceEnvelopes(current, relevant);
    if (next !== current) session.set(next);
    if (finished) {
      void refreshSessions();
      void loadStats(sessionId);
      void loadContext(sessionId);
      void loadJobs(sessionId);
      void loadWorkspaceFiles(sessionId);
    } else {
      if (jobsChanged) void loadJobs(sessionId);
      if (contextChanged) {
        void loadContext(sessionId);
        void loadStats(sessionId);
        void loadWorkspaceFiles(sessionId);
      }
    }
    if (transportError !== null) {
      const message = messageOf(transportError);
      connection.update((current) => ({ ...current, status: "error", error: message }));
      const recovered = await recoverConnection(sessionId, gen, message);
      if (!recovered || gen !== generation || activeSessionId() !== sessionId) return;
    }
  }
}

let runningPollTimer: ReturnType<typeof setTimeout> | undefined;

/** Store a fresh poll result only when it differs: identical lists are common
 * on every background poll, and replacing them would rebuild the sidebar. */
function storeSessions(next: SessionMeta[]): void {
  if (sameSessionList(sessions(), next)) return;
  sessions.set(next);
}

function stopRunningPoll(): void {
  if (runningPollTimer !== undefined) {
    clearTimeout(runningPollTimer);
    runningPollTimer = undefined;
  }
}

/** Refresh the thread list while a background session is still running, so
 * its sidebar spinner clears when the turn ends without us being attached. */
function syncRunningPoll(): void {
  const anyRunning = sessions().some((item) => item.running === true);
  if (!anyRunning) {
    stopRunningPoll();
    return;
  }
  if (runningPollTimer !== undefined) return;
  runningPollTimer = setTimeout(() => {
    runningPollTimer = undefined;
    void refreshSessions();
  }, 1000);
}

export async function refreshSessions(): Promise<void> {
  try {
    storeSessions(await daemon.listSessions());
    syncRunningPoll();
  } catch (error) {
    sessionError.set(messageOf(error));
  }
}

export async function openSession(sessionId: string): Promise<boolean> {
  const gen = ++generation;
  draftActive.set(false);
  stopDraftProbe();
  activeSessionId.set(sessionId);
  sessionLoading.set(true);
  sessionError.set("");
  session.set({ ...initialState(), sessionId });
  resetSessionUi();
  clearStats();
  clearContext();
  clearJobs();
  clearWorkspaceFiles();
  try {
    const attach = await daemon.attachSession(sessionId);
    if (gen !== generation) return false;
    const actualId = attach.session_id || sessionId;
    if (actualId !== sessionId) activeSessionId.set(actualId);
    applySnapshot(attach.snapshot, attach.cursor);
    sessionLoading.set(false);
    refreshStats();
    void pumpEvents(actualId, gen);
    void refreshSessions();
    return true;
  } catch (error) {
    if (gen !== generation) return false;
    sessionLoading.set(false);
    const message = messageOf(error);
    sessionError.set(message);
    const meta = sessions().find((item) => item.id === sessionId);
    session.set({
      ...initialState(),
      sessionId,
      title: meta?.title || "New thread",
      cwd: meta?.cwd || "",
    });
    if (isTransportError(error)) reportTransportFailure(error);
    return false;
  }
}

/** Start a local draft thread. No daemon session is created until the first
 * real message is submitted, so an unsent "New thread" leaves nothing behind. */
/** Remembered draft picks, dropped when the catalog no longer offers them so
 * a stale setting never pins a new thread to a model that is gone. */
function rememberedPicks() {
  return resolveDraftPicks(draftPicks(), models());
}

/** Apply the remembered defaults to the draft the user is on, so changing them
 * in Settings is visible right away instead of only on the next new thread.
 * A saved thread is never touched. */
export function applyDraftPicksToDraft(): void {
  if (activeSessionId() !== null) return;
  const picks = rememberedPicks();
  session.update((current) => ({
    ...current,
    model: picks.model,
    effort: picks.effort,
    tool: picks.tool ?? "auto",
    contextWindow: picks.contextWindow,
  }));
}

export async function newSession(cwdOverride?: string): Promise<boolean> {
  const cwd = cwdOverride || session().cwd || daemon.workingDir();
  await loadDraftPicks();
  const picks = rememberedPicks();
  generation += 1;
  activeSessionId.set(null);
  draftActive.set(true);
  sessionLoading.set(false);
  sessionError.set("");
  session.set({
    ...initialState(),
    cwd,
    model: picks.model,
    effort: picks.effort,
    tool: picks.tool ?? "auto",
    contextWindow: picks.contextWindow,
  });
  resetSessionUi();
  clearStats();
  clearContext();
  clearJobs();
  clearWorkspaceFiles();
  try {
    // Stop streaming events for the previous session while the user is on an
    // unsaved draft; otherwise the unread event socket can back up and be
    // dropped by the daemon, leaving the next request with a broken pipe.
    await daemon.detachSession();
  } catch {
    // Not connected yet or already detached.
  }
  void refreshSessions();
  scheduleDraftProbe();
  return true;
}

function commandNotice(message: string): void {
  session.update((current) => addNotice(current, message));
}

function commandError(message: string): void {
  sessionError.set(message);
}

function requireIdleCommand(): boolean {
  if (sessionBusy()) {
    commandError("Wait for the current turn to finish (Esc twice or Ctrl+C cancels)");
    return false;
  }
  if (!activeSessionId()) {
    commandError("No active session");
    return false;
  }
  return true;
}

function resolveSessionId(value: string): string | null {
  if (sessions().some((meta) => meta.id === value)) return value;
  const matches = sessions().filter((meta) => meta.id.startsWith(value));
  return matches.length === 1 ? matches[0].id : null;
}

function statsText(): string {
  const summary = stats();
  if (!summary) return "No harness metrics recorded yet";
  const lines = [
    "scope    this session",
    `  turns: ${summary.turns ?? 0} (completed ${summary.completed ?? 0}, cancelled ${summary.cancelled ?? 0}, errors ${summary.errors ?? 0})`,
    `  model requests: ${summary.model_requests ?? 0}`,
    `  tool calls: ${summary.tool_calls ?? 0}`,
    `  tokens: input ${summary.input_tokens ?? 0}, output ${summary.output_tokens ?? 0}, cached ${summary.cached_tokens ?? 0}`,
  ];
  if (summary.cost_usd !== undefined) lines.push(`  cost: $${summary.cost_usd.toFixed(4)}`);
  if (summary.cache_hit_rate !== undefined) {
    lines.push(`  cache hit rate: ${Math.round(summary.cache_hit_rate * 100)}%`);
  }
  if (summary.avg_turn_ms !== undefined) lines.push(`  avg turn: ${summary.avg_turn_ms} ms`);
  return lines.join("\n");
}

function searchableRowText(row: Row): string {
  switch (row.kind) {
    case "user":
    case "peer":
    case "assistant":
    case "reasoning":
    case "queued":
      return row.text;
    case "notice":
    case "error":
      return row.message;
    case "tool":
      return [row.tool, row.action, row.description, row.code, row.outputPreview]
        .filter(Boolean)
        .join("\n");
  }
}

/** Execute a slash command with the same command set and parsing semantics as
 * the TUI dispatcher (`src/tui/commands.rs`). Desktop maps each command onto
 * its equivalent store/UI action instead of TUI overlays. */
export async function handleSlashCommand(line: string): Promise<void> {
  const parsed = parseSlashCommand(line);
  if (!parsed.command) {
    commandError("Type /help for the command list, or type / to open the palette");
    return;
  }
  const spec = parsed.spec;
  if (!spec) {
    commandError(unknownSlashNotice(parsed.command));
    return;
  }
  const rest = parsed.rest;
  if (!["help", "quit", "find"].includes(spec.name)) await bootstrap();

  switch (spec.name) {
    case "help":
      commandNotice(commandHelpText());
      return;
    case "quit":
      void stop();
      currentWindow().close();
      return;
    case "new": {
      const cwd = session().cwd || daemon.workingDir();
      await newSession(cwd);
      if (rest) session.update((current) => ({ ...current, title: rest }));
      return;
    }
    case "sessions": {
      if (!rest) {
        openPalette();
        return;
      }
      await refreshSessions();
      const id = resolveSessionId(rest);
      if (!id) {
        commandError(`No unique session matches "${rest}"`);
        return;
      }
      await openSession(id);
      return;
    }
    case "rename": {
      if (sessionBusy()) {
        commandError("Wait for the current turn to finish (Esc twice or Ctrl+C cancels)");
        return;
      }
      if (!rest) {
        commandError("Usage: /rename <title>");
        return;
      }
      if (!activeSessionId()) {
        session.update((current) => ({ ...current, title: rest }));
        return;
      }
      if (!(await renameActive(rest))) {
        if (!sessionError()) commandError(`rename failed: ${rest}`);
      }
      return;
    }
    case "rm": {
      if (!requireIdleCommand()) return;
      if (!rest) {
        openPalette();
        return;
      }
      await refreshSessions();
      const id = resolveSessionId(rest);
      if (!id) {
        commandError(`No unique session matches "${rest}"`);
        return;
      }
      await removeSession(id);
      return;
    }
    case "drop": {
      if (!requireIdleCommand()) return;
      const id = activeSessionId();
      if (!id) return;
      const oldShort = id.slice(0, 8);
      try {
        await daemon.removeSession(id);
      } catch (error) {
        commandError(`drop failed: ${messageOf(error)}`);
        return;
      }
      generation += 1;
      activeSessionId.set(null);
      session.set(initialState());
      resetSessionUi();
      clearStats();
      clearContext();
      clearJobs();
      clearWorkspaceFiles();
      await refreshSessions();
      await newSession();
      if (rest) session.update((current) => ({ ...current, title: rest }));
      commandNotice(`Dropped session ${oldShort}; new draft session (created when you send the first message)`);
      return;
    }
    case "model": {
      await loadModels();
      if (!rest || rest === "list") {
        openPalette();
        return;
      }
      if (rest === "refresh") {
        if (modelsError()) commandError(modelsError());
        else openPalette();
        return;
      }
      if (models().length > 0 && !models().some((model) => model.id === rest)) {
        commandError(`Unknown model ${rest}; press F2 or type /model to pick one`);
        return;
      }
      await setActiveModel(rest);
      return;
    }
    case "effort": {
      const supported = effortLevels(models(), sessionModel());
      if (!rest || rest === "list") {
        openPalette();
        return;
      }
      if (!supported.includes(rest)) {
        commandError(`Unsupported effort ${rest}; supported: ${supported.join(", ")}`);
        return;
      }
      await setActiveEffort(rest);
      return;
    }
    case "tool": {
      if (!rest || rest === "list") {
        openPalette();
        return;
      }
      const available =
        sessionTools().length > 0 ? sessionTools() : [...DEFAULT_TOOL_MODES];
      if (rest !== "auto" && !available.includes(rest)) {
        commandError(`Unknown code mode ${rest}; use /tool list`);
        return;
      }
      await setActiveTool(rest);
      return;
    }
    case "context": {
      setRightTab("context");
      setPanelOpen(true);
      return;
    }
    case "clear": {
      if (!requireIdleCommand()) return;
      await clearActiveContext();
      return;
    }
    case "restore": {
      if (!requireIdleCommand()) return;
      await restoreActiveContext();
      return;
    }
    case "stats": {
      if (rest.trim() === "text") {
        if (!activeSessionId()) {
          commandError("No active session");
          return;
        }
        commandNotice(statsText());
        return;
      }
      refreshStats();
      setRightTab("context");
      setPanelOpen(true);
      return;
    }
    case "jobs": {
      refreshStats();
      setRightTab("jobs");
      setPanelOpen(true);
      return;
    }
    case "peers": {
      const alerts = sessionPeerAlerts();
      const active = sessions().filter((item) => !item.archived);
      const lines = [
        "Peers",
        ...active.map((item) => {
          const identity = [item.name, item.role ? `(${item.role})` : ""]
            .filter(Boolean)
            .join(" ");
          return `  ${item.id.slice(0, 8)}  ${item.title || "Untitled"}${identity ? " · " + identity : ""}`;
        }),
        ...(alerts.length ? ["", "Peer alerts", ...alerts.map((alert) => "  " + alert)] : []),
      ];
      commandNotice(lines.join("\n"));
      return;
    }
    case "swarm": {
      if (!rest) {
        commandError("Usage: /swarm <task> — 提交一个 swarm 任务（模型按难度决定是否拆子 Worker）");
        return;
      }
      input.set(swarmTaskPrompt(rest));
      await submit();
      return;
    }
    case "find": {
      const query = rest.trim();
      if (!query) {
        openPalette();
        return;
      }
      const needle = query.toLowerCase();
      const matches = sessionRows()
        .map((row, index) => ({ row, index }))
        .filter(({ row }) => searchableRowText(row).toLowerCase().includes(needle));
      if (!matches.length) {
        commandError(`No transcript matches for "${query}"`);
        return;
      }
      const snippets = matches.slice(-20).map(({ row, index }) => {
        const text = searchableRowText(row).replace(/\s+/g, " ");
        const position = text.toLowerCase().indexOf(needle);
        const start = Math.max(0, position - 40);
        const snippet =
          (start > 0 ? "…" : "") +
          text.slice(start, start + 120) +
          (start + 120 < text.length ? "…" : "");
        const role =
          row.kind === "user" ? "you" : row.kind === "assistant" ? "assistant" : row.kind;
        return `  #${index + 1} ${role}: ${snippet}`;
      });
      commandNotice(
        [
          `Find "${query}" — ${matches.length} match${matches.length === 1 ? "" : "es"}`,
          ...snippets,
        ].join("\n"),
      );
      return;
    }
    case "window": {
      if (!rest) {
        const current = sessionContextWindow();
        if (current && current > 0) {
          commandNotice(
            `Context window is manually set to ${current} tokens; use /window off to restore the model window`,
          );
        } else {
          commandNotice("Usage: /window <size|off> (e.g. 200k, 1m, or a token count)");
        }
        return;
      }
      if (["off", "auto", "default", "clear", "reset"].includes(rest.toLowerCase())) {
        await setActiveContextWindow(null);
        return;
      }
      const window = parseWindowSize(rest);
      if (window === null) {
        commandError("Invalid window size; use tokens with k/m suffix (e.g. 200k, 1m) or off");
        return;
      }
      await setActiveContextWindow(window);
      return;
    }
    case "run": {
      if (!requireIdleCommand()) return;
      const match = rest.match(/^(\S+)(?:\s+([\s\S]*))?$/);
      const tool = match?.[1] ?? "";
      const code = (match?.[2] ?? "").trim();
      if (!tool || !code) {
        commandError("Usage: /run <tool> <code>");
        return;
      }
      const available =
        sessionTools().length > 0 ? sessionTools() : [...DEFAULT_TOOL_MODES];
      if (!available.includes(tool)) {
        commandError(`Unknown code mode ${tool}`);
        return;
      }
      const id = activeSessionId();
      if (!id) return;
      const callId = `user-${Date.now()}`;
      try {
        await daemon.request({
          method: "run_cell",
          session_id: id,
          tool,
          code,
          call_id: callId,
        });
      } catch (error) {
        if (isTransportError(error)) reportTransportFailure(error);
        else commandError(messageOf(error));
      }
      return;
    }
    case "refresh": {
      await Promise.all([loadModels(), refreshSessions(), loadProjects()]);
      refreshStats();
      commandNotice("Refreshed models, sessions, jobs and context");
      return;
    }
    case "restart": {
      if (sessionBusy()) {
        commandError("Cannot restart the session daemon while a turn is running");
        return;
      }
      try {
        await daemon.request({ method: "shutdown" });
        commandNotice("restarting session daemon…");
      } catch (error) {
        commandError(`daemon restart failed: ${messageOf(error)}`);
      }
      return;
    }
    default:
      commandError(unknownSlashNotice(spec.name));
  }
}

export async function submit(): Promise<void> {
  const attachments = composerAttachments();
  const rawInput = input().trim();
  if (rawInput.startsWith("/")) {
    if (attachments.some((item) => item.kind === "image")) {
      addSessionError("slash commands cannot take images");
    }
    input.set("");
    composerAttachments.set([]);
    await handleSlashCommand(rawInput);
    return;
  }
  const text = composeTextWithAttachments(rawInput, attachments);
  if (!text && !attachments.length) return;
  const images = wireImages(attachments);
  await bootstrap();
  let sessionId = activeSessionId();
  let createdId: string | null = null;
  // Choices made on a local draft thread; kept so a failed first send can
  // roll back to the draft without losing them.
  let draftModel: string | null = null;
  let draftEffort: string | null = null;
  let draftTool: string | null = null;
  let draftWindow: number | null = null;
  if (!sessionId) {
    draftModel = session().model;
    draftEffort = session().effort;
    draftTool = session().tool;
    draftWindow = session().contextWindow;
    const draftTitle =
      session().title && session().title !== initialState().title
        ? session().title
        : null;
    try {
      const cwd = session().cwd || daemon.workingDir();
      const snapshot = await daemon.openOrCreate(cwd, draftTitle);
      const newId = snapshot.session_id;
      if (!newId) return;
      createdId = newId;
      const ok = await openSession(newId);
      if (!ok) return;
      sessionId = activeSessionId();
      if (!sessionId) return;
      try {
        if (draftModel !== null) {
          adoptMetadata(await daemon.setModel(sessionId, draftModel));
        }
        if (draftEffort !== null) {
          adoptMetadata(await daemon.setEffort(sessionId, draftEffort));
        }
        if (draftTool !== null && draftTool !== "auto") {
          adoptMetadata(await daemon.setTool(sessionId, draftTool));
        }
        if (draftWindow !== null) {
          adoptMetadata(await daemon.setContextWindow(sessionId, draftWindow));
        }
      } catch (error) {
        if (isTransportError(error)) reportTransportFailure(error);
        else sessionError.set(messageOf(error));
      }
    } catch (error) {
      if (isTransportError(error)) reportTransportFailure(error);
      else sessionError.set(messageOf(error));
      return;
    }
  }
  const before = session();
  const optimistic = addOptimisticUser(before, text);
  input.set("");
  composerAttachments.set([]);
  session.set(optimistic.state);
  try {
    if (before.running || before.streaming) {
      await daemon.queueMessage(sessionId, text, images);
    } else {
      await daemon.submitTurn(sessionId, text, images);
    }
  } catch (error) {
    session.update((current) => removeRow(current, optimistic.id));
    if (!input()) input.set(text);
    if (!composerAttachments().length) composerAttachments.set(attachments);
    if (isTransportError(error)) reportTransportFailure(error);
    else sessionError.set(messageOf(error));
    if (createdId) {
      // The message never reached the daemon: drop the empty session created
      // for this submit and return to a local draft.
      const cwd = session().cwd;
      void daemon.removeSession(createdId).catch(() => {});
      generation += 1;
      activeSessionId.set(null);
      draftActive.set(true);
      session.set({
        ...initialState(),
        cwd,
        model: draftModel,
        effort: draftEffort,
        tool: draftTool ?? "auto",
        contextWindow: draftWindow,
      });
      resetSessionUi();
      clearStats();
  clearContext();
  clearJobs();
  clearWorkspaceFiles();
      void refreshSessions();
      scheduleDraftProbe();
    }
  }
}

export async function stop(): Promise<void> {
  const sessionId = activeSessionId();
  if (!sessionId) return;
  try {
    await daemon.cancelTurn(sessionId);
  } catch (error) {
    sessionError.set(messageOf(error));
  }
}

export async function renameSession(sessionId: string, title: string): Promise<boolean> {
  const next = title.trim();
  if (!next) return false;
  try {
    const snapshot = await daemon.renameSession(sessionId, next);
    if (sessionId === activeSessionId()) adoptMetadata(snapshot);
    await refreshSessions();
    return true;
  } catch (error) {
    sessionError.set(messageOf(error));
    return false;
  }
}

export async function renameActive(title: string): Promise<boolean> {
  const sessionId = activeSessionId();
  if (!sessionId) return false;
  return await renameSession(sessionId, title);
}

export async function archiveSession(sessionId: string, archived: boolean): Promise<void> {
  try {
    const snapshot = await daemon.archiveSession(sessionId, archived);
    if (sessionId === activeSessionId()) adoptMetadata(snapshot);
    await refreshSessions();
  } catch (error) {
    sessionError.set(messageOf(error));
  }
}

export async function removeSession(sessionId: string): Promise<void> {
  try {
    await daemon.removeSession(sessionId);
    const wasActive = activeSessionId() === sessionId;
    if (wasActive) {
      generation += 1;
      activeSessionId.set(null);
      session.set(initialState());
      resetSessionUi();
      clearStats();
  clearContext();
  clearJobs();
  clearWorkspaceFiles();
    }
    await refreshSessions();
    if (wasActive) {
      const next = sessions().find((item) => !item.archived && item.id !== sessionId);
      if (next) await openSession(next.id);
      else await newSession();
    }
  } catch (error) {
    sessionError.set(messageOf(error));
  }
}

export async function setActiveModel(model: string | null): Promise<void> {
  const sessionId = activeSessionId();
  if (!sessionId) {
    // Local draft thread: hold the choice until the first submit creates a
    // daemon session, then apply it before the turn is sent. Remember it so
    // the next draft starts from the same pick. An effort the new model does
    // not offer is dropped instead of being sent to the daemon on first submit.
    const effort = effortForModel(models(), model, session().effort);
    session.update((current) => ({ ...current, model, effort }));
    rememberDraftPick({ model, effort });
    return;
  }
  try {
    const snapshot = await daemon.setModel(sessionId, model);
    adoptMetadata(snapshot);
    void loadStats(sessionId);
  } catch (error) {
    sessionError.set(messageOf(error));
  }
}

export async function setActiveEffort(effort: string | null): Promise<void> {
  const sessionId = activeSessionId();
  if (!sessionId) {
    session.update((current) => ({ ...current, effort }));
    rememberDraftPick({ effort });
    return;
  }
  try {
    const snapshot = await daemon.setEffort(sessionId, effort);
    adoptMetadata(snapshot);
  } catch (error) {
    sessionError.set(messageOf(error));
  }
}

export async function setActiveTool(tool: string): Promise<void> {
  const sessionId = activeSessionId();
  if (!sessionId) {
    session.update((current) => ({ ...current, tool }));
    rememberDraftPick({ tool });
    return;
  }
  try {
    const snapshot = await daemon.setTool(sessionId, tool);
    adoptMetadata(snapshot);
  } catch (error) {
    sessionError.set(messageOf(error));
  }
}

export async function clearActiveContext(): Promise<void> {
  const sessionId = activeSessionId();
  if (!sessionId) return;
  try {
    const snapshot = await daemon.clearContext(sessionId);
    adoptMetadata(snapshot);
    session.update((current) => ({
      ...addNotice(current, "Context cleared"),
      contextTokens: 0,
    }));
    void loadStats(sessionId);
  } catch (error) {
    sessionError.set(messageOf(error));
  }
}

export async function restoreActiveContext(): Promise<void> {
  const sessionId = activeSessionId();
  if (!sessionId) return;
  try {
    const snapshot = await daemon.restoreContext(sessionId);
    adoptMetadata(snapshot);
    session.update((current) => addNotice(current, "Context restored"));
    void loadStats(sessionId);
  } catch (error) {
    sessionError.set(messageOf(error));
  }
}

export async function setActiveContextWindow(window: number | null): Promise<void> {
  const sessionId = activeSessionId();
  if (!sessionId) {
    session.update((current) => ({ ...current, contextWindow: window }));
    rememberDraftPick({ contextWindow: window === null ? null : String(window) });
    return;
  }
  try {
    const snapshot = await daemon.setContextWindow(sessionId, window);
    adoptMetadata(snapshot);
    refreshStats();
  } catch (error) {
    sessionError.set(messageOf(error));
  }
}

export async function cancelJob(jobId: number): Promise<void> {
  const sessionId = activeSessionId();
  if (!sessionId) return;
  try {
    await daemon.cancelJob(sessionId, jobId);
  } catch (error) {
    sessionError.set(messageOf(error));
  }
}

export function refreshStats(): void {
  const id = activeSessionId();
  void loadStats(id);
  void loadContext(id);
  void loadJobs(id);
  void loadWorkspaceFiles(id);
}

export async function dropContextIndex(index: number): Promise<void> {
  const sessionId = activeSessionId();
  if (!sessionId) return;
  try {
    const snapshot = await daemon.dropContextItem(sessionId, index);
    adoptMetadata(snapshot);
    session.update((current) => addNotice(current, "Context item removed"));
    refreshStats();
  } catch (error) {
    sessionError.set(messageOf(error));
  }
}

export async function inspectJobOutput(jobId: number): Promise<void> {
  const sessionId = activeSessionId();
  if (!sessionId) return;
  await loadJobTail(sessionId, jobId);
}

let draftProbeTimer: ReturnType<typeof setTimeout> | undefined;

function stopDraftProbe(): void {
  if (draftProbeTimer !== undefined) {
    clearTimeout(draftProbeTimer);
    draftProbeTimer = undefined;
  }
}

/** A draft has no active-session event pump, so probe list_sessions to notice
 * a daemon restart and reconnect without losing the draft. */
function scheduleDraftProbe(): void {
  if (draftProbeTimer !== undefined) return;
  draftProbeTimer = setTimeout(() => {
    draftProbeTimer = undefined;
    if (
      connection().status !== "ready" ||
      activeSessionId() !== null ||
      !draftActive()
    ) {
      return;
    }
    void probeDraftConnection();
  }, 1200);
}

async function probeDraftConnection(): Promise<void> {
  try {
    const list = await daemon.listSessions();
    if (activeSessionId() !== null || !draftActive()) return;
    storeSessions(list);
    syncRunningPoll();
  } catch (error) {
    if (isTransportError(error)) {
      reportTransportFailure(error);
    } else {
      sessionError.set(messageOf(error));
    }
    return;
  }
  scheduleDraftProbe();
}

async function runBootstrap(): Promise<void> {
  connection.update((current) => ({ ...current, status: "connecting", error: "" }));
  try {
    const home = await daemon.connectDaemon();
    connection.update((current) => ({ ...current, home }));
    await loadModels();
    await loadProjects();
    await refreshSessions();
    const list = sessions();
    const preferred = activeSessionId();
    const pick = preferred
      ? (list.find((item) => item.id === preferred) ??
        list.find((item) => !item.archived) ??
        list[0])
      : draftActive()
        ? undefined
        : (list.find((item) => !item.archived) ?? list[0]);
    if (pick?.id) {
      const ok = await openSession(pick.id);
      if (!ok) throw new Error(sessionError() || "failed to open a session");
    } else if (!draftActive()) {
      // Nothing saved yet: stay on an unsaved draft until the user sends a message.
      await newSession();
    }
    clearConnectRetry();
    sessionError.set("");
    connection.update((current) => ({ ...current, status: "ready", error: "" }));
    if (activeSessionId() === null) scheduleDraftProbe();
    else stopDraftProbe();
  } catch (error) {
    connection.update((current) => ({
      ...current,
      status: "error",
      error: messageOf(error),
    }));
    bootPromise = null;
    scheduleConnectRetry();
  }
}

export function bootstrap(): Promise<void> {
  if (!bootPromise) bootPromise = runBootstrap();
  return bootPromise;
}

export function retryBootstrap(): void {
  clearConnectRetry();
  bootPromise = null;
  void bootstrap();
}

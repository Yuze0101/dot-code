import { computed, signal } from "nsh";
import type {
  ConnectionState,
  EventEnvelope,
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
import { clearStats, loadModels, loadStats } from "./catalog";
import { input, resetSessionUi } from "./ui";

export const connection = signal<ConnectionState>({
  status: "connecting",
  error: "",
  home: "",
});
export const sessions = signal<SessionMeta[]>([]);
export const activeSessionId = signal<string | null>(null);
export const session = signal<SessionState>(initialState());
export const sessionLoading = signal(false);
export const sessionError = signal("");

// Fine-grained selectors keep streaming deltas from re-rendering the sidebar,
// chrome or workbench.
export const sessionTitle = computed(() => session().title);
export const sessionCwd = computed(() => session().cwd);
export const sessionRows = computed(() => session().rows);
export const sessionEdits = computed(() => session().edits);
export const sessionRunning = computed(() => session().running);
export const sessionStreaming = computed(() => session().streaming);
export const sessionBusy = computed(() => session().running || session().streaming);
export const sessionModel = computed(() => session().model);
export const sessionEffort = computed(() => session().effort);
export const sessionTool = computed(() => session().tool);
export const sessionTools = computed(() => session().tools);
export const sessionJobs = computed(() => session().jobs);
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

let bootPromise: Promise<void> | null = null;
let generation = 0;

/** Replace the active session view from an authoritative snapshot. */
function applySnapshot(snapshot: SessionSnapshot, cursor: number): void {
  session.set(stateFromSnapshot(snapshot, cursor));
  resetSessionUi();
  void loadStats(snapshot.session_id);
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
      await loadModels();
      if (gen !== generation || activeSessionId() !== sessionId) return false;
      const attach = await daemon.attachSession(sessionId);
      if (gen !== generation || activeSessionId() !== sessionId) return false;
      const actualId = attach.session_id || sessionId;
      if (actualId !== sessionId) activeSessionId.set(actualId);
      applySnapshot(attach.snapshot, attach.cursor);
      sessionError.set("");
      sessionLoading.set(false);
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
    while (batch.length < MAX_EVENTS_PER_FRAME) {
      const remaining = deadline - Date.now();
      if (remaining <= 1) break;
      const more = await daemon.readEvents(remaining);
      if (gen !== generation || activeSessionId() !== sessionId) return;
      if (!more.length) break;
      batch.push(...more);
    }

    const relevant: EventEnvelope[] = [];
    let finished = false;
    for (const envelope of batch) {
      if (envelope.session_id !== sessionId) continue;
      relevant.push(envelope);
      if (envelope.event?.type === "turn_finished") finished = true;
    }
    if (!relevant.length) continue;

    const current = session();
    const next = reduceEnvelopes(current, relevant);
    if (next !== current) session.set(next);
    if (finished) {
      void refreshSessions();
      void loadStats(sessionId);
    }
  }
}

export async function refreshSessions(): Promise<void> {
  try {
    sessions.set(await daemon.listSessions());
  } catch (error) {
    sessionError.set(messageOf(error));
  }
}

export async function openSession(sessionId: string): Promise<boolean> {
  const gen = ++generation;
  activeSessionId.set(sessionId);
  sessionLoading.set(true);
  sessionError.set("");
  session.set({ ...initialState(), sessionId });
  resetSessionUi();
  clearStats();
  try {
    const attach = await daemon.attachSession(sessionId);
    if (gen !== generation) return false;
    const actualId = attach.session_id || sessionId;
    if (actualId !== sessionId) activeSessionId.set(actualId);
    applySnapshot(attach.snapshot, attach.cursor);
    sessionLoading.set(false);
    void pumpEvents(actualId, gen);
    void refreshSessions();
    return true;
  } catch (error) {
    if (gen !== generation) return false;
    sessionLoading.set(false);
    sessionError.set(messageOf(error));
    return false;
  }
}

export async function newSession(): Promise<boolean> {
  try {
    const cwd = session().cwd || daemon.workingDir();
    const snapshot = await daemon.openOrCreate(cwd, null);
    await refreshSessions();
    if (!snapshot.session_id) return false;
    return await openSession(snapshot.session_id);
  } catch (error) {
    sessionError.set(messageOf(error));
    return false;
  }
}

export async function submit(): Promise<void> {
  const text = input().trim();
  if (!text) return;
  await bootstrap();
  let sessionId = activeSessionId();
  if (!sessionId) {
    const ok = await newSession();
    sessionId = activeSessionId();
    if (!ok || !sessionId) return;
  }
  const before = session();
  const optimistic = addOptimisticUser(before, text);
  input.set("");
  session.set(optimistic.state);
  try {
    if (before.running || before.streaming) {
      await daemon.queueMessage(sessionId, text);
    } else {
      await daemon.submitTurn(sessionId, text);
    }
  } catch (error) {
    session.update((current) => removeRow(current, optimistic.id));
    if (!input()) input.set(text);
    sessionError.set(messageOf(error));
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
  if (!sessionId) return;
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
  if (!sessionId) return;
  try {
    const snapshot = await daemon.setEffort(sessionId, effort);
    adoptMetadata(snapshot);
  } catch (error) {
    sessionError.set(messageOf(error));
  }
}

export async function setActiveTool(tool: string): Promise<void> {
  const sessionId = activeSessionId();
  if (!sessionId) return;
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
  void loadStats(activeSessionId());
}

async function runBootstrap(): Promise<void> {
  connection.update((current) => ({ ...current, status: "connecting", error: "" }));
  try {
    const home = await daemon.connectDaemon();
    connection.update((current) => ({ ...current, home }));
    await loadModels();
    await refreshSessions();
    const list = sessions();
    const pick = list.find((item) => !item.archived) ?? list[0];
    const ok = pick?.id ? await openSession(pick.id) : await newSession();
    if (!ok) throw new Error(sessionError() || "failed to open a session");
    connection.update((current) => ({ ...current, status: "ready", error: "" }));
  } catch (error) {
    connection.update((current) => ({
      ...current,
      status: "error",
      error: messageOf(error),
    }));
    bootPromise = null;
  }
}

export function bootstrap(): Promise<void> {
  if (!bootPromise) bootPromise = runBootstrap();
  return bootPromise;
}

export function retryBootstrap(): void {
  bootPromise = null;
  void bootstrap();
}

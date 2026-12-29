import { computed, signal } from "nsh";
import type {
  ConnectionState,
  EventEnvelope,
  ModelOption,
  SessionMeta,
  SessionState,
} from "../model/types";
import {
  addOptimisticUser,
  applySnapshotMeta,
  initialSessionState,
  reduceEnvelopes,
  removeRow,
  stateFromSnapshot,
} from "../model/reducer";
import { messageOf } from "../model/protocol";
import * as daemon from "./daemon";
import { activeEditFile, input } from "./ui";

export const connection = signal<ConnectionState>({
  status: "connecting",
  error: "",
  home: "",
});
export const sessions = signal<SessionMeta[]>([]);
export const activeSessionId = signal<string | null>(null);
export const session = signal<SessionState>(initialSessionState());

// Fine-grained selectors: components subscribe to the fields they render, so
// a 60fps text delta does not re-render the sidebar, top bar or inspector.
export const sessionTitle = computed(() => session().title);
export const sessionCwd = computed(() => session().cwd);
export const sessionRows = computed(() => session().rows);
export const sessionEdits = computed(() => session().edits);
export const sessionJobs = computed(() => session().jobs);
export const sessionModel = computed(() => session().model);
export const sessionEffort = computed(() => session().effort);
export const sessionContextPercent = computed(() => session().contextPercent);
export const sessionContextTokens = computed(() => session().contextTokens);
export const sessionContextWindow = computed(() => session().contextWindow);
export const sessionRunning = computed(() => session().running);
export const sessionStreaming = computed(() => session().streaming);
export const sessionBusy = computed(() => session().running || session().streaming);

export const models = signal<ModelOption[]>([]);
export const sessionLoading = signal(false);
export const sessionError = signal("");

let bootPromise: Promise<void> | null = null;
let generation = 0;

const IDLE_WAIT_MS = 100;
const FRAME_WINDOW_MS = 16;
const MAX_EVENTS_PER_FRAME = 1_000;

const RECONNECT_DELAYS_MS = [250, 500, 1_000, 2_000, 4_000];

/** Reconnect after the daemon/socket drops: reconnect, refresh sessions, then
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
    connection.update((current) => ({
      ...current,
      status: "connecting",
      error: lastError,
    }));
    try {
      await daemon.pause(delay);
    } catch {
      // pause is best-effort
    }
    if (gen !== generation || activeSessionId() !== sessionId) return false;
    try {
      const home = await daemon.connectDaemon();
      if (gen !== generation || activeSessionId() !== sessionId) return false;
      await refreshSessions();
      if (gen !== generation || activeSessionId() !== sessionId) return false;
      const attach = await daemon.attachSession(sessionId);
      if (gen !== generation || activeSessionId() !== sessionId) return false;
      const actualId = attach.session_id || sessionId;
      if (actualId !== sessionId) activeSessionId.set(actualId);
      const next = stateFromSnapshot(attach.snapshot, attach.cursor);
      session.set(next);
      activeEditFile.set(next.edits[0]?.path ?? null);
      sessionError.set("");
      sessionLoading.set(false);
      connection.update((current) => ({
        ...current,
        home,
        status: "ready",
        error: "",
      }));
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
    // can emit many tiny deltas per frame, and one signal write per frame keeps
    // layout/render work bounded at ~60fps instead of one render per token.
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
    if (finished) void refreshSessions();
  }
}

export async function refreshSessions(): Promise<void> {
  try {
    sessions.set(await daemon.listSessions());
  } catch (error) {
    sessionError.set(messageOf(error));
  }
}

export async function refreshModels(): Promise<void> {
  try {
    models.set(await daemon.listModels());
  } catch {
    // The catalog is optional for the first screen; the session can still run.
  }
}

export async function openSession(sessionId: string): Promise<boolean> {
  const gen = ++generation;
  activeSessionId.set(sessionId);
  sessionLoading.set(true);
  sessionError.set("");
  session.set({ ...initialSessionState(), sessionId });
  activeEditFile.set(null);
  try {
    const attach = await daemon.attachSession(sessionId);
    if (gen !== generation) return false;
    const actualId = attach.session_id || sessionId;
    if (actualId !== sessionId) activeSessionId.set(actualId);
    const next = stateFromSnapshot(attach.snapshot, attach.cursor);
    session.set(next);
    activeEditFile.set(next.edits[0]?.path ?? null);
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

export async function changeModel(next: string): Promise<void> {
  const sessionId = activeSessionId();
  if (!sessionId) return;
  try {
    const snapshot = await daemon.setModel(sessionId, next || null);
    session.update((current) => applySnapshotMeta(current, snapshot));
  } catch (error) {
    sessionError.set(messageOf(error));
  }
}

export async function changeEffort(next: string | null): Promise<void> {
  const sessionId = activeSessionId();
  if (!sessionId) return;
  try {
    const snapshot = await daemon.setEffort(sessionId, next);
    session.update((current) => applySnapshotMeta(current, snapshot));
  } catch (error) {
    sessionError.set(messageOf(error));
  }
}

export async function clearContext(): Promise<void> {
  const sessionId = activeSessionId();
  if (!sessionId) return;
  try {
    const snapshot = await daemon.clearContext(sessionId);
    session.update((current) => applySnapshotMeta(current, snapshot));
  } catch (error) {
    sessionError.set(messageOf(error));
  }
}

export async function renameSession(title: string): Promise<void> {
  const sessionId = activeSessionId();
  const nextTitle = title.trim();
  if (!sessionId || !nextTitle) return;
  try {
    const snapshot = await daemon.renameSession(sessionId, nextTitle);
    session.update((current) => applySnapshotMeta(current, snapshot));
    await refreshSessions();
  } catch (error) {
    sessionError.set(messageOf(error));
    throw error;
  }
}

async function runBootstrap(): Promise<void> {
  connection.update((current) => ({ ...current, status: "connecting", error: "" }));
  try {
    const home = await daemon.connectDaemon();
    connection.update((current) => ({ ...current, home }));
    await refreshSessions();
    void refreshModels();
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

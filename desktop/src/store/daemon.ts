import { Daemon } from "dot-code-native";
import type {
  AttachResponse,
  EventEnvelope,
  ModelInfo,
  SessionMeta,
  SessionSnapshot,
  StatsSummary,
} from "../model/types";
import {
  parseAttach,
  parseEvents,
  parseModels,
  parseSessions,
  parseSnapshot,
  parseStats,
} from "../model/protocol";

/** Thin typed adapter over the Rust daemon transport. No UI or reducer logic. */
export const nativeDaemon = new Daemon();

export async function connectDaemon(): Promise<string> {
  return await nativeDaemon.connect();
}

export function workingDir(): string {
  return nativeDaemon.workingDir();
}

export async function request(payload: Record<string, unknown>): Promise<any> {
  return JSON.parse(await nativeDaemon.request(JSON.stringify(payload)));
}

export async function listSessions(): Promise<SessionMeta[]> {
  return parseSessions(await nativeDaemon.listSessions());
}

export async function openOrCreate(
  cwd: string,
  title?: string | null,
): Promise<SessionSnapshot> {
  return parseSnapshot(await nativeDaemon.openOrCreate(cwd, title ?? null));
}

export async function attachSession(sessionId: string): Promise<AttachResponse> {
  return parseAttach(await nativeDaemon.attach(sessionId));
}

export async function detachSession(): Promise<void> {
  await nativeDaemon.detach();
}

export async function submitTurn(sessionId: string, text: string): Promise<void> {
  await nativeDaemon.submit(sessionId, text);
}

export async function queueMessage(sessionId: string, text: string): Promise<void> {
  await nativeDaemon.queueMessage(sessionId, text);
}

export async function cancelTurn(sessionId: string): Promise<void> {
  await nativeDaemon.cancelTurn(sessionId);
}

export async function readEvents(timeoutMs: number): Promise<EventEnvelope[]> {
  return parseEvents(await nativeDaemon.events(timeoutMs));
}

export async function listModels(): Promise<ModelInfo[]> {
  return parseModels(await nativeDaemon.listModels());
}

export async function setModel(
  sessionId: string,
  model: string | null,
): Promise<SessionSnapshot> {
  return parseSnapshot(await nativeDaemon.setModel(sessionId, model));
}

export async function setEffort(
  sessionId: string,
  effort: string | null,
): Promise<SessionSnapshot> {
  return parseSnapshot(await nativeDaemon.setEffort(sessionId, effort));
}

export async function clearContext(sessionId: string): Promise<SessionSnapshot> {
  return parseSnapshot(await nativeDaemon.clearContext(sessionId));
}

export async function renameSession(
  sessionId: string,
  title: string,
): Promise<SessionSnapshot> {
  return parseSnapshot(await nativeDaemon.rename(sessionId, title));
}

export async function setTool(sessionId: string, tool: string): Promise<SessionSnapshot> {
  const response = await request({ method: "set_tool", session_id: sessionId, tool });
  return parseSnapshot(JSON.stringify(response.snapshot ?? response));
}

export async function setContextWindow(
  sessionId: string,
  window: number | null,
): Promise<SessionSnapshot> {
  const payload: Record<string, unknown> = { method: "set_context_window", session_id: sessionId };
  if (window !== null) payload.window = window;
  const response = await request(payload);
  return parseSnapshot(JSON.stringify(response.snapshot ?? response));
}

export async function restoreContext(sessionId: string): Promise<SessionSnapshot> {
  const response = await request({ method: "restore_context", session_id: sessionId });
  return parseSnapshot(JSON.stringify(response.snapshot ?? response));
}

export async function archiveSession(
  sessionId: string,
  archived: boolean,
): Promise<SessionSnapshot> {
  const response = await request({
    method: "archive_session",
    session_id: sessionId,
    archived,
  });
  return parseSnapshot(JSON.stringify(response.snapshot ?? response));
}

export async function removeSession(sessionId: string): Promise<void> {
  await request({ method: "remove_session", session_id: sessionId });
}

export async function cancelJob(sessionId: string, jobId: number): Promise<void> {
  await request({ method: "cancel_job", session_id: sessionId, job_id: jobId });
}

export async function fetchStats(sessionId: string): Promise<import("../model/protocol").ParsedStats> {
  const raw = await nativeDaemon.request(
    JSON.stringify({ method: "stats", session: sessionId }),
  );
  return parseStats(raw);
}

/** Wait before a reconnect attempt without blocking the UI thread. */
export async function pause(ms: number): Promise<void> {
  await Daemon.pause(ms);
}

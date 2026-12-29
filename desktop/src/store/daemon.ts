import { Daemon } from "dot-code-native";
import type {
  AttachResponse,
  ContextSnapshot,
  EventEnvelope,
  JobOutput,
  ModelInfo,
  SessionMeta,
  SessionSnapshot,
  WireJob,
  StatsSummary,
} from "../model/types";
import {
  parseAttach,
  parseContextSnapshot,
  parseEvents,
  parseJobOutput,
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

export interface WireImage {
  data_base64: string;
  name?: string;
}

export async function submitTurn(
  sessionId: string,
  text: string,
  images: WireImage[] = [],
): Promise<void> {
  await request({
    method: "submit_turn",
    session_id: sessionId,
    text,
    images,
  });
}

export async function queueMessage(
  sessionId: string,
  text: string,
  images: WireImage[] = [],
): Promise<void> {
  await request({
    method: "queue_message",
    session_id: sessionId,
    text,
    images,
  });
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

export async function fetchJobs(sessionId: string): Promise<WireJob[]> {
  const response = await request({ method: "jobs", session_id: sessionId });
  return Array.isArray(response.jobs) ? (response.jobs as WireJob[]) : [];
}

export async function fetchJobTail(
  sessionId: string,
  jobId: number,
  lines = 120,
): Promise<JobOutput> {
  const response = await request({
    method: "job_tail",
    session_id: sessionId,
    job_id: jobId,
    lines,
  });
  return parseJobOutput(response);
}

export async function fetchContext(sessionId: string): Promise<ContextSnapshot> {
  const response = await request({ method: "context", session_id: sessionId });
  return parseContextSnapshot(response);
}

export async function dropContextItem(
  sessionId: string,
  index: number,
): Promise<SessionSnapshot> {
  const response = await request({
    method: "drop_context_item",
    session_id: sessionId,
    index,
  });
  return parseSnapshot(JSON.stringify(response.snapshot ?? response));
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

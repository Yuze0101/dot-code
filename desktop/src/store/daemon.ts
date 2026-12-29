import { Daemon } from "dot-code-native";
import type {
  AttachResponse,
  EventEnvelope,
  ModelOption,
  SessionMeta,
  SessionSnapshot,
} from "../model/types";
import {
  parseAttach,
  parseEvents,
  parseModels,
  parseSessions,
  parseSnapshot,
} from "../model/protocol";

/** Thin typed adapter over the Rust transport. No UI or reducer logic here. */
export const nativeDaemon = new Daemon();

export async function connectDaemon(): Promise<string> {
  return await nativeDaemon.connect();
}

export function workingDir(): string {
  return nativeDaemon.workingDir();
}

export async function listSessions(): Promise<SessionMeta[]> {
  return parseSessions(await nativeDaemon.listSessions());
}

export async function listModels(): Promise<ModelOption[]> {
  return parseModels(await nativeDaemon.listModels());
}

export async function openOrCreate(cwd: string, title?: string | null): Promise<SessionSnapshot> {
  return parseSnapshot(await nativeDaemon.openOrCreate(cwd, title ?? null));
}

export async function attachSession(sessionId: string): Promise<AttachResponse> {
  return parseAttach(await nativeDaemon.attach(sessionId));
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

export async function setModel(sessionId: string, model: string | null): Promise<SessionSnapshot> {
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

export async function renameSession(sessionId: string, title: string): Promise<SessionSnapshot> {
  return parseSnapshot(await nativeDaemon.rename(sessionId, title));
}

export async function readEvents(timeoutMs: number): Promise<EventEnvelope[]> {
  return parseEvents(await nativeDaemon.events(timeoutMs));
}

/** Wait before a reconnect attempt without blocking the native UI thread. */
export async function pause(ms: number): Promise<void> {
  await Daemon.pause(ms);
}

import { signal } from "nsh";
import type { ModelInfo, RestoredUsage, StatsSummary } from "../model/types";
import { messageOf } from "../model/protocol";
import * as daemon from "./daemon";

/** Model catalog and per-session usage statistics. */
export const models = signal<ModelInfo[]>([]);
export const modelsError = signal("");
export const stats = signal<StatsSummary | null>(null);

let statsGeneration = 0;

export async function loadModels(): Promise<void> {
  try {
    models.set(await daemon.listModels());
    modelsError.set("");
  } catch (error) {
    modelsError.set(messageOf(error));
  }
}

export async function loadStats(
  sessionId: string | null,
  onRestored?: (usage: RestoredUsage) => void,
): Promise<void> {
  const generation = ++statsGeneration;
  if (!sessionId) {
    stats.set(null);
    return;
  }
  try {
    const parsed = await daemon.fetchStats(sessionId);
    if (generation === statsGeneration) {
      stats.set(parsed.summary);
      if (parsed.usage) onRestored?.(parsed.usage);
    }
  } catch {
    if (generation === statsGeneration) stats.set(null);
  }
}

export function clearStats(): void {
  statsGeneration += 1;
  stats.set(null);
}

export function modelInfo(id: string | null): ModelInfo | undefined {
  if (!id) return undefined;
  return models().find((item) => item.id === id);
}

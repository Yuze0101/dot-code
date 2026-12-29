import type { ModelInfo } from "./types";

export const DEFAULT_EFFORTS = ["low", "medium", "high", "xhigh", "max"];
export const DEFAULT_TOOL_MODES = ["auto", "bash", "javascript", "sql"] as const;

export const CONTEXT_WINDOW_OPTIONS = [
  { value: "", label: "Default" },
  { value: "100000", label: "100k" },
  { value: "200000", label: "200k" },
  { value: "400000", label: "400k" },
  { value: "1000000", label: "1M" },
];

/** Picks remembered for new threads, as stored (context window is a string). */
export interface StoredDraftPicks {
  model: string | null;
  effort: string | null;
  tool: string | null;
  contextWindow: string | null;
}

/** Remembered picks after validation against the current catalog. */
export interface ResolvedDraftPicks {
  model: string | null;
  effort: string | null;
  tool: string | null;
  contextWindow: number | null;
}

/** Keep an effort only when `model` (or the daemon default) still offers it. */
export function effortForModel(
  models: readonly ModelInfo[],
  modelId: string | null,
  effort: string | null,
): string | null {
  if (!effort) return null;
  return effortLevels(models, modelId).includes(effort) ? effort : null;
}

/** Drop remembered picks the catalog no longer offers, so a stale setting never
 * pins a new thread to a model, effort or tool that is gone. */
export function resolveDraftPicks(
  picks: StoredDraftPicks,
  models: readonly ModelInfo[],
): ResolvedDraftPicks {
  const model = picks.model && models.some((item) => item.id === picks.model) ? picks.model : null;
  const effort = effortForModel(models, model, picks.effort);
  const tool =
    picks.tool && (DEFAULT_TOOL_MODES as readonly string[]).includes(picks.tool) ? picks.tool : null;
  const parsedWindow = picks.contextWindow ? Number(picks.contextWindow) : NaN;
  const contextWindow = Number.isFinite(parsedWindow) && parsedWindow > 0 ? parsedWindow : null;
  return { model, effort, tool, contextWindow };
}

export function modelLabel(info: ModelInfo | undefined): string {
  if (!info) return "";
  return info.display_name || info.id;
}

export function effortLevels(models: readonly ModelInfo[], modelId: string | null): string[] {
  if (!modelId) return DEFAULT_EFFORTS;
  const info = models.find((item) => item.id === modelId);
  const levels = info?.reasoning_efforts;
  return levels && levels.length > 0 ? levels : DEFAULT_EFFORTS;
}

export function formatCompact(value: number): string {
  const n = Number.isFinite(value) ? value : 0;
  if (Math.abs(n) >= 1_000_000) return (n / 1_000_000).toFixed(1).replace(/\.0$/, "") + "M";
  if (Math.abs(n) >= 1_000) return (n / 1_000).toFixed(1).replace(/\.0$/, "") + "K";
  return String(Math.round(n));
}

export function formatDuration(ms: number): string {
  const value = Number.isFinite(ms) ? ms : 0;
  if (value < 1000) return Math.round(value) + "ms";
  if (value < 60_000) return (value / 1000).toFixed(1).replace(/\.0$/, "") + "s";
  const minutes = Math.floor(value / 60_000);
  const seconds = Math.round((value % 60_000) / 1000);
  return minutes + "m " + seconds + "s";
}

export function formatCost(usd: number | null | undefined): string {
  if (usd === null || usd === undefined || !Number.isFinite(usd)) return "—";
  return "$" + usd.toFixed(3);
}

export function contextPercent(tokens: number, window: number | null): number {
  if (!window || window <= 0) return 0;
  return Math.min(100, Math.round((tokens / window) * 100));
}

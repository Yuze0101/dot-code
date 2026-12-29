import type { ModelInfo } from "./types";

export const DEFAULT_EFFORTS = ["low", "medium", "high", "xhigh", "max"];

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

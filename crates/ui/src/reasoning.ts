import { t, type TranslationKey } from "nsh/i18n";

export const REASONING_EFFORT_ORDER = [
  "none",
  "minimal",
  "low",
  "medium",
  "high",
  "xhigh",
  "max",
  "ultra",
] as const;

const EFFORT_LABEL_KEYS: Record<string, TranslationKey> = {
  default: "reasoning.effort.auto",
  auto: "reasoning.effort.auto",
  none: "reasoning.effort.none",
  minimal: "reasoning.effort.minimal",
  low: "reasoning.effort.low",
  medium: "reasoning.effort.medium",
  high: "reasoning.effort.high",
  xhigh: "reasoning.effort.xhigh",
  max: "reasoning.effort.max",
  ultra: "reasoning.effort.ultra",
};

export function effortLabel(value: string | null | undefined): string {
  if (!value) {
    return t("reasoning.effort.auto");
  }
  const normalized = value.trim().toLowerCase();
  const key = EFFORT_LABEL_KEYS[normalized];
  return key ? t(key) : normalized.toUpperCase();
}

export function clampEffort(
  requested: string | null | undefined,
  supported: string[],
): string | null {
  if (!requested || supported.length === 0) {
    return null;
  }
  const value = requested.trim().toLowerCase();
  if (supported.includes(value)) {
    return value;
  }
  const rank = (level: string) => {
    const index = REASONING_EFFORT_ORDER.indexOf(
      level as (typeof REASONING_EFFORT_ORDER)[number],
    );
    return index >= 0 ? index : Number.POSITIVE_INFINITY;
  };
  const requestedRank = rank(value);
  if (!Number.isFinite(requestedRank)) {
    return null;
  }
  const known = supported
    .map((level, index) => ({ level, rank: rank(level), index }))
    .filter((item) => Number.isFinite(item.rank));
  const below = known
    .filter((item) => item.rank <= requestedRank)
    .sort((a, b) => b.rank - a.rank || a.index - b.index)[0];
  if (below) {
    return below.level;
  }
  return known.sort((a, b) => a.rank - b.rank || a.index - b.index)[0]?.level ?? null;
}

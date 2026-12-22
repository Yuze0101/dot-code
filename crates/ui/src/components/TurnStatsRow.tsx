import { signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import {
  Badge,
  ElapsedTimer,
  KeyValueList,
  type KeyValueGroup,
} from "nsh-glyph";
import { formatTokens, read, type Readable } from "./shared";

export type TurnStatsState = "running" | "done" | "cancelled" | "failed";

export interface TurnStatsView {
  state: TurnStatsState;
  elapsedMs?: number | null;
  steps?: number | null;
  failedSteps?: number | null;
  inputTokens?: number | null;
  outputTokens?: number | null;
  cacheHitPercent?: number | null;
  costUsd?: number | null;
  testsPassed?: number | null;
  testsFailed?: number | null;
  toolCalls?: number | null;
  hasData?: boolean;
}

export interface TurnStatsRowProps {
  stats: Readable<TurnStatsView>;
  expanded?: Readable<boolean | null>;
  onToggle?: (expanded: boolean) => void;
}

function hasAnyData(stats: TurnStatsView): boolean {
  if (stats.hasData === false) {
    return false;
  }
  return (
    stats.elapsedMs !== null && stats.elapsedMs !== undefined ||
    stats.steps !== null && stats.steps !== undefined ||
    stats.failedSteps !== null && stats.failedSteps !== undefined ||
    stats.inputTokens !== null && stats.inputTokens !== undefined ||
    stats.outputTokens !== null && stats.outputTokens !== undefined ||
    stats.cacheHitPercent !== null && stats.cacheHitPercent !== undefined ||
    stats.costUsd !== null && stats.costUsd !== undefined ||
    stats.testsPassed !== null && stats.testsPassed !== undefined ||
    stats.testsFailed !== null && stats.testsFailed !== undefined ||
    stats.toolCalls !== null && stats.toolCalls !== undefined
  );
}

function hasDetail(stats: TurnStatsView): boolean {
  return (
    stats.inputTokens !== null && stats.inputTokens !== undefined ||
    stats.outputTokens !== null && stats.outputTokens !== undefined ||
    stats.cacheHitPercent !== null && stats.cacheHitPercent !== undefined ||
    stats.costUsd !== null && stats.costUsd !== undefined ||
    stats.testsPassed !== null && stats.testsPassed !== undefined ||
    stats.testsFailed !== null && stats.testsFailed !== undefined ||
    stats.toolCalls !== null && stats.toolCalls !== undefined
  );
}

function usageGroups(stats: TurnStatsView): KeyValueGroup[] {
  const groups: KeyValueGroup[] = [];
  const usage = [];
  if (stats.inputTokens !== null && stats.inputTokens !== undefined) {
    usage.push({
      label: t("components.turn_stats_row.usage.input"),
      value: formatTokens(stats.inputTokens),
    });
  }
  if (stats.outputTokens !== null && stats.outputTokens !== undefined) {
    usage.push({
      label: t("components.turn_stats_row.usage.output"),
      value: formatTokens(stats.outputTokens),
    });
  }
  if (stats.cacheHitPercent !== null && stats.cacheHitPercent !== undefined) {
    usage.push({
      label: t("components.turn_stats_row.usage.cache"),
      value: `${Math.round(stats.cacheHitPercent)}`,
      unit: "%",
    });
  }
  if (stats.costUsd !== null && stats.costUsd !== undefined) {
    usage.push({
      label: t("components.turn_stats_row.usage.cost"),
      value: `$${stats.costUsd.toFixed(2)}`,
    });
  }
  if (usage.length > 0) {
    groups.push({ title: t("components.turn_stats_row.group.usage"), rows: usage });
  }
  const tests = [];
  if (stats.testsPassed !== null && stats.testsPassed !== undefined) {
    tests.push({
      label: t("components.turn_stats_row.tests.passed"),
      value: String(stats.testsPassed),
    });
  }
  if (stats.testsFailed !== null && stats.testsFailed !== undefined) {
    tests.push({
      label: t("components.turn_stats_row.tests.failed"),
      value: String(stats.testsFailed),
    });
  }
  if (tests.length > 0) {
    groups.push({ title: t("components.turn_stats_row.group.tests"), rows: tests });
  }
  if (stats.toolCalls !== null && stats.toolCalls !== undefined) {
    groups.push({
      title: t("components.turn_stats_row.group.tools"),
      rows: [
        {
          label: t("components.turn_stats_row.tool_calls"),
          value: String(stats.toolCalls),
        },
      ],
    });
  }
  return groups;
}

export function TurnStatsRow(props: TurnStatsRowProps) {
  const stats = () => read(props.stats);
  const ownOpen = signal(false);
  const expanded = () => read(props.expanded ?? null) ?? ownOpen();
  const toggle = () => {
    const next = !expanded();
    ownOpen.set(next);
    props.onToggle?.(next);
  };
  const prefix = () => {
    switch (stats().state) {
      case "running":
        return t("components.turn_stats_row.prefix.running");
      case "cancelled":
        return t("components.turn_stats_row.prefix.cancelled");
      case "failed":
        return t("components.turn_stats_row.prefix.failed");
      case "done":
        return t("components.turn_stats_row.prefix.done");
    }
  };
  const elapsed = () => {
    const value = stats().elapsedMs;
    return value !== null && value !== undefined ? value : null;
  };
  const showSteps = () =>
    stats().steps !== null && stats().steps !== undefined;
  const failedSteps = () => stats().failedSteps ?? 0;

  return (
    <View testID="turn-stats-row" class="w-full min-w-0">
      <If when={hasAnyData(stats())}>
        <View class="flex w-full min-w-0 flex-col bg-background">
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 px-1 py-1">
            <View
              role="button"
              focusable={hasDetail(stats())}
              accessibilityLabel={
                expanded()
                  ? t("components.turn_stats_row.collapse_accessibility")
                  : t("components.turn_stats_row.expand_accessibility")
              }
              accessibilityState={{ expanded: expanded() }}
              captureKeys="all"
              onPress={() => {
                if (hasDetail(stats())) {
                  toggle();
                }
              }}
              onKeyDown={(event) => {
                if (
                  hasDetail(stats()) &&
                  (event.key === "Enter" || event.key === " ")
                ) {
                  toggle();
                }
              }}
              class={`flex min-h-7 min-w-0 flex-1 flex-row flex-wrap items-center gap-2 ${
                hasDetail(stats())
                  ? "cursor-pointer hover:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                  : ""
              }`}
            >
              <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                {hasDetail(stats()) ? (expanded() ? "▾" : "▸") : "·"}
              </Text>
              <If when={elapsed() !== null}>
                <ElapsedTimer
                  elapsedMs={elapsed() ?? 0}
                  running={stats().state === "running"}
                  paused={stats().state === "cancelled"}
                  label={prefix()}
                  compact
                />
              </If>
              <If when={elapsed() === null}>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  {`${prefix()}…`}
                </Text>
              </If>
              <If when={showSteps()}>
                <Text class="font-mono text-[11px] tabular-nums text-muted-foreground">
                  {t("components.turn_stats_row.steps_count", {
                    count: stats().steps ?? 0,
                  })}
                </Text>
              </If>
              <If when={failedSteps() > 0}>
                <Text class="font-mono text-[11px] font-bold text-destructive">
                  {t("components.turn_stats_row.failed_steps", {
                    count: failedSteps(),
                  })}
                </Text>
              </If>
              <If when={stats().state === "cancelled"}>
                <Badge
                  label={t("components.turn_stats_row.cancelled_badge")}
                  variant="outline"
                />
              </If>
            </View>
          </View>
          <If when={expanded() && hasDetail(stats())}>
            <View
              testID="turn-stats-details"
              class="flex w-full min-w-0 flex-col border-t border-border bg-card px-2 py-2"
            >
              <KeyValueList groups={usageGroups(stats())} dense />
            </View>
          </If>
        </View>
      </If>
    </View>
  );
}

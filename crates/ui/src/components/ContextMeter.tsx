import { computed, Text, View } from "nsh";
import { t } from "nsh/i18n";
import {
  AsciiMeter,
  Button,
  NoticeBanner,
  Popover,
  PopoverContent,
  PopoverTrigger,
  ShimmerLabel,
  StatusLine,
} from "nsh-glyph";
import { formatTokens, read, type Readable } from "./shared";

export interface ContextBreakdownView {
  systemTokens: number;
  toolSchemaTokens: number;
  toolResultTokens: number;
  messageTokens: number;
  imageTokens?: number;
}

export interface ContextDetailsView {
  estimatedTokens: number;
  breakdown: ContextBreakdownView;
  freeTokens?: number | null;
  cacheReadTokens: number;
  compactionThresholdTokens?: number | null;
  manualCompactionAvailable: boolean;
  tokensSource?: "provider_usage" | "estimated";
}

export interface ContextMeterProps {
  usedTokens: Readable<number>;
  contextWindow?: Readable<number | null>;
  details?: Readable<ContextDetailsView | null>;
  compacting?: Readable<boolean>;
  manualCompactionReason?: string;
  onCompact?: () => void;
}

export function ContextMeter(props: ContextMeterProps) {
  const used = () => Math.max(0, read(props.usedTokens));
  const window = () => {
    const value = read(props.contextWindow ?? null);
    return value !== null && value > 0 ? value : null;
  };
  const details = () => read(props.details ?? null);
  const compacting = () => read(props.compacting ?? false);
  const percent = computed(() => {
    const size = window();
    return size === null ? 0 : Math.min(100, Math.max(0, (used() / size) * 100));
  });
  const label = () => {
    if (window() === null) {
      return used() > 0
        ? t("components.context_meter.label.used", { used: formatTokens(used()) })
        : t("components.context_meter.label.empty");
    }
    return t("components.context_meter.label.window", {
      used: formatTokens(used()),
      total: formatTokens(window()),
    });
  };
  const tone = () => {
    if (window() !== null && used() > window()!) {
      return "text-destructive";
    }
    if (window() !== null && percent() >= 80) {
      return "text-accent-foreground";
    }
    return "text-foreground";
  };
  const size = () => window();
  const free = () => {
    const explicit = details()?.freeTokens;
    if (explicit !== undefined && explicit !== null) {
      return explicit;
    }
    const limit = size();
    return limit === null ? null : Math.max(0, limit - used());
  };
  const cacheHit = () => {
    const cache = details()?.cacheReadTokens ?? 0;
    if (used() <= 0 || cache <= 0) {
      return "—";
    }
    return `${Math.min(100, Math.round((cache / used()) * 100))}%`;
  };
  const compactAvailable = () => details()?.manualCompactionAvailable === true;
  const compactReason = () =>
    props.manualCompactionReason ?? t("components.context_meter.compact.unavailable");

  return (
    <View testID="context-meter" class="relative flex min-w-0 max-w-full flex-row items-center">
      <Popover placement="bottom" align="end">
        <PopoverTrigger
          label={null}
          accessibilityLabel={t("components.context_meter.trigger.accessibility", {
            label: label(),
          })}
          class="flex min-w-0 max-w-full cursor-pointer flex-row items-center gap-2 border border-border bg-background px-2 py-1 hover:border-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          <View class={`min-w-0 truncate font-mono text-meta font-bold ${tone()}`}>
            <If when={compacting()}>
              <ShimmerLabel
                label={t("components.context_meter.label.compacting")}
                state="running"
                animated={false}
              />
            </If>
            <If when={!compacting()}>
              <Text class={`font-mono text-meta font-bold ${tone()}`}>{label()}</Text>
            </If>
          </View>
          <Text class="shrink-0 font-mono text-meta text-muted-foreground">▾</Text>
        </PopoverTrigger>
        <PopoverContent contentClass="w-80">
          <View testID="context-popover" class="flex w-full min-w-0 flex-col gap-2">
            <View class="flex w-full min-w-0 flex-row flex-wrap items-center justify-between gap-2">
              <Text class="font-mono text-meta font-bold text-muted-foreground">
                {t("components.context_meter.popover.title")}
              </Text>
              <Text class="font-mono text-meta font-bold text-foreground">{label()}</Text>
            </View>
            <If when={window() !== null}>
              <AsciiMeter
                value={percent()}
                width={24}
                style="blocks"
                accessibilityLabel={t("components.context_meter.meter.accessibility", {
                  percent: Math.round(percent()),
                })}
              />
            </If>
            <If when={window() === null}>
              <Text class="font-mono text-meta text-muted-foreground">
                {t("components.context_meter.window_unknown")}
              </Text>
            </If>
            <View class="flex w-full min-w-0 flex-col gap-1">
              <StatusLine
                label={t("components.context_meter.stat.system")}
                value={formatTokens(details()?.breakdown.systemTokens)}
                tone="active"
              />
              <StatusLine
                label={t("components.context_meter.stat.tool_schema")}
                value={formatTokens(details()?.breakdown.toolSchemaTokens)}
                tone="active"
              />
              <StatusLine
                label={t("components.context_meter.stat.tool_results")}
                value={formatTokens(details()?.breakdown.toolResultTokens)}
                tone="active"
              />
              <StatusLine
                label={t("components.context_meter.stat.messages")}
                value={formatTokens(details()?.breakdown.messageTokens)}
                tone="active"
              />
              <StatusLine
                label={t("components.context_meter.stat.images")}
                value={formatTokens(details()?.breakdown.imageTokens ?? 0)}
                tone="active"
              />
              <StatusLine
                label={t("components.context_meter.stat.estimate")}
                value={formatTokens(details()?.estimatedTokens ?? used())}
                tone="muted"
              />
              <StatusLine
                label={t("components.context_meter.stat.source")}
                value={
                  details()?.tokensSource === "provider_usage"
                    ? t("components.context_meter.source.provider_usage")
                    : t("components.context_meter.source.estimated")
                }
                tone="muted"
              />
              <StatusLine
                label={t("components.context_meter.stat.cache_hit")}
                value={cacheHit()}
                tone={cacheHit() === "—" ? "muted" : "success"}
              />
              <StatusLine
                label={t("components.context_meter.stat.free")}
                value={formatTokens(free())}
                tone={free() !== null && free()! < 1000 ? "warning" : "active"}
              />
              <StatusLine
                label={t("components.context_meter.stat.threshold")}
                value={formatTokens(details()?.compactionThresholdTokens)}
                tone="muted"
              />
            </View>
            <View class="flex w-full min-w-0 flex-col gap-1 border-t border-border pt-2">
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                <Button
                  label={t("components.context_meter.action.compact")}
                  icon="archive"
                  variant="outline"
                  size="xs"
                  disabled={!compactAvailable() || !props.onCompact}
                  accessibilityLabel={t(
                    "components.context_meter.action.compact_accessibility",
                  )}
                  onPress={() => props.onCompact?.()}
                />
                <Text class="min-w-0 flex-1 font-mono text-meta text-muted-foreground">
                  {compactAvailable()
                    ? t("components.context_meter.compact.available")
                    : compactReason()}
                </Text>
              </View>
              <Button
                label={t("components.context_meter.action.clear_output")}
                icon="trash"
                variant="ghost"
                size="xs"
                disabled
                accessibilityLabel={t(
                  "components.context_meter.action.clear_output_accessibility",
                )}
              />
              <Text class="font-mono text-meta text-muted-foreground">
                {t("components.context_meter.clear.unavailable")}
              </Text>
            </View>
            <If when={window() !== null && used() > window()!}>
              <NoticeBanner
                tone="danger"
                title={t("components.context_meter.overflow.title")}
                body={t("components.context_meter.overflow.body")}
              />
            </If>
          </View>
        </PopoverContent>
      </Popover>
    </View>
  );
}

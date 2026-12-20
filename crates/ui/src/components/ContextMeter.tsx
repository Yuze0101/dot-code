import { computed, Text, View } from "nsh";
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
}

export interface ContextDetailsView {
  estimatedTokens: number;
  breakdown: ContextBreakdownView;
  freeTokens?: number | null;
  cacheReadTokens: number;
  compactionThresholdTokens?: number | null;
  manualCompactionAvailable: boolean;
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
      return used() > 0 ? `CTX ${formatTokens(used())}` : "CTX —";
    }
    return `CTX ${formatTokens(used())} / ${formatTokens(window())}`;
  };
  const tone = () => {
    if (window() !== null && used() > window()!) {
      return "text-destructive";
    }
    if (window() !== null && percent() >= 80) {
      return "text-primary";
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
    props.manualCompactionReason ??
    "Manual compaction is unavailable in this host build; overflow fallback remains available.";

  return (
    <View testID="context-meter" class="relative flex min-w-0 max-w-full flex-row items-center">
      <Popover placement="bottom" align="end">
        <PopoverTrigger
          label={label()}
          accessibilityLabel={`Context usage: ${label()}. Open context breakdown.`}
          class="flex min-w-0 max-w-full cursor-pointer flex-row items-center gap-1.5 border border-border bg-background px-2 py-1 hover:border-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary"
        >
          <View class={`min-w-0 truncate font-mono text-[11px] font-bold ${tone()}`}>
            <If when={compacting()}>
              <ShimmerLabel label="CTX" state="running" animated={false} />
            </If>
            <If when={!compacting()}>
              <Text class={`font-mono text-[11px] font-bold ${tone()}`}>{label()}</Text>
            </If>
          </View>
          <Text class="shrink-0 font-mono text-[10px] text-muted-foreground">▾</Text>
        </PopoverTrigger>
        <PopoverContent contentClass="w-80">
          <View testID="context-popover" class="flex w-full min-w-0 flex-col gap-2">
            <View class="flex w-full min-w-0 flex-row flex-wrap items-center justify-between gap-2">
              <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                :: CONTEXT
              </Text>
              <Text class="font-mono text-[11px] font-bold text-foreground">{label()}</Text>
            </View>
            <AsciiMeter
              value={percent()}
              width={24}
              style="blocks"
              accessibilityLabel={`Context ${Math.round(percent())} percent full`}
            />
            <View class="flex w-full min-w-0 flex-col gap-1">
              <StatusLine
                label="SYSTEM"
                value={formatTokens(details()?.breakdown.systemTokens)}
                tone="active"
              />
              <StatusLine
                label="TOOL SCHEMA"
                value={formatTokens(details()?.breakdown.toolSchemaTokens)}
                tone="active"
              />
              <StatusLine
                label="TOOL RESULTS"
                value={formatTokens(details()?.breakdown.toolResultTokens)}
                tone="active"
              />
              <StatusLine
                label="MESSAGES"
                value={formatTokens(details()?.breakdown.messageTokens)}
                tone="active"
              />
              <StatusLine
                label="ESTIMATE"
                value={formatTokens(details()?.estimatedTokens ?? used())}
                tone="muted"
              />
              <StatusLine
                label="CACHE HIT"
                value={cacheHit()}
                tone={cacheHit() === "—" ? "muted" : "success"}
              />
              <StatusLine
                label="FREE"
                value={formatTokens(free())}
                tone={free() !== null && free()! < 1000 ? "warning" : "active"}
              />
              <StatusLine
                label="THRESHOLD"
                value={formatTokens(details()?.compactionThresholdTokens)}
                tone="muted"
              />
            </View>
            <View class="flex w-full min-w-0 flex-col gap-1 border-t border-border pt-2">
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                <Button
                  label="COMPACT NOW"
                  variant="outline"
                  size="xs"
                  disabled={!compactAvailable() || !props.onCompact}
                  accessibilityLabel="Compact context now"
                  onPress={() => props.onCompact?.()}
                />
                <Text class="min-w-0 flex-1 font-mono text-[11px] text-muted-foreground">
                  {compactAvailable()
                    ? "Replace older context with a maintained summary."
                    : compactReason()}
                </Text>
              </View>
              <Button
                label="CLEAR OLD TOOL OUTPUT"
                variant="ghost"
                size="xs"
                disabled
                accessibilityLabel="Clear old tool output"
              />
              <Text class="font-mono text-[11px] text-muted-foreground">
                Unavailable: old output cleanup is not exposed by this host.
              </Text>
            </View>
            <If when={window() !== null && used() > window()!}>
              <NoticeBanner
                tone="danger"
                title="CONTEXT OVERFLOW"
                body="Start a new conversation or let the host compact before the next model call."
              />
            </If>
          </View>
        </PopoverContent>
      </Popover>
    </View>
  );
}

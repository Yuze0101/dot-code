import { signal, Text, View } from "nsh";
import {
  AsciiRule,
  Badge,
  Button,
  ShimmerLabel,
} from "nsh-glyph";
import { formatTokens, read, type Readable } from "./shared";

export interface CompactionSummaryView {
  body: string;
  goal?: string | null;
  done?: string[];
  todo?: string[];
  charCount?: number | null;
}

export interface CompactionDividerProps {
  beforeTokens: Readable<number | null>;
  afterTokens: Readable<number | null>;
  state?: Readable<"compacting" | "done">;
  trigger?: Readable<"auto" | "manual">;
  summary?: Readable<CompactionSummaryView | null>;
  summaryDeleted?: Readable<boolean>;
  expanded?: Readable<boolean | null>;
  onToggle?: (expanded: boolean) => void;
  manualCompactionAvailable?: Readable<boolean>;
  onManualCompact?: () => void;
}

function withCommas(value: number): string {
  return String(Math.max(0, Math.round(value))).replace(
    /\B(?=(\d{3})+(?!\d))/g,
    ",",
  );
}

export function CompactionDivider(props: CompactionDividerProps) {
  const before = () => read(props.beforeTokens);
  const after = () => read(props.afterTokens);
  const state = () => read(props.state ?? "done");
  const trigger = () => read(props.trigger ?? "auto");
  const summary = () => read(props.summary ?? null);
  const summaryDeleted = () => read(props.summaryDeleted ?? false);
  const manualAvailable = () => read(props.manualCompactionAvailable ?? false);
  const ownOpen = signal(false);
  const expanded = () => read(props.expanded ?? null) ?? ownOpen();
  const charCount = () => {
    const current = summary();
    if (!current) {
      return 0;
    }
    return current.charCount ?? current.body.length;
  };
  const toggle = () => {
    const next = !expanded();
    ownOpen.set(next);
    props.onToggle?.(next);
  };

  return (
    <View
      testID="compaction-divider"
      class="flex w-full min-w-0 flex-col gap-1 bg-background text-foreground"
    >
      <AsciiRule
        label={state() === "compacting" ? "COMPACTING CONTEXT" : "CONTEXT COMPACTED"}
        stretch
        length={8}
      />
      <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 px-1">
        <If when={state() === "compacting"}>
          <ShimmerLabel label="Compacting context" state="running" />
        </If>
        <If when={state() === "done"}>
          <View class="flex min-w-0 flex-row flex-wrap items-baseline gap-1.5">
            <Text class="font-[family-name:Doto,monospace] text-[18px] font-bold leading-none tabular-nums text-foreground">
              {formatTokens(before())}
            </Text>
            <Text class="font-mono text-[13px] text-muted-foreground">→</Text>
            <Text class="font-[family-name:Doto,monospace] text-[18px] font-bold leading-none tabular-nums text-foreground">
              {formatTokens(after())}
            </Text>
            <Text class="font-mono text-[11px] font-bold text-muted-foreground">
              TOKENS
            </Text>
          </View>
          <View class="flex-1" />
          <Badge
            label={trigger() === "auto" ? "自动压缩" : "手动压缩"}
            variant="outline"
          />
          <If when={manualAvailable() && props.onManualCompact !== undefined}>
            <Button
              label="手动压缩"
              variant="ghost"
              size="xs"
              accessibilityLabel="手动压缩上下文"
              onPress={props.onManualCompact}
            />
          </If>
        </If>
      </View>

      <If when={state() === "done"}>
        <If when={summaryDeleted()}>
          <Text class="bg-secondary px-3 py-2 font-mono text-[11px] text-muted-foreground">
            摘要已从本机移除（不修改上下文数据）。
          </Text>
        </If>
        <If when={!summaryDeleted() && summary() === null}>
          <Text class="bg-secondary px-3 py-2 font-mono text-[11px] text-muted-foreground">
            没有可展开的摘要。
          </Text>
        </If>
        <If when={!summaryDeleted() && summary() !== null}>
          <View class="flex w-full min-w-0 flex-col">
            <View
              role="button"
              focusable
              accessibilityLabel={
                expanded() ? "收起压缩摘要" : "展开压缩摘要"
              }
              accessibilityState={{ expanded: expanded() }}
              captureKeys="all"
              onPress={toggle}
              onKeyDown={(event) => {
                if (event.key === "Enter" || event.key === " ") {
                  toggle();
                }
              }}
              class="flex min-h-8 w-full min-w-0 cursor-pointer flex-row items-center gap-2 px-1 py-1 hover:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
            >
              <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                {expanded() ? "▾" : "▸"}
              </Text>
              <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-foreground">
                {`摘要（可展开 · ${withCommas(charCount())} 字）`}
              </Text>
              <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                保留最近 2 轮原文
              </Text>
            </View>
            <If when={expanded()}>
              <View
                testID="compaction-summary"
                class="flex w-full min-w-0 flex-col gap-2 bg-secondary px-3 py-3"
              >
                <Text class="font-mono text-[13px] leading-relaxed text-foreground">
                  {summary()!.body}
                </Text>
                <If when={(summary()!.goal ?? "").length > 0}>
                  <View class="flex w-full min-w-0 flex-col gap-0.5">
                    <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                      目标
                    </Text>
                    <Text class="font-mono text-[13px] text-foreground">
                      {summary()!.goal ?? ""}
                    </Text>
                  </View>
                </If>
                <If when={(summary()!.done ?? []).length > 0}>
                  <View class="flex w-full min-w-0 flex-col gap-0.5">
                    <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                      已完成
                    </Text>
                    {(summary()!.done ?? []).map((item) => (
                      <Text class="font-mono text-[11px] text-foreground">
                        {`[OK] ${item}`}
                      </Text>
                    ))}
                  </View>
                </If>
                <If when={(summary()!.todo ?? []).length > 0}>
                  <View class="flex w-full min-w-0 flex-col gap-0.5">
                    <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                      待办
                    </Text>
                    {(summary()!.todo ?? []).map((item) => (
                      <Text class="font-mono text-[11px] text-foreground">
                        {`[ ] ${item}`}
                      </Text>
                    ))}
                  </View>
                </If>
                <Text class="border-t border-border pt-2 font-mono text-[11px] text-muted-foreground">
                  :: 摘要仅用于显示，修改或移除不会改写会话上下文
                </Text>
              </View>
            </If>
          </View>
        </If>
      </If>
    </View>
  );
}

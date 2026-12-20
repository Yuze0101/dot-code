import { signal, Text, View } from "nsh";
import {
  Badge,
  Button,
  Kbd,
  ShimmerLabel,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

export type SessionRecapState = "generating" | "ready" | "read";

export interface SessionRecapView {
  eligible: boolean;
  state: SessionRecapState;
  agoLabel: string;
  summary: string;
  detail?: string | null;
  notificationWake?: boolean;
  regenerating?: boolean;
}

export interface SessionRecapCardProps {
  recap: Readable<SessionRecapView>;
  expanded?: Readable<boolean | null>;
  onToggle?: (expanded: boolean) => void;
  onRegenerate?: () => void;
  onMarkRead?: () => void;
}

export function SessionRecapCard(props: SessionRecapCardProps) {
  const recap = () => read(props.recap);
  const ownOpen = signal(false);
  const expanded = () => read(props.expanded ?? null) ?? ownOpen();
  const busy = () =>
    recap().state === "generating" || recap().regenerating === true;
  const toggle = () => {
    const next = !expanded();
    ownOpen.set(next);
    props.onToggle?.(next);
  };
  const regenerate = () => {
    if (busy() || props.onRegenerate === undefined) {
      return;
    }
    props.onRegenerate();
  };

  return (
    <View testID="session-recap-card" class="w-full min-w-0">
      <If when={recap().eligible}>
        <View class="flex w-full min-w-0 flex-col border-t border-border bg-card">
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 px-3 py-2">
            <View
              role="button"
              focusable
              accessibilityLabel={expanded() ? "收起会话回顾" : "展开会话回顾"}
              accessibilityState={{ expanded: expanded() }}
              captureKeys="all"
              onPress={toggle}
              onKeyDown={(event) => {
                if (event.key === "Enter" || event.key === " ") {
                  toggle();
                }
              }}
              class="flex min-h-7 min-w-0 flex-1 cursor-pointer flex-row items-center gap-2 hover:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
            >
              <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                {expanded() ? "▾" : "▸"}
              </Text>
              <Text class="shrink-0 font-mono text-[11px] font-bold text-foreground">
                你不在时
              </Text>
              <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                {`· ${recap().agoLabel}`}
              </Text>
              <If when={recap().notificationWake === true && !expanded()}>
                <Badge label="通知唤起 · 一行" variant="outline" />
              </If>
            </View>
            <If when={recap().state === "read"}>
              <Badge label="[✓] 已读" variant="outline" />
            </If>
            <View
              role="button"
              focusable={!busy() && props.onRegenerate !== undefined}
              accessibilityLabel="使用 /recap 重新生成回顾"
              captureKeys="all"
              onPress={regenerate}
              onKeyDown={(event) => {
                if (event.key === "Enter" || event.key === " ") {
                  regenerate();
                }
              }}
              class={`flex min-h-7 shrink-0 flex-row items-center gap-1 px-1 ${
                busy() || props.onRegenerate === undefined
                  ? "opacity-40"
                  : "cursor-pointer hover:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
              }`}
            >
              <Kbd label="/recap" />
              <Text class="font-mono text-[11px] text-muted-foreground">
                重新生成
              </Text>
            </View>
          </View>

          <If when={recap().state === "generating"}>
            <View class="flex w-full min-w-0 flex-row items-center gap-2 border-t border-border px-3 py-2">
              <ShimmerLabel
                label="正在生成回顾"
                state="running"
                count={recap().regenerating ? "手动" : "自动"}
              />
            </View>
          </If>

          <If when={recap().state !== "generating" && expanded()}>
            <View
              testID="session-recap-body"
              class="flex w-full min-w-0 flex-col gap-2 border-t border-border px-3 py-2"
            >
              <Text class="font-mono text-[13px] leading-relaxed text-foreground">
                {recap().summary}
              </Text>
              <If when={(recap().detail ?? "").length > 0}>
                <Text class="font-mono text-[13px] leading-relaxed text-muted-foreground">
                  {recap().detail ?? ""}
                </Text>
              </If>
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                <If when={recap().state !== "read" && props.onMarkRead !== undefined}>
                  <Button
                    label="标为已读"
                    variant="outline"
                    size="xs"
                    accessibilityLabel="将会话回顾标为已读"
                    onPress={props.onMarkRead}
                  />
                </If>
                <If when={props.onMarkRead === undefined && recap().state !== "read"}>
                  <Text class="font-mono text-[11px] text-muted-foreground">
                    标为已读不可用：宿主未提供回调。
                  </Text>
                </If>
                <View class="flex-1" />
                <Text class="font-mono text-[11px] text-muted-foreground">
                  :: 仅当离开超过 3 轮且非刚离开时显示
                </Text>
              </View>
            </View>
          </If>
        </View>
      </If>
    </View>
  );
}

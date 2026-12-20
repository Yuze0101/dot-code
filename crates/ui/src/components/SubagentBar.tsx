import { Text, View } from "nsh";
import {
  Badge,
  Button,
  Kbd,
  Tabs,
  TabsList,
  TabsTrigger,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

export type SubagentStatus = "running" | "completed" | "failed" | "stopped";

export interface SubagentTab {
  id: string;
  label: string;
  kind?: "main" | "subagent" | "job";
  status: SubagentStatus;
  reason?: string | null;
  detail?: string | null;
  unread?: boolean;
  badge?: string | null;
}

export interface SubagentBarProps {
  tabs: Readable<SubagentTab[]>;
  activeId: Readable<string>;
  onSelect?: (id: string) => void;
  onBack?: () => void;
}

function statusMark(status: SubagentStatus): string {
  switch (status) {
    case "running":
      return "●";
    case "completed":
      return "✓";
    case "failed":
      return "[!]";
    case "stopped":
      return "/";
  }
}

export function SubagentBar(props: SubagentBarProps) {
  const tabs = () => {
    const list = read(props.tabs);
    if (list.some((tab) => tab.id === "main")) {
      return list;
    }
    return [
      {
        id: "main",
        label: "主会话",
        kind: "main" as const,
        status: "completed" as const,
      },
      ...list,
    ];
  };
  const activeId = () => read(props.activeId);
  const hasChildren = () => tabs().some((tab) => tab.id !== "main");
  const pulseId = () => {
    const active = tabs().find(
      (tab) => tab.id === activeId() && tab.status === "running",
    );
    if (active) {
      return active.id;
    }
    return tabs().find((tab) => tab.status === "running")?.id ?? null;
  };
  const failedReasons = () =>
    tabs().filter((tab) => tab.status === "failed" && (tab.reason ?? "").length > 0);
  const selectRelative = (delta: number) => {
    const list = tabs();
    if (list.length === 0) {
      return;
    }
    const current = Math.max(
      0,
      list.findIndex((tab) => tab.id === activeId()),
    );
    const next = list[(current + delta + list.length) % list.length];
    if (next && next.id !== activeId()) {
      props.onSelect?.(next.id);
    }
  };

  return (
    <View testID="subagent-bar" class="w-full min-w-0">
      <If when={hasChildren()}>
        <View
          class="flex w-full min-w-0 flex-col border-b border-border bg-background"
          onKeyDown={(event) => {
            if (event.isComposing) {
              return;
            }
            if (event.key === "ArrowDown") {
              selectRelative(1);
            } else if (event.key === "ArrowUp") {
              selectRelative(-1);
            } else if (event.key === "ArrowLeft") {
              if (activeId() !== "main") {
                props.onBack?.();
              }
            }
          }}
        >
          <Tabs
            value={activeId()}
            orientation="horizontal"
            onValueChange={(event) => props.onSelect?.(event.value)}
          >
            <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 px-2 py-1">
              <View class="min-w-0 flex-1">
                <TabsList
                  variant="line"
                  maxVisible={6}
                  accessibilityLabel="主会话与子代理"
                >
                  {tabs().map((tab) => (
                    <TabsTrigger
                      value={tab.id}
                      label={`${statusMark(tab.status)} ${
                        tab.kind === "job" ? `Job: ${tab.label}` : tab.label
                      }`}
                      running={tab.id === pulseId()}
                      unread={tab.unread === true}
                      badge={
                        tab.badge ??
                        (tab.kind === "job" ? "[BG]" : undefined)
                      }
                      accessibilityLabel={`${tab.label} · ${tab.status}`}
                    />
                  ))}
                </TabsList>
              </View>
              <View class="flex shrink-0 flex-row flex-wrap items-center gap-1.5">
                <Kbd label="↑↓" />
                <Kbd label="←" />
                <If when={activeId() !== "main" && props.onBack !== undefined}>
                  <Button
                    label="主会话"
                    variant="ghost"
                    size="xs"
                    icon="chevron-left"
                    accessibilityLabel="返回主会话"
                    onPress={props.onBack}
                  />
                </If>
                <If when={activeId() !== "main" && props.onBack === undefined}>
                  <Text class="font-mono text-[11px] text-muted-foreground">
                    返回主会话不可用（宿主未提供回调）
                  </Text>
                </If>
              </View>
            </View>
          </Tabs>
          <If when={failedReasons().length > 0}>
            <View class="flex w-full min-w-0 flex-col gap-0.5 px-3 pb-1">
              {failedReasons().map((tab) => (
                <View class="flex min-w-0 flex-row items-center gap-1.5">
                  <Text class="shrink-0 font-mono text-[11px] font-bold text-destructive">
                    [!]
                  </Text>
                  <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-destructive">
                    {`${tab.label} 失败 · ${tab.reason ?? ""}`}
                  </Text>
                </View>
              ))}
            </View>
          </If>
        </View>
      </If>
    </View>
  );
}

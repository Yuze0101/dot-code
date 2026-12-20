import { signal, Text, View } from "nsh";
import {
  Badge,
  Button,
  Kbd,
  Tabs,
  TabsList,
  TabsTrigger,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

export interface TerminalTabView {
  id: string;
  title: string;
  cwdLabel?: string | null;
  running?: boolean;
  exitCode?: number | null;
  unread?: boolean;
}

export interface TerminalTabsProps {
  tabs: Readable<TerminalTabView[]>;
  activeId: Readable<string | null>;
  hideWhenSingle?: boolean;
  maxVisible?: number;
  newTabKey?: string | null;
  closeConfirm?: Readable<boolean>;
  reopened?: Readable<boolean>;
  error?: Readable<string | null>;
  onSelect?: (id: string) => void;
  onClose?: (id: string) => void;
  onNewTab?: () => void;
  onReopen?: () => void;
}

export function TerminalTabs(props: TerminalTabsProps) {
  const tabs = () => read(props.tabs);
  const activeId = () => read(props.activeId);
  const hideWhenSingle = () => props.hideWhenSingle !== false;
  const closeConfirm = () => read(props.closeConfirm ?? true);
  const reopened = () => read(props.reopened ?? false);
  const error = () => read(props.error ?? null);
  const pendingClose = signal<string | null>(null);
  const hidden = () =>
    tabs().length === 0 || (hideWhenSingle() && tabs().length === 1);
  const pulseId = () => {
    const active = tabs().find(
      (tab) => tab.id === activeId() && tab.running === true,
    );
    if (active) {
      return active.id;
    }
    return tabs().find((tab) => tab.running === true)?.id ?? null;
  };
  const requestClose = (id: string) => {
    const tab = tabs().find((entry) => entry.id === id);
    if (!tab) {
      return;
    }
    if (tab.running === true && closeConfirm()) {
      pendingClose.set(id);
      return;
    }
    props.onClose?.(id);
  };
  const pendingTab = () =>
    tabs().find((tab) => tab.id === pendingClose()) ?? null;
  const badgeFor = (tab: TerminalTabView) => {
    if (tab.exitCode !== null && tab.exitCode !== undefined) {
      return tab.exitCode === 0 ? "[OK] 0" : `[!] ${tab.exitCode}`;
    }
    return undefined;
  };
  const labelFor = (tab: TerminalTabView) =>
    (tab.cwdLabel ?? "").length > 0
      ? `${tab.title} · ${tab.cwdLabel ?? ""}`
      : tab.title;

  return (
    <View
      testID="terminal-tabs"
      class="flex w-full min-w-0 flex-col border-b border-border bg-background"
    >
      <If when={!hidden()}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 px-2 py-1">
          <View class="min-w-0 flex-1">
            <Tabs
              value={activeId() ?? tabs()[0]?.id ?? ""}
              orientation="horizontal"
              onValueChange={(event) => props.onSelect?.(event.value)}
              onClose={(event) => requestClose(event.value)}
            >
              <TabsList
                variant="line"
                maxVisible={props.maxVisible ?? 6}
                accessibilityLabel="终端标签"
              >
                {tabs().map((tab) => (
                  <TabsTrigger
                    value={tab.id}
                    label={labelFor(tab)}
                    closable={props.onClose !== undefined}
                    running={tab.id === pulseId()}
                    unread={tab.unread === true}
                    badge={badgeFor(tab)}
                    accessibilityLabel={`${labelFor(tab)}${
                      tab.running === true ? " · 运行中" : ""
                    }${
                      tab.exitCode !== null && tab.exitCode !== undefined
                        ? ` · 退出码 ${tab.exitCode}`
                        : ""
                    }`}
                  />
                ))}
              </TabsList>
            </Tabs>
          </View>
          <View class="flex shrink-0 flex-row flex-wrap items-center gap-1.5">
            <Button
              label="新建终端"
              variant="ghost"
              size="icon-xs"
              icon="plus"
              disabled={props.onNewTab === undefined}
              accessibilityLabel="新建终端标签"
              accessibilityHint={
                props.onNewTab === undefined
                  ? "新建终端不可用：宿主未提供终端回调"
                  : undefined
              }
              onPress={props.onNewTab}
            />
            <If when={props.newTabKey !== null && props.newTabKey !== undefined}>
              <Kbd label={props.newTabKey ?? ""} />
            </If>
            <If when={props.onNewTab === undefined}>
              <Text class="font-mono text-[11px] text-muted-foreground">
                新建终端不可用：宿主未提供终端回调
              </Text>
            </If>
            <If when={reopened()}>
              <Badge label="[OK] 已重开" variant="accent" />
              <Button
                label="重开"
                variant="ghost"
                size="xs"
                disabled={props.onReopen === undefined}
                accessibilityLabel="重新打开终端"
                onPress={props.onReopen}
              />
              <If when={props.onReopen === undefined}>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  重开不可用：宿主未提供终端回调
                </Text>
              </If>
            </If>
          </View>
        </View>
      </If>

      <If when={pendingTab() !== null}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 border-l-destructive bg-card px-3 py-2">
          <Text class="shrink-0 font-mono text-[11px] font-bold text-destructive">
            [!]
          </Text>
          <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-foreground">
            {`关闭运行中的终端 ${pendingTab()?.title ?? ""}？会终止进程并丢弃未保存输出。`}
          </Text>
          <Button
            label="确认关闭"
            variant="destructive"
            size="xs"
            accessibilityLabel="确认关闭运行中的终端"
            onPress={() => {
              const id = pendingClose();
              pendingClose.set(null);
              if (id !== null) {
                props.onClose?.(id);
              }
            }}
          />
          <Button
            label="取消"
            variant="ghost"
            size="xs"
            accessibilityLabel="取消关闭终端"
            onPress={() => pendingClose.set(null)}
          />
        </View>
      </If>

      <If when={error() !== null}>
        <Text class="px-3 py-1.5 font-mono text-[11px] font-bold text-destructive">
          {`[ERR] ${error()}`}
        </Text>
      </If>

      <Text class="px-3 py-1 font-mono text-[11px] text-muted-foreground">
        :: 终端输出仅留在本机抽屉，永不自动写入模型上下文
      </Text>
    </View>
  );
}

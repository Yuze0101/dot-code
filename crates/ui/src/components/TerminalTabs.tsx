import { t } from "nsh/i18n";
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
  const tabAccessibleLabel = (tab: TerminalTabView) => {
    const label = labelFor(tab);
    const exitCode = tab.exitCode;
    if (
      tab.running === true &&
      exitCode !== null &&
      exitCode !== undefined
    ) {
      return t("components.terminal_tabs.tab_accessible_running_exit", {
        label,
        code: exitCode,
      });
    }
    if (tab.running === true) {
      return t("components.terminal_tabs.tab_accessible_running", { label });
    }
    if (exitCode !== null && exitCode !== undefined) {
      return t("components.terminal_tabs.tab_accessible_exit", {
        label,
        code: exitCode,
      });
    }
    return label;
  };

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
                accessibilityLabel={t("components.terminal_tabs.tabs_accessible")}
              >
                {tabs().map((tab) => (
                  <TabsTrigger
                    value={tab.id}
                    label={labelFor(tab)}
                    closable={props.onClose !== undefined}
                    running={tab.id === pulseId()}
                    unread={tab.unread === true}
                    badge={badgeFor(tab)}
                    accessibilityLabel={tabAccessibleLabel(tab)}
                  />
                ))}
              </TabsList>
            </Tabs>
          </View>
          <View class="flex shrink-0 flex-row flex-wrap items-center gap-2">
            <Button
              label={t("components.terminal_tabs.new_terminal")}
              variant="ghost"
              size="xs"
              icon="plus"
              disabled={props.onNewTab === undefined}
              accessibilityLabel={t(
                "components.terminal_tabs.new_terminal_accessible",
              )}
              accessibilityHint={
                props.onNewTab === undefined
                  ? t("components.terminal_tabs.new_terminal_unavailable")
                  : undefined
              }
              onPress={props.onNewTab}
            />
            <If when={props.newTabKey !== null && props.newTabKey !== undefined}>
              <Kbd label={props.newTabKey ?? ""} />
            </If>
            <If when={props.onNewTab === undefined}>
              <Text class="font-mono text-meta text-muted-foreground">
                {t("components.terminal_tabs.new_terminal_unavailable")}
              </Text>
            </If>
            <If when={reopened()}>
              <Badge
                label={t("components.terminal_tabs.reopened_badge")}
                variant="accent"
              />
              <Button
                label={t("components.terminal_tabs.reopen")}
                icon="refresh"
                variant="ghost"
                size="xs"
                disabled={props.onReopen === undefined}
                accessibilityLabel={t(
                  "components.terminal_tabs.reopen_accessible",
                )}
                onPress={props.onReopen}
              />
              <If when={props.onReopen === undefined}>
                <Text class="font-mono text-meta text-muted-foreground">
                  {t("components.terminal_tabs.reopen_unavailable")}
                </Text>
              </If>
            </If>
          </View>
        </View>
      </If>

      <If when={pendingTab() !== null}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 border-l-destructive bg-card px-3 py-2">
          <Text class="shrink-0 font-mono text-meta font-bold text-destructive">
            [!]
          </Text>
          <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
            {t("components.terminal_tabs.close_running_confirm", {
              title: pendingTab()?.title ?? "",
            })}
          </Text>
          <Button
            label={t("components.terminal_tabs.confirm_close")}
            icon="check"
            variant="destructive"
            size="xs"
            accessibilityLabel={t(
              "components.terminal_tabs.confirm_close_accessible",
            )}
            onPress={() => {
              const id = pendingClose();
              pendingClose.set(null);
              if (id !== null) {
                props.onClose?.(id);
              }
            }}
          />
          <Button
            label={t("components.terminal_tabs.cancel")}
            icon="close"
            variant="ghost"
            size="xs"
            accessibilityLabel={t(
              "components.terminal_tabs.cancel_close_accessible",
            )}
            onPress={() => pendingClose.set(null)}
          />
        </View>
      </If>

      <If when={error() !== null}>
        <Text class="px-3 py-2 font-mono text-meta font-bold text-destructive">
          {`[ERR] ${error()}`}
        </Text>
      </If>

      <Text class="px-3 py-1 font-mono text-meta text-muted-foreground">
        {t("components.terminal_tabs.footer_hint")}
      </Text>
    </View>
  );
}

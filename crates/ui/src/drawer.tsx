import { platform, Scroll, signal, Text, View } from "nsh";
import { Button, PixelIcon } from "nsh-glyph";
import type { AppModel, DrawerKind, FilePreviewTarget } from "./app-model";
import { ActivityPanel } from "./drawer-activity";
import { ChangesPanel } from "./drawer-changes";
import { FilesPanel } from "./drawer-files";
import { FileTypeIcon } from "./file-type-icon";
import { GitPanel } from "./drawer-git";
import { ContextPanel } from "./drawer-context";
import { PreviewPanel } from "./drawer-preview";
import { baseName, IconButton } from "./ui-kit";
import { compactUi } from "./i18n";
import { t, type TranslationKey } from "nsh/i18n";

const TABS: { kind: DrawerKind; labelKey: TranslationKey; icon: string }[] = [
  { kind: "changes", labelKey: "drawer.common.tab_changes", icon: "git-commit" },
  { kind: "files", labelKey: "drawer.common.tab_files", icon: "folder" },
  { kind: "git", labelKey: "drawer.common.tab_git", icon: "git-branch" },
  { kind: "preview", labelKey: "drawer.common.tab_preview", icon: "eye" },
  { kind: "activity", labelKey: "drawer.common.title_activity", icon: "inbox" },
];

export function SideDrawer(props: { model: AppModel }) {
  const model = props.model;
  const refreshTick = signal(0);
  const kind = () => model.drawer();
  const previewMode = () => kind() === "files" && model.filePreview() !== null;
  const tabbedKind = () => {
    const found = TABS.find((tab) => tab.kind === kind());
    return found ? found.kind : null;
  };
  const showTabs = () => tabbedKind() !== null && !previewMode();
  const title = () => {
    if (kind() === "activity") {
      return t("drawer.common.title_activity");
    }
    if (kind() === "context") {
      return t("drawer.common.title_context");
    }
    const current = tabbedKind();
    const found = TABS.find((tab) => tab.kind === current);
    return found ? t(found.labelKey) : current ?? "";
  };
  const isActiveTab = (tab: FilePreviewTarget) => {
    const active = model.filePreview();
    return active !== null && active.root === tab.root && active.path === tab.path;
  };
  const refresh = () => {
    refreshTick.update((value) => value + 1);
    model.refresh();
  };
  const tabRefs: Record<string, { focus(): void }> = {};
  const panelTabRefs: Record<string, { focus(): void }> = {};
  const tabKey = (tab: FilePreviewTarget) => `${tab.root}:${tab.path}`;
  const selectPanelTab = (index: number, key: string) => {
    const next =
      key === "ArrowRight"
        ? (index + 1) % TABS.length
        : key === "ArrowLeft"
          ? (index - 1 + TABS.length) % TABS.length
          : key === "Home"
            ? 0
            : key === "End"
              ? TABS.length - 1
              : -1;
    if (next >= 0) {
      const target = TABS[next];
      model.openDrawer(target.kind, null);
      setTimeout(() => panelTabRefs[target.kind]?.focus(), 0);
    }
  };
  const selectAdjacentTab = (index: number, key: string) => {
    const tabs = model.fileTabs();
    if (tabs.length === 0) {
      return;
    }
    const next =
      key === "ArrowLeft"
        ? (index - 1 + tabs.length) % tabs.length
        : key === "ArrowRight"
          ? (index + 1) % tabs.length
          : key === "Home"
            ? 0
            : key === "End"
              ? tabs.length - 1
              : -1;
    if (next >= 0) {
      const target = tabs[next];
      model.selectFileTab(target);
      setTimeout(() => tabRefs[tabKey(target)]?.focus(), 0);
    }
  };

  return (
    <View
      testID="side-drawer"
      class="flex h-full min-w-0 w-full flex-col bg-card"
    >
      <View
        class={`flex w-full shrink-0 flex-row items-center gap-1 border-b border-border bg-card py-2 ${
          platform.idiom === "terminal" ? "px-1" : "px-2"
        }`}
      >
        <If when={previewMode()}>
          <Button
            label={t("drawer.common.tab_files")}
            icon="arrow-left-box"
            variant="ghost"
            size="sm"
            onPress={() => model.openDrawer("files", null)}
          />
          <Scroll
            horizontal
            scrollbar={false}
            class="h-8 min-w-0 flex-1"
            contentClass="flex flex-row items-center gap-1"
          >
            {model.fileTabs().map((tab, index) => (
              <View
                class={`flex shrink-0 flex-row items-center border-b-2 ${
                  isActiveTab(tab)
                    ? "border-b-primary bg-secondary"
                    : "border-b-transparent"
                }`}
              >
                <View
                  role="tab"
                  focusable
                  ref={(node) => {
                    tabRefs[tabKey(tab)] = node;
                  }}
                  accessibilityLabel={baseName(tab.path)}
                  accessibilityState={{ selected: isActiveTab(tab) }}
                  onPress={() => {
                    model.selectFileTab(tab);
                    tabRefs[tabKey(tab)]?.focus();
                  }}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" || event.key === " ") {
                      model.selectFileTab(tab);
                    } else {
                      selectAdjacentTab(index, event.key);
                    }
                  }}
                  class="flex h-8 max-w-45 cursor-pointer flex-row items-center gap-2 px-2 focus-visible:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                >
                  <FileTypeIcon path={tab.path} scope="tab" />
                  <Text class="truncate font-mono text-meta text-foreground">
                    {baseName(tab.path)}
                  </Text>
                </View>
                <IconButton
                  icon="close"
                  terminalGlyph="×"
                  label={t("drawer.common.close_tab", { name: baseName(tab.path) })}
                  onPress={() => model.closeFileTab(tab)}
                />
              </View>
            ))}
          </Scroll>
        </If>
        <If when={showTabs()}>
          <Scroll
            horizontal
            scrollbar={false}
            class="h-8 min-w-0 flex-1"
            contentClass="flex flex-row items-center"
          >
            <View
              role="tablist"
              accessibilityLabel={t("drawer.common.side_panel")}
              class="flex min-w-0 flex-row items-center"
            >
              {TABS.map((tab, index) => (
                <View
                  role="tab"
                  focusable
                  ref={(node) => {
                    panelTabRefs[tab.kind] = node;
                  }}
                  accessibilityLabel={t("drawer.common.tab_panel_a11y", { panel: t(tab.labelKey) })}
                  accessibilityState={{ selected: tabbedKind() === tab.kind }}
                  onPress={() => {
                    model.openDrawer(tab.kind, null);
                    setTimeout(() => panelTabRefs[tab.kind]?.focus(), 0);
                  }}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" || event.key === " ") {
                      model.openDrawer(tab.kind, null);
                    } else {
                      selectPanelTab(index, event.key);
                    }
                  }}
                  class={`flex h-8 shrink-0 cursor-pointer items-center gap-1 border-b-2 font-mono text-meta focus-visible:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring ${
                    platform.idiom === "terminal" ? "px-0" : "px-3"
                  } ${
                    tabbedKind() === tab.kind
                      ? "border-b-primary font-bold text-foreground"
                      : "border-b-transparent text-muted-foreground hover:text-foreground"
                  }`}
                >
                  <PixelIcon
                    name={tab.icon}
                    size="xs"
                    tone={tabbedKind() === tab.kind ? "primary" : "muted"}
                  />
                  <Text class="font-mono text-meta">{t(tab.labelKey)}</Text>
                </View>
              ))}
            </View>
          </Scroll>
        </If>
        <If when={!previewMode() && !showTabs()}>
          <Text class="min-w-0 max-w-60 truncate px-2 font-mono text-meta font-bold text-foreground">
            {title()}
          </Text>
          <View class="flex-1" />
        </If>
        <IconButton
          icon="refresh"
          terminalGlyph="↻"
          label={t("drawer.common.refresh_panel")}
          tooltipPlacement="bottom"
          tooltipAlign="end"
          onPress={refresh}
        />
        <IconButton
          icon="close"
          terminalGlyph="×"
          label={t("drawer.common.close_side_panel")}
          tooltipPlacement="bottom"
          tooltipAlign="end"
          onPress={() => model.closeDrawer()}
        />
      </View>
      <If when={kind() === "changes"}>
        <View class={`flex min-h-0 min-w-0 flex-1 flex-col ${compactUi() ? "p-2" : "p-3"}`}>
          <ChangesPanel model={model} tick={() => refreshTick()} />
        </View>
      </If>
      <If when={kind() !== "files" && kind() !== "changes"}>
        <Scroll class="min-h-0 flex-1">
          <View class={`flex w-full min-w-0 flex-col ${compactUi() ? "p-2" : "p-3"}`}>
            <If when={kind() === "git"}>
              <GitPanel model={model} tick={() => refreshTick()} />
            </If>
            <If when={kind() === "preview"}>
              <PreviewPanel model={model} tick={() => refreshTick()} />
            </If>
            <If when={kind() === "activity"}>
              <ActivityPanel model={model} tick={() => refreshTick()} />
            </If>
            <If when={kind() === "context"}>
              <ContextPanel model={model} tick={() => refreshTick()} />
            </If>
          </View>
        </Scroll>
      </If>
      <If when={kind() === "files"}>
        <View class={`flex min-h-0 min-w-0 flex-1 flex-col ${compactUi() ? "p-2" : "p-3"}`}>
          <FilesPanel model={model} tick={() => refreshTick()} />
        </View>
      </If>
    </View>
  );
}

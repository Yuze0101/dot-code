import { platform, Scroll, signal, Text, View } from "nsh";
import { Button, PixelIcon } from "nsh-glyph";
import type { AppModel, DrawerKind, FilePreviewTarget } from "./app-model";
import { ActivityPanel } from "./drawer-activity";
import { ChangesPanel } from "./drawer-changes";
import { FilesPanel, fileIconName } from "./drawer-files";
import { GitPanel } from "./drawer-git";
import { ContextPanel } from "./drawer-context";
import { PreviewPanel } from "./drawer-preview";
import { baseName, IconButton } from "./ui-kit";
import { compactUi, tr } from "./i18n";

const TABS: { kind: DrawerKind; label: string }[] = [
  { kind: "changes", label: "Changes" },
  { kind: "files", label: "Files" },
  { kind: "git", label: "Git" },
  { kind: "preview", label: "Preview" },
];

export function SideDrawer(props: { model: AppModel }) {
  const model = props.model;
  const refreshTick = signal(0);
  const kind = () => model.drawer();
  const previewMode = () => kind() === "files" && model.filePreview() !== null;
  const tabbedKind = () => {
    const current = kind();
    if (current === "changes" || current === "files" || current === "git" || current === "preview") {
      return current;
    }
    return null;
  };
  const showTabs = () => tabbedKind() !== null && !previewMode();
  const title = () => {
    if (kind() === "activity") {
      return tr("Activity");
    }
    if (kind() === "context") {
      return tr("The model's context");
    }
    const current = tabbedKind();
    const found = TABS.find((tab) => tab.kind === current);
    return found ? tr(found.label) : current ?? "";
  };
  const isActiveTab = (tab: FilePreviewTarget) => {
    const active = model.filePreview();
    return active !== null && active.root === tab.root && active.path === tab.path;
  };
  const refresh = () => {
    refreshTick.update((value) => value + 1);
    model.refresh();
  };

  return (
    <View
      testID="side-drawer"
      style={
        previewMode()
          ? { width: platform.idiom === "terminal" ? "42%" : "48%" }
          : undefined
      }
      class={`flex h-full shrink-0 flex-col border-l border-border bg-card ${
        previewMode()
          ? platform.idiom === "terminal"
            ? "min-w-[320px] max-w-[520px]"
            : "min-w-[420px] max-w-[720px]"
          : platform.idiom === "terminal"
            ? "w-[320px]"
            : "w-[420px]"
      }`}
    >
      <View class="flex w-full shrink-0 flex-row items-center gap-1 border-b border-border bg-card px-2 py-1.5">
        <If when={previewMode()}>
          <Button
            label={tr("Files")}
            icon="arrow-left-box"
            variant="ghost"
            size="sm"
            onPress={() => model.openDrawer("files", null)}
          />
          <Scroll
            horizontal
            scrollbar={false}
            class="h-8 min-w-0 flex-1"
            contentClass="flex flex-row items-center gap-0.5"
          >
            {model.fileTabs().map((tab) => (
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
                  accessibilityLabel={baseName(tab.path)}
                  accessibilityState={{ selected: isActiveTab(tab) }}
                  onPress={() => model.selectFileTab(tab)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" || event.key === " ") {
                      model.selectFileTab(tab);
                    }
                  }}
                  class="flex h-8 max-w-[180px] cursor-pointer flex-row items-center gap-1.5 px-2 focus-visible:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary"
                >
                  <PixelIcon name={fileIconName(tab.path)} size="sm" tone="muted" />
                  <Text class="truncate font-mono text-xs text-foreground">
                    {baseName(tab.path)}
                  </Text>
                </View>
                <IconButton
                  icon="close"
                  terminalGlyph="×"
                  label={`Close ${baseName(tab.path)}`}
                  onPress={() => model.closeFileTab(tab)}
                />
              </View>
            ))}
          </Scroll>
        </If>
        <If when={showTabs()}>
          <View
            role="tablist"
            accessibilityLabel={tr("Side panel")}
            class="flex min-w-0 flex-row items-center"
          >
            {TABS.map((tab, index) => (
              <View
                role="tab"
                focusable
                accessibilityLabel={`${tab.label} panel`}
                accessibilityState={{ selected: tabbedKind() === tab.kind }}
                onPress={() => model.openDrawer(tab.kind, null)}
                onKeyDown={(event) => {
                  if (event.key === "Enter" || event.key === " ") {
                    model.openDrawer(tab.kind, null);
                  } else if (event.key === "ArrowRight") {
                    model.openDrawer(TABS[(index + 1) % TABS.length].kind, null);
                  } else if (event.key === "ArrowLeft") {
                    model.openDrawer(
                      TABS[(index - 1 + TABS.length) % TABS.length].kind,
                      null,
                    );
                  }
                }}
                class={`flex h-8 cursor-pointer items-center border-b-2 font-mono text-xs focus-visible:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary ${
                  platform.idiom === "terminal" ? "px-1" : "px-2.5"
                } ${
                  tabbedKind() === tab.kind
                    ? "border-b-primary font-bold text-foreground"
                    : "border-b-transparent text-muted-foreground hover:text-foreground"
                }`}
              >
                <Text class="font-mono text-xs">{tr(tab.label)}</Text>
              </View>
            ))}
          </View>
        </If>
        <If when={!previewMode() && !showTabs()}>
          <Text class="min-w-0 max-w-[240px] truncate px-1.5 font-mono text-xs font-bold text-foreground">
            {title()}
          </Text>
        </If>
        <If when={!previewMode()}>
          <View class="flex-1" />
        </If>
        <IconButton
          icon="refresh"
          terminalGlyph="↻"
          label={tr("Refresh panel")}
          tooltipPlacement="bottom"
          tooltipAlign="end"
          onPress={refresh}
        />
        <IconButton
          icon="close"
          terminalGlyph="×"
          label={tr("Close the side panel")}
          tooltipPlacement="bottom"
          tooltipAlign="end"
          onPress={() => model.closeDrawer()}
        />
      </View>
      <Scroll class="min-h-0 flex-1">
        <View class={`flex w-full min-w-0 flex-col ${compactUi() ? "p-2" : "p-3"}`}>
          <If when={kind() === "changes"}>
            <ChangesPanel model={model} tick={() => refreshTick()} />
          </If>
          <If when={kind() === "files"}>
            <FilesPanel model={model} tick={() => refreshTick()} />
          </If>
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
    </View>
  );
}

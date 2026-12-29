import { computed, Text, View } from "nsh";
import {
  ToneBadge,
  ToneButton,
  ToneDescriptions,
  ToneDiffViewer,
  ToneEmptyState,
  ToneHoverHighlight,
  ToneLabel,
  ToneScrollArea,
  ToneTabs,
  type ToneDescriptionItem,
  type ToneHoverHighlightItem,
  type ToneTabItem,
} from "nsh-tone";
import { parseUnifiedDiff } from "../model/diff";
import { contextPercent, formatCompact, formatCost, formatDuration } from "../model/models";
import { stats } from "../store/catalog";
import {
  clearActiveContext,
  restoreActiveContext,
  sessionContextTokens,
  sessionContextWindow,
  sessionCostUsd,
  sessionEdits,
  sessionModel,
  sessionTool,
  sessionCwd,
} from "../store/session";
import { activeEditFile, rightTab, setPanelOpen } from "../store/ui";
import type { EditFile } from "../model/types";
import { borderSubtle, dangerInk, inkMuted, successInk } from "./theme";
import { HEADER_HEIGHT } from "./layout";

function fileName(path: string): string {
  const parts = path.split("/").filter(Boolean);
  return parts.length ? parts[parts.length - 1] : path;
}

function ChangesPanel() {
  const edits = () => sessionEdits();
  const selected = computed<EditFile | null>(() => {
    const path = activeEditFile();
    if (!path) return null;
    return edits().find((item) => item.path === path) ?? null;
  });
  const totals = computed(() => {
    let added = 0;
    let removed = 0;
    for (const edit of edits()) {
      added += edit.added;
      removed += edit.removed;
    }
    return { added, removed };
  });
  const fileItems = computed<ToneHoverHighlightItem[]>(() =>
    edits().map((edit) => ({
      id: edit.path,
      label: edit.path,
      meta: (
        <View style={{ flexDirection: "row", alignItems: "center", gap: 4 }}>
          <Text
            style={{
              fontSize: 12,
              color: successInk(),
              fontVariant: ["tabular-nums"],
            }}
          >
            +{edit.added}
          </Text>
          <Text
            style={{
              fontSize: 12,
              color: dangerInk(),
              fontVariant: ["tabular-nums"],
            }}
          >
            -{edit.removed}
          </Text>
        </View>
      ),
      icon: "file-diff" as const,
    })),
  );

  return (
    <>
      <If when={edits().length === 0}>
        {() => (
          <View style={{ flex: 1, minHeight: 0, paddingTop: 12 }}>
            <ToneEmptyState
              compact
              icon="file-diff"
              title="No changes yet"
              description="File edits from tool calls will appear here as reviewable diffs."
            />
          </View>
        )}
      </If>
      <If when={edits().length > 0 && selected() !== null}>
        {() => {
          const edit = selected()!;
          return (
            <View style={{ flex: 1, minHeight: 0 }}>
              <View
                style={{
                  flexDirection: "row",
                  alignItems: "center",
                  gap: 8,
                  paddingHorizontal: 12,
                  paddingVertical: 8,
                }}
              >
                <ToneButton
                  testID="changes-back"
                  icon="arrow-left"
                  variant="ghost"
                  size="sm"
                  label="All files"
                  onPress={() => activeEditFile.set(null)}
                />
                <ToneLabel
                  label={fileName(edit.path)}
                  size="sm"
                  style={{ flex: 1 }}
                />
                <ToneBadge
                  label={"+" + edit.added + " -" + edit.removed}
                  tone="neutral"
                  variant="outline"
                  size="sm"
                />
              </View>
              <ToneScrollArea padding={12} style={{ flex: 1 }}>
                <ToneDiffViewer
                  locale="en"
                  testID="diff-detail"
                  filename={edit.path}
                  hunks={parseUnifiedDiff(edit.diff, edit.path)}
                  collapseThreshold={6}
                  style={{ width: "100%" }}
                />
              </ToneScrollArea>
            </View>
          );
        }}
      </If>
      <If when={edits().length > 0 && selected() === null}>
        {() => (
          <ToneScrollArea padding={12} style={{ flex: 1 }}>
            <View style={{ gap: 8 }}>
              <View style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
                <ToneLabel
                  label={edits().length + " changed file" + (edits().length === 1 ? "" : "s")}
                  size="sm"
                  tone="muted"
                />
                <Text style={{ fontSize: 12, color: successInk(), fontVariant: ["tabular-nums"] }}>
                  +{totals().added}
                </Text>
                <Text style={{ fontSize: 12, color: dangerInk(), fontVariant: ["tabular-nums"] }}>
                  -{totals().removed}
                </Text>
              </View>
              <ToneHoverHighlight
                testID="changed-files"
                role="listbox"
                ariaLabel="Changed files"
                activeId={activeEditFile() ?? undefined}
                items={fileItems()}
                onSelect={(id) => activeEditFile.set(id)}
              />
            </View>
          </ToneScrollArea>
        )}
      </If>
    </>
  );
}

function DetailGroup(props: {
  title?: string;
  items: ToneDescriptionItem[];
  testID?: string;
}) {
  return (
    <ToneDescriptions
      testID={props.testID}
      title={props.title}
      items={props.items}
      layout="horizontal"
      density="compact"
      bordered={false}
      columns={1}
    />
  );
}

function ContextPanel() {
  const summary = () => stats();
  const window = () =>
    sessionContextWindow() ?? 0;
  const used = () => sessionContextTokens();
  const pct = () => contextPercent(used(), window());
  const inputTokens = () => summary()?.input_tokens ?? 0;
  const outputTokens = () => summary()?.output_tokens ?? 0;
  const cachedTokens = () => summary()?.cached_tokens ?? 0;
  const cost = () => sessionCostUsd() ?? summary()?.cost_usd ?? null;
  const hasUsage = () =>
    used() > 0 ||
    inputTokens() > 0 ||
    outputTokens() > 0 ||
    (summary()?.turns ?? 0) > 0;

  const contextItems = (): ToneDescriptionItem[] => [
    {
      id: "window",
      label: "Used / window",
      value:
        formatCompact(used()) +
        " / " +
        (window() > 0 ? formatCompact(window()) : "—") +
        (window() > 0 ? " (" + pct() + "%)" : ""),
    },
    { id: "input", label: "Input tokens", value: formatCompact(inputTokens()) },
    { id: "output", label: "Output tokens", value: formatCompact(outputTokens()) },
    { id: "cached", label: "Cached tokens", value: formatCompact(cachedTokens()) },
    { id: "cost", label: "Cost", value: formatCost(cost()) },
  ];
  const usageItems = (): ToneDescriptionItem[] => [
    { id: "turns", label: "Turns", value: String(summary()?.turns ?? 0) },
    { id: "tools", label: "Tool calls", value: String(summary()?.tool_calls ?? 0) },
    {
      id: "avg-turn",
      label: "Avg turn",
      value: formatDuration(summary()?.avg_turn_ms ?? 0),
    },
    {
      id: "cache-hit",
      label: "Cache hit rate",
      value:
        summary()?.cache_hit_rate !== undefined
          ? Math.round((summary()?.cache_hit_rate ?? 0) * 100) + "%"
          : "—",
    },
    {
      id: "edited-files",
      label: "Edited files",
      value: String(summary()?.edited_files ?? 0),
    },
    {
      id: "lines",
      label: "Lines",
      value:
        "+" +
        String(summary()?.lines_added ?? 0) +
        " -" +
        String(summary()?.lines_removed ?? 0),
    },
  ];
  const threadItems = (): ToneDescriptionItem[] => [
    { id: "tool", label: "Tool", value: sessionTool() },
    { id: "model", label: "Model", value: sessionModel() ?? "default" },
    { id: "workspace", label: "Workspace", value: sessionCwd() || "—" },
  ];

  return (
    <ToneScrollArea padding={12} style={{ flex: 1 }}>
      <View testID="context-panel" style={{ gap: 14 }}>
        <DetailGroup title="Context" items={contextItems()} testID="context-window" />
        <View style={{ flexDirection: "row", gap: 8 }}>
          <ToneButton
            testID="clear-context"
            variant="secondary"
            size="sm"
            label="Clear context"
            onPress={() => void clearActiveContext()}
          />
          <ToneButton
            testID="restore-context"
            variant="ghost"
            size="sm"
            label="Restore"
            onPress={() => void restoreActiveContext()}
          />
        </View>

        {hasUsage() ? (
          <DetailGroup title="Usage" items={usageItems()} testID="usage-details" />
        ) : (
          <View style={{ gap: 4 }}>
            <ToneLabel label="Usage" size="sm" tone="muted" />
            <Text style={{ fontSize: 12, color: inkMuted() }}>
              Usage and cost appear after the first turn.
            </Text>
          </View>
        )}

        <DetailGroup title="Thread" items={threadItems()} testID="thread-details" />
      </View>
    </ToneScrollArea>
  );
}

const TABS: ToneTabItem[] = [
  { id: "changes", label: "Changes", icon: "file-diff" },
  { id: "context", label: "Context", icon: "sliders-horizontal" },
];

/** Right pane: changes review and context/usage inspector. */
export function WorkbenchContent() {
  return (
    <View
      testID="workbench"
      style={{ flex: 1, minHeight: 0, flexDirection: "column" }}
    >
      <View
        style={{
          flexDirection: "row",
          alignItems: "center",
          gap: 8,
          minHeight: HEADER_HEIGHT,
          paddingHorizontal: 12,
          paddingVertical: 0,
          borderBottomWidth: 1,
          borderBottomColor: borderSubtle(),
        }}
      >
        <View style={{ flex: 1, minWidth: 0 }}>
          <ToneTabs
            testID="workbench-tabs"
            items={TABS}
            value={rightTab()}
            onChange={({ value }) => rightTab.set(value as "changes" | "context")}
            variant="segmented"
            accessibilityLabel="Inspector tabs"
          />
        </View>
        <ToneBadge
          testID="changes-count"
          count={sessionEdits().length}
          tone="neutral"
          variant="outline"
          size="sm"
        />
        <ToneButton
          testID="workbench-close"
          icon="x"
          variant="ghost"
          size="icon-xs"
          accessibilityLabel="Close inspector"
          onPress={() => setPanelOpen(false)}
        />
      </View>
      {rightTab() === "changes" ? <ChangesPanel /> : <ContextPanel />}
    </View>
  );
}

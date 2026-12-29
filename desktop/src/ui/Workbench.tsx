import { computed, Text, View } from "nsh";
import {
  ToneBadge,
  ToneButton,
  ToneCodeBlock,
  ToneEmptyState,
  ToneHoverHighlight,
  ToneLabel,
  ToneScrollArea,
  ToneTabs,
  type ToneHoverHighlightItem,
  type ToneTabItem,
} from "nsh-tone";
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
import { borderSubtle, ink, inkMuted } from "./theme";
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
  const fileItems = computed<ToneHoverHighlightItem[]>(() =>
    edits().map((edit) => ({
      id: edit.path,
      label: edit.path,
      meta: "+" + edit.added + " -" + edit.removed,
      icon: "file-diff" as const,
    })),
  );

  if (edits().length === 0) {
    return (
      <View style={{ flex: 1, minHeight: 0, paddingTop: 12 }}>
        <ToneEmptyState
          compact
          icon="file-diff"
          title="No changes yet"
          description="File edits from tool calls will appear here as reviewable diffs."
        />
      </View>
    );
  }

  if (selected()) {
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
        <ToneScrollArea padding={0} style={{ flex: 1 }}>
          <ToneCodeBlock
            testID="diff-detail"
            title={edit.path}
            language="diff"
            code={edit.diff}
            collapsible
            maxVisibleLines={40}
            showLineNumbers={false}
            showWrapToggle
            copyable
            style={{ width: "100%" }}
          />
        </ToneScrollArea>
      </View>
    );
  }

  return (
    <ToneScrollArea padding={12} style={{ flex: 1 }}>
      <View style={{ gap: 8 }}>
        <ToneLabel
          label={edits().length + " changed file" + (edits().length === 1 ? "" : "s")}
          size="sm"
          tone="muted"
        />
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
  );
}

function InfoRow(props: { label: string; value: string; testID?: string }) {
  return (
    <View
      testID={props.testID}
      style={{
        flexDirection: "row",
        alignItems: "center",
        justifyContent: "space-between",
        gap: 12,
        paddingVertical: 3,
      }}
    >
      <Text style={{ fontSize: 12, color: inkMuted() }}>{props.label}</Text>
      <Text
        style={{
          fontSize: 12,
          color: ink(),
          flexShrink: 1,
          numberOfLines: 1,
          textAlign: "right",
        }}
      >
        {props.value}
      </Text>
    </View>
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

  return (
    <ToneScrollArea padding={12} style={{ flex: 1 }}>
      <View testID="context-panel" style={{ gap: 14 }}>
        <View style={{ gap: 4 }}>
          <ToneLabel label="Context" size="sm" tone="muted" />
          <InfoRow
            testID="context-window"
            label="Used / window"
            value={
              formatCompact(used()) +
              " / " +
              (window() > 0 ? formatCompact(window()) : "—") +
              (window() > 0 ? " (" + pct() + "%)" : "")
            }
          />
          <InfoRow label="Input tokens" value={formatCompact(inputTokens())} />
          <InfoRow label="Output tokens" value={formatCompact(outputTokens())} />
          <InfoRow label="Cached tokens" value={formatCompact(cachedTokens())} />
          <InfoRow label="Cost" value={formatCost(cost())} />
          <View style={{ flexDirection: "row", gap: 8, paddingTop: 6 }}>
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
        </View>

        <View style={{ gap: 4 }}>
          <ToneLabel label="Usage" size="sm" tone="muted" />
          {hasUsage() ? (
            <>
              <InfoRow label="Turns" value={String(summary()?.turns ?? 0)} />
              <InfoRow label="Tool calls" value={String(summary()?.tool_calls ?? 0)} />
              <InfoRow
                label="Avg turn"
                value={formatDuration(summary()?.avg_turn_ms ?? 0)}
              />
              <InfoRow
                label="Cache hit rate"
                value={
                  summary()?.cache_hit_rate !== undefined
                    ? Math.round((summary()?.cache_hit_rate ?? 0) * 100) + "%"
                    : "—"
                }
              />
              <InfoRow
                label="Edited files"
                value={String(summary()?.edited_files ?? 0)}
              />
              <InfoRow
                label="Lines"
                value={
                  "+" +
                  String(summary()?.lines_added ?? 0) +
                  " -" +
                  String(summary()?.lines_removed ?? 0)
                }
              />
            </>
          ) : (
            <Text style={{ fontSize: 12, color: inkMuted() }}>
              Usage and cost appear after the first turn.
            </Text>
          )}
        </View>

        <View style={{ gap: 4 }}>
          <ToneLabel label="Thread" size="sm" tone="muted" />
          <InfoRow label="Tool" value={sessionTool()} />
          <InfoRow label="Model" value={sessionModel() ?? "default"} />
          <InfoRow label="Workspace" value={sessionCwd() || "—"} />
        </View>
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
          accessibilityLabel="Close changes panel"
          onPress={() => setPanelOpen(false)}
        />
      </View>
      {rightTab() === "changes" ? <ChangesPanel /> : <ContextPanel />}
    </View>
  );
}

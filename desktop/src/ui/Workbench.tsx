import { computed, View } from "nsh";
import {
  ToneBadge,
  ToneButton,
  ToneCodeBlock,
  ToneEmptyState,
  ToneHoverHighlight,
  ToneLabel,
  ToneScrollArea,
  type ToneHoverHighlightItem,
} from "nsh-tone";
import { sessionEdits } from "../store/session";
import { activeEditFile, setPanelOpen } from "../store/ui";
import type { EditFile } from "../model/types";
import { borderSubtle } from "./theme";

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

  return (
    <View style={{ flex: 1, minHeight: 0 }}>
      {edits().length === 0 ? (
        <View style={{ flex: 1, minHeight: 0, paddingTop: 12 }}>
          <ToneEmptyState
            compact
            icon="file-diff"
            title="No changes yet"
            description="File edits from tool calls will appear here as reviewable diffs."
          />
        </View>
      ) : selected() ? (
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
              label={fileName(selected()!.path)}
              size="sm"
              style={{ flex: 1 }}
            />
            <ToneBadge
              label={"+" + selected()!.added + " -" + selected()!.removed}
              tone="neutral"
              variant="outline"
              size="sm"
            />
          </View>
          <ToneScrollArea padding={0} style={{ flex: 1 }}>
            <ToneCodeBlock
              testID="diff-detail"
              title={selected()!.path}
              language="diff"
              code={selected()!.diff}
              collapsible
              maxVisibleLines={40}
              showLineNumbers={false}
              showWrapToggle
              copyable
              style={{ width: "100%" }}
            />
          </ToneScrollArea>
        </View>
      ) : (
        <ToneScrollArea padding={12} style={{ flex: 1 }}>
          <View style={{ gap: 8 }}>
            <ToneLabel
              label={
                edits().length + " changed file" + (edits().length === 1 ? "" : "s")
              }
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
      )}
    </View>
  );
}

/** Changes pane content; the split pane supplies its nested glass surface. */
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
          paddingHorizontal: 14,
          paddingVertical: 12,
          borderBottomWidth: 1,
          borderBottomColor: borderSubtle(),
        }}
      >
        <ToneLabel label="Changes" size="md" style={{ flex: 1 }} />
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
      <ChangesPanel />
    </View>
  );
}

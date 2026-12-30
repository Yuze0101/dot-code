import { Clipboard, computed, effect, signal, Text, View } from "nsh";
import {
  ToneBadge,
  ToneButton,
  ToneCodeBlock,
  ToneDescriptions,
  ToneDiffViewer,
  ToneDropdownMenu,
  ToneEmptyState,
  ToneHoverHighlight,
  ToneIcon,
  ToneInput,
  ToneLabel,
  ToneScrollArea,
  ToneSplitPane,
  ToneTabs,
  ToneTreeView,
  type ToneTreeNode,
  ToneTokenMeter,
  type ToneDescriptionItem,
  type ToneHoverHighlightItem,
  type ToneMenuItem,
  type ToneTabItem,
} from "nsh-tone";
import { parseUnifiedDiff } from "../model/diff";
import {
  CONTEXT_WINDOW_OPTIONS,
  contextPercent,
  formatCompact,
  formatCost,
  formatDuration,
} from "../model/models";
import {
  contextLoading,
  contextSnapshot,
  DEFAULT_FILES_DEPTH,
  jobList,
  loadedWorkspaceSlices,
  jobOutputs,
  jobsLoading,
  stats,
  workspaceFiles,
  workspaceFilesLoading,
  workspaceFileContents,
  workspaceFileErrors,
  workspaceFileLoading,
  loadWorkspaceFileContent,
  loadWorkspaceFilesDepth,
} from "../store/catalog";
import {
  activeSessionId,
  cancelJob,
  clearActiveContext,
  dropContextIndex,
  inspectJobOutput,
  refreshStats,
  restoreActiveContext,
  sessionContextTokens,
  sessionContextWindow,
  sessionCostUsd,
  sessionEdits,
  sessionModel,
  sessionTool,
  sessionCwd,
  sessionJobs,
  setActiveContextWindow,
} from "../store/session";
import {
  activeContextIndex,
  activeEditFile,
  activeFilePath,
  activeJobId,
  filesSplitRatio,
  openFileTabs,
  rightTab,
  setPanelOpen,
  setRightTab,
} from "../store/ui";
import type {
  ContextItem,
  EditFile,
  WireJob,
  WorkspaceFileNode,
} from "../model/types";
import {
  accent,
  borderSubtle,
  dangerInk,
  ink,
  inkMuted,
  inkSecondary,
  panelSurface,
  successInk,
} from "./theme";
import { HEADER_HEIGHT } from "./layout";

type InspectorTab = "files" | "changes" | "context" | "jobs";

const TABS: ToneTabItem[] = [
  { id: "files", label: "Files" },
  { id: "changes", label: "Changes" },
  { id: "context", label: "Context" },
  { id: "jobs", label: "Jobs" },
];

function fileName(path: string): string {
  const parts = path.split("/").filter(Boolean);
  return parts.length ? parts[parts.length - 1] : path;
}

function itemLabel(item: ContextItem): string {
  if (item.type === "message") {
    return (item.role ?? "message") + ": " + (item.text || "—");
  }
  if (item.type === "function_call") return "Call " + (item.name ?? item.callId ?? "tool");
  if (item.type === "function_call_output") {
    return "Output " + (item.callId ?? "") + ": " + (item.text || "—");
  }
  return item.type + ": " + (item.text || "—");
}

function jobStateTone(job: WireJob): "accent" | "success" | "danger" | "neutral" {
  if (job.state === "running" || job.state === "suspended") return "accent";
  if (job.state === "finished" || job.state === "completed" || job.state === "succeeded") return "success";
  if (job.state === "failed" || job.state === "lost" || job.state === "cancelled") return "danger";
  return "neutral";
}

function ChangesDetail(props: { edit: EditFile }) {
  const copied = signal<"diff" | "path" | null>(null);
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
          onPress={() => setRightTab("files")}
        />
        <ToneLabel
          label={fileName(props.edit.path)}
          size="sm"
          style={{ flex: 1 }}
        />
        <ToneBadge
          label={"+" + props.edit.added + " -" + props.edit.removed}
          tone="neutral"
          variant="outline"
          size="sm"
        />
      </View>
      <View
        style={{
          flexDirection: "row",
          alignItems: "center",
          gap: 4,
          paddingHorizontal: 12,
          paddingBottom: 8,
        }}
      >
        <ToneButton
          testID="changes-copy-diff"
          icon={copied() === "diff" ? "check" : "copy"}
          variant="ghost"
          size="xs"
          label={copied() === "diff" ? "Copied" : "Copy diff"}
          onPress={() => {
            void Clipboard.writeText(props.edit.diff).then(() => {
              copied.set("diff");
              setTimeout(() => {
                if (copied() === "diff") copied.set(null);
              }, 1500);
            });
          }}
        />
        <ToneButton
          testID="changes-copy-path"
          icon={copied() === "path" ? "check" : "copy"}
          variant="ghost"
          size="xs"
          label={copied() === "path" ? "Copied" : "Copy path"}
          onPress={() => {
            void Clipboard.writeText(props.edit.path).then(() => {
              copied.set("path");
              setTimeout(() => {
                if (copied() === "path") copied.set(null);
              }, 1500);
            });
          }}
        />
      </View>
      <ToneScrollArea padding={12} style={{ flex: 1 }}>
        <ToneDiffViewer
          locale="en"
          testID="diff-detail"
          filename={props.edit.path}
          hunks={parseUnifiedDiff(props.edit.diff, props.edit.path)}
          readOnly
          collapseThreshold={6}
          style={{ width: "100%" }}
        />
      </ToneScrollArea>
    </View>
  );
}

interface TreeBuilder {
  roots: ToneTreeNode[];
  byPath: Map<string, WorkspaceFileNode>;
  nodesByPath: Map<string, ToneTreeNode>;
}

function buildFileTree(entries: WorkspaceFileNode[]): TreeBuilder {
  const byPath = new Map<string, WorkspaceFileNode>();
  const nodesByPath = new Map<string, ToneTreeNode>();
  const roots: ToneTreeNode[] = [];
  for (const entry of entries) {
    // A truncated folder is a leaf in the loaded slice; expanding it fetches
    // its children from the daemon.
    const isExpandable = entry.dir && entry.truncated !== true;
    const node: ToneTreeNode = {
      id: entry.path,
      label: entry.name,
      kind: entry.dir ? "folder" : "file",
      children: isExpandable ? [] : undefined,
      badge: entry.dir && entry.truncated === true ? "⋯" : undefined,
    };
    byPath.set(entry.path, entry);
    nodesByPath.set(entry.path, node);
    const parts = entry.path.split("/").filter(Boolean);
    const parentPath = parts.slice(0, -1).join("/");
    const parent = parentPath ? nodesByPath.get(parentPath) : undefined;
    if (parent) {
      if (!parent.children) parent.children = [];
      (parent.children as ToneTreeNode[]).push(node);
    } else {
      roots.push(node);
    }
  }
  const sort = (nodes: ToneTreeNode[]): void => {
    nodes.sort((a, b) => {
      const aDir = a.kind === "folder" ? 1 : 0;
      const bDir = b.kind === "folder" ? 1 : 0;
      return bDir - aDir || a.label.localeCompare(b.label);
    });
    for (const node of nodes) {
      if (node.children) sort(node.children as ToneTreeNode[]);
    }
  };
  sort(roots);
  return { roots, byPath, nodesByPath };
}

function filterFileTree(nodes: ReadonlyArray<ToneTreeNode>, query: string): ToneTreeNode[] {
  if (!query) return nodes as ToneTreeNode[];
  const out: ToneTreeNode[] = [];
  for (const node of nodes) {
    const children = node.children
      ? filterFileTree(node.children, query)
      : [];
    const matches = node.label.toLowerCase().includes(query);
    if (matches) {
      // Keep the whole subtree of a matching folder so its contents remain browsable.
      out.push({ ...node, children: node.children });
    } else if (children.length > 0) {
      out.push({ ...node, children });
    }
  }
  return out;
}

function FilesPanel() {
  const filter = signal("");
  const expanded = signal<string[] | null>(null);
  const expandedCwd = signal<string>("");
  const expandDepth = signal(DEFAULT_FILES_DEPTH);
  const files = () => workspaceFiles();
  const edits = () => sessionEdits();
  const editByPath = computed<Map<string, EditFile>>(
    () => new Map(edits().map((edit) => [edit.path, edit])),
  );
  const tree = computed(() => buildFileTree(files().entries));
  const query = computed(() => filter().trim().toLowerCase());
  // Merge lazily loaded deeper slices into the cached depth-N tree.
  const mergedTree = computed(() => {
    const byPath = new Map<string, WorkspaceFileNode>();
    for (const entry of [...files().entries, ...loadedWorkspaceSlices()]) {
      byPath.set(entry.path, entry);
    }
    return buildFileTree(Array.from(byPath.values()));
  });
  const visibleNodes = computed(() => filterFileTree(mergedTree().roots, query()));
  const expandedIds = computed(() => {
    const cwd = files().cwd;
    const ids = expanded() ?? (cwd === expandedCwd()
      ? []
      : (() => {
          const out: string[] = [];
          const walk = (list: ReadonlyArray<ToneTreeNode>, depth: number) => {
            for (const node of list) {
              if (node.kind !== "folder") continue;
              if (depth < expandDepth()) out.push(node.id);
              if (node.children?.length) walk(node.children, depth + 1);
            }
          };
          walk(tree().roots, 0);
          return out;
        })());
    // While filtering, reveal every branch so matching descendants are visible.
    if (!query()) return ids;
    const out = new Set(ids);
    const walk = (list: ReadonlyArray<ToneTreeNode>) => {
      for (const node of list) {
        if (node.children?.length) {
          out.add(node.id);
          walk(node.children);
        }
      }
    };
    walk(visibleNodes());
    return Array.from(out);
  });
  const loadExpandedFolders = (): void => {
    if (query()) return;
    // Only fetch when a folder the user actually expanded is a truncated leaf.
    const missing = expandedIds().filter((id) => {
      const entry = mergedTree().byPath.get(id);
      return entry?.dir === true && entry.truncated === true;
    });
    if (missing.length === 0) return;
    const depth = Math.max(files().depth, expandDepth()) + 1;
    void loadWorkspaceFilesDepth(depth);
  };
  effect(() => {
    expandedIds();
    loadExpandedFolders();
  });

  const openFile = (path: string): void => {
    if (!openFileTabs().includes(path)) openFileTabs.set([...openFileTabs(), path]);
    activeFilePath.set(path);
    const sessionId = activeSessionId();
    if (sessionId) void loadWorkspaceFileContent(sessionId, path);
  };
  const closeFile = (path: string): void => {
    const tabs = openFileTabs();
    const index = tabs.indexOf(path);
    const next = tabs.filter((item) => item !== path);
    openFileTabs.set(next);
    if (activeFilePath() === path) {
      activeFilePath.set(next[Math.min(index, next.length - 1)] ?? null);
    }
  };
  const activeContent = () => {
    const path = activeFilePath();
    if (!path) return null;
    return workspaceFileContents()[path] ?? null;
  };
  const activeError = () => {
    const path = activeFilePath();
    return path ? workspaceFileErrors()[path] ?? "" : "";
  };
  const activeLoading = () => {
    const path = activeFilePath();
    return path ? workspaceFileLoading()[path] === true : false;
  };

  const leftPane = (
    <View style={{ flex: 1, minWidth: 0, minHeight: 0 }}>
      <View style={{ paddingHorizontal: 10, paddingTop: 10, paddingBottom: 8 }}>
        <ToneInput
          testID="files-filter"
          value={filter()}
          onChange={({ value }) => filter.set(value)}
          placeholder="Filter files"
          size="sm"
          surface="ghost"
          leadingIcon="search"
          clearable
          onClear={() => filter.set("")}
        />
      </View>
      <If when={workspaceFilesLoading() && files().entries.length === 0}>
        {() => (
          <View style={{ flex: 1, minHeight: 0, paddingTop: 12, paddingHorizontal: 10 }}>
            <Text style={{ fontSize: 12, color: inkMuted() }}>Loading files…</Text>
          </View>
        )}
      </If>
      <If when={!workspaceFilesLoading() && files().entries.length === 0}>
        {() => (
          <View style={{ flex: 1, minHeight: 0, paddingTop: 12 }}>
            <ToneEmptyState
              compact
              icon="folder"
              title="No files yet"
              description="Files in this workspace will appear here."
            />
          </View>
        )}
      </If>
      <If when={files().entries.length > 0}>
        {() => (
          <ToneScrollArea testID="files-tree-scroll" padding={8} style={{ flex: 1, minHeight: 0 }}>
            <View style={{ gap: 8 }}>
              <ToneLabel
                label={files().cwd ? fileName(files().cwd) : "Workspace"}
                size="sm"
                tone="muted"
              />
              <If when={files().truncated}>
                {() => (
                  <Text style={{ fontSize: 11, color: inkMuted() }}>
                    Showing a bounded tree of this workspace.
                  </Text>
                )}
              </If>
              <If when={visibleNodes().length === 0}>
                {() => (
                  <Text style={{ fontSize: 12, color: inkMuted() }}>
                    No files match “{filter()}”.
                  </Text>
                )}
              </If>
              <If when={visibleNodes().length > 0}>
                {() => (
                  <ToneTreeView
                    testID="file-tree"
                    variant="files"
                    virtualize={false}
                    focusOnPress={false}
                    nodes={visibleNodes()}
                    expandedIds={expandedIds()}
                    onExpandedChange={(ids) => {
                      expandedCwd.set(files().cwd);
                      expanded.set(ids);
                      loadExpandedFolders();
                    }}
                    selectedId={activeFilePath() ?? activeEditFile() ?? undefined}
                    onSelect={(id) => {
                      const entry = mergedTree().byPath.get(id);
                      if (entry?.dir) return;
                      if (editByPath().has(id)) activeEditFile.set(id);
                      openFile(id);
                    }}
                    style={{ paddingHorizontal: 4 }}
                  />
                )}
              </If>
            </View>
          </ToneScrollArea>
        )}
      </If>
    </View>
  );

  const rightPane = (
    <View style={{ flex: 1, minWidth: 0, minHeight: 0, flexDirection: "column" }}>
      <ToneScrollArea
        testID="file-tabs"
        horizontal
        mode="always"
        padding={0}
        style={{ height: 44, flexShrink: 0, borderBottomWidth: 1, borderBottomColor: borderSubtle() }}
      >
        <View
          style={{
            flexDirection: "row",
            alignItems: "center",
            gap: 2,
            paddingHorizontal: 6,
            paddingBottom: 14,
            flexShrink: 0,
          }}
        >
          {openFileTabs().map((path) => {
            const active = activeFilePath() === path;
            return (
              <View
                style={{
                  flexDirection: "row",
                  alignItems: "center",
                  flexShrink: 0,
                  borderBottomWidth: 2,
                  borderBottomColor: active ? accent() : "transparent",
                  backgroundColor: active ? panelSurface() : "transparent",
                  borderRadius: 4,
                }}
              >
                <View
                  testID={"file-tab-" + path}
                  role="tab"
                  focusable
                  accessibilityState={{ selected: active }}
                  accessibilityLabel={path}
                  onPress={() => openFile(path)}
                  style={{
                    paddingHorizontal: 8,
                    paddingVertical: 4,
                    maxWidth: 180,
                  }}
                >
                  <Text
                    style={{
                      fontSize: 12,
                      color: active ? ink() : inkMuted(),
                      fontWeight: active ? 600 : 400,
                      numberOfLines: 1,
                    }}
                  >
                    {fileName(path)}
                  </Text>
                </View>
                <ToneButton
                  testID={"file-tab-close-" + path}
                  icon="x"
                  variant="ghost"
                  size="icon-xs"
                  style={{ height: 20, width: 20, minWidth: 20 }}
                  accessibilityLabel={"Close " + fileName(path)}
                  onPress={() => closeFile(path)}
                />
              </View>
            );
          })}
        </View>
      </ToneScrollArea>
      <View testID="file-viewer" style={{ flex: 1, minHeight: 0 }}>
        <If when={activeFilePath() === null}>
          {() => (
            <View style={{ flex: 1, minHeight: 0, paddingTop: 16, paddingHorizontal: 12 }}>
              <Text style={{ fontSize: 12, color: inkMuted() }}>
                Select a file to open it here.
              </Text>
            </View>
          )}
        </If>
        <If when={activeFilePath() !== null && activeLoading()}>
          {() => (
            <View style={{ flex: 1, minHeight: 0, paddingTop: 16, paddingHorizontal: 12 }}>
              <Text style={{ fontSize: 12, color: inkMuted() }}>Loading file…</Text>
            </View>
          )}
        </If>
        <If when={activeFilePath() !== null && !activeLoading() && activeError() !== ""}>
          {() => (
            <View style={{ flex: 1, minHeight: 0, paddingTop: 16, paddingHorizontal: 12 }}>
              <Text style={{ fontSize: 12, color: dangerInk() }}>{activeError()}</Text>
            </View>
          )}
        </If>
        <If when={activeContent() !== null}>
          {() => (
            <ToneScrollArea testID="file-content" padding={8} style={{ flex: 1 }}>
              <View style={{ gap: 6, minWidth: 0 }}>
                <ToneCodeBlock
                  testID="file-code"
                  locale="en"
                  title={fileName(activeFilePath() ?? "")}
                  code={activeContent()?.text ?? ""}
                  showLineNumbers
                  showWrapToggle
                  copyable
                  style={{ borderRadius: 10 }}
                />
                <If when={activeContent()?.truncated === true}>
                  {() => (
                    <Text style={{ fontSize: 11, color: inkMuted() }}>
                      File is truncated for preview.
                    </Text>
                  )}
                </If>
              </View>
            </ToneScrollArea>
          )}
        </If>
      </View>
    </View>
  );

  return (
    <View style={{ flex: 1, minHeight: 0 }}>
      <ToneSplitPane
        testID="files-split"
        ratio={filesSplitRatio()}
        onRatioChange={(next) => filesSplitRatio.set(next)}
        minFirstPx={120}
        minSecondPx={160}
        stackBelow={0}
        showCollapseButtons={false}
        showRestore={false}
        showHandleOnHover
        locale="en"
        style={{
          flex: 1,
          minHeight: 0,
          backgroundColor: "transparent",
          borderWidth: 0,
          borderRadius: 0,
        }}
        firstStyle={{ backgroundColor: "transparent" }}
        secondStyle={{ backgroundColor: "transparent" }}
        first={leftPane}
        second={rightPane}
      />
    </View>
  );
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
        {() => <ChangesDetail edit={selected()!} />}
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
                testID="changes-list"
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
  const snapshot = () => contextSnapshot();
  const window = () => sessionContextWindow() ?? 0;
  const used = () => sessionContextTokens();
  const pct = () => contextPercent(used(), window());
  const selectedIndex = () => activeContextIndex();
  const selected = computed<ContextItem | null>(() => {
    const index = selectedIndex();
    if (index === null) return null;
    return snapshot().items.find((item) => item.index === index) ?? null;
  });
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
  const windowLabel = (): string => {
    const current = sessionContextWindow();
    if (!current) return "Default";
    const option = CONTEXT_WINDOW_OPTIONS.find((item) => item.value === String(current));
    return option ? option.label : formatCompact(current);
  };
  const windowItems = (): ToneMenuItem[] =>
    CONTEXT_WINDOW_OPTIONS.map((option) => ({
      id: "window-" + (option.value || "default"),
      type: "radio" as const,
      label: option.label,
      checked: option.value === "" ? !sessionContextWindow() : String(sessionContextWindow() ?? "") === option.value,
      onSelect: () =>
        void setActiveContextWindow(option.value === "" ? null : Number(option.value)),
    }));
  const itemRows = computed<ToneHoverHighlightItem[]>(() =>
    snapshot().items.map((item) => ({
      id: String(item.index),
      label: itemLabel(item),
      meta: item.images > 0 ? item.images + " img" : undefined,
      icon: item.type === "message" ? "file-text" : "terminal",
    })),
  );

  return (
    <ToneScrollArea padding={12} style={{ flex: 1 }}>
      <View testID="context-panel" style={{ gap: 14 }}>
        <If when={window() > 0}>
          {() => (
            <ToneTokenMeter
              testID="inspector-token-meter"
              usedTokens={used()}
              maxTokens={window()}
              estimatedCostUsd={cost() ?? undefined}
              model={sessionModel() ?? undefined}
              showCounts
            />
          )}
        </If>
        <DetailGroup title="Context" items={contextItems()} testID="context-window" />
        <View
          testID="context-window-row"
          style={{
            flexDirection: "row",
            alignItems: "center",
            justifyContent: "space-between",
            gap: 8,
          }}
        >
          <ToneLabel label="Context window" size="sm" tone="muted" />
          <ToneDropdownMenu
            testID="context-window-menu"
            trigger={
              <ToneButton
                testID="context-window-trigger"
                variant="ghost"
                size="sm"
                icon="sliders-horizontal"
                label={windowLabel()}
                trailingIcon="chevron-down"
                accessibilityLabel="Context window override"
              />
            }
            items={windowItems()}
            placement="bottom"
            align="end"
          />
        </View>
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

        <View testID="context-items-section" style={{ gap: 8 }}>
          <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between" }}>
            <ToneLabel
              label={
                "Context items" +
                (snapshot().items.length > 0 ? " (" + snapshot().items.length + ")" : "")
              }
              size="sm"
              tone="muted"
            />
            {snapshot().tokens > 0 ? (
              <Text style={{ fontSize: 12, color: inkMuted(), fontVariant: ["tabular-nums"] }}>
                ~{formatCompact(snapshot().tokens)} tok
              </Text>
            ) : null}
          </View>
          <If when={contextLoading() && snapshot().items.length === 0}>
            {() => (
              <Text style={{ fontSize: 12, color: inkMuted() }}>Loading context…</Text>
            )}
          </If>
          <If when={!contextLoading() && snapshot().items.length === 0}>
            {() => (
              <Text style={{ fontSize: 12, color: inkMuted() }}>
                No transcript context yet.
              </Text>
            )}
          </If>
          <If when={selected() !== null}>
            {() => {
              const item = selected()!;
              return (
                <View testID="context-item-detail" style={{ gap: 8 }}>
                  <View style={{ flexDirection: "row", gap: 6 }}>
                    <ToneButton
                      testID="context-item-back"
                      icon="arrow-left"
                      variant="ghost"
                      size="xs"
                      label="All items"
                      onPress={() => activeContextIndex.set(null)}
                    />
                    <ToneButton
                      testID="context-item-drop"
                      icon="trash"
                      variant="destructive"
                      size="xs"
                      label="Remove item"
                      onPress={() => {
                        void dropContextIndex(item.index);
                        activeContextIndex.set(null);
                      }}
                    />
                  </View>
                  <View
                    style={{
                      padding: 10,
                      borderRadius: 8,
                      borderWidth: 1,
                      borderColor: borderSubtle(),
                    }}
                  >
                    <Text
                      style={{
                        fontSize: 12,
                        color: inkMuted(),
                        marginBottom: 6,
                      }}
                    >
                      {item.type} · #{item.index + 1}
                      {item.role ? " · " + item.role : ""}
                    </Text>
                    <Text style={{ fontSize: 12, color: inkMuted() }}>
                      {item.text || "No text preview"}
                    </Text>
                  </View>
                </View>
              );
            }}
          </If>
          <If when={selected() === null && itemRows().length > 0}>
            {() => (
              <ToneHoverHighlight
                testID="context-items"
                role="listbox"
                ariaLabel="Context items"
                activeId={activeContextIndex() === null ? undefined : String(activeContextIndex())}
                items={itemRows()}
                onSelect={(id) => activeContextIndex.set(Number(id))}
              />
            )}
          </If>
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

function JobsPanel() {
  const jobs = () => (jobList().length > 0 ? jobList() : sessionJobs());
  const selected = computed<WireJob | null>(() => {
    const id = activeJobId();
    if (id === null) return null;
    return jobs().find((job) => job.id === id) ?? null;
  });
  const output = () => {
    const id = activeJobId();
    return id === null ? null : jobOutputs()[id] ?? null;
  };
  const jobItems = computed<ToneHoverHighlightItem[]>(() =>
    jobs().map((job) => ({
      id: String(job.id),
      label: job.command,
      meta: job.state + (job.elapsed_s ? " · " + formatDuration(job.elapsed_s * 1000) : ""),
      icon: "terminal" as const,
    })),
  );

  return (
    <View style={{ flex: 1, minHeight: 0 }}>
      <View
        style={{
          flexDirection: "row",
          alignItems: "center",
          justifyContent: "space-between",
          paddingHorizontal: 12,
          paddingVertical: 8,
        }}
      >
        <ToneLabel
          label={jobs().length + " job" + (jobs().length === 1 ? "" : "s")}
          size="sm"
          tone="muted"
        />
        <ToneButton
          testID="jobs-refresh"
          icon="refresh-cw"
          variant="ghost"
          size="xs"
          accessibilityLabel="Refresh jobs"
          onPress={() => refreshStats()}
        />
      </View>
      <If when={jobs().length === 0 && !jobsLoading()}>
        {() => (
          <View style={{ flex: 1, minHeight: 0, paddingTop: 12 }}>
            <ToneEmptyState
              compact
              icon="terminal"
              title="No jobs yet"
              description="Background jobs created by tool calls will appear here."
            />
          </View>
        )}
      </If>
      <If when={selected() !== null}>
        {() => {
          const job = selected()!;
          const tail = output();
          const running = job.state === "running" || job.state === "suspended";
          return (
            <View testID="job-detail" style={{ flex: 1, minHeight: 0 }}>
              <View
                style={{
                  flexDirection: "row",
                  alignItems: "center",
                  gap: 8,
                  paddingHorizontal: 12,
                  paddingBottom: 8,
                }}
              >
                <ToneButton
                  testID="job-back"
                  icon="arrow-left"
                  variant="ghost"
                  size="sm"
                  label="All jobs"
                  onPress={() => activeJobId.set(null)}
                />
                <ToneBadge
                  label={job.state}
                  tone={jobStateTone(job)}
                  variant="outline"
                  size="sm"
                />
                {running ? (
                  <ToneButton
                    testID="job-cancel"
                    icon="square"
                    variant="destructive"
                    size="xs"
                    label="Cancel"
                    onPress={() => void cancelJob(job.id)}
                  />
                ) : null}
              </View>
              <ToneScrollArea padding={12} style={{ flex: 1 }}>
                <View style={{ gap: 8 }}>
                  <Text style={{ fontSize: 12, color: inkMuted() }}>
                    #{job.id} · {job.state}
                    {job.lifetime ? " · " + job.lifetime : ""}
                    {job.exit_code !== null && job.exit_code !== undefined
                      ? " · exit " + job.exit_code
                      : ""}
                    {job.elapsed_s ? " · " + formatDuration(job.elapsed_s * 1000) : ""}
                  </Text>
                  <View
                    style={{
                      padding: 10,
                      borderRadius: 8,
                      borderWidth: 1,
                      borderColor: borderSubtle(),
                    }}
                  >
                    <Text style={{ fontSize: 12, color: inkMuted(), fontFamily: "Tone Mono" }}>
                      {job.command}
                    </Text>
                  </View>
                  <ToneLabel label="Output" size="sm" tone="muted" />
                  <Text
                    testID="job-output"
                    style={{ fontSize: 12, color: inkMuted(), fontFamily: "Tone Mono" }}
                  >
                    {tail === null
                      ? "Loading output…"
                      : tail.text || "No output recorded" + (tail.truncated ? " (truncated)" : "")}
                  </Text>
                </View>
              </ToneScrollArea>
            </View>
          );
        }}
      </If>
      <If when={selected() === null && jobs().length > 0}>
        {() => (
          <ToneScrollArea padding={12} style={{ flex: 1 }}>
            <ToneHoverHighlight
              testID="jobs-list"
              role="listbox"
              ariaLabel="Managed jobs"
              items={jobItems()}
              activeId={activeJobId() === null ? undefined : String(activeJobId())}
              onSelect={(id) => {
                const jobId = Number(id);
                activeJobId.set(jobId);
                void inspectJobOutput(jobId);
              }}
            />
          </ToneScrollArea>
        )}
      </If>
    </View>
  );
}

function activeTabCount(tab: InspectorTab): number | undefined {
  if (tab === "files" || tab === "changes") return sessionEdits().length;
  if (tab === "jobs") return jobList().length || sessionJobs().length;
  return undefined;
}

/** Right pane: files, changes review, context/usage and managed jobs. */
export function WorkbenchContent() {
  const tab = () => rightTab() as InspectorTab;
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
        <View
          style={{
            flex: 1,
            minWidth: 0,
            flexDirection: "row",
            alignItems: "center",
            justifyContent: "space-between",
            gap: 4,
          }}
        >
          <ToneTabs
            testID="workbench-tabs"
            items={TABS}
            value={tab()}
            onChange={({ value }) => setRightTab(value as InspectorTab)}
            variant="underline"
            style={{ gap: 4 }}
            accessibilityLabel="Inspector tabs"
          />
        </View>
        <ToneBadge
          testID="changes-count"
          count={activeTabCount(tab()) ?? 0}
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
      {tab() === "files" ? <FilesPanel /> : null}
      {tab() === "changes" ? <ChangesPanel /> : null}
      {tab() === "context" ? <ContextPanel /> : null}
      {tab() === "jobs" ? <JobsPanel /> : null}
    </View>
  );
}

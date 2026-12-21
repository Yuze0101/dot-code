import {
  cleanup,
  effect,
  keymap,
  linkedSignal,
  platform,
  Scroll,
  signal,
  Text,
  View,
  type Signal,
  type ViewRef,
} from "nsh";
import {
  Alert,
  AsciiRule,
  Attachment,
  Badge,
  Button,
  CodeText,
  Composer,
  DiffView,
  Input,
  Item,
  ItemContent,
  ItemDescription,
  ItemTitle,
  MessageScroller,
  Spinner,
  Toggle,
  ToolCall,
  ToolCallChanges,
  ToolCallCommand,
  ToolCallHeader,
  ToolCallOutput,
  type ComposerRef,
  type MessageScrollerRef,
} from "nsh-glyph";
import {
  ApprovalQueue,
  ContextMeter,
  HomeStart,
  QuestionCard,
  RewindButton,
  ThinkingBlock,
  TrustPrompt,
  type HomeProject,
  type HomeSample,
  type QuestionCardResponse,
  type UndoPreviewView,
  type TrustPromptState,
} from "./components";
import {
  DIFF_EXPANDED_HEIGHT,
  DIFF_FULL_CHUNK_BYTES,
  DIFF_PREVIEW_HEIGHT,
  OUTPUT_CHUNK_BYTES,
  emptyToolDiff,
  emptyToolOutput,
  formatCost,
  formatTokens,
  imageAttachmentMeta,
  parseActionResult,
  parseOutputChunk,
  shortId,
  toolCallStatus,
} from "./workspace-state";
import type {
  EventRow,
  PreparedImage,
  Snapshot,
  ToolDiffView,
  ToolOutputView,
  WorkbenchClient,
} from "./workspace-types";

const HOME_SAMPLES: HomeSample[] = [
  { id: "tests", label: "为当前项目补充测试并运行 cargo test", hint: "推荐" },
  { id: "review", label: "检查当前 diff 的边界情况" },
  { id: "docs", label: "更新 README 的组件说明" },
];

export interface EventRewindViewState {
  canRewind: boolean;
  reason: string | null;
  readonly: boolean;
  previewAvailable: boolean;
  open: boolean;
  preview: UndoPreviewView | null;
  loading: boolean;
  error: string | null;
  confirming: boolean;
}

export interface TranscriptRewindContext {
  view: (event: EventRow) => EventRewindViewState;
  onOpenPreview: (event: EventRow) => void;
  onOpenChange: (event: EventRow, open: boolean) => void;
  onConfirmRestore: (
    event: EventRow,
    preview: UndoPreviewView | null,
    overwriteConfirmed: boolean,
  ) => void;
  onReturnToComposer: (event: EventRow, text: string) => void;
}

export function StatusBar(props: { snapshot: () => Snapshot; onModelPress: () => void }) {
  const terminal = platform.idiom === "terminal";
  const status = () => props.snapshot().status.toUpperCase();
  const context = () => {
    const used = formatTokens(props.snapshot().contextTokens);
    const window = props.snapshot().contextWindow;
    return window ? `CTX ${used} / ${formatTokens(window)}` : `CTX ${used}`;
  };
  return (
    <View
      testID="status-bar"
      class={`flex w-full shrink-0 flex-row items-center ${
        terminal ? "gap-1" : "gap-2"
      } border-b border-border bg-card px-3 py-2`}
    >
      <Badge label="DOT CODE" variant="default" />
      <Text
        testID="active-title"
        class="min-w-0 flex-1 truncate font-mono text-sm font-bold text-foreground"
      >
        {props.snapshot().title}
      </Text>
      <View
        testID="status-model"
        role="button"
        focusable={true}
        accessibilityLabel="Open model and connection settings"
        onPress={props.onModelPress}
        class={`flex ${
          terminal ? "w-28" : "w-40"
        } shrink-0 cursor-pointer flex-row items-center gap-1 overflow-hidden border border-border bg-background px-2 py-1 hover:border-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary`}
      >
        <Text
          class={`min-w-0 flex-1 truncate font-mono text-[11px] font-bold ${
            props.snapshot().model === "NO MODEL" ? "text-muted-foreground" : "text-foreground"
          }`}
        >
          {props.snapshot().model}
        </Text>
        <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">▾</Text>
      </View>
      <View
        testID="status-context"
        class={`flex shrink-0 items-center justify-end ${
          props.snapshot().contextDetails !== null
            ? "w-44"
            : "w-32 border border-border bg-background px-2 py-1"
        }`}
      >
        <If when={props.snapshot().contextDetails !== null}>
          <ContextMeter
            usedTokens={() => props.snapshot().contextTokens}
            contextWindow={() => props.snapshot().contextWindow ?? null}
            details={() => props.snapshot().contextDetails}
          />
        </If>
        <If when={props.snapshot().contextDetails === null}>
          <Text class="font-mono text-[11px] font-bold text-muted-foreground">
            {context()}
          </Text>
        </If>
      </View>
      <View
        testID="status-cost"
        class="flex w-20 shrink-0 items-center justify-end border border-border bg-background px-2 py-1"
      >
        <Text class="font-mono text-[11px] font-bold text-muted-foreground">
          {formatCost(props.snapshot().costUsd)}
        </Text>
      </View>
      <View
        testID="status-state"
        class="flex w-24 shrink-0 items-center justify-center border border-border bg-background px-2 py-1"
      >
        <Text class="w-full truncate text-center font-mono text-[11px] font-bold text-foreground">
          {status()}
        </Text>
      </View>
    </View>
  );
}

export function SessionRail(props: {
  snapshot: () => Snapshot;
  query: () => string;
  onQuery: (value: string) => void;
  onSelect: (id: string) => void;
  onNewChat: (cwd: string) => void;
  onAddProject: () => void;
  onSelectProject: (cwd: string) => void;
  onRemoveProject: (cwd: string) => void;
  onAllSessions: (enabled: boolean) => void;
  onArchived: (enabled: boolean) => void;
  onTrustProject: (cwd: string) => string | null;
  onInfo: () => void;
  onRename: () => void;
  onArchive: () => void;
  onRestore: () => void;
  onDelete: () => void;
  onGit: () => void;
  onInbox: () => void;
  onSearchRef: (node: ViewRef | undefined) => void;
}) {
  const terminal = platform.idiom === "terminal";
  const collapsed = signal<Record<string, boolean>>({});
  const focusedKey = signal<string | null>(null);
  const sidebarFocused = signal(false);
  const trustStates = signal<Record<string, TrustPromptState>>({});
  const trustErrors = signal<Record<string, string | null>>({});
  const trustingCwd = signal<string | null>(null);
  const itemRefs = new Map<string, ViewRef>();
  const projectKey = (cwd: string) => `project:${cwd}`;
  const sessionKey = (id: string) => `session:${id}`;
  const trustState = (project: { cwd: string; trusted: boolean }): TrustPromptState => {
    if (project.trusted) {
      return "trusted";
    }
    if (trustingCwd() === project.cwd) {
      return "submitting";
    }
    return trustStates()[project.cwd] ?? "pending";
  };
  const setTrustError = (cwd: string, error: string | null) => {
    trustErrors.update((current) => ({ ...current, [cwd]: error }));
  };
  const setTrustState = (cwd: string, state: TrustPromptState) => {
    trustStates.update((current) => ({ ...current, [cwd]: state }));
  };
  const trust = (cwd: string) => {
    if (trustingCwd() === cwd) {
      return;
    }
    if (props.snapshot().busy) {
      setTrustError(cwd, "Host is busy; finish or cancel the running turn first.");
      return;
    }
    trustingCwd.set(cwd);
    setTrustError(cwd, null);
    const error = props.onTrustProject(cwd);
    trustingCwd.set(null);
    if (error) {
      setTrustError(cwd, error);
      return;
    }
    setTrustError(cwd, null);
    trustStates.update((current) => {
      const next = { ...current };
      delete next[cwd];
      return next;
    });
  };
  const declineTrust = (cwd: string) => {
    setTrustError(cwd, null);
    setTrustState(cwd, "revoked");
  };
  const isCollapsed = (cwd: string) => collapsed()[cwd] === true;
  const toggleCollapsed = (cwd: string) => {
    collapsed.update((current) => ({ ...current, [cwd]: !current[cwd] }));
  };
  const setItemRef = (key: string, node: ViewRef | undefined) => {
    if (node) {
      itemRefs.set(key, node);
    } else {
      itemRefs.delete(key);
    }
  };
  const navItems = () => {
    const items: { key: string }[] = [];
    for (const project of props.snapshot().projects) {
      items.push({ key: projectKey(project.cwd) });
      if (!isCollapsed(project.cwd)) {
        for (const session of project.sessions) {
          items.push({ key: sessionKey(session.id) });
        }
      }
    }
    return items;
  };
  const focusNavItem = (index: number) => {
    const items = navItems();
    if (items.length === 0) {
      return;
    }
    const clamped = Math.max(0, Math.min(items.length - 1, index));
    const item = items[clamped];
    focusedKey.set(item.key);
    itemRefs.get(item.key)?.focus();
  };
  effect(() => {
    if (!sidebarFocused()) {
      return;
    }
    const cleanups = [
      keymap.bind(
        "down",
        () => {
          const items = navItems();
          if (items.length === 0) {
            return;
          }
          const current = items.findIndex((item) => item.key === focusedKey());
          focusNavItem(current < 0 ? 0 : current + 1);
        },
        { when: "always" },
      ),
      keymap.bind(
        "up",
        () => {
          const items = navItems();
          if (items.length === 0) {
            return;
          }
          const current = items.findIndex((item) => item.key === focusedKey());
          focusNavItem(current < 0 ? items.length - 1 : current - 1);
        },
        { when: "always" },
      ),
    ];
    return () => {
      for (const cleanup of cleanups) {
        cleanup();
      }
    };
  });
  const focusItemClass =
    "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary focus-visible:bg-secondary";
  const catalogNumber = (cwd: string) => {
    const index = props.snapshot().projectCatalog.findIndex((item) => item.cwd === cwd);
    return index >= 0 && index < 9 ? String(index + 1) : "";
  };
  const emptyLabel = () => {
    if (props.snapshot().archivedView) {
      return "NO ARCHIVED SESSIONS";
    }
    if (props.snapshot().query.trim().length > 0) {
      return "NO MATCHES";
    }
    if (props.snapshot().currentProject.cwd === "" && props.snapshot().totalSessions === 0) {
      return "NO PROJECTS";
    }
    return "NO SESSIONS";
  };
  const gitReason = () => {
    const snapshot = props.snapshot();
    if ((snapshot.currentProject.cwd || snapshot.cwd).length === 0) {
      return "没有当前项目。";
    }
    if (!snapshot.git.available) {
      return snapshot.git.reason ?? "Git 状态不可用。";
    }
    if (!snapshot.git.isRepo) {
      return snapshot.git.reason ?? "当前目录不是 Git 仓库。";
    }
    return null;
  };
  const inboxReason = () => {
    const inbox = props.snapshot().inbox;
    if (!inbox.available) {
      return inbox.reason ?? "宿主未提供跨会话消息。";
    }
    if (inbox.messages.length === 0) {
      return "没有跨会话消息。";
    }
    return null;
  };
  return (
    <View
      testID="session-rail"
      onFocusIn={() => sidebarFocused.set(true)}
      onFocusOut={() => {
        sidebarFocused.set(false);
        focusedKey.set(null);
      }}
      class={`flex ${terminal ? "w-48" : "w-64"} min-h-0 shrink-0 flex-col border-r border-border bg-card`}
    >
      <View class="flex shrink-0 flex-col gap-2 border-b border-border px-2 py-2">
        <Input
          testID="session-filter"
          value={props.query()}
          placeholder="Filter sessions"
          accessibilityLabel="Filter sessions"
          autoCorrect={false}
          autoCapitalize="none"
          class="w-full min-w-0"
          ref={(node) => props.onSearchRef(node)}
          onFocus={() => focusedKey.set(null)}
          onChange={(event) => props.onQuery(event.value)}
        />
        <View class="flex flex-row flex-wrap items-center gap-1">
          <Toggle
            label="ALL SESSIONS"
            variant="outline"
            size="xs"
            pressed={props.snapshot().allSessions}
            accessibilityLabel="Show all sessions"
            onPressedChange={(event) => props.onAllSessions(event.pressed)}
          />
          <Toggle
            label="ARCHIVED"
            variant="outline"
            size="xs"
            pressed={props.snapshot().archivedView}
            accessibilityLabel="Show archived sessions"
            onPressedChange={(event) => props.onArchived(event.pressed)}
          />
        </View>
      </View>
      <View class="flex shrink-0 flex-row items-center justify-between gap-2 border-b border-border px-3 py-1.5">
        <Text class="font-mono text-xs font-bold text-muted-foreground">PROJECTS</Text>
        <Button
          label="ADD"
          variant="ascii"
          size="xs"
          accessibilityLabel="Add or switch project"
          disabled={props.snapshot().busy}
          onPress={props.onAddProject}
        />
      </View>
      <Scroll testID="session-list" class="min-h-0 flex-1">
        <View class="flex w-full min-w-0 flex-col gap-2 p-2">
          {props.snapshot().projects.length === 0 ? (
            <Text class="px-2 py-1 font-mono text-[11px] text-muted-foreground">
              {emptyLabel()}
            </Text>
          ) : (
            props.snapshot().projects.map((project, projectIndex) => (
              <View class="flex w-full min-w-0 flex-col gap-1">
                <Item
                  testID={`project-header-${projectIndex}`}
                  variant="card"
                  density="compact"
                  selected={project.cwd === props.snapshot().currentProject.cwd}
                  class="w-full min-w-0 flex-col items-stretch gap-1"
                >
                  <View class="flex w-full min-w-0 flex-row items-center gap-1">
                    <View
                      testID={`project-toggle-${projectIndex}`}
                      role="button"
                      accessibilityLabel={
                        isCollapsed(project.cwd)
                          ? `Expand project ${project.cwd}`
                          : `Collapse project ${project.cwd}`
                      }
                      accessibilityState={{ expanded: !isCollapsed(project.cwd) }}
                      onPress={() => toggleCollapsed(project.cwd)}
                      onFocus={() => focusedKey.set(projectKey(project.cwd))}
                      onBlur={() => {
                        if (focusedKey() === projectKey(project.cwd)) {
                          focusedKey.set(null);
                        }
                      }}
                      ref={(node) => setItemRef(projectKey(project.cwd), node)}
                      class={`flex h-6 ${
                        terminal ? "w-4" : "w-5"
                      } shrink-0 cursor-pointer items-center justify-center font-mono text-xs text-muted-foreground ${focusItemClass}`}
                    >
                      <Text class="font-mono text-xs text-muted-foreground">
                        {isCollapsed(project.cwd) ? "▸" : "▾"}
                      </Text>
                    </View>
                    <Text
                      testID={`project-index-${projectIndex}`}
                      class={`${
                        terminal ? "w-2" : "w-3"
                      } shrink-0 font-mono text-[11px] text-muted-foreground`}
                    >
                      {catalogNumber(project.cwd)}
                    </Text>
                    <Button
                      testID={`project-name-${projectIndex}`}
                      label={project.name || project.cwd}
                      variant="ghost"
                      size="xs"
                      truncate
                      accessibilityLabel={`Switch to project ${project.cwd}`}
                      disabled={props.snapshot().busy || !project.exists}
                      onPress={() => props.onSelectProject(project.cwd)}
                      class="min-w-0 flex-1 justify-start border-0 bg-transparent px-0 py-0 text-xs font-bold"
                    />
                    <Button
                      label="NEW"
                      variant="ascii"
                      size="xs"
                      accessibilityLabel={`New chat in ${project.cwd}`}
                      disabled={props.snapshot().busy || !project.exists}
                      onPress={() => props.onNewChat(project.cwd)}
                    />
                  </View>
                  <View class="flex w-full min-w-0 flex-row items-center gap-1">
                    <ItemDescription
                      testID={`project-path-${projectIndex}`}
                      text={project.cwd}
                      truncate
                      class="min-w-0 flex-1 text-[11px]"
                    />
                  </View>
                  <View class="flex w-full min-w-0 flex-row items-center gap-1 pt-1">
                    <If when={project.branch.length > 0}>
                      <Text
                        testID={`project-branch-${projectIndex}`}
                        class="min-w-0 flex-1 shrink truncate font-mono text-[11px] text-muted-foreground"
                      >
                        {`BRANCH ${project.branch}`}
                      </Text>
                    </If>
                    <If when={project.branch.length === 0}>
                      <View class="flex-1" />
                    </If>
                    <If when={!project.exists}>
                      <Badge label="MISSING" variant="outline" dot />
                    </If>
                  </View>
                  <If when={project.exists}>
                    <TrustPrompt
                      compact
                      projectPath={() => project.cwd}
                      projectName={() => project.name || null}
                      state={() => trustState(project)}
                      error={() => trustErrors()[project.cwd] ?? null}
                      onTrust={() => trust(project.cwd)}
                      onDecline={() => declineTrust(project.cwd)}
                      onTrustAgain={() => trust(project.cwd)}
                    />
                  </If>
                  <If when={props.snapshot().recentDirs.includes(project.cwd)}>
                    <View class="flex w-full min-w-0 flex-row flex-wrap items-center justify-end gap-1">
                      <Button
                        label="REMOVE"
                        variant="ghost"
                        size="xs"
                        accessibilityLabel={`Remove recent project ${project.cwd}`}
                        disabled={props.snapshot().busy}
                        onPress={() => props.onRemoveProject(project.cwd)}
                      />
                    </View>
                  </If>
                </Item>
                <If when={!isCollapsed(project.cwd)}>
                  {project.sessions.length === 0 ? (
                    <Text class="px-2 py-1 font-mono text-[11px] text-muted-foreground">
                      {emptyLabel()}
                    </Text>
                  ) : (
                    <View class="flex w-full min-w-0 flex-col">
                      {project.sessions.map((session) => (
                        <Item
                          testID={`session-row-${session.id}`}
                          variant="row"
                          density="compact"
                          pressable
                          selected={session.id === props.snapshot().activeId}
                          accessibilityLabel={session.title}
                          onPress={() => props.onSelect(session.id)}
                          onFocusIn={() => focusedKey.set(sessionKey(session.id))}
                          onFocusOut={() => {
                            if (focusedKey() === sessionKey(session.id)) {
                              focusedKey.set(null);
                            }
                          }}
                          ref={(node) => setItemRef(sessionKey(session.id), node)}
                        >
                          <View class="flex w-4 shrink-0 items-center justify-center">
                            {session.running ? (
                              <Spinner
                                variant="matrix"
                                size="sm"
                                accessibilityLabel="Running"
                              />
                            ) : (
                              <Text class="font-mono text-xs text-muted-foreground">●</Text>
                            )}
                          </View>
                          <ItemContent>
                            <ItemTitle
                              testID={`session-title-${session.id}`}
                              text={session.title}
                              truncate
                            />
                            <If when={session.branch.length > 0}>
                              <ItemDescription
                                testID={`session-branch-${session.id}`}
                                text={`BRANCH ${session.branch}`}
                                truncate
                                class="text-[11px]"
                              />
                            </If>
                          </ItemContent>
                          <If when={session.archived}>
                            <Badge label="ARCHIVED" variant="outline" />
                          </If>
                        </Item>
                      ))}
                    </View>
                  )}
                </If>
              </View>
            ))
          )}
        </View>
      </Scroll>
      <View class="flex shrink-0 flex-col gap-1 border-t border-border p-2">
        <View class="grid w-full min-w-0 grid-cols-2 gap-1">
          <Button
            label="GIT"
            variant="outline"
            size="xs"
            class="min-w-0 w-full px-1 text-[11px]"
            accessibilityLabel="打开 Git 与工作树"
            accessibilityHint={gitReason() ?? undefined}
            disabled={gitReason() !== null}
            onPress={props.onGit}
          />
          <Button
            label={
              props.snapshot().inbox.unreadCount > 0
                ? `INBOX ${props.snapshot().inbox.unreadCount}`
                : "INBOX"
            }
            variant="outline"
            size="xs"
            class="min-w-0 w-full px-1 text-[11px]"
            accessibilityLabel="打开跨会话消息"
            accessibilityHint={inboxReason() ?? undefined}
            disabled={inboxReason() !== null}
            onPress={props.onInbox}
          />
        </View>
        <View class={`grid w-full min-w-0 gap-1 ${terminal ? "grid-cols-2" : "grid-cols-4"}`}>
          <Button
            label="INFO"
            variant="ghost"
            size="xs"
            class="min-w-0 w-full px-1 text-[11px]"
            accessibilityLabel="Session info"
            disabled={props.snapshot().activeId === null}
            onPress={props.onInfo}
          />
          <Button
            label="RENAME"
            variant="ghost"
            size="xs"
            class="min-w-0 w-full px-1 text-[11px]"
            accessibilityLabel="Rename session"
            disabled={props.snapshot().activeId === null || props.snapshot().busy}
            onPress={props.onRename}
          />
          <Button
            label={props.snapshot().activeArchived ? "RESTORE" : "ARCHIVE"}
            variant="ghost"
            size="xs"
            class="min-w-0 w-full px-1 text-[11px]"
            accessibilityLabel={
              props.snapshot().activeArchived ? "Restore session" : "Archive session"
            }
            disabled={props.snapshot().activeId === null || props.snapshot().busy}
            onPress={props.snapshot().activeArchived ? props.onRestore : props.onArchive}
          />
          <Button
            label="DELETE"
            variant="ghost"
            size="xs"
            class="min-w-0 w-full px-1 text-[11px]"
            accessibilityLabel="Delete session"
            disabled={props.snapshot().activeId === null || props.snapshot().busy}
            onPress={props.onDelete}
          />
        </View>
        <Text
          testID="rail-hints"
          class="pt-1 font-mono text-[11px] text-muted-foreground"
        >
          ↑↓ NAV · ENTER OPEN · ESC COMPOSER
        </Text>
        <Text class="pt-1 font-mono text-[11px] text-muted-foreground">
          {props.snapshot().activeId === null
            ? "NO ACTIVE SESSION"
            : `ACTIVE ${shortId(props.snapshot().activeId ?? "")}`}
        </Text>
        <Text class="font-mono text-[11px] text-muted-foreground">
          {props.snapshot().busy ? "HOST BUSY" : "HOST READY"}
        </Text>
      </View>
    </View>
  );
}

export function ToolBlock(props: {
  event: () => EventRow;
  output: () => ToolOutputView | undefined;
  diff: () => ToolDiffView | undefined;
  onToggle: (event: EventRow) => void;
  onLoadMore: (event: EventRow) => void;
  onOpen: (event: EventRow) => void;
  onToggleDiff: (event: EventRow) => void;
  onToggleDiffSize: (event: EventRow) => void;
  onDiffParseError: (event: EventRow, message: string) => void;
  onOpenPatch: (event: EventRow) => void;
}) {
  const view = () => props.output() ?? emptyToolOutput();
  const diff = () => props.diff() ?? emptyToolDiff();
  const description = () => props.event().description?.trim() ?? "";
  const canDiff = () => props.event().files.length > 0 && props.event().step > 0;
  const diffTotals = () =>
    props.event().files.reduce(
      (totals, file) => ({
        added: totals.added + file.added,
        removed: totals.removed + file.removed,
        binary: totals.binary || file.binary,
      }),
      { added: 0, removed: 0, binary: false },
    );
  const outputText = () => {
    const state = view();
    if (!state.expanded) {
      return props.event().outputPreview;
    }
    if (state.error !== null) {
      return null;
    }
    if (!state.loaded) {
      return "";
    }
    return state.text;
  };
  return (
    <ToolCall
      testID="tool-call"
      accessibilityLabel={`bash: ${description() || props.event().command || "command"}`}
    >
      <If when={description().length > 0}>
        <View
          testID="tool-description"
          class="flex w-full min-w-0 flex-row items-center border-b border-border bg-background px-3 py-2"
        >
          <Text class="min-w-0 flex-1 font-mono text-xs font-bold text-foreground">
            {description()}
          </Text>
        </View>
      </If>
      <ToolCallHeader
        testID="tool-header"
        name="bash"
        status={toolCallStatus(props.event().status, props.event().running)}
        durationMs={props.event().running ? null : props.event().durationMs}
        exitCode={props.event().running ? null : props.event().exitCode}
      />
      <If when={description().length > 0}>
        <View
          testID="tool-command"
          class="flex w-full min-w-0 flex-row items-start gap-2 border-b border-border bg-card px-3 py-2"
        >
          <Text class="shrink-0 select-none font-mono text-xs font-bold text-muted-foreground">
            $
          </Text>
          <CodeText
            class="min-w-0 flex-1 text-muted-foreground"
            text={props.event().command || "command unavailable"}
          />
        </View>
      </If>
      <If when={description().length === 0}>
        <ToolCallCommand
          testID="tool-command"
          command={props.event().command || "command unavailable"}
        />
      </If>
      {props.event().files.length > 0 ? (
        <ToolCallChanges testID="tool-changes" files={props.event().files} maxFiles={8} />
      ) : null}

      <If when={props.event().files.length > 0 && canDiff()}>
        <View
          class={`flex w-full min-w-0 flex-row flex-wrap items-center gap-2 px-3 py-2 ${
            diff().expanded ? "" : "border-b border-border"
          }`}
        >
          <Text
            testID="diff-summary"
            class="min-w-0 flex-1 truncate font-mono text-[11px] font-bold text-muted-foreground"
          >
            {`DIFF · ${props.event().files.length} FILE${
              props.event().files.length === 1 ? "" : "S"
            } · ${
              diffTotals().binary
                ? "BINARY"
                : `+${diffTotals().added} -${diffTotals().removed}`
            }`}
          </Text>
          <Button
            label="OPEN PATCH"
            variant="ghost"
            size="xs"
            accessibilityLabel="Open patch file"
            onPress={() => props.onOpenPatch(props.event())}
          />
          <Button
            label={diff().expanded ? "HIDE DIFF" : "SHOW DIFF"}
            variant="outline"
            size="xs"
            accessibilityLabel={diff().expanded ? "Hide diff" : "Show diff"}
            onPress={() => props.onToggleDiff(props.event())}
          />
        </View>
      </If>

      <If when={diff().expanded}>
        <View
          testID="diff-section"
          class="flex w-full min-w-0 flex-col gap-2 border-b border-border bg-card px-3 py-2"
        >
          <If when={diff().loading && !diff().loaded}>
            <View class="flex w-full flex-row items-center gap-2 border border-border bg-background p-2">
              <Spinner
                variant="matrix"
                size="sm"
                accessibilityLabel="Loading diff"
              />
              <Text class="font-mono text-[11px] text-muted-foreground">LOADING DIFF...</Text>
            </View>
          </If>
          <If when={diff().loadError !== null}>
            <Alert title="DIFF LOAD FAILED" tone="danger" class="w-full">
              <Text
                testID="diff-error"
                class="w-full font-mono text-[11px] text-foreground"
              >
                {diff().loadError ?? ""}
              </Text>
            </Alert>
          </If>
          <If when={diff().loaded && diff().text.length > 0}>
            <DiffView
              testID="diff-view"
              patch={diff().text}
              layout="unified"
              inline="word"
              indicators="classic"
              contextLines={3}
              maxHeight={diff().tall ? DIFF_EXPANDED_HEIGHT : DIFF_PREVIEW_HEIGHT}
              class="w-full"
              onParseError={(event) => props.onDiffParseError(props.event(), event.message)}
            />
          </If>
          <If when={diff().loaded && diff().text.length === 0}>
            <Text class="p-2 font-mono text-[11px] text-muted-foreground">NO TEXT DIFF</Text>
          </If>
          <If when={diff().loaded && diff().text.length > 0}>
            <View class="flex w-full flex-row items-center gap-2">
              <Text
                testID="diff-full-state"
                class="min-w-0 flex-1 font-mono text-[11px] text-muted-foreground"
              >
                {diff().parseError !== null
                  ? `DIFF PARSE ERROR · ${diff().size} BYTES`
                  : diff().tall
                    ? `DIFF VIEW EXPANDED · ${diff().size} BYTES`
                    : `DIFF LOADED · ${diff().size} BYTES`}
              </Text>
              <If when={diff().parseError === null}>
                <Button
                  label={diff().tall ? "COLLAPSE VIEW" : "EXPAND VIEW"}
                  variant="outline"
                  size="xs"
                  accessibilityLabel={
                    diff().tall ? "Collapse diff view" : "Expand diff view"
                  }
                  onPress={() => props.onToggleDiffSize(props.event())}
                />
              </If>
            </View>
          </If>
          <If when={diff().openState !== "idle"}>
            <Text
              testID="open-patch-state"
              class={`font-mono text-[11px] font-bold ${
                diff().openState === "opened"
                  ? "text-muted-foreground"
                  : "text-destructive"
              }`}
            >
              {diff().openState === "opened"
                ? "OPENED PATCH FILE"
                : "COULD NOT OPEN PATCH FILE"}
            </Text>
          </If>
        </View>
      </If>

      <ToolCallOutput
        testID="tool-output"
        output={outputText()}
        path={props.event().outputPath || null}
        expanded={view().expanded}
        loading={view().expanded && view().loading}
        eof={
          view().expanded
            ? view().loading && !view().loaded
              ? true
              : view().loaded && view().eof
            : true
        }
        loadedBytes={view().expanded && view().loaded ? view().nextOffset : null}
        totalBytes={view().expanded && view().loaded ? view().size : null}
        error={view().expanded ? view().error : null}
        onOpenChange={(event) => {
          if (event.open !== view().expanded) {
            props.onToggle(props.event());
          }
        }}
        onLoadMore={() => props.onLoadMore(props.event())}
        onOpenFile={() => props.onOpen(props.event())}
      />

      <If when={view().openState !== "idle"}>
        <View class="border-t border-border px-3 py-2">
          <Text
            testID="open-output-state"
            class={`font-mono text-[11px] font-bold ${
              view().openState === "opened" ? "text-muted-foreground" : "text-destructive"
            }`}
          >
            {view().openState === "opened" ? "OPENED OUTPUT FILE" : "COULD NOT OPEN OUTPUT FILE"}
          </Text>
        </View>
      </If>
    </ToolCall>
  );
}

export function EventView(props: {
  event: () => EventRow;
  last: () => boolean;
  output: () => ToolOutputView | undefined;
  diff: () => ToolDiffView | undefined;
  onToggleOutput: (event: EventRow) => void;
  onLoadMoreOutput: (event: EventRow) => void;
  onOpenOutput: (event: EventRow) => void;
  onToggleDiff: (event: EventRow) => void;
  onToggleDiffSize: (event: EventRow) => void;
  onDiffParseError: (event: EventRow, message: string) => void;
  onOpenPatch: (event: EventRow) => void;
  rewind: TranscriptRewindContext;
}) {
  const rewind = () => props.rewind.view(props.event());
  return (
    <View testID={props.last() ? "last-event" : undefined} class="w-full min-w-0">
      <If when={props.event().kind === "user"}>
        <View
          testID="user-message"
          class="flex w-full min-w-0 flex-col gap-1 border-l-2 border-primary py-1 pl-3"
        >
          <Text class="font-mono text-[11px] font-bold text-foreground">YOU</Text>
          <If when={props.event().images.length > 0}>
            <View
              testID="user-images"
              class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2"
            >
              {props.event().images.map((image) => (
                <Attachment
                  name={image.name}
                  meta={`${imageAttachmentMeta(image)} · attached`}
                  glyph="IMG"
                  status="ready"
                  size="xs"
                  accessibilityLabel={`Attached image ${image.name}`}
                />
              ))}
            </View>
          </If>
          <Text class="w-full font-mono text-sm leading-relaxed text-foreground">
            {props.event().text}
          </Text>
          <RewindButton
            messageText={() => props.event().text}
            canRewind={() => rewind().canRewind}
            reason={() => rewind().reason}
            readonly={() => rewind().readonly}
            open={() => rewind().open}
            preview={() => rewind().preview}
            loading={() => rewind().loading}
            error={() => rewind().error}
            confirming={() => rewind().confirming}
            previewAvailable={() => rewind().previewAvailable}
            onOpenPreview={() => props.rewind.onOpenPreview(props.event())}
            onOpenChange={(open) =>
              props.rewind.onOpenChange(props.event(), open)
            }
            onConfirmRestore={(preview, overwriteConfirmed) =>
              props.rewind.onConfirmRestore(
                props.event(),
                preview,
                overwriteConfirmed,
              )
            }
            onReturnToComposer={(text) =>
              props.rewind.onReturnToComposer(props.event(), text)
            }
          />
        </View>
      </If>
      <If when={props.event().kind === "assistant"}>
        <View
          testID="assistant-message"
          class="flex w-full min-w-0 flex-col gap-1 py-1"
        >
          <View class="flex flex-row items-center gap-2">
            <Text class="font-mono text-[11px] font-bold text-foreground">ASSISTANT</Text>
            <If when={props.event().streaming}>
              <View class="flex flex-row items-center gap-2">
                <Spinner
                  variant="matrix"
                  size="sm"
                  accessibilityLabel="Streaming"
                />
                <Badge label="STREAMING" variant="outline" />
              </View>
            </If>
          </View>
          <Text class="w-full font-mono text-sm leading-relaxed text-foreground">
            {props.event().text}
          </Text>
        </View>
      </If>
      <If when={props.event().kind === "thinking"}>
        <View testID="thinking-event" class="flex w-full min-w-0 flex-col py-1">
          <ThinkingBlock
            text={() => props.event().text}
            running={() => props.event().streaming}
          />
        </View>
      </If>
      <If when={props.event().kind === "tool"}>
        <ToolBlock
          event={props.event}
          output={props.output}
          diff={props.diff}
          onToggle={props.onToggleOutput}
          onLoadMore={props.onLoadMoreOutput}
          onOpen={props.onOpenOutput}
          onToggleDiff={props.onToggleDiff}
          onToggleDiffSize={props.onToggleDiffSize}
          onDiffParseError={props.onDiffParseError}
          onOpenPatch={props.onOpenPatch}
        />
      </If>
      <If when={props.event().kind === "note"}>
        <View
          testID="note-row"
          class={`flex w-full min-w-0 flex-row items-start gap-2 border-l-2 px-2 py-1 ${
            props.event().error ? "border-destructive" : "border-border"
          }`}
        >
          <Text
            class={`font-mono text-[11px] font-bold ${
              props.event().error ? "text-destructive" : "text-muted-foreground"
            }`}
          >
            {props.event().error ? "ERR" : "NOTE"}
          </Text>
          <Text class="min-w-0 flex-1 font-mono text-xs text-muted-foreground">
            {props.event().text}
          </Text>
        </View>
      </If>
      <If when={props.event().kind === "cancelled"}>
        <View testID="cancelled-divider" class="flex w-full min-w-0 items-center py-2">
          <AsciiRule label="TURN CANCELLED" stretch />
        </View>
      </If>
    </View>
  );
}

export function Transcript(props: {
  snapshot: () => Snapshot;
  activeId: Signal<string | null>;
  followTick: Signal<number>;
  draft: () => string;
  actionError: () => string | null;
  onDismissActionError: () => void;
  onSampleFill: (sample: HomeSample) => void;
  onOpenFolder: () => void;
  onNewChat: (cwd: string) => void;
  onSelectProject: (cwd: string) => void;
  client: WorkbenchClient;
  outputs: Signal<Record<string, ToolOutputView>>;
  diffs: Signal<Record<string, ToolDiffView>>;
  onRefresh: () => void;
  rewind: TranscriptRewindContext;
}) {
  const events = () => props.snapshot().events;
  const outputs = props.outputs;
  const diffs = props.diffs;
  const following = linkedSignal(() => {
    props.activeId();
    props.followTick();
    return true;
  });
  const focused = signal(false);
  const scroller = signal<MessageScrollerRef | undefined>(undefined);
  const outputKey = (event: EventRow) =>
    `${props.activeId() ?? ""}:${event.callId || event.outputPath || event.command}`;
  const diffKey = (event: EventRow) =>
    `${props.activeId() ?? ""}:${event.callId || event.patchPath || String(event.step)}`;

  let lastActive = props.activeId();
  effect(() => {
    const active = props.activeId();
    if (active === lastActive) {
      return;
    }
    lastActive = active;
    scroller()?.scrollToEnd(false);
    const timer = setTimeout(() => {
      scroller()?.scrollToEnd(false);
    }, 0);
    return () => clearTimeout(timer);
  });

  let lastFollowTick = props.followTick();
  effect(() => {
    const tick = props.followTick();
    if (tick === lastFollowTick) {
      return;
    }
    lastFollowTick = tick;
    scroller()?.scrollToEnd(false);
    const timer = setTimeout(() => {
      scroller()?.scrollToEnd(false);
    }, 0);
    return () => clearTimeout(timer);
  });

  const updateOutput = (key: string, patch: (current: ToolOutputView) => ToolOutputView) => {
    outputs.update((current) => ({
      ...current,
      [key]: patch(current[key] ?? emptyToolOutput()),
    }));
  };

  const loadChunk = (key: string, path: string, offset: number, append: boolean) => {
    updateOutput(key, (current) => ({ ...current, loading: true, error: null }));
    const chunk = parseOutputChunk(props.client.loadOutput(path, offset, OUTPUT_CHUNK_BYTES));
    if (!chunk.ok) {
      updateOutput(key, (current) => ({
        ...current,
        loading: false,
        error: chunk.error ?? "output unavailable",
      }));
      return;
    }
    updateOutput(key, (current) => ({
      ...current,
      loaded: true,
      loading: false,
      error: null,
      text: append ? current.text + (chunk.text ?? "") : (chunk.text ?? ""),
      nextOffset: chunk.nextOffset ?? current.nextOffset,
      eof: chunk.eof ?? true,
      size: chunk.size ?? current.size,
    }));
  };

  const toggleOutput = (event: EventRow) => {
    const key = outputKey(event);
    const current = outputs()[key] ?? emptyToolOutput();
    if (current.expanded) {
      updateOutput(key, (state) => ({ ...state, expanded: false }));
      return;
    }
    if (!event.outputPath) {
      updateOutput(key, (state) => ({
        ...state,
        expanded: true,
        loaded: true,
        loading: false,
        error: null,
        text: event.outputPreview,
        nextOffset: event.outputPreview.length,
        size: event.outputPreview.length,
        eof: true,
      }));
      return;
    }
    updateOutput(key, (state) => ({ ...state, expanded: true }));
    if (!current.loaded) {
      loadChunk(key, event.outputPath, 0, false);
    }
  };

  const loadMoreOutput = (event: EventRow) => {
    const key = outputKey(event);
    const current = outputs()[key] ?? emptyToolOutput();
    if (!current.loaded || current.eof || current.loading) {
      return;
    }
    loadChunk(key, event.outputPath, current.nextOffset, true);
  };

  const openOutput = (event: EventRow) => {
    const key = outputKey(event);
    const opened = props.client.openOutput(event.outputPath);
    updateOutput(key, (current) => ({
      ...current,
      openState: opened ? "opened" : "failed",
    }));
  };

  const updateDiff = (key: string, patch: (current: ToolDiffView) => ToolDiffView) => {
    diffs.update((current) => ({
      ...current,
      [key]: patch(current[key] ?? emptyToolDiff()),
    }));
  };

  const setDiffParseError = (event: EventRow, message: string) => {
    const key = diffKey(event);
    updateDiff(key, (current) =>
      current.parseError === message ? current : { ...current, parseError: message },
    );
  };

  const toggleDiff = (event: EventRow) => {
    const sessionId = props.activeId();
    const key = diffKey(event);
    const current = diffs()[key] ?? emptyToolDiff();
    if (current.expanded) {
      updateDiff(key, (state) => ({ ...state, expanded: false }));
      return;
    }
    updateDiff(key, (state) => ({ ...state, expanded: true }));
    if (!sessionId || event.step <= 0 || current.loaded) {
      return;
    }
    updateDiff(key, (state) => ({
      ...state,
      loading: true,
      loadError: null,
      parseError: null,
    }));
    let text = "";
    let offset = 0;
    let eof = false;
    let size = 0;
    while (!eof) {
      const chunk = parseOutputChunk(
        props.client.loadPatch(sessionId, event.step, offset, DIFF_FULL_CHUNK_BYTES),
      );
      if (!chunk.ok) {
        updateDiff(key, (state) => ({
          ...state,
          loading: false,
          loaded: false,
          text: "",
          loadError: chunk.error ?? "diff unavailable",
          parseError: null,
        }));
        return;
      }
      const nextOffset = chunk.nextOffset ?? offset;
      text += chunk.text ?? "";
      size = chunk.size ?? size;
      eof = chunk.eof ?? true;
      if (nextOffset <= offset && !eof) {
        updateDiff(key, (state) => ({
          ...state,
          loading: false,
          loaded: false,
          text: "",
          loadError: "diff load made no progress",
          parseError: null,
        }));
        return;
      }
      offset = nextOffset;
    }
    updateDiff(key, (state) => ({
      ...state,
      loading: false,
      loaded: true,
      loadError: null,
      parseError: null,
      text,
      eof: true,
      size,
      tall: false,
    }));
  };

  const toggleDiffSize = (event: EventRow) => {
    const key = diffKey(event);
    updateDiff(key, (current) => ({ ...current, tall: !current.tall }));
  };

  const openPatch = (event: EventRow) => {
    const sessionId = props.activeId();
    const key = diffKey(event);
    const opened =
      sessionId !== null && event.step > 0 && props.client.openPatch(sessionId, event.step);
    updateDiff(key, (current) => ({
      ...current,
      openState: opened ? "opened" : "failed",
    }));
  };

  const scrollToEnd = () => {
    following.set(true);
    scroller()?.scrollToEnd(false);
  };

  const homeProject = (project: Snapshot["currentProject"]): HomeProject => ({
    cwd: project.cwd,
    name: project.name || project.cwd,
    branch: project.branch || null,
    trusted: project.trusted,
  });
  const currentHomeProject = () => {
    const project = props.snapshot().currentProject;
    return project.cwd ? homeProject(project) : null;
  };
  const recentHomeProjects = () =>
    props.snapshot()
      .projectCatalog.filter((project) => project.cwd.length > 0)
      .map(homeProject);
  const activeSample = () =>
    HOME_SAMPLES.find((sample) => sample.label === props.draft().trim())?.id ??
    null;
  const emptyState = () => {
    return (
      <View testID="empty-state" class="flex w-full min-w-0 flex-col">
        <If when={props.snapshot().loading}>
          <View
            testID="loading-state"
            class="flex w-full flex-row items-center gap-2 border-b border-border bg-card px-4 py-2"
          >
            <Spinner variant="matrix" size="sm" accessibilityLabel="Loading" />
            <Text class="font-mono text-xs text-muted-foreground">
              WAITING FOR HOST EVENTS
            </Text>
          </View>
        </If>
        <View class="w-full min-w-0 px-4">
          <HomeStart
            project={currentHomeProject}
            projects={recentHomeProjects}
            samples={() => HOME_SAMPLES}
            activeSample={activeSample}
            onSelectProject={(project) => props.onSelectProject(project.cwd)}
            onOpenFolder={props.onOpenFolder}
            onSampleFill={(sample) => props.onSampleFill(sample)}
            onNewChat={() => {
              const project = currentHomeProject();
              if (project) {
                props.onNewChat(project.cwd);
              }
            }}
          />
        </View>
      </View>
    );
  };

  return (
    <View
      testID="transcript"
      focusable={true}
      onFocusIn={() => focused.set(true)}
      onFocusOut={() => focused.set(false)}
      class="flex min-h-0 min-w-0 flex-1 flex-col bg-background outline-none focus-visible:ring-2 focus-visible:ring-primary"
    >
      <View
        testID="transcript-header"
        class={`flex w-full shrink-0 flex-row items-center gap-2 border-b px-4 py-2 ${
          focused() ? "border-primary" : "border-border"
        }`}
      >
        <Text class="font-mono text-xs font-bold text-muted-foreground">TRANSCRIPT</Text>
        <View class="flex-1" />
        <Text class="font-mono text-[11px] text-muted-foreground">
          {`${events().length} EVENTS`}
        </Text>
        <Text
          testID="follow-state"
          class="font-mono text-[11px] font-bold text-muted-foreground"
        >
          {following() ? "FOLLOWING" : "PAUSED"}
        </Text>
        <If when={!following()}>
          <Button
            label="LATEST"
            variant="ghost"
            size="xs"
            accessibilityLabel="Scroll to latest"
            onPress={scrollToEnd}
          />
        </If>
      </View>

      <If when={props.snapshot().error !== null || props.actionError() !== null}>
        <View class="flex w-full min-w-0 shrink-0 flex-col gap-2 px-3 pt-2">
          <If when={props.snapshot().error !== null}>
            <Alert title="HOST ERROR" tone="danger" class="w-full">
              <Text class="font-mono text-xs text-foreground">
                {props.snapshot().error ?? ""}
              </Text>
              <View class="flex w-full flex-row gap-2 pt-1">
                <Button label="RETRY" variant="outline" size="xs" onPress={props.onRefresh} />
              </View>
            </Alert>
          </If>
          <If when={props.actionError() !== null}>
            <Alert title="ACTION FAILED" tone="danger" class="w-full">
              <Text testID="action-error" class="w-full font-mono text-[11px] text-foreground">
                {props.actionError() ?? ""}
              </Text>
              <View class="flex w-full flex-row gap-2 pt-1">
                <Button
                  label="DISMISS"
                  variant="outline"
                  size="xs"
                  accessibilityLabel="Dismiss action error"
                  onPress={props.onDismissActionError}
                />
              </View>
            </Alert>
          </If>
        </View>
      </If>

      <If when={events().length === 0}>
        <View testID="empty-state-container" class="flex min-h-0 min-w-0 flex-1 flex-col">
          {emptyState()}
        </View>
      </If>
      <If when={events().length > 0}>
        <MessageScroller
          testID="transcript-list"
          accessibilityLabel="Conversation"
          class="min-h-0 flex-1"
          ref={(node) => scroller.set(node)}
          follow={following()}
          threshold={32}
          initialScrollAtEnd
          showScrollToBottom={false}
          onFollowChange={(event) => following.set(event.follow)}
        >
          {events().map((event, index) => (
            <EventView
              event={() => event}
              last={() => index === events().length - 1}
              output={() => outputs()[outputKey(event)]}
              diff={() => diffs()[diffKey(event)]}
              onToggleOutput={toggleOutput}
              onLoadMoreOutput={loadMoreOutput}
              onOpenOutput={openOutput}
              onToggleDiff={toggleDiff}
              onToggleDiffSize={toggleDiffSize}
              onDiffParseError={setDiffParseError}
              onOpenPatch={openPatch}
              rewind={props.rewind}
            />
          ))}
        </MessageScroller>
      </If>
    </View>
  );
}

export function InteractionGate(props: {
  snapshot: () => Snapshot;
  client: WorkbenchClient;
  onRefresh: () => void;
  onError: (message: string | null) => void;
}) {
  const submitting = signal(false);
  const pendingApprovals = () =>
    props.snapshot().approvals.filter(
      (approval) => approval.resolution === null,
    );
  const pendingQuestions = () =>
    props.snapshot().questions.filter(
      (question) => question.response === null,
    );
  const pending = () => pendingApprovals().length + pendingQuestions().length;

  const finish = (raw: string, fallback: string) => {
    const result = parseActionResult(raw);
    if (!result.ok) {
      props.onError(result.error ?? fallback);
      return;
    }
    props.onError(null);
    props.onRefresh();
  };

  const decide = (requestId: string, optionId: string, note: string | null) => {
    const sessionId = props.snapshot().activeId;
    if (!sessionId || submitting()) {
      return;
    }
    submitting.set(true);
    const raw = props.client.resolveApproval(
      sessionId,
      requestId,
      optionId,
      note,
    );
    submitting.set(false);
    finish(raw, "Could not send the approval decision.");
  };

  const answer = (requestId: string, response: QuestionCardResponse) => {
    const sessionId = props.snapshot().activeId;
    if (!sessionId || submitting()) {
      return;
    }
    submitting.set(true);
    const raw = props.client.resolveQuestion(
      sessionId,
      JSON.stringify({
        requestId,
        outcome: response.outcome,
        answers: response.answers,
      }),
    );
    submitting.set(false);
    finish(raw, "Could not send the answer.");
  };

  return (
    <View
      testID="interaction-gate"
      class="flex w-full min-w-0 shrink-0 flex-col gap-2 border-t border-border bg-background px-4 py-3"
    >
      <If when={pending() > 0}>
        <Text class="font-mono text-[11px] font-bold text-muted-foreground">
          {`:: WAITING FOR YOUR DECISION · ${pending()}`}
        </Text>
      </If>
      <ApprovalQueue
        approvals={() => props.snapshot().approvals}
        submitting={submitting}
        onDecide={(decision) =>
          decide(decision.requestId, decision.optionId, decision.note)
        }
      />
      {pendingQuestions().map((question) => (
        <QuestionCard
          question={() => question}
          submitting={submitting}
          onSubmit={(response) => answer(question.request.id, response)}
          onSkip={(response) => answer(question.request.id, response)}
          onCancel={(response) => answer(question.request.id, response)}
        />
      ))}
    </View>
  );
}

export function ComposerPane(props: {
  snapshot: () => Snapshot;
  draft: () => string;
  images: () => PreparedImage[];
  waiting: () => boolean;
  onDraft: (value: string) => void;
  onAttach: () => void;
  onRemoveImage: (path: string) => void;
  onSend: () => void;
  onCancel: () => void;
  onRetry: () => void;
  onComposerRef: (node: ComposerRef | undefined) => void;
}) {
  const terminal = platform.idiom === "terminal";
  const statusLabel = () => {
    if (props.snapshot().status === "waiting" || props.waiting()) {
      return "WAITING";
    }
    if (props.snapshot().running) {
      return props.snapshot().cancelling ? "CANCELLING" : "RUNNING";
    }
    return props.snapshot().status.toUpperCase();
  };
  const statusVariant = (): "accent" | "outline" | "destructive" => {
    if (props.snapshot().status === "waiting" || props.waiting()) {
      return "outline";
    }
    if (props.snapshot().running) {
      return "accent";
    }
    if (props.snapshot().status === "error") {
      return "destructive";
    }
    return "outline";
  };
  const sessionLabel = () =>
    props.snapshot().activeId === null
      ? "NEW CHAT"
      : `SESSION ${shortId(props.snapshot().activeId ?? "")}`;
  const projectLabel = () => {
    const project = props.snapshot().currentProject;
    if (!project.cwd) {
      return "NO PROJECT";
    }
    return `${project.name || project.cwd} · ${project.cwd}`;
  };
  const canRetry = () =>
    props.snapshot().activeId !== null &&
    !props.snapshot().running &&
    props.snapshot().retryText !== null;
  const shortcuts = () => {
    const projectKeys = keymap.label("mod+1").replace(/1$/, "1..9");
    if (terminal) {
      return `${keymap.label("mod+n")} NEW · ${keymap.label("mod+f")} SEARCH · ${projectKeys} PROJECT\n${keymap.label("enter")} SEND · ${keymap.label("shift+enter")} NEWLINE · ${keymap.label("escape")} CANCEL/FOCUS · ${keymap.label("mod+,")} SETTINGS`;
    }
    return `${keymap.label("mod+n")} NEW · ${keymap.label("mod+f")} SEARCH · ${projectKeys} PROJECT · / SEARCH · ${keymap.label("escape")} CANCEL/FOCUS · ${keymap.label("enter")} SEND · ${keymap.label("shift+enter")} NEWLINE · ${keymap.label("mod+,")} SETTINGS`;
  };
  const composerDisabled = () =>
    props.snapshot().currentProject.cwd === "" || props.waiting();
  return (
    <View
      testID="composer"
      class="flex w-full shrink-0 flex-col gap-2 border-t border-border bg-card px-4 py-3"
    >
      <View class="flex w-full flex-row items-center gap-2">
        <Text
          testID="composer-cwd"
          class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground"
        >
          {`${sessionLabel()} · ${projectLabel()}`}
        </Text>
        <Badge
          testID="composer-status"
          label={statusLabel()}
          variant={statusVariant()}
          dot={props.snapshot().running && !props.waiting()}
        />
      </View>
      <If when={props.images().length > 0}>
        <View
          testID="composer-images"
          class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2"
        >
          {props.images().map((image) => (
            <Attachment
              name={image.name}
              meta={imageAttachmentMeta(image)}
              glyph="IMG"
              status="ready"
              size="xs"
              accessibilityLabel={`Pending image ${image.name}`}
            >
              <Button
                label="REMOVE"
                variant="ghost"
                size="xs"
                accessibilityLabel={`Remove image ${image.name}`}
                onPress={() => props.onRemoveImage(image.path)}
              />
            </Attachment>
          ))}
        </View>
      </If>
      <Composer
        fieldTestID="composer-input"
        value={props.draft()}
        placeholder={
          props.waiting()
            ? "Answer the request above to continue this turn..."
            : "Describe the next coding task..."
        }
        submitLabel="SEND"
        stopLabel={props.snapshot().cancelling ? "CANCELLING" : "CANCEL"}
        running={props.snapshot().running}
        cancelling={props.snapshot().cancelling}
        disabled={composerDisabled()}
        hint=""
        accessibilityLabel="Message Dot Code"
        ref={(node) => props.onComposerRef(node)}
        trailing={
          <View class="flex flex-row items-center gap-2">
            <Button
              label="ATTACH"
              variant="outline"
              size="sm"
              icon="attachment"
              accessibilityLabel="Attach image"
              disabled={
                composerDisabled() ||
                props.snapshot().running ||
                props.images().length >= 8
              }
              onPress={props.onAttach}
            />
            <If when={canRetry()}>
              <Button
                label="RETRY"
                variant="outline"
                size="sm"
                accessibilityLabel="Retry cancelled turn"
                disabled={props.snapshot().busy}
                onPress={props.onRetry}
              />
            </If>
          </View>
        }
        footer={
          <Text
            testID="shortcut-hints"
            class={`w-full ${
              terminal ? "" : "truncate"
            } font-mono text-[11px] text-muted-foreground`}
          >
            {shortcuts()}
          </Text>
        }
        onChange={(event) => props.onDraft(event.value)}
        onSubmit={() => props.onSend()}
        onStop={props.onCancel}
      />
    </View>
  );
}


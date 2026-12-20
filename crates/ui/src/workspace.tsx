import {
  cleanup,
  colorScheme,
  computed,
  effect,
  keymap,
  linkedSignal,
  platform,
  Scroll,
  setColorScheme,
  signal,
  Text,
  View,
  type Signal,
  type ViewRef,
} from "nsh";
import {
  Alert,
  AlertDialog,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  AsciiRule,
  Attachment,
  Badge,
  Button,
  CodeText,
  Command,
  Composer,
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DiffView,
  Empty,
  EmptyHeader,
  EmptyMedia,
  Input,
  Item,
  ItemContent,
  ItemDescription,
  ItemTitle,
  MessageScroller,
  Spinner,
  Theme,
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
  ApprovalCard,
  CheckpointActions,
  ContextMeter,
  PlanCard,
  QuestionCard,
  SettingsWindow,
  ThinkingBlock,
  UndoPreviewDialog,
  type ApprovalCardView,
  type CheckpointActionState,
  type QuestionCardView,
  type QuestionCardResponse,
  type SettingsApplyResult,
  type SettingsColorScheme,
  type SettingsPage,
  type SettingsShortcut,
  type SettingsSnapshot,
  type UndoPreviewView,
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
  parseDirInfo,
  parseOutputChunk,
  parseSnapshot,
  shortId,
  toolCallStatus,
} from "./workspace-state";
import type {
  DirInfo,
  EventRow,
  PreparedImage,
  Snapshot,
  ToolDiffView,
  ToolOutputView,
  WorkbenchClient,
} from "./workspace-types";

export type * from "./workspace-types";
export { parseActionResult, parseSnapshot } from "./workspace-state";

import {
  AttachDialog,
  ModelDialog,
  ProjectDialog,
  SessionInfoDialog,
} from "./workspace-dialogs";

Theme.selectTheme("ascii");

function StatusBar(props: { snapshot: () => Snapshot; onModelPress: () => void }) {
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

function SessionRail(props: {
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
  onTrustProject: (cwd: string) => void;
  onInfo: () => void;
  onRename: () => void;
  onArchive: () => void;
  onRestore: () => void;
  onDelete: () => void;
  onSearchRef: (node: ViewRef | undefined) => void;
}) {
  const terminal = platform.idiom === "terminal";
  const collapsed = signal<Record<string, boolean>>({});
  const focusedKey = signal<string | null>(null);
  const sidebarFocused = signal(false);
  const itemRefs = new Map<string, ViewRef>();
  const projectKey = (cwd: string) => `project:${cwd}`;
  const sessionKey = (id: string) => `session:${id}`;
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
                    <If when={project.exists && project.trusted}>
                      <Badge label="TRUSTED" variant="outline" />
                    </If>
                    <If when={project.exists && !project.trusted}>
                      <Badge label="UNTRUSTED" variant="outline" dot />
                    </If>
                  </View>
                  <If
                    when={
                      (project.exists && !project.trusted) ||
                      props.snapshot().recentDirs.includes(project.cwd)
                    }
                  >
                    <View class="flex w-full min-w-0 flex-row flex-wrap items-center justify-end gap-1">
                      <If when={project.exists && !project.trusted}>
                        <Button
                          label="TRUST"
                          variant="outline"
                          size="xs"
                          accessibilityLabel={`Trust project ${project.cwd}`}
                          disabled={props.snapshot().busy}
                          onPress={() => props.onTrustProject(project.cwd)}
                        />
                      </If>
                      <If when={props.snapshot().recentDirs.includes(project.cwd)}>
                        <Button
                          label="REMOVE"
                          variant="ghost"
                          size="xs"
                          accessibilityLabel={`Remove recent project ${project.cwd}`}
                          disabled={props.snapshot().busy}
                          onPress={() => props.onRemoveProject(project.cwd)}
                        />
                      </If>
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

function ToolBlock(props: {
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

function EventView(props: {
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
}) {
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

function Transcript(props: {
  snapshot: () => Snapshot;
  activeId: Signal<string | null>;
  followTick: Signal<number>;
  actionError: () => string | null;
  onDismissActionError: () => void;
  client: WorkbenchClient;
  outputs: Signal<Record<string, ToolOutputView>>;
  diffs: Signal<Record<string, ToolDiffView>>;
  onRefresh: () => void;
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

  const emptyState = () => {
    if (props.snapshot().loading) {
      return (
        <Empty testID="loading-state" class="w-full">
          <EmptyHeader>
            <Spinner variant="matrix" size="sm" accessibilityLabel="Loading" />
            <Text class="font-mono text-xs text-muted-foreground">
              WAITING FOR HOST EVENTS
            </Text>
          </EmptyHeader>
        </Empty>
      );
    }
    const project = props.snapshot().currentProject;
    const newChat = props.snapshot().activeId === null;
    const title = newChat
      ? project.cwd
        ? `New chat in ${project.name || project.cwd}`
        : "Add a project"
      : "No messages yet";
    const description = newChat
      ? project.cwd
        ? "Write the first message below\nto start this project's session."
        : "Add or select a project\nto start a chat."
      : "Write a message below\nto continue this session.";
    return (
      <Empty testID="empty-state" class="w-full">
        <EmptyHeader>
          <EmptyMedia variant="icon" icon="terminal" />
          <Text
            testID="empty-title"
            class="font-mono text-lg font-medium tracking-tight text-foreground"
          >
            {title}
          </Text>
          <Text
            testID="empty-description"
            class="font-mono text-sm leading-relaxed text-muted-foreground"
          >
            {description}
          </Text>
        </EmptyHeader>
      </Empty>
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
            />
          ))}
        </MessageScroller>
      </If>
    </View>
  );
}

function InteractionGate(props: {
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
      {pendingApprovals().map((approval) => (
        <ApprovalCard
          approval={() => approval}
          submitting={submitting}
          onDecide={(decision) =>
            decide(decision.requestId, decision.optionId, decision.note)
          }
        />
      ))}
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

function ComposerPane(props: {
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

export function WorkspaceView(props: { client: WorkbenchClient }) {
  const state = signal<Snapshot>(parseSnapshot(props.client.refresh()));
  const activeId = signal<string | null>(state().activeId);
  let seen = state().revision;
  const draft = signal("");
  const pendingImages = signal<PreparedImage[]>([]);
  const attachOpen = signal(false);
  const attachPath = signal("");
  const attachError = signal<string | null>(null);
  const query = signal(state().query);
  const renaming = signal<string | null>(null);
  const renameDraft = signal("");
  const renameError = signal<string | null>(null);
  const pendingDelete = signal<string | null>(null);
  const deleteError = signal<string | null>(null);
  const modelOpen = signal(false);
  const settingsOpen = signal(false);
  const settingsPage = signal<SettingsPage>("general");
  const paletteOpen = signal(false);
  const paletteQuery = signal("");
  const baseTheme = signal(
    Theme.currentThemeId() === "monochrome"
      ? "monochrome"
      : Theme.currentThemeId() === "amber"
        ? "amber"
        : "ascii",
  );
  const schemeChoice = signal<SettingsColorScheme>("light");
  const sessionInfoOpen = signal(false);
  const projectOpen = signal(false);
  const projectPath = signal("");
  const projectInfo = signal<DirInfo | null>(null);
  const projectError = signal<string | null>(null);
  const outputs = signal<Record<string, ToolOutputView>>({});
  const diffs = signal<Record<string, ToolDiffView>>({});
  const searchRef = signal<ViewRef | undefined>(undefined);
  const composerRef = signal<ComposerRef | undefined>(undefined);
  const followTick = signal(0);
  const actionError = signal<string | null>(null);
  const checkpointResolution = signal<{
    id: string;
    state: CheckpointActionState;
  } | null>(null);
  const undoOpen = signal(false);
  const undoPreview = signal<UndoPreviewView | null>(null);
  const undoError = signal<string | null>(null);
  const undoStep = signal<number | null>(null);
  const undoConfirming = signal(false);

  const pendingApprovals = () =>
    state().approvals.filter((approval) => approval.resolution === null);
  const pendingQuestions = () =>
    state().questions.filter((question) => question.response === null);
  const waiting = () =>
    pendingApprovals().length + pendingQuestions().length > 0;
  const latestPlan = () => {
    const list = state().plans;
    return list.length > 0 ? list[list.length - 1] : null;
  };
  const latestCheckpoint = () => {
    const list = state().checkpoints;
    return list.length > 0 ? list[list.length - 1] : null;
  };
  const checkpointActionState = (): CheckpointActionState => {
    const checkpoint = latestCheckpoint();
    if (!checkpoint) {
      return "pending";
    }
    const resolution = checkpointResolution();
    return resolution && resolution.id === checkpoint.id
      ? resolution.state
      : "pending";
  };
  const reconnect = () => state().reconnect;
  const reconnectTitle = () => {
    const current = reconnect();
    if (!current) {
      return "";
    }
    switch (current.phase) {
      case "disconnected":
        return "CONNECTION LOST";
      case "reconnecting":
        return `RECONNECTING ${Math.max(1, current.attempt)}/${Math.max(1, current.maxAttempts)}`;
      case "recovered":
        return "CONNECTION RECOVERED";
      case "failed":
        return "RECONNECT FAILED";
      case "cancelled":
        return "RECONNECT CANCELLED";
    }
  };
  const reconnectMessage = () => {
    const current = reconnect();
    if (!current) {
      return "";
    }
    const parts = [current.message];
    if (current.resumesTurn) {
      parts.push("The current turn continues after recovery.");
    } else if (current.phase === "failed" || current.phase === "cancelled") {
      parts.push("The turn is paused; send again after reconnecting.");
    }
    if (!current.canRetryNow) {
      parts.push(
        "Manual retry is unavailable in this host build; reconnection follows the host retry budget.",
      );
    }
    return parts.filter((part) => part.trim().length > 0).join(" ");
  };

  const focusComposer = (defer = false) => {
    if (!defer) {
      composerRef()?.focus();
      return;
    }
    setTimeout(() => composerRef()?.focus(), 0);
  };
  const focusSearch = () => {
    searchRef()?.focus();
  };

  const applySnapshot = (next: Snapshot) => {
    seen = next.revision;
    state.set(next);
    query.set(next.query);
    if (activeId() !== next.activeId) {
      activeId.set(next.activeId);
    }
  };

  const timer = setInterval(() => {
    const raw = props.client.poll(seen);
    if (raw !== null) {
      applySnapshot(parseSnapshot(raw));
    }
  }, 80);
  cleanup(() => {
    clearInterval(timer);
    props.client.shutdown();
  });

  const refresh = () => applySnapshot(parseSnapshot(props.client.refresh()));
  const openUndoPreview = (step: number) => {
    const sessionId = state().activeId;
    if (!sessionId || step <= 0) {
      actionError.set("There is no recorded step to undo.");
      return;
    }
    undoStep.set(step);
    undoPreview.set(null);
    undoError.set(null);
    undoConfirming.set(false);
    undoOpen.set(true);
    const raw = props.client.previewRevert(sessionId, step);
    try {
      const parsed = JSON.parse(raw) as {
        ok?: boolean;
        preview?: UndoPreviewView;
        error?: string;
      };
      if (!parsed.ok || !parsed.preview) {
        undoError.set(parsed.error ?? "Could not preview this undo.");
        return;
      }
      undoPreview.set(parsed.preview);
    } catch {
      undoError.set("Invalid revert preview response.");
    }
  };
  const confirmUndo = () => {
    const sessionId = state().activeId;
    const step = undoStep();
    if (!sessionId || step === null || undoConfirming()) {
      return;
    }
    undoConfirming.set(true);
    const result = parseActionResult(props.client.revertStep(sessionId, step));
    undoConfirming.set(false);
    if (!result.ok) {
      undoError.set(result.error ?? "Could not revert this step.");
      return;
    }
    const checkpoint = latestCheckpoint();
    if (checkpoint) {
      checkpointResolution.set({ id: checkpoint.id, state: "discarded" });
    }
    undoOpen.set(false);
    undoPreview.set(null);
    undoError.set(null);
    actionError.set(null);
    refresh();
    focusComposer(true);
  };
  const keepCheckpoint = () => {
    const checkpoint = latestCheckpoint();
    if (checkpoint) {
      checkpointResolution.set({ id: checkpoint.id, state: "kept" });
    }
  };
  const discardCheckpoint = () => {
    const checkpoint = latestCheckpoint();
    const step = checkpoint?.steps[checkpoint.steps.length - 1]?.step ?? 0;
    if (!checkpoint || step <= 0) {
      actionError.set("This checkpoint has no recorded step to undo.");
      return;
    }
    openUndoPreview(step);
  };
  const reviseCheckpoint = (note: string) => {
    const checkpoint = latestCheckpoint();
    if (checkpoint) {
      checkpointResolution.set({ id: checkpoint.id, state: "kept" });
    }
    const text = note.trim();
    if (text) {
      const current = draft().trimEnd();
      draft.set(current.length > 0 ? `${current}\n${text}` : text);
    }
    focusComposer(true);
  };
  const select = (id: string) => {
    if (props.client.select(id)) {
      actionError.set(null);
    }
  };
  const inspectProjectPath = (raw: string) => {
    const target = raw.trim();
    if (!target) {
      projectInfo.set(null);
      projectError.set("Project directory is required.");
      return;
    }
    const result = parseDirInfo(props.client.inspectDir(target));
    if (!result.ok) {
      projectInfo.set(null);
      projectError.set(result.error ?? "Could not inspect directory.");
      return;
    }
    projectError.set(null);
    projectInfo.set({
      cwd: result.cwd ?? target,
      root: result.root ?? result.cwd ?? target,
      branch: result.branch ?? "",
      trusted: result.trusted ?? false,
      exists: result.exists ?? true,
    });
  };
  const openProjectDialog = () => {
    if (state().busy) {
      return;
    }
    const initial = state().currentProject.cwd || state().cwd || "";
    projectPath.set(initial);
    projectInfo.set(null);
    projectError.set(null);
    if (initial) {
      inspectProjectPath(initial);
    }
    projectOpen.set(true);
  };
  const addProject = (target: string) => {
    if (!target || state().busy) {
      return;
    }
    const result = parseActionResult(props.client.addProject(target));
    if (!result.ok) {
      projectError.set(result.error ?? "Could not add project.");
      return;
    }
    projectError.set(null);
    projectOpen.set(false);
    draft.set("");
    pendingImages.set([]);
    refresh();
    focusComposer(true);
  };
  const switchProject = (cwd: string) => {
    const target = cwd.trim();
    if (!target) {
      return;
    }
    const result = parseActionResult(props.client.selectProject(target));
    if (!result.ok) {
      actionError.set(result.error ?? `Could not switch to ${target}.`);
      return;
    }
    actionError.set(null);
    refresh();
  };
  const removeProject = (cwd: string) => {
    if (!cwd) {
      return;
    }
    const result = parseActionResult(props.client.forgetProject(cwd));
    if (!result.ok) {
      actionError.set(result.error ?? `Could not remove ${cwd}.`);
      return;
    }
    actionError.set(null);
    refresh();
  };
  const chooseProjectFolder = () => {
    const initial = projectPath().trim() || state().currentProject.cwd || state().cwd;
    Promise.resolve(props.client.chooseFolder(initial))
      .then((raw) => {
        if (!projectOpen()) {
          return;
        }
        const result = parseActionResult(raw);
        if (!result.ok) {
          projectError.set(result.error ?? "Could not open folder picker.");
          return;
        }
        if (result.cancelled || !result.cwd) {
          return;
        }
        projectPath.set(result.cwd);
        projectInfo.set(null);
        projectError.set(null);
        inspectProjectPath(result.cwd);
      })
      .catch((error) => {
        if (projectOpen()) {
          projectError.set(error instanceof Error ? error.message : String(error));
        }
      });
  };
  const newChat = (cwd: string) => {
    if (state().busy) {
      return;
    }
    if (props.client.newChat(cwd)) {
      actionError.set(null);
      draft.set("");
      pendingImages.set([]);
      refresh();
      focusComposer();
    } else {
      actionError.set(`Could not start a new chat in ${cwd}.`);
    }
  };
  const setAllSessions = (enabled: boolean) => {
    if (props.client.setAllSessions(enabled)) {
      actionError.set(null);
    }
    refresh();
  };
  const setArchivedView = (enabled: boolean) => {
    if (props.client.setArchivedView(enabled)) {
      actionError.set(null);
    }
    refresh();
  };
  const trustProject = (cwd: string) => {
    if (!cwd) {
      return;
    }
    const result = parseActionResult(props.client.trustProject(cwd));
    if (!result.ok) {
      actionError.set(result.error ?? `Could not trust ${cwd}.`);
      return;
    }
    actionError.set(null);
    refresh();
  };
  const openModelDialog = () => {
    const snapshot = state();
    const name =
      snapshot.connection ||
      snapshot.profiles.find((item) => item.default)?.name ||
      snapshot.profiles[0]?.name;
    if (name) {
      props.client.loadModels(name);
    }
    modelOpen.set(true);
  };
  const effectiveScheme = (): SettingsColorScheme =>
    schemeChoice() === "system"
      ? "system"
      : colorScheme() === "dark"
        ? "dark"
        : "light";
  const settingsThemeKey = () =>
    schemeChoice() === "system"
      ? "auto"
      : `${baseTheme()}-${effectiveScheme()}`;
  const applySettingsTheme = (id: string): SettingsApplyResult => {
    switch (id) {
      case "auto":
        setColorScheme("system");
        schemeChoice.set("system");
        return { ok: true };
      case "ascii-light":
        Theme.selectTheme("ascii");
        baseTheme.set("ascii");
        setColorScheme("light");
        schemeChoice.set("light");
        return { ok: true };
      case "ascii-dark":
        Theme.selectTheme("ascii");
        baseTheme.set("ascii");
        setColorScheme("dark");
        schemeChoice.set("dark");
        return { ok: true };
      case "monochrome-light":
        Theme.selectTheme("monochrome");
        baseTheme.set("monochrome");
        setColorScheme("light");
        schemeChoice.set("light");
        return { ok: true };
      case "monochrome-dark":
        Theme.selectTheme("monochrome");
        baseTheme.set("monochrome");
        setColorScheme("dark");
        schemeChoice.set("dark");
        return { ok: true };
      case "amber-light":
        Theme.selectTheme("amber");
        baseTheme.set("amber");
        setColorScheme("light");
        schemeChoice.set("light");
        return { ok: true };
      case "amber-dark":
        Theme.selectTheme("amber");
        baseTheme.set("amber");
        setColorScheme("dark");
        schemeChoice.set("dark");
        return { ok: true };
      default:
        return { ok: false, error: `Unknown theme ${id}` };
    }
  };
  const applySettingsScheme = (
    scheme: SettingsColorScheme,
  ): SettingsApplyResult => {
    setColorScheme(scheme);
    schemeChoice.set(scheme);
    return { ok: true };
  };
  const openSettings = (page: SettingsPage = "general") => {
    settingsPage.set(page);
    settingsOpen.set(true);
    if (page === "models") {
      const current = state();
      const name =
        current.models.connection ||
        current.connection ||
        current.profiles.find((item) => item.default)?.name ||
        current.profiles[0]?.name;
      if (name && current.profiles.length > 0 && !current.models.loading) {
        props.client.loadModels(name);
      }
    }
  };
  const openSessionInfo = () => {
    if (state().activeId) {
      sessionInfoOpen.set(true);
    }
  };
  const selectSettingsConnection = (connection: string) => {
    props.client.loadModels(connection);
    refresh();
  };
  const saveSettingsApiKey = (
    connection: string,
    key: string,
  ): SettingsApplyResult => {
    const result = parseActionResult(props.client.saveApiKey(connection, key));
    if (result.ok) {
      refresh();
      props.client.loadModels(connection);
    }
    return { ok: result.ok, error: result.error ?? null };
  };
  const setSettingsDefaultConnection = (
    connection: string,
  ): SettingsApplyResult => {
    const result = parseActionResult(props.client.setDefaultConnection(connection));
    if (result.ok) {
      refresh();
    }
    return { ok: result.ok, error: result.error ?? null };
  };
  const selectSettingsModel = (
    connection: string,
    model: string,
  ): SettingsApplyResult => {
    const result = parseActionResult(props.client.selectModel(connection, model));
    if (result.ok) {
      refresh();
    }
    return { ok: result.ok, error: result.error ?? null };
  };
  const setSettingsDefaultModel = (
    connection: string,
    model: string,
  ): SettingsApplyResult => {
    const result = parseActionResult(props.client.setDefaultModel(connection, model));
    if (result.ok) {
      refresh();
    }
    return { ok: result.ok, error: result.error ?? null };
  };
  const settingsOAuthSignIn = (): SettingsApplyResult => {
    const started = props.client.startOauth(platform.idiom === "terminal");
    if (!started && !state().oauth.pending) {
      return {
        ok: false,
        error: state().oauth.error ?? "无法启动 ChatGPT 登录。",
      };
    }
    return { ok: true };
  };
  const settingsSignOut = (connection: string): SettingsApplyResult => {
    const result = parseActionResult(props.client.signOut(connection));
    if (result.ok) {
      refresh();
    }
    return { ok: result.ok, error: result.error ?? null };
  };
  const settingsApprovalPolicy = (policy: string): SettingsApplyResult => {
    const result = parseActionResult(props.client.setApprovalPolicy(policy));
    if (result.ok) {
      refresh();
    }
    return { ok: result.ok, error: result.error ?? null };
  };
  const settingsAllSessions = (enabled: boolean): SettingsApplyResult => {
    if (!props.client.setAllSessions(enabled)) {
      return { ok: false, error: "无法切换全部会话视图。" };
    }
    refresh();
    return { ok: true };
  };
  const settingsArchivedView = (enabled: boolean): SettingsApplyResult => {
    if (!props.client.setArchivedView(enabled)) {
      return { ok: false, error: "无法切换归档视图。" };
    }
    refresh();
    return { ok: true };
  };
  const settingsArchiveSession = (): SettingsApplyResult => {
    const id = state().activeId;
    if (!id || state().busy) {
      return { ok: false, error: "没有可归档的活动会话。" };
    }
    if (!props.client.archiveSession(id)) {
      return { ok: false, error: "无法归档当前会话。" };
    }
    draft.set("");
    refresh();
    return { ok: true };
  };
  const settingsRestoreSession = (): SettingsApplyResult => {
    const id = state().activeId;
    if (!id || state().busy) {
      return { ok: false, error: "没有可恢复的历史会话。" };
    }
    if (!props.client.restoreSession(id)) {
      return { ok: false, error: "无法恢复当前会话。" };
    }
    refresh();
    return { ok: true };
  };
  const settingsSnapshot = computed<SettingsSnapshot>(() => {
    const current = state();
    const profile =
      current.profiles.find(
        (item) => item.name === (current.models.connection || current.connection),
      ) ??
      current.profiles.find((item) => item.default) ??
      current.profiles[0] ??
      null;
    const cacheHitPercent =
      current.contextDetails && current.contextTokens > 0
        ? Math.min(
            100,
            Math.max(
              0,
              Math.round(
                (current.contextDetails.cacheReadTokens / current.contextTokens) *
                  100,
              ),
            ),
          )
        : null;
    const activeSession = current.activeId
      ? current.sessions.find((session) => session.id === current.activeId) ?? null
      : null;
    return {
      projectName: current.currentProject.name || null,
      projectPath: current.currentProject.cwd || current.cwd || null,
      branch: current.currentProject.branch || null,
      sessionTitle: current.activeId ? current.title : null,
      sessionId: current.activeId,
      activeSession: current.activeId !== null,
      connection: current.connection,
      model: current.model,
      reasoningEffort: current.reasoningEffort,
      defaultConnection:
        current.profiles.find((item) => item.default)?.name ?? null,
      defaultModel: profile?.defaultModel ?? null,
      profiles: current.profiles.map((item) => ({
        name: item.name,
        label: item.label,
        provider: item.provider,
        apiBase: item.apiBase,
        model: item.model,
        defaultModel: item.defaultModel,
        credential: item.credential,
        credentialReady: item.credentialReady,
        oauth: item.oauth,
        oauthAccount: item.oauthAccount,
        default: item.default,
      })),
      models: {
        connection: current.models.connection || current.connection,
        loading: current.models.loading,
        models: current.models.models.map((model) => ({
          id: model.id,
          label: model.display_name ?? model.id,
          description:
            model.context_window !== null &&
            model.context_window !== undefined &&
            model.context_window > 0
              ? `${formatTokens(model.context_window)} context`
              : null,
          meta: model.id === current.model ? "当前" : null,
        })),
        error: current.models.error,
      },
      oauthPending: current.oauth.pending,
      oauthAccount:
        current.profiles.find((item) => item.oauth)?.oauthAccount ?? null,
      contextUsed: current.contextTokens,
      contextWindow: current.contextWindow ?? null,
      contextDetails: current.contextDetails,
      cacheHitPercent,
      costUsd: current.costUsd,
      approvalPolicy: current.approvalPolicy,
      allSessions: current.allSessions,
      archivedView: current.archivedView,
      archived: current.activeArchived,
      archivedAt: activeSession?.updatedAt ?? null,
      totalSessions: current.totalSessions,
      themeId: settingsThemeKey(),
      colorScheme: effectiveScheme(),
      integrations: [],
    };
  });
  const settingsShortcuts = computed<SettingsShortcut[]>(() => [
    {
      id: "new_chat",
      label: "新建对话",
      keys: keymap.label("mod+n"),
      description: "在当前项目新建会话",
      group: "会话",
    },
    {
      id: "search",
      label: "搜索会话",
      keys: `${keymap.label("mod+f")} / /`,
      description: "聚焦左侧会话搜索或过滤",
      group: "导航",
    },
    {
      id: "switch_project",
      label: "切换项目",
      keys: keymap.label("mod+1").replace(/1$/, "1–9"),
      description: "按项目顺序切换",
      group: "导航",
    },
    {
      id: "commands",
      label: "命令面板",
      keys: keymap.label("mod+k"),
      description: "搜索并执行命令，包括「设置」",
      group: "全局",
    },
    {
      id: "settings",
      label: "打开设置",
      keys: keymap.label("mod+,"),
      description: "打开全局设置窗口",
      group: "全局",
    },
    {
      id: "session_info",
      label: "会话信息",
      keys: keymap.label("mod+i"),
      description: "打开当前会话信息",
      group: "全局",
    },
    {
      id: "escape",
      label: "取消 / 返回",
      keys: keymap.label("escape"),
      description: "关闭弹层、取消运行或回到输入框",
      group: "全局",
    },
    {
      id: "send",
      label: "发送消息",
      keys: keymap.label("enter"),
      description: "发送当前输入",
      group: "编辑",
    },
    {
      id: "newline",
      label: "换行",
      keys: keymap.label("shift+enter"),
      description: "在输入框中插入换行",
      group: "编辑",
    },
  ]);
  const settingsAbout = computed(() => ({
    name: "Dot Code",
    version: "1.0.0",
    build: "1",
    glyphVersion: "0.4.0",
    runtime: "nsh 0.10.1",
    license: null as string | null,
  }));
  const paletteItems = computed(() => [
    {
      id: "settings",
      label: "设置",
      keywords: ["settings", "preferences", "配置"],
      group: "应用",
      shortcut: "mod+,",
    },
    {
      id: "models",
      label: "模型设置",
      keywords: ["model", "connection", "oauth", "api"],
      group: "应用",
    },
    {
      id: "appearance",
      label: "外观设置",
      keywords: ["theme", "appearance", "主题", "明暗"],
      group: "应用",
    },
    {
      id: "shortcuts",
      label: "快捷键设置",
      keywords: ["keyboard", "shortcut"],
      group: "应用",
    },
    {
      id: "new_chat",
      label: "新建对话",
      keywords: ["new", "chat", "conversation"],
      group: "会话",
      shortcut: "mod+n",
    },
    {
      id: "session_info",
      label: "会话信息",
      keywords: ["info", "session", "context"],
      group: "会话",
      shortcut: "mod+i",
    },
    {
      id: "search",
      label: "搜索会话",
      keywords: ["search", "find"],
      group: "导航",
      shortcut: "mod+f",
    },
    {
      id: "open_project",
      label: "打开或切换项目",
      keywords: ["project", "folder", "workspace"],
      group: "项目",
    },
  ]);
  const runPaletteCommand = (id: string) => {
    paletteOpen.set(false);
    paletteQuery.set("");
    switch (id) {
      case "settings":
        openSettings("general");
        break;
      case "models":
        openSettings("models");
        break;
      case "appearance":
        openSettings("appearance");
        break;
      case "shortcuts":
        openSettings("shortcuts");
        break;
      case "new_chat": {
        const cwd = state().currentProject.cwd || state().cwd;
        if (cwd) {
          newChat(cwd);
        }
        break;
      }
      case "session_info":
        openSessionInfo();
        break;
      case "search":
        focusSearch();
        break;
      case "open_project":
        openProjectDialog();
        break;
    }
  };
  const changeQuery = (value: string) => {
    query.set(value);
    props.client.setQuery(value);
  };
  const openAttachDialog = () => {
    if (pendingImages().length >= 8) {
      actionError.set("Eight images at most.");
      return;
    }
    attachPath.set("");
    attachError.set(null);
    attachOpen.set(true);
  };
  const addImagePath = (raw: string) => {
    const target = raw.trim();
    if (!target) {
      attachError.set("Image path is required.");
      return;
    }
    if (pendingImages().length >= 8) {
      attachError.set("Eight images at most.");
      return;
    }
    const result = parseActionResult(props.client.inspectImage(target));
    const image = result.image;
    if (!result.ok || !image) {
      attachError.set(result.error ?? "Could not attach this image.");
      return;
    }
    if (pendingImages().some((existing) => existing.path === image.path)) {
      attachError.set("This image is already attached.");
      return;
    }
    if (pendingImages().length >= 8) {
      attachError.set("Eight images at most.");
      return;
    }
    pendingImages.update((current) => [...current, image]);
    attachError.set(null);
    attachPath.set("");
  };
  const removePendingImage = (path: string) => {
    pendingImages.update((current) => current.filter((image) => image.path !== path));
  };
  const chooseImages = () => {
    const initial = state().cwd || state().currentProject.cwd || "";
    Promise.resolve(props.client.chooseImages(initial))
      .then((raw) => {
        if (!attachOpen()) {
          return;
        }
        const result = parseActionResult(raw);
        if (!result.ok) {
          attachError.set(result.error ?? "Could not open the image picker.");
          return;
        }
        if (result.cancelled || !result.paths) {
          return;
        }
        for (const path of result.paths) {
          addImagePath(path);
          if (attachError() !== null) {
            break;
          }
        }
      })
      .catch((error) => {
        if (attachOpen()) {
          attachError.set(error instanceof Error ? error.message : String(error));
        }
      });
  };
  const send = () => {
    if (waiting()) {
      return;
    }
    const text = draft().trim();
    const images = pendingImages();
    if (!text && images.length === 0) {
      return;
    }
    if (props.client.send(text, images.map((image) => image.path))) {
      actionError.set(null);
      draft.set("");
      pendingImages.set([]);
      followTick.update((tick) => tick + 1);
    }
  };
  const cancelRun = () => {
    if (state().running && !state().cancelling) {
      props.client.cancel();
    }
  };
  const retryRun = () => {
    if (!state().running && state().retryText !== null) {
      if (props.client.retry()) {
        actionError.set(null);
        followTick.update((tick) => tick + 1);
      }
    }
  };
  const archiveActive = () => {
    const id = state().activeId;
    if (!id || state().busy) {
      return;
    }
    if (props.client.archiveSession(id)) {
      draft.set("");
      refresh();
    }
  };
  const restoreActive = () => {
    const id = state().activeId;
    if (!id || state().busy) {
      return;
    }
    if (props.client.restoreSession(id)) {
      refresh();
    }
  };
  const pruneSessionCaches = (id: string) => {
    outputs.update((current) => {
      const next: Record<string, ToolOutputView> = {};
      for (const [key, value] of Object.entries(current)) {
        if (!key.startsWith(`${id}:`)) {
          next[key] = value;
        }
      }
      return next;
    });
    diffs.update((current) => {
      const next: Record<string, ToolDiffView> = {};
      for (const [key, value] of Object.entries(current)) {
        if (!key.startsWith(`${id}:`)) {
          next[key] = value;
        }
      }
      return next;
    });
  };
  const startRename = () => {
    const id = state().activeId;
    if (!id) {
      return;
    }
    const session = state().sessions.find((item) => item.id === id);
    renameDraft.set(session?.title ?? state().title);
    renameError.set(null);
    renaming.set(id);
  };
  const finishRename = () => {
    const id = renaming();
    const title = renameDraft().trim();
    if (!id) {
      return;
    }
    if (!title) {
      renameError.set("Session title is required.");
      return;
    }
    if (props.client.renameSession(id, title)) {
      renameError.set(null);
      renaming.set(null);
      renameDraft.set("");
      focusComposer(true);
    } else {
      renameError.set("Could not rename this session.");
    }
  };
  const requestDelete = () => {
    if (state().activeId) {
      deleteError.set(null);
      pendingDelete.set(state().activeId);
    }
  };
  const confirmDelete = () => {
    const id = pendingDelete();
    if (!id) {
      return;
    }
    if (props.client.deleteSession(id)) {
      deleteError.set(null);
      pruneSessionCaches(id);
      pendingDelete.set(null);
      if (state().activeId === id) {
        draft.set("");
      }
      focusComposer(true);
    } else {
      deleteError.set("Could not delete this session.");
    }
  };
  const pendingDeleteTitle = () => {
    const id = pendingDelete();
    return state().sessions.find((session) => session.id === id)?.title ?? state().title;
  };
  const modalOpen = computed(
    () =>
      renaming() !== null ||
      pendingDelete() !== null ||
      modelOpen() ||
      settingsOpen() ||
      paletteOpen() ||
      sessionInfoOpen() ||
      projectOpen() ||
      attachOpen() ||
      undoOpen(),
  );

  const closeModal = () => {
    if (paletteOpen()) {
      paletteOpen.set(false);
      paletteQuery.set("");
      return true;
    }
    if (settingsOpen()) {
      settingsOpen.set(false);
      return true;
    }
    if (undoOpen()) {
      undoOpen.set(false);
      undoPreview.set(null);
      undoError.set(null);
      return true;
    }
    if (attachOpen()) {
      attachOpen.set(false);
      attachError.set(null);
      return true;
    }
    if (projectOpen()) {
      projectOpen.set(false);
      return true;
    }
    if (sessionInfoOpen()) {
      sessionInfoOpen.set(false);
      return true;
    }
    if (modelOpen()) {
      modelOpen.set(false);
      return true;
    }
    if (renaming() !== null) {
      renaming.set(null);
      renameDraft.set("");
      renameError.set(null);
      return true;
    }
    if (pendingDelete() !== null) {
      pendingDelete.set(null);
      deleteError.set(null);
      return true;
    }
    return false;
  };

  effect(() => {
    const cleanups: (() => void)[] = [];
    const guarded = () => !modalOpen();
    cleanups.push(
      keymap.bind(
        "mod+n",
        () => {
          if (!guarded()) {
            return;
          }
          const cwd = state().currentProject.cwd || state().cwd;
          if (cwd) {
            newChat(cwd);
          }
        },
        { when: "always" },
      ),
    );
    cleanups.push(
      keymap.bind(
        "mod+f",
        () => {
          if (guarded()) {
            focusSearch();
          }
        },
        { when: "always" },
      ),
    );
    cleanups.push(
      keymap.bind(
        "/",
        () => {
          if (guarded()) {
            focusSearch();
          }
        },
        { when: "notEditing" },
      ),
    );
    cleanups.push(
      keymap.bind(
        "mod+k",
        () => {
          if (guarded()) {
            paletteQuery.set("");
            paletteOpen.set(true);
          }
        },
        { when: "always" },
      ),
    );
    cleanups.push(
      keymap.bind(
        "mod+,",
        () => {
          if (guarded()) {
            openSettings("general");
          }
        },
        { when: "always" },
      ),
    );
    cleanups.push(
      keymap.bind(
        "mod+i",
        () => {
          if (guarded()) {
            openSessionInfo();
          }
        },
        { when: "always" },
      ),
    );
    for (let index = 0; index < 9; index += 1) {
      cleanups.push(
        keymap.bind(
          `mod+${index + 1}`,
          () => {
            if (!guarded()) {
              return;
            }
            const project = state().projectCatalog[index];
            if (project && project.exists) {
              switchProject(project.cwd);
            }
          },
          { when: "always" },
        ),
      );
    }
    return () => {
      for (const cleanup of cleanups) {
        cleanup();
      }
    };
  });

  effect(() => {
    return keymap.bind(
      "escape",
      () => {
        if (closeModal()) {
          focusComposer(true);
          return;
        }
        if (state().running && !state().cancelling) {
          cancelRun();
          return;
        }
        if (query().trim().length > 0) {
          query.set("");
          props.client.setQuery("");
          actionError.set(null);
          focusComposer(true);
          return;
        }
        focusComposer();
      },
      { when: "always" },
    );
  });

  return (
    <View
      testID={platform.idiom === "terminal" ? "terminal-shell" : "app-shell"}
      class="flex h-full min-h-0 w-full flex-1 flex-col bg-background text-foreground"
    >
      <StatusBar snapshot={state} onModelPress={openModelDialog} />
      <View class="flex min-h-0 flex-1 flex-row">
        <SessionRail
          snapshot={state}
          query={query}
          onQuery={changeQuery}
          onSelect={select}
          onNewChat={newChat}
          onAddProject={openProjectDialog}
          onSelectProject={switchProject}
          onRemoveProject={removeProject}
          onAllSessions={setAllSessions}
          onArchived={setArchivedView}
          onTrustProject={trustProject}
          onInfo={openSessionInfo}
          onRename={startRename}
          onArchive={archiveActive}
          onRestore={restoreActive}
          onDelete={requestDelete}
          onSearchRef={(node) => searchRef.set(node)}
        />
        <View testID="conversation-pane" class="flex min-h-0 min-w-0 flex-1 flex-col">
          <If when={reconnect() !== null}>
            <View
              testID="reconnect-banner"
              class="flex w-full min-w-0 shrink-0 flex-col gap-1 px-3 pt-2"
            >
              <Alert
                tone={
                  reconnect()?.phase === "recovered"
                    ? "success"
                    : reconnect()?.phase === "failed" ||
                        reconnect()?.phase === "cancelled"
                      ? "danger"
                      : "warning"
                }
                title={reconnectTitle()}
                class="w-full"
              >
                <Text
                  testID="reconnect-message"
                  class="w-full font-mono text-[11px] text-foreground"
                >
                  {reconnectMessage()}
                </Text>
              </Alert>
            </View>
          </If>
          <If when={latestPlan() !== null}>
            <View
              testID="plan-strip"
              class="flex w-full min-w-0 shrink-0 flex-col border-b border-border"
            >
              <PlanCard plan={() => latestPlan()!} />
            </View>
          </If>
          <Transcript
            snapshot={state}
            activeId={activeId}
            followTick={followTick}
            actionError={actionError}
            onDismissActionError={() => actionError.set(null)}
            client={props.client}
            outputs={outputs}
            diffs={diffs}
            onRefresh={refresh}
          />
          <If
            when={
              latestCheckpoint() !== null &&
              (latestCheckpoint()?.fileCount ?? 0) > 0
            }
          >
            <View
              testID="checkpoint-strip"
              class="flex w-full min-w-0 shrink-0 flex-col border-t border-border bg-background px-4 py-2"
            >
              <CheckpointActions
                checkpoint={() => {
                  const checkpoint = latestCheckpoint()!;
                  return {
                    id: checkpoint.id,
                    turn: checkpoint.turn,
                    fileCount: checkpoint.fileCount,
                    createdAt: checkpoint.createdAt,
                    files: checkpoint.files.map((file) => ({
                      path: file.path,
                      added: file.added,
                      removed: file.removed,
                    })),
                  };
                }}
                state={checkpointActionState}
                onKeep={keepCheckpoint}
                onDiscard={discardCheckpoint}
                onRevise={reviseCheckpoint}
              />
            </View>
          </If>
          <If when={waiting()}>
            <InteractionGate
              snapshot={state}
              client={props.client}
              onRefresh={refresh}
              onError={(message) => actionError.set(message)}
            />
          </If>
          <ComposerPane
            snapshot={state}
            draft={draft}
            images={() => pendingImages()}
            waiting={waiting}
            onDraft={(value) => draft.set(value)}
            onAttach={openAttachDialog}
            onRemoveImage={removePendingImage}
            onSend={send}
            onCancel={cancelRun}
            onRetry={retryRun}
            onComposerRef={(node) => composerRef.set(node)}
          />
        </View>
      </View>

      <SettingsWindow
        open={settingsOpen}
        onOpenChange={(open) => {
          settingsOpen.set(open);
          if (!open) {
            focusComposer(true);
          }
        }}
        snapshot={settingsSnapshot}
        shortcuts={settingsShortcuts}
        about={settingsAbout}
        page={settingsPage}
        onPageChange={(page) => settingsPage.set(page)}
        onThemeSelect={applySettingsTheme}
        onColorSchemeChange={applySettingsScheme}
        onApprovalPolicyChange={settingsApprovalPolicy}
        onSelectConnection={selectSettingsConnection}
        onModelSelect={selectSettingsModel}
        onDefaultModel={setSettingsDefaultModel}
        onDefaultConnection={setSettingsDefaultConnection}
        onSaveApiKey={saveSettingsApiKey}
        onOAuthSignIn={settingsOAuthSignIn}
        onSignOut={settingsSignOut}
        onAllSessionsChange={settingsAllSessions}
        onArchivedViewChange={settingsArchivedView}
        onArchiveSession={settingsArchiveSession}
        onRestoreSession={settingsRestoreSession}
        onNewChat={() => {
          const cwd = state().currentProject.cwd || state().cwd;
          if (cwd) {
            newChat(cwd);
          }
        }}
        onOpenProject={openProjectDialog}
        onOpenConnections={() => {
          settingsOpen.set(false);
          openModelDialog();
        }}
      />

      <Dialog
        open={paletteOpen()}
        onOpenChange={(event) => {
          paletteOpen.set(event.open);
          if (!event.open) {
            paletteQuery.set("");
          }
        }}
      >
        <DialogContent showCloseButton={false} class="max-w-[560px]">
          <DialogHeader>
            <DialogTitle text="命令面板" />
            <DialogDescription text="搜索并执行命令；选择「设置」打开设置窗口。" />
          </DialogHeader>
          <DialogBody
            testID="command-palette"
            size="md"
            gutter={false}
            accessibilityLabel="命令面板"
          >
            <Command
              items={paletteItems()}
              query={paletteQuery()}
              onQueryChange={(event) => paletteQuery.set(event.query)}
              onSelect={(event) => runPaletteCommand(event.id)}
              onCancel={() => {
                paletteOpen.set(false);
                paletteQuery.set("");
              }}
              placeholder="搜索命令，例如「设置」..."
              empty="没有匹配的命令"
              autoFocus
              accessibilityLabel="命令面板"
            />
          </DialogBody>
          <DialogFooter>
            <Text class="font-mono text-[11px] text-muted-foreground">
              ↑↓ 选择 · Enter 执行 · Esc 关闭
            </Text>
            <View class="flex-1" />
            <Button
              label="关闭"
              variant="ghost"
              size="sm"
              accessibilityLabel="关闭命令面板"
              onPress={() => {
                paletteOpen.set(false);
                paletteQuery.set("");
              }}
            />
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <ModelDialog
        open={modelOpen}
        onOpenChange={(open) => {
          modelOpen.set(open);
          if (!open) {
            focusComposer(true);
          }
        }}
        snapshot={state}
        client={props.client}
        onRefresh={refresh}
      />

      <SessionInfoDialog
        open={sessionInfoOpen}
        onOpenChange={(open) => {
          sessionInfoOpen.set(open);
          if (!open) {
            focusComposer(true);
          }
        }}
        snapshot={state}
        client={props.client}
      />

      <ProjectDialog
        open={projectOpen}
        onOpenChange={(open) => {
          projectOpen.set(open);
          if (!open) {
            focusComposer(true);
          }
        }}
        snapshot={state}
        path={projectPath}
        info={projectInfo}
        error={projectError}
        onInspect={inspectProjectPath}
        onAdd={addProject}
        onChooseFolder={chooseProjectFolder}
      />

      <AttachDialog
        open={attachOpen}
        onOpenChange={(open) => {
          attachOpen.set(open);
          if (!open) {
            attachError.set(null);
            focusComposer(true);
          }
        }}
        path={attachPath}
        onPath={(value) => {
          attachPath.set(value);
          attachError.set(null);
        }}
        error={attachError}
        images={() => pendingImages()}
        onAdd={addImagePath}
        onChoose={chooseImages}
      />

      <UndoPreviewDialog
        open={undoOpen}
        preview={undoPreview}
        error={undoError}
        confirming={undoConfirming}
        onOpenChange={(open) => {
          undoOpen.set(open);
          if (!open) {
            undoPreview.set(null);
            undoError.set(null);
            undoConfirming.set(false);
            focusComposer(true);
          }
        }}
        onConfirm={() => confirmUndo()}
      />

      <Dialog
        open={renaming() !== null}
        onOpenChange={({ open }) => {
          if (!open) {
            renaming.set(null);
            renameDraft.set("");
            renameError.set(null);
            focusComposer(true);
          }
        }}
      >
        <DialogContent showCloseButton={false}>
          <DialogHeader>
            <DialogTitle text="Rename session" />
          </DialogHeader>
          <DialogBody
            testID="rename-panel"
            size="sm"
            gutter={false}
            accessibilityLabel="Session title"
          >
            <Input
              testID="rename-input"
              value={renameDraft()}
              placeholder="Session title"
              accessibilityLabel="Session title"
              autoFocus
              autoCorrect={false}
              submitBehavior="submit"
              class="w-full"
              onChange={(event) => renameDraft.set(event.value)}
              onSubmit={() => finishRename()}
            />
            <If when={renameError() !== null}>
              <Alert title="RENAME FAILED" tone="danger" class="w-full">
                <Text testID="rename-error" class="w-full font-mono text-[11px] text-foreground">
                  {renameError() ?? ""}
                </Text>
              </Alert>
            </If>
          </DialogBody>
          <DialogFooter>
            <Button
              label="CANCEL"
              variant="ghost"
              size="sm"
              accessibilityLabel="Cancel rename"
              onPress={() => {
                renaming.set(null);
                renameDraft.set("");
                renameError.set(null);
                focusComposer(true);
              }}
            />
            <Button
              label="SAVE"
              size="sm"
              accessibilityLabel="Save session title"
              disabled={renameDraft().trim().length === 0}
              onPress={finishRename}
            />
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <AlertDialog
        open={pendingDelete() !== null}
        onOpenChange={({ open }) => {
          if (!open) {
            pendingDelete.set(null);
            deleteError.set(null);
            focusComposer(true);
          }
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle text="Delete session?" />
            <AlertDialogDescription text={`Move "${pendingDeleteTitle()}" to trash?`} />
          </AlertDialogHeader>
          <DialogBody
            testID="delete-panel"
            size="sm"
            gutter={false}
            accessibilityLabel="Delete confirmation"
          >
            <Text class="w-full font-mono text-[11px] text-muted-foreground">
              Moves the session directory to host trash. Project files stay untouched.
            </Text>
            <If when={deleteError() !== null}>
              <Alert title="DELETE FAILED" tone="danger" class="w-full">
                <Text testID="delete-error" class="w-full font-mono text-[11px] text-foreground">
                  {deleteError() ?? ""}
                </Text>
              </Alert>
            </If>
          </DialogBody>
          <AlertDialogFooter>
            <AlertDialogCancel
              label="CANCEL"
              accessibilityLabel="Cancel delete"
              onPress={() => {
                pendingDelete.set(null);
                deleteError.set(null);
                focusComposer(true);
              }}
            />
            <Button
              label="DELETE"
              variant="destructive"
              accessibilityLabel="Confirm delete session"
              onPress={confirmDelete}
            />
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </View>
  );
}

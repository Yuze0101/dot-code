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
import { t } from "nsh/i18n";
import { localizeHostMessage } from "./host-messages";
import {
  Alert,
  AsciiRule,
  Attachment,
  Badge,
  Button,
  CodeText,
  Composer,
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
  ContextMeter,
  QuestionCard,
  ThinkingBlock,
  type QuestionCardResponse,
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
  localizedSessionTitle,
  localizedStatus,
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

export function StatusBar(props: { snapshot: () => Snapshot; onModelPress: () => void }) {
  const terminal = platform.idiom === "terminal";
  const status = () => localizedStatus(props.snapshot().status);
  const context = () => {
    const used = formatTokens(props.snapshot().contextTokens);
    const window = props.snapshot().contextWindow;
    return window
      ? t("workspace.parts.status_bar.context_window", {
          used,
          window: formatTokens(window),
        })
      : t("workspace.parts.status_bar.context", { used });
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
        {localizedSessionTitle(props.snapshot().title)}
      </Text>
      <View
        testID="status-model"
        role="button"
        focusable={true}
        accessibilityLabel={t("workspace.parts.status_bar.open_model")}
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
          {props.snapshot().model === "NO MODEL"
            ? t("workspace.parts.status_bar.no_model")
            : props.snapshot().model}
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
      return t("workspace.parts.session_rail.empty_archived");
    }
    if (props.snapshot().query.trim().length > 0) {
      return t("workspace.parts.session_rail.empty_matches");
    }
    if (props.snapshot().currentProject.cwd === "" && props.snapshot().totalSessions === 0) {
      return t("workspace.parts.session_rail.empty_projects");
    }
    return t("workspace.parts.session_rail.empty_sessions");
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
          placeholder={t("workspace.parts.session_rail.filter")}
          accessibilityLabel={t("workspace.parts.session_rail.filter")}
          autoCorrect={false}
          autoCapitalize="none"
          class="w-full min-w-0"
          ref={(node) => props.onSearchRef(node)}
          onFocus={() => focusedKey.set(null)}
          onChange={(event) => props.onQuery(event.value)}
        />
        <View class="flex flex-row flex-wrap items-center gap-1">
          <Toggle
            label={t("workspace.parts.session_rail.all_sessions")}
            variant="outline"
            size="xs"
            pressed={props.snapshot().allSessions}
            accessibilityLabel={t("workspace.parts.session_rail.show_all_sessions")}
            onPressedChange={(event) => props.onAllSessions(event.pressed)}
          />
          <Toggle
            label={t("workspace.parts.session_rail.archived")}
            variant="outline"
            size="xs"
            pressed={props.snapshot().archivedView}
            accessibilityLabel={t("workspace.parts.session_rail.show_archived_sessions")}
            onPressedChange={(event) => props.onArchived(event.pressed)}
          />
        </View>
      </View>
      <View class="flex shrink-0 flex-row items-center justify-between gap-2 border-b border-border px-3 py-1.5">
        <Text class="font-mono text-xs font-bold text-muted-foreground">
          {t("workspace.parts.session_rail.projects")}
        </Text>
        <Button
          label={t("workspace.parts.session_rail.add")}
          variant="ascii"
          size="xs"
          accessibilityLabel={t("workspace.parts.session_rail.add_or_switch_project")}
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
                          ? t("workspace.parts.session_rail.expand_project", {
                              project: project.cwd,
                            })
                          : t("workspace.parts.session_rail.collapse_project", {
                              project: project.cwd,
                            })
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
                      accessibilityLabel={t("workspace.parts.session_rail.switch_project", {
                        project: project.cwd,
                      })}
                      disabled={props.snapshot().busy || !project.exists}
                      onPress={() => props.onSelectProject(project.cwd)}
                      class="min-w-0 flex-1 justify-start border-0 bg-transparent px-0 py-0 text-xs font-bold"
                    />
                    <Button
                      label={t("workspace.parts.session_rail.new")}
                      variant="ascii"
                      size="xs"
                      accessibilityLabel={t("workspace.parts.session_rail.new_chat", {
                        project: project.cwd,
                      })}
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
                        {t("workspace.parts.session_rail.branch", {
                          branch: project.branch,
                        })}
                      </Text>
                    </If>
                    <If when={project.branch.length === 0}>
                      <View class="flex-1" />
                    </If>
                    <If when={!project.exists}>
                      <Badge
                        label={t("workspace.parts.session_rail.missing")}
                        variant="outline"
                        dot
                      />
                    </If>
                    <If when={project.exists && project.trusted}>
                      <Badge
                        label={t("workspace.parts.session_rail.trusted")}
                        variant="outline"
                      />
                    </If>
                    <If when={project.exists && !project.trusted}>
                      <Badge
                        label={t("workspace.parts.session_rail.untrusted")}
                        variant="outline"
                        dot
                      />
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
                          label={t("workspace.parts.session_rail.trust")}
                          variant="outline"
                          size="xs"
                          accessibilityLabel={t("workspace.parts.session_rail.trust_project", {
                            project: project.cwd,
                          })}
                          disabled={props.snapshot().busy}
                          onPress={() => props.onTrustProject(project.cwd)}
                        />
                      </If>
                      <If when={props.snapshot().recentDirs.includes(project.cwd)}>
                        <Button
                          label={t("workspace.parts.session_rail.remove")}
                          variant="ghost"
                          size="xs"
                          accessibilityLabel={t(
                            "workspace.parts.session_rail.remove_recent_project",
                            { project: project.cwd },
                          )}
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
                                accessibilityLabel={t("workspace.parts.session_rail.running")}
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
                                text={t("workspace.parts.session_rail.branch", {
                                  branch: session.branch,
                                })}
                                truncate
                                class="text-[11px]"
                              />
                            </If>
                          </ItemContent>
                          <If when={session.archived}>
                            <Badge
                              label={t("workspace.parts.session_rail.archived")}
                              variant="outline"
                            />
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
            label={t("workspace.parts.session_rail.info")}
            variant="ghost"
            size="xs"
            class="min-w-0 w-full px-1 text-[11px]"
            accessibilityLabel={t("workspace.parts.session_rail.session_info")}
            disabled={props.snapshot().activeId === null}
            onPress={props.onInfo}
          />
          <Button
            label={t("workspace.parts.session_rail.rename")}
            variant="ghost"
            size="xs"
            class="min-w-0 w-full px-1 text-[11px]"
            accessibilityLabel={t("workspace.parts.session_rail.rename_session")}
            disabled={props.snapshot().activeId === null || props.snapshot().busy}
            onPress={props.onRename}
          />
          <Button
            label={
              props.snapshot().activeArchived
                ? t("workspace.parts.session_rail.restore")
                : t("workspace.parts.session_rail.archive")
            }
            variant="ghost"
            size="xs"
            class="min-w-0 w-full px-1 text-[11px]"
            accessibilityLabel={
              props.snapshot().activeArchived
                ? t("workspace.parts.session_rail.restore_session")
                : t("workspace.parts.session_rail.archive_session")
            }
            disabled={props.snapshot().activeId === null || props.snapshot().busy}
            onPress={props.snapshot().activeArchived ? props.onRestore : props.onArchive}
          />
          <Button
            label={t("workspace.parts.session_rail.delete")}
            variant="ghost"
            size="xs"
            class="min-w-0 w-full px-1 text-[11px]"
            accessibilityLabel={t("workspace.parts.session_rail.delete_session")}
            disabled={props.snapshot().activeId === null || props.snapshot().busy}
            onPress={props.onDelete}
          />
        </View>
        <Text
          testID="rail-hints"
          class="pt-1 font-mono text-[11px] text-muted-foreground"
        >
          {t("workspace.parts.session_rail.hints")}
        </Text>
        <Text class="pt-1 font-mono text-[11px] text-muted-foreground">
          {props.snapshot().activeId === null
            ? t("workspace.parts.session_rail.no_active_session")
            : t("workspace.parts.session_rail.active", {
                id: shortId(props.snapshot().activeId ?? ""),
              })}
        </Text>
        <Text class="font-mono text-[11px] text-muted-foreground">
          {props.snapshot().busy
            ? t("workspace.parts.session_rail.host_busy")
            : t("workspace.parts.session_rail.host_ready")}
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
  const diffSummary = () => {
    const count = props.event().files.length;
    const totals = diffTotals();
    if (count === 1) {
      return totals.binary
        ? t("workspace.parts.tool_block.diff_summary_one_binary", { count })
        : t("workspace.parts.tool_block.diff_summary_one", {
            count,
            added: totals.added,
            removed: totals.removed,
          });
    }
    return totals.binary
      ? t("workspace.parts.tool_block.diff_summary_many_binary", { count })
      : t("workspace.parts.tool_block.diff_summary_many", {
          count,
          added: totals.added,
          removed: totals.removed,
        });
  };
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
      accessibilityLabel={t("workspace.parts.tool_block.accessibility", {
        command:
          description() ||
          props.event().command ||
          t("workspace.parts.tool_block.command"),
      })}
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
            text={props.event().command || t("workspace.parts.tool_block.command_unavailable")}
          />
        </View>
      </If>
      <If when={description().length === 0}>
        <ToolCallCommand
          testID="tool-command"
          command={props.event().command || t("workspace.parts.tool_block.command_unavailable")}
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
            {diffSummary()}
          </Text>
          <Button
            label={t("workspace.parts.tool_block.open_patch")}
            variant="ghost"
            size="xs"
            accessibilityLabel={t("workspace.parts.tool_block.open_patch_file")}
            onPress={() => props.onOpenPatch(props.event())}
          />
          <Button
            label={
              diff().expanded
                ? t("workspace.parts.tool_block.hide_diff")
                : t("workspace.parts.tool_block.show_diff")
            }
            variant="outline"
            size="xs"
            accessibilityLabel={
              diff().expanded
                ? t("workspace.parts.tool_block.hide_diff_accessibility")
                : t("workspace.parts.tool_block.show_diff_accessibility")
            }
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
                accessibilityLabel={t("workspace.parts.tool_block.loading_diff")}
              />
              <Text class="font-mono text-[11px] text-muted-foreground">
                {t("workspace.parts.tool_block.loading_diff_label")}
              </Text>
            </View>
          </If>
          <If when={diff().loadError !== null}>
            <Alert
              title={t("workspace.parts.tool_block.diff_load_failed")}
              tone="danger"
              class="w-full"
            >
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
            <Text class="p-2 font-mono text-[11px] text-muted-foreground">
              {t("workspace.parts.tool_block.no_text_diff")}
            </Text>
          </If>
          <If when={diff().loaded && diff().text.length > 0}>
            <View class="flex w-full flex-row items-center gap-2">
              <Text
                testID="diff-full-state"
                class="min-w-0 flex-1 font-mono text-[11px] text-muted-foreground"
              >
                {diff().parseError !== null
                  ? t("workspace.parts.tool_block.diff_parse_error", {
                      bytes: diff().size,
                    })
                  : diff().tall
                    ? t("workspace.parts.tool_block.diff_view_expanded", {
                        bytes: diff().size,
                      })
                    : t("workspace.parts.tool_block.diff_loaded", {
                        bytes: diff().size,
                      })}
              </Text>
              <If when={diff().parseError === null}>
                <Button
                  label={
                    diff().tall
                      ? t("workspace.parts.tool_block.collapse_view")
                      : t("workspace.parts.tool_block.expand_view")
                  }
                  variant="outline"
                  size="xs"
                  accessibilityLabel={
                    diff().tall
                      ? t("workspace.parts.tool_block.collapse_diff_view")
                      : t("workspace.parts.tool_block.expand_diff_view")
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
                ? t("workspace.parts.tool_block.opened_patch_file")
                : t("workspace.parts.tool_block.open_patch_failed")}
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
            {view().openState === "opened"
              ? t("workspace.parts.tool_block.opened_output_file")
              : t("workspace.parts.tool_block.open_output_failed")}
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
}) {
  return (
    <View testID={props.last() ? "last-event" : undefined} class="w-full min-w-0">
      <If when={props.event().kind === "user"}>
        <View
          testID="user-message"
          class="flex w-full min-w-0 flex-col gap-1 border-l-2 border-primary py-1 pl-3"
        >
          <Text class="font-mono text-[11px] font-bold text-foreground">
            {t("workspace.parts.event.you")}
          </Text>
          <If when={props.event().images.length > 0}>
            <View
              testID="user-images"
              class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2"
            >
              {props.event().images.map((image) => (
                <Attachment
                  name={image.name}
                  meta={t("workspace.parts.event.attached_image_meta", {
                    meta: imageAttachmentMeta(image),
                  })}
                  glyph="IMG"
                  status="ready"
                  size="xs"
                  accessibilityLabel={t("workspace.parts.event.attached_image_accessibility", {
                    name: image.name,
                  })}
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
            <Text class="font-mono text-[11px] font-bold text-foreground">
              {t("workspace.parts.event.assistant")}
            </Text>
            <If when={props.event().streaming}>
              <View class="flex flex-row items-center gap-2">
                <Spinner
                  variant="matrix"
                  size="sm"
                  accessibilityLabel={t("workspace.parts.event.streaming_accessibility")}
                />
                <Badge
                  label={t("workspace.parts.event.streaming_badge")}
                  variant="outline"
                />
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
            {props.event().error
              ? t("workspace.parts.event.error")
              : t("workspace.parts.event.note")}
          </Text>
          <Text class="min-w-0 flex-1 font-mono text-xs text-muted-foreground">
            {localizeHostMessage(props.event().text)}
          </Text>
        </View>
      </If>
      <If when={props.event().kind === "cancelled"}>
        <View testID="cancelled-divider" class="flex w-full min-w-0 items-center py-2">
          <AsciiRule label={t("workspace.parts.event.turn_cancelled")} stretch />
        </View>
      </If>
    </View>
  );
}

export function Transcript(props: {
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
        error: chunk.error ?? t("workspace.parts.transcript.output_unavailable"),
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
          loadError: chunk.error ?? t("workspace.parts.transcript.diff_unavailable"),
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
          loadError: t("workspace.parts.transcript.diff_no_progress"),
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
            <Spinner
              variant="matrix"
              size="sm"
              accessibilityLabel={t("workspace.parts.transcript.loading")}
            />
            <Text class="font-mono text-xs text-muted-foreground">
              {t("workspace.empty.loading")}
            </Text>
          </EmptyHeader>
        </Empty>
      );
    }
    const project = props.snapshot().currentProject;
    const newChat = props.snapshot().activeId === null;
    const title = newChat
      ? project.cwd
        ? t("workspace.empty.new_chat", { project: project.name || project.cwd })
        : t("workspace.empty.add_project")
      : t("workspace.empty.no_messages");
    const description = newChat
      ? project.cwd
        ? t("workspace.empty.description.new_chat")
        : t("workspace.empty.description.add_project")
      : t("workspace.empty.description.continue");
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
        <Text class="font-mono text-xs font-bold text-muted-foreground">
          {t("workspace.parts.transcript.title")}
        </Text>
        <View class="flex-1" />
        <Text class="font-mono text-[11px] text-muted-foreground">
          {t("workspace.parts.transcript.events_count", { count: events().length })}
        </Text>
        <Text
          testID="follow-state"
          class="font-mono text-[11px] font-bold text-muted-foreground"
        >
          {following()
            ? t("workspace.parts.transcript.following")
            : t("workspace.parts.transcript.paused")}
        </Text>
        <If when={!following()}>
          <Button
            label={t("workspace.parts.transcript.latest")}
            variant="ghost"
            size="xs"
            accessibilityLabel={t("workspace.parts.transcript.scroll_to_latest")}
            onPress={scrollToEnd}
          />
        </If>
      </View>

      <If when={props.snapshot().error !== null || props.actionError() !== null}>
        <View class="flex w-full min-w-0 shrink-0 flex-col gap-2 px-3 pt-2">
          <If when={props.snapshot().error !== null}>
            <Alert
              title={t("workspace.parts.transcript.host_error")}
              tone="danger"
              class="w-full"
            >
              <Text class="font-mono text-xs text-foreground">
                {localizeHostMessage(props.snapshot().error)}
              </Text>
              <View class="flex w-full flex-row gap-2 pt-1">
                <Button
                  label={t("workspace.parts.transcript.retry")}
                  variant="outline"
                  size="xs"
                  onPress={props.onRefresh}
                />
              </View>
            </Alert>
          </If>
          <If when={props.actionError() !== null}>
            <Alert
              title={t("workspace.parts.transcript.action_failed")}
              tone="danger"
              class="w-full"
            >
              <Text testID="action-error" class="w-full font-mono text-[11px] text-foreground">
                {props.actionError() ?? ""}
              </Text>
              <View class="flex w-full flex-row gap-2 pt-1">
                <Button
                  label={t("workspace.parts.transcript.dismiss")}
                  variant="outline"
                  size="xs"
                  accessibilityLabel={t("workspace.parts.transcript.dismiss_action_error")}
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
          accessibilityLabel={t("workspace.parts.transcript.conversation")}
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
    finish(raw, t("workspace.parts.interaction_gate.approval_failed"));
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
    finish(raw, t("workspace.parts.interaction_gate.answer_failed"));
  };

  return (
    <View
      testID="interaction-gate"
      class="flex w-full min-w-0 shrink-0 flex-col gap-2 border-t border-border bg-background px-4 py-3"
    >
      <If when={pending() > 0}>
        <Text class="font-mono text-[11px] font-bold text-muted-foreground">
          {t("workspace.parts.interaction_gate.waiting", { count: pending() })}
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
      return t("workspace.parts.status.waiting");
    }
    if (props.snapshot().running) {
      return props.snapshot().cancelling
        ? t("workspace.parts.status.cancelling")
        : t("workspace.parts.status.running");
    }
    return localizedStatus(props.snapshot().status);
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
      ? t("workspace.parts.composer.new_chat")
      : t("workspace.parts.composer.session", {
          id: shortId(props.snapshot().activeId ?? ""),
        });
  const projectLabel = () => {
    const project = props.snapshot().currentProject;
    if (!project.cwd) {
      return t("workspace.parts.composer.no_project");
    }
    return t("workspace.parts.composer.project", {
      name: project.name || project.cwd,
      path: project.cwd,
    });
  };
  const canRetry = () =>
    props.snapshot().activeId !== null &&
    !props.snapshot().running &&
    props.snapshot().retryText !== null;
  const shortcuts = () => {
    const projectKeys = keymap.label("mod+1").replace(/1$/, "1..9");
    const params = {
      new: keymap.label("mod+n"),
      search: keymap.label("mod+f"),
      projects: projectKeys,
      enter: keymap.label("enter"),
      newline: keymap.label("shift+enter"),
      escape: keymap.label("escape"),
      settings: keymap.label("mod+,"),
    };
    return terminal
      ? t("workspace.parts.composer.shortcuts_terminal", params)
      : t("workspace.parts.composer.shortcuts_default", params);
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
          {t("workspace.parts.composer.context_bar", {
            session: sessionLabel(),
            project: projectLabel(),
          })}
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
              accessibilityLabel={t("workspace.parts.composer.pending_image_accessibility", {
                name: image.name,
              })}
            >
              <Button
                label={t("workspace.parts.composer.remove_image")}
                variant="ghost"
                size="xs"
                accessibilityLabel={t("workspace.parts.composer.remove_image_accessibility", {
                  name: image.name,
                })}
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
            ? t("workspace.parts.composer.placeholder.waiting")
            : t("workspace.parts.composer.placeholder.default")
        }
        submitLabel={t("workspace.parts.composer.send")}
        stopLabel={
          props.snapshot().cancelling
            ? t("workspace.parts.status.cancelling")
            : t("workspace.parts.composer.cancel")
        }
        running={props.snapshot().running}
        cancelling={props.snapshot().cancelling}
        disabled={composerDisabled()}
        hint=""
        accessibilityLabel={t("workspace.parts.composer.message_accessibility")}
        ref={(node) => props.onComposerRef(node)}
        trailing={
          <View class="flex flex-row items-center gap-2">
            <Button
              label={t("workspace.parts.composer.attach")}
              variant="outline"
              size="sm"
              icon="attachment"
              accessibilityLabel={t("workspace.parts.composer.attach_image")}
              disabled={
                composerDisabled() ||
                props.snapshot().running ||
                props.images().length >= 8
              }
              onPress={props.onAttach}
            />
            <If when={canRetry()}>
              <Button
                label={t("workspace.parts.composer.retry")}
                variant="outline"
                size="sm"
                accessibilityLabel={t("workspace.parts.composer.retry_accessibility")}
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


import { appInfo, Clipboard, effect, platform, Scroll, signal, Storage, Text, View } from "nsh";
import { t } from "nsh/i18n";
import {
  Badge,
  ContextMenu,
  ContextMenuItem,
  ContextMenuSeparator,
  Input,
  PixelIcon,
  Tooltip,
  TooltipContent,
} from "nsh-glyph";
import type { AppModel } from "./app-model";
import {
  MANUAL_UNREAD,
  isRunningSession,
  isSessionUnread,
  markSeen,
  seenValue,
  updatedSeconds,
} from "./seen";
import {
  formatTime,
  IconButton,
  MenuHeading,
  MenuRow,
  WithTooltip,
} from "./ui-kit";
import type {
  SearchHitRow,
  SearchResultsRow,
  SessionRow,
  Snapshot,
} from "./workspace-types";
import { parseJson } from "./workspace-state";
import { compactUi } from "./i18n";
import { prettyShortcut } from "./shortcuts";

function searchMatchProjects(snapshot: Snapshot, query: string) {
  const lower = query.toLowerCase();
  return snapshot.projects.filter(
    (project) =>
      project.exists &&
      (project.name.toLowerCase().includes(lower) ||
        project.cwd.toLowerCase().includes(lower)),
  );
}

function flattenProjectSessions(projects: Snapshot["projects"]): SessionRow[] {
  const seen = new Set<string>();
  const rows: SessionRow[] = [];
  for (const project of projects) {
    for (const session of project.sessions) {
      if (!seen.has(session.id)) {
        seen.add(session.id);
        rows.push(session);
      }
    }
  }
  return rows;
}

const SIDEBAR_FOLDS_KEY = "dotcode.sidebar.folds";

interface SidebarFolds {
  sections?: Record<string, boolean>;
  projects?: Record<string, boolean>;
  expanded?: Record<string, boolean>;
}

export function SidebarView(props: { model: AppModel }) {
  const model = props.model;
  const snapshot = () => model.state();
  const foldedProjects = signal<Record<string, boolean>>({});
  const expandedProjects = signal<Record<string, boolean>>({});
  const foldedSections = signal<Record<string, boolean>>({});
  const searchResults = signal<SearchResultsRow | null>(null);
  const searchPending = signal(false);

  Promise.resolve(Storage.getItem(SIDEBAR_FOLDS_KEY))
    .then((raw) => {
      if (!raw) {
        return;
      }
      const parsed = parseJson<SidebarFolds | null>(raw, null);
      if (!parsed) {
        return;
      }
      if (parsed.sections && typeof parsed.sections === "object") {
        foldedSections.set(parsed.sections);
      }
      if (parsed.projects && typeof parsed.projects === "object") {
        foldedProjects.set(parsed.projects);
      }
      if (parsed.expanded && typeof parsed.expanded === "object") {
        expandedProjects.set(parsed.expanded);
      }
    })
    .catch(() => {});

  const persistFolds = () => {
    Promise.resolve(
      Storage.setItem(
        SIDEBAR_FOLDS_KEY,
        JSON.stringify({
          sections: foldedSections(),
          projects: foldedProjects(),
          expanded: expandedProjects(),
        }),
      ),
    ).catch(() => {});
  };

  effect(() => {
    const query = model.sidebarFilter().trim();
    if (query.length === 0) {
      searchResults.set(null);
      searchPending.set(false);
      return;
    }
    searchPending.set(true);
    const timer = setTimeout(() => {
      const raw = model.client.searchSessions?.(query) ?? "";
      if (model.sidebarFilter().trim() !== query) {
        return;
      }
      searchResults.set(
        parseJson<SearchResultsRow | null>(raw, null),
      );
      searchPending.set(false);
    }, 160);
    return () => clearTimeout(timer);
  });

  const copyProjectPath = (path: string) => {
    Promise.resolve(Clipboard.writeText(path))
      .then((result) => {
        if (result === "failed") {
          model.toast(t("sidebar.copy_failed"), undefined, "danger");
        } else {
          model.toast(t("sidebar.path_copied"));
        }
      })
      .catch(() => model.toast(t("sidebar.copy_failed"), undefined, "danger"));
  };

  const shortcutHint = (id: string) => prettyShortcut(model.shortcut(id));
  const allSessions = () => {
    const seen = new Set<string>();
    const rows: SessionRow[] = [];
    for (const project of snapshot().projects) {
      for (const session of project.sessions) {
        if (!seen.has(session.id)) {
          seen.add(session.id);
          rows.push(session);
        }
      }
    }
    for (const session of snapshot().sessions) {
      if (!seen.has(session.id)) {
        seen.add(session.id);
        rows.push(session);
      }
    }
    for (const session of snapshot().attentionSessions ?? []) {
      if (!seen.has(session.id)) {
        seen.add(session.id);
        rows.push(session);
      }
    }
    return rows;
  };
  const runningCount = () =>
    allSessions().filter(isRunningSession).length;
  const unreadCount = () =>
    allSessions().filter(isSessionUnread).length;
  const filterActive = () =>
    model.sidebarFilterOpen() && model.sidebarFilter().trim().length > 0;

  let activeSeenKey = "";
  effect(() => {
    const active = snapshot().activeId;
    if (!active) {
      activeSeenKey = "";
      return;
    }
    const local = seenValue(active);
    if (local === MANUAL_UNREAD) {
      return;
    }
    const row = allSessions().find((session) => session.id === active);
    if (!row) {
      return;
    }
    const key = `${active}:${row.updatedAt}:${local ?? ""}`;
    if (key === activeSeenKey) {
      return;
    }
    activeSeenKey = key;
    const stamp = updatedSeconds(row.updatedAt);
    if (stamp > 0) {
      markSeen(active, stamp);
    } else if (local === undefined) {
      markSeen(active);
    }
  });

  const openSession = (session: SessionRow) => {
    const stamp = updatedSeconds(session.updatedAt);
    markSeen(session.id, stamp > 0 ? stamp : Date.now() / 1000);
    model.selectSession(session.id);
  };

  const sectionFolded = (name: string) => foldedSections()[name] === true;
  const toggleSection = (name: string) => {
    foldedSections.update((current) => ({
      ...current,
      [name]: !current[name],
    }));
    persistFolds();
  };
  const projectFolded = (cwd: string) =>
    foldedProjects()[cwd] === true;
  const toggleProject = (cwd: string) => {
    foldedProjects.update((current) => ({
      ...current,
      [cwd]: !current[cwd],
    }));
    persistFolds();
  };
  const projectExpanded = (cwd: string) =>
    expandedProjects()[cwd] === true;
  const toggleExpanded = (cwd: string) => {
    expandedProjects.update((current) => ({
      ...current,
      [cwd]: !current[cwd],
    }));
    persistFolds();
  };

  const renameWithPrompt = (session: SessionRow) => {
    model.prompt({
      title: t("sidebar.rename_title"),
      body: t("sidebar.rename_body"),
      value: session.title,
      placeholder: t("sidebar.session_title_placeholder"),
      confirmLabel: t("sidebar.rename_confirm"),
      onConfirm: (value) => {
        model.renameSession(session.id, value);
      },
    });
  };

  const projects = () => snapshot().projects;
  const conversations = () => snapshot().conversations ?? [];

  const orderedSessions = (projectSessions: SessionRow[]) => {
    const rank = (session: SessionRow) =>
      isRunningSession(session) ? 0 : isSessionUnread(session) ? 1 : 2;
    return [...projectSessions].sort(
      (left, right) =>
        rank(left) - rank(right) ||
        Number(Boolean(right.pinned)) - Number(Boolean(left.pinned)) ||
        right.updatedAt.localeCompare(left.updatedAt),
    );
  };

  const pinnedSessions = () => {
    const seen = new Set<string>();
    const rows: SessionRow[] = [];
    for (const project of [...projects(), { sessions: conversations() }]) {
      for (const session of project.sessions) {
        if (session.pinned && !seen.has(session.id)) {
          seen.add(session.id);
          rows.push(session);
        }
      }
    }
    return rows;
  };

  const projectForSession = (sessionId: string): string => {
    for (const project of projects()) {
      if (project.sessions.some((session) => session.id === sessionId)) {
        return project.name;
      }
    }
    return "";
  };

  type SidebarMenuAction = {
    label: string;
    icon: string;
    danger?: boolean;
    disabled?: boolean;
    dividerBefore?: boolean;
    onPress: () => void;
  };

  const contextMenuItems = (actions: SidebarMenuAction[]) =>
    actions.flatMap((action) => {
      const row = (
        <ContextMenuItem
          accessibilityLabel={action.label}
          destructive={action.danger === true}
          disabled={action.disabled === true}
          onSelect={action.onPress}
        >
          <PixelIcon name={action.icon} size="sm" tone="muted" />
          <Text class="min-w-0 flex-1 truncate font-mono text-body font-normal">{action.label}</Text>
        </ContextMenuItem>
      );
      return action.dividerBefore ? [<ContextMenuSeparator />, row] : [row];
    });

  const sessionActions = (session: SessionRow): SidebarMenuAction[] => {
    const running = isRunningSession(session);
    return [
      {
        label: t("sidebar.rename_title"),
        icon: "pencil",
        disabled: running,
        onPress: () => renameWithPrompt(session),
      },
      {
        label: session.pinned ? t("sidebar.unpin") : t("sidebar.pin_to_top"),
        icon: "bookmark",
        disabled: running,
        onPress: () => model.pinSession(session.id, !session.pinned),
      },
      {
        label: t("sidebar.delete"),
        icon: "trash",
        danger: true,
        disabled: running,
        dividerBefore: true,
        onPress: () => model.deleteSession(session.id),
      },
    ];
  };

  const projectActions = (
    project: Snapshot["projects"][number],
  ): SidebarMenuAction[] => {
    const actions: SidebarMenuAction[] = [];
    if (project.exists) {
      actions.push({
        label: t("sidebar.new_conversation_here"),
        icon: "plus-box",
        onPress: () => model.newChat(project.cwd),
      });
      if (!project.trusted) {
        actions.push({
          label: t("sidebar.trust_project"),
          icon: "check",
          onPress: () => model.trustProject(project.cwd),
        });
      }
    } else {
      actions.push({
        label: t("sidebar.refresh_path"),
        icon: "refresh",
        onPress: () => model.refresh(),
      });
    }
    actions.push(
      {
        label: t("sidebar.copy_path"),
        icon: "copy",
        onPress: () => copyProjectPath(project.cwd),
      },
      {
        label: snapshot().archivedView
          ? t("sidebar.hide_archived")
          : (project.archivedCount ?? 0) > 0
            ? t("sidebar.show_archived_count", { count: project.archivedCount ?? 0 })
            : t("sidebar.show_archived"),
        icon: "archive",
        onPress: () => {
          if (model.client.setArchivedView(!snapshot().archivedView)) {
            model.refresh();
          }
        },
      },
      {
        label: t("sidebar.remove_project"),
        icon: "close",
        danger: true,
        dividerBefore: true,
        onPress: () => model.removeProject(project.cwd),
      },
    );
    return actions;
  };

  const sessionRow = (session: SessionRow, meta: string | null) => {
    const current = snapshot().activeId === session.id;
    const running = isRunningSession(session);
    const unread = isSessionUnread(session);
    const row = (
      <View
        testID={`session-row-${session.id}`}
        class={`group flex w-full min-w-0 flex-row items-center gap-1 border-l-2 ${
          current
            ? "border-l-primary bg-secondary"
            : "border-l-transparent hover:bg-secondary"
        }`}
      >
        <View
          role="button"
          focusable
          accessibilityLabel={session.title || t("sidebar.untitled_session")}
          accessibilityState={{ selected: current }}
          onPress={() => openSession(session)}
          onKeyDown={(event) => {
            if (event.key === "Enter" || event.key === " ") {
              openSession(session);
            }
          }}
          class={`flex min-w-0 flex-1 cursor-pointer flex-row items-center gap-2 px-2 focus-visible:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring ${
            compactUi() ? "min-h-6 py-1" : "min-h-7 py-1"
          }`}
        >
          <View class="flex w-3 shrink-0 items-center justify-center">
            <If when={running}>
              <Text class="font-mono text-meta text-accent-foreground">●</Text>
            </If>
            <If when={!running && unread}>
              <Text class="font-mono text-meta text-accent-foreground">○</Text>
            </If>
            <If when={!running && !unread && session.pinned}>
              <PixelIcon name="bookmark" size="xs" tone="muted" />
            </If>
          </View>
          <Text
            testID={`session-title-${session.id}`}
            class={`min-w-0 flex-1 truncate font-mono text-meta ${
              current ? "font-bold text-foreground" : "text-foreground"
            }`}
          >
            {session.title || t("sidebar.no_title")}
          </Text>
          <If when={(meta ?? "").length > 0}>
            <Text class="max-w-9/20 shrink-0 truncate font-mono text-meta text-muted-foreground">
              {meta ?? ""}
            </Text>
          </If>
        </View>
        <View class="flex h-6 min-w-6 shrink-0 items-center justify-center">
          <View
            class={
              platform.idiom === "terminal"
                ? "flex"
                : "hidden group-hover:flex group-focus-within:flex"
            }
          >
            <IconButton
              icon="archive"
              terminalGlyph="▣"
              compact
              testID={`session-quick-archive-${session.id}`}
              disabled={isRunningSession(session)}
              label={
                session.archived
                  ? t("sidebar.unarchive_conversation")
                  : t("sidebar.archive_conversation")
              }
              tooltipPlacement="top"
              tooltipAlign="end"
              onPress={() => model.archiveSession(session.id, !session.archived)}
            />
          </View>
        </View>
      </View>
    );
    return (
      <ContextMenu
        class="w-full min-w-0"
        contentClass="min-w-58 p-0"
        trigger={row}
      >
        {contextMenuItems(sessionActions(session))}
      </ContextMenu>
    );
  };

  const renderProject = (project: Snapshot["projects"][number]) => {
    const open = !projectFolded(project.cwd);
    const sessions = orderedSessions(project.sessions);
    const limit = projectExpanded(project.cwd) ? sessions.length : 6;
    const shown = sessions.slice(0, limit);
    const more = sessions.length - shown.length;
    const here = snapshot().currentProject.cwd === project.cwd;
    const header = (
      <View
        testID={`project-row-${project.cwd}`}
        class={`group flex w-full min-w-0 flex-row items-center gap-1 ${
          here ? "text-foreground" : "text-muted-foreground"
        }`}
      >
        <View
          role="button"
          focusable
          accessibilityLabel={
            open
              ? t("sidebar.collapse_project", { name: project.name })
              : t("sidebar.expand_project", { name: project.name })
          }
          accessibilityState={{ expanded: open }}
          onPress={() => toggleProject(project.cwd)}
          onKeyDown={(event) => {
            if (event.key === "Enter" || event.key === " ") {
              toggleProject(project.cwd);
            }
          }}
          class="flex min-w-0 flex-1 cursor-pointer flex-row items-center gap-2 px-2 py-1 hover:bg-secondary focus-visible:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          <PixelIcon
            name={open ? "chevron-down" : "chevron-right"}
            size="xs"
            tone="muted"
          />
          <PixelIcon name="folder" size="xs" tone={here ? "primary" : "muted"} />
          <Text
            class={`min-w-0 flex-1 truncate font-mono text-meta ${
              here ? "font-bold text-foreground" : "text-foreground"
            }`}
          >
            {project.name}
          </Text>
          <If when={!project.exists}>
            <WithTooltip label={t("sidebar.missing_project_hint")}>
              <View testID={`project-missing-badge-${project.cwd}`}>
                <Badge label={t("sidebar.missing_project")} variant="destructive" />
              </View>
            </WithTooltip>
          </If>
        </View>
        <If when={project.exists}>
          <View class="flex h-6 min-w-6 shrink-0 items-center justify-center">
            <View
              class={
                platform.idiom === "terminal"
                  ? "flex"
                  : "hidden group-hover:flex group-focus-within:flex"
              }
            >
              <IconButton
                icon="plus"
                terminalGlyph="+"
                compact
                testID={`project-new-chat-${project.cwd}`}
                label={t("sidebar.new_conversation_in", { project: project.name })}
                tooltipPlacement="top"
                tooltipAlign="end"
                onPress={() => model.newChat(project.cwd)}
              />
            </View>
          </View>
        </If>
        <If when={!project.exists}>
          <View class="flex h-6 min-w-6 shrink-0 items-center justify-center">
            <View
              class={
                platform.idiom === "terminal"
                  ? "flex"
                  : "hidden group-hover:flex group-focus-within:flex"
              }
            >
              <IconButton
                icon="close"
                terminalGlyph="×"
                compact
                testID={`project-remove-${project.cwd}`}
                label={t("sidebar.remove_project")}
                tooltipPlacement="top"
                tooltipAlign="end"
                onPress={() => model.removeProject(project.cwd)}
              />
            </View>
          </View>
        </If>
      </View>
    );
    return (
      <View class="flex w-full min-w-0 flex-col">
        <ContextMenu
          class="w-full min-w-0"
          contentClass="min-w-58 p-0"
          trigger={header}
        >
          {contextMenuItems(projectActions(project))}
        </ContextMenu>
        <If when={open}>
          <View class="flex w-full min-w-0 flex-col">
            <If when={sessions.length === 0}>
              <View class="flex w-full min-w-0 flex-row items-center gap-1 py-1 pl-6 pr-2">
                <Text class="min-w-0 flex-1 font-mono text-meta text-muted-foreground">
                  {t(
                    project.exists
                      ? "sidebar.no_sessions"
                      : "sidebar.missing_project_empty",
                  )}
                </Text>
                <If when={project.exists}>
                  <View
                    testID={`project-empty-new-chat-${project.cwd}`}
                    role="button"
                    focusable
                    accessibilityLabel={t("sidebar.new_conversation_in", {
                      project: project.name,
                    })}
                    onPress={() => model.newChat(project.cwd)}
                    onKeyDown={(event) => {
                      if (event.key === "Enter" || event.key === " ") {
                        model.newChat(project.cwd);
                      }
                    }}
                    class="flex shrink-0 cursor-pointer flex-row items-center gap-1 p-1 hover:bg-secondary focus-visible:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                  >
                    <PixelIcon name="plus" size="xs" tone="muted" />
                    <Text class="font-mono text-meta text-foreground">
                      {t("sidebar.new_conversation")}
                    </Text>
                  </View>
                </If>
              </View>
            </If>
            {shown.map((session) =>
              sessionRow(
                session,
                session.archived
                  ? t("sidebar.archived_meta", { time: formatTime(session.updatedAt) })
                  : formatTime(session.updatedAt),
              ),
            )}
            <If when={more > 0}>
              <View
                role="button"
                focusable
                accessibilityLabel={t("sidebar.show_more_sessions", { count: more })}
                onPress={() => toggleExpanded(project.cwd)}
                class="cursor-pointer py-1 pl-6 pr-2 hover:bg-secondary"
              >
                <Text class="font-mono text-meta text-muted-foreground">
                  {t("sidebar.show_more", { count: more })}
                </Text>
              </View>
            </If>
          </View>
        </If>
      </View>
    );
  };

  const selectSearchHit = (hit: SearchHitRow) => {
    const targetArchived = hit.archived === true;
    if (targetArchived !== snapshot().archivedView) {
      if (model.client.setArchivedView(targetArchived)) {
        model.refresh();
      }
    }
    markSeen(hit.id);
    model.selectSession(hit.id);
  };

  const filterMatches = (resultOverride?: SearchResultsRow | null) => {
    const query = model.sidebarFilter().trim().toLowerCase();
    const result = resultOverride ?? searchResults();
    const matchedProjects = searchMatchProjects(snapshot(), query);
    const hitRows = result?.hits ?? [];
    const localSessions = [
      ...flattenProjectSessions(projects()),
      ...conversations(),
    ]
      .filter((session, index, rows) => rows.findIndex((row) => row.id === session.id) === index)
      .filter((session) =>
        `${session.title} ${session.model} ${session.cwd} ${session.branch}`
          .toLowerCase()
          .includes(query),
      );
    const hitIds = new Set(hitRows.map((hit) => hit.id));
    const localOnly = localSessions.filter((session) => !hitIds.has(session.id));
    return { matchedProjects, hitRows, localOnly };
  };

  const closeFilter = () => {
    model.sidebarFilterOpen.set(false);
    model.sidebarFilter.set("");
  };

  const chooseFirstFilterResult = () => {
    const query = model.sidebarFilter().trim();
    if (!query) {
      closeFilter();
      return;
    }
    const raw = model.client.searchSessions?.(query) ?? "";
    const live = raw ? parseJson<SearchResultsRow | null>(raw, null) : null;
    if (live) {
      searchResults.set(live);
    }
    const { matchedProjects, hitRows, localOnly } = filterMatches(live);
    if (matchedProjects.length > 0) {
      const project = matchedProjects[0];
      closeFilter();
      model.newChat(project.cwd);
      return;
    }
    if (hitRows.length > 0) {
      closeFilter();
      selectSearchHit(hitRows[0]);
      return;
    }
    if (localOnly.length > 0) {
      const session = localOnly[0];
      closeFilter();
      openSession(session);
    }
  };

  const renderFilter = () => {
    const result = searchResults();
    const { matchedProjects, hitRows, localOnly } = filterMatches();
    return (
      <View class="flex w-full min-w-0 flex-col gap-2 py-1">
        <MenuHeading text={t("sidebar.filter_projects_heading")} />
        <If when={matchedProjects.length === 0}>
          <Text class="px-3 font-mono text-meta text-muted-foreground">
            {t("sidebar.no_project_matches")}
          </Text>
        </If>
        {matchedProjects.map((project) => (
          <View
            role="button"
            focusable
            accessibilityLabel={t("sidebar.open_project", { project: project.name })}
            onPress={() => model.newChat(project.cwd)}
            class="flex w-full min-w-0 flex-row items-center gap-2 px-3 py-2 hover:bg-secondary"
          >
            <PixelIcon name="folder" size="xs" tone="muted" />
            <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
              {project.name}
            </Text>
            <Text class="shrink-0 font-mono text-meta text-muted-foreground">
              {t(
                project.sessions.length === 1
                  ? "sidebar.project_session_count_one"
                  : "sidebar.project_session_count_many",
                { count: project.sessions.length },
              )}
            </Text>
          </View>
        ))}
        <MenuHeading text={t("sidebar.filter_sessions_heading")} />
        {hitRows.map((hit) => (
          <View
            role="button"
            focusable
            accessibilityLabel={hit.title || t("sidebar.untitled_session")}
            onPress={() => selectSearchHit(hit)}
            class="flex w-full min-w-0 cursor-pointer flex-row items-center gap-2 px-3 py-2 hover:bg-secondary"
          >
            <PixelIcon name="search" size="xs" tone="muted" />
            <View class="flex min-w-0 flex-1 flex-col gap-1">
              <Text class="min-w-0 truncate font-mono text-meta text-foreground">
                {hit.title || t("sidebar.no_title")}
              </Text>
              <Text class="min-w-0 truncate font-mono text-meta text-muted-foreground">
                {hit.line ? hit.line : hit.project}
              </Text>
            </View>
            <Text class="shrink-0 font-mono text-meta text-muted-foreground">
              {hit.project}
            </Text>
          </View>
        ))}
        {localOnly.map((session) =>
          sessionRow(
            session,
            projectForSession(session.id) || formatTime(session.updatedAt),
          ),
        )}
        <If when={hitRows.length === 0 && localOnly.length === 0 && matchedProjects.length === 0}>
          <Text class="px-3 py-2 font-mono text-meta text-muted-foreground">
            {searchPending() ? t("sidebar.searching") : t("sidebar.no_session_matches")}
          </Text>
        </If>
        <If when={(result?.hits.length ?? 0) === 0 && localOnly.length === 0 && matchedProjects.length > 0}>
          <Text class="px-3 py-1 font-mono text-meta text-muted-foreground">
            {searchPending() ? t("sidebar.searching") : t("sidebar.no_session_matches")}
          </Text>
        </If>
      </View>
    );
  };

  const pinned = () => pinnedSessions();

  const serviceName = () => {
    const current = snapshot();
    if (!current.connection) {
      return t("sidebar.no_model");
    }
    const profile = current.profiles.find((item) => item.name === current.connection);
    return profile?.label ?? current.connection;
  };

  const usageTooltip = () => {
    const limit = snapshot().usageLimit;
    const parts: string[] = [];
    if (limit.remainingLabel) {
      parts.push(t("sidebar.usage_remaining", { value: limit.remainingLabel }));
    } else if (limit.remainingUsd !== null) {
      parts.push(t("sidebar.usage_remaining", { value: `$${limit.remainingUsd.toFixed(2)}` }));
    } else if (limit.remainingPercent !== null) {
      parts.push(
        t("sidebar.usage_remaining", { value: `${Math.round(limit.remainingPercent)}%` }),
      );
    }
    if (limit.limitUsd !== null) {
      parts.push(t("sidebar.usage_limit", { value: `$${limit.limitUsd.toFixed(2)}` }));
    }
    if (limit.resetAt) {
      parts.push(t("sidebar.usage_resets", { time: limit.resetAt }));
    }
    if (parts.length > 0) {
      return parts.join(" · ");
    }
    return limit.available ? limit.message : null;
  };

  const serviceRow = () => {
    const percent = snapshot().usageLimit.remainingPercent;
    const tip = usageTooltip();
    const row = (
      <View
        role="button"
        focusable
        accessibilityLabel={serviceName()}
        onPress={() => model.openSettings("usage")}
        onKeyDown={(event) => {
          if (event.key === "Enter" || event.key === " ") {
            model.openSettings("usage");
          }
        }}
        class={`flex w-full min-w-0 cursor-pointer flex-row items-center gap-2 px-3 hover:bg-secondary ${
          compactUi() ? "min-h-7 py-1" : "min-h-8 py-2"
        }`}
      >
        <PixelIcon name="globe" size="sm" tone="muted" />
        <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
          {serviceName()}
        </Text>
        <If when={percent !== null && percent !== undefined}>
          <Badge label={`${Math.round(percent ?? 0)}%`} variant="secondary" />
        </If>
      </View>
    );
    if (!tip) {
      return row;
    }
    return (
      <Tooltip placement="top" align="end" trigger={row}>
        <TooltipContent text={tip} />
      </Tooltip>
    );
  };

  return (
    <View
      testID="sidebar"
      class="flex h-full min-w-0 w-full flex-col bg-card"
    >
      <View class="flex w-full shrink-0 flex-row items-center justify-between px-2 pb-2 pt-3">
        <Text class="pl-2 font-mono text-body font-bold tracking-caps text-foreground">
          DOT CODE
        </Text>
        <IconButton
          icon="layout"
          terminalGlyph={`[${t("sidebar.hide")}]`}
          label={t("sidebar.hide_sidebar_shortcut", { shortcut: shortcutHint("sidebar") })}
          tooltipPlacement="bottom"
          tooltipAlign="end"
          onPress={() => model.setSidebarHidden(true)}
        />
      </View>
      <View class={`flex w-full shrink-0 flex-col gap-1 px-2 ${compactUi() ? "pb-1" : ""}`}>
        <MenuRow
          label={t("sidebar.new_conversation")}
          icon="plus-box"
          hint={shortcutHint("new")}
          onPress={() => model.newChat()}
        />
        <MenuRow
          label={t("sidebar.search")}
          icon="search"
          hint={shortcutHint("switcher")}
          onPress={() => model.paletteOpen.set(true)}
        />
        <View
          role="button"
          focusable
          accessibilityLabel={t("sidebar.activity_a11y")}
          accessibilityState={{ selected: model.drawer() === "activity" }}
          onPress={() => model.openDrawer("activity")}
          onKeyDown={(event) => {
            if (event.key === "Enter" || event.key === " ") {
              model.openDrawer("activity");
            }
          }}
          class={`flex w-full min-w-0 cursor-pointer flex-row items-center gap-2 border-l-2 px-3 hover:bg-secondary focus-visible:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring ${
            model.drawer() === "activity"
              ? "border-l-primary bg-secondary"
              : "border-l-transparent"
          } ${compactUi() ? "min-h-7 py-1" : "min-h-8 py-2"}`}
        >
          <PixelIcon name="inbox" size="sm" tone="muted" />
          <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
            {t("sidebar.activity")}
          </Text>
          <If when={runningCount() > 0}>
            <Badge label={`${runningCount()}`} variant="accent" />
          </If>
          <If when={unreadCount() > 0}>
            <Badge label={`${unreadCount()}`} variant="secondary" />
          </If>
        </View>
      </View>

      <If when={model.sidebarFilterOpen()}>
        <View class="flex w-full shrink-0 flex-row items-center gap-1 px-2 pb-1 pt-2">
          <Input
            value={model.sidebarFilter()}
            placeholder={t("sidebar.search_sessions")}
            accessibilityLabel={t("sidebar.search_sessions")}
            autoFocus
            autoCorrect={false}
            class="h-8 min-w-0 flex-1"
            onChange={(event) => model.sidebarFilter.set(event.value)}
            onKeyPress={(event) => {
              if (event.key === "Escape") {
                closeFilter();
              } else if (event.key === "Enter") {
                chooseFirstFilterResult();
              }
            }}
          />
          <IconButton
            icon="close"
            terminalGlyph="×"
            label={t("sidebar.close_search")}
            tooltipPlacement="bottom"
            tooltipAlign="end"
            onPress={closeFilter}
          />
        </View>
      </If>

      <Scroll class="min-h-0 flex-1">
        <View class="flex w-full min-w-0 flex-col gap-1 px-2 pb-3">
          <If when={filterActive()}>{renderFilter()}</If>
          <If when={!filterActive()}>
            <If when={pinned().length > 0}>
              <View class="flex w-full min-w-0 flex-col">
                <View
                  role="button"
                  focusable
                  accessibilityLabel={t("sidebar.pinned")}
                  accessibilityState={{ expanded: !sectionFolded("pinned") }}
                  onPress={() => toggleSection("pinned")}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" || event.key === " ") {
                      toggleSection("pinned");
                    }
                  }}
                  class="flex w-full min-w-0 cursor-pointer flex-row items-center gap-1 px-2 py-1 hover:bg-secondary focus-visible:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                >
                  <PixelIcon
                    name={sectionFolded("pinned") ? "chevron-right" : "chevron-down"}
                    size="xs"
                    tone="muted"
                  />
                  <PixelIcon name="bookmark" size="xs" tone="muted" />
                  <Text class="font-mono text-meta font-bold text-muted-foreground">
                    {t("sidebar.pinned")}
                  </Text>
                </View>
                <If when={!sectionFolded("pinned")}>
                  {pinned().map((session) =>
                    sessionRow(
                      session,
                      projectForSession(session.id) || formatTime(session.updatedAt),
                    ),
                  )}
                </If>
              </View>
            </If>

            <View class="flex w-full min-w-0 flex-col">
              <View
                testID="section-conversations"
                class="group flex w-full min-w-0 flex-row items-center px-2 py-1"
              >
                <View
                  role="button"
                  focusable
                  accessibilityLabel={t("sidebar.conversations")}
                  accessibilityState={{ expanded: !sectionFolded("conversations") }}
                  onPress={() => toggleSection("conversations")}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" || event.key === " ") {
                      toggleSection("conversations");
                    }
                  }}
                  class="flex min-w-0 flex-1 cursor-pointer flex-row items-center gap-1 hover:bg-secondary focus-visible:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                >
                  <PixelIcon
                    name={sectionFolded("conversations") ? "chevron-right" : "chevron-down"}
                    size="xs"
                    tone="muted"
                  />
                  <PixelIcon name="inbox" size="xs" tone="muted" />
                  <Text class="font-mono text-meta font-bold text-muted-foreground">
                    {t("sidebar.conversations")}
                  </Text>
                </View>
                <View class="flex h-8 w-8 shrink-0 items-center justify-center">
                  <View
                    class={
                      platform.idiom === "terminal"
                        ? "flex"
                        : "hidden group-hover:flex group-focus-within:flex"
                    }
                  >
                    <IconButton
                      icon="plus"
                      terminalGlyph="+"
                      label={t("sidebar.new_conversation_no_project")}
                      tooltipPlacement="top"
                      tooltipAlign="end"
                      onPress={() => model.newChat()}
                    />
                  </View>
                </View>
              </View>
              <If when={!sectionFolded("conversations")}>
                <If when={conversations().length === 0}>
                  <Text class="py-1 pl-6 pr-2 font-mono text-meta text-muted-foreground">
                    {t("sidebar.no_conversations")}
                  </Text>
                </If>
                {orderedSessions(conversations()).map((session) =>
                  sessionRow(
                    session,
                    session.archived
                      ? t("sidebar.archived_meta", { time: formatTime(session.updatedAt) })
                      : formatTime(session.updatedAt),
                  ),
                )}
              </If>
            </View>

            <View class="flex w-full min-w-0 flex-col">
              <View
                testID="section-projects"
                class="group flex w-full min-w-0 flex-row items-center px-2 py-1"
              >
                <View
                  role="button"
                  focusable
                  accessibilityLabel={t("sidebar.projects")}
                  accessibilityState={{ expanded: !sectionFolded("projects") }}
                  onPress={() => toggleSection("projects")}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" || event.key === " ") {
                      toggleSection("projects");
                    }
                  }}
                  class="flex min-w-0 flex-1 cursor-pointer flex-row items-center gap-1 hover:bg-secondary focus-visible:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                >
                  <PixelIcon
                    name={sectionFolded("projects") ? "chevron-right" : "chevron-down"}
                    size="xs"
                    tone="muted"
                  />
                  <PixelIcon name="folder" size="xs" tone="muted" />
                  <Text class="font-mono text-meta font-bold text-muted-foreground">
                    {t("sidebar.projects")}
                  </Text>
                </View>
                <View class="flex h-8 w-8 shrink-0 items-center justify-center">
                  <View
                    class={
                      platform.idiom === "terminal"
                        ? "flex"
                        : "hidden group-hover:flex group-focus-within:flex"
                    }
                  >
                    <IconButton
                      icon="plus"
                      terminalGlyph="+"
                      label={t("sidebar.add_project")}
                      tooltipPlacement="top"
                      tooltipAlign="start"
                      onPress={() => {
                        if (platform.idiom === "terminal") {
                          model.prompt({
                            title: t("sidebar.add_project_title"),
                            body: t("sidebar.add_project_body"),
                            placeholder: t("sidebar.add_project_placeholder"),
                            confirmLabel: t("sidebar.add_project"),
                            onConfirm: (value) => {
                              void model.addProject(value);
                            },
                          });
                        } else {
                          void model.addProject();
                        }
                      }}
                    />
                  </View>
                </View>
              </View>
              <If when={!sectionFolded("projects")}>
                <If when={projects().length === 0}>
                  <Text class="py-1 pl-6 pr-2 font-mono text-meta text-muted-foreground">
                    {t("sidebar.no_projects")}
                  </Text>
                </If>
                {projects().map((project) => renderProject(project))}
              </If>
            </View>
          </If>
        </View>
      </Scroll>

      <View class="flex w-full shrink-0 flex-col gap-1 border-t border-border p-2">
        <MenuRow
          label={t("sidebar.settings")}
          icon="settings-2"
          hint={shortcutHint("settings")}
          onPress={() => model.openSettings()}
        />
        {serviceRow()}
        <Text class="px-3 pt-1 font-mono text-meta text-muted-foreground">
          {`v${appInfo().version ?? "1.0.0"}`}
        </Text>
      </View>
    </View>
  );
}

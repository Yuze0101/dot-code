import { appInfo, Clipboard, effect, platform, Scroll, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import {
  Badge,
  Input,
  PixelIcon,
  Popover,
  PopoverContent,
  PopoverTrigger,
  Tooltip,
  TooltipContent,
} from "nsh-glyph";
import type { AppModel } from "./app-model";
import { exportSessionFile } from "./header";
import {
  MANUAL_UNREAD,
  isRunningSession,
  isSessionUnread,
  markManualUnread,
  markSeen,
  seenValue,
  updatedSeconds,
} from "./seen";
import {
  Divider,
  formatTime,
  IconButton,
  MenuHeading,
  MenuPanel,
  MenuRow,
  WithTooltip,
} from "./ui-kit";
import type {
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

export function SidebarView(props: { model: AppModel }) {
  const model = props.model;
  const snapshot = () => model.state();
  const menuKey = signal<string | null>(null);
  const foldedProjects = signal<Record<string, boolean>>({});
  const expandedProjects = signal<Record<string, boolean>>({});
  const foldedSections = signal<Record<string, boolean>>({});
  const searchResults = signal<SearchResultsRow | null>(null);
  const searchPending = signal(false);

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
  };
  const projectFolded = (cwd: string) =>
    foldedProjects()[cwd] === true;
  const toggleProject = (cwd: string) => {
    foldedProjects.update((current) => ({
      ...current,
      [cwd]: !current[cwd],
    }));
  };
  const projectExpanded = (cwd: string) =>
    expandedProjects()[cwd] === true;
  const toggleExpanded = (cwd: string) => {
    expandedProjects.update((current) => ({
      ...current,
      [cwd]: !current[cwd],
    }));
  };

  const closeMenu = () => menuKey.set(null);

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

  const startFilter = () => {
    model.sidebarFilterOpen.set(true);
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

  const menuContent = (session: SessionRow) => {
    const key = `session:${session.id}`;
    return (
      <PopoverContent contentClass="min-w-[230px] p-0">
        <MenuPanel>
          <MenuRow
            label={t("sidebar.rename_title")}
            icon="pencil"
            onPress={() => {
              closeMenu();
              renameWithPrompt(session);
            }}
          />
          <MenuRow
            label={session.pinned ? t("sidebar.unpin") : t("sidebar.pin_to_top")}
            icon="bookmark"
            onPress={() => {
              closeMenu();
              model.pinSession(session.id, !session.pinned);
            }}
          />
          <If when={!session.archived && !isRunningSession(session) && !isSessionUnread(session)}>
            <MenuRow
              label={t("sidebar.mark_unread")}
              icon="inbox"
              onPress={() => {
                closeMenu();
                markManualUnread(session.id);
              }}
            />
          </If>
          <MenuRow
            label={session.archived ? t("sidebar.unarchive") : t("sidebar.archive")}
            icon="archive"
            onPress={() => {
              closeMenu();
              model.archiveSession(session.id, !session.archived);
            }}
          />
          <MenuRow
            label={t("sidebar.export_markdown")}
            icon="download"
            onPress={() => {
              closeMenu();
              void exportSessionFile(model, "md", session.id);
            }}
          />
          <MenuRow
            label={t("sidebar.export_web_page")}
            icon="download"
            onPress={() => {
              closeMenu();
              void exportSessionFile(model, "html", session.id);
            }}
          />
          <Divider />
          <MenuRow
            label={t("sidebar.delete")}
            icon="trash"
            danger
            onPress={() => {
              closeMenu();
              model.deleteSession(session.id);
            }}
          />
        </MenuPanel>
      </PopoverContent>
    );
  };

  const sessionRow = (
    session: SessionRow,
    meta: string | null,
    keyPrefix = "",
  ) => {
    const key = `${keyPrefix}session:${session.id}`;
    const current = snapshot().activeId === session.id;
    const running = isRunningSession(session);
    const unread = isSessionUnread(session);
    const menuLabel = session.title
      ? t("sidebar.session_menu_named", { title: session.title })
      : t("sidebar.session_menu_this");
    return (
      <View
        testID={`session-row-${session.id}`}
        class={`flex w-full min-w-0 flex-row items-center gap-0.5 rounded-none border-l-2 ${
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
          class={`flex min-w-0 flex-1 cursor-pointer flex-row items-center gap-2 px-2 focus-visible:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary ${
            compactUi() ? "py-1" : "py-1.5"
          }`}
        >
          <View class="flex w-4 shrink-0 items-center justify-center">
            <If when={running}>
              <Text class="font-mono text-[11px] text-primary">●</Text>
            </If>
            <If when={!running && unread}>
              <Text class="font-mono text-[11px] text-primary">○</Text>
            </If>
            <If when={!running && !unread && session.pinned}>
              <PixelIcon name="bookmark" size="xs" tone="muted" />
            </If>
          </View>
          <Text
            class={`min-w-0 flex-1 truncate font-mono text-xs ${
              current ? "font-bold text-foreground" : "text-foreground"
            }`}
          >
            {session.title || t("sidebar.no_title")}
          </Text>
          <If when={(meta ?? "").length > 0}>
            <Text class="max-w-[40%] shrink-0 truncate font-mono text-[11px] text-muted-foreground">
              {meta ?? ""}
            </Text>
          </If>
        </View>
        <Popover
          placement="bottom"
          align="end"
          open={menuKey() === key}
          onOpenChange={({ open }) => menuKey.set(open ? key : null)}
        >
          <WithTooltip
            label={menuLabel}
            placement="top"
            align="end"
          >
            <PopoverTrigger
              label={null}
              accessibilityLabel={menuLabel}
              class="flex h-7 w-7 shrink-0 items-center justify-center hover:bg-secondary"
            >
              <If when={platform.idiom === "terminal"}>
                <Text class="font-mono text-[11px] text-muted-foreground">⋯</Text>
              </If>
              <If when={platform.idiom !== "terminal"}>
                <PixelIcon name="more-horizontal" size="xs" tone="muted" />
              </If>
            </PopoverTrigger>
          </WithTooltip>
          {menuContent(session)}
        </Popover>
      </View>
    );
  };

  const projectMenuKey = (cwd: string) => `project:${cwd}`;
  const projectMenu = (project: Snapshot["projects"][number]) => (
    <PopoverContent contentClass="min-w-[220px] p-0">
      <MenuPanel>
        <If when={project.exists}>
          <MenuRow
            label={t("sidebar.new_conversation_here")}
            icon="plus-box"
            onPress={() => {
              closeMenu();
              model.newChat(project.cwd);
            }}
          />
        </If>
        <MenuRow
          label={t("sidebar.copy_path")}
          icon="copy"
          onPress={() => {
            closeMenu();
            copyProjectPath(project.cwd);
          }}
        />
        <MenuRow
          label={
            snapshot().archivedView
              ? t("sidebar.hide_archived")
              : t("sidebar.show_archived")
          }
          icon="archive"
          selected={snapshot().archivedView}
          onPress={() => {
            closeMenu();
            if (model.client.setArchivedView(!snapshot().archivedView)) {
              model.refresh();
            }
          }}
        />
        <Divider />
        <MenuRow
          label={t("sidebar.remove_project")}
          icon="close"
          danger
          onPress={() => {
            closeMenu();
            model.removeProject(project.cwd);
          }}
        />
      </MenuPanel>
    </PopoverContent>
  );

  const renderProject = (project: Snapshot["projects"][number]) => {
    const open = !projectFolded(project.cwd);
    const sessions = orderedSessions(project.sessions);
    const limit = projectExpanded(project.cwd) ? sessions.length : 6;
    const shown = sessions.slice(0, limit);
    const more = sessions.length - shown.length;
    const here = snapshot().currentProject.cwd === project.cwd;
    const key = projectMenuKey(project.cwd);
    return (
      <View testID={`project-row-${project.cwd}`} class="flex w-full min-w-0 flex-col">
        <View
          class={`flex w-full min-w-0 flex-row items-center gap-0.5 ${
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
            class="flex min-w-0 flex-1 cursor-pointer flex-row items-center gap-1.5 px-2 py-1 hover:bg-secondary focus-visible:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary"
          >
            <PixelIcon
              name={open ? "chevron-down" : "chevron-right"}
              size="xs"
              tone="muted"
            />
            <Text
              class={`min-w-0 flex-1 truncate font-mono text-xs ${
                here ? "font-bold text-foreground" : "text-foreground"
              }`}
            >
              {project.name}
            </Text>
            <If when={!project.exists}>
              <Badge label={t("sidebar.missing")} variant="destructive" />
            </If>
          </View>
          <If when={project.exists}>
            <IconButton
              icon="plus"
              terminalGlyph="+"
              label={t("sidebar.new_conversation_in", { project: project.name })}
              tooltipPlacement="top"
              tooltipAlign="end"
              onPress={() => model.newChat(project.cwd)}
            />
          </If>
          <Popover
            placement="bottom"
            align="end"
            open={menuKey() === key}
            onOpenChange={({ open: next }) => menuKey.set(next ? key : null)}
          >
            <WithTooltip
              label={t("sidebar.project_menu", { project: project.name })}
              placement="top"
              align="end"
            >
              <PopoverTrigger
                label={null}
                accessibilityLabel={t("sidebar.project_menu", { project: project.name })}
                class="flex h-7 w-7 shrink-0 items-center justify-center hover:bg-secondary"
              >
                <If when={platform.idiom === "terminal"}>
                  <Text class="font-mono text-[11px] text-muted-foreground">⋯</Text>
                </If>
                <If when={platform.idiom !== "terminal"}>
                  <PixelIcon name="more-horizontal" size="xs" tone="muted" />
                </If>
              </PopoverTrigger>
            </WithTooltip>
            {projectMenu(project)}
          </Popover>
        </View>
        <If when={open}>
          <View class="flex w-full min-w-0 flex-col pl-4">
            <If when={sessions.length === 0}>
              <Text class="px-2 py-1 font-mono text-[11px] text-muted-foreground">
                {t("sidebar.no_sessions")}
              </Text>
            </If>
            {shown.map((session) =>
              sessionRow(
                session,
                session.archived
                  ? t("sidebar.archived_meta", { time: formatTime(session.updatedAt) })
                  : formatTime(session.updatedAt),
                `${project.cwd}:`,
              ),
            )}
            <If when={more > 0}>
              <View
                role="button"
                focusable
                accessibilityLabel={t("sidebar.show_more_sessions", { count: more })}
                onPress={() => toggleExpanded(project.cwd)}
                class="cursor-pointer px-2 py-1 hover:bg-secondary"
              >
                <Text class="font-mono text-[11px] text-muted-foreground">
                  {t("sidebar.show_more", { count: more })}
                </Text>
              </View>
            </If>
          </View>
        </If>
      </View>
    );
  };

  const renderFilter = () => {
    const query = model.sidebarFilter().trim().toLowerCase();
    const result = searchResults();
    const matchedProjects = searchMatchProjects(snapshot(), query);
    const hitRows = result?.hits ?? [];
    const localSessions = [...flattenProjectSessions(projects()), ...conversations()].filter(
      (session, index, rows) => rows.findIndex((row) => row.id === session.id) === index,
    ).filter((session) =>
      `${session.title} ${session.model} ${session.cwd} ${session.branch}`
        .toLowerCase()
        .includes(query),
    );
    const hitIds = new Set(hitRows.map((hit) => hit.id));
    const localOnly = localSessions.filter((session) => !hitIds.has(session.id));
    return (
      <View class="flex w-full min-w-0 flex-col gap-2 py-1">
        <MenuHeading text={t("sidebar.filter_projects_heading")} />
        <If when={matchedProjects.length === 0}>
          <Text class="px-2.5 font-mono text-[11px] text-muted-foreground">
            {t("sidebar.no_project_matches")}
          </Text>
        </If>
        {matchedProjects.map((project) => (
          <View
            role="button"
            focusable
            accessibilityLabel={t("sidebar.open_project", { project: project.name })}
            onPress={() => model.newChat(project.cwd)}
            class="flex w-full min-w-0 flex-row items-center gap-1.5 px-2.5 py-1.5 hover:bg-secondary"
          >
            <PixelIcon name="chevron-right" size="xs" tone="muted" />
            <Text class="min-w-0 flex-1 truncate font-mono text-xs text-foreground">
              {project.name}
            </Text>
            <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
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
            onPress={() => {
              markSeen(hit.id);
              model.selectSession(hit.id);
            }}
            class="flex w-full min-w-0 cursor-pointer flex-row items-center gap-2 px-2.5 py-1.5 hover:bg-secondary"
          >
            <View class="flex min-w-0 flex-1 flex-col gap-0.5">
              <Text class="min-w-0 truncate font-mono text-xs text-foreground">
                {hit.title || t("sidebar.no_title")}
              </Text>
              <Text class="min-w-0 truncate font-mono text-[11px] text-muted-foreground">
                {hit.line ? hit.line : hit.project}
              </Text>
            </View>
            <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
              {hit.project}
            </Text>
          </View>
        ))}
        {localOnly.map((session) =>
          sessionRow(
            session,
            projectForSession(session.id) || formatTime(session.updatedAt),
            "filter:",
          ),
        )}
        <If when={hitRows.length === 0 && localOnly.length === 0 && matchedProjects.length === 0}>
          <Text class="px-2.5 py-2 font-mono text-[11px] text-muted-foreground">
            {searchPending() ? t("sidebar.searching") : t("sidebar.no_session_matches")}
          </Text>
        </If>
        <If when={(result?.hits.length ?? 0) === 0 && localOnly.length === 0 && matchedProjects.length > 0}>
          <Text class="px-2.5 py-1 font-mono text-[11px] text-muted-foreground">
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
        class={`flex w-full min-w-0 cursor-pointer flex-row items-center gap-2 px-2.5 hover:bg-secondary ${
          compactUi() ? "min-h-7 py-1" : "min-h-8 py-1.5"
        }`}
      >
        <PixelIcon name="globe" size="sm" tone="muted" />
        <Text class="min-w-0 flex-1 truncate font-mono text-xs text-foreground">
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
        <Text class="pl-1.5 font-mono text-sm font-bold tracking-[0.18em] text-foreground">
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
      <View class={`flex w-full shrink-0 flex-col gap-0.5 px-2 ${compactUi() ? "pb-0.5" : ""}`}>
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
          class={`flex w-full min-w-0 cursor-pointer flex-row items-center gap-2 border-l-2 px-2.5 hover:bg-secondary focus-visible:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary ${
            model.drawer() === "activity"
              ? "border-l-primary bg-secondary"
              : "border-l-transparent"
          } ${compactUi() ? "min-h-7 py-1" : "min-h-8 py-1.5"}`}
        >
          <PixelIcon name="inbox" size="sm" tone="muted" />
          <Text class="min-w-0 flex-1 truncate font-mono text-xs text-foreground">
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
                model.sidebarFilterOpen.set(false);
                model.sidebarFilter.set("");
              } else if (event.key === "Enter") {
                const first = snapshot().sessions.find((session) =>
                  session.title.toLowerCase().includes(model.sidebarFilter().trim().toLowerCase()),
                );
                if (first) {
                  model.selectSession(first.id);
                }
              }
            }}
          />
          <IconButton
            icon="close"
            terminalGlyph="×"
            label={t("sidebar.close_search")}
            tooltipPlacement="bottom"
            tooltipAlign="end"
            onPress={() => {
              model.sidebarFilterOpen.set(false);
              model.sidebarFilter.set("");
            }}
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
                  class="flex w-full min-w-0 cursor-pointer flex-row items-center gap-1 px-2 py-1 hover:bg-secondary focus-visible:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary"
                >
                  <PixelIcon
                    name={sectionFolded("pinned") ? "chevron-right" : "chevron-down"}
                    size="xs"
                    tone="muted"
                  />
                  <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                    {t("sidebar.pinned")}
                  </Text>
                </View>
                <If when={!sectionFolded("pinned")}>
                  {pinned().map((session) =>
                    sessionRow(session, projectForSession(session.id) || formatTime(session.updatedAt), "pinned:"),
                  )}
                </If>
              </View>
            </If>

            <View class="flex w-full min-w-0 flex-col">
              <View class="flex w-full min-w-0 flex-row items-center px-2 py-1">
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
                  class="flex min-w-0 flex-1 cursor-pointer flex-row items-center gap-1 hover:bg-secondary focus-visible:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary"
                >
                  <PixelIcon
                    name={sectionFolded("conversations") ? "chevron-right" : "chevron-down"}
                    size="xs"
                    tone="muted"
                  />
                  <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                    {t("sidebar.conversations")}
                  </Text>
                </View>
                <IconButton
                  icon="plus"
                  terminalGlyph="+"
                  label={t("sidebar.new_conversation_no_project")}
                  onPress={() => model.newChat("")}
                />
              </View>
              <If when={!sectionFolded("conversations")}>
                <If when={conversations().length === 0}>
                  <Text class="px-2 py-1 font-mono text-[11px] text-muted-foreground">
                    {t("sidebar.no_conversations")}
                  </Text>
                </If>
                {orderedSessions(conversations()).map((session) =>
                  sessionRow(
                    session,
                    session.archived
                      ? t("sidebar.archived_meta", { time: formatTime(session.updatedAt) })
                      : formatTime(session.updatedAt),
                    "conversation:",
                  ),
                )}
              </If>
            </View>

            <View class="flex w-full min-w-0 flex-col">
              <View class="flex w-full min-w-0 flex-row items-center px-2 py-1">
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
                  class="flex min-w-0 flex-1 cursor-pointer flex-row items-center gap-1 hover:bg-secondary focus-visible:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary"
                >
                  <PixelIcon
                    name={sectionFolded("projects") ? "chevron-right" : "chevron-down"}
                    size="xs"
                    tone="muted"
                  />
                  <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                    {t("sidebar.projects")}
                  </Text>
                </View>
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
                        placeholder: "/path/to/project",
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
              <If when={!sectionFolded("projects")}>
                <If when={projects().length === 0}>
                  <Text class="px-2 py-1 font-mono text-[11px] text-muted-foreground">
                    {t("sidebar.no_projects")}
                  </Text>
                </If>
                {projects().map((project) => renderProject(project))}
              </If>
            </View>
          </If>
        </View>
      </Scroll>

      <View class="flex w-full shrink-0 flex-col gap-0.5 border-t border-border p-2">
        <MenuRow
          label={t("sidebar.settings")}
          icon="settings-2"
          hint={shortcutHint("settings")}
          onPress={() => model.openSettings()}
        />
        {serviceRow()}
        <Text class="px-2.5 pt-1 font-mono text-[11px] text-muted-foreground">
          {`v${appInfo().version ?? "1.0.0"}`}
        </Text>
      </View>
    </View>
  );
}

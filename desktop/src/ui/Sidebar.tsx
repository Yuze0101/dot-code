import { computed, keymap, signal, Text, View, type JSX, type ViewStyle } from "nsh";
import {
  ToneButton,
  ToneCollapsible,
  ToneContextMenu,
  ToneDialog,
  ToneEmptyState,
  ToneHoverHighlight,
  ToneIcon,
  ToneInput,
  ToneScrollArea,
  ToneSpinner,
  useToneMetrics,
  type ToneHoverHighlightItem,
  type ToneMenuItem,
} from "nsh-tone";
import {
  archivedCount,
  filterSessions,
  groupSessionsByProject,
  sessionIsRunning,
  sessionOrderMs,
  sessionRelativeTime,
  type SessionGroup,
} from "../model/sessions";
import type { Project, SessionMeta } from "../model/types";
import {
  activeSessionId,
  archiveSession,
  connection,
  newSession,
  openSession,
  refreshSessions,
  renameSession,
  sessionBusy,
  sessions,
} from "../store/session";
import {
  addProjectQuietly,
  openAddProjectDialog,
  openRemoveProjectDialog,
  openRenameProjectDialog,
  projects,
} from "../store/projects";
import {
  isPinned,
  pinnedSessions,
  setSidebarHovered,
  setSidebarMenuOpen,
  setSettingsOpen,
  showArchived,
  sidebarHovered,
  sidebarMenuOpen,
  sidebarPeekVisible,
  sidebarPinned,
  togglePalette,
  togglePinned,
} from "../store/ui";
import { requestDeleteSession } from "./DeleteConfirm";
import { borderSubtle, dangerInk, inkFaint, inkMuted, raisedSurface, successInk } from "./theme";
import { SIDEBAR_WIDTH } from "./layout";

function ThreadRowMeta(props: {
  id: string;
  archived: boolean;
  pinned: boolean;
  running: boolean;
  hovered: boolean;
}) {
  return (
    <>
      {props.hovered ? (
        <View style={{ flexDirection: "row", alignItems: "center", gap: 2 }}>
          <ToneButton
            testID={"session-pin-" + props.id}
            icon="pin"
            variant={props.pinned ? "secondary" : "ghost"}
            size="icon-xs"
            style={{ height: 22, width: 22, minWidth: 22 }}
            accessibilityLabel={props.pinned ? "Unpin thread" : "Pin thread"}
            onPress={() => togglePinned(props.id)}
          />
          <ToneButton
            testID={"session-archive-" + props.id}
            icon="archive"
            variant="ghost"
            size="icon-xs"
            style={{ height: 22, width: 22, minWidth: 22 }}
            accessibilityLabel={props.archived ? "Unarchive thread" : "Archive thread"}
            onPress={() => void archiveSession(props.id, !props.archived)}
          />
        </View>
      ) : props.running ? (
        <View
          style={{
            paddingHorizontal: 4,
            alignItems: "center",
            justifyContent: "center",
          }}
        >
          <ToneSpinner
            testID={"session-spinner-" + props.id}
            size="sm"
            accessibilityLabel="Running turn"
          />
        </View>
      ) : null}
    </>
  );
}

function threadItem(item: SessionMeta, activeId: string | null, busy: boolean): ToneHoverHighlightItem {
  const running = sessionIsRunning(item, activeId, busy);
  const pinned = isPinned(item.id);
  return {
    id: item.id,
    label: item.title || "Untitled session",
    meta: (state) => {
      if (state.hovered || running) {
        return (
          <ThreadRowMeta
            id={item.id}
            archived={!!item.archived}
            pinned={pinned}
            running={running}
            hovered={state.hovered === true}
          />
        );
      }
      const time = sessionRelativeTime(sessionOrderMs(item), Date.now());
      return time ? (
        <Text style={{ fontSize: 12, lineHeight: 16, color: inkFaint() }}>
          {time}
        </Text>
      ) : null;
    },
  };
}

function SectionHeader(props: { label: string; action?: JSX.Element }) {
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        paddingHorizontal: 10,
        paddingBottom: 4,
        paddingTop: 2,
        minHeight: 24,
      }}
    >
      <Text
        style={{
          flex: 1,
          fontSize: 12,
          fontWeight: 500,
          lineHeight: 16,
          color: inkFaint(),
        }}
      >
        {props.label}
      </Text>
      {props.action ?? null}
    </View>
  );
}

function groupSlug(group: SessionGroup): string {
  if (group.key === "pinned") return "pinned";
  if (group.registered && group.projectId) return group.projectId;
  return (
    (group.key || group.label)
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-+|-+$/g, "") || "workspace"
  );
}

function groupPath(group: SessionGroup): string | null {
  if (group.key === "pinned" || !group.key || group.key === "no-workspace") return null;
  return group.key;
}

function ProjectSection(props: {
  group: SessionGroup;
  collapsed: boolean;
  hovered: boolean;
  onHover: (hovered: boolean) => void;
  onToggle?: (collapsed: boolean) => void;
  onNewThread?: () => void;
  menu?: ToneMenuItem[];
  menuTestID?: string;
  content?: JSX.Element;
}) {
  const slug = groupSlug(props.group);
  const pinned = props.group.key === "pinned";
  const label = (
    <View
      testID={"project-header-" + slug}
      style={{
        flexDirection: "row",
        alignItems: "center",
        gap: 6,
        flex: 1,
        minWidth: 0,
      }}
    >
      <ToneIcon name={pinned ? "pin" : "folder"} size={15} tint={inkMuted()} />
      <Text
        style={{
          flex: 1,
          minWidth: 0,
          fontSize: 13,
          fontWeight: 500,
          lineHeight: 18,
          color: inkMuted(),
          numberOfLines: 1,
        }}
      >
        {props.group.label}
      </Text>
    </View>
  );
  const header =
    props.menu && props.menuTestID ? (
      <ToneContextMenu
        testID={props.menuTestID}
        items={props.menu}
        onOpenChange={(event) => setSidebarMenuOpen(event.open)}
        trigger={label}
      />
    ) : (
      label
    );

  return (
    <View
      style={{ position: "relative", gap: 2 }}
      onMouseEnter={() => props.onHover(true)}
      onMouseLeave={() => props.onHover(false)}
    >
      {props.onToggle ? (
        <ToneCollapsible
          testID={"project-group-" + slug}
          open={!props.collapsed}
          onOpenChange={(open) => props.onToggle?.(!open)}
          chevronSide="start"
          accessibilityLabel={
            (props.collapsed ? "Expand " : "Collapse ") + props.group.label
          }
          trigger={header}
        >
          {props.collapsed ? undefined : props.content}
        </ToneCollapsible>
      ) : (
        <>
          <View style={{ paddingVertical: 10, paddingHorizontal: 10 }}>
            {header}
          </View>
          {props.content ? (
            <View style={{ paddingHorizontal: 10 }}>{props.content}</View>
          ) : null}
        </>
      )}
      {props.hovered && props.onNewThread ? (
        <View style={{ position: "absolute", top: 9, right: 10, zIndex: 1 }}>
          <ToneButton
            testID={"project-new-thread-" + slug}
            icon="plus"
            variant="ghost"
            size="icon-xs"
            style={{ height: 20, width: 20, minWidth: 20 }}
            accessibilityLabel={"New thread in " + props.group.label}
            onPress={props.onNewThread}
          />
        </View>
      ) : null}
    </View>
  );
}

/** ChatGPT-style sidebar: title actions, search, date-grouped single-line chats. */
export function Sidebar() {
  const metrics = useToneMetrics();
  const renameId = signal<string | null>(null);
  const renameDraft = signal("");
  const hoveredGroup = signal<string | null>(null);
  const collapsedGroups = signal<Record<string, boolean>>({});

  const toggleGroup = (key: string, collapsed?: boolean): void => {
    collapsedGroups.update((current) => ({
      ...current,
      [key]: collapsed ?? !current[key],
    }));
  };

  const projectMenu = (project: Project): ToneMenuItem[] => [
    {
      id: "new-thread",
      label: "New thread",
      icon: "plus",
      onSelect: () => void newSession(project.path),
    },
    {
      id: "rename",
      label: "Rename project",
      icon: "pencil",
      onSelect: () => openRenameProjectDialog(project),
    },
    { type: "separator" },
    {
      id: "remove",
      label: "Remove project",
      icon: "trash",
      destructive: true,
      onSelect: () => openRemoveProjectDialog(project),
    },
  ];

  const workspaceMenu = (path: string): ToneMenuItem[] => [
    {
      id: "new-thread",
      label: "New thread",
      icon: "plus",
      onSelect: () => void newSession(path),
    },
    {
      id: "add-project",
      label: "Add to projects",
      icon: "folder",
      onSelect: () => void addProjectQuietly(path),
    },
  ];

  const commitRename = async (): Promise<void> => {
    const id = renameId();
    const title = renameDraft().trim();
    if (!id || !title) return;
    const ok = await renameSession(id, title);
    if (ok) {
      renameId.set(null);
      renameDraft.set("");
    }
  };

  const threadMenu = (meta: SessionMeta): ToneMenuItem[] => {
    const pinned = isPinned(meta.id);
    return [
      {
        id: "pin",
        label: pinned ? "Unpin thread" : "Pin thread",
        icon: "pin",
        onSelect: () => togglePinned(meta.id),
      },
      {
        id: "rename",
        label: "Rename thread",
        icon: "pencil",
        onSelect: () => {
          renameDraft.set(meta.title || "");
          renameId.set(meta.id);
        },
      },
      {
        id: "archive",
        label: meta.archived ? "Unarchive thread" : "Archive thread",
        icon: "archive",
        onSelect: () => void archiveSession(meta.id, !meta.archived),
      },
      { type: "separator" },
      {
        id: "delete",
        label: "Delete thread",
        icon: "trash",
        destructive: true,
        onSelect: () => requestDeleteSession(meta.id),
      },
    ];
  };

  const wrapRow = (item: ToneHoverHighlightItem, row: JSX.Element): JSX.Element => {
    const meta = sessions().find((candidate) => candidate.id === item.id);
    if (!meta) return row;
    return (
      <ToneContextMenu
        testID={"session-menu-" + meta.id}
        items={threadMenu(meta)}
        onOpenChange={(event) => setSidebarMenuOpen(event.open)}
        trigger={row}
      />
    );
  };

  const activeGroups = computed(() =>
    groupSessionsByProject(sessions(), activeSessionId(), sessionBusy(), {
      includeArchived: false,
      pinnedIds: pinnedSessions(),
      projects: projects(),
    }),
  );
  const archivedItems = computed<ToneHoverHighlightItem[]>(() =>
    filterSessions(sessions(), activeSessionId(), false, {
      includeArchived: true,
    })
      .filter((item) => item.archived)
      .map((item) => threadItem(item, activeSessionId(), false)),
  );
  const archived = computed(() => archivedCount(sessions()));

  const hasEntries = () =>
    activeGroups().length > 0 ||
    (showArchived() && archivedItems().length > 0);

  const panelStyle = (): ViewStyle =>
    sidebarPinned()
      ? {
          flex: 1,
          minHeight: 0,
          minWidth: 0,
          width: SIDEBAR_WIDTH,
          flexDirection: "column",
        }
      : {
          position: "absolute",
          left: 0,
          top: 0,
          bottom: 0,
          width: SIDEBAR_WIDTH,
          zIndex: 1,
          flexDirection: "column",
          backgroundColor: raisedSurface(),
          borderWidth: 1,
          borderColor: borderSubtle(),
          borderRadius: metrics().radii.lg,
          overflow: "hidden",
          visibility: sidebarHovered() || sidebarPeekVisible() ? "visible" : "hidden",
          pointerEvents: sidebarHovered() ? "auto" : "none",
          opacity: sidebarHovered() ? 1 : 0,
          transform: sidebarHovered() ? "translateX(0px)" : "translateX(-100%)",
          transitionProperty: "transform, opacity",
          transitionDuration: "220ms",
          transitionTimingFunction: "cubic-bezier(0.23, 1, 0.32, 1)",
        };

  return (
    <View
      testID="sidebar"
      onMouseEnter={() => setSidebarHovered(true)}
      onMouseLeave={() => setSidebarHovered(false)}
      style={{
        width: sidebarPinned() ? SIDEBAR_WIDTH : 0,
        flexShrink: 0,
        alignSelf: "stretch",
        position: "relative",
        zIndex: sidebarPinned() ? undefined : 20,
      }}
    >
      <View testID="sidebar-panel" style={panelStyle()}>
        <View style={{ paddingHorizontal: 8, paddingTop: 8, paddingBottom: 4, gap: 2 }}>
          <ToneButton
            testID="new-session"
            icon="pencil"
            label="New thread"
            variant="ghost"
            size="md"
            style={{ alignSelf: "flex-start" }}
            accessibilityLabel="New thread"
            onPress={() => void newSession()}
          />
          <ToneButton
            testID="add-project"
            icon="folder"
            label="Add project"
            variant="ghost"
            size="md"
            style={{ alignSelf: "flex-start" }}
            accessibilityLabel="Add project"
            onPress={openAddProjectDialog}
          />
        </View>

        <ToneScrollArea padding={8} style={{ flex: 1, minHeight: 0 }}>
          {!hasEntries() ? (
            <View style={{ paddingTop: 8 }}>
              <ToneEmptyState
                compact
                icon="message-square"
                title="No threads yet"
                description="Start a conversation and it will appear here."
              />
            </View>
          ) : (
            <View style={{ paddingBottom: 8, gap: 4 }}>
              <SectionHeader
                label="Projects"
                action={
                  <ToneButton
                    testID="global-search"
                    icon="search"
                    variant="ghost"
                    size="icon-xs"
                    accessibilityLabel={"Search (" + keymap.label("mod+k") + ")"}
                    onPress={togglePalette}
                  />
                }
              />
              {activeGroups().map((group) => {
                const slug = groupSlug(group);
                const pinned = group.key === "pinned";
                const path = groupPath(group);
                const project = group.registered
                  ? projects().find((item) => item.id === group.projectId)
                  : undefined;
                const collapseKey = group.projectId ?? group.key ?? group.label;
                const collapsed = collapsedGroups()[collapseKey] === true;
                const canToggle = !pinned;
                const menu = project
                  ? projectMenu(project)
                  : path
                    ? workspaceMenu(path)
                    : undefined;
                return (
                  <ProjectSection
                    group={group}
                    collapsed={collapsed}
                    hovered={hoveredGroup() === collapseKey}
                    onHover={(hovered) => {
                      if (sidebarMenuOpen()) return;
                      if (hovered) hoveredGroup.set(collapseKey);
                      else
                        hoveredGroup.update((current) =>
                          current === collapseKey ? null : current,
                        );
                    }}
                    onToggle={
                      canToggle
                        ? (nextCollapsed) => toggleGroup(collapseKey, nextCollapsed)
                        : undefined
                    }
                    onNewThread={path ? () => void newSession(path) : undefined}
                    menu={menu}
                    menuTestID={menu ? "project-menu-" + slug : undefined}
                    content={
                      group.items.length > 0 ? (
                        <View style={{ paddingLeft: 8 }}>
                          <ToneHoverHighlight
                            testID={"session-group-" + group.label.toLowerCase().replace(/[^a-z0-9]+/g, "-")}
                            role="listbox"
                            ariaLabel={group.label}
                            activeId={activeSessionId() ?? undefined}
                            items={group.items.map((item) =>
                              threadItem(item, activeSessionId(), sessionBusy()),
                            )}
                            wrapRow={wrapRow}
                            onSelect={(id) => void openSession(id)}
                          />
                        </View>
                      ) : undefined
                    }
                  />
                );
              })}
              {showArchived() && archivedItems().length > 0 ? (
                <View style={{ gap: 2 }}>
                  <SectionHeader label="Archived" />
                  <View style={{ paddingLeft: 18 }}>
                    <ToneHoverHighlight
                      testID="archived-nav"
                      role="listbox"
                      ariaLabel="Archived threads"
                      activeId={activeSessionId() ?? undefined}
                      items={archivedItems()}
                      wrapRow={wrapRow}
                      onSelect={(id) => void openSession(id)}
                    />
                  </View>
                </View>
              ) : null}
            </View>
          )}
        </ToneScrollArea>

        <SidebarFooter archivedCount={archived()} />
      </View>
      <ToneDialog
        testID="rename-dialog"
        open={renameId() !== null}
        title="Rename thread"
        description="Enter a new title for this conversation."
        onOpenChange={(event) => {
          if (!event.open) renameId.set(null);
        }}
        footer={
          <>
            <ToneButton
              testID="rename-cancel"
              variant="ghost"
              label="Cancel"
              onPress={() => renameId.set(null)}
            />
            <ToneButton
              testID="rename-save"
              label="Save"
              disabled={renameDraft().trim().length === 0}
              onPress={() => void commitRename()}
            />
          </>
        }
      >
        <ToneInput
          testID="rename-input"
          value={renameDraft()}
          onChange={(event) => renameDraft.set(event.value)}
          onSubmit={() => void commitRename()}
          placeholder="Thread title"
          accessibilityLabel="Thread title"
          autoFocus
          selectTextOnFocus
        />
      </ToneDialog>
    </View>
  );
}

function SidebarFooter(props: { archivedCount: number }) {
  const label = () => {
    const status = connection().status;
    if (status === "ready") return "Connected";
    if (status === "connecting") return "Connecting";
    return "Offline";
  };
  const dotColor = () => {
    const status = connection().status;
    if (status === "ready") return successInk();
    if (status === "connecting") return inkFaint();
    return dangerInk();
  };
  const labelColor = () => {
    const status = connection().status;
    if (status === "ready") return inkMuted();
    if (status === "connecting") return inkFaint();
    return dangerInk();
  };
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        gap: 6,
        paddingHorizontal: 12,
        paddingVertical: 10,
        borderTopWidth: 1,
        borderTopColor: borderSubtle(),
      }}
    >
      <View
        testID="daemon-status"
        style={{ flexDirection: "row", alignItems: "center", gap: 6 }}
      >
        <View
          style={{
            width: 6,
            height: 6,
            borderRadius: 3,
            backgroundColor: dotColor(),
          }}
        />
        <Text style={{ fontSize: 12, fontWeight: 500, color: labelColor() }}>
          {label()}
        </Text>
      </View>
      <View style={{ flex: 1 }} />
      {props.archivedCount > 0 || showArchived() ? (
        <ToneButton
          testID="toggle-archived"
          icon="archive"
          variant={showArchived() ? "secondary" : "ghost"}
          size="icon-xs"
          accessibilityLabel={
            showArchived()
              ? "Hide archived threads"
              : "Show archived threads (" + props.archivedCount + ")"
          }
          onPress={() => showArchived.set(!showArchived())}
        />
      ) : null}
      <ToneButton
        testID="open-settings"
        icon="settings"
        variant="ghost"
        size="icon-xs"
        accessibilityLabel="Settings"
        onPress={() => setSettingsOpen(true)}
      />
      <ToneButton
        testID="refresh-sessions"
        icon="refresh-cw"
        variant="ghost"
        size="icon-xs"
        accessibilityLabel="Refresh threads"
        onPress={() => void refreshSessions()}
      />
    </View>
  );
}

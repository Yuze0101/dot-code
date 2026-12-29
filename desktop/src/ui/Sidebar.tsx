import { computed, keymap, signal, Text, View, type JSX, type ViewStyle } from "nsh";
import {
  ToneButton,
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
} from "../model/sessions";
import type { SessionMeta } from "../model/types";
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
  isPinned,
  pinnedSessions,
  setSidebarHovered,
  setSidebarMenuOpen,
  setSettingsOpen,
  showArchived,
  sidebarHovered,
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

function ProjectHeader(props: { label: string; pinned: boolean }) {
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        gap: 6,
        paddingHorizontal: 10,
        paddingTop: 2,
        paddingBottom: 2,
        minHeight: 22,
      }}
    >
      <ToneIcon
        name={props.pinned ? "pin" : "folder"}
        size={15}
        tint={inkMuted()}
      />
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
        {props.label}
      </Text>
    </View>
  );
}

/** ChatGPT-style sidebar: title actions, search, date-grouped single-line chats. */
export function Sidebar() {
  const metrics = useToneMetrics();
  const renameId = signal<string | null>(null);
  const renameDraft = signal("");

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

  const groupCount = () =>
    activeGroups().reduce((sum, group) => sum + group.items.length, 0) +
    (showArchived() ? archivedItems().length : 0);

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
        <View style={{ paddingHorizontal: 8, paddingTop: 8, paddingBottom: 4 }}>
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
        </View>

        <ToneScrollArea padding={8} style={{ flex: 1, minHeight: 0 }}>
          {groupCount() === 0 ? (
            <View style={{ paddingTop: 8 }}>
              <ToneEmptyState
                compact
                icon="message-square"
                title="No threads yet"
                description="Start a conversation and it will appear here."
              />
            </View>
          ) : (
            <View style={{ paddingBottom: 8, gap: 12 }}>
              <SectionHeader
                label="Threads"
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
              {activeGroups().map((group) => (
                <View style={{ gap: 2 }}>
                  <ProjectHeader
                    label={group.label}
                    pinned={group.key === "pinned"}
                  />
                  <View style={{ paddingLeft: 18 }}>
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
                </View>
              ))}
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

import { computed, keymap, signal, Text, View, type JSX, type ViewStyle } from "nsh";
import {
  ToneBadge,
  ToneButton,
  ToneContextMenu,
  ToneDialog,
  ToneEmptyState,
  ToneHoverHighlight,
  ToneInput,
  ToneScrollArea,
  ToneSpinner,
  type ToneHoverHighlightItem,
  type ToneMenuItem,
} from "nsh-tone";
import {
  archivedCount,
  filterSessions,
  groupSessionsByDate,
  sessionIsRunning,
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
import { borderSubtle, ink, inkFaint, raisedSurface } from "./theme";
import { CARD_RADIUS, SIDEBAR_WIDTH } from "./layout";

function ThreadRowMeta(props: {
  id: string;
  archived: boolean;
  pinned: boolean;
  running: boolean;
  hovered: boolean;
}) {
  if (props.hovered) {
    return (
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
    );
  }
  if (props.running) {
    return (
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
    );
  }
  return null;
}

function threadItem(item: SessionMeta, activeId: string | null, busy: boolean): ToneHoverHighlightItem {
  const running = sessionIsRunning(item, activeId, busy);
  const pinned = isPinned(item.id);
  return {
    id: item.id,
    label: item.title || "Untitled session",
    meta: (state) =>
      state.hovered || running ? (
        <ThreadRowMeta
          id={item.id}
          archived={!!item.archived}
          pinned={pinned}
          running={running}
          hovered={state.hovered === true}
        />
      ) : null,
  };
}

function SectionHeader(props: { label: string }) {
  return (
    <View style={{ paddingHorizontal: 10, paddingBottom: 4, paddingTop: 2 }}>
      <Text
        style={{
          fontSize: 12,
          fontWeight: 500,
          lineHeight: 16,
          color: inkFaint(),
        }}
      >
        {props.label}
      </Text>
    </View>
  );
}

/** ChatGPT-style sidebar: title actions, search, date-grouped single-line chats. */
export function Sidebar() {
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
    groupSessionsByDate(sessions(), activeSessionId(), sessionBusy(), Date.now(), {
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
          borderRadius: CARD_RADIUS,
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
      <View
        style={{
          flexDirection: "row",
          alignItems: "center",
          justifyContent: "flex-end",
          gap: 2,
          paddingHorizontal: 12,
          paddingTop: 10,
          paddingBottom: 6,
        }}
      >
        <View style={{ flexDirection: "row", alignItems: "center", gap: 2 }}>
          <ToneButton
            testID="global-search"
            icon="search"
            variant="ghost"
            size="icon-sm"
            accessibilityLabel={"Search (" + keymap.label("mod+k") + ")"}
            onPress={togglePalette}
          />
          <ToneButton
            testID="new-session"
            icon="plus"
            variant="ghost"
            size="icon-sm"
            accessibilityLabel="New thread"
            onPress={() => void newSession()}
          />
        </View>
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
            {activeGroups().map((group) => (
              <View style={{ gap: 2 }}>
                <SectionHeader label={group.label} />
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
            ))}
            {showArchived() && archivedItems().length > 0 ? (
              <View style={{ gap: 2 }}>
                <SectionHeader label="Archived" />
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
  const tone = () => {
    const status = connection().status;
    if (status === "ready") return "success" as const;
    if (status === "connecting") return "neutral" as const;
    return "danger" as const;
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
      <ToneBadge
        testID="daemon-status"
        label={label()}
        tone={tone()}
        dot
        size="sm"
      />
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

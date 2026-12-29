import { computed, View } from "nsh";
import {
  ToneBadge,
  ToneButton,
  ToneEmptyState,
  ToneInput,
  ToneSidebarNav,
  type ToneSidebarNavGroup,
} from "nsh-tone";
import { archivedCount, filterSessions } from "../model/sessions";
import {
  activeSessionId,
  connection,
  newSession,
  openSession,
  refreshSessions,
  sessionBusy,
  sessions,
} from "../store/session";
import { showArchived, sidebarQuery } from "../store/ui";
import { borderSubtle, panelSurface } from "./theme";
import { SIDEBAR_WIDTH } from "./layout";

function buildGroups(): ToneSidebarNavGroup[] {
  const active = filterSessions(sessions(), activeSessionId(), sessionBusy(), {
    query: sidebarQuery(),
    includeArchived: false,
  }).map((item) => ({
    id: item.id,
    label: item.title || "Untitled session",
    icon: "message-square" as const,
    badge: item.id === activeSessionId() && sessionBusy() ? "…" : undefined,
  }));
  const groups: ToneSidebarNavGroup[] = [];
  if (active.length > 0) groups.push({ label: "Threads", items: active });
  if (showArchived()) {
    const archived = filterSessions(sessions(), activeSessionId(), false, {
      query: sidebarQuery(),
      includeArchived: true,
    })
      .filter((item) => item.archived)
      .map((item) => ({
        id: item.id,
        label: item.title || "Untitled session",
        icon: "archive" as const,
      }));
    if (archived.length > 0) groups.push({ label: "Archived", items: archived });
  }
  return groups;
}

/** Quiet Codex-style sidebar: search, New thread and a flat session list. */
export function Sidebar() {
  const groups = computed(() => buildGroups());
  const count = computed(() => groups().reduce((sum, group) => sum + group.items.length, 0));
  const archived = computed(() => archivedCount(sessions()));

  return (
    <View
      testID="sidebar"
      style={{
        width: SIDEBAR_WIDTH,
        flexShrink: 0,
        flexDirection: "column",
        backgroundColor: panelSurface(),
        borderRightWidth: 1,
        borderRightColor: borderSubtle(),
      }}
    >
      <View style={{ padding: 12, gap: 8 }}>
        <ToneButton
          testID="new-session"
          icon="plus"
          label="New thread"
          variant="secondary"
          size="sm"
          fullWidth
          onPress={() => void newSession()}
        />
        <ToneInput
          testID="session-search"
          value={sidebarQuery()}
          onChange={({ value }) => sidebarQuery.set(value)}
          placeholder="Search threads"
          size="sm"
          surface="ghost"
          leadingIcon="search"
          clearable
          onClear={() => sidebarQuery.set("")}
          accessibilityLabel="Search threads"
        />
      </View>

      <View style={{ flex: 1, minHeight: 0 }}>
        {count() === 0 ? (
          <ToneEmptyState
            compact
            icon={sidebarQuery().trim() ? "search" : "message-square"}
            title={sidebarQuery().trim() ? "No matching threads" : "No threads yet"}
            description={
              sidebarQuery().trim()
                ? "Try a different search."
                : "Start a conversation and it will appear here."
            }
          />
        ) : (
          <ToneSidebarNav
            testID="session-nav"
            groups={groups()}
            activeId={activeSessionId() ?? ""}
            onSelect={(id) => void openSession(id)}
            ariaLabel="Threads"
          />
        )}
      </View>

      <SidebarFooter archivedCount={archived()} />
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

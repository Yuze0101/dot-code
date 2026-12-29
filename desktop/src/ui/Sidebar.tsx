import { computed, View } from "nsh";
import {
  ToneBadge,
  ToneButton,
  ToneEmptyState,
  ToneSidebarNav,
  type ToneSidebarNavGroup,
} from "nsh-tone";
import { sortSessions } from "../model/sessions";
import {
  activeSessionId,
  connection,
  newSession,
  openSession,
  refreshSessions,
  sessionBusy,
  sessions,
} from "../store/session";
import { borderSubtle, panelSurface } from "./theme";
import { SIDEBAR_WIDTH } from "./layout";

function buildGroups(): ToneSidebarNavGroup[] {
  const items = sortSessions(sessions(), activeSessionId(), sessionBusy()).map((item) => ({
    id: item.id,
    label: item.title || "Untitled session",
    icon: "message-square" as const,
    badge: item.id === activeSessionId() && sessionBusy() ? "…" : undefined,
  }));
  return items.length ? [{ items }] : [];
}

/** Quiet Codex-style sidebar: a New thread action over a flat session list. */
export function Sidebar() {
  const groups = computed(() => buildGroups());
  const count = computed(() => sortSessions(sessions(), null, false).length);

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
      <View style={{ padding: 12 }}>
        <ToneButton
          testID="new-session"
          icon="plus"
          label="New thread"
          variant="secondary"
          size="sm"
          fullWidth
          onPress={() => void newSession()}
        />
      </View>

      <View style={{ flex: 1, minHeight: 0 }}>
        {count() === 0 ? (
          <ToneEmptyState
            compact
            icon="message-square"
            title="No threads yet"
            description="Start a conversation and it will appear here."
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

      <SidebarFooter />
    </View>
  );
}

function SidebarFooter() {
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

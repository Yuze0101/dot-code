import { computed, Text, View } from "nsh";
import {
  ToneBadge,
  ToneButton,
  ToneEmptyState,
  ToneHoverHighlight,
  ToneInput,
  ToneScrollArea,
  type ToneHoverHighlightItem,
} from "nsh-tone";
import { archivedCount, baseName, filterSessions } from "../model/sessions";
import type { SessionMeta } from "../model/types";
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
import {
  accent,
  borderSubtle,
  ink,
  inkFaint,
  inkMuted,
  inkSecondary,
  panelSurface,
} from "./theme";
import { SIDEBAR_WIDTH } from "./layout";

interface ThreadView {
  id: string;
  title: string;
  subtitle: string;
  archived: boolean;
  active: boolean;
  running: boolean;
}

function threadView(item: SessionMeta, activeId: string | null, busy: boolean): ThreadView {
  const workspace = baseName(item.cwd || "Workspace");
  const turns = item.turns ?? 0;
  const subtitle =
    turns > 0
      ? workspace + " · " + turns + (turns === 1 ? " turn" : " turns")
      : workspace;
  const active = item.id === activeId;
  return {
    id: item.id,
    title: item.title || "Untitled session",
    subtitle,
    archived: !!item.archived,
    active,
    running: active && busy,
  };
}

function toItem(view: ThreadView): ToneHoverHighlightItem {
  return {
    id: view.id,
    icon: view.archived ? "archive" : "message-square",
    label: (
      <View style={{ flexDirection: "column", gap: 1, minWidth: 0, flexShrink: 1 }}>
        <Text
          style={{
            fontSize: 13.5,
            fontWeight: view.active ? 600 : 500,
            lineHeight: 18,
            color: view.active ? ink() : inkSecondary(),
            numberOfLines: 1,
          }}
        >
          {view.title}
        </Text>
        <Text
          style={{
            fontSize: 11.5,
            lineHeight: 15,
            color: inkMuted(),
            numberOfLines: 1,
          }}
        >
          {view.subtitle}
        </Text>
      </View>
    ),
    meta: view.running ? (
      <View
        accessible={false}
        style={{
          width: 7,
          height: 7,
          borderRadius: 4,
          backgroundColor: accent(),
        }}
      />
    ) : undefined,
  };
}

function SectionHeader(props: { label: string; count: number }) {
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        justifyContent: "space-between",
        paddingHorizontal: 10,
        paddingBottom: 4,
      }}
    >
      <Text
        style={{
          fontSize: 11.5,
          fontWeight: 600,
          lineHeight: 16,
          letterSpacing: 0.2,
          color: inkMuted(),
        }}
      >
        {props.label}
      </Text>
      <Text
        style={{
          fontSize: 11.5,
          lineHeight: 16,
          color: inkFaint(),
          fontVariant: ["tabular-nums"],
        }}
      >
        {String(props.count)}
      </Text>
    </View>
  );
}

/** Quiet Codex-style sidebar: search, New thread and a flat session list. */
export function Sidebar() {
  const activeViews = computed(() =>
    filterSessions(sessions(), activeSessionId(), sessionBusy(), {
      query: sidebarQuery(),
      includeArchived: false,
    }).map((item) => threadView(item, activeSessionId(), sessionBusy())),
  );
  const archivedViews = computed(() =>
    filterSessions(sessions(), activeSessionId(), false, {
      query: sidebarQuery(),
      includeArchived: true,
    })
      .filter((item) => item.archived)
      .map((item) => threadView(item, activeSessionId(), false)),
  );
  const activeItems = computed(() => activeViews().map(toItem));
  const archivedItems = computed(() => archivedViews().map(toItem));
  const visibleCount = computed(
    () => activeViews().length + (showArchived() ? archivedViews().length : 0),
  );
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
      <View style={{ paddingHorizontal: 12, paddingTop: 12, paddingBottom: 8, gap: 8 }}>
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

      <ToneScrollArea padding={8} style={{ flex: 1, minHeight: 0 }}>
        {visibleCount() === 0 ? (
          <View style={{ paddingTop: 8 }}>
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
          </View>
        ) : (
          <View style={{ paddingBottom: 8, gap: 14 }}>
            {activeViews().length > 0 ? (
              <View style={{ gap: 4 }}>
                <SectionHeader label="Threads" count={activeViews().length} />
                <ToneHoverHighlight
                  testID="session-nav"
                  role="listbox"
                  ariaLabel="Threads"
                  activeId={activeSessionId() ?? undefined}
                  items={activeItems()}
                  onSelect={(id) => void openSession(id)}
                  style={{ gap: 4 }}
                />
              </View>
            ) : null}
            {showArchived() && archivedViews().length > 0 ? (
              <View style={{ gap: 4 }}>
                <SectionHeader label="Archived" count={archivedViews().length} />
                <ToneHoverHighlight
                  testID="archived-nav"
                  role="listbox"
                  ariaLabel="Archived threads"
                  activeId={activeSessionId() ?? undefined}
                  items={archivedItems()}
                  onSelect={(id) => void openSession(id)}
                  style={{ gap: 4 }}
                />
              </View>
            ) : null}
          </View>
        )}
      </ToneScrollArea>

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

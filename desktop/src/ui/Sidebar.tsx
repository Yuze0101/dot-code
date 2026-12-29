import { computed, View } from "nsh";
import {
  ToneAvatar,
  ToneBadge,
  ToneButton,
  ToneEmptyState,
  ToneInput,
  ToneLabel,
  ToneSidebarNav,
  type ToneSidebarNavGroup,
} from "nsh-tone";
import {
  connection,
  sessions,
  activeSessionId,
  sessionRunning,
  sessionStreaming,
  openSession,
  newSession,
  refreshSessions,
} from "../store/session";
import { sessionsQuery } from "../store/ui";

function baseName(path: string): string {
  const parts = (path || "").split("/").filter(Boolean);
  return parts.length ? parts[parts.length - 1] : path || "workspace";
}

function buildGroups(): ToneSidebarNavGroup[] {
  const query = sessionsQuery().trim().toLowerCase();
  const visible = sessions().filter((item) => {
    if (item.archived) return false;
    if (!query) return true;
    return (item.title + " " + item.cwd + " " + item.id).toLowerCase().includes(query);
  });
  const byWorkspace = new Map<string, typeof visible>();
  for (const item of visible) {
    const key = item.cwd || "";
    const list = byWorkspace.get(key);
    if (list) list.push(item);
    else byWorkspace.set(key, [item]);
  }
  const groups: ToneSidebarNavGroup[] = [];
  for (const [cwd, items] of byWorkspace.entries()) {
    groups.push({
      label: baseName(cwd),
      items: items.map((item) => ({
        id: item.id,
        label: item.title || item.id,
        icon: "message-square" as const,
        badge:
          item.id === activeSessionId() && (sessionRunning() || sessionStreaming())
            ? "…"
            : undefined,
      })),
    });
  }
  return groups;
}

export function Brand() {
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: 10 }}>
      <ToneAvatar name="dot-code" size="sm" shape="squircle" />
      <ToneLabel label="dot-code" size="lg" />
    </View>
  );
}

export function Sidebar() {
  const activeCount = computed(() => sessions().filter((item) => !item.archived).length);
  const groups = computed(() => buildGroups());

  return (
    <View style={{ flex: 1, minHeight: 0, gap: 12 }}>
      <ToneButton
        testID="new-thread"
        label="New thread"
        icon="plus"
        variant="secondary"
        size="sm"
        fullWidth
        onPress={() => void newSession()}
      />
      <ToneInput
        testID="thread-search"
        value={sessionsQuery()}
        onChange={(event) => sessionsQuery.set(event.value)}
        placeholder="Search threads"
        size="sm"
        surface="ghost"
        leadingIcon="search"
        clearable
        onClear={() => sessionsQuery.set("")}
      />
      <View
        style={{
          flexDirection: "row",
          alignItems: "center",
          justifyContent: "space-between",
        }}
      >
        <ToneLabel label="Threads" size="sm" tone="muted" />
        <ToneBadge count={activeCount()} tone="neutral" variant="outline" size="sm" />
      </View>
      <View style={{ flex: 1, minHeight: 0 }}>
        {activeCount() === 0 ? (
          <ToneEmptyState
            compact
            icon="message-square"
            title="No threads yet"
            description="New conversations appear here, grouped by workspace."
          />
        ) : (
          <ToneSidebarNav
            testID="thread-list"
            groups={groups()}
            activeId={activeSessionId() ?? ""}
            onSelect={(id) => void openSession(id)}
            ariaLabel="Threads"
          />
        )}
      </View>
    </View>
  );
}

export function SidebarFooter() {
  const label = () => {
    const current = connection().status;
    if (current === "ready") return "daemon online";
    if (current === "connecting") return "connecting";
    return "daemon offline";
  };
  const tone = () => {
    const current = connection().status;
    if (current === "ready") return "success" as const;
    if (current === "error") return "danger" as const;
    return "neutral" as const;
  };
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
      <ToneBadge testID="daemon-status" label={label()} tone={tone()} dot size="sm" />
      <View style={{ flex: 1 }} />
      <ToneButton
        icon="refresh-cw"
        variant="ghost"
        size="icon-xs"
        accessibilityLabel="Refresh threads"
        onPress={() => void refreshSessions()}
      />
    </View>
  );
}

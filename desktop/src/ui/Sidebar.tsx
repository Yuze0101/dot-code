import { Text, View } from "nsh";
import {
  ToneBadge,
  ToneButton,
  ToneIcon,
  ToneInput,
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
import { ink, muted, faint, secondary, onPrimary } from "../tokens";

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
      <View
        style={{
          width: 26,
          height: 26,
          borderRadius: 7,
          alignItems: "center",
          justifyContent: "center",
          backgroundColor: ink(),
        }}
      >
        <Text style={{ fontSize: 14, fontWeight: 600, color: onPrimary() }}>d</Text>
      </View>
      <Text style={{ fontSize: 15, fontWeight: 600, color: ink(), letterSpacing: -0.2 }}>
        dot-code
      </Text>
    </View>
  );
}

export function Sidebar() {
  const isEmpty = () => sessions().filter((item) => !item.archived).length === 0;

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
          paddingHorizontal: 4,
        }}
      >
        <Text style={{ fontSize: 12, fontWeight: 600, color: faint(), letterSpacing: 0.4 }}>
          THREADS
        </Text>
        <Text style={{ fontSize: 12, color: faint() }}>
          {sessions().filter((item) => !item.archived).length}
        </Text>
      </View>
      <View style={{ flex: 1, minHeight: 0 }}>
        {isEmpty() ? (
          <View
            style={{
              alignItems: "center",
              justifyContent: "center",
              gap: 8,
              paddingVertical: 28,
              paddingHorizontal: 12,
            }}
          >
            <ToneIcon name="message-square" size={18} tint={faint()} />
            <Text style={{ fontSize: 13, fontWeight: 500, color: secondary() }}>
              No threads yet
            </Text>
            <Text
              style={{
                fontSize: 12,
                color: muted(),
                textAlign: "center",
                lineHeight: 1.45,
              }}
            >
              New conversations appear here, grouped by workspace.
            </Text>
          </View>
        ) : (
          <ToneSidebarNav
            testID="thread-list"
            groups={buildGroups()}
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

import { View } from "nsh";
import {
  ToneBadge,
  ToneButton,
  ToneInput,
  ToneSidebarNav,
  type ToneSidebarNavGroup,
} from "nsh-tone";
import {
  sessions,
  sessionsQuery,
  activeId,
  streaming,
  status,
  newSession,
  openSession,
  refreshSessions,
} from "./state";

function baseName(path: string): string {
  const parts = (path || "").split("/").filter(Boolean);
  return parts.length ? parts[parts.length - 1] : path || "workspace";
}

function buildGroups(): ToneSidebarNavGroup[] {
  const query = sessionsQuery().trim().toLowerCase();
  const filtered = sessions().filter((session) => {
    if (session.archived) return false;
    if (!query) return true;
    const haystack = (session.title || "") + " " + (session.cwd || "") + " " + session.id;
    return haystack.toLowerCase().includes(query);
  });
  const byCwd = new Map<string, typeof filtered>();
  for (const session of filtered) {
    const key = session.cwd || "";
    const list = byCwd.get(key);
    if (list) list.push(session);
    else byCwd.set(key, [session]);
  }
  const groups: ToneSidebarNavGroup[] = [];
  for (const entry of byCwd.entries()) {
    const cwd = entry[0];
    const list = entry[1];
    groups.push({
      label: baseName(cwd),
      items: list.map((session) => ({
        id: session.id,
        label: session.title || session.id,
        icon: "message-square" as const,
        badge: session.id === activeId() && streaming() ? "…" : undefined,
      })),
    });
  }
  return groups;
}

export function Sidebar() {
  return (
    <View style={{ flex: 1, minHeight: 0, paddingHorizontal: 8, paddingVertical: 8, gap: 8 }}>
      <ToneButton
        label="New session"
        icon="plus"
        variant="secondary"
        size="sm"
        fullWidth
        onPress={() => void newSession()}
      />
      <ToneInput
        value={sessionsQuery()}
        onChange={(event) => sessionsQuery.set(event.value)}
        placeholder="Search threads…"
        size="sm"
        surface="ghost"
        leadingIcon="search"
        clearable
        onClear={() => sessionsQuery.set("")}
      />
      <View style={{ flex: 1, minHeight: 0 }}>
        <ToneSidebarNav
          groups={buildGroups()}
          activeId={activeId() ?? ""}
          onSelect={(id) => void openSession(id)}
          ariaLabel="Sessions"
        />
      </View>
      <View style={{ flexDirection: "row", alignItems: "center", gap: 6, paddingHorizontal: 4 }}>
        <ToneBadge
          label={status() === "ready" ? "daemon online" : status() === "connecting" ? "connecting" : "offline"}
          tone={status() === "ready" ? "success" : status() === "error" ? "danger" : "neutral"}
          dot
          size="sm"
        />
        <View style={{ flex: 1 }} />
        <ToneButton
          icon="refresh-cw"
          variant="ghost"
          size="icon-xs"
          accessibilityLabel="Refresh sessions"
          onPress={() => void refreshSessions()}
        />
      </View>
    </View>
  );
}

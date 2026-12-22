import { effect, signal, Text, View } from "nsh";
import { Badge, Button, ShimmerLabel } from "nsh-glyph";
import type { AppModel } from "./app-model";
import {
  isRunningSession,
  isSessionUnread,
  markSeen,
  seenValue,
  unmarkSeen,
  updatedSeconds,
} from "./seen";
import { EmptyState } from "./ui-kit";
import type { SessionRow } from "./workspace-types";

type ActivityFilter = "running" | "failed" | "unread" | "all";

function isFailed(session: SessionRow): boolean {
  return (
    !isRunningSession(session) &&
    ["error", "failed", "interrupted"].includes(session.status)
  );
}

function isUnread(session: SessionRow): boolean {
  return isSessionUnread(session);
}

function clockText(seconds: number): string {
  const total = Math.max(0, Math.floor(seconds));
  const pad = (value: number) => String(value).padStart(2, "0");
  if (total < 60) {
    return `${total}s`;
  }
  if (total < 3600) {
    return `${Math.floor(total / 60)}:${pad(total % 60)}`;
  }
  return `${Math.floor(total / 3600)}:${pad(Math.floor(total / 60) % 60)}:${pad(total % 60)}`;
}

function agoText(updated: number, now: number): string {
  const minutes = Math.round(Math.max(now - updated, 0) / 60);
  if (minutes < 1) {
    return "just now";
  }
  if (minutes < 60) {
    return `${minutes} min ago`;
  }
  if (minutes < 1440) {
    return `${Math.round(minutes / 60)} h ago`;
  }
  return `${Math.round(minutes / 1440)} d ago`;
}

function statusText(session: SessionRow): string {
  if (session.status === "replied" || session.status === "done") {
    return "Done";
  }
  if (session.status === "error" || session.status === "failed") {
    return "Failed";
  }
  if (session.status === "interrupted") {
    return "Interrupted";
  }
  if (session.status === "cancelled") {
    return "Cancelled";
  }
  return session.status ? session.status.replace(/_/g, " ") : "Idle";
}

export function ActivityPanel(props: { model: AppModel; tick: () => number }) {
  const model = props.model;
  const filter = signal<ActivityFilter>("running");
  const now = signal(Math.floor(Date.now() / 1000));
  const sinceBySession = new Map<string, number>();
  let initialised = false;

  const snapshot = () => model.state();

  const allSessions = () => {
    const found = new Set<string>();
    const rows: SessionRow[] = [];
    for (const project of snapshot().projects) {
      for (const session of project.sessions) {
        if (!found.has(session.id)) {
          found.add(session.id);
          rows.push(session);
        }
      }
    }
    for (const session of snapshot().sessions) {
      if (!found.has(session.id)) {
        found.add(session.id);
        rows.push(session);
      }
    }
    return rows;
  };

  const runningSessions = () => allSessions().filter(isRunningSession);
  const failedSessions = () =>
    allSessions().filter((session) => isFailed(session) && isUnread(session));
  const unreadSessions = () => allSessions().filter(isUnread);

  const matches = (session: SessionRow) => {
    switch (filter()) {
      case "running":
        return isRunningSession(session);
      case "failed":
        return isFailed(session) && isUnread(session);
      case "unread":
        return isUnread(session);
      default:
        return true;
    }
  };

  const visible = () => allSessions().filter(matches);

  effect(() => {
    const timer = setInterval(() => {
      now.set(Math.floor(Date.now() / 1000));
    }, 1000);
    return () => clearInterval(timer);
  });

  effect(() => {
    props.tick();
    const running = runningSessions().length;
    const unread = unreadSessions().length;
    if (initialised) {
      return;
    }
    initialised = true;
    if (running === 0 && unread > 0) {
      filter.set("unread");
    }
  });

  const projectName = (session: SessionRow) => {
    for (const project of snapshot().projects) {
      if (project.sessions.some((row) => row.id === session.id)) {
        return project.name || project.cwd;
      }
    }
    return "";
  };

  const sinceFor = (session: SessionRow) => {
    const existing = sinceBySession.get(session.id);
    if (existing !== undefined) {
      return existing;
    }
    const since = updatedSeconds(session.updatedAt) || Math.floor(Date.now() / 1000);
    sinceBySession.set(session.id, since);
    return since;
  };

  const unreadMessage = (session: SessionRow) => {
    const message = snapshot().inbox.messages.find(
      (item) => item.sessionId === session.id && item.unread,
    );
    return message?.body ?? null;
  };

  const progressText = (session: SessionRow) => {
    if (session.id !== snapshot().activeId) {
      return "Working in another window";
    }
    const events = snapshot().events;
    for (let index = events.length - 1; index >= 0; index -= 1) {
      const event = events[index];
      if (event.kind === "tool" && event.running) {
        return event.description || event.command || "Responding";
      }
    }
    return "Responding";
  };

  const openSession = (session: SessionRow) => {
    markSeen(session.id);
    model.selectSession(session.id);
  };

  const review = (sessions: SessionRow[]) => {
    if (sessions.length === 0) {
      return;
    }
    const before = sessions.map(
      (session) => [session.id, seenValue(session.id)] as const,
    );
    for (const session of sessions) {
      markSeen(session.id);
    }
    model.toast(
      sessions.length === 1
        ? "Marked as reviewed"
        : `${sessions.length} marked as reviewed`,
      {
        label: "Undo",
        run: () => {
          for (const [id, at] of before) {
            unmarkSeen(id, at);
          }
        },
      },
    );
  };

  const tabs = (): { id: ActivityFilter; label: string; count: number }[] => [
    { id: "running", label: "Running", count: runningSessions().length },
    { id: "failed", label: "Failed", count: failedSessions().length },
    { id: "unread", label: "Needs review", count: unreadSessions().length },
    { id: "all", label: "All", count: allSessions().length },
  ];

  return (
    <View testID="activity-panel" class="flex w-full min-w-0 flex-col gap-2">
      <View class="flex w-full min-w-0 flex-col gap-1">
        <View
          role="tablist"
          accessibilityLabel="Activity filters"
          class="flex w-full min-w-0 flex-row flex-wrap items-center gap-1"
        >
          {tabs().map((tab, index, list) => (
            <View
              role="tab"
              focusable
              accessibilityLabel={`${tab.label} conversations`}
              accessibilityState={{ selected: filter() === tab.id }}
              onPress={() => filter.set(tab.id)}
              onKeyDown={(event) => {
                if (event.key === "Enter" || event.key === " ") {
                  filter.set(tab.id);
                } else if (event.key === "ArrowRight") {
                  filter.set(list[(index + 1) % list.length].id);
                } else if (event.key === "ArrowLeft") {
                  filter.set(list[(index - 1 + list.length) % list.length].id);
                }
              }}
              class={`flex cursor-pointer flex-row items-center gap-1 border-b-2 px-1.5 py-1.5 font-mono text-xs focus-visible:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary ${
                filter() === tab.id
                  ? "border-b-primary font-bold text-foreground"
                  : "border-b-transparent text-muted-foreground hover:text-foreground"
              }`}
            >
              <Text>{tab.label}</Text>
              <If when={tab.id !== "all" && tab.count > 0}>
                <Badge label={`${tab.count}`} variant="secondary" />
              </If>
            </View>
          ))}
        </View>
        <If when={["failed", "unread"].includes(filter()) && visible().length > 0}>
          <View class="flex w-full justify-end">
            <Button
              label="Mark all reviewed"
              variant="ghost"
              size="xs"
              onPress={() => review(visible())}
            />
          </View>
        </If>
      </View>

      <If when={visible().length === 0}>
        <EmptyState
          icon="inbox"
          title={
            filter() === "running"
              ? "Nothing running"
              : filter() === "failed"
                ? "Nothing failed"
                : filter() === "unread"
                  ? "All caught up"
                  : "No conversations"
          }
          description={
            filter() === "running"
              ? "Conversations that are working appear here, with what they are doing."
              : filter() === "all"
                ? null
                : "Reviewed ones leave this list; All still has them."
          }
        />
      </If>

      <View class="flex w-full min-w-0 flex-col gap-2">
        {visible().map((session) => {
          const running = isRunningSession(session);
          const failed = isFailed(session);
          const unread = isUnread(session);
          const project = projectName(session);
          const updated = updatedSeconds(session.updatedAt);
          const message = running ? null : unreadMessage(session);
          if (!running) {
            sinceBySession.delete(session.id);
          }
          return (
            <View
              testID={`activity-card-${session.id}`}
              class="flex w-full min-w-0 flex-col gap-1 border border-border bg-background p-2.5"
            >
              <View
                role="button"
                focusable
                accessibilityLabel={`Open ${session.title || "untitled conversation"}`}
                onPress={() => openSession(session)}
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    openSession(session);
                  }
                }}
                class="flex w-full min-w-0 cursor-pointer flex-col gap-1"
              >
                <View class="flex w-full min-w-0 flex-row items-center gap-2">
                  <View class="flex w-4 shrink-0 items-center justify-center">
                    <If when={running}>
                      <Text class="font-mono text-[13px] text-primary">●</Text>
                    </If>
                    <If when={failed}>
                      <Text class="font-mono text-[13px] text-destructive">×</Text>
                    </If>
                    <If when={!running && !failed && unread}>
                      <Text class="font-mono text-[13px] text-primary">○</Text>
                    </If>
                  </View>
                  <View class="flex min-w-0 flex-1 flex-col gap-0.5">
                    <Text class="min-w-0 truncate font-mono text-xs font-bold text-foreground">
                      {session.title || "(no title)"}
                    </Text>
                    <Text class="min-w-0 truncate font-mono text-[11px] text-muted-foreground">
                      {[project || "No project", session.branch, session.model]
                        .filter(Boolean)
                        .join(" · ")}
                    </Text>
                  </View>
                  <If when={running}>
                    <Text class="shrink-0 font-mono text-[11px] tabular-nums text-muted-foreground">
                      {clockText(now() - sinceFor(session))}
                    </Text>
                  </If>
                  <If when={!running && updated > 0}>
                    <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                      {agoText(updated, now())}
                    </Text>
                  </If>
                </View>
                <If when={running}>
                  <View class="flex min-w-0 flex-row items-center gap-1.5 pl-6">
                    <ShimmerLabel
                      label={progressText(session)}
                      state="running"
                      accessibilityLabel={progressText(session)}
                    />
                  </View>
                </If>
                <If when={!running}>
                  <Text
                    class={`min-w-0 pl-6 font-mono text-[11px] ${
                      failed ? "text-destructive" : "text-muted-foreground"
                    }`}
                  >
                    {statusText(session)}
                  </Text>
                </If>
                <If when={(message ?? "").length > 0}>
                  <Text class="min-w-0 pl-6 font-mono text-[11px] text-muted-foreground">
                    {message ?? ""}
                  </Text>
                </If>
              </View>
              <If when={running || unread}>
                <View class="flex w-full flex-row items-center justify-end gap-1.5 pl-6">
                  <If when={running}>
                    <Button
                      label={
                        session.id === snapshot().activeId ? "Stop" : "Running elsewhere"
                      }
                      variant="outline"
                      size="xs"
                      disabled={
                        session.id !== snapshot().activeId || snapshot().cancelling
                      }
                      onPress={() => model.cancelRun()}
                    />
                  </If>
                  <If when={!running && unread}>
                    <Button
                      label="Mark reviewed"
                      variant="outline"
                      size="xs"
                      icon="check"
                      onPress={() => review([session])}
                    />
                  </If>
                </View>
              </If>
            </View>
          );
        })}
      </View>
    </View>
  );
}

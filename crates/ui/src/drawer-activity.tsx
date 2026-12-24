import { effect, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Badge, Button, PixelIcon, ShimmerLabel } from "nsh-glyph";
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
    return t("drawer.activity.clock.seconds", { seconds: total });
  }
  if (total < 3600) {
    return `${Math.floor(total / 60)}:${pad(total % 60)}`;
  }
  return `${Math.floor(total / 3600)}:${pad(Math.floor(total / 60) % 60)}:${pad(total % 60)}`;
}

function agoText(updated: number, now: number): string {
  const minutes = Math.round(Math.max(now - updated, 0) / 60);
  if (minutes < 1) {
    return t("drawer.activity.ago.just_now");
  }
  if (minutes < 60) {
    return t("drawer.activity.ago.minutes", { minutes });
  }
  if (minutes < 1440) {
    return t("drawer.activity.ago.hours", { hours: Math.round(minutes / 60) });
  }
  return t("drawer.activity.ago.days", { days: Math.round(minutes / 1440) });
}

function statusText(session: SessionRow): string {
  if (session.status === "replied" || session.status === "done") {
    return t("drawer.activity.status.done");
  }
  if (session.status === "error" || session.status === "failed") {
    return t("drawer.activity.status.failed");
  }
  if (session.status === "interrupted") {
    return t("drawer.activity.status.interrupted");
  }
  if (session.status === "cancelled") {
    return t("drawer.activity.status.cancelled");
  }
  return session.status ? session.status.replace(/_/g, " ") : t("drawer.activity.status.idle");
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
    for (const session of snapshot().attentionSessions ?? []) {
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
    for (const project of snapshot().projectCatalog) {
      if (project.cwd === session.cwd) {
        return project.name || project.cwd;
      }
    }
    return session.cwd.split("/").filter(Boolean).pop() ?? session.cwd;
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
      return t("drawer.activity.progress.running_background");
    }
    const events = snapshot().events;
    for (let index = events.length - 1; index >= 0; index -= 1) {
      const event = events[index];
      if (event.kind === "tool" && event.running) {
        return event.description || event.command || t("drawer.activity.progress.responding");
      }
    }
    return t("drawer.activity.progress.responding");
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
        ? t("drawer.activity.toast.reviewed_one")
        : t("drawer.activity.toast.reviewed_many", { count: sessions.length }),
      {
        label: t("drawer.activity.toast.undo"),
        run: () => {
          for (const [id, at] of before) {
            unmarkSeen(id, at);
          }
        },
      },
    );
  };

  const tabs = (): { id: ActivityFilter; label: string; count: number; icon: string }[] => [
    { id: "running", label: t("drawer.activity.filter.running"), count: runningSessions().length, icon: "play" },
    { id: "failed", label: t("drawer.activity.filter.failed"), count: failedSessions().length, icon: "square-alert" },
    { id: "unread", label: t("drawer.activity.filter.needs_review"), count: unreadSessions().length, icon: "inbox" },
    { id: "all", label: t("drawer.activity.filter.all"), count: allSessions().length, icon: "layout" },
  ];

  return (
    <View testID="activity-panel" class="flex w-full min-w-0 flex-col gap-2">
      <View class="flex w-full min-w-0 flex-col gap-1">
        <View
          role="tablist"
          accessibilityLabel={t("drawer.activity.filter.accessibility")}
          class="flex w-full min-w-0 flex-row flex-wrap items-center gap-1"
        >
          {tabs().map((tab, index, list) => (
            <View
              role="tab"
              focusable
              accessibilityLabel={t("drawer.activity.tab_accessibility", { label: tab.label })}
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
              class={`flex cursor-pointer flex-row items-center gap-1 border-b-2 p-2 font-mono text-meta focus-visible:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring ${
                filter() === tab.id
                  ? "border-b-primary font-bold text-foreground"
                  : "border-b-transparent text-muted-foreground hover:text-foreground"
              }`}
            >
              <PixelIcon
                name={tab.icon}
                size="xs"
                tone={filter() === tab.id ? "primary" : "muted"}
              />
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
              label={t("drawer.activity.action.mark_all_reviewed")}
              icon="check"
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
              ? t("drawer.activity.empty.running_title")
              : filter() === "failed"
                ? t("drawer.activity.empty.failed_title")
                : filter() === "unread"
                  ? t("drawer.activity.empty.caught_up_title")
                  : t("drawer.activity.empty.none_title")
          }
          description={
            filter() === "running"
              ? t("drawer.activity.empty.running_description")
              : filter() === "all"
                ? null
                : t("drawer.activity.empty.reviewed_description")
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
              class="flex w-full min-w-0 flex-col gap-1 border border-border bg-background p-3"
            >
              <View
                role="button"
                focusable
                accessibilityLabel={t("drawer.activity.open_accessibility", {
                  title: session.title || t("drawer.activity.untitled"),
                })}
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
                      <Text class="font-mono text-body text-accent-foreground">●</Text>
                    </If>
                    <If when={failed}>
                      <Text class="font-mono text-body text-destructive">×</Text>
                    </If>
                    <If when={!running && !failed && unread}>
                      <Text class="font-mono text-body text-accent-foreground">○</Text>
                    </If>
                  </View>
                  <View class="flex min-w-0 flex-1 flex-col gap-1">
                    <Text class="min-w-0 truncate font-mono text-meta font-bold text-foreground">
                      {session.title || t("drawer.activity.no_title")}
                    </Text>
                    <Text class="min-w-0 truncate font-mono text-meta text-muted-foreground">
                      {[project || t("drawer.activity.no_project"), session.branch, session.model]
                        .filter(Boolean)
                        .join(" · ")}
                    </Text>
                  </View>
                  <If when={running}>
                    <Text class="shrink-0 font-mono text-meta tabular-nums text-muted-foreground">
                      {clockText(now() - sinceFor(session))}
                    </Text>
                  </If>
                  <If when={!running && updated > 0}>
                    <Text class="shrink-0 font-mono text-meta text-muted-foreground">
                      {agoText(updated, now())}
                    </Text>
                  </If>
                </View>
                <If when={running}>
                  <View class="flex min-w-0 flex-row items-center gap-2 pl-6">
                    <ShimmerLabel
                      label={progressText(session)}
                      state="running"
                      accessibilityLabel={progressText(session)}
                    />
                  </View>
                </If>
                <If when={!running}>
                  <Text
                    class={`min-w-0 pl-6 font-mono text-meta ${
                      failed ? "text-destructive" : "text-muted-foreground"
                    }`}
                  >
                    {statusText(session)}
                  </Text>
                </If>
                <If when={(message ?? "").length > 0}>
                  <Text class="min-w-0 pl-6 font-mono text-meta text-muted-foreground">
                    {message ?? ""}
                  </Text>
                </If>
              </View>
              <If when={running || unread}>
                <View class="flex w-full flex-row items-center justify-end gap-2 pl-6">
                  <If when={running}>
                    <Button
                      testID={`activity-stop-${session.id}`}
                      label={t("drawer.activity.action.stop")}
                      icon="close"
                      variant="outline"
                      size="xs"
                      disabled={session.cancelling === true}
                      onPress={() => model.cancelRun(session.id)}
                    />
                  </If>
                  <If when={!running && unread}>
                    <Button
                      label={t("drawer.activity.action.mark_reviewed")}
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

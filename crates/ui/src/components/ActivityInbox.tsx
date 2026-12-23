import { signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import {
  Badge,
  Button,
  Spinner,
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

export type ActivityKind = "running" | "unread" | "failed" | "idle";

export interface ActivityItem {
  id: string;
  title: string;
  project: string;
  body?: string | null;
  kind: ActivityKind;
  meta?: string | null;
  read?: boolean;
  canStop?: boolean;
  canOpen?: boolean;
  hasError?: boolean;
  reason?: string | null;
}

export interface ActivityInboxProps {
  items: Readable<ActivityItem[]>;
  canAct?: Readable<boolean>;
  onOpen?: (activity: ActivityItem) => void;
  onStop?: (activity: ActivityItem) => void;
  onMarkRead?: (activity: ActivityItem) => void;
  onOpenError?: (activity: ActivityItem) => void;
}

function isRunning(item: ActivityItem): boolean {
  return item.kind === "running";
}

function isUnread(item: ActivityItem): boolean {
  return item.kind === "unread" || item.read === false;
}

function isFailed(item: ActivityItem): boolean {
  return item.kind === "failed";
}

function oneLine(value: string): string {
  return value.replace(/\s+/g, " ").trim();
}

function hasBody(item: ActivityItem): boolean {
  return (item.body ?? "").trim().length > 0;
}

export function ActivityInbox(props: ActivityInboxProps) {
  const items = () => read(props.items);
  const canAct = () => read(props.canAct ?? true);
  const running = () => items().filter(isRunning);
  const unread = () => items().filter(isUnread);
  const failed = () => items().filter(isFailed);
  const expanded = signal<Record<string, boolean>>({});
  const toggleExpanded = (id: string) => {
    expanded.set({ ...expanded(), [id]: expanded()[id] !== true });
  };

  const visible = (filter: "all" | "running" | "unread" | "failed") => {
    switch (filter) {
      case "running":
        return running();
      case "unread":
        return unread();
      case "failed":
        return failed();
      case "all":
        return items();
    }
  };

  const renderItems = (filter: "all" | "running" | "unread" | "failed") => {
    const list = visible(filter);
    if (list.length === 0) {
      return (
        <Text class="px-3 py-4 font-mono text-meta text-muted-foreground">
          {t("components.activity_inbox.empty")}
        </Text>
      );
    }
    return (
      <View class="flex w-full min-w-0 flex-col">
        {list.map((item) => (
          <View
            class={`flex w-full min-w-0 flex-col gap-1 border-b border-l-2 border-border px-3 py-2 last:border-b-0 ${
              isUnread(item) ? "border-l-primary" : "border-l-transparent"
            }`}
          >
            <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
              {isRunning(item) ? (
                <Spinner
                  variant="matrix"
                  size="sm"
                  accessibilityLabel={t("components.activity_inbox.accessibility.running")}
                />
              ) : (
                <Text
                  class={`font-mono text-meta font-bold ${
                    isFailed(item)
                      ? "text-destructive"
                      : isUnread(item)
                        ? "text-foreground"
                        : "text-muted-foreground"
                  }`}
                >
                  {isFailed(item) ? "!" : isUnread(item) ? "●" : "○"}
                </Text>
              )}
              <Text class="min-w-0 flex-1 truncate font-mono text-meta font-bold text-foreground">
                {item.title}
              </Text>
              <If when={(item.meta ?? "").length > 0}>
                <Text class="shrink-0 font-mono text-meta text-muted-foreground">
                  {item.meta ?? ""}
                </Text>
              </If>
              <If when={isFailed(item)}>
                <Badge
                  label={t("components.activity_inbox.badge.failed")}
                  variant="destructive"
                  dot
                />
              </If>
              <If when={isRunning(item)}>
                <Badge
                  label={t("components.activity_inbox.badge.running")}
                  variant="accent"
                  dot
                />
              </If>
              <If when={isUnread(item) && !isRunning(item) && !isFailed(item)}>
                <Badge
                  label={t("components.activity_inbox.badge.unread")}
                  variant="outline"
                  dot
                />
              </If>
            </View>
            <Text class="truncate font-mono text-meta text-muted-foreground">
              {item.project}
            </Text>
            <If when={hasBody(item)}>
              <View class="flex w-full min-w-0 flex-row items-start gap-2">
                <Text
                  testID={`activity-body-${item.id}`}
                  class={
                    expanded()[item.id] === true
                      ? "min-w-0 flex-1 font-mono text-body leading-relaxed text-foreground"
                      : "min-w-0 flex-1 truncate font-mono text-meta text-muted-foreground"
                  }
                >
                  {expanded()[item.id] === true
                    ? (item.body ?? "").trim()
                    : oneLine(item.body ?? "")}
                </Text>
                <View
                  role="button"
                  focusable
                  accessibilityLabel={
                    expanded()[item.id] === true
                      ? t("components.activity_inbox.body_collapse_accessible", {
                          title: item.title,
                        })
                      : t("components.activity_inbox.body_expand_accessible", {
                          title: item.title,
                        })
                  }
                  accessibilityState={{ expanded: expanded()[item.id] === true }}
                  captureKeys="all"
                  onPress={() => toggleExpanded(item.id)}
                  onKeyDown={(event) => {
                    if (event.isComposing) {
                      return;
                    }
                    if (event.key === "Enter" || event.key === " ") {
                      toggleExpanded(item.id);
                    }
                  }}
                  class="flex min-h-6 shrink-0 cursor-pointer flex-row items-center gap-1 font-mono text-meta text-muted-foreground hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                >
                  <Text class="font-mono text-meta text-muted-foreground">
                    {expanded()[item.id] === true ? "▾" : "▸"}
                  </Text>
                  <Text class="font-mono text-meta text-muted-foreground">
                    {expanded()[item.id] === true
                      ? t("components.activity_inbox.body_collapse")
                      : t("components.activity_inbox.body_expand")}
                  </Text>
                </View>
              </View>
            </If>
            <If when={(item.reason ?? "").length > 0}>
              <Text class="font-mono text-meta text-destructive">
                {item.reason ?? ""}
              </Text>
            </If>
            <View class="flex w-full min-w-0 flex-row flex-wrap items-center justify-end gap-2">
              <If when={props.onOpen !== undefined && item.canOpen !== false}>
                <Button
                  label={t("components.activity_inbox.action.open")}
                  icon="eye"
                  variant="outline"
                  size="xs"
                  disabled={!canAct()}
                  accessibilityLabel={t("components.activity_inbox.action.open_accessibility", {
                    title: item.title,
                  })}
                  onPress={() => props.onOpen?.(item)}
                />
              </If>
              <If when={isRunning(item) && props.onStop !== undefined}>
                <Button
                  label={t("components.activity_inbox.action.stop")}
                  icon="close"
                  variant="outline"
                  size="xs"
                  disabled={!canAct() || item.canStop === false}
                  accessibilityLabel={t("components.activity_inbox.action.stop_accessibility", {
                    title: item.title,
                  })}
                  accessibilityHint={item.reason ?? undefined}
                  onPress={() => props.onStop?.(item)}
                />
              </If>
              <If
                when={
                  isUnread(item) &&
                  !isRunning(item) &&
                  props.onMarkRead !== undefined
                }
              >
                <Button
                  label={t("components.activity_inbox.action.mark_read")}
                  icon="check"
                  variant="ghost"
                  size="xs"
                  disabled={!canAct()}
                  accessibilityLabel={t(
                    "components.activity_inbox.action.mark_read_accessibility",
                    { title: item.title },
                  )}
                  onPress={() => props.onMarkRead?.(item)}
                />
              </If>
              <If
                when={
                  isFailed(item) &&
                  item.hasError !== false &&
                  props.onOpenError !== undefined
                }
              >
                <Button
                  label={t("components.activity_inbox.action.error_output")}
                  icon="file-text"
                  variant="ghost"
                  size="xs"
                  disabled={!canAct()}
                  accessibilityLabel={t(
                    "components.activity_inbox.action.error_output_accessibility",
                    { title: item.title },
                  )}
                  onPress={() => props.onOpenError?.(item)}
                />
              </If>
            </View>
          </View>
        ))}
      </View>
    );
  };

  return (
    <View testID="activity-inbox" class="flex w-full min-w-0 flex-col gap-2">
      <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
        <Text class="font-mono text-meta font-bold text-muted-foreground">
          {t("components.activity_inbox.title")}
        </Text>
        <View class="flex-1" />
        <If when={items().length > 0}>
          <Badge
            label={t("components.activity_inbox.sessions_count", {
              count: items().length,
            })}
            variant="outline"
          />
        </If>
      </View>
      <If when={!canAct()}>
        <Text class="font-mono text-meta text-muted-foreground">
          {t("components.activity_inbox.read_only")}
        </Text>
      </If>
      <Tabs defaultValue="all">
        <TabsList
          variant="line"
          accessibilityLabel={t("components.activity_inbox.filters_accessibility")}
        >
          <TabsTrigger
            value="all"
            label={t("components.activity_inbox.tab.all", {
              count: items().length,
            })}
          />
          <TabsTrigger
            value="running"
            label={t("components.activity_inbox.tab.running", {
              count: running().length,
            })}
          />
          <TabsTrigger
            value="unread"
            label={t("components.activity_inbox.tab.unread", {
              count: unread().length,
            })}
          />
          <TabsTrigger
            value="failed"
            label={t("components.activity_inbox.tab.failed", {
              count: failed().length,
            })}
          />
        </TabsList>
        <TabsContent value="all">
          <View class="flex w-full min-w-0 flex-col gap-1 pt-2">
            <If when={running().length > 0}>
              <Text class="px-3 font-mono text-meta font-bold text-muted-foreground">
                {t("components.activity_inbox.section.running", {
                  count: running().length,
                })}
              </Text>
              {renderItems("running")}
            </If>
            <If when={unread().length > 0}>
              <Text class="px-3 pt-1 font-mono text-meta font-bold text-muted-foreground">
                {t("components.activity_inbox.section.unread", {
                  count: unread().length,
                })}
              </Text>
              {renderItems("unread")}
            </If>
            <If when={failed().length > 0}>
              <Text class="px-3 pt-1 font-mono text-meta font-bold text-muted-foreground">
                {t("components.activity_inbox.section.failed", {
                  count: failed().length,
                })}
              </Text>
              {renderItems("failed")}
            </If>
            <If when={items().length === 0}>{renderItems("all")}</If>
          </View>
        </TabsContent>
        <TabsContent value="running">
          <View class="pt-2">{renderItems("running")}</View>
        </TabsContent>
        <TabsContent value="unread">
          <View class="pt-2">{renderItems("unread")}</View>
        </TabsContent>
        <TabsContent value="failed">
          <View class="pt-2">{renderItems("failed")}</View>
        </TabsContent>
      </Tabs>
    </View>
  );
}

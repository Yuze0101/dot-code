import { t } from "nsh/i18n";
import { signal, Text, View } from "nsh";
import {
  Badge,
  Button,
  Switch,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

export type IntegrationKind = "mcp" | "skill";
export type IntegrationStatus = "enabled" | "disabled" | "pending_auth" | "error";

export interface IntegrationItem {
  id: string;
  name: string;
  kind: IntegrationKind;
  enabled: boolean;
  status?: IntegrationStatus;
  toolCount?: number | null;
  source?: string | null;
  authLabel?: string | null;
  error?: string | null;
  tools?: string[];
  saving?: boolean;
}

export interface IntegrationListProps {
  items: Readable<IntegrationItem[]>;
  canEdit?: Readable<boolean>;
  canAdd?: Readable<boolean>;
  addReason?: string | null;
  rollbackError?: Readable<string | null>;
  onToggle?: (
    id: string,
    enabled: boolean,
  ) => string | null | void | Promise<string | null | void>;
  onConnect?: (id: string) => void;
  onRetry?: (id: string) => void;
  onAdd?: () => void;
  onToolPress?: (id: string, tool: string) => void;
}

function redactSecrets(text: string): string {
  return text
    .replace(/\bsk-[A-Za-z0-9_-]{8,}\b/g, "[REDACTED]")
    .replace(/\bghp_[A-Za-z0-9]{10,}\b/g, "[REDACTED]")
    .replace(/\b(Bearer\s+)[A-Za-z0-9._~+/-]+=*/gi, "$1[REDACTED]")
    .replace(
      /\b(api[_-]?key|token|secret|password)\s*[=:]\s*\S+/gi,
      "$1=[REDACTED]",
    );
}

function effectiveStatus(item: IntegrationItem): IntegrationStatus {
  if ((item.error ?? "").length > 0) {
    return "error";
  }
  if (item.status !== undefined) {
    return item.status;
  }
  return item.enabled ? "enabled" : "disabled";
}

function statusMark(status: IntegrationStatus): string {
  switch (status) {
    case "enabled":
      return "●";
    case "disabled":
      return "○";
    case "pending_auth":
      return "[~]";
    case "error":
      return "[!]";
  }
}

function statusTone(status: IntegrationStatus): string {
  switch (status) {
    case "enabled":
      return "text-accent-foreground";
    case "disabled":
      return "text-muted-foreground";
    case "pending_auth":
      return "text-accent-foreground";
    case "error":
      return "text-destructive";
  }
}

export function IntegrationList(props: IntegrationListProps) {
  const items = () => read(props.items);
  const canEdit = () => read(props.canEdit ?? true);
  const canAdd = () => read(props.canAdd ?? true);
  const rollbackError = () => read(props.rollbackError ?? null);
  const expanded = signal<Record<string, boolean>>({});
  const saving = signal<Record<string, boolean>>({});
  const errors = signal<Record<string, string>>({});
  const toggleExpanded = (id: string) => {
    expanded.set({ ...expanded(), [id]: expanded()[id] !== true });
  };
  const updateToggle = (
    id: string,
    result: string | null | void | Promise<string | null | void>,
  ) => {
    const finish = (error: string | null | void) => {
      const nextSaving = { ...saving() };
      delete nextSaving[id];
      saving.set(nextSaving);
      const nextErrors = { ...errors() };
      if (typeof error === "string" && error.length > 0) {
        nextErrors[id] = redactSecrets(error);
      } else {
        delete nextErrors[id];
      }
      errors.set(nextErrors);
    };
    if (result instanceof Promise) {
      Promise.resolve(result)
        .then((value) => finish(value))
        .catch((error: unknown) =>
          finish(error instanceof Error ? error.message : String(error)),
        );
      return;
    }
    finish(result);
  };
  const requestToggle = (item: IntegrationItem, enabled: boolean) => {
    if (props.onToggle === undefined) {
      return;
    }
    const nextErrors = { ...errors() };
    delete nextErrors[item.id];
    errors.set(nextErrors);
    saving.set({ ...saving(), [item.id]: true });
    const result = props.onToggle(item.id, enabled);
    updateToggle(item.id, result);
  };

  return (
    <View
      testID="integration-list"
      class="flex w-full min-w-0 flex-col bg-background text-foreground"
    >
      <If when={items().length === 0}>
        <View class="flex w-full min-w-0 flex-col gap-1 px-2 py-3">
          <Text class="font-mono text-meta text-muted-foreground">
            {t("components.integration_list.empty")}
          </Text>
          <View class="flex flex-row flex-wrap items-center gap-2">
            <Button
              label={t("components.integration_list.add")}
              variant="outline"
              size="xs"
              icon="plus"
              disabled={!canAdd() || props.onAdd === undefined}
              accessibilityLabel={t(
                "components.integration_list.add_accessible",
              )}
              accessibilityHint={
                !canAdd()
                  ? props.addReason ??
                    t("components.integration_list.add_no_capability_hint")
                  : props.onAdd === undefined
                    ? t("components.integration_list.add_no_entry_hint")
                    : undefined
              }
              onPress={props.onAdd}
            />
            <If when={!canAdd()}>
              <Text class="font-mono text-meta text-muted-foreground">
                {props.addReason ??
                  t("components.integration_list.add_unavailable_capability")}
              </Text>
            </If>
            <If when={canAdd() && props.onAdd === undefined}>
              <Text class="font-mono text-meta text-muted-foreground">
                {t("components.integration_list.add_unavailable_entry")}
              </Text>
            </If>
          </View>
        </View>
      </If>

      <View class="flex w-full min-w-0 flex-col">
        {items().map((item) => {
          const status = effectiveStatus(item);
          const isSaving = item.saving === true || saving()[item.id] === true;
          const error = errors()[item.id] ?? (status === "error" ? item.error : null);
          const tools = item.tools ?? [];
          const isOpen = expanded()[item.id] === true;
          return (
            <View
              testID={`integration-${item.id}`}
              class="flex w-full min-w-0 flex-col border-b border-border last:border-b-0"
            >
              <View class="flex min-h-9 w-full min-w-0 flex-row flex-wrap items-center gap-2 p-2">
                <Text
                  class={`shrink-0 font-mono text-meta font-bold ${statusTone(
                    status,
                  )}`}
                >
                  {statusMark(status)}
                </Text>
                <Text class="min-w-0 shrink truncate font-mono text-body font-bold text-foreground">
                  {item.name}
                </Text>
                <If when={item.kind === "skill"}>
                  <Badge
                    label={t("components.integration_list.skill_badge")}
                    variant="outline"
                  />
                </If>
                <If when={item.toolCount !== null && item.toolCount !== undefined}>
                  <Text class="shrink-0 font-mono text-meta text-muted-foreground">
                    {item.toolCount === 1
                      ? t("components.integration_list.tool_count_one")
                      : t("components.integration_list.tool_count_many", {
                          count: item.toolCount ?? 0,
                        })}
                  </Text>
                </If>
                <Text class="min-w-0 flex-1 truncate font-mono text-meta text-muted-foreground">
                  {status === "pending_auth"
                    ? item.authLabel ??
                      t("components.integration_list.status_pending_auth")
                    : status === "error"
                      ? t("components.integration_list.status_error")
                      : status === "enabled"
                        ? item.kind === "skill"
                          ? item.source ??
                            t("components.integration_list.status_enabled_skill")
                          : t("components.integration_list.status_authenticated")
                        : item.source ??
                          t("components.integration_list.status_disabled")}
                </Text>
                <If when={isSaving}>
                  <Text class="font-mono text-meta text-muted-foreground">
                    {t("components.integration_list.saving")}
                  </Text>
                </If>
                <If when={tools.length > 0}>
                  <Button
                    label={
                      isOpen
                        ? t("components.integration_list.tools_collapse")
                        : t("components.integration_list.tools_button")
                    }
                    variant="ghost"
                    size="xs"
                    icon={isOpen ? "chevron-up" : "chevron-down"}
                    accessibilityLabel={
                      isOpen
                        ? t(
                            "components.integration_list.tools_collapse_accessible",
                            { name: item.name },
                          )
                        : t(
                            "components.integration_list.tools_expand_accessible",
                            { name: item.name },
                          )
                    }
                    onPress={() => toggleExpanded(item.id)}
                  />
                </If>
                <If when={status === "pending_auth"}>
                  <Button
                    label={
                      item.authLabel ??
                      t("components.integration_list.action_auth")
                    }
                    variant="outline"
                    size="xs"
                    icon="link"
                    disabled={props.onConnect === undefined}
                    accessibilityLabel={t(
                      "components.integration_list.auth_accessible",
                      { name: item.name },
                    )}
                    accessibilityHint={
                      props.onConnect === undefined
                        ? t(
                            "components.integration_list.auth_unavailable_hint",
                          )
                        : undefined
                    }
                    onPress={() => props.onConnect?.(item.id)}
                  />
                </If>
                <If when={status === "error"}>
                  <Button
                    label={t("components.integration_list.action_retry")}
                    variant="outline"
                    size="xs"
                    icon="refresh"
                    disabled={props.onRetry === undefined || isSaving}
                    accessibilityLabel={t(
                      "components.integration_list.retry_accessible",
                      { name: item.name },
                    )}
                    accessibilityHint={
                      props.onRetry === undefined
                        ? t(
                            "components.integration_list.retry_unavailable_hint",
                          )
                        : undefined
                    }
                    onPress={() => props.onRetry?.(item.id)}
                  />
                </If>
                <If when={status === "enabled" || status === "disabled"}>
                  <Switch
                    checked={item.enabled}
                    label={null}
                    accessibilityLabel={t(
                      "components.integration_list.toggle_accessible",
                      { name: item.name },
                    )}
                    disabled={
                      !canEdit() || isSaving || props.onToggle === undefined
                    }
                    onCheckedChange={(event) =>
                      requestToggle(item, event.checked)
                    }
                  />
                </If>
              </View>
              <If when={typeof error === "string" && error.length > 0}>
                <Text class="px-3 pb-2 font-mono text-meta font-bold text-destructive">
                  {`[!] ${error}`}
                </Text>
              </If>
              <If when={isSaving && rollbackError() !== null}>
                <Text class="px-3 pb-2 font-mono text-meta text-muted-foreground">
                  {`[~] ${rollbackError() ?? ""}`}
                </Text>
              </If>
              <If when={status === "pending_auth" && props.onConnect === undefined}>
                <Text class="px-3 pb-2 font-mono text-meta text-muted-foreground">
                  {t("components.integration_list.auth_unavailable_text")}
                </Text>
              </If>
              <If when={status === "error" && props.onRetry === undefined}>
                <Text class="px-3 pb-2 font-mono text-meta text-muted-foreground">
                  {t("components.integration_list.retry_unavailable_text")}
                </Text>
              </If>
              <If
                when={
                  (status === "enabled" || status === "disabled") &&
                  (!canEdit() || props.onToggle === undefined)
                }
              >
                <Text class="px-3 pb-2 font-mono text-meta text-muted-foreground">
                  {!canEdit()
                    ? t("components.integration_list.toggle_readonly")
                    : t("components.integration_list.toggle_unavailable")}
                </Text>
              </If>
              <If when={isOpen && tools.length > 0}>
                <View class="flex w-full min-w-0 flex-col border-t border-border bg-secondary px-3 py-2">
                  {tools.map((tool) => (
                    <View
                      role={props.onToolPress !== undefined ? "button" : "group"}
                      focusable={props.onToolPress !== undefined}
                      accessibilityLabel={t(
                        "components.integration_list.tool_accessible",
                        { tool },
                      )}
                      captureKeys="all"
                      onPress={() => props.onToolPress?.(item.id, tool)}
                      onKeyDown={(event) => {
                        if (
                          props.onToolPress !== undefined &&
                          (event.key === "Enter" || event.key === " ")
                        ) {
                          props.onToolPress?.(item.id, tool);
                        }
                      }}
                      class={`flex min-h-7 w-full min-w-0 flex-row items-center gap-2 font-mono text-meta text-foreground ${
                        props.onToolPress !== undefined
                          ? "cursor-pointer hover:bg-card focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                          : ""
                      }`}
                    >
                      <Text class="font-mono text-meta text-muted-foreground">›</Text>
                      <Text class="min-w-0 flex-1 truncate font-mono text-meta">{tool}</Text>
                    </View>
                  ))}
                </View>
              </If>
            </View>
          );
        })}
      </View>
    </View>
  );
}

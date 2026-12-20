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
      return "text-primary";
    case "disabled":
      return "text-muted-foreground";
    case "pending_auth":
      return "text-primary";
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
          <Text class="font-mono text-[11px] text-muted-foreground">
            尚未接入 MCP 或技能。
          </Text>
          <View class="flex flex-row flex-wrap items-center gap-2">
            <Button
              label={canAdd() ? "添加 MCP / 技能" : "添加 MCP / 技能"}
              variant="outline"
              size="xs"
              icon="plus"
              disabled={!canAdd() || props.onAdd === undefined}
              accessibilityLabel="添加 MCP 或技能"
              accessibilityHint={
                !canAdd()
                  ? props.addReason ?? "当前宿主未提供添加 MCP 或技能的能力"
                  : props.onAdd === undefined
                    ? "宿主未提供添加入口"
                    : undefined
              }
              onPress={props.onAdd}
            />
            <If when={!canAdd()}>
              <Text class="font-mono text-[11px] text-muted-foreground">
                {props.addReason ?? "添加不可用：宿主未提供 MCP 或技能能力。"}
              </Text>
            </If>
            <If when={canAdd() && props.onAdd === undefined}>
              <Text class="font-mono text-[11px] text-muted-foreground">
                添加不可用：宿主未提供添加入口。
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
              <View class="flex min-h-9 w-full min-w-0 flex-row flex-wrap items-center gap-2 px-2 py-1.5">
                <Text
                  class={`shrink-0 font-mono text-[11px] font-bold ${statusTone(
                    status,
                  )}`}
                >
                  {statusMark(status)}
                </Text>
                <Text class="min-w-0 shrink truncate font-mono text-[13px] font-bold text-foreground">
                  {item.name}
                </Text>
                <If when={item.kind === "skill"}>
                  <Badge label="skill" variant="outline" />
                </If>
                <If when={item.toolCount !== null && item.toolCount !== undefined}>
                  <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                    {`· ${item.toolCount} 个工具`}
                  </Text>
                </If>
                <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">
                  {status === "pending_auth"
                    ? item.authLabel ?? "待登录"
                    : status === "error"
                      ? "连接失败"
                      : status === "enabled"
                        ? item.kind === "skill"
                          ? item.source ?? "已启用"
                          : "已认证"
                        : item.source ?? "已停用"}
                </Text>
                <If when={isSaving}>
                  <Text class="font-mono text-[11px] text-muted-foreground">
                    [~] 保存中...
                  </Text>
                </If>
                <If when={tools.length > 0}>
                  <Button
                    label={isOpen ? "收起工具" : "工具"}
                    variant="ghost"
                    size="icon-xs"
                    icon={isOpen ? "chevron-up" : "chevron-down"}
                    accessibilityLabel={
                      isOpen
                        ? `收起 ${item.name} 的工具清单`
                        : `展开 ${item.name} 的工具清单`
                    }
                    onPress={() => toggleExpanded(item.id)}
                  />
                </If>
                <If when={status === "pending_auth"}>
                  <Button
                    label={item.authLabel ?? "去认证"}
                    variant="outline"
                    size="xs"
                    icon="link"
                    disabled={props.onConnect === undefined}
                    accessibilityLabel={`认证 ${item.name}`}
                    accessibilityHint={
                      props.onConnect === undefined
                        ? "认证不可用：宿主未提供认证回调"
                        : undefined
                    }
                    onPress={() => props.onConnect?.(item.id)}
                  />
                </If>
                <If when={status === "error"}>
                  <Button
                    label="重试"
                    variant="outline"
                    size="xs"
                    icon="refresh"
                    disabled={props.onRetry === undefined || isSaving}
                    accessibilityLabel={`重试连接 ${item.name}`}
                    accessibilityHint={
                      props.onRetry === undefined
                        ? "重试不可用：宿主未提供重试回调"
                        : undefined
                    }
                    onPress={() => props.onRetry?.(item.id)}
                  />
                </If>
                <If when={status === "enabled" || status === "disabled"}>
                  <Switch
                    checked={item.enabled}
                    label={null}
                    accessibilityLabel={`切换 ${item.name} 启用状态`}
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
                <Text class="px-3 pb-1.5 font-mono text-[11px] font-bold text-destructive">
                  {`[!] ${error}`}
                </Text>
              </If>
              <If when={isSaving && rollbackError() !== null}>
                <Text class="px-3 pb-1.5 font-mono text-[11px] text-muted-foreground">
                  {`[~] ${rollbackError() ?? ""}`}
                </Text>
              </If>
              <If when={status === "pending_auth" && props.onConnect === undefined}>
                <Text class="px-3 pb-1.5 font-mono text-[11px] text-muted-foreground">
                  去认证不可用：宿主未提供认证回调。
                </Text>
              </If>
              <If when={status === "error" && props.onRetry === undefined}>
                <Text class="px-3 pb-1.5 font-mono text-[11px] text-muted-foreground">
                  重试不可用：宿主未提供重试回调。
                </Text>
              </If>
              <If
                when={
                  (status === "enabled" || status === "disabled") &&
                  (!canEdit() || props.onToggle === undefined)
                }
              >
                <Text class="px-3 pb-1.5 font-mono text-[11px] text-muted-foreground">
                  {!canEdit()
                    ? "开关已置灰：当前为只读。"
                    : "开关不可用：宿主未提供切换回调。"}
                </Text>
              </If>
              <If when={isOpen && tools.length > 0}>
                <View class="flex w-full min-w-0 flex-col border-t border-border bg-secondary px-3 py-1.5">
                  {tools.map((tool) => (
                    <View
                      role={props.onToolPress !== undefined ? "button" : "group"}
                      focusable={props.onToolPress !== undefined}
                      accessibilityLabel={`工具 ${tool}`}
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
                      class={`flex min-h-7 w-full min-w-0 flex-row items-center gap-1.5 font-mono text-[11px] text-foreground ${
                        props.onToolPress !== undefined
                          ? "cursor-pointer hover:bg-card focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                          : ""
                      }`}
                    >
                      <Text class="text-muted-foreground">›</Text>
                      <Text class="min-w-0 flex-1 truncate">{tool}</Text>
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

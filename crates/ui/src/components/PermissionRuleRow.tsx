import { effect, signal, Text, View } from "nsh";
import {
  Badge,
  Button,
  Input,
  NativeSelect,
  type SelectItem,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

export type PermissionRuleAction = "shell" | "read" | "write";
export type PermissionRuleEffect = "allow" | "ask" | "deny";

export interface PermissionRule {
  id: string;
  action: PermissionRuleAction;
  pattern: string;
  effect: PermissionRuleEffect;
  description?: string | null;
  disabled?: boolean;
  saving?: boolean;
  invalidReason?: string | null;
  conflictReason?: string | null;
  draggable?: boolean;
}

export interface PermissionRuleDraft {
  action: PermissionRuleAction;
  pattern: string;
  effect: PermissionRuleEffect;
}

export interface PermissionRuleRowProps {
  rule: Readable<PermissionRule>;
  index: Readable<number>;
  total?: Readable<number>;
  editing?: boolean;
  onEdit?: () => void;
  onSave?: (draft: PermissionRuleDraft) => string | null | void;
  onCancel?: () => void;
  onToggleDisabled?: (disabled: boolean) => void;
  onMove?: (direction: -1 | 1) => void;
  onMoveTo?: (fromId: string, toIndex: number, before: boolean) => void;
  onRemove?: () => void;
  canMoveUp?: boolean;
  canMoveDown?: boolean;
}

const ACTION_OPTIONS: SelectItem[] = [
  { value: "shell", title: "shell" },
  { value: "read", title: "read" },
  { value: "write", title: "write" },
];

const EFFECT_OPTIONS: SelectItem[] = [
  { value: "allow", title: "allow · [OK] 允许" },
  { value: "ask", title: "ask · [?] 询问" },
  { value: "deny", title: "deny · [!] 拒绝" },
];

function effectLabel(effect: PermissionRuleEffect): string {
  switch (effect) {
    case "allow":
      return "[OK] 允许";
    case "ask":
      return "[?] 询问";
    case "deny":
      return "[!] 拒绝";
  }
}

function effectVariant(effect: PermissionRuleEffect) {
  switch (effect) {
    case "allow":
      return "accent" as const;
    case "ask":
      return "outline" as const;
    case "deny":
      return "destructive" as const;
  }
}

export function PermissionRuleRow(props: PermissionRuleRowProps) {
  const rule = () => read(props.rule);
  const index = () => read(props.index);
  const detailOpen = signal(false);
  const draftAction = signal<PermissionRuleAction>(rule().action);
  const draftPattern = signal(rule().pattern);
  const draftEffect = signal<PermissionRuleEffect>(rule().effect);
  const localInvalid = signal<string | null>(null);
  const dragOver = signal<"before" | "after" | null>(null);
  let previousEditing = false;

  effect(() => {
    const next = props.editing === true;
    if (next && !previousEditing) {
      draftAction.set(rule().action);
      draftPattern.set(rule().pattern);
      draftEffect.set(rule().effect);
      localInvalid.set(null);
    }
    previousEditing = next;
  });

  const saveDraft = () => {
    const pattern = draftPattern().trim();
    if (pattern.length === 0) {
      localInvalid.set("规则文本不能为空");
      return;
    }
    const error = props.onSave?.({
      action: draftAction(),
      pattern,
      effect: draftEffect(),
    });
    if (typeof error === "string" && error.length > 0) {
      localInvalid.set(error);
      return;
    }
    localInvalid.set(null);
  };

  const hasDetail = () =>
    (rule().description ?? "").length > 0 ||
    (rule().conflictReason ?? "").length > 0 ||
    (rule().invalidReason ?? "").length > 0;

  const dragPrefix = "permission-rule:";
  const parseDragId = (value: unknown): string | null => {
    if (typeof value !== "string" || !value.startsWith(dragPrefix)) {
      return null;
    }
    return value.slice(dragPrefix.length);
  };
  const canDrag = () =>
    props.onMoveTo !== undefined &&
    props.editing !== true &&
    rule().draggable !== false &&
    rule().saving !== true;
  const canTakeDrop = (value: unknown) => {
    const id = parseDragId(value);
    return (
      id !== null &&
      id !== rule().id &&
      props.onMoveTo !== undefined &&
      props.editing !== true &&
      rule().saving !== true
    );
  };

  return (
    <View
      testID={`permission-rule-${rule().id}`}
      role="group"
      accessibilityLabel={`权限规则 ${index() + 1}：${rule().pattern}`}
      class={`relative flex w-full min-w-0 flex-col border-b border-border last:border-b-0 data-dragging:bg-secondary data-dragging:opacity-60 data-drag-over:bg-secondary ${
        rule().disabled ? "opacity-40" : ""
      }`}
      dragValue={canDrag() ? `${dragPrefix}${rule().id}` : undefined}
      dragPreview={
        <View class="flex w-fit flex-row items-center gap-2 border border-primary bg-background px-2 py-1 font-mono text-xs font-bold text-foreground">
          <Text class="font-mono text-[11px] text-muted-foreground">
            {String(index() + 1).padStart(2, "0")}
          </Text>
          <Text class="font-mono text-xs font-bold text-foreground">
            {rule().pattern}
          </Text>
        </View>
      }
      canDrop={canTakeDrop}
      onDragEnter={(event) => {
        if (canTakeDrop(event.value)) {
          dragOver.set("before");
        }
      }}
      onDragOver={(event) => {
        if (canTakeDrop(event.value)) {
          dragOver.set(event.y < event.height / 2 ? "before" : "after");
        }
      }}
      onDragLeave={() => dragOver.set(null)}
      onDrop={(event) => {
        const from = parseDragId(event.value);
        const before = event.y < event.height / 2;
        dragOver.set(null);
        if (from !== null && from !== rule().id) {
          props.onMoveTo?.(from, index(), before);
        }
      }}
      captureKeys="all"
      onKeyDown={(event) => {
        if (
          event.modifiers.alt &&
          (event.key === "ArrowUp" || event.key === "ArrowDown") &&
          !props.editing
        ) {
          props.onMove?.(event.key === "ArrowUp" ? -1 : 1);
        }
      }}
    >
      <If when={dragOver() !== null}>
        <View
          class={`pointer-events-none absolute left-0 right-0 z-10 h-[2px] bg-primary ${
            dragOver() === "before" ? "top-0" : "bottom-0"
          }`}
        />
      </If>
      <If when={props.editing === true}>
        <View class="flex w-full min-w-0 flex-col gap-2 bg-card px-2 py-2">
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
            <Text class="shrink-0 font-mono text-[11px] tabular-nums text-muted-foreground">
              {String(index() + 1).padStart(2, "0")}
            </Text>
            <View class="w-28 shrink-0">
              <NativeSelect
                options={ACTION_OPTIONS}
                value={draftAction()}
                accessibilityLabel="规则动作"
                onChange={(event) =>
                  draftAction.set(event.value as PermissionRuleAction)
                }
              />
            </View>
            <Input
              value={draftPattern()}
              placeholder="规则文本，例如 rm -rf build/ *"
              accessibilityLabel="规则文本"
              autoCorrect={false}
              invalid={localInvalid() !== null || (rule().invalidReason ?? "").length > 0}
              class="min-w-0 flex-1"
              onChange={(event) => {
                draftPattern.set(event.value);
                localInvalid.set(null);
              }}
              onSubmit={saveDraft}
            />
            <View class="w-32 shrink-0">
              <NativeSelect
                options={EFFECT_OPTIONS}
                value={draftEffect()}
                accessibilityLabel="规则结果"
                onChange={(event) =>
                  draftEffect.set(event.value as PermissionRuleEffect)
                }
              />
            </View>
            <Button
              label="保存"
              size="xs"
              variant="outline"
              disabled={rule().saving === true}
              accessibilityLabel="保存规则"
              onPress={saveDraft}
            />
            <Button
              label="取消"
              size="xs"
              variant="ghost"
              accessibilityLabel="取消编辑规则"
              onPress={props.onCancel}
            />
          </View>
          <If when={localInvalid() !== null || (rule().invalidReason ?? "").length > 0}>
            <Text class="font-mono text-[11px] font-bold text-destructive">
              {`[!] ${localInvalid() ?? rule().invalidReason}`}
            </Text>
          </If>
        </View>
      </If>

      <If when={props.editing !== true}>
        <View
          class={`flex min-h-9 w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 px-2 py-1.5 ${
            rule().disabled
              ? "border-dashed border-l-border"
              : "border-l-transparent"
          }`}
        >
          <Text
            class={`w-6 shrink-0 font-mono text-[11px] tabular-nums ${
              rule().disabled ? "text-muted-foreground line-through" : "text-muted-foreground"
            }`}
          >
            {String(index() + 1).padStart(2, "0")}
          </Text>
          <Text class="w-14 shrink-0 font-mono text-[11px] text-muted-foreground">
            {rule().action}
          </Text>
          <Text
            class={`min-w-0 flex-1 truncate font-mono text-[13px] ${
              rule().disabled
                ? "text-muted-foreground line-through"
                : "text-foreground"
            }`}
          >
            {rule().pattern}
          </Text>
          <If when={rule().disabled === true}>
            <Badge label="已停用" variant="outline" />
          </If>
          <If when={rule().saving === true}>
            <Text class="font-mono text-[11px] text-muted-foreground">[~] 保存中...</Text>
          </If>
          <Badge
            label={effectLabel(rule().effect)}
            variant={effectVariant(rule().effect)}
          />
          <If when={props.onMove !== undefined}>
            <Button
              label="上移"
              size="icon-xs"
              variant="ghost"
              icon="chevron-up"
              disabled={props.canMoveUp === false || rule().saving === true}
              accessibilityLabel={`上移规则 ${rule().pattern}`}
              onPress={() => props.onMove?.(-1)}
            />
            <Button
              label="下移"
              size="icon-xs"
              variant="ghost"
              icon="chevron-down"
              disabled={props.canMoveDown === false || rule().saving === true}
              accessibilityLabel={`下移规则 ${rule().pattern}`}
              onPress={() => props.onMove?.(1)}
            />
          </If>
          <If when={props.onEdit !== undefined}>
            <Button
              label="编辑"
              size="icon-xs"
              variant="ghost"
              icon="pencil"
              disabled={rule().saving === true}
              accessibilityLabel={`编辑规则 ${rule().pattern}`}
              onPress={props.onEdit}
            />
          </If>
          <If when={props.onToggleDisabled !== undefined}>
            <Button
              label={rule().disabled ? "启用" : "停用"}
              size="icon-xs"
              variant="ghost"
              icon={rule().disabled ? "eye" : "eye-off"}
              accessibilityLabel={
                rule().disabled
                  ? `启用规则 ${rule().pattern}`
                  : `停用规则 ${rule().pattern}`
              }
              onPress={() => props.onToggleDisabled?.(!rule().disabled)}
            />
          </If>
          <If when={props.onRemove !== undefined}>
            <Button
              label="删除"
              size="icon-xs"
              variant="ghost"
              icon="trash"
              disabled={rule().saving === true}
              accessibilityLabel={`删除规则 ${rule().pattern}`}
              onPress={props.onRemove}
            />
          </If>
          <If when={hasDetail()}>
            <Button
              label={detailOpen() ? "收起说明" : "说明"}
              size="icon-xs"
              variant="ghost"
              icon={detailOpen() ? "chevron-up" : "chevron-down"}
              accessibilityLabel={
                detailOpen() ? "收起规则说明" : "展开规则说明"
              }
              onPress={() => detailOpen.set(!detailOpen())}
            />
          </If>
        </View>
      </If>

      <If
        when={
          (rule().conflictReason ?? "").length > 0 &&
          props.editing !== true
        }
      >
        <View class="flex w-full min-w-0 flex-row items-center gap-1.5 border-l-2 border-l-primary bg-card px-2 py-1 pl-3">
          <Text class="shrink-0 font-mono text-[11px] font-bold text-primary">[!]</Text>
          <Text class="min-w-0 flex-1 font-mono text-[11px] text-primary">
            {rule().conflictReason}
          </Text>
        </View>
      </If>

      <If
        when={
          detailOpen() &&
          props.editing !== true &&
          (rule().description ?? "").length > 0
        }
      >
        <Text class="border-l-2 border-l-border bg-secondary px-3 py-1.5 pl-3 font-mono text-[11px] leading-relaxed text-muted-foreground">
          {rule().description ?? ""}
        </Text>
      </If>
    </View>
  );
}

export interface PermissionRuleListProps {
  rules: Readable<PermissionRule[]>;
  defaultPolicy?: Readable<PermissionRuleEffect>;
  saving?: Readable<boolean>;
  error?: Readable<string | null>;
  onChange?: (rules: PermissionRule[]) => void;
  onSaveRules?: (rules: PermissionRule[]) => string | null | void;
  onAdd?: () => void;
}

function conflictsFor(rules: PermissionRule[]): Record<string, string> {
  const conflicts: Record<string, string> = {};
  for (let index = 0; index < rules.length; index += 1) {
    const rule = rules[index];
    for (let later = index + 1; later < rules.length; later += 1) {
      const next = rules[later];
      if (next.action !== rule.action || next.disabled) {
        continue;
      }
      if (next.effect === "deny" && rule.effect !== "deny") {
        conflicts[rule.id] = "会被下面的 deny 覆盖";
        break;
      }
      if (next.effect !== rule.effect) {
        conflicts[rule.id] = `会被下面的 ${next.effect} 覆盖`;
        break;
      }
    }
  }
  return conflicts;
}

export function PermissionRuleList(props: PermissionRuleListProps) {
  const saving = () => read(props.saving ?? false);
  const error = () => read(props.error ?? null);
  const defaultPolicy = () => read(props.defaultPolicy ?? "ask");
  const local = signal<PermissionRule[] | null>(null);
  const rules = () => local() ?? read(props.rules);
  const editingId = signal<string | null>(null);
  const commit = (next: PermissionRule[]) => {
    if (props.onChange) {
      props.onChange(next);
    } else {
      local.set(next);
    }
  };
  const move = (index: number, direction: -1 | 1) => {
    const target = index + direction;
    const list = [...rules()];
    if (target < 0 || target >= list.length) {
      return;
    }
    const [item] = list.splice(index, 1);
    list.splice(target, 0, item);
    commit(list);
  };
  const moveTo = (fromId: string, toIndex: number, before: boolean) => {
    const list = [...rules()];
    const from = list.findIndex((rule) => rule.id === fromId);
    if (from < 0 || toIndex < 0 || toIndex >= list.length || from === toIndex) {
      return;
    }
    let target = before ? toIndex : toIndex + 1;
    if (target > from) {
      target -= 1;
    }
    target = Math.max(0, Math.min(list.length - 1, target));
    if (target === from) {
      return;
    }
    const [item] = list.splice(from, 1);
    list.splice(target, 0, item);
    commit(list);
  };
  const update = (id: string, patch: Partial<PermissionRule>) => {
    commit(rules().map((rule) => (rule.id === id ? { ...rule, ...patch } : rule)));
  };
  const remove = (id: string) => commit(rules().filter((rule) => rule.id !== id));
  const saveRule = (index: number, draft: PermissionRuleDraft): string | null => {
    const current = rules()[index];
    const next = rules().map((rule, position) =>
      position === index
        ? {
            ...current,
            action: draft.action,
            pattern: draft.pattern,
            effect: draft.effect,
            invalidReason: null,
          }
        : rule,
    );
    const failure = props.onSaveRules?.(next);
    if (typeof failure === "string" && failure.length > 0) {
      update(current.id, { invalidReason: failure });
      return failure;
    }
    commit(next);
    editingId.set(null);
    return null;
  };
  const conflicts = () => conflictsFor(rules());
  const policyLabel = () => {
    switch (defaultPolicy()) {
      case "allow":
        return "[OK] 允许";
      case "ask":
        return "[?] 询问";
      case "deny":
        return "[!] 拒绝";
    }
  };

  return (
    <View
      testID="permission-rule-list"
      class="flex w-full min-w-0 flex-col bg-background"
    >
      <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-b border-border pb-2">
        <Text class="font-mono text-[11px] font-bold text-muted-foreground">
          :: 权限规则
        </Text>
        <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">
          从上到下匹配 · 最后命中生效 · 拖拽或 Alt+↑↓ 调整顺序
        </Text>
        <If when={saving()}>
          <Text class="font-mono text-[11px] text-muted-foreground">[~] 保存中...</Text>
        </If>
        <If when={props.onAdd !== undefined}>
          <Button
            label="添加规则"
            size="xs"
            variant="outline"
            icon="plus"
            disabled={saving()}
            accessibilityLabel="添加权限规则"
            onPress={props.onAdd}
          />
        </If>
      </View>

      <If when={error() !== null}>
        <Text class="border-b border-border bg-card px-2 py-1.5 font-mono text-[11px] font-bold text-destructive">
          {`[ERR] ${error()}`}
        </Text>
      </If>

      <If when={rules().length === 0}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 px-2 py-3">
          <Text class="font-mono text-[13px] text-muted-foreground">
            {`暂无规则 · 默认策略：${policyLabel()}`}
          </Text>
          <Text class="font-mono text-[11px] text-muted-foreground">
            :: 没有匹配规则时使用默认策略
          </Text>
        </View>
      </If>

      <View class="flex w-full min-w-0 flex-col">
        {rules().map((rule, index) => (
          <PermissionRuleRow
            rule={() => ({
              ...rule,
              conflictReason:
                conflicts()[rule.id] ?? rule.conflictReason ?? null,
            })}
            index={index}
            total={rules().length}
            editing={editingId() === rule.id}
            canMoveUp={index > 0 && !saving()}
            canMoveDown={index < rules().length - 1 && !saving()}
            onEdit={() => editingId.set(rule.id)}
            onCancel={() => editingId.set(null)}
            onSave={(draft) => saveRule(index, draft)}
            onMove={(direction) => move(index, direction)}
            onMoveTo={saving() ? undefined : moveTo}
            onToggleDisabled={(disabled) =>
              update(rule.id, { disabled })
            }
            onRemove={() => remove(rule.id)}
          />
        ))}
      </View>
    </View>
  );
}

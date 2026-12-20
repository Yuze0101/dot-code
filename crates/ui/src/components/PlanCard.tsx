import { signal, Text, View } from "nsh";
import { Badge, Button, Checklist, type ChecklistItem } from "nsh-glyph";
import { read, type Readable } from "./shared";

export type PlanCardStatus =
  | "draft"
  | "awaiting_confirmation"
  | "confirmed"
  | "executing"
  | "completed"
  | "cancelled";

export interface PlanCardTask {
  id: string;
  title: string;
  detail?: string | null;
  status: "pending" | "in_progress" | "completed" | "blocked";
  blockedReason?: string | null;
  callId?: string | null;
  outputPath?: string | null;
}

export interface PlanCardFile {
  path: string;
  action: "create" | "modify" | "delete";
  added: number;
  removed: number;
  binary: boolean;
}

export interface PlanCardView {
  id: string;
  goal: string;
  summary?: string | null;
  status: PlanCardStatus;
  tasks: {
    title: string;
    items: PlanCardTask[];
  };
  files: PlanCardFile[];
  revision: {
    number: number;
    addedItemIds: string[];
    changedItemIds: string[];
    removedItemIds: string[];
  };
}

export interface PlanCardProps {
  plan: Readable<PlanCardView>;
  collapsed?: Readable<boolean | null>;
  defaultCollapsed?: boolean;
  onCollapsedChange?: (collapsed: boolean) => void;
  onStepPress?: (task: PlanCardTask) => void;
  onConfirm?: () => void;
  onRevise?: () => void;
}

function statusLabel(status: PlanCardStatus): string {
  switch (status) {
    case "draft":
      return "DRAFT";
    case "awaiting_confirmation":
      return "AWAITING CONFIRMATION";
    case "confirmed":
      return "CONFIRMED";
    case "executing":
      return "EXECUTING";
    case "completed":
      return "COMPLETED";
    case "cancelled":
      return "CANCELLED";
  }
}

function taskStatus(
  status: PlanCardTask["status"],
): ChecklistItem["status"] {
  return status === "in_progress" ? "inProgress" : status;
}

export function PlanCard(props: PlanCardProps) {
  const initial = read(props.plan);
  const ownCollapsed = signal(
    props.defaultCollapsed ?? initial.status === "completed",
  );
  const plan = () => read(props.plan);
  const collapsed = () =>
    read(props.collapsed ?? null) ?? ownCollapsed();

  const setCollapsed = (value: boolean) => {
    ownCollapsed.set(value);
    props.onCollapsedChange?.(value);
  };

  const involving = () => {
    const files = plan().files;
    if (files.length === 0) {
      return "no file estimates";
    }
    const added = files.reduce((sum, file) => sum + file.added, 0);
    const removed = files.reduce((sum, file) => sum + file.removed, 0);
    const binary = files.some((file) => file.binary);
    return `${files.length} file${files.length === 1 ? "" : "s"} · ${
      binary ? "binary" : `+${added} −${removed}`
    }`;
  };

  const checklistItems = () => {
    const revision = plan().revision;
    return plan().tasks.items.map((task, index) => {
      const marks: string[] = [];
      if (revision.addedItemIds.includes(task.id)) {
        marks.push("[new]");
      } else if (revision.changedItemIds.includes(task.id)) {
        marks.push("[rev]");
      }
      if (task.blockedReason) {
        marks.push(task.blockedReason);
      } else if (task.detail) {
        marks.push(task.detail);
      }
      return {
        id: task.id,
        label: `${String(index + 1).padStart(2, "0")} · ${task.title}`,
        status: taskStatus(task.status),
        note: marks.length > 0 ? marks.join(" · ") : null,
      } satisfies ChecklistItem;
    });
  };

  return (
    <View testID="plan-card" class="flex w-full min-w-0 flex-col bg-card">
      <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 border-l-primary px-3 py-2">
        <Button
          label={collapsed() ? "SHOW" : "HIDE"}
          variant="ghost"
          size="xs"
          icon={collapsed() ? "chevron-right" : "chevron-down"}
          accessibilityLabel={collapsed() ? "Expand plan" : "Collapse plan"}
          onPress={() => setCollapsed(!collapsed())}
        />
        <Text class="font-mono text-[11px] font-bold text-primary">:: PLAN</Text>
        <Badge
          label={statusLabel(plan().status)}
          variant={
            plan().status === "executing" || plan().status === "confirmed"
              ? "accent"
              : "outline"
          }
          dot={plan().status === "executing"}
        />
        <Badge label={`REV ${plan().revision.number}`} variant="outline" />
        <View class="flex-1" />
        <Text class="font-mono text-[11px] text-muted-foreground">
          {involving()}
        </Text>
      </View>

      <If when={collapsed()}>
        <View class="flex w-full min-w-0 flex-row items-center gap-2 bg-background px-3 py-2">
          <Text class="min-w-0 flex-1 truncate font-mono text-xs font-bold text-foreground">
            {`PLAN · ${plan().tasks.items.length} steps · ${plan().goal}`}
          </Text>
          <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
            {statusLabel(plan().status)}
          </Text>
        </View>
      </If>

      <If when={!collapsed()}>
        <View class="flex w-full min-w-0 flex-col gap-2 px-3 pb-3 pt-1">
          <Text class="font-mono text-sm font-bold leading-relaxed text-foreground">
            {plan().goal}
          </Text>
          <If when={(plan().summary ?? "").length > 0}>
            <Text class="font-mono text-[13px] leading-relaxed text-muted-foreground">
              {plan().summary ?? ""}
            </Text>
          </If>
          <View class="flex w-full min-w-0 flex-col gap-1 border-t border-border pt-2">
            <Text class="font-mono text-[11px] font-bold text-muted-foreground">
              STEPS
            </Text>
            <Checklist
              title={plan().tasks.title}
              items={checklistItems()}
              maxVisible={5}
              accessibilityLabel={`${plan().goal} steps`}
              onCheckedChange={(event) => {
                const task = plan().tasks.items.find(
                  (item) => item.id === event.id,
                );
                if (task) {
                  props.onStepPress?.(task);
                }
              }}
            />
          </View>
          <If
            when={
              plan().status === "awaiting_confirmation" &&
              (props.onConfirm !== undefined || props.onRevise !== undefined)
            }
          >
            <View class="flex w-full min-w-0 flex-row flex-wrap items-center justify-end gap-2 border-t border-border pt-2">
              <If when={props.onRevise !== undefined}>
                <Button
                  label="REVISE"
                  variant="outline"
                  size="xs"
                  icon="pencil"
                  accessibilityLabel="Revise plan"
                  onPress={props.onRevise}
                />
              </If>
              <If when={props.onConfirm !== undefined}>
                <Button
                  label="CONFIRM PLAN"
                  size="xs"
                  icon="check"
                  accessibilityLabel="Confirm plan"
                  onPress={props.onConfirm}
                />
              </If>
            </View>
          </If>
        </View>
      </If>
    </View>
  );
}

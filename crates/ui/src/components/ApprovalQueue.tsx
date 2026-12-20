import { Text, View } from "nsh";
import { Badge } from "nsh-glyph";
import {
  ApprovalCard,
  type ApprovalCardView,
  type ApprovalDecision,
} from "./ApprovalCard";
import { read, type Readable } from "./shared";

export interface ApprovalQueueProps {
  approvals: Readable<ApprovalCardView[]>;
  submitting?: Readable<boolean>;
  disabled?: Readable<boolean>;
  onDecide?: (decision: ApprovalDecision) => void;
  onCancel?: (requestId: string) => void;
}

function kindLabel(kind: ApprovalCardView["request"]["kind"]): string {
  switch (kind) {
    case "command":
      return "命令";
    case "file_write":
      return "文件";
    case "external_read":
      return "读取";
    case "network":
      return "网络";
    case "mcp":
      return "MCP";
    case "other":
      return "请求";
  }
}

function isExpired(approval: ApprovalCardView): boolean {
  const expiresAt = approval.request.expiresAt;
  if (!expiresAt) {
    return false;
  }
  const timestamp = Date.parse(expiresAt);
  return Number.isFinite(timestamp) && timestamp <= Date.now();
}

function resolutionSummary(approvals: ApprovalCardView[]): string {
  let allowed = 0;
  let denied = 0;
  let expired = 0;
  for (const approval of approvals) {
    const outcome = approval.resolution?.outcome;
    if (outcome === "allowed_once" || outcome === "allowed_session" || outcome === "allowed_always") {
      allowed += 1;
    } else if (outcome === "denied") {
      denied += 1;
    } else if (outcome === "expired" || outcome === "cancelled") {
      expired += 1;
    }
  }
  const parts: string[] = [];
  if (allowed > 0) {
    parts.push(`允许 ${allowed}`);
  }
  if (denied > 0) {
    parts.push(`拒绝 ${denied}`);
  }
  if (expired > 0) {
    parts.push(`过期 ${expired}`);
  }
  return parts.join(" · ");
}

export function ApprovalQueue(props: ApprovalQueueProps) {
  const approvals = () => read(props.approvals);
  const submitting = () => read(props.submitting ?? false);
  const disabled = () => read(props.disabled ?? false);
  const pending = () =>
    approvals().filter(
      (approval) =>
        approval.resolution === null && !isExpired(approval),
    );
  const expiredPending = () =>
    approvals().filter(
      (approval) => approval.resolution === null && isExpired(approval),
    );
  const resolved = () =>
    approvals().filter((approval) => approval.resolution !== null);

  const current = () => pending()[0] ?? null;

  return (
    <View testID="approval-queue" class="flex w-full min-w-0 flex-col gap-2">
      <If when={pending().length === 0 && approvals().length > 0}>
        <View
          testID="approval-queue-record"
          class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-t border-border bg-card px-3 py-2"
        >
          <Text
            class={`font-mono text-[11px] font-bold ${
              expiredPending().length > 0 || resolved().length === 0
                ? "text-muted-foreground"
                : "text-primary"
            }`}
          >
            {expiredPending().length > 0 && resolved().length === 0 ? "[~]" : "[OK]"}
          </Text>
          <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-foreground">
            {`审批已收起 · ${approvals().length} 条${
              resolutionSummary(approvals()).length > 0
                ? ` · ${resolutionSummary(approvals())}`
                : "已过期 · 已拒绝"
            }`}
          </Text>
        </View>
      </If>

      <If when={pending().length > 1}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-b border-border pb-2">
          <Text class="font-mono text-[11px] font-bold text-foreground">
            {`待你处理 · 1 of ${pending().length}`}
          </Text>
          <Badge label={`${pending().length - 1} 等待`} variant="outline" />
          <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">
            一次只让当前条可操作；处理后自动推进。
          </Text>
        </View>
      </If>

      <If when={current() !== null}>
        <ApprovalCard
          approval={() => current()!}
          submitting={submitting}
          disabled={disabled}
          onDecide={props.onDecide}
          onCancel={props.onCancel}
        />
      </If>

      <If when={pending().length > 1}>
        <View testID="approval-queue-rows" class="flex w-full min-w-0 flex-col">
          {pending()
            .slice(1)
            .map((approval, index) => (
              <View class="flex min-h-9 w-full min-w-0 flex-row items-center gap-2 border-b border-border px-3 py-1.5 last:border-b-0">
                <Text class="shrink-0 font-mono text-[11px] tabular-nums text-muted-foreground">
                  {index + 2}
                </Text>
                <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">
                  {`${approval.request.title} · ${kindLabel(approval.request.kind)}`}
                </Text>
                <Text class="shrink-0 font-mono text-[10px] text-muted-foreground">
                  {approval.request.tool}
                </Text>
              </View>
            ))}
        </View>
      </If>

      <If when={expiredPending().length > 0 && pending().length > 0}>
        <View class="flex w-full min-w-0 flex-col">
          {expiredPending().map((approval) => (
            <View class="flex min-h-8 w-full min-w-0 flex-row items-center gap-2 border-b border-border px-3 py-1.5 last:border-b-0">
              <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">/</Text>
              <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground line-through">
                {approval.request.title}
              </Text>
              <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                已过期 · 已拒绝
              </Text>
            </View>
          ))}
        </View>
      </If>
    </View>
  );
}

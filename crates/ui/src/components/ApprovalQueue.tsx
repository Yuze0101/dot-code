import { Text, View } from "nsh";
import { t } from "nsh/i18n";
import { localizeHostMessage } from "../host-messages";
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
      return t("components.approval_queue.kind.command");
    case "file_write":
      return t("components.approval_queue.kind.file_write");
    case "external_read":
      return t("components.approval_queue.kind.external_read");
    case "network":
      return t("components.approval_queue.kind.network");
    case "mcp":
      return t("components.approval_queue.kind.mcp");
    case "other":
      return t("components.approval_queue.kind.other");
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
    parts.push(
      t("components.approval_queue.resolution_allowed", { count: allowed }),
    );
  }
  if (denied > 0) {
    parts.push(
      t("components.approval_queue.resolution_denied", { count: denied }),
    );
  }
  if (expired > 0) {
    parts.push(
      t("components.approval_queue.resolution_expired", { count: expired }),
    );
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

  const collapsedText = () => {
    const all = approvals();
    const summary = resolutionSummary(all);
    if (summary.length > 0) {
      return t("components.approval_queue.collapsed_with_summary", {
        count: all.length,
        summary,
      });
    }
    return t("components.approval_queue.collapsed_without_summary", {
      count: all.length,
    });
  };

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
            {collapsedText()}
          </Text>
        </View>
      </If>

      <If when={pending().length > 1}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-b border-border pb-2">
          <Text class="font-mono text-[11px] font-bold text-foreground">
            {t("components.approval_queue.pending_heading", {
              count: pending().length,
            })}
          </Text>
          <Badge
            label={t("components.approval_queue.pending_badge", {
              count: pending().length - 1,
            })}
            variant="outline"
          />
          <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">
            {t("components.approval_queue.pending_note")}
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
                  {t("components.approval_queue.request_row", {
                    title: localizeHostMessage(approval.request.title),
                    kind: kindLabel(approval.request.kind),
                  })}
                </Text>
                <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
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
                {localizeHostMessage(approval.request.title)}
              </Text>
              <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                {t("components.approval_queue.expired_denied")}
              </Text>
            </View>
          ))}
        </View>
      </If>
    </View>
  );
}

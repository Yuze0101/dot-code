import { Text, View } from "nsh";
import { t } from "nsh/i18n";
import { DecisionCard } from "nsh-glyph";
import { localizeHostMessage } from "../host-messages";
import { read, type Readable } from "./shared";

export interface ApprovalCardOption {
  id: string;
  label: string;
  action: "allow_once" | "allow_session" | "allow_always" | "deny";
  disabled?: boolean;
  reason?: string | null;
}

export interface ApprovalCardNote {
  label: string;
  placeholder?: string | null;
  required?: boolean;
}

export interface ApprovalCardRequest {
  id: string;
  kind:
    | "command"
    | "file_write"
    | "external_read"
    | "network"
    | "mcp"
    | "other";
  title: string;
  body: string;
  tool: string;
  command?: string | null;
  paths?: string[];
  preview: string;
  risk: "low" | "medium" | "high" | "critical";
  riskLabel?: string | null;
  defaultOptionId?: string | null;
  options: ApprovalCardOption[];
  note?: ApprovalCardNote | null;
  expiresAt?: string | null;
}

export interface ApprovalCardResolution {
  outcome:
    | "allowed_once"
    | "allowed_session"
    | "allowed_always"
    | "denied"
    | "expired"
    | "cancelled";
  optionId?: string | null;
  note?: string | null;
}

export interface ApprovalCardView {
  request: ApprovalCardRequest;
  resolution?: ApprovalCardResolution | null;
}

export interface ApprovalDecision {
  requestId: string;
  optionId: string;
  outcome:
    | "allowed_once"
    | "allowed_session"
    | "allowed_always"
    | "denied";
  note: string | null;
}

export interface ApprovalCardProps {
  approval: Readable<ApprovalCardView>;
  submitting?: Readable<boolean>;
  disabled?: Readable<boolean>;
  onDecide?: (decision: ApprovalDecision) => void;
  onCancel?: (requestId: string) => void;
}

function kindLabel(kind: ApprovalCardRequest["kind"]): string {
  switch (kind) {
    case "command":
      return t("components.approval_card.kind.command");
    case "file_write":
      return t("components.approval_card.kind.file_write");
    case "external_read":
      return t("components.approval_card.kind.external_read");
    case "network":
      return t("components.approval_card.kind.network");
    case "mcp":
      return t("components.approval_card.kind.mcp");
    case "other":
      return t("components.approval_card.kind.other");
  }
}

function outcomeLabel(outcome: ApprovalCardResolution["outcome"]): string {
  switch (outcome) {
    case "allowed_once":
      return t("components.approval_card.outcome.allowed_once");
    case "allowed_session":
      return t("components.approval_card.outcome.allowed_session");
    case "allowed_always":
      return t("components.approval_card.outcome.allowed_always");
    case "denied":
      return t("components.approval_card.outcome.denied");
    case "expired":
      return t("components.approval_card.outcome.expired");
    case "cancelled":
      return t("components.approval_card.outcome.cancelled");
  }
}

function outcomeFromAction(
  action: ApprovalCardOption["action"],
): ApprovalDecision["outcome"] {
  switch (action) {
    case "allow_once":
      return "allowed_once";
    case "allow_session":
      return "allowed_session";
    case "allow_always":
      return "allowed_always";
    case "deny":
      return "denied";
  }
}

export function ApprovalCard(props: ApprovalCardProps) {
  const approval = () => read(props.approval);
  const request = () => approval().request;
  const resolution = () => approval().resolution ?? null;
  const submitting = () => read(props.submitting ?? false);
  const disabled = () => read(props.disabled ?? false);

  const expiredByTime = () => {
    const value = request().expiresAt;
    if (!value) {
      return false;
    }
    const timestamp = Date.parse(value);
    return Number.isFinite(timestamp) && timestamp <= Date.now();
  };

  const resolvedState = () => {
    const current = resolution();
    if (current) {
      return current;
    }
    if (disabled() || expiredByTime()) {
      return {
        outcome: "expired" as const,
        optionId: null,
        note: null,
      };
    }
    return null;
  };

  const tone = (): "neutral" | "caution" | "danger" => {
    if (request().risk === "high" || request().risk === "critical") {
      return "danger";
    }
    if (request().risk === "medium" || request().kind === "command") {
      return "caution";
    }
    return "neutral";
  };

  const visibleOptions = () =>
    request().options.filter((option) => {
      if (request().risk === "critical" && option.action === "allow_session") {
        return false;
      }
      if (
        (request().risk === "high" || request().risk === "critical") &&
        option.action === "allow_always"
      ) {
        return false;
      }
      return true;
    });

  const decisionOptions = () => {
    const dangerous =
      request().risk === "high" || request().risk === "critical";
    return visibleOptions().map((option) => {
      const label = localizeHostMessage(option.label);
      return {
        id: option.id,
        label: option.disabled
          ? t("components.approval_card.option_unavailable", {
              label,
              reason: option.reason ?? t("components.approval_card.unavailable"),
            })
          : label,
      kind:
        option.action === "deny"
          ? ("destructive" as const)
          : option.action === "allow_once" && !dangerous
            ? ("primary" as const)
            : ("outline" as const),
      safe: option.action === "deny",
      };
    });
  };

  const denyOptionId = () =>
    visibleOptions().find((option) => option.action === "deny")?.id ?? null;

  const defaultSelected = () => {
    const requested = request().defaultOptionId;
    if (requested && visibleOptions().some((option) => option.id === requested)) {
      return requested;
    }
    return denyOptionId();
  };

  const decidedOption = () => {
    const state = resolvedState();
    if (!state) {
      return null;
    }
    if (state.optionId) {
      return state.optionId;
    }
    return state.outcome === "denied" ? denyOptionId() : null;
  };

  const status = () => {
    if (submitting()) {
      return "submitting" as const;
    }
    const state = resolvedState();
    if (state?.outcome === "expired") {
      return "expired" as const;
    }
    if (state) {
      return "decided" as const;
    }
    return "pending" as const;
  };

  const body = () => {
    const paths = request().paths ?? [];
    const message = localizeHostMessage(request().body);
    if (paths.length === 0) {
      return message;
    }
    return t("components.approval_card.body_with_paths", {
      body: message,
      paths: paths.join(", "),
    });
  };

  return (
    <View testID="approval-card" class="flex w-full min-w-0 flex-col">
      <If when={resolvedState() !== null}>
        <View
          class={`flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 bg-card px-3 py-2 ${
            resolvedState()?.outcome === "denied" ||
            resolvedState()?.outcome === "expired" ||
            resolvedState()?.outcome === "cancelled"
              ? "border-l-destructive"
              : "border-l-primary"
          }`}
        >
          <Text
            class={`font-mono text-[11px] font-bold ${
              resolvedState()?.outcome === "denied" ||
              resolvedState()?.outcome === "expired" ||
              resolvedState()?.outcome === "cancelled"
                ? "text-destructive"
                : "text-primary"
            }`}
          >
            {resolvedState()?.outcome === "denied"
              ? "[!]"
              : resolvedState()?.outcome === "expired" ||
                  resolvedState()?.outcome === "cancelled"
                ? "[~]"
                : "[OK]"}
          </Text>
          <Text class="font-mono text-[11px] font-bold text-foreground">
            {outcomeLabel(resolvedState()!.outcome)}
          </Text>
          <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">
            {request().command ?? localizeHostMessage(request().title)}
          </Text>
          <If when={(resolvedState()?.note ?? "").length > 0}>
            <Text class="max-w-[50%] truncate font-mono text-[11px] text-muted-foreground">
              {resolvedState()?.note ?? ""}
            </Text>
          </If>
        </View>
      </If>

      <If when={resolvedState() === null}>
        <DecisionCard
          testID="approval-decision"
          tone={tone()}
          title={localizeHostMessage(request().title)}
          toneLabel={
            request().riskLabel
              ? `${request().risk === "critical" || request().risk === "high" ? "!" : "~"} ${localizeHostMessage(request().riskLabel)}`
              : tone() === "danger"
                ? t("components.approval_card.high_risk")
                : t("components.approval_card.kind_badge", {
                    kind: kindLabel(request().kind),
                  })
          }
          status={status()}
          body={body()}
          preview={request().preview || request().command || request().tool}
          options={decisionOptions()}
          defaultSelected={defaultSelected()}
          decided={decidedOption()}
          showNote={true}
          noteLabel={
            localizeHostMessage(request().note?.label ?? "") ||
            t("components.approval_card.reason_or_note")
          }
          notePlaceholder={
            localizeHostMessage(request().note?.placeholder ?? "") ||
            t("components.approval_card.note_placeholder")
          }
          expiredLabel={t("components.approval_card.expired_label")}
          accessibilityLabel={t("components.approval_card.accessibility", {
            kind: kindLabel(request().kind),
            title: localizeHostMessage(request().title),
          })}
          onDecide={(event) => {
            const option = visibleOptions().find(
              (candidate) => candidate.id === event.option,
            );
            if (!option) {
              return;
            }
            props.onDecide?.({
              requestId: request().id,
              optionId: option.id,
              outcome: outcomeFromAction(option.action),
              note:
                event.note && event.note.trim().length > 0 ? event.note : null,
            });
          }}
          onCancel={() => props.onCancel?.(request().id)}
        />
      </If>
    </View>
  );
}

import { Text, View } from "nsh";
import { t } from "nsh/i18n";
import { localizeHostMessage } from "../host-messages";
import {
  AsciiMeter,
  Badge,
  Button,
  Kbd,
  NoticeBanner,
  type NoticeAction,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

export type UsageLimitState =
  | "available"
  | "near"
  | "exhausted"
  | "waiting"
  | "resumed"
  | "unsupported";

export interface UsageLimitView {
  state: UsageLimitState;
  resetAt?: string | null;
  remainingLabel?: string | null;
  remainingSeconds?: number | null;
  remainingPercent?: number | null;
  autoResumeSupported?: boolean;
  autoResumeReason?: string | null;
  canSwitchModel?: boolean;
  switchModelReason?: string | null;
  extraTimeSupported?: boolean;
  modelLabel?: string | null;
  message?: string | null;
}

export interface UsageLimitBannerProps {
  limit: Readable<UsageLimitView>;
  onWaitForReset?: () => void;
  onCancelWait?: () => void;
  onSwitchModel?: () => void;
  onExtraTime?: () => void;
}

function formatCountdown(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined || !Number.isFinite(seconds)) {
    return "";
  }
  const total = Math.max(0, Math.floor(seconds));
  const minutes = Math.floor(total / 60);
  const rest = total % 60;
  return `${String(minutes).padStart(2, "0")}:${String(rest).padStart(2, "0")}`;
}

export function UsageLimitBanner(props: UsageLimitBannerProps) {
  const limit = () => read(props.limit);
  const autoResume = () => limit().autoResumeSupported === true;
  const waitReason = () =>
    localizeHostMessage(
      limit().autoResumeReason,
      t("components.usage_limit_banner.wait_reason_unavailable"),
    );
  const countdown = () => {
    const formatted = formatCountdown(limit().remainingSeconds);
    return formatted.length > 0
      ? formatted
      : limit().remainingLabel ?? "--:--";
  };
  const resetLine = () => {
    const reset = limit().resetAt;
    const remaining = limit().remainingLabel;
    if (reset && remaining) {
      return t("components.usage_limit_banner.reset_with_remaining", {
        reset,
        remaining,
      });
    }
    if (reset) {
      return t("components.usage_limit_banner.reset_only", { reset });
    }
    return remaining ?? t("components.usage_limit_banner.reset_later");
  };
  const switchAvailable = () =>
    limit().canSwitchModel !== false && props.onSwitchModel !== undefined;
  const actions = (): NoticeAction[] => {
    const list: NoticeAction[] = [];
    if (
      (limit().state === "near" || limit().state === "exhausted") &&
      autoResume() &&
      props.onWaitForReset !== undefined
    ) {
      list.push({
        id: "wait",
        label: t("components.usage_limit_banner.action_wait"),
        primary: true,
      });
    }
    if (switchAvailable()) {
      list.push({
        id: "switch",
        label: t("components.usage_limit_banner.action_switch"),
      });
    }
    if (
      limit().state === "exhausted" &&
      limit().extraTimeSupported === true &&
      props.onExtraTime !== undefined
    ) {
      list.push({
        id: "extra",
        label: t("components.usage_limit_banner.action_extra"),
      });
    }
    return list;
  };
  const handleAction = (id: string) => {
    if (id === "wait") {
      props.onWaitForReset?.();
    } else if (id === "switch") {
      props.onSwitchModel?.();
    } else if (id === "extra") {
      props.onExtraTime?.();
    }
  };

  const nearBody = () =>
    limit().modelLabel
      ? t("components.usage_limit_banner.near_body_with_model", {
          reset: resetLine(),
          model: limit().modelLabel ?? "",
        })
      : resetLine();
  const switchUnavailableReason = () =>
    localizeHostMessage(
      limit().switchModelReason,
      t("components.usage_limit_banner.switch_unavailable_short"),
    );
  const exhaustedBody = () => {
    const reset = resetLine();
    if (!autoResume() && !switchAvailable()) {
      return t("components.usage_limit_banner.exhausted_body_auto_switch", {
        reset,
        reason: waitReason(),
        switch_reason: switchUnavailableReason(),
      });
    }
    if (!autoResume()) {
      return t("components.usage_limit_banner.exhausted_body_auto", {
        reset,
        reason: waitReason(),
      });
    }
    if (!switchAvailable()) {
      return t("components.usage_limit_banner.exhausted_body_switch", {
        reset,
        switch_reason: switchUnavailableReason(),
      });
    }
    return reset;
  };

  return (
    <View
      testID="usage-limit-banner"
      class="flex w-full min-w-0 flex-col gap-2"
    >
      <If when={limit().state === "near"}>
        <NoticeBanner
          tone="warning"
          title={t("components.usage_limit_banner.near_title")}
          body={nearBody()}
          actions={actions()}
          onAction={(event) => handleAction(event.id)}
        />
      </If>
      <If when={limit().state === "near" && !switchAvailable()}>
        <Text class="font-mono text-meta text-muted-foreground">
          {localizeHostMessage(
            limit().switchModelReason,
            t("components.usage_limit_banner.switch_unavailable_default_reason"),
          )}
        </Text>
      </If>

      <If when={limit().state === "exhausted"}>
        <NoticeBanner
          tone="warning"
          title={t("components.usage_limit_banner.exhausted_title")}
          body={exhaustedBody()}
          actions={actions()}
          onAction={(event) => handleAction(event.id)}
        />
      </If>

      <If when={limit().state === "unsupported"}>
        <NoticeBanner
          tone="warning"
          title={t("components.usage_limit_banner.unsupported_title")}
          body={limit().message
            ? localizeHostMessage(limit().message)
            : waitReason()}
          actions={actions()}
          onAction={(event) => handleAction(event.id)}
        />
      </If>

      <If when={limit().state === "waiting"}>
        <View
          testID="usage-limit-waiting"
          class="flex w-full min-w-0 flex-col gap-2 border-l-2 border-l-primary bg-card px-3 py-2"
        >
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
            <Text class="font-mono text-meta font-bold text-accent-foreground">[~]</Text>
            <Text class="font-mono text-meta font-bold text-foreground">
              {t("components.usage_limit_banner.waiting_title")}
            </Text>
            <Text class="font-mono text-title font-bold tabular-nums text-foreground">
              {`· ${countdown()}`}
            </Text>
            <If when={limit().modelLabel !== undefined && limit().modelLabel !== null}>
              <Badge label={limit().modelLabel ?? ""} variant="outline" />
            </If>
            <View class="flex-1" />
            <Button
              label={t("components.usage_limit_banner.cancel")}
              icon="close"
              variant="ghost"
              size="xs"
              disabled={props.onCancelWait === undefined}
              accessibilityLabel={t(
                "components.usage_limit_banner.cancel_wait_accessibility",
              )}
              onPress={props.onCancelWait}
            />
          </View>
          <AsciiMeter
            value={limit().remainingPercent ?? 0}
            width={28}
            style="blocks"
            accessibilityLabel={t(
              "components.usage_limit_banner.waiting_progress_accessibility",
              { percent: Math.round(limit().remainingPercent ?? 0) },
            )}
          />
          <Text class="font-mono text-meta text-muted-foreground">
            {t("components.usage_limit_banner.waiting_hint", {
              remaining: limit().remainingLabel ?? countdown(),
            })}
          </Text>
          <If when={props.onCancelWait === undefined}>
            <Text class="font-mono text-meta text-muted-foreground">
              {t("components.usage_limit_banner.cancel_unavailable_reason")}
            </Text>
          </If>
        </View>
      </If>

      <If when={limit().state === "resumed"}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 border-l-primary bg-card px-3 py-2">
          <Text class="font-mono text-meta font-bold text-accent-foreground">[OK]</Text>
          <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
            {limit().message
              ? localizeHostMessage(limit().message)
              : t("components.usage_limit_banner.resumed_default")}
          </Text>
          <Kbd label={t("components.usage_limit_banner.auto_resume_label")} />
        </View>
      </If>
    </View>
  );
}

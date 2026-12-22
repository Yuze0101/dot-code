import { Text, View } from "nsh";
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
    limit().autoResumeReason ?? "当前宿主不支持自动续跑，不会显示等待重置。";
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
      return `${reset} 重置（${remaining}）`;
    }
    if (reset) {
      return `${reset} 重置`;
    }
    return remaining ?? "稍后重置";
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
      list.push({ id: "wait", label: "等它重置", primary: true });
    }
    if (switchAvailable()) {
      list.push({ id: "switch", label: "换模型" });
    }
    if (
      limit().state === "exhausted" &&
      limit().extraTimeSupported === true &&
      props.onExtraTime !== undefined
    ) {
      list.push({ id: "extra", label: "再干 10 分钟" });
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

  return (
    <View
      testID="usage-limit-banner"
      class="flex w-full min-w-0 flex-col gap-2"
    >
      <If when={limit().state === "near"}>
        <NoticeBanner
          tone="warning"
          title="[~] 额度将尽"
          body={`${resetLine()}${
            limit().modelLabel ? ` · ${limit().modelLabel}` : ""
          }`}
          actions={actions()}
          onAction={(event) => handleAction(event.id)}
        />
      </If>
      <If when={limit().state === "near" && !switchAvailable()}>
        <Text class="font-mono text-[11px] text-muted-foreground">
          {limit().switchModelReason ?? "换模型不可用：宿主未提供模型选择回调。"}
        </Text>
      </If>

      <If when={limit().state === "exhausted"}>
        <NoticeBanner
          tone="warning"
          title="额度已用完"
          body={`${resetLine()}${
            autoResume() ? "" : ` · 自动续跑不可用：${waitReason()}`
          }${
            switchAvailable() ? "" : ` · ${limit().switchModelReason ?? "换模型不可用"}`
          }`}
          actions={actions()}
          onAction={(event) => handleAction(event.id)}
        />
      </If>

      <If when={limit().state === "unsupported"}>
        <NoticeBanner
          tone="warning"
          title="[~] 等待重置不可用"
          body={limit().message ?? waitReason()}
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
            <Text class="font-mono text-[11px] font-bold text-primary">[~]</Text>
            <Text class="font-mono text-[11px] font-bold text-foreground">
              等待重置
            </Text>
            <Text class="font-mono text-[15px] font-bold tabular-nums text-foreground">
              {`· ${countdown()}`}
            </Text>
            <If when={limit().modelLabel !== undefined && limit().modelLabel !== null}>
              <Badge label={limit().modelLabel ?? ""} variant="outline" />
            </If>
            <View class="flex-1" />
            <Button
              label="取消"
              variant="ghost"
              size="xs"
              disabled={props.onCancelWait === undefined}
              accessibilityLabel="取消等待重置"
              onPress={props.onCancelWait}
            />
          </View>
          <AsciiMeter
            value={limit().remainingPercent ?? 0}
            width={28}
            style="blocks"
            accessibilityLabel={`等待重置进度 ${Math.round(limit().remainingPercent ?? 0)}%`}
          />
          <Text class="font-mono text-[11px] text-muted-foreground">
            {`到点后自动续跑并写入会话 · ${
              limit().remainingLabel ?? `还剩 ${countdown()}`
            }`}
          </Text>
          <If when={props.onCancelWait === undefined}>
            <Text class="font-mono text-[11px] text-muted-foreground">
              取消失败原因：宿主未提供取消等待回调。
            </Text>
          </If>
        </View>
      </If>

      <If when={limit().state === "resumed"}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 border-l-primary bg-card px-3 py-2">
          <Text class="font-mono text-[11px] font-bold text-primary">[OK]</Text>
          <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-foreground">
            {limit().message ?? "已到重置时间，继续当前会话。"}
          </Text>
          <Kbd label="自动续跑" />
        </View>
      </If>
    </View>
  );
}

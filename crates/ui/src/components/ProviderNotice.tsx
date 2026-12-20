import { Text, View } from "nsh";
import {
  Badge,
  Button,
  NoticeBanner,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

export type ProviderNoticeState =
  | "fallback"
  | "failed"
  | "settled"
  | "primary_available";

export interface ProviderNoticeView {
  state: ProviderNoticeState;
  primaryModel: string;
  fallbackModel: string;
  reason?: string | null;
  error?: string | null;
  persisted?: boolean;
  canSwitchBack?: boolean;
  switchBackReason?: string | null;
  handledAt?: string | null;
}

export interface ProviderNoticeProps {
  notice: Readable<ProviderNoticeView>;
  onContinueWithFallback?: () => void;
  onSwitchBack?: () => void;
}

export function ProviderNotice(props: ProviderNoticeProps) {
  const notice = () => read(props.notice);
  const canSwitchBack = () =>
    notice().canSwitchBack !== false && props.onSwitchBack !== undefined;
  const switchBackReason = () =>
    notice().switchBackReason ??
    (props.onSwitchBack === undefined
      ? "宿主未提供切回模型回调，已保留当前模型。"
      : "当前无法切回主模型。");

  return (
    <View testID="provider-notice" class="flex w-full min-w-0 flex-col gap-2">
      <If when={notice().state === "fallback" || notice().state === "failed"}>
        <NoticeBanner
          tone={notice().state === "failed" ? "danger" : "warning"}
          title={
            notice().state === "failed"
              ? "切回主模型失败"
              : "主模型不可用"
          }
          body={
            notice().state === "failed"
              ? `仍使用 ${notice().fallbackModel}。${notice().error ?? notice().reason ?? "未再次自动切换。"}`
              : `本轮已切到 ${notice().fallbackModel} 继续。${
                  notice().reason ?? ""
                }`
          }
          accessibilityLabel="模型回退提示"
        />
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 border-l-primary bg-card px-3 py-2">
          <If when={props.onContinueWithFallback !== undefined}>
            <Button
              label="本轮继续用这个"
              variant="default"
              size="xs"
              accessibilityLabel="本轮继续使用回退模型"
              onPress={props.onContinueWithFallback}
            />
          </If>
          <Button
            label="切回"
            variant="outline"
            size="xs"
            disabled={!canSwitchBack()}
            accessibilityLabel={`切回 ${notice().primaryModel}`}
            accessibilityHint={canSwitchBack() ? undefined : switchBackReason()}
            onPress={props.onSwitchBack}
          />
          <If when={!canSwitchBack()}>
            <Text class="font-mono text-[11px] text-muted-foreground">
              {switchBackReason()}
            </Text>
          </If>
          <View class="flex-1" />
          <Text class="font-mono text-[11px] text-muted-foreground">
            仅影响本轮，不改默认模型；持久切换请在会话模型 chip 中操作
          </Text>
        </View>
        <If when={(notice().error ?? "").length > 0 && notice().state === "fallback"}>
          <NoticeBanner
            tone="danger"
            title="切回失败"
            body={`${notice().error} · 已保留 ${notice().fallbackModel}，不会悄悄再次切换。`}
          />
        </If>
      </If>

      <If when={notice().state === "settled"}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-t border-border px-1 py-1.5">
          <Text class="font-mono text-[11px] font-bold text-primary">[OK]</Text>
          <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-foreground">
            {`已处理 · 切到 ${notice().fallbackModel}${
              notice().persisted === true ? " · 已写入会话模型" : " · 仅本轮"
            }`}
          </Text>
          <If when={(notice().handledAt ?? "").length > 0}>
            <Text class="font-mono text-[11px] text-muted-foreground">
              {notice().handledAt ?? ""}
            </Text>
          </If>
          <If when={notice().persisted === true}>
            <Badge label="会话模型" variant="outline" />
          </If>
        </View>
      </If>

      <If when={notice().state === "primary_available"}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 border-l-primary bg-card px-3 py-2">
          <Text class="font-mono text-[11px] font-bold text-primary">[~]</Text>
          <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-foreground">
            {`主模型 ${notice().primaryModel} 已恢复`}
          </Text>
          <Button
            label="切回主模型"
            variant="outline"
            size="xs"
            disabled={!canSwitchBack()}
            accessibilityLabel={`切回主模型 ${notice().primaryModel}`}
            accessibilityHint={canSwitchBack() ? undefined : switchBackReason()}
            onPress={props.onSwitchBack}
          />
          <If when={!canSwitchBack()}>
            <Text class="font-mono text-[11px] text-muted-foreground">
              {switchBackReason()}
            </Text>
          </If>
        </View>
      </If>
    </View>
  );
}

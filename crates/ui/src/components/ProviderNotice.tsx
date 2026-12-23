import { t } from "nsh/i18n";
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
      ? t("components.provider_notice.switch_back_no_callback")
      : t("components.provider_notice.switch_back_unavailable"));

  return (
    <View testID="provider-notice" class="flex w-full min-w-0 flex-col gap-2">
      <If when={notice().state === "fallback" || notice().state === "failed"}>
        <NoticeBanner
          tone={notice().state === "failed" ? "danger" : "warning"}
          title={
            notice().state === "failed"
              ? t("components.provider_notice.failed_title")
              : t("components.provider_notice.fallback_title")
          }
          body={
            notice().state === "failed"
              ? t("components.provider_notice.failed_body", {
                  model: notice().fallbackModel,
                  reason:
                    notice().error ??
                    notice().reason ??
                    t("components.provider_notice.failed_body_fallback"),
                })
              : t("components.provider_notice.fallback_body", {
                  model: notice().fallbackModel,
                  reason: notice().reason ?? "",
                })
          }
          accessibilityLabel={t(
            "components.provider_notice.fallback_accessible",
          )}
        />
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 border-l-primary bg-card px-3 py-2">
          <If when={props.onContinueWithFallback !== undefined}>
            <Button
              label={t("components.provider_notice.continue_fallback")}
              icon="refresh"
              variant="default"
              size="xs"
              accessibilityLabel={t(
                "components.provider_notice.continue_fallback_accessible",
              )}
              onPress={props.onContinueWithFallback}
            />
          </If>
          <Button
            label={t("components.provider_notice.switch_back")}
            icon="arrow-left"
            variant="outline"
            size="xs"
            disabled={!canSwitchBack()}
            accessibilityLabel={t(
              "components.provider_notice.switch_back_accessible",
              { model: notice().primaryModel },
            )}
            accessibilityHint={canSwitchBack() ? undefined : switchBackReason()}
            onPress={props.onSwitchBack}
          />
          <If when={!canSwitchBack()}>
            <Text class="font-mono text-meta text-muted-foreground">
              {switchBackReason()}
            </Text>
          </If>
          <View class="flex-1" />
          <Text class="font-mono text-meta text-muted-foreground">
            {t("components.provider_notice.scope_hint")}
          </Text>
        </View>
        <If when={(notice().error ?? "").length > 0 && notice().state === "fallback"}>
          <NoticeBanner
            tone="danger"
            title={t("components.provider_notice.failed_banner_title")}
            body={t("components.provider_notice.failed_banner_body", {
              error: notice().error ?? "",
              model: notice().fallbackModel,
            })}
          />
        </If>
      </If>

      <If when={notice().state === "settled"}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-t border-border px-1 py-2">
          <Text class="font-mono text-meta font-bold text-accent-foreground">[OK]</Text>
          <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
            {notice().persisted === true
              ? t("components.provider_notice.settled_message_persisted", {
                  model: notice().fallbackModel,
                })
              : t("components.provider_notice.settled_message_turn", {
                  model: notice().fallbackModel,
                })}
          </Text>
          <If when={(notice().handledAt ?? "").length > 0}>
            <Text class="font-mono text-meta text-muted-foreground">
              {notice().handledAt ?? ""}
            </Text>
          </If>
          <If when={notice().persisted === true}>
            <Badge
              label={t("components.provider_notice.session_model_badge")}
              variant="outline"
            />
          </If>
        </View>
      </If>

      <If when={notice().state === "primary_available"}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 border-l-primary bg-card px-3 py-2">
          <Text class="font-mono text-meta font-bold text-accent-foreground">[~]</Text>
          <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
            {t("components.provider_notice.primary_restored", {
              model: notice().primaryModel,
            })}
          </Text>
          <Button
            label={t("components.provider_notice.switch_primary")}
            icon="check"
            variant="outline"
            size="xs"
            disabled={!canSwitchBack()}
            accessibilityLabel={t(
              "components.provider_notice.switch_primary_accessible",
              { model: notice().primaryModel },
            )}
            accessibilityHint={canSwitchBack() ? undefined : switchBackReason()}
            onPress={props.onSwitchBack}
          />
          <If when={!canSwitchBack()}>
            <Text class="font-mono text-meta text-muted-foreground">
              {switchBackReason()}
            </Text>
          </If>
        </View>
      </If>
    </View>
  );
}

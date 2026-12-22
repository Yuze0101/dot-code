import { effect, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import {
  Badge,
  Button,
  CodeText,
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  NoticeBanner,
  ShimmerLabel,
} from "nsh-glyph";
import { formatClock, read, type Readable } from "./shared";

export type OAuthFlowState =
  | "ready"
  | "waiting"
  | "success"
  | "expired"
  | "denied"
  | "browserUnavailable";

export interface OAuthDeviceFlowProps {
  open?: Readable<boolean>;
  embedded?: Readable<boolean>;
  providerName: Readable<string>;
  state: Readable<OAuthFlowState>;
  verificationUrl?: Readable<string | null>;
  userCode?: Readable<string | null>;
  account?: Readable<string | null>;
  expiresAt?: Readable<number | null>;
  error?: Readable<string | null>;
  onOpenChange?: (open: boolean) => void;
  onOpenBrowser?: () => void;
  onCopyCode?: () => void;
  onCancel?: () => void;
  onRestart?: () => void;
  onDone?: () => void;
}

export function OAuthDeviceFlow(props: OAuthDeviceFlowProps) {
  const open = () => read(props.open ?? false);
  const embedded = () => read(props.embedded ?? false);
  const provider = () => read(props.providerName);
  const state = () => read(props.state);
  const url = () => read(props.verificationUrl ?? null);
  const code = () => read(props.userCode ?? null);
  const account = () => read(props.account ?? null);
  const expiresAt = () => read(props.expiresAt ?? null);
  const error = () => read(props.error ?? null);
  const now = signal(Date.now());
  effect(() => {
    const deadline = expiresAt();
    const current = state();
    if (
      deadline === null ||
      current === "success" ||
      current === "denied" ||
      current === "expired"
    ) {
      return;
    }
    const timer = setInterval(() => now.set(Date.now()), 1000);
    return () => clearInterval(timer);
  });

  const remaining = () => {
    const deadline = expiresAt();
    if (deadline === null) {
      return null;
    }
    return Math.max(0, Math.ceil((deadline - now()) / 1000));
  };

  const statusBadge = () => {
    switch (state()) {
      case "ready":
        return {
          label: t("components.oauth_device_flow.status.ready"),
          variant: "outline" as const,
          dot: false,
        };
      case "waiting":
        return {
          label: t("components.oauth_device_flow.status.waiting"),
          variant: "accent" as const,
          dot: true,
        };
      case "success":
        return {
          label: t("components.oauth_device_flow.status.signed_in"),
          variant: "accent" as const,
          dot: false,
        };
      case "expired":
        return {
          label: t("components.oauth_device_flow.status.expired"),
          variant: "outline" as const,
          dot: true,
        };
      case "denied":
        return {
          label: t("components.oauth_device_flow.status.denied"),
          variant: "destructive" as const,
          dot: true,
        };
      case "browserUnavailable":
        return {
          label: t("components.oauth_device_flow.status.manual_url"),
          variant: "outline" as const,
          dot: false,
        };
    }
  };

  const successBody = () => {
    const signedInAs = account();
    const deadline = expiresAt();
    if (signedInAs && deadline !== null) {
      return t(
        "components.oauth_device_flow.success.body_with_account_and_expiry",
        {
          account: signedInAs,
          time: formatClock(new Date(deadline).toISOString()),
        },
      );
    }
    if (signedInAs) {
      return t("components.oauth_device_flow.success.body_with_account", {
        account: signedInAs,
      });
    }
    if (deadline !== null) {
      return t("components.oauth_device_flow.success.body_with_expiry", {
        time: formatClock(new Date(deadline).toISOString()),
      });
    }
    return t("components.oauth_device_flow.success.body");
  };

  const content = () => {
    const badge = statusBadge();
    return (
      <View testID="oauth-device-flow" class="flex w-full min-w-0 flex-col gap-3">
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
          <Text class="font-mono text-xs font-bold text-foreground">
            {provider()}
          </Text>
          <Badge label={badge.label} variant={badge.variant} dot={badge.dot} />
          <View class="flex-1" />
          <If when={remaining() !== null}>
            <Text class="font-mono text-[11px] tabular-nums text-muted-foreground">
              {remaining()! > 0
                ? t("components.oauth_device_flow.countdown.expires_in", {
                    seconds: remaining() ?? 0,
                  })
                : t("components.oauth_device_flow.countdown.expired")}
            </Text>
          </If>
        </View>

        <If
          when={
            state() === "ready" ||
            state() === "waiting" ||
            state() === "browserUnavailable"
          }
        >
          <View class="flex w-full min-w-0 flex-col gap-2">
            <Text class="font-mono text-[11px] font-bold text-muted-foreground">
              {t("components.oauth_device_flow.step.open_link")}
            </Text>
            <If when={(url() ?? "").length > 0}>
              <View class="w-full min-w-0 bg-background p-2">
                <CodeText
                  text={url()}
                  selectable
                  wrap
                  accessibilityLabel={t(
                    "components.oauth_device_flow.accessibility.authorization_url",
                  )}
                  class="w-full text-[11px]"
                />
              </View>
            </If>
            <If when={(url() ?? "").length === 0}>
              <Text class="font-mono text-[11px] text-muted-foreground">
                {t("components.oauth_device_flow.waiting_url")}
              </Text>
            </If>
            <If when={url() !== null && props.onOpenBrowser !== undefined}>
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                <Button
                  label={
                    state() === "browserUnavailable"
                      ? t("components.oauth_device_flow.action.browser_unavailable")
                      : t("components.oauth_device_flow.action.open_browser")
                  }
                  variant="outline"
                  size="sm"
                  icon="link"
                  disabled={state() === "browserUnavailable"}
                  accessibilityLabel={t(
                    "components.oauth_device_flow.action.open_browser_accessibility",
                  )}
                  onPress={props.onOpenBrowser}
                />
                <Text class="min-w-0 flex-1 font-mono text-[11px] text-muted-foreground">
                  {state() === "browserUnavailable"
                    ? t("components.oauth_device_flow.browser_unavailable_note")
                    : t("components.oauth_device_flow.browser_manual_note")}
                </Text>
              </View>
            </If>

            <Text class="font-mono text-[11px] font-bold text-muted-foreground">
              {t("components.oauth_device_flow.step.enter_code")}
            </Text>
            <If when={(code() ?? "").length > 0}>
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 bg-card px-3 py-2">
                <Text
                  testID="oauth-user-code"
                  class="min-w-0 flex-1 truncate font-mono text-xl font-bold tracking-[0.22em] text-foreground"
                >
                  {code() ?? ""}
                </Text>
                <If when={props.onCopyCode !== undefined}>
                  <Button
                    label={t("components.oauth_device_flow.action.copy_code")}
                    variant="outline"
                    size="xs"
                    icon="copy"
                    accessibilityLabel={t(
                      "components.oauth_device_flow.action.copy_code_accessibility",
                    )}
                    onPress={props.onCopyCode}
                  />
                </If>
              </View>
            </If>
            <If when={(code() ?? "").length === 0}>
              <Text class="font-mono text-[11px] text-muted-foreground">
                {t("components.oauth_device_flow.no_code")}
              </Text>
            </If>
            <If when={state() === "waiting"}>
              <ShimmerLabel
                label={t("components.oauth_device_flow.waiting_authorization")}
                state="running"
                slowed
                accessibilityLabel={t(
                  "components.oauth_device_flow.waiting_authorization",
                )}
              />
            </If>
          </View>
        </If>

        <If when={state() === "success"}>
          <NoticeBanner
            tone="success"
            title={t("components.oauth_device_flow.success.title")}
            body={successBody()}
            accessibilityLabel={t(
              "components.oauth_device_flow.success.accessibility",
            )}
          />
        </If>

        <If when={state() === "expired"}>
          <NoticeBanner
            tone="warning"
            title={t("components.oauth_device_flow.expired.title")}
            body={t("components.oauth_device_flow.expired.body")}
            accessibilityLabel={t(
              "components.oauth_device_flow.expired.accessibility",
            )}
          />
        </If>

        <If when={state() === "denied"}>
          <NoticeBanner
            tone="danger"
            title={t("components.oauth_device_flow.denied.title")}
            body={t("components.oauth_device_flow.denied.body")}
            accessibilityLabel={t(
              "components.oauth_device_flow.denied.accessibility",
            )}
          />
        </If>

        <If when={error() !== null}>
          <NoticeBanner
            tone="danger"
            title={t("components.oauth_device_flow.error.title")}
            body={error() ?? ""}
            accessibilityLabel={t(
              "components.oauth_device_flow.error.accessibility",
            )}
          />
        </If>

        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-t border-border pt-2">
          <If
            when={
              (state() === "ready" ||
                state() === "waiting" ||
                state() === "browserUnavailable") &&
              props.onCancel !== undefined
            }
          >
            <Button
              label={t("components.oauth_device_flow.action.cancel")}
              variant="ghost"
              size="sm"
              accessibilityLabel={t(
                "components.oauth_device_flow.action.cancel_accessibility",
              )}
              onPress={props.onCancel}
            />
          </If>
          <If
            when={
              (state() === "expired" ||
                state() === "denied" ||
                state() === "browserUnavailable") &&
              props.onRestart !== undefined
            }
          >
            <Button
              label={t("components.oauth_device_flow.action.new_code")}
              variant="outline"
              size="sm"
              icon="refresh"
              accessibilityLabel={t(
                "components.oauth_device_flow.action.new_code_accessibility",
              )}
              onPress={props.onRestart}
            />
          </If>
          <If when={state() === "success" && props.onDone !== undefined}>
            <Button
              label={t("components.oauth_device_flow.action.done")}
              size="sm"
              accessibilityLabel={t(
                "components.oauth_device_flow.action.done_accessibility",
              )}
              onPress={props.onDone}
            />
          </If>
        </View>
      </View>
    );
  };

  return (
    <If
      when={embedded()}
      else={
        <Dialog
          open={open()}
          onOpenChange={({ open: next }) => props.onOpenChange?.(next)}
        >
          <DialogContent showCloseButton={false} class="max-w-[640px]">
            <DialogHeader>
              <DialogTitle
                text={t("components.oauth_device_flow.dialog.title", {
                  provider: provider(),
                })}
              />
              <DialogDescription
                text={t("components.oauth_device_flow.dialog.description")}
              />
            </DialogHeader>
            <DialogBody
              testID="oauth-device-panel"
              size="md"
              accessibilityLabel={t(
                "components.oauth_device_flow.dialog.accessibility",
              )}
            >
              {content()}
            </DialogBody>
            <DialogFooter>
              <Button
                label={t("components.oauth_device_flow.action.close")}
                variant="ghost"
                size="sm"
                accessibilityLabel={t(
                  "components.oauth_device_flow.action.close_accessibility",
                )}
                onPress={() => props.onOpenChange?.(false)}
              />
            </DialogFooter>
          </DialogContent>
        </Dialog>
      }
    >
      <View class="flex w-full min-w-0 flex-col">{content()}</View>
    </If>
  );
}

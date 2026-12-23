import { Text, View } from "nsh";
import { t } from "nsh/i18n";
import { localizeHostMessage } from "../host-messages";
import { Badge, Button, NoticeBanner } from "nsh-glyph";
import { read, type Readable } from "./shared";

export type TrustPromptState = "pending" | "submitting" | "trusted" | "revoked";

export interface TrustPromptProps {
  projectPath: Readable<string>;
  projectName?: Readable<string | null>;
  state?: Readable<TrustPromptState>;
  error?: Readable<string | null>;
  compact?: boolean;
  onTrust?: () => void;
  onDecline?: () => void;
  onCancel?: () => void;
  onRevoke?: () => void;
  onTrustAgain?: () => void;
}

export function TrustPrompt(props: TrustPromptProps) {
  const state = () => read(props.state ?? "pending");
  const name = () => read(props.projectName ?? null) || read(props.projectPath);
  const error = () => read(props.error ?? null);
  const compact = props.compact === true;

  return (
    <View testID="trust-prompt" class="flex w-full min-w-0 flex-col gap-2">
      <If
        when={
          state() === "trusted"
        }
      >
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 border-l-primary bg-card px-3 py-2">
          <Badge label={t("components.trust_prompt.trusted.badge")} variant="accent" />
          <Text class="min-w-0 flex-1 truncate font-mono text-meta font-bold text-foreground">
            {t("components.trust_prompt.trusted.detail", { name: name() })}
          </Text>
          <If when={props.onRevoke !== undefined}>
            <Button
              label={t("components.trust_prompt.trusted.action")}
              icon="close"
              variant="ghost"
              size="xs"
              accessibilityLabel={t(
                "components.trust_prompt.trusted.action_accessibility",
              )}
              onPress={props.onRevoke}
            />
          </If>
        </View>
      </If>

      <If when={state() === "revoked"}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 border-l-border bg-card px-3 py-2">
          <Badge label={t("components.trust_prompt.revoked.badge")} variant="outline" dot />
          <Text class="min-w-0 flex-1 truncate font-mono text-meta text-muted-foreground">
            {t("components.trust_prompt.revoked.detail", { name: name() })}
          </Text>
          <Button
            label={t("components.trust_prompt.revoked.action")}
            icon="check"
            variant="outline"
            size="xs"
            accessibilityLabel={t(
              "components.trust_prompt.revoked.action_accessibility",
            )}
            onPress={props.onTrustAgain}
          />
        </View>
      </If>

      <If when={compact && (state() === "pending" || state() === "submitting")}>
        <View class="flex w-full min-w-0 flex-col gap-2 border-l-2 border-l-primary bg-card px-3 py-2">
          <Text class="min-w-0 truncate font-mono text-meta font-bold text-foreground">
            {t("components.trust_prompt.pending.title", { name: name() })}
          </Text>
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-1">
            <Button
              label={
                state() === "submitting"
                  ? t("components.trust_prompt.compact.submitting")
                  : t("components.trust_prompt.compact.trust")
              }
              icon="check"
              size="xs"
              loading={state() === "submitting"}
              disabled={state() === "submitting"}
              accessibilityLabel={t(
                "components.trust_prompt.pending.trust_accessibility",
              )}
              onPress={props.onTrust}
            />
            <Button
              label={t("components.trust_prompt.pending.decline")}
              icon="close"
              variant="outline"
              size="xs"
              disabled={state() === "submitting"}
              accessibilityLabel={t(
                "components.trust_prompt.pending.decline_accessibility",
              )}
              onPress={props.onDecline}
            />
          </View>
        </View>
      </If>

      <If when={!compact && (state() === "pending" || state() === "submitting")}>
        <View class="flex w-full min-w-0 flex-col gap-2 border-l-2 border-l-primary bg-card px-3 py-2">
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
            <Text class="font-mono text-meta font-bold text-foreground">
              {t("components.trust_prompt.pending.title", { name: name() })}
            </Text>
            <Badge
              label={t("components.trust_prompt.pending.badge")}
              variant="outline"
            />
          </View>
          <Text class="font-mono text-body leading-relaxed text-muted-foreground">
            {t("components.trust_prompt.pending.body")}
          </Text>
          <View class="flex w-full min-w-0 flex-col gap-1">
            <Text class="font-mono text-meta text-foreground">
              {t("components.trust_prompt.pending.agents")}
            </Text>
            <Text class="font-mono text-meta text-foreground">
              {t("components.trust_prompt.pending.skills")}
            </Text>
            <Text class="font-mono text-meta text-foreground">
              {t("components.trust_prompt.pending.commands")}
            </Text>
          </View>
          <Text class="font-mono text-meta text-muted-foreground">
            {t("components.trust_prompt.pending.note")}
          </Text>
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
            <Button
              label={
                state() === "submitting"
                  ? t("components.trust_prompt.pending.submitting")
                  : t("components.trust_prompt.pending.trust")
              }
              icon="check"
              size="sm"
              loading={state() === "submitting"}
              disabled={state() === "submitting"}
              accessibilityLabel={t(
                "components.trust_prompt.pending.trust_accessibility",
              )}
              onPress={props.onTrust}
            />
            <Button
              label={t("components.trust_prompt.pending.decline")}
              icon="close"
              variant="outline"
              size="sm"
              disabled={state() === "submitting"}
              accessibilityLabel={t(
                "components.trust_prompt.pending.decline_accessibility",
              )}
              onPress={props.onDecline}
            />
            <Button
              label={t("components.trust_prompt.pending.cancel")}
              icon="close"
              variant="ghost"
              size="sm"
              disabled={state() === "submitting"}
              accessibilityLabel={t(
                "components.trust_prompt.pending.cancel_accessibility",
              )}
              onPress={props.onCancel}
            />
          </View>
        </View>
      </If>

      <If when={error() !== null}>
        <NoticeBanner
          tone="danger"
          title={t("components.trust_prompt.error.title")}
          body={localizeHostMessage(error())}
          accessibilityLabel={t("components.trust_prompt.error.accessibility")}
        />
      </If>
    </View>
  );
}

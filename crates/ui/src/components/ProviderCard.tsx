import { Text, View } from "nsh";
import { t } from "nsh/i18n";
import { localizeCredential, localizeHostMessage } from "../host-messages";
import { Badge, Button, Card, Spinner } from "nsh-glyph";
import { read, type Readable } from "./shared";

export type ProviderState =
  | "unconfigured"
  | "signedOut"
  | "signingIn"
  | "signedIn"
  | "error"
  | "testing";

export interface ProviderView {
  name: string;
  label: string;
  protocol?: "oauth" | "api_key" | "local" | string;
  apiBase?: string | null;
  modelCount?: number;
  state: ProviderState;
  error?: string | null;
  reason?: string | null;
  credential?: string | null;
  default?: boolean;
}

export interface ProviderCardProps {
  providers: Readable<ProviderView[]>;
  canAdd?: Readable<boolean>;
  addReason?: string;
  onConnect?: (provider: ProviderView) => void;
  onTest?: (provider: ProviderView) => void;
  onRetry?: (provider: ProviderView) => void;
  onSetDefault?: (provider: ProviderView) => void;
  onAdd?: () => void;
}

function protocolLabel(protocol: string | undefined): string {
  switch (protocol) {
    case "oauth":
      return t("components.provider_card.protocol.oauth");
    case "api_key":
      return t("components.provider_card.protocol.api_key");
    case "local":
      return t("components.provider_card.protocol.local");
    default:
      return t("components.provider_card.protocol.not_set");
  }
}

function stateLabel(state: ProviderState): string {
  switch (state) {
    case "unconfigured":
      return t("components.provider_card.state.unconfigured");
    case "signedOut":
      return t("components.provider_card.state.signed_out");
    case "signingIn":
      return t("components.provider_card.state.signing_in");
    case "signedIn":
      return t("components.provider_card.state.signed_in");
    case "error":
      return t("components.provider_card.state.error");
    case "testing":
      return t("components.provider_card.state.testing");
  }
}

function providerSummary(provider: ProviderView): string {
  const count = provider.modelCount ?? 0;
  const state = stateLabel(provider.state);
  if (provider.apiBase) {
    return count === 1
      ? t("components.provider_card.summary.with_base_one", {
          state,
          api_base: provider.apiBase,
          count,
        })
      : t("components.provider_card.summary.with_base_many", {
          state,
          api_base: provider.apiBase,
          count,
        });
  }
  return count === 1
    ? t("components.provider_card.summary.no_base_one", { state, count })
    : t("components.provider_card.summary.no_base_many", { state, count });
}

export function ProviderCard(props: ProviderCardProps) {
  const providers = () => read(props.providers);
  const canAdd = () => read(props.canAdd ?? true);

  return (
    <Card
      testID="provider-card"
      eyebrow={t("components.provider_card.eyebrow")}
      title={t("components.provider_card.title")}
      class="w-full min-w-0"
    >
      <View class="flex w-full min-w-0 flex-col gap-2">
        <If when={providers().length === 0}>
          <Text class="font-mono text-meta text-muted-foreground">
            {t("components.provider_card.empty")}
          </Text>
        </If>
        {providers().map((provider) => (
          <View class="flex w-full min-w-0 flex-col gap-1 border-b border-border pb-2 last:border-b-0 last:pb-0">
            <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
              <If
                when={
                  provider.state === "signingIn" ||
                  provider.state === "testing"
                }
              >
                <Spinner
                  variant="matrix"
                  size="sm"
                  accessibilityLabel={stateLabel(provider.state)}
                />
              </If>
              <If
                when={
                  provider.state !== "signingIn" &&
                  provider.state !== "testing"
                }
              >
                <Text
                  class={`font-mono text-meta font-bold ${
                    provider.state === "error"
                      ? "text-destructive"
                      : provider.state === "signedIn"
                        ? "text-accent-foreground"
                        : "text-muted-foreground"
                  }`}
                >
                  {provider.state === "error"
                    ? "[ERR]"
                    : provider.state === "signedIn"
                      ? "[OK]"
                      : provider.state === "signedOut"
                        ? "○"
                        : "[ ]"}
                </Text>
              </If>
              <Text class="min-w-0 flex-1 truncate font-mono text-meta font-bold text-foreground">
                {provider.label || provider.name}
              </Text>
              <Badge
                label={protocolLabel(provider.protocol)}
                variant="outline"
              />
              <If when={provider.default === true}>
                <Badge label={t("components.provider_card.default_badge")} variant="accent" />
              </If>
            </View>
            <Text class="truncate font-mono text-meta text-muted-foreground">
              {providerSummary(provider)}
            </Text>
            <If when={(provider.credential ?? "").length > 0}>
              <Text class="truncate font-mono text-meta text-muted-foreground">
                {t("components.provider_card.auth", {
                  credential: localizeCredential(provider.credential ?? ""),
                })}
              </Text>
            </If>
            <If when={(provider.error ?? provider.reason ?? "").length > 0}>
              <Text class="font-mono text-meta text-destructive">
                {localizeHostMessage(provider.error ?? provider.reason ?? "")}
              </Text>
            </If>
            <View class="flex w-full min-w-0 flex-row flex-wrap items-center justify-end gap-2">
              <If
                when={
                  (provider.state === "signedOut" ||
                    provider.state === "unconfigured") &&
                  props.onConnect !== undefined
                }
              >
                <Button
                  label={t("components.provider_card.action.connect")}
                  variant="outline"
                  size="xs"
                  icon="link"
                  disabled={provider.state === "signingIn"}
                  accessibilityLabel={t(
                    "components.provider_card.action.connect_accessibility",
                    { label: provider.label },
                  )}
                  onPress={() => props.onConnect?.(provider)}
                />
              </If>
              <If
                when={
                  provider.state === "signedIn" &&
                  props.onTest !== undefined
                }
              >
                <Button
                  label={t("components.provider_card.action.test")}
                  variant="ghost"
                  size="xs"
                  icon="refresh"
                  accessibilityLabel={t(
                    "components.provider_card.action.test_accessibility",
                    { label: provider.label },
                  )}
                  onPress={() => props.onTest?.(provider)}
                />
              </If>
              <If
                when={
                  provider.state === "signedIn" &&
                  provider.default !== true &&
                  props.onSetDefault !== undefined
                }
              >
                <Button
                  label={t("components.provider_card.action.set_default")}
                  icon="star"
                  variant="ghost"
                  size="xs"
                  accessibilityLabel={t(
                    "components.provider_card.action.set_default_accessibility",
                    { label: provider.label },
                  )}
                  onPress={() => props.onSetDefault?.(provider)}
                />
              </If>
              <If
                when={provider.state === "error" && props.onRetry !== undefined}
              >
                <Button
                  label={t("components.provider_card.action.retry")}
                  variant="outline"
                  size="xs"
                  icon="refresh"
                  accessibilityLabel={t(
                    "components.provider_card.action.retry_accessibility",
                    { label: provider.label },
                  )}
                  onPress={() => props.onRetry?.(provider)}
                />
              </If>
            </View>
          </View>
        ))}
        <If when={props.onAdd !== undefined}>
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-t border-border pt-2">
            <Button
              label={t("components.provider_card.action.add_provider")}
              variant="outline"
              size="xs"
              icon="plus"
              disabled={!canAdd()}
              accessibilityLabel={t(
                "components.provider_card.action.add_provider_accessibility",
              )}
              onPress={props.onAdd}
            />
            <If when={!canAdd()}>
              <Text class="min-w-0 flex-1 font-mono text-meta text-muted-foreground">
                {props.addReason ?? t("components.provider_card.add_unavailable")}
              </Text>
            </If>
          </View>
        </If>
      </View>
    </Card>
  );
}

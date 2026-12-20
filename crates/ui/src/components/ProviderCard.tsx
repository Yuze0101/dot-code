import { Text, View } from "nsh";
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
      return "[OAUTH]";
    case "api_key":
      return "[API KEY]";
    case "local":
      return "[LOCAL]";
    default:
      return "[NOT SET]";
  }
}

function stateLabel(state: ProviderState): string {
  switch (state) {
    case "unconfigured":
      return "Not configured";
    case "signedOut":
      return "Signed out";
    case "signingIn":
      return "Signing in...";
    case "signedIn":
      return "Connected";
    case "error":
      return "Connection error";
    case "testing":
      return "Testing connection...";
  }
}

export function ProviderCard(props: ProviderCardProps) {
  const providers = () => read(props.providers);
  const canAdd = () => read(props.canAdd ?? true);

  return (
    <Card
      testID="provider-card"
      eyebrow=":: PROVIDERS"
      title="Connections"
      class="w-full min-w-0"
    >
      <View class="flex w-full min-w-0 flex-col gap-2">
        <If when={providers().length === 0}>
          <Text class="font-mono text-[11px] text-muted-foreground">
            NO PROVIDERS CONFIGURED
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
                  class={`font-mono text-[11px] font-bold ${
                    provider.state === "error"
                      ? "text-destructive"
                      : provider.state === "signedIn"
                        ? "text-primary"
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
              <Text class="min-w-0 flex-1 truncate font-mono text-xs font-bold text-foreground">
                {provider.label || provider.name}
              </Text>
              <Badge
                label={protocolLabel(provider.protocol)}
                variant="outline"
              />
              <If when={provider.default === true}>
                <Badge label="★ DEFAULT" variant="accent" />
              </If>
            </View>
            <Text class="truncate font-mono text-[11px] text-muted-foreground">
              {`${stateLabel(provider.state)}${
                provider.apiBase ? ` · ${provider.apiBase}` : ""
              } · ${provider.modelCount ?? 0} model${
                (provider.modelCount ?? 0) === 1 ? "" : "s"
              }`}
            </Text>
            <If when={(provider.credential ?? "").length > 0}>
              <Text class="truncate font-mono text-[11px] text-muted-foreground">
                {`AUTH ${provider.credential ?? ""}`}
              </Text>
            </If>
            <If when={(provider.error ?? provider.reason ?? "").length > 0}>
              <Text class="font-mono text-[11px] text-destructive">
                {provider.error ?? provider.reason ?? ""}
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
                  label="CONNECT"
                  variant="outline"
                  size="xs"
                  icon="link"
                  disabled={provider.state === "signingIn"}
                  accessibilityLabel={`Connect ${provider.label}`}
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
                  label="TEST"
                  variant="ghost"
                  size="xs"
                  icon="refresh"
                  accessibilityLabel={`Test connection ${provider.label}`}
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
                  label="SET DEFAULT"
                  variant="ghost"
                  size="xs"
                  accessibilityLabel={`Set ${provider.label} as default`}
                  onPress={() => props.onSetDefault?.(provider)}
                />
              </If>
              <If
                when={provider.state === "error" && props.onRetry !== undefined}
              >
                <Button
                  label="RETRY"
                  variant="outline"
                  size="xs"
                  icon="refresh"
                  accessibilityLabel={`Retry ${provider.label}`}
                  onPress={() => props.onRetry?.(provider)}
                />
              </If>
            </View>
          </View>
        ))}
        <If when={props.onAdd !== undefined}>
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-t border-border pt-2">
            <Button
              label="ADD PROVIDER"
              variant="outline"
              size="xs"
              icon="plus"
              disabled={!canAdd()}
              accessibilityLabel="Add provider"
              onPress={props.onAdd}
            />
            <If when={!canAdd()}>
              <Text class="min-w-0 flex-1 font-mono text-[11px] text-muted-foreground">
                {props.addReason ?? "Connection editing is unavailable here."}
              </Text>
            </If>
          </View>
        </If>
      </View>
    </Card>
  );
}

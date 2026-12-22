import { linkedSignal, platform, Scroll, Text, View, type Signal } from "nsh";
import { t } from "nsh/i18n";
import {
  Alert,
  AlertAction,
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
  Input,
  Item,
  ItemContent,
  ItemDescription,
  ItemTitle,
  Spinner,
  ToggleGroup,
  ToggleGroupItem,
} from "nsh-glyph";
import {
  CONTEXT_CHUNK_BYTES,
  emptyContextView,
  formatCost,
  formatExpiry,
  formatTokens,
  localizedModelName,
  localizedSessionTitle,
  localizedStatus,
  parseActionResult,
  parseOutputChunk,
} from "./workspace-state";
import {
  localizeCredential,
  localizeGuidance,
  localizeHostMessage,
} from "./host-messages";
import type {
  ContextView,
  DirInfo,
  PreparedImage,
  Snapshot,
  WorkbenchClient,
} from "./workspace-types";

export function ModelDialog(props: {
  open: () => boolean;
  onOpenChange: (open: boolean) => void;
  snapshot: () => Snapshot;
  client: WorkbenchClient;
  onRefresh: () => void;
}) {
  const terminal = platform.idiom === "terminal";
  const chosen = linkedSignal(() => {
    props.open();
    return "";
  });
  const apiKey = linkedSignal(() => {
    props.open();
    return "";
  });
  const customOpen = linkedSignal(() => {
    props.open();
    return false;
  });
  const customName = linkedSignal(() => {
    props.open();
    return "";
  });
  const customBase = linkedSignal(() => {
    props.open();
    return "";
  });
  const customEnv = linkedSignal(() => {
    props.open();
    return "";
  });
  const message = linkedSignal<string | null>(() => {
    props.open();
    return null;
  });
  const error = linkedSignal<string | null>(() => {
    props.open();
    return null;
  });

  const selectedName = () =>
    chosen() ||
    (props.snapshot().profiles.some((item) => item.name === props.snapshot().connection)
      ? props.snapshot().connection
      : "") ||
    props.snapshot().profiles.find((item) => item.default)?.name ||
    props.snapshot().profiles[0]?.name ||
    "";

  const profile = () =>
    props.snapshot().profiles.find((item) => item.name === selectedName()) ?? null;

  const oauthProfile = () =>
    props.snapshot().profiles.find((item) => item.name === "chatgpt") ??
    props.snapshot().profiles.find((item) => item.oauth) ??
    null;

  const defaultName = () =>
    props.snapshot().profiles.find((item) => item.default)?.name ?? "";

  const signedInOAuth = () => {
    const account = oauthProfile();
    return account?.oauthAccount ? account : null;
  };

  const modelsForSelected = () => {
    const catalog = props.snapshot().models;
    return catalog.connection === selectedName() ? catalog.models : [];
  };

  const oauthStatus = () => {
    const account = oauthProfile();
    if (!account) {
      return t("dialogs.model.oauth_not_signed_in");
    }
    if (account.oauthAccount) {
      const expiry = formatExpiry(account.oauthExpiresAt);
      return expiry
        ? t("dialogs.model.oauth_signed_in_expires", {
            account: account.oauthAccount,
            expiry,
          })
        : t("dialogs.model.oauth_signed_in", { account: account.oauthAccount });
    }
    return localizeGuidance(account.guidance) ??
      t("dialogs.model.oauth_configured_fallback");
  };

  const oauthAccountLabel = () => {
    const account = oauthProfile();
    return account?.oauthAccount
      ? t("dialogs.model.oauth_account_signed_in", { account: account.oauthAccount })
      : t("dialogs.model.oauth_account_none");
  };

  const sessionModelCurrent = (modelId: string) =>
    props.snapshot().activeId !== null &&
    selectedName() === props.snapshot().connection &&
    modelId === props.snapshot().model;

  const chooseProfile = (name: string) => {
    chosen.set(name);
    apiKey.set("");
    message.set(null);
    error.set(null);
    props.client.loadModels(name);
  };

  const reloadModels = () => {
    const name = selectedName();
    if (!name) {
      return;
    }
    props.client.loadModels(name);
  };

  const saveKey = () => {
    const current = profile();
    const key = apiKey().trim();
    if (!current || !key) {
      return;
    }
    const result = parseActionResult(props.client.saveApiKey(current.name, key));
    if (!result.ok) {
      message.set(null);
      error.set(
        result.error ?? t("dialogs.model.api_key_save_failed", { name: current.name }),
      );
      return;
    }
    apiKey.set("");
    error.set(null);
    message.set(
      result.message ?? t("dialogs.model.api_key_saved", { name: current.name }),
    );
    props.client.loadModels(current.name);
  };

  const chooseModel = (connection: string, modelId: string) => {
    const result = parseActionResult(props.client.selectModel(connection, modelId));
    if (!result.ok) {
      message.set(null);
      error.set(result.error ?? t("dialogs.model.model_switch_failed", { model: modelId }));
      return;
    }
    error.set(null);
    message.set(
      result.message ??
        t("dialogs.model.model_selected", {
          model: modelId,
          connection,
        }),
    );
  };

  const connectionNeedsDefaultModel = () => {
    const current = profile();
    return current !== null && current.defaultModel === null && current.model === "";
  };

  const setConnectionDefaultModel = (connection: string, modelId: string) => {
    const result = parseActionResult(props.client.setDefaultModel(connection, modelId));
    if (!result.ok) {
      message.set(null);
      error.set(
        result.error ??
          t("dialogs.model.default_model_set_failed", { connection }),
      );
      return;
    }
    error.set(null);
    message.set(
      result.message ??
        t("dialogs.model.default_model_set", {
          model: modelId,
          connection,
        }),
    );
  };

  const setDefault = (connection: string) => {
    const result = parseActionResult(props.client.setDefaultConnection(connection));
    if (!result.ok) {
      message.set(null);
      error.set(result.error ?? t("dialogs.model.default_set_failed", { connection }));
      return;
    }
    error.set(null);
    message.set(result.message ?? t("dialogs.model.default_set", { connection }));
  };

  const createCustom = () => {
    const name = customName().trim();
    const base = customBase().trim();
    const env = customEnv().trim();
    if (!name || !base || !env) {
      message.set(null);
      error.set(t("dialogs.model.custom_required_error"));
      return;
    }
    const result = parseActionResult(props.client.saveCustomConnection(name, base, env));
    if (!result.ok) {
      message.set(null);
      error.set(result.error ?? t("dialogs.model.custom_add_failed", { name }));
      return;
    }
    customName.set("");
    customBase.set("");
    customEnv.set("");
    customOpen.set(false);
    chosen.set(name);
    apiKey.set("");
    error.set(null);
    message.set(result.message ?? t("dialogs.model.custom_added", { name }));
    props.client.loadModels(name);
  };

  const startOAuth = () => {
    message.set(null);
    error.set(null);
    const started = props.client.startOauth(terminal);
    if (!started && !props.snapshot().oauth.pending) {
      const failure = props.snapshot().oauth.error;
      error.set(failure ?? t("dialogs.model.oauth_start_failed"));
    }
  };

  const signOut = () => {
    const account = signedInOAuth();
    const service = account?.name ?? "chatgpt";
    const result = parseActionResult(props.client.signOut(service));
    if (!result.ok) {
      message.set(null);
      error.set(result.error ?? t("dialogs.model.oauth_sign_out_failed", { service }));
      return;
    }
    chosen.set("");
    apiKey.set("");
    error.set(null);
    message.set(result.message ?? t("dialogs.model.oauth_signed_out", { service }));
  };

  const setOpen = (open: boolean) => {
    props.onOpenChange(open);
  };

  return (
    <Dialog open={props.open()} onOpenChange={({ open }) => setOpen(open)}>
      <DialogContent showCloseButton={false} class="max-w-[760px]">
        <DialogHeader>
          <DialogTitle text={t("dialogs.model.title")} />
          <DialogDescription text={t("dialogs.model.description")} />
        </DialogHeader>
        <DialogBody
          testID="model-panel"
          size="lg"
          accessibilityLabel={t("dialogs.model.accessibility")}
        >
          <View class="flex w-full min-w-0 flex-col gap-3">
            <Item
              testID="connection-summary"
              variant="card"
              density="compact"
              class="w-full flex-col items-stretch gap-1"
            >
              <ItemTitle
                testID="session-model-summary"
                text={t("dialogs.model.session_summary", {
                  connection: props.snapshot().connection || t("dialogs.common.none"),
                  model: localizedModelName(props.snapshot().model),
                })}
                truncate
                class="text-[11px] text-muted-foreground"
              />
              <ItemDescription
                testID="default-connection-summary"
                text={t("dialogs.model.default_summary", {
                  connection: defaultName() || t("dialogs.common.none"),
                })}
                truncate
                class="text-[11px]"
              />
            </Item>

            <View
              testID="approval-policy-section"
              class="flex w-full min-w-0 flex-col gap-1"
            >
              <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                {t("dialogs.model.approval_policy_heading")}
              </Text>
              <ToggleGroup
                type="single"
                value={[props.snapshot().approvalPolicy]}
                size="sm"
                onValueChange={(event) => {
                  const policy = event.value[0];
                  if (!policy || policy === props.snapshot().approvalPolicy) {
                    return;
                  }
                  const result = parseActionResult(
                    props.client.setApprovalPolicy(policy),
                  );
                  if (!result.ok) {
                    message.set(null);
                    error.set(
                      result.error ?? t("dialogs.model.approval_policy_change_failed"),
                    );
                    return;
                  }
                  error.set(null);
                  message.set(
                    result.message ?? t("dialogs.model.approval_policy_set", { policy }),
                  );
                  props.onRefresh();
                }}
              >
                <ToggleGroupItem
                  value="allow_all"
                  label={t("dialogs.model.approval_policy_allow_all")}
                  description={t("dialogs.model.approval_policy_allow_all_desc")}
                />
                <ToggleGroupItem
                  value="dangerous"
                  label={t("dialogs.model.approval_policy_dangerous")}
                  description={t("dialogs.model.approval_policy_dangerous_desc")}
                />
                <ToggleGroupItem
                  value="ask"
                  label={t("dialogs.model.approval_policy_ask")}
                  description={t("dialogs.model.approval_policy_ask_desc")}
                />
              </ToggleGroup>
              <Text class="font-mono text-[11px] text-muted-foreground">
                {t("dialogs.model.approval_policy_note")}
              </Text>
            </View>

            <If when={props.snapshot().activeId === null}>
              <Alert title={t("dialogs.model.no_active_session_title")} tone="warning" class="w-full">
                <Text class="w-full font-mono text-[11px] text-foreground">
                  {t("dialogs.model.no_active_session_body")}
                </Text>
              </Alert>
            </If>

            <If when={message() !== null}>
              <Alert title={t("dialogs.model.connection_updated_title")} tone="success" class="w-full">
                <Text testID="model-message" class="w-full font-mono text-[11px] text-foreground">
                  {message() ?? ""}
                </Text>
              </Alert>
            </If>
            <If when={error() !== null}>
              <Alert title={t("dialogs.model.action_failed_title")} tone="danger" class="w-full">
                <Text testID="model-error" class="w-full font-mono text-[11px] text-foreground">
                  {error() ?? ""}
                </Text>
              </Alert>
            </If>

            <Item
              testID="oauth-section"
              variant="card"
              density="compact"
              class="w-full min-w-0 flex-col items-stretch gap-2 p-3"
            >
              <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                {t("dialogs.model.oauth_heading")}
              </Text>
              <Text testID="oauth-account" class="w-full font-mono text-[11px] font-bold text-foreground">
                {oauthAccountLabel()}
              </Text>
              <Text testID="oauth-status" class="w-full font-mono text-[11px] text-foreground">
                {oauthStatus()}
              </Text>
              <View class="flex w-full flex-row flex-wrap items-center gap-2">
                <Button
                  label={
                    props.snapshot().oauth.pending
                      ? t("dialogs.model.oauth_signing_in")
                      : t("dialogs.model.oauth_sign_in_button")
                  }
                  variant="outline"
                  size="sm"
                  accessibilityLabel={t("dialogs.model.oauth_sign_in_accessibility")}
                  disabled={props.snapshot().oauth.pending}
                  onPress={startOAuth}
                />
                <If when={props.snapshot().oauth.pending}>
                  <Spinner
                    variant="matrix"
                    size="sm"
                    accessibilityLabel={t("dialogs.model.oauth_signing_in_accessibility")}
                  />
                </If>
                <If when={signedInOAuth() !== null}>
                  <Button
                    label={t("dialogs.model.oauth_sign_out")}
                    variant="outline"
                    size="sm"
                    accessibilityLabel={t("dialogs.model.oauth_sign_out_accessibility")}
                    disabled={props.snapshot().oauth.pending}
                    onPress={signOut}
                  />
                </If>
              </View>
              <If when={props.snapshot().oauth.url !== null}>
                <CodeText
                  testID="oauth-url"
                  text={props.snapshot().oauth.url ?? ""}
                  selectable
                  accessibilityLabel={t("dialogs.model.oauth_url_accessibility")}
                  class="w-full text-[11px]"
                />
              </If>
              <If when={props.snapshot().oauth.message !== null}>
                <Text testID="oauth-message" class="w-full font-mono text-[11px] text-muted-foreground">
                  {localizeHostMessage(props.snapshot().oauth.message)}
                </Text>
              </If>
              <If when={props.snapshot().oauth.error !== null}>
                <Alert title={t("dialogs.model.oauth_sign_in_failed_title")} tone="danger" class="w-full">
                  <Text testID="oauth-error" class="w-full font-mono text-[11px] text-foreground">
                    {localizeHostMessage(props.snapshot().oauth.error)}
                  </Text>
                </Alert>
              </If>
            </Item>

            <If when={profile() !== null}>
              <Item
                testID="profile-detail"
                variant="card"
                density="compact"
                class="w-full min-w-0 flex-col items-stretch gap-2 p-3"
              >
                <Text class="font-mono text-xs font-bold text-foreground">
                  {profile()?.label === profile()?.name
                    ? (profile()?.label ?? "")
                    : `${profile()?.label ?? ""} · ${profile()?.name ?? ""}`}
                </Text>
                <Text class="w-full truncate font-mono text-[11px] text-muted-foreground">
                  {t("dialogs.model.profile_api", { url: profile()?.apiBase ?? "" })}
                </Text>
                <Text class="w-full font-mono text-[11px] text-muted-foreground">
                  {t("dialogs.model.profile_model", {
                    model: profile()?.model || t("dialogs.model.profile_model_none"),
                  })}
                </Text>
                <If when={connectionNeedsDefaultModel()}>
                  <Text
                    testID="connection-no-default-model"
                    class="w-full font-mono text-[11px] text-muted-foreground"
                  >
                    {t("dialogs.model.profile_no_default_model")}
                  </Text>
                </If>
                <Text testID="profile-credential" class="w-full font-mono text-[11px] font-bold text-foreground">
                  {t("dialogs.model.profile_credential", {
                    credential: localizeCredential(profile()?.credential ?? ""),
                  })}
                </Text>
                <If when={(profile()?.guidance ?? "") !== ""}>
                  <Alert title={t("dialogs.model.credential_required_title")} tone="warning" class="w-full">
                    <Text testID="credential-guidance" class="w-full font-mono text-[11px] text-foreground">
                      {localizeGuidance(profile()?.guidance) ?? ""}
                    </Text>
                    <AlertAction accessibilityLabel={t("dialogs.model.credential_actions_accessibility")}>
                      <If when={profile()?.oauth === true}>
                        <Button
                          label={t("dialogs.common.sign_in")}
                          variant="outline"
                          size="xs"
                          accessibilityLabel={t("dialogs.model.credential_sign_in_accessibility")}
                          disabled={props.snapshot().oauth.pending}
                          onPress={startOAuth}
                        />
                      </If>
                      <If when={profile()?.oauth !== true}>
                        <Button
                          label={t("dialogs.common.refresh")}
                          variant="outline"
                          size="xs"
                          accessibilityLabel={t("dialogs.model.credential_refresh_accessibility")}
                          onPress={() => {
                            props.onRefresh();
                            reloadModels();
                          }}
                        />
                      </If>
                    </AlertAction>
                  </Alert>
                </If>
                <If when={profile()?.oauth !== true}>
                  <View class="flex w-full flex-row items-center gap-2">
                    <Input
                      testID="api-key-input"
                      value={apiKey()}
                      masked
                      placeholder={
                        profile()?.apiKeyEnv
                          ? t("dialogs.model.api_key_placeholder_env", {
                              env: profile()?.apiKeyEnv ?? "",
                            })
                          : t("dialogs.model.api_key_placeholder")
                      }
                      accessibilityLabel={t("dialogs.model.api_key_accessibility")}
                      autoCorrect={false}
                      autoCapitalize="none"
                      submitBehavior="submit"
                      class="min-w-0 flex-1"
                      onChange={(event) => apiKey.set(event.value)}
                      onSubmit={() => saveKey()}
                    />
                    <Button
                      label={t("dialogs.model.save_key_button")}
                      size="sm"
                      accessibilityLabel={t("dialogs.model.save_key_accessibility")}
                      disabled={apiKey().trim().length === 0}
                      onPress={saveKey}
                    />
                  </View>
                </If>
                <If when={profile()?.oauth === true}>
                  <Text class="w-full font-mono text-[11px] text-muted-foreground">
                    {t("dialogs.model.oauth_account_label", {
                      account: profile()?.oauthAccount ?? t("dialogs.model.oauth_not_signed_in_short"),
                    })}
                  </Text>
                </If>
              </Item>
            </If>

            <View testID="model-catalog" class="flex w-full min-w-0 flex-col gap-1">
              <View class="flex w-full flex-row items-center gap-2">
                <Text class="min-w-0 flex-1 truncate font-mono text-[11px] font-bold text-muted-foreground">
                  {t("dialogs.model.models_heading", {
                    connection: selectedName() || t("dialogs.common.none"),
                  })}
                </Text>
                <Button
                  label={t("dialogs.common.refresh")}
                  variant="ghost"
                  size="xs"
                  accessibilityLabel={t("dialogs.model.models_refresh_accessibility")}
                  disabled={!selectedName()}
                  onPress={reloadModels}
                />
              </View>
              <If
                when={
                  props.snapshot().models.loading &&
                  props.snapshot().models.connection === selectedName()
                }
              >
                <View class="flex w-full flex-row items-center gap-2 border border-border bg-background p-2">
                  <Spinner
                    variant="matrix"
                    size="sm"
                    accessibilityLabel={t("dialogs.model.models_loading_accessibility")}
                  />
                  <Text class="font-mono text-[11px] text-muted-foreground">
                    {t("dialogs.model.models_loading")}
                  </Text>
                </View>
              </If>
              <If
                when={
                  props.snapshot().models.error !== null &&
                  props.snapshot().models.connection === selectedName()
                }
              >
                <Alert title={t("dialogs.model.models_unavailable_title")} tone="danger" class="w-full">
                  <Text testID="model-catalog-error" class="w-full font-mono text-[11px] text-foreground">
                    {localizeHostMessage(props.snapshot().models.error)}
                  </Text>
                </Alert>
              </If>
              {modelsForSelected().map((model) => (
                <Item
                  testID={`model-${selectedName()}-${model.id}`}
                  variant="row"
                  density="compact"
                  pressable
                  selected={sessionModelCurrent(model.id)}
                  accessibilityLabel={t("dialogs.model.model_select_accessibility", {
                    model: model.id,
                  })}
                  onPress={() => chooseModel(selectedName(), model.id)}
                >
                  <ItemContent>
                    <ItemTitle
                      text={model.display_name ? `${model.id} · ${model.display_name}` : model.id}
                      truncate
                    />
                  </ItemContent>
                  <If when={sessionModelCurrent(model.id)}>
                    <Badge label={t("dialogs.model.model_current_badge")} variant="accent" />
                  </If>
                  <If when={connectionNeedsDefaultModel()}>
                    <Button
                      label={t("dialogs.model.model_set_default_button")}
                      variant="outline"
                      size="xs"
                      accessibilityLabel={t("dialogs.model.model_set_default_accessibility", {
                        model: model.id,
                        connection: selectedName(),
                      })}
                      onPress={() => setConnectionDefaultModel(selectedName(), model.id)}
                    />
                  </If>
                </Item>
              ))}
              <If
                when={
                  props.snapshot().models.connection === selectedName() &&
                  !props.snapshot().models.loading &&
                  props.snapshot().models.error === null &&
                  modelsForSelected().length === 0
                }
              >
                <Text class="p-2 font-mono text-[11px] text-muted-foreground">
                  {t("dialogs.model.models_empty")}
                </Text>
              </If>
            </View>

            <View class="flex w-full min-w-0 flex-col gap-1">
              <View class="flex w-full flex-row items-center gap-2">
                <Text class="min-w-0 flex-1 font-mono text-[11px] font-bold text-muted-foreground">
                  {t("dialogs.model.connections_heading")}
                </Text>
                <Button
                  label={
                    customOpen()
                      ? t("dialogs.common.cancel")
                      : t("dialogs.model.connections_add_custom")
                  }
                  variant="ghost"
                  size="xs"
                  accessibilityLabel={
                    customOpen()
                      ? t("dialogs.model.connections_cancel_custom_accessibility")
                      : t("dialogs.model.connections_add_custom_accessibility")
                  }
                  onPress={() => customOpen.set(!customOpen())}
                />
              </View>
              <If when={customOpen()}>
                <View
                  testID="custom-connection-form"
                  class="flex w-full min-w-0 flex-col gap-2 border border-border bg-card p-2"
                >
                  <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                    {t("dialogs.model.custom_heading")}
                  </Text>
                  <Input
                    testID="custom-connection-name"
                    value={customName()}
                    placeholder={t("dialogs.model.custom_name_placeholder")}
                    accessibilityLabel={t("dialogs.model.custom_name_accessibility")}
                    autoCorrect={false}
                    autoCapitalize="none"
                    submitBehavior="submit"
                    class="w-full"
                    onChange={(event) => customName.set(event.value)}
                    onSubmit={() => createCustom()}
                  />
                  <Input
                    testID="custom-connection-base"
                    value={customBase()}
                    placeholder={t("dialogs.model.custom_base_placeholder")}
                    accessibilityLabel={t("dialogs.model.custom_base_accessibility")}
                    autoCorrect={false}
                    autoCapitalize="none"
                    submitBehavior="submit"
                    class="w-full"
                    onChange={(event) => customBase.set(event.value)}
                    onSubmit={() => createCustom()}
                  />
                  <Input
                    testID="custom-connection-env"
                    value={customEnv()}
                    placeholder={t("dialogs.model.custom_env_placeholder")}
                    accessibilityLabel={t("dialogs.model.custom_env_accessibility")}
                    autoCorrect={false}
                    autoCapitalize="none"
                    submitBehavior="submit"
                    class="w-full"
                    onChange={(event) => customEnv.set(event.value)}
                    onSubmit={() => createCustom()}
                  />
                  <View class="flex w-full flex-row items-center gap-2">
                    <Text class="min-w-0 flex-1 font-mono text-[11px] text-muted-foreground">
                      {t("dialogs.model.custom_key_note")}
                    </Text>
                    <Button
                      label={t("dialogs.model.custom_create_button")}
                      size="sm"
                      accessibilityLabel={t("dialogs.model.custom_create_accessibility")}
                      disabled={
                        customName().trim().length === 0 ||
                        customBase().trim().length === 0 ||
                        customEnv().trim().length === 0
                      }
                      onPress={createCustom}
                    />
                  </View>
                </View>
              </If>
              {props.snapshot().profiles.map((item) => (
                <Item
                  testID={`profile-${item.name}`}
                  variant="card"
                  density="compact"
                  pressable
                  selected={item.name === selectedName()}
                  accessibilityLabel={t("dialogs.model.connection_select_accessibility", {
                    label: item.label,
                  })}
                  onPress={() => chooseProfile(item.name)}
                  class="w-full min-w-0 flex-col items-stretch gap-1"
                >
                  <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-1">
                    <ItemTitle text={item.label} truncate class="min-w-0 flex-1" />
                    {item.default ? <Badge label={t("dialogs.model.badge_default")} variant="accent" /> : null}
                    <Badge
                      label={
                        item.builtIn
                          ? t("dialogs.model.badge_built_in")
                          : t("dialogs.model.badge_saved")
                      }
                      variant="outline"
                    />
                    {item.oauth ? <Badge label={t("dialogs.model.badge_oauth")} variant="outline" /> : null}
                    <Badge
                      testID={`profile-credential-badge-${item.name}`}
                      label={
                        item.credentialReady
                          ? t("dialogs.model.badge_ready")
                          : t("dialogs.model.badge_missing")
                      }
                      variant={item.credentialReady ? "accent" : "outline"}
                      dot={!item.credentialReady}
                    />
                  </View>
                  <ItemDescription
                    text={t("dialogs.model.connection_detail", {
                      name: item.name,
                      provider: item.provider,
                      model: item.model || t("dialogs.model.connection_no_default_model"),
                    })}
                    truncate
                    class="text-[11px]"
                  />
                  <ItemDescription
                    text={localizeCredential(item.credential)}
                    truncate
                    class="text-[11px]"
                  />
                  <View class="flex w-full flex-row items-center gap-2 border-t border-border pt-1">
                    <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">
                      {item.default
                        ? t("dialogs.model.connection_default_for_new")
                        : t("dialogs.model.connection_not_default")}
                    </Text>
                    <If when={!item.default}>
                      <Button
                        label={t("dialogs.model.connection_set_default_button")}
                        variant="ghost"
                        size="xs"
                        accessibilityLabel={t("dialogs.model.connection_set_default_accessibility", {
                          label: item.label,
                        })}
                        onPress={() => setDefault(item.name)}
                      />
                    </If>
                  </View>
                </Item>
              ))}
            </View>
          </View>
        </DialogBody>
        <DialogFooter>
          <Button
            label={t("dialogs.common.close")}
            variant="ghost"
            size="sm"
            accessibilityLabel={t("dialogs.model.close_accessibility")}
            onPress={() => setOpen(false)}
          />
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function SessionInfoDialog(props: {
  open: () => boolean;
  onOpenChange: (open: boolean) => void;
  snapshot: () => Snapshot;
  client: WorkbenchClient;
}) {
  const viewingContext = linkedSignal(() => {
    props.open();
    return false;
  });
  const context = linkedSignal<ContextView>(() => {
    props.open();
    return emptyContextView();
  });

  const loadContextChunk = (offset: number, append: boolean) => {
    const sessionId = props.snapshot().activeId;
    if (!sessionId) {
      context.set({
        ...emptyContextView(),
        error: t("dialogs.session_info.select_session_error"),
      });
      return;
    }
    context.update((current) => ({ ...current, loading: true, error: null }));
    const chunk = parseOutputChunk(
      props.client.loadContext(sessionId, offset, CONTEXT_CHUNK_BYTES),
    );
    if (!chunk.ok) {
      context.update((current) => ({
        ...current,
        loading: false,
        error: chunk.error ?? t("dialogs.session_info.context_unavailable"),
      }));
      return;
    }
    context.update((current) => ({
      ...current,
      loading: false,
      loaded: true,
      error: null,
      path: chunk.path ?? current.path,
      text: append ? current.text + (chunk.text ?? "") : (chunk.text ?? ""),
      nextOffset: chunk.nextOffset ?? current.nextOffset,
      eof: chunk.eof ?? true,
      size: chunk.size ?? current.size,
    }));
  };

  const openContext = () => {
    if (props.snapshot().activeId === null) {
      return;
    }
    viewingContext.set(true);
    context.set(emptyContextView());
    loadContextChunk(0, false);
  };

  const loadMoreContext = () => {
    const current = context();
    if (!current.loaded || current.eof || current.loading) {
      return;
    }
    loadContextChunk(current.nextOffset, true);
  };

  const close = () => {
    props.onOpenChange(false);
  };

  const back = () => {
    viewingContext.set(false);
    context.set(emptyContextView());
  };

  return (
    <Dialog
      open={props.open()}
      onOpenChange={({ open }) => {
        if (!open) {
          close();
        }
      }}
    >
      <DialogContent showCloseButton={false} class="max-w-[860px]">
        <DialogHeader>
          <DialogTitle
            text={
              viewingContext()
                ? t("dialogs.session_info.title_context")
                : t("dialogs.session_info.title_session")
            }
          />
          <DialogDescription
            text={
              viewingContext()
                ? t("dialogs.session_info.description_context")
                : t("dialogs.session_info.description_session")
            }
          />
        </DialogHeader>
        <DialogBody
          testID="session-info-panel"
          size="lg"
          accessibilityLabel={t("dialogs.session_info.accessibility")}
        >
          <View class="flex w-full min-w-0 flex-col gap-3">
            <If when={!viewingContext()}>
              <View
                testID="session-info-card"
                class="flex w-full min-w-0 flex-col gap-1 border border-border bg-card p-3"
              >
                <Text class="font-mono text-xs font-bold text-foreground">
                  {localizedSessionTitle(props.snapshot().title)}
                </Text>
                <Text testID="session-info-id" class="w-full truncate font-mono text-[11px] text-muted-foreground">
                  {t("dialogs.session_info.id", {
                    id: props.snapshot().activeId ?? t("dialogs.common.none"),
                  })}
                </Text>
                <Text class="w-full font-mono text-[11px] text-muted-foreground">
                  {t("dialogs.session_info.status", {
                    status: localizedStatus(props.snapshot().status),
                    connection: props.snapshot().connection || t("dialogs.common.none"),
                    model: localizedModelName(props.snapshot().model),
                  })}
                </Text>
                <Text class="w-full truncate font-mono text-[11px] text-muted-foreground">
                  {t("dialogs.session_info.cwd", {
                    cwd: props.snapshot().cwd || t("dialogs.common.none"),
                  })}
                </Text>
                <Text class="w-full font-mono text-[11px] text-muted-foreground">
                  {props.snapshot().contextWindow
                    ? t("dialogs.session_info.summary_with_window", {
                        trust: props.snapshot().trusted
                          ? t("dialogs.session_info.project_trusted")
                          : t("dialogs.session_info.project_untrusted"),
                        tokens: formatTokens(props.snapshot().contextTokens),
                        window: formatTokens(props.snapshot().contextWindow!),
                        cost: formatCost(props.snapshot().costUsd),
                      })
                    : t("dialogs.session_info.summary_without_window", {
                        trust: props.snapshot().trusted
                          ? t("dialogs.session_info.project_trusted")
                          : t("dialogs.session_info.project_untrusted"),
                        tokens: formatTokens(props.snapshot().contextTokens),
                        cost: formatCost(props.snapshot().costUsd),
                      })}
                </Text>
              </View>

              <View
                testID="session-context-entry"
                class="flex w-full min-w-0 flex-col gap-2 border border-border bg-card p-3"
              >
                <View class="flex w-full flex-row flex-wrap items-center gap-2">
                  <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                    {t("dialogs.session_info.context_file_heading")}
                  </Text>
                  <Badge label={t("dialogs.session_info.badge_model_maintained")} variant="outline" />
                  <Badge label={t("dialogs.session_info.badge_read_only")} variant="outline" />
                </View>
                <Text class="w-full font-mono text-[11px] text-foreground">
                  {t("dialogs.session_info.context_file_description")}
                </Text>
                <Text class="w-full font-mono text-[11px] text-muted-foreground">
                  context.json
                </Text>
                <View class="flex w-full flex-row items-center gap-2">
                  <Button
                    label={t("dialogs.session_info.view_context_button")}
                    variant="outline"
                    size="sm"
                    accessibilityLabel={t("dialogs.session_info.view_context_accessibility")}
                    disabled={props.snapshot().activeId === null}
                    onPress={openContext}
                  />
                </View>
              </View>
            </If>

            <If when={viewingContext()}>
              <View
                testID="context-viewer"
                class="flex w-full min-w-0 flex-col gap-2 border border-border bg-card p-3"
              >
                <View class="flex w-full flex-row flex-wrap items-center gap-2">
                  <Badge label={t("dialogs.session_info.badge_model_maintained")} variant="outline" />
                  <Badge label={t("dialogs.session_info.badge_read_only")} variant="outline" />
                  <View class="flex-1" />
                  <Text
                    testID="context-size"
                    class="font-mono text-[11px] text-muted-foreground"
                  >
                    {context().loaded
                      ? t("dialogs.session_info.context_size_loaded", {
                          state: context().eof
                            ? t("dialogs.session_info.context_size_full")
                            : t("dialogs.session_info.context_size_preview"),
                          offset: context().nextOffset,
                          size: context().size,
                        })
                      : t("dialogs.session_info.context_size_on_demand")}
                  </Text>
                </View>
                <Text
                  testID="context-path"
                  class="w-full truncate font-mono text-[11px] text-muted-foreground"
                >
                  {context().path || "context.json"}
                </Text>
                <If when={context().loading && !context().loaded}>
                  <View class="flex w-full flex-row items-center gap-2 border border-border bg-background p-2">
                    <Spinner
                      variant="matrix"
                      size="sm"
                      accessibilityLabel={t("dialogs.session_info.context_loading_accessibility")}
                    />
                    <Text class="font-mono text-[11px] text-muted-foreground">
                      {t("dialogs.session_info.context_loading")}
                    </Text>
                  </View>
                </If>
                <If when={context().error !== null}>
                  <Alert title={t("dialogs.session_info.context_unavailable_title")} tone="danger" class="w-full">
                    <Text
                      testID="context-error"
                      class="w-full font-mono text-[11px] text-foreground"
                    >
                      {context().error ?? ""}
                    </Text>
                    <View class="flex w-full flex-row gap-2 pt-1">
                      <Button
                        label={t("dialogs.common.retry")}
                        variant="outline"
                        size="xs"
                        accessibilityLabel={t("dialogs.session_info.context_retry_accessibility")}
                        disabled={context().loading}
                        onPress={() => loadContextChunk(0, false)}
                      />
                    </View>
                  </Alert>
                </If>
                <If when={context().loaded}>
                  <Scroll
                    testID="context-scroll"
                    class="max-h-[340px] w-full border border-border bg-background p-3"
                  >
                    <CodeText
                      testID="context-text"
                      text={context().text}
                      selectable
                      class="w-full text-[11px]"
                    />
                  </Scroll>
                </If>
                <If when={context().loaded && !context().eof}>
                  <View class="flex w-full flex-row items-center gap-2">
                    <Text class="min-w-0 flex-1 font-mono text-[11px] text-muted-foreground">
                      {t("dialogs.session_info.context_bytes", {
                        offset: context().nextOffset,
                        size: context().size,
                      })}
                    </Text>
                    <Button
                      label={t("dialogs.session_info.context_load_more_button")}
                      variant="outline"
                      size="xs"
                      accessibilityLabel={t("dialogs.session_info.context_load_more_accessibility")}
                      disabled={context().loading}
                      onPress={loadMoreContext}
                    />
                  </View>
                </If>
              </View>
            </If>
          </View>
        </DialogBody>
        <DialogFooter>
          <If when={viewingContext()}>
            <Button
              label={t("dialogs.session_info.back_button")}
              variant="ghost"
              size="sm"
              accessibilityLabel={t("dialogs.session_info.back_accessibility")}
              onPress={back}
            />
          </If>
          <Button
            label={t("dialogs.common.close")}
            variant="ghost"
            size="sm"
            accessibilityLabel={t("dialogs.session_info.close_accessibility")}
            onPress={close}
          />
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function ProjectDialog(props: {
  open: () => boolean;
  onOpenChange: (open: boolean) => void;
  snapshot: () => Snapshot;
  path: Signal<string>;
  info: Signal<DirInfo | null>;
  error: Signal<string | null>;
  onInspect: (raw: string) => void;
  onAdd: (target: string) => void;
  onChooseFolder: () => void;
}) {
  const terminal = platform.idiom === "terminal";
  const choosePath = (value: string) => {
    props.path.set(value);
    props.info.set(null);
    props.error.set(null);
  };

  const chooseRecent = (dir: string) => {
    props.path.set(dir);
    props.onInspect(dir);
  };

  const canAdd = () =>
    props.path().trim().length > 0 &&
    props.info()?.exists === true &&
    !props.snapshot().busy;

  return (
    <Dialog open={props.open()} onOpenChange={({ open }) => props.onOpenChange(open)}>
      <DialogContent showCloseButton={false} class="max-w-[720px]">
        <DialogHeader>
          <DialogTitle text={t("dialogs.project.title")} />
          <DialogDescription text={t("dialogs.project.description")} />
        </DialogHeader>
        <DialogBody
          testID="project-panel"
          size="md"
          accessibilityLabel={t("dialogs.project.accessibility")}
        >
          <View class="flex w-full min-w-0 flex-col gap-3">
            <View class="flex w-full min-w-0 flex-col gap-1">
              <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                {t("dialogs.project.directory_heading")}
              </Text>
              <View class="flex w-full flex-row items-center gap-2">
                <Input
                  testID="project-path"
                  value={props.path()}
                  placeholder={t("dialogs.project.path_placeholder")}
                  accessibilityLabel={t("dialogs.project.directory_accessibility")}
                  autoCorrect={false}
                  autoCapitalize="none"
                  submitBehavior="submit"
                  class="min-w-0 flex-1"
                  onChange={(event) => choosePath(event.value)}
                  onSubmit={() => props.onInspect(props.path())}
                />
                <Button
                  label={t("dialogs.project.check_button")}
                  variant="outline"
                  size="sm"
                  accessibilityLabel={t("dialogs.project.check_accessibility")}
                  disabled={props.path().trim().length === 0}
                  onPress={() => props.onInspect(props.path())}
                />
                <If when={!terminal}>
                  <Button
                    label={t("dialogs.project.choose_folder_button")}
                    variant="outline"
                    size="sm"
                    accessibilityLabel={t("dialogs.project.choose_folder_accessibility")}
                    disabled={props.snapshot().busy}
                    onPress={props.onChooseFolder}
                  />
                </If>
              </View>
            </View>

            <If when={props.snapshot().recentDirs.length > 0}>
              <View class="flex w-full min-w-0 flex-col gap-1">
                <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                  {t("dialogs.project.recent_heading")}
                </Text>
                {props.snapshot().recentDirs.map((dir, index) => (
                  <Item
                    testID={`recent-dir-${index}`}
                    variant="row"
                    density="compact"
                    pressable
                    accessibilityLabel={t("dialogs.project.recent_accessibility", { dir })}
                    onPress={() => chooseRecent(dir)}
                  >
                    <ItemContent>
                      <ItemTitle text={dir} truncate class="text-[11px]" />
                    </ItemContent>
                  </Item>
                ))}
              </View>
            </If>

            <If when={props.info() !== null}>
              <View
                testID="project-info"
                class="flex w-full min-w-0 flex-col gap-2 border border-border bg-background p-3"
              >
                <Text testID="project-cwd" class="w-full font-mono text-[11px] text-foreground">
                  {t("dialogs.project.dir", { path: props.info()?.cwd ?? "" })}
                </Text>
                <If when={(props.info()?.root ?? "") !== (props.info()?.cwd ?? "")}>
                  <Text class="w-full font-mono text-[11px] text-muted-foreground">
                    {t("dialogs.project.root", { path: props.info()?.root ?? "" })}
                  </Text>
                </If>
                <If when={(props.info()?.branch ?? "").length > 0}>
                  <Text class="w-full font-mono text-[11px] text-muted-foreground">
                    {t("dialogs.project.branch", {
                      branch: props.info()?.branch ?? "",
                    })}
                  </Text>
                </If>
                <If when={props.info()?.exists === false}>
                  <Alert title={t("dialogs.project.not_found_title")} tone="danger" class="w-full">
                    <Text testID="project-missing" class="w-full font-mono text-[11px] text-foreground">
                      {t("dialogs.project.not_found_message", {
                        path: props.info()?.cwd ?? "",
                      })}
                    </Text>
                  </Alert>
                </If>
                <If when={props.info()?.exists === true}>
                  <If when={props.info()?.trusted === true}>
                    <Badge
                      testID="project-trusted"
                      label={t("dialogs.project.trusted_badge")}
                      variant="accent"
                    />
                  </If>
                  <If when={props.info()?.trusted === false}>
                    <Alert title={t("dialogs.project.not_trusted_title")} tone="warning" class="w-full">
                      <Text class="w-full font-mono text-[11px] text-foreground">
                        {t("dialogs.project.not_trusted_message")}
                      </Text>
                    </Alert>
                  </If>
                </If>
              </View>
            </If>

            <If when={props.error() !== null}>
              <Alert title={t("dialogs.project.error_title")} tone="danger" class="w-full">
                <Text testID="project-error" class="w-full font-mono text-[11px] text-foreground">
                  {props.error() ?? ""}
                </Text>
              </Alert>
            </If>
          </View>
        </DialogBody>
        <DialogFooter>
          <Button
            label={t("dialogs.common.cancel")}
            variant="ghost"
            size="sm"
            accessibilityLabel={t("dialogs.project.cancel_accessibility")}
            onPress={() => props.onOpenChange(false)}
          />
          <Button
            label={t("dialogs.project.add_button")}
            size="sm"
            accessibilityLabel={t("dialogs.project.add_accessibility")}
            disabled={!canAdd()}
            onPress={() => props.onAdd(props.info()?.cwd ?? props.path().trim())}
          />
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function AttachDialog(props: {
  open: () => boolean;
  onOpenChange: (open: boolean) => void;
  path: () => string;
  onPath: (value: string) => void;
  error: () => string | null;
  images: () => PreparedImage[];
  onAdd: (raw: string) => void;
  onChoose: () => void;
}) {
  const terminal = platform.idiom === "terminal";
  const canAdd = () =>
    props.path().trim().length > 0 && props.images().length < 8;
  return (
    <Dialog open={props.open()} onOpenChange={({ open }) => props.onOpenChange(open)}>
      <DialogContent showCloseButton={false} class="max-w-[640px]">
        <DialogHeader>
          <DialogTitle text={t("dialogs.attach.title")} />
          <DialogDescription text={t("dialogs.attach.description")} />
        </DialogHeader>
        <DialogBody
          testID="attach-panel"
          size="sm"
          accessibilityLabel={t("dialogs.attach.accessibility")}
        >
          <View class="flex w-full min-w-0 flex-col gap-3">
            <View class="flex w-full min-w-0 flex-col gap-1">
              <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                {t("dialogs.attach.image_file_heading")}
              </Text>
              <View class="flex w-full flex-row items-center gap-2">
                <Input
                  testID="attach-path"
                  value={props.path()}
                  placeholder={t("dialogs.attach.path_placeholder")}
                  accessibilityLabel={t("dialogs.attach.image_path_accessibility")}
                  autoCorrect={false}
                  autoCapitalize="none"
                  submitBehavior="submit"
                  class="min-w-0 flex-1"
                  onChange={(event) => props.onPath(event.value)}
                  onSubmit={() => props.onAdd(props.path())}
                />
                <Button
                  label={t("dialogs.attach.add_button")}
                  variant="outline"
                  size="sm"
                  accessibilityLabel={t("dialogs.attach.add_accessibility")}
                  disabled={!canAdd()}
                  onPress={() => props.onAdd(props.path())}
                />
                <If when={!terminal}>
                  <Button
                    label={t("dialogs.attach.choose_files_button")}
                    variant="outline"
                    size="sm"
                    accessibilityLabel={t("dialogs.attach.choose_files_accessibility")}
                    disabled={props.images().length >= 8}
                    onPress={props.onChoose}
                  />
                </If>
              </View>
            </View>
            <Text
              testID="attach-count"
              class="w-full font-mono text-[11px] text-muted-foreground"
            >
              {t("dialogs.attach.attached_count", { count: props.images().length })}
            </Text>
            <If when={props.error() !== null}>
              <Alert title={t("dialogs.attach.error_title")} tone="danger" class="w-full">
                <Text
                  testID="attach-error"
                  class="w-full font-mono text-[11px] text-foreground"
                >
                  {props.error() ?? ""}
                </Text>
              </Alert>
            </If>
          </View>
        </DialogBody>
        <DialogFooter>
          <Button
            label={t("dialogs.attach.done_button")}
            variant="ghost"
            size="sm"
            accessibilityLabel={t("dialogs.attach.done_accessibility")}
            onPress={() => props.onOpenChange(false)}
          />
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}


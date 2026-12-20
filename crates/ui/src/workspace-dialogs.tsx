import {
  Clipboard,
  effect,
  linkedSignal,
  openUrl,
  platform,
  Scroll,
  Text,
  View,
  type Signal,
} from "nsh";
import { Dialog as ModalDialog } from "nsh/base";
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
  ActivityInbox,
  CommitBox,
  GitActionMenu,
  OAuthDeviceFlow,
  ProjectPicker,
  ReviewHeader,
  SessionInfoPanel,
  WorktreeBadge,
  type ActivityItem,
  type ActivityKind,
  type CommitView,
  type GitAction,
  type GitMenuView,
  type OAuthFlowState,
  type ProjectInspection,
  type ProjectPickerProject,
  type ReviewHeaderView,
  type SessionInfoView,
  type WorktreeView,
} from "./components";
import {
  CONTEXT_CHUNK_BYTES,
  emptyContextView,
  parseActionResult,
  parseOutputChunk,
} from "./workspace-state";
import type {
  ContextView,
  DirInfo,
  InboxMessageRow,
  PreparedImage,
  SessionRow,
  Snapshot,
  WorktreeInfoRow,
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
  const oauthBrowserUnavailable = linkedSignal(() => {
    props.open();
    return false;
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

  const oauthExpiresAtMs = () => {
    const expiry = signedInOAuth()?.oauthExpiresAt;
    return expiry !== null && expiry !== undefined && expiry > 0
      ? expiry * 1000
      : null;
  };

  const oauthFailureState = (): OAuthFlowState => {
    const oauth = props.snapshot().oauth;
    const text = `${oauth.error ?? ""} ${oauth.message ?? ""}`.toLowerCase();
    if (
      text.includes("expired") ||
      text.includes("timed out") ||
      text.includes("timeout")
    ) {
      return "expired";
    }
    return "denied";
  };

  const oauthFlowState = (): OAuthFlowState => {
    const oauth = props.snapshot().oauth;
    if (oauth.pending) {
      return terminal || oauthBrowserUnavailable()
        ? "browserUnavailable"
        : "waiting";
    }
    if (signedInOAuth() !== null) {
      return "success";
    }
    if (oauth.error !== null) {
      return oauthFailureState();
    }
    return "ready";
  };

  const openOAuthBrowser = () => {
    const url = props.snapshot().oauth.url;
    if (!url) {
      return;
    }
    error.set(null);
    Promise.resolve(openUrl(url))
      .then((result) => {
        if (!result.opened) {
          oauthBrowserUnavailable.set(true);
          error.set("Could not open the browser for ChatGPT sign-in.");
        }
      })
      .catch((reason: unknown) => {
        oauthBrowserUnavailable.set(true);
        error.set(
          reason instanceof Error
            ? reason.message
            : "Could not open the browser for ChatGPT sign-in.",
        );
      });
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
      error.set(result.error ?? `Could not save API key for ${current.name}.`);
      return;
    }
    apiKey.set("");
    error.set(null);
    message.set(result.message ?? `Saved API key for ${current.name}.`);
    props.client.loadModels(current.name);
  };

  const chooseModel = (connection: string, modelId: string) => {
    const result = parseActionResult(props.client.selectModel(connection, modelId));
    if (!result.ok) {
      message.set(null);
      error.set(result.error ?? `Could not switch to ${modelId}.`);
      return;
    }
    error.set(null);
    message.set(result.message ?? `Model set to ${modelId} for this session on ${connection}.`);
  };

  const connectionNeedsDefaultModel = () => {
    const current = profile();
    return current !== null && current.defaultModel === null && current.model === "";
  };

  const setConnectionDefaultModel = (connection: string, modelId: string) => {
    const result = parseActionResult(props.client.setDefaultModel(connection, modelId));
    if (!result.ok) {
      message.set(null);
      error.set(result.error ?? `Could not set the default model for ${connection}.`);
      return;
    }
    error.set(null);
    message.set(result.message ?? `Default model set to ${modelId} for ${connection}.`);
  };

  const setDefault = (connection: string) => {
    const result = parseActionResult(props.client.setDefaultConnection(connection));
    if (!result.ok) {
      message.set(null);
      error.set(result.error ?? `Could not set ${connection} as the default.`);
      return;
    }
    error.set(null);
    message.set(result.message ?? `Default connection set to ${connection}.`);
  };

  const createCustom = () => {
    const name = customName().trim();
    const base = customBase().trim();
    const env = customEnv().trim();
    if (!name || !base || !env) {
      message.set(null);
      error.set("Connection name, base URL, and API key environment variable are required.");
      return;
    }
    const result = parseActionResult(props.client.saveCustomConnection(name, base, env));
    if (!result.ok) {
      message.set(null);
      error.set(result.error ?? `Could not add connection ${name}.`);
      return;
    }
    customName.set("");
    customBase.set("");
    customEnv.set("");
    customOpen.set(false);
    chosen.set(name);
    apiKey.set("");
    error.set(null);
    message.set(result.message ?? `Added custom connection ${name}.`);
    props.client.loadModels(name);
  };

  const startOAuth = () => {
    message.set(null);
    error.set(null);
    oauthBrowserUnavailable.set(false);
    const started = props.client.startOauth(true);
    if (!started && !props.snapshot().oauth.pending) {
      props.onRefresh();
      if (props.snapshot().oauth.error === null) {
        error.set("Could not start ChatGPT sign-in.");
      }
    }
  };

  const signOut = () => {
    const account = signedInOAuth();
    const service = account?.name ?? "chatgpt";
    const result = parseActionResult(props.client.signOut(service));
    if (!result.ok) {
      message.set(null);
      error.set(result.error ?? `Could not sign out of ${service}.`);
      return;
    }
    chosen.set("");
    apiKey.set("");
    error.set(null);
    message.set(result.message ?? `Signed out of ${service}.`);
  };

  const setOpen = (open: boolean) => {
    props.onOpenChange(open);
  };

  return (
    <Dialog open={props.open()} onOpenChange={({ open }) => setOpen(open)}>
      <DialogContent showCloseButton={false} class="max-w-[760px]">
        <DialogHeader>
          <DialogTitle text="Model and connections" />
          <DialogDescription text="Choose this session's model and manage connections, credentials, and defaults." />
        </DialogHeader>
        <DialogBody
          testID="model-panel"
          size="lg"
          accessibilityLabel="Model and connection settings"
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
                text={`SESSION ${props.snapshot().connection || "none"} · ${props.snapshot().model}`}
                truncate
                class="text-[11px] text-muted-foreground"
              />
              <ItemDescription
                testID="default-connection-summary"
                text={`DEFAULT ${defaultName() || "none"} · NEW SESSIONS ONLY`}
                truncate
                class="text-[11px]"
              />
            </Item>

            <View
              testID="approval-policy-section"
              class="flex w-full min-w-0 flex-col gap-1"
            >
              <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                APPROVAL POLICY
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
                      result.error ?? "Could not change the approval policy.",
                    );
                    return;
                  }
                  error.set(null);
                  message.set(
                    result.message ?? `Approval policy set to ${policy}.`,
                  );
                  props.onRefresh();
                }}
              >
                <ToggleGroupItem
                  value="allow_all"
                  label="Allow all"
                  description="Run Bash without asking. This is the default."
                />
                <ToggleGroupItem
                  value="dangerous"
                  label="Ask on dangerous"
                  description="Ask before commands classified as high risk."
                />
                <ToggleGroupItem
                  value="ask"
                  label="Ask always"
                  description="Ask before every Bash command."
                />
              </ToggleGroup>
              <Text class="font-mono text-[11px] text-muted-foreground">
                Approvals appear only after a run emits a request and waits for
                your answer. Default is Allow all.
              </Text>
            </View>

            <If when={props.snapshot().activeId === null}>
              <Alert title="NO ACTIVE SESSION" tone="warning" class="w-full">
                <Text class="w-full font-mono text-[11px] text-foreground">
                  Create or select a session before choosing its model. SET DEFAULT changes only the
                  connection for new sessions.
                </Text>
              </Alert>
            </If>

            <If when={message() !== null}>
              <Alert title="CONNECTION UPDATED" tone="success" class="w-full">
                <Text testID="model-message" class="w-full font-mono text-[11px] text-foreground">
                  {message() ?? ""}
                </Text>
              </Alert>
            </If>
            <If when={error() !== null}>
              <Alert title="ACTION FAILED" tone="danger" class="w-full">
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
                CHATGPT OAUTH
              </Text>
              <OAuthDeviceFlow
                embedded={true}
                providerName={() => "ChatGPT"}
                state={oauthFlowState}
                verificationUrl={() => props.snapshot().oauth.url}
                account={() => signedInOAuth()?.oauthAccount ?? null}
                expiresAt={oauthExpiresAtMs}
                error={() => props.snapshot().oauth.error}
                onOpenBrowser={openOAuthBrowser}
                onRestart={
                  props.snapshot().oauth.pending ? undefined : startOAuth
                }
              />
              <View class="flex w-full flex-row flex-wrap items-center gap-2">
                <Button
                  label={props.snapshot().oauth.pending ? "SIGNING IN..." : "SIGN IN WITH CHATGPT"}
                  variant="outline"
                  size="sm"
                  accessibilityLabel="Sign in with ChatGPT"
                  disabled={props.snapshot().oauth.pending}
                  onPress={startOAuth}
                />
                <If when={props.snapshot().oauth.pending}>
                  <Spinner
                    variant="matrix"
                    size="sm"
                    accessibilityLabel="Signing in with ChatGPT"
                  />
                </If>
                <If when={signedInOAuth() !== null}>
                  <Button
                    label="SIGN OUT"
                    variant="outline"
                    size="sm"
                    accessibilityLabel="Sign out of ChatGPT"
                    disabled={props.snapshot().oauth.pending}
                    onPress={signOut}
                  />
                </If>
              </View>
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
                  {`API ${profile()?.apiBase ?? ""}`}
                </Text>
                <Text class="w-full font-mono text-[11px] text-muted-foreground">
                  {`CONNECTION MODEL ${profile()?.model || "(none)"}`}
                </Text>
                <If when={connectionNeedsDefaultModel()}>
                  <Text
                    testID="connection-no-default-model"
                    class="w-full font-mono text-[11px] text-muted-foreground"
                  >
                    NO DEFAULT MODEL FOR NEW SESSIONS
                  </Text>
                </If>
                <Text testID="profile-credential" class="w-full font-mono text-[11px] font-bold text-foreground">
                  {`CREDENTIAL ${profile()?.credential ?? ""}`}
                </Text>
                <If when={(profile()?.guidance ?? "") !== ""}>
                  <Alert title="CREDENTIAL REQUIRED" tone="warning" class="w-full">
                    <Text testID="credential-guidance" class="w-full font-mono text-[11px] text-foreground">
                      {profile()?.guidance ?? ""}
                    </Text>
                    <AlertAction accessibilityLabel="Credential actions">
                      <If when={profile()?.oauth === true}>
                        <Button
                          label="SIGN IN"
                          variant="outline"
                          size="xs"
                          accessibilityLabel="Sign in from credential alert"
                          disabled={props.snapshot().oauth.pending}
                          onPress={startOAuth}
                        />
                      </If>
                      <If when={profile()?.oauth !== true}>
                        <Button
                          label="REFRESH"
                          variant="outline"
                          size="xs"
                          accessibilityLabel="Refresh credential status"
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
                        profile()?.apiKeyEnv ? `Save ${profile()?.apiKeyEnv}` : "Save API key"
                      }
                      accessibilityLabel="API key"
                      autoCorrect={false}
                      autoCapitalize="none"
                      submitBehavior="submit"
                      class="min-w-0 flex-1"
                      onChange={(event) => apiKey.set(event.value)}
                      onSubmit={() => saveKey()}
                    />
                    <Button
                      label="SAVE KEY"
                      size="sm"
                      accessibilityLabel="Save API key"
                      disabled={apiKey().trim().length === 0}
                      onPress={saveKey}
                    />
                  </View>
                </If>
                <If when={profile()?.oauth === true}>
                  <Text class="w-full font-mono text-[11px] text-muted-foreground">
                    {`OAUTH ${profile()?.oauthAccount ?? "not signed in"}`}
                  </Text>
                </If>
              </Item>
            </If>

            <View testID="model-catalog" class="flex w-full min-w-0 flex-col gap-1">
              <View class="flex w-full flex-row items-center gap-2">
                <Text class="min-w-0 flex-1 truncate font-mono text-[11px] font-bold text-muted-foreground">
                  {`MODELS · ${selectedName() || "none"}`}
                </Text>
                <Button
                  label="REFRESH"
                  variant="ghost"
                  size="xs"
                  accessibilityLabel="Refresh models"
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
                    accessibilityLabel="Loading models"
                  />
                  <Text class="font-mono text-[11px] text-muted-foreground">LOADING MODELS...</Text>
                </View>
              </If>
              <If
                when={
                  props.snapshot().models.error !== null &&
                  props.snapshot().models.connection === selectedName()
                }
              >
                <Alert title="MODEL CATALOG UNAVAILABLE" tone="danger" class="w-full">
                  <Text testID="model-catalog-error" class="w-full font-mono text-[11px] text-foreground">
                    {props.snapshot().models.error ?? ""}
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
                  accessibilityLabel={`Select model ${model.id}`}
                  onPress={() => chooseModel(selectedName(), model.id)}
                >
                  <ItemContent>
                    <ItemTitle
                      text={model.display_name ? `${model.id} · ${model.display_name}` : model.id}
                      truncate
                    />
                  </ItemContent>
                  <If when={sessionModelCurrent(model.id)}>
                    <Badge label="CURRENT" variant="accent" />
                  </If>
                  <If when={connectionNeedsDefaultModel()}>
                    <Button
                      label="SET DEFAULT MODEL"
                      variant="outline"
                      size="xs"
                      accessibilityLabel={`Set ${model.id} as default model for ${selectedName()}`}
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
                  NO MODELS REPORTED
                </Text>
              </If>
            </View>

            <View class="flex w-full min-w-0 flex-col gap-1">
              <View class="flex w-full flex-row items-center gap-2">
                <Text class="min-w-0 flex-1 font-mono text-[11px] font-bold text-muted-foreground">
                  CONNECTIONS
                </Text>
                <Button
                  label={customOpen() ? "CANCEL" : "ADD CUSTOM"}
                  variant="ghost"
                  size="xs"
                  accessibilityLabel={
                    customOpen() ? "Cancel custom connection" : "Add custom connection"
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
                    CUSTOM CONNECTION · OPENAI-CHAT · HOST STORE
                  </Text>
                  <Input
                    testID="custom-connection-name"
                    value={customName()}
                    placeholder="Connection name"
                    accessibilityLabel="Connection name"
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
                    placeholder="https://gateway.example.com/v1"
                    accessibilityLabel="Base URL"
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
                    placeholder="GATEWAY_API_KEY"
                    accessibilityLabel="API key environment variable"
                    autoCorrect={false}
                    autoCapitalize="none"
                    submitBehavior="submit"
                    class="w-full"
                    onChange={(event) => customEnv.set(event.value)}
                    onSubmit={() => createCustom()}
                  />
                  <View class="flex w-full flex-row items-center gap-2">
                    <Text class="min-w-0 flex-1 font-mono text-[11px] text-muted-foreground">
                      KEY VALUE: EXPORT THE VARIABLE OR SAVE IT ON THE CONNECTION CARD
                    </Text>
                    <Button
                      label="CREATE CONNECTION"
                      size="sm"
                      accessibilityLabel="Create connection"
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
                  accessibilityLabel={`Select connection ${item.label}`}
                  onPress={() => chooseProfile(item.name)}
                  class="w-full min-w-0 flex-col items-stretch gap-1"
                >
                  <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-1">
                    <ItemTitle text={item.label} truncate class="min-w-0 flex-1" />
                    {item.default ? <Badge label="DEFAULT" variant="accent" /> : null}
                    <Badge label={item.builtIn ? "BUILT-IN" : "SAVED"} variant="outline" />
                    {item.oauth ? <Badge label="OAUTH" variant="outline" /> : null}
                    <Badge
                      testID={`profile-credential-badge-${item.name}`}
                      label={item.credentialReady ? "READY" : "MISSING"}
                      variant={item.credentialReady ? "accent" : "outline"}
                      dot={!item.credentialReady}
                    />
                  </View>
                  <ItemDescription
                    text={`${item.name} · ${item.provider} · ${item.model || "(no default model)"}`}
                    truncate
                    class="text-[11px]"
                  />
                  <ItemDescription text={item.credential} truncate class="text-[11px]" />
                  <View class="flex w-full flex-row items-center gap-2 border-t border-border pt-1">
                    <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">
                      {item.default
                        ? "DEFAULT FOR NEW SESSIONS"
                        : "NOT THE DEFAULT FOR NEW SESSIONS"}
                    </Text>
                    <If when={!item.default}>
                      <Button
                        label="SET DEFAULT"
                        variant="ghost"
                        size="xs"
                        accessibilityLabel={`Set ${item.label} as default connection`}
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
            label="CLOSE"
            variant="ghost"
            size="sm"
            accessibilityLabel="Close model settings"
            onPress={() => setOpen(false)}
          />
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function SessionInfoHost(props: {
  open: () => boolean;
  onOpenChange: (open: boolean) => void;
  snapshot: () => Snapshot;
  client: WorkbenchClient;
  onArchive?: () => void;
  onRestore?: () => void;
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
        error: "Select a session to view its context file.",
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
        error: chunk.error ?? "context file unavailable",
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

  const info = (): SessionInfoView => {
    const snapshot = props.snapshot();
    const active = snapshot.sessions.find(
      (session) => session.id === snapshot.activeId,
    );
    return {
      sessionId: snapshot.activeId ?? "",
      title: snapshot.title,
      model: snapshot.model,
      effort: snapshot.reasoningEffort,
      connection: snapshot.connection,
      directory: active?.cwd || snapshot.cwd || snapshot.currentProject.cwd,
      branch: active?.branch || snapshot.currentProject.branch,
      contextUsed: snapshot.contextTokens,
      contextWindow: snapshot.contextWindow ?? null,
      costUsd: snapshot.costUsd,
      updatedAt: active?.updatedAt ?? null,
      contextFilePath: snapshot.activeId
        ? context().path || "context.json"
        : null,
      archived: snapshot.activeArchived || active?.archived === true,
      readOnly: false,
    };
  };

  return (
    <View>
      <SessionInfoPanel
        open={() => props.open() && !viewingContext()}
        info={info}
        onOpenChange={(open) => {
          if (!open) {
            viewingContext.set(false);
            close();
          }
        }}
        onCopy={(text) => {
          void Clipboard.writeText(text);
        }}
        onViewContext={openContext}
        onArchive={() => {
          props.onArchive?.();
          close();
        }}
        onRestore={() => {
          props.onRestore?.();
          close();
        }}
      />
      <ModalDialog
        open={props.open() && viewingContext()}
        animation="fade"
        role="dialog"
        accessibilityLabel="Context file"
        accessibilityDescription="Read-only canonical context maintained by the model."
        class="pointer-events-none fixed inset-0 z-50 flex items-center justify-center p-4"
        backdropClass="fixed inset-0 z-50 bg-muted-foreground/50"
        onOpenChange={({ open }) => {
          if (!open) {
            close();
          }
        }}
      >
        <View
          testID="context-viewer"
          class="pointer-events-auto relative z-50 flex max-h-full min-h-0 w-full max-w-[860px] flex-col gap-4 overflow-hidden rounded-none border border-border bg-popover p-6 font-mono text-popover-foreground outline-none"
        >
          <View class="flex w-full min-w-0 flex-col gap-3">
            <DialogHeader>
              <Text class="font-[family-name:Doto,monospace] text-lg font-bold tracking-tight">
                Context file
              </Text>
              <Text class="text-sm leading-relaxed text-muted-foreground">
                Read-only canonical context maintained by the model.
              </Text>
            </DialogHeader>
            <DialogBody
              size="lg"
              accessibilityLabel="Context file"
            >
              <View
                class="flex w-full min-w-0 flex-col gap-2 border border-border bg-card p-3"
              >
                <View class="flex w-full flex-row flex-wrap items-center gap-2">
                  <Badge label="MODEL-MAINTAINED" variant="outline" />
                  <Badge label="READ ONLY" variant="outline" />
                  <View class="flex-1" />
                  <Text
                    testID="context-size"
                    class="font-mono text-[11px] text-muted-foreground"
                  >
                    {context().loaded
                      ? `${context().eof ? "FULL" : "PREVIEW"} · ${context().nextOffset} / ${
                          context().size
                        } BYTES`
                      : "ON DEMAND"}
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
                      accessibilityLabel="Loading context"
                    />
                    <Text class="font-mono text-[11px] text-muted-foreground">
                      LOADING CONTEXT...
                    </Text>
                  </View>
                </If>
                <If when={context().error !== null}>
                  <Alert title="CONTEXT FILE UNAVAILABLE" tone="danger" class="w-full">
                    <Text
                      testID="context-error"
                      class="w-full font-mono text-[11px] text-foreground"
                    >
                      {context().error ?? ""}
                    </Text>
                    <View class="flex w-full flex-row gap-2 pt-1">
                      <Button
                        label="RETRY"
                        variant="outline"
                        size="xs"
                        accessibilityLabel="Retry context load"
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
                      {`${context().nextOffset} / ${context().size} BYTES`}
                    </Text>
                    <Button
                      label="LOAD MORE"
                      variant="outline"
                      size="xs"
                      accessibilityLabel="Load more context"
                      disabled={context().loading}
                      onPress={loadMoreContext}
                    />
                  </View>
                </If>
              </View>
            </DialogBody>
            <DialogFooter>
              <Button
                label="BACK"
                variant="ghost"
                size="sm"
                accessibilityLabel="Back to session info"
                onPress={back}
              />
              <Button
                label="CLOSE"
                variant="ghost"
                size="sm"
                accessibilityLabel="Close session info"
                onPress={close}
              />
            </DialogFooter>
          </View>
        </View>
      </ModalDialog>
    </View>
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
  onSelect: (cwd: string) => boolean;
  onTrust: (cwd: string) => string | null;
  onChooseFolder: () => void;
}) {
  const terminal = platform.idiom === "terminal";
  const busyReason = "Host is busy; finish or cancel the running turn first.";
  const projects = () => {
    const recent = new Set(props.snapshot().recentDirs);
    const rows = [...props.snapshot().projects];
    for (const project of props.snapshot().projectCatalog) {
      if (!rows.some((existing) => existing.cwd === project.cwd)) {
        rows.push(project);
      }
    }
    return rows.map((project) => ({
      cwd: project.cwd,
      name: project.name || project.cwd,
      root: project.root,
      branch: project.branch,
      trusted: project.trusted,
      exists: project.exists,
      recent: recent.has(project.cwd),
    }));
  };
  const inspection = (): ProjectInspection | null => props.info();
  const inspect = (raw: string) => {
    props.error.set(null);
    props.onInspect(raw);
  };
  const add = (target: string) => {
    if (props.snapshot().busy) {
      props.error.set(busyReason);
      return;
    }
    props.onAdd(target);
  };
  const select = (project: ProjectPickerProject) => {
    if (props.snapshot().busy) {
      props.error.set(busyReason);
      return;
    }
    if (props.onSelect(project.cwd)) {
      props.onOpenChange(false);
      return;
    }
    props.error.set(`Could not switch to ${project.cwd}.`);
  };
  const trust = (project: ProjectPickerProject) => {
    if (props.snapshot().busy) {
      props.error.set(busyReason);
      return;
    }
    const error = props.onTrust(project.cwd);
    if (error) {
      props.error.set(error);
      return;
    }
    props.error.set(null);
    props.onInspect(project.cwd);
  };
  const chooseFolder = () => {
    if (props.snapshot().busy) {
      props.error.set(busyReason);
      return;
    }
    props.onChooseFolder();
  };

  return (
    <ModalDialog
      open={props.open()}
      animation="fade"
      role="dialog"
      accessibilityLabel="Add or switch project"
      accessibilityDescription="Inspect a directory, add it to the project list, or switch to a recent project."
      class="pointer-events-none fixed inset-0 z-50 flex items-center justify-center p-4"
      backdropClass="fixed inset-0 z-50 bg-muted-foreground/50"
      onOpenChange={({ open }) => props.onOpenChange(open)}
    >
      <View
        testID="project-dialog"
        class="pointer-events-auto relative z-50 flex max-h-full min-h-0 w-full max-w-[720px] flex-col gap-4 overflow-hidden rounded-none border border-border bg-popover p-6 font-mono text-popover-foreground outline-none"
      >
        <View class="flex w-full min-w-0 flex-col gap-3">
          <DialogHeader>
            <Text class="font-[family-name:Doto,monospace] text-lg font-bold tracking-tight">
              Add or switch project
            </Text>
            <Text class="text-sm leading-relaxed text-muted-foreground">
              Inspect a directory, add it to the project list, or switch to a recent project.
            </Text>
          </DialogHeader>
          <DialogBody
            testID="project-panel"
            size="md"
            accessibilityLabel="Add or switch project"
          >
            <ProjectPicker
              projects={projects}
              recentDirs={() => props.snapshot().recentDirs}
              currentCwd={() => props.snapshot().currentProject.cwd || null}
              query={() => props.path()}
              inspection={inspection}
              error={() => props.error()}
              placeholder="/path/to/project"
              onQueryChange={(value) => {
                props.path.set(value);
                props.info.set(null);
                props.error.set(null);
              }}
              onInspect={inspect}
              onChooseFolder={terminal ? undefined : chooseFolder}
              onAdd={add}
              onSelect={select}
              onTrust={trust}
            />
            <If when={terminal}>
              <Text class="font-mono text-[11px] text-muted-foreground">
                System folder picker is unavailable in the TUI; enter a directory path above.
              </Text>
            </If>
          </DialogBody>
          <DialogFooter>
            <Button
              label="CANCEL"
              variant="ghost"
              size="sm"
              accessibilityLabel="Cancel project dialog"
              onPress={() => props.onOpenChange(false)}
            />
          </DialogFooter>
        </View>
      </View>
    </ModalDialog>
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
          <DialogTitle text="Attach images" />
          <DialogDescription text="PNG, JPEG, GIF, or WEBP. Up to 8 images per session, 20 MB each; larger images are resized locally before sending." />
        </DialogHeader>
        <DialogBody
          testID="attach-panel"
          size="sm"
          accessibilityLabel="Attach images"
        >
          <View class="flex w-full min-w-0 flex-col gap-3">
            <View class="flex w-full min-w-0 flex-col gap-1">
              <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                IMAGE FILE
              </Text>
              <View class="flex w-full flex-row items-center gap-2">
                <Input
                  testID="attach-path"
                  value={props.path()}
                  placeholder="/path/to/image.png"
                  accessibilityLabel="Image path"
                  autoCorrect={false}
                  autoCapitalize="none"
                  submitBehavior="submit"
                  class="min-w-0 flex-1"
                  onChange={(event) => props.onPath(event.value)}
                  onSubmit={() => props.onAdd(props.path())}
                />
                <Button
                  label="ADD"
                  variant="outline"
                  size="sm"
                  accessibilityLabel="Add image path"
                  disabled={!canAdd()}
                  onPress={() => props.onAdd(props.path())}
                />
                <If when={!terminal}>
                  <Button
                    label="CHOOSE FILES"
                    variant="outline"
                    size="sm"
                    accessibilityLabel="Choose images with system picker"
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
              {`${props.images().length} / 8 ATTACHED`}
            </Text>
            <If when={props.error() !== null}>
              <Alert title="IMAGE ERROR" tone="danger" class="w-full">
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
            label="DONE"
            variant="ghost"
            size="sm"
            accessibilityLabel="Done attaching images"
            onPress={() => props.onOpenChange(false)}
          />
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

type WorktreeOperation = {
  merging?: boolean;
  removing?: boolean;
  notice?: string | null;
  error?: string | null;
};

export function ProjectGitDialog(props: {
  open: () => boolean;
  onOpenChange: (open: boolean) => void;
  snapshot: () => Snapshot;
  client: WorkbenchClient;
  onRefresh: () => void;
}) {
  const gitRunning = linkedSignal<GitAction | null>(() => {
    props.open();
    return null;
  });
  const gitNotice = linkedSignal<string | null>(() => {
    props.open();
    return null;
  });
  const gitError = linkedSignal<string | null>(() => {
    props.open();
    return null;
  });
  const commitSubmitting = linkedSignal(() => {
    props.open();
    return false;
  });
  const commitNotice = linkedSignal<string | null>(() => {
    props.open();
    return null;
  });
  const commitError = linkedSignal<string | null>(() => {
    props.open();
    return null;
  });
  const worktreeOps = linkedSignal<Record<string, WorktreeOperation>>(() => {
    props.open();
    return {};
  });
  const worktreeBranch = linkedSignal(() => {
    props.open();
    return "";
  });
  const worktreePath = linkedSignal(() => {
    props.open();
    return "";
  });
  const worktreeCreating = linkedSignal(() => {
    props.open();
    return false;
  });
  const worktreeNotice = linkedSignal<string | null>(() => {
    props.open();
    return null;
  });
  const worktreeError = linkedSignal<string | null>(() => {
    props.open();
    return null;
  });
  const reviewError = linkedSignal<string | null>(() => {
    props.open();
    return null;
  });

  const cwd = () =>
    props.snapshot().cwd || props.snapshot().currentProject.cwd || "";
  const git = () => props.snapshot().git;
  const commit = () => props.snapshot().commit;
  const worktrees = () => props.snapshot().worktrees;
  const review = () => props.snapshot().review;

  const refreshReview = () => {
    const target = cwd();
    if (!target) {
      return;
    }
    reviewError.set(null);
    props.client.loadReview(target);
    props.onRefresh();
  };

  effect(() => {
    if (!props.open()) {
      return;
    }
    const target = cwd();
    if (!target) {
      return;
    }
    const current = review();
    const unloaded =
      current.status.reason === "PR status has not been loaded.";
    if (current.loading || (current.cwd === target && !unloaded)) {
      return;
    }
    props.client.loadReview(target);
  });

  const gitView = (): GitMenuView => {
    const current = git();
    const busy = props.snapshot().busy;
    return {
      isRepo: current.isRepo,
      notRepoReason: current.reason,
      hasRemote: current.hasRemote,
      remoteLabel: current.remote,
      branch: current.branch ?? (current.detached ? "detached HEAD" : ""),
      ahead: current.ahead,
      behind: current.behind,
      dirty: current.dirty,
      canFastForwardPull: current.canFastForwardPull ?? undefined,
      pullReason: current.pullReason,
      running: gitRunning(),
      readOnly: busy,
      readOnlyReason: busy ? "当前有轮次在运行，Git 动作暂不可用。" : null,
      pushCommits: current.ahead,
      stashOverwrite: false,
      notice: gitNotice(),
      error: gitError(),
    };
  };

  const runGit = (action: GitAction) => {
    const target = cwd();
    if (!target || gitRunning() !== null) {
      return;
    }
    gitNotice.set(null);
    gitError.set(null);
    gitRunning.set(action);
    const result = parseActionResult(
      props.client.gitAction(target, action),
    );
    gitRunning.set(null);
    if (!result.ok) {
      gitError.set(result.error ?? `Git ${action} 失败。`);
      return;
    }
    gitNotice.set(result.message ?? `Git ${action} 完成。`);
    props.onRefresh();
  };

  const commitView = (): CommitView => {
    const current = commit();
    const last = current.lastCommit;
    const lastNotice = last
      ? `上次提交 ${last.shortHash} ${last.subject}`
      : null;
    return {
      isRepo: current.isRepo,
      notRepoReason: current.reason,
      stagedCount: current.stagedCount,
      additions: current.additions,
      deletions: current.deletions,
      unstagedCount: current.unstagedCount + current.untrackedCount,
      conflict: current.conflict,
      submitting: commitSubmitting(),
      error: commitError(),
      notice: commitNotice() ?? lastNotice,
      canUndo: current.canUndo,
      undoExpired: current.undoExpired,
      undoReason: current.undoReason,
    };
  };

  const runCommit = (message: string) => {
    const target = cwd();
    if (!target || commitSubmitting()) {
      return;
    }
    commitSubmitting.set(true);
    commitNotice.set(null);
    commitError.set(null);
    const result = parseActionResult(props.client.commit(target, message));
    commitSubmitting.set(false);
    if (!result.ok) {
      commitError.set(result.error ?? "提交失败。");
      return;
    }
    commitNotice.set(result.message ?? "提交成功。");
    props.onRefresh();
  };

  const runUndo = () => {
    const target = cwd();
    if (!target || commitSubmitting()) {
      return;
    }
    commitSubmitting.set(true);
    commitNotice.set(null);
    commitError.set(null);
    const result = parseActionResult(props.client.undoCommit(target));
    commitSubmitting.set(false);
    if (!result.ok) {
      commitError.set(result.error ?? "撤销提交失败。");
      return;
    }
    commitNotice.set(result.message ?? "已撤销上次提交。");
    props.onRefresh();
  };

  const runUnstage = () => {
    const target = cwd();
    if (!target || commitSubmitting()) {
      return;
    }
    commitSubmitting.set(true);
    commitNotice.set(null);
    commitError.set(null);
    const result = parseActionResult(props.client.unstage(target, []));
    commitSubmitting.set(false);
    if (!result.ok) {
      commitError.set(result.error ?? "取消暂存失败。");
      return;
    }
    commitNotice.set(result.message ?? "已取消全部暂存。");
    props.onRefresh();
  };

  const updateWorktreeOp = (
    path: string,
    patch: WorktreeOperation,
  ) => {
    worktreeOps.update((current) => ({
      ...current,
      [path]: { ...current[path], ...patch },
    }));
  };

  const runWorktree = (path: string, kind: "merge" | "remove") => {
    const target = cwd();
    const current = worktreeOps()[path];
    if (
      !target ||
      current?.merging === true ||
      current?.removing === true
    ) {
      return;
    }
    updateWorktreeOp(path, {
      merging: kind === "merge",
      removing: kind === "remove",
      notice: null,
      error: null,
    });
    const result = parseActionResult(
      kind === "merge"
        ? props.client.mergeWorktree(target, path)
        : props.client.removeWorktree(target, path),
    );
    updateWorktreeOp(path, {
      merging: false,
      removing: false,
      notice: result.ok
        ? (result.message ?? (kind === "merge" ? "已合并。" : "已移除。"))
        : null,
      error: result.ok
        ? null
        : (result.error ??
          (kind === "merge" ? "合并工作树失败。" : "移除工作树失败。")),
    });
    if (result.ok) {
      props.onRefresh();
    }
  };

  const createWorktree = () => {
    const target = cwd();
    const branch = worktreeBranch().trim();
    if (!target || !branch || worktreeCreating()) {
      return;
    }
    worktreeCreating.set(true);
    worktreeNotice.set(null);
    worktreeError.set(null);
    const path = worktreePath().trim() || null;
    const result = parseActionResult(
      props.client.createWorktree(target, branch, path),
    );
    worktreeCreating.set(false);
    if (!result.ok) {
      worktreeError.set(result.error ?? "创建工作树失败。");
      return;
    }
    worktreeNotice.set(result.message ?? "已创建工作树。");
    worktreeBranch.set("");
    worktreePath.set("");
    props.onRefresh();
  };

  const worktreeView = (info: WorktreeInfoRow): WorktreeView => {
    const op = worktreeOps()[info.path];
    return {
      branch:
        info.branch ??
        (info.detached ? "detached HEAD" : (info.shortPath ?? info.path)),
      path: info.path,
      shortPath: info.shortPath,
      dirty: info.dirty === null ? undefined : info.dirty,
      dirtyLabel:
        info.dirty === true
          ? "有未提交改动"
          : (info.dirtyReason ?? null),
      runningSessions: info.runningSessions,
      merging: op?.merging === true,
      removing: op?.removing === true,
      canMerge: info.canMerge,
      mergeReason: info.mergeReason,
      canRemove: info.canRemove,
      removeReason: info.removeReason,
      notice: op?.notice ?? null,
      error: op?.error ?? null,
    };
  };

  const reviewView = (): ReviewHeaderView | null => {
    const status = review().status;
    const pr = status.pr;
    if (!pr) {
      return null;
    }
    return {
      number: pr.number,
      title: pr.title,
      author: pr.author,
      headBranch: pr.headBranch,
      baseBranch: pr.baseBranch,
      additions: pr.additions,
      deletions: pr.deletions,
      mergeable: pr.mergeable,
      checks: {
        state: pr.checks.state,
        passed: pr.checks.passed,
        total: pr.checks.total,
        failedName: pr.checks.failedName,
      },
      url: pr.url,
    };
  };

  const openReviewLink = () => {
    const url = reviewView()?.url;
    if (!url) {
      return;
    }
    reviewError.set(null);
    Promise.resolve(openUrl(url))
      .then((result) => {
        if (!result.opened) {
          reviewError.set("无法打开 PR 链接。");
        }
      })
      .catch((error: unknown) => {
        reviewError.set(
          error instanceof Error ? error.message : String(error),
        );
      });
  };

  const copyReviewLink = () => {
    const url = reviewView()?.url;
    if (url) {
      void Clipboard.writeText(url);
    }
  };

  return (
    <ModalDialog
      open={props.open()}
      animation="fade"
      role="dialog"
      accessibilityLabel="Git 与工作树"
      accessibilityDescription="PR、Git 动作、提交与工作树都来自当前宿主；不可用项会置灰并显示原因。"
      class="pointer-events-none fixed inset-0 z-50 flex items-center justify-center p-4"
      backdropClass="fixed inset-0 z-50 bg-muted-foreground/50"
      onOpenChange={({ open }) => props.onOpenChange(open)}
    >
      <View
        testID="project-git-dialog"
        class="pointer-events-auto relative z-50 flex max-h-full min-h-0 w-full max-w-[960px] flex-col gap-4 overflow-hidden rounded-none border border-border bg-popover p-6 font-mono text-popover-foreground outline-none"
      >
        <View class="flex w-full min-w-0 flex-col gap-3">
          <DialogHeader>
            <Text class="font-[family-name:Doto,monospace] text-lg font-bold tracking-tight">
              Git 与工作树
            </Text>
            <Text class="text-sm leading-relaxed text-muted-foreground">
              PR、Git 动作、提交与工作树都来自当前宿主；不可用项会置灰并显示原因。
            </Text>
          </DialogHeader>
          <DialogBody
            size="lg"
            accessibilityLabel="Git 与工作树"
        >
          <View class="flex w-full min-w-0 flex-col gap-4">
            <If when={cwd().length === 0}>
              <Alert title="NO PROJECT" tone="warning" class="w-full">
                <Text class="w-full font-mono text-[11px] text-foreground">
                  选择项目后才能查看 Git、PR 和提交状态。
                </Text>
              </Alert>
            </If>

            <View
              testID="git-review-section"
              class="flex w-full min-w-0 flex-col gap-2"
            >
              <View class="flex w-full min-w-0 flex-row items-center gap-2">
                <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                  :: PULL REQUEST
                </Text>
                <View class="flex-1" />
                <Button
                  label="刷新 PR"
                  variant="ghost"
                  size="xs"
                  disabled={cwd().length === 0 || review().loading}
                  accessibilityLabel="刷新 PR 状态"
                  onPress={refreshReview}
                />
              </View>
              <If when={review().loading}>
                <View class="flex w-full flex-row items-center gap-2 border border-border bg-card p-2">
                  <Spinner
                    variant="matrix"
                    size="sm"
                    accessibilityLabel="Loading pull request"
                  />
                  <Text class="font-mono text-[11px] text-muted-foreground">
                    正在加载 PR 状态…
                  </Text>
                </View>
              </If>
              <If when={!review().loading && review().status.reason !== null}>
                <Alert title="PR STATUS UNAVAILABLE" tone="warning" class="w-full">
                  <Text
                    testID="review-unavailable"
                    class="w-full font-mono text-[11px] text-foreground"
                  >
                    {review().status.reason ?? ""}
                  </Text>
                </Alert>
              </If>
              <If
                when={
                  !review().loading &&
                  review().status.reason === null &&
                  review().status.pr === null
                }
              >
                <ReviewHeader view={() => null} />
                <If when={(review().status.noPrReason ?? "").length > 0}>
                  <Text
                    testID="review-empty-reason"
                    class="w-full font-mono text-[11px] text-muted-foreground"
                  >
                    {review().status.noPrReason ?? ""}
                  </Text>
                </If>
              </If>
              <If
                when={!review().loading && review().status.pr !== null}
              >
                <ReviewHeader
                  view={reviewView}
                  onOpen={openReviewLink}
                  onCopyLink={copyReviewLink}
                />
              </If>
              <If when={reviewError() !== null}>
                <Text
                  testID="review-error"
                  class="w-full font-mono text-[11px] text-destructive"
                >
                  {`[!] ${reviewError() ?? ""}`}
                </Text>
              </If>
            </View>

            <View
              testID="git-actions-section"
              class="flex w-full min-w-0 flex-col gap-2 border-t border-border pt-3"
            >
              <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                :: GIT
              </Text>
              <GitActionMenu
                view={gitView}
                onFetch={() => runGit("fetch")}
                onPull={() => runGit("pull")}
                onPush={() => runGit("push")}
                onStash={() => runGit("stash")}
              />
            </View>

            <View
              testID="commit-section"
              class="flex w-full min-w-0 flex-col gap-2 border-t border-border pt-3"
            >
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                  :: COMMIT
                </Text>
                <View class="flex-1" />
                <If when={!commit().available}>
                  <Text
                    testID="commit-unavailable"
                    class="font-mono text-[11px] text-muted-foreground"
                  >
                    {commit().reason ?? "提交状态不可用。"}
                  </Text>
                </If>
                <If when={commit().available && !commit().canCommit}>
                  <Text
                    testID="commit-reason"
                    class="font-mono text-[11px] text-muted-foreground"
                  >
                    {commit().commitReason ?? commit().reason ?? ""}
                  </Text>
                </If>
              </View>
              <Text
                testID="commit-meta"
                class="w-full font-mono text-[11px] text-muted-foreground"
              >
                {`已暂存 ${commit().stagedCount} · 未暂存 ${commit().unstagedCount} · 未跟踪 ${commit().untrackedCount} · 二进制 ${commit().binaryCount}`}
              </Text>
              <If when={commit().lastCommit !== null}>
                <Text
                  testID="last-commit"
                  class="w-full font-mono text-[11px] text-muted-foreground"
                >
                  {`上次提交 ${commit().lastCommit?.shortHash ?? ""} ${
                    commit().lastCommit?.subject ?? ""
                  } · ${commit().lastCommit?.author ?? ""}`}
                </Text>
              </If>
              <If when={!commit().canUndo && (commit().undoReason ?? "").length > 0}>
                <Text
                  testID="undo-reason"
                  class="w-full font-mono text-[11px] text-muted-foreground"
                >
                  {`撤销不可用 · ${commit().undoReason ?? ""}`}
                </Text>
              </If>
              <CommitBox
                view={commitView}
                onSubmit={runCommit}
                onUndo={runUndo}
                onUnstage={runUnstage}
              />
            </View>

            <View
              testID="worktree-section"
              class="flex w-full min-w-0 flex-col gap-2 border-t border-border pt-3"
            >
              <View class="flex w-full min-w-0 flex-row items-center gap-2">
                <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                  :: WORKTREES
                </Text>
                <View class="flex-1" />
                <If when={!worktrees().available}>
                  <Text
                    testID="worktrees-reason"
                    class="font-mono text-[11px] text-muted-foreground"
                  >
                    {worktrees().reason ?? "工作树不可用。"}
                  </Text>
                </If>
              </View>
              <If
                when={
                  worktrees().available && worktrees().worktrees.length === 0
                }
              >
                <Text class="font-mono text-[11px] text-muted-foreground">
                  没有工作树
                </Text>
              </If>
              <If when={worktrees().available}>
                {worktrees().worktrees.map((info) => (
                  <View
                    testID={`worktree-row-${info.path}`}
                    class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-b border-border py-2 last:border-b-0"
                  >
                    <WorktreeBadge
                      worktree={() => worktreeView(info)}
                      onMerge={() => runWorktree(info.path, "merge")}
                      onRemove={() => runWorktree(info.path, "remove")}
                      onCopyPath={(path) => {
                        void Clipboard.writeText(path);
                      }}
                    />
                    <If
                      when={
                        (worktreeOps()[info.path]?.notice ?? "").length > 0
                      }
                    >
                      <Text
                        testID={`worktree-row-notice-${info.path}`}
                        class="font-mono text-[11px] font-bold text-primary"
                      >
                        {`[OK] ${worktreeOps()[info.path]?.notice ?? ""}`}
                      </Text>
                    </If>
                    <If
                      when={
                        (worktreeOps()[info.path]?.error ?? "").length > 0
                      }
                    >
                      <Text
                        testID={`worktree-row-error-${info.path}`}
                        class="font-mono text-[11px] text-destructive"
                      >
                        {`[!] ${worktreeOps()[info.path]?.error ?? ""}`}
                      </Text>
                    </If>
                    <If when={info.isCurrent}>
                      <Badge label="当前" variant="outline" />
                    </If>
                    <If when={info.isMain}>
                      <Badge label="主工作树" variant="outline" />
                    </If>
                    <If when={(info.dirtyReason ?? "").length > 0}>
                      <Text class="font-mono text-[11px] text-muted-foreground">
                        {info.dirtyReason ?? ""}
                      </Text>
                    </If>
                    <If when={(info.lockReason ?? "").length > 0}>
                      <Text class="font-mono text-[11px] text-muted-foreground">
                        {info.lockReason ?? ""}
                      </Text>
                    </If>
                    <If when={(info.prunableReason ?? "").length > 0}>
                      <Text class="font-mono text-[11px] text-muted-foreground">
                        {info.prunableReason ?? ""}
                      </Text>
                    </If>
                  </View>
                ))}
              </If>
              <View
                testID="worktree-create"
                class="flex w-full min-w-0 flex-col gap-2 border-t border-border pt-2"
              >
                <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                  :: 新建工作树
                </Text>
                <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                  <Input
                    value={worktreeBranch()}
                    placeholder="分支名"
                    accessibilityLabel="工作树分支"
                    disabled={!worktrees().available || worktreeCreating()}
                    class="min-w-[180px] flex-1"
                    onChange={(event) => worktreeBranch.set(event.value)}
                  />
                  <Input
                    value={worktreePath()}
                    placeholder="路径（可选）"
                    accessibilityLabel="工作树路径"
                    disabled={!worktrees().available || worktreeCreating()}
                    class="min-w-[220px] flex-1"
                    onChange={(event) => worktreePath.set(event.value)}
                  />
                  <Button
                    label={worktreeCreating() ? "[~] 创建中…" : "创建工作树"}
                    variant="outline"
                    size="sm"
                    disabled={
                      !worktrees().available ||
                      worktreeBranch().trim().length === 0 ||
                      worktreeCreating()
                    }
                    accessibilityLabel="创建工作树"
                    accessibilityHint={
                      !worktrees().available
                        ? (worktrees().reason ?? "工作树不可用。")
                        : undefined
                    }
                    onPress={createWorktree}
                  />
                </View>
                <If when={worktreeNotice() !== null}>
                  <Text
                    testID="worktree-notice"
                    class="w-full font-mono text-[11px] font-bold text-primary"
                  >
                    {`[OK] ${worktreeNotice() ?? ""}`}
                  </Text>
                </If>
                <If when={worktreeError() !== null}>
                  <Text
                    testID="worktree-error"
                    class="w-full font-mono text-[11px] text-destructive"
                  >
                    {`[!] ${worktreeError() ?? ""}`}
                  </Text>
                </If>
              </View>
            </View>
          </View>
        </DialogBody>
        <DialogFooter>
          <Button
            label="关闭"
            variant="ghost"
            size="sm"
            accessibilityLabel="关闭 Git 与工作树"
            onPress={() => props.onOpenChange(false)}
          />
        </DialogFooter>
        </View>
      </View>
    </ModalDialog>
  );
}

export function InboxDialog(props: {
  open: () => boolean;
  onOpenChange: (open: boolean) => void;
  snapshot: () => Snapshot;
  client: WorkbenchClient;
  onRefresh: () => void;
  onSelectSession: (id: string) => void;
  onError: (message: string | null) => void;
}) {
  const inbox = () => props.snapshot().inbox;
  const sessionFor = (sessionId: string): SessionRow | null => {
    if (!sessionId) {
      return null;
    }
    const current = props.snapshot();
    return (
      current.sessions.find((session) => session.id === sessionId) ??
      current.projects
        .flatMap((project) => project.sessions)
        .find((session) => session.id === sessionId) ??
      current.projectCatalog
        .flatMap((project) => project.sessions)
        .find((session) => session.id === sessionId) ??
      current.currentProject.sessions.find(
        (session) => session.id === sessionId,
      ) ??
      null
    );
  };
  const projectFor = (sessionId: string) => {
    const current = props.snapshot();
    const session = sessionFor(sessionId);
    const cwd = session?.cwd ?? "";
    if (cwd) {
      const project =
        current.projects.find((item) => item.cwd === cwd) ??
        current.projectCatalog.find((item) => item.cwd === cwd) ??
        (current.currentProject.cwd === cwd ? current.currentProject : null);
      if (project?.name) {
        return project.name;
      }
    }
    return session?.title || cwd || sessionId;
  };
  const messageTitle = (message: InboxMessageRow) => {
    const sender = message.sender.trim();
    if (sender) {
      return sender;
    }
    const summary = message.body
      .split(/\r?\n/)
      .map((line) => line.trim())
      .find((line) => line.length > 0);
    return summary ? summary.slice(0, 80) : message.id;
  };
  const messageMeta = (message: InboxMessageRow) => {
    const parts = [
      message.time.trim(),
      message.kind.toUpperCase(),
      `#${message.eventSeq}`,
    ];
    return parts.filter((part) => part.length > 0).join(" · ");
  };
  const messageFor = (id: string) =>
    inbox().messages.find((message) => message.id === id) ?? null;
  const sessionFailed = (status: string) =>
    status === "error" ||
    status === "failed" ||
    status === "interrupted" ||
    status === "context_full" ||
    status === "stopped_max_cost";
  const activityItems = (): ActivityItem[] => {
    const current = props.snapshot();
    return current.inbox.messages.map((message) => {
      const session = sessionFor(message.sessionId);
      const running =
        session?.running === true ||
        (current.running && current.activeId === message.sessionId);
      const active =
        current.activeId !== null && current.activeId === message.sessionId;
      const canOpen = message.sessionId.trim().length > 0;
      const canStop = running && active;
      const failed =
        message.kind === "error" || sessionFailed(session?.status ?? "");
      const kind: ActivityKind = running
        ? "running"
        : failed
          ? "failed"
          : message.unread
            ? "unread"
            : "idle";
      const reasons: string[] = [];
      if (running && !active) {
        reasons.push("只有当前活动的运行中会话可以停止。");
      }
      if (!canOpen) {
        reasons.push("此活动没有可打开的会话。");
      }
      return {
        id: message.id,
        title: messageTitle(message),
        project: projectFor(message.sessionId),
        kind,
        meta: messageMeta(message),
        read: !message.unread,
        canStop,
        canOpen,
        hasError: failed,
        reason: reasons.length > 0 ? reasons.join(" ") : null,
      };
    });
  };
  const markRead = (sessionId: string) => {
    const result = parseActionResult(props.client.markMessageRead(sessionId));
    if (!result.ok) {
      props.onError(result.error ?? "无法标记消息为已读。");
      return false;
    }
    props.onError(null);
    props.onRefresh();
    return true;
  };
  const openActivity = (activity: ActivityItem) => {
    const message = messageFor(activity.id);
    if (!message || message.sessionId.trim().length === 0) {
      props.onError("此活动没有可打开的会话。");
      return;
    }
    markRead(message.sessionId);
    props.onSelectSession(message.sessionId);
    props.onOpenChange(false);
  };
  const stopActivity = (activity: ActivityItem) => {
    const message = messageFor(activity.id);
    if (!message) {
      return;
    }
    const current = props.snapshot();
    const session = sessionFor(message.sessionId);
    const running =
      session?.running === true ||
      (current.running && current.activeId === message.sessionId);
    if (!running || current.activeId !== message.sessionId) {
      props.onError("只有当前活动的运行中会话可以停止。");
      return;
    }
    if (!props.client.cancel()) {
      props.onError("无法取消当前活动的运行。");
      return;
    }
    markRead(message.sessionId);
  };
  const markActivityRead = (activity: ActivityItem) => {
    const message = messageFor(activity.id);
    if (message) {
      markRead(message.sessionId);
    }
  };

  return (
    <ModalDialog
      open={props.open()}
      animation="fade"
      role="dialog"
      accessibilityLabel="跨会话消息"
      accessibilityDescription={`未读 ${inbox().unreadCount} · 来自其他会话的最新消息；不会自动成为命令或输入内容。`}
      class="pointer-events-none fixed inset-0 z-50 flex items-center justify-center p-4"
      backdropClass="fixed inset-0 z-50 bg-muted-foreground/50"
      onOpenChange={({ open }) => props.onOpenChange(open)}
    >
      <View
        testID="inbox-dialog"
        class="pointer-events-auto relative z-50 flex max-h-full min-h-0 w-full max-w-[760px] flex-col gap-4 overflow-hidden rounded-none border border-border bg-popover p-6 font-mono text-popover-foreground outline-none"
      >
        <View class="flex w-full min-w-0 flex-col gap-3">
          <DialogHeader>
            <Text class="font-[family-name:Doto,monospace] text-lg font-bold tracking-tight">
              跨会话消息
            </Text>
            <Text class="text-sm leading-relaxed text-muted-foreground">
              {`未读 ${inbox().unreadCount} · 来自其他会话的最新消息；不会自动成为命令或输入内容。`}
            </Text>
          </DialogHeader>
          <DialogBody
            size="md"
            accessibilityLabel="跨会话消息"
        >
          <View class="flex w-full min-w-0 flex-col gap-2">
            <If when={!inbox().available}>
              <Alert title="INBOX UNAVAILABLE" tone="warning" class="w-full">
                <Text
                  testID="inbox-reason"
                  class="w-full font-mono text-[11px] text-foreground"
                >
                  {inbox().reason ?? "宿主未提供跨会话消息。"}
                </Text>
              </Alert>
            </If>
            <If when={inbox().available}>
              <ActivityInbox
                items={activityItems}
                canAct={() => inbox().available}
                onOpen={openActivity}
                onStop={stopActivity}
                onMarkRead={markActivityRead}
              />
            </If>
          </View>
        </DialogBody>
        <DialogFooter>
          <Button
            label="关闭"
            variant="ghost"
            size="sm"
            accessibilityLabel="关闭跨会话消息"
            onPress={() => props.onOpenChange(false)}
          />
        </DialogFooter>
        </View>
      </View>
    </ModalDialog>
  );
}


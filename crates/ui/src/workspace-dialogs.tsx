import { linkedSignal, platform, Scroll, Text, View, type Signal } from "nsh";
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
  parseActionResult,
  parseOutputChunk,
} from "./workspace-state";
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
      return "Not signed in. Sign in with ChatGPT to connect an OpenAI account.";
    }
    if (account.oauthAccount) {
      const expiry = formatExpiry(account.oauthExpiresAt);
      return expiry
        ? `Signed in as ${account.oauthAccount} (expires ${expiry}).`
        : `Signed in as ${account.oauthAccount}.`;
    }
    return account.guidance ?? "ChatGPT OAuth is configured.";
  };

  const oauthAccountLabel = () => {
    const account = oauthProfile();
    return account?.oauthAccount
      ? `ACCOUNT ${account.oauthAccount} · SIGNED IN`
      : "ACCOUNT NONE · NOT SIGNED IN";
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
    const started = props.client.startOauth(terminal);
    if (!started && !props.snapshot().oauth.pending) {
      const failure = props.snapshot().oauth.error;
      error.set(failure ?? "Could not start ChatGPT sign-in.");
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
              <Text testID="oauth-account" class="w-full font-mono text-[11px] font-bold text-foreground">
                {oauthAccountLabel()}
              </Text>
              <Text testID="oauth-status" class="w-full font-mono text-[11px] text-foreground">
                {oauthStatus()}
              </Text>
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
              <If when={props.snapshot().oauth.url !== null}>
                <CodeText
                  testID="oauth-url"
                  text={props.snapshot().oauth.url ?? ""}
                  selectable
                  accessibilityLabel="ChatGPT sign-in URL"
                  class="w-full text-[11px]"
                />
              </If>
              <If when={props.snapshot().oauth.message !== null}>
                <Text testID="oauth-message" class="w-full font-mono text-[11px] text-muted-foreground">
                  {props.snapshot().oauth.message ?? ""}
                </Text>
              </If>
              <If when={props.snapshot().oauth.error !== null}>
                <Alert title="SIGN-IN FAILED" tone="danger" class="w-full">
                  <Text testID="oauth-error" class="w-full font-mono text-[11px] text-foreground">
                    {props.snapshot().oauth.error ?? ""}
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
          <DialogTitle text={viewingContext() ? "Context file" : "Session info"} />
          <DialogDescription
            text={
              viewingContext()
                ? "Read-only canonical context maintained by the model."
                : "Inspect this session and its model-maintained context file."
            }
          />
        </DialogHeader>
        <DialogBody
          testID="session-info-panel"
          size="lg"
          accessibilityLabel="Session information"
        >
          <View class="flex w-full min-w-0 flex-col gap-3">
            <If when={!viewingContext()}>
              <View
                testID="session-info-card"
                class="flex w-full min-w-0 flex-col gap-1 border border-border bg-card p-3"
              >
                <Text class="font-mono text-xs font-bold text-foreground">
                  {props.snapshot().title}
                </Text>
                <Text testID="session-info-id" class="w-full truncate font-mono text-[11px] text-muted-foreground">
                  {`ID ${props.snapshot().activeId ?? "none"}`}
                </Text>
                <Text class="w-full font-mono text-[11px] text-muted-foreground">
                  {`STATUS ${props.snapshot().status.toUpperCase()} · MODEL ${
                    props.snapshot().connection || "none"
                  } · ${props.snapshot().model}`}
                </Text>
                <Text class="w-full truncate font-mono text-[11px] text-muted-foreground">
                  {`CWD ${props.snapshot().cwd || "none"}`}
                </Text>
                <Text class="w-full font-mono text-[11px] text-muted-foreground">
                  {`PROJECT ${props.snapshot().trusted ? "TRUSTED" : "UNTRUSTED"} · CTX ${formatTokens(
                    props.snapshot().contextTokens,
                  )}${
                    props.snapshot().contextWindow
                      ? ` / ${formatTokens(props.snapshot().contextWindow!)}`
                      : ""
                  } · COST ${formatCost(props.snapshot().costUsd)}`}
                </Text>
              </View>

              <View
                testID="session-context-entry"
                class="flex w-full min-w-0 flex-col gap-2 border border-border bg-card p-3"
              >
                <View class="flex w-full flex-row flex-wrap items-center gap-2">
                  <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                    CONTEXT FILE
                  </Text>
                  <Badge label="MODEL-MAINTAINED" variant="outline" />
                  <Badge label="READ ONLY" variant="outline" />
                </View>
                <Text class="w-full font-mono text-[11px] text-foreground">
                  Each session has one canonical Responses-format context file. The model reads and
                  edits it directly; this viewer never writes.
                </Text>
                <Text class="w-full font-mono text-[11px] text-muted-foreground">
                  context.json
                </Text>
                <View class="flex w-full flex-row items-center gap-2">
                  <Button
                    label="VIEW CONTEXT"
                    variant="outline"
                    size="sm"
                    accessibilityLabel="View context file"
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
            </If>
          </View>
        </DialogBody>
        <DialogFooter>
          <If when={viewingContext()}>
            <Button
              label="BACK"
              variant="ghost"
              size="sm"
              accessibilityLabel="Back to session info"
              onPress={back}
            />
          </If>
          <Button
            label="CLOSE"
            variant="ghost"
            size="sm"
            accessibilityLabel="Close session info"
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
          <DialogTitle text="Add or switch project" />
          <DialogDescription text="Choose a directory to add to the project list and make current." />
        </DialogHeader>
        <DialogBody
          testID="project-panel"
          size="md"
          accessibilityLabel="Add or switch project"
        >
          <View class="flex w-full min-w-0 flex-col gap-3">
            <View class="flex w-full min-w-0 flex-col gap-1">
              <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                PROJECT DIRECTORY
              </Text>
              <View class="flex w-full flex-row items-center gap-2">
                <Input
                  testID="project-path"
                  value={props.path()}
                  placeholder="/path/to/project"
                  accessibilityLabel="Project directory"
                  autoCorrect={false}
                  autoCapitalize="none"
                  submitBehavior="submit"
                  class="min-w-0 flex-1"
                  onChange={(event) => choosePath(event.value)}
                  onSubmit={() => props.onInspect(props.path())}
                />
                <Button
                  label="CHECK"
                  variant="outline"
                  size="sm"
                  accessibilityLabel="Check directory"
                  disabled={props.path().trim().length === 0}
                  onPress={() => props.onInspect(props.path())}
                />
                <If when={!terminal}>
                  <Button
                    label="CHOOSE FOLDER"
                    variant="outline"
                    size="sm"
                    accessibilityLabel="Choose folder with system picker"
                    disabled={props.snapshot().busy}
                    onPress={props.onChooseFolder}
                  />
                </If>
              </View>
            </View>

            <If when={props.snapshot().recentDirs.length > 0}>
              <View class="flex w-full min-w-0 flex-col gap-1">
                <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                  RECENT DIRECTORIES
                </Text>
                {props.snapshot().recentDirs.map((dir, index) => (
                  <Item
                    testID={`recent-dir-${index}`}
                    variant="row"
                    density="compact"
                    pressable
                    accessibilityLabel={`Use recent directory ${dir}`}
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
                  {`DIR ${props.info()?.cwd ?? ""}`}
                </Text>
                <If when={(props.info()?.root ?? "") !== (props.info()?.cwd ?? "")}>
                  <Text class="w-full font-mono text-[11px] text-muted-foreground">
                    {`ROOT ${props.info()?.root ?? ""}`}
                  </Text>
                </If>
                <If when={(props.info()?.branch ?? "").length > 0}>
                  <Text class="w-full font-mono text-[11px] text-muted-foreground">
                    {`BRANCH ${props.info()?.branch ?? ""}`}
                  </Text>
                </If>
                <If when={props.info()?.exists === false}>
                  <Alert title="DIRECTORY NOT FOUND" tone="danger" class="w-full">
                    <Text testID="project-missing" class="w-full font-mono text-[11px] text-foreground">
                      {`No directory exists at ${props.info()?.cwd ?? ""}.`}
                    </Text>
                  </Alert>
                </If>
                <If when={props.info()?.exists === true}>
                  <If when={props.info()?.trusted === true}>
                    <Badge testID="project-trusted" label="TRUSTED PROJECT" variant="accent" />
                  </If>
                  <If when={props.info()?.trusted === false}>
                    <Alert title="PROJECT NOT TRUSTED" tone="warning" class="w-full">
                      <Text class="w-full font-mono text-[11px] text-foreground">
                        Trust this project from its header after adding it; instructions and skills
                        stay disabled until then.
                      </Text>
                    </Alert>
                  </If>
                </If>
              </View>
            </If>

            <If when={props.error() !== null}>
              <Alert title="PROJECT ERROR" tone="danger" class="w-full">
                <Text testID="project-error" class="w-full font-mono text-[11px] text-foreground">
                  {props.error() ?? ""}
                </Text>
              </Alert>
            </If>
          </View>
        </DialogBody>
        <DialogFooter>
          <Button
            label="CANCEL"
            variant="ghost"
            size="sm"
            accessibilityLabel="Cancel project dialog"
            onPress={() => props.onOpenChange(false)}
          />
          <Button
            label="ADD PROJECT"
            size="sm"
            accessibilityLabel="Add or switch to project"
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


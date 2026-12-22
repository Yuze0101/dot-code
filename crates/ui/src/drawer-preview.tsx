import { effect, openUrl, signal, Storage, Text, untracked, View, WebView } from "nsh";
import { Button, Input, Spinner } from "nsh-glyph";
import type { AppModel } from "./app-model";
import { tr } from "./i18n";
import { EmptyState, IconButton, NoticeBanner } from "./ui-kit";
import { parseJson } from "./workspace-state";

const PREVIEW_KEY = "dotcode.previewURLs";

function normalizePreviewUrl(raw: string): string {
  const typed = raw.trim() || "localhost:3000";
  const withScheme = /^[a-z]+:\/\//i.test(typed) ? typed : `http://${typed}`;
  let url: URL;
  try {
    url = new URL(withScheme);
  } catch {
    throw new Error("Enter a local address, for example http://localhost:3000");
  }
  if (url.protocol !== "http:" && url.protocol !== "https:") {
    throw new Error("Preview only opens http and https addresses.");
  }
  if (url.hostname !== "localhost" && url.hostname !== "127.0.0.1") {
    throw new Error("Use an address on this computer: localhost or 127.0.0.1.");
  }
  if (url.username || url.password) {
    throw new Error("Credentials are not allowed in the preview address.");
  }
  return url.href;
}

export function PreviewPanel(props: { model: AppModel; tick: () => number }) {
  const model = props.model;
  const address = signal("");
  const currentUrl = signal("");
  const phone = signal(false);
  const error = signal<string | null>(null);
  const hint = signal(false);
  const loading = signal(false);
  const available = signal<boolean | null>(null);
  const webRef = signal<{ reload(): void } | undefined>(undefined);
  let loadedSession: string | null = null;

  effect(() => {
    const sessionId = model.activeId();
    const tick = props.tick();
    if (sessionId !== loadedSession) {
      loadedSession = sessionId;
      error.set(null);
      hint.set(false);
      loading.set(false);
      currentUrl.set("");
      address.set("");
      if (!sessionId) {
        return;
      }
      Promise.resolve(Storage.getItem(PREVIEW_KEY))
        .then((raw) => {
          if (model.activeId() !== sessionId) {
            return;
          }
          const saved = raw ? parseJson<Record<string, string>>(raw, {}) : {};
          const stored = typeof saved[sessionId] === "string" ? saved[sessionId] : "";
          if (!stored) {
            return;
          }
          address.set(stored);
          try {
            currentUrl.set(normalizePreviewUrl(stored));
            hint.set(true);
          } catch {
            currentUrl.set("");
          }
        })
        .catch(() => {});
      return;
    }
    if (tick > 0 && untracked(() => currentUrl().length) > 0) {
      webRef()?.reload();
    }
  });

  effect(() => {
    WebView.available()
      .then((supported) => available.set(supported))
      .catch(() => available.set(false));
  });

  const load = () => {
    try {
      const typed = address().trim() || "localhost:3000";
      const url = normalizePreviewUrl(typed);
      error.set(null);
      currentUrl.set(url);
      hint.set(true);
      loading.set(false);
      address.set(typed);
      const sessionId = model.activeId();
      if (sessionId) {
        Promise.resolve(Storage.getItem(PREVIEW_KEY))
          .then((raw) => {
            const saved = raw ? parseJson<Record<string, string>>(raw, {}) : {};
            saved[sessionId] = typed;
            return Storage.setItem(PREVIEW_KEY, JSON.stringify(saved));
          })
          .catch(() => {});
      }
    } catch (failure) {
      currentUrl.set("");
      hint.set(false);
      loading.set(false);
      error.set(failure instanceof Error ? failure.message : String(failure));
    }
  };

  const reload = () => {
    const previous = currentUrl();
    load();
    if (currentUrl().length > 0 && currentUrl() === previous) {
      loading.set(true);
      error.set(null);
      webRef()?.reload();
    }
  };

  const openBrowser = () => {
    load();
    const url = currentUrl();
    if (!url) {
      return;
    }
    Promise.resolve(openUrl(url))
      .then((result) => {
        if (result && result.opened === false) {
          model.toast("Could not open this address in your browser.", undefined, "danger");
        }
      })
      .catch(() =>
        model.toast("Could not open this address in your browser.", undefined, "danger"),
      );
  };

  return (
    <View class="flex w-full min-w-0 flex-col">
      <If when={!model.activeId()}>
        <EmptyState
          icon="globe"
          title={tr("No conversation yet")}
          description={tr("A conversation's web preview shows here. Starting one does not call a model.")}
        >
          <Button
            label={tr("Start a conversation")}
            variant="outline"
            size="sm"
            onPress={() => model.newChat()}
          />
        </EmptyState>
      </If>
      <If when={model.activeId() !== null}>
        <View testID="preview-panel" class="flex w-full min-w-0 flex-col gap-2">
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-1">
            <IconButton
              icon="refresh"
              terminalGlyph="↻"
              label="Load again"
              tooltipPlacement="top"
              tooltipAlign="start"
              onPress={reload}
            />
            <Input
              value={address()}
              placeholder="localhost:3000"
              accessibilityLabel="Development server URL"
              autoCorrect={false}
              submitBehavior="submit"
              class="h-8 min-w-[150px] flex-1"
              onChange={(event) => {
                address.set(event.value);
                error.set(null);
              }}
              onSubmit={load}
            />
            <Button
              label="Panel"
              variant={phone() ? "ghost" : "secondary"}
              size="xs"
              accessibilityLabel="As wide as the panel"
              accessibilityState={{ pressed: !phone() }}
              onPress={() => phone.set(false)}
            />
            <Button
              label="Phone"
              variant={phone() ? "secondary" : "ghost"}
              size="xs"
              accessibilityLabel="As wide as a phone"
              accessibilityState={{ pressed: phone() }}
              onPress={() => phone.set(true)}
            />
            <IconButton
              icon="external-link"
              terminalGlyph="↗"
              label="Open in your browser"
              tooltipPlacement="top"
              tooltipAlign="end"
              onPress={openBrowser}
            />
          </View>

          <If when={(error() ?? "").length > 0}>
            <NoticeBanner tone="warning" title="Preview address" body={error() ?? ""} />
          </If>
          <If when={available() === false}>
            <NoticeBanner
              tone="warning"
              title="Web preview is unavailable"
              body="This platform does not show web views in the side panel. Open the local address in your browser instead."
            />
          </If>
          <If when={currentUrl().length === 0}>
            <EmptyState
              icon="globe"
              title="Preview a local site"
              description="Start your dev server in a terminal, then type its address above. Only addresses on this computer open here."
            >
              <View class="flex flex-row flex-wrap items-center gap-2">
                <Button
                  label="Open a terminal"
                  variant="outline"
                  size="sm"
                  onPress={() => model.terminalOpen.set(true)}
                />
                <Button label="Open" size="sm" onPress={load} />
              </View>
            </EmptyState>
          </If>
          <If when={currentUrl().length > 0 && available() !== false}>
            <View class="flex w-full min-w-0 flex-col gap-1">
              <View class="flex w-full min-w-0 flex-row justify-center">
                <View class={phone() ? "w-[380px] max-w-full" : "w-full min-w-0"}>
                  <WebView
                    ref={(node) => webRef.set(node)}
                    src={currentUrl()}
                    javaScriptEnabled={true}
                    accessibilityLabel="Local development server"
                    class="h-[420px] w-full border border-border bg-background"
                    onLoadStart={() => loading.set(true)}
                    onLoad={() => {
                      loading.set(false);
                      error.set(null);
                      hint.set(true);
                    }}
                    onError={(event) => {
                      loading.set(false);
                      error.set(event.message || "The preview could not load.");
                    }}
                  />
                </View>
              </View>
              <View class="flex w-full flex-row items-center gap-2">
                <If when={loading()}>
                  <Spinner variant="matrix" size="sm" accessibilityLabel="Loading preview" />
                </If>
                <Text class="min-w-0 flex-1 font-mono text-[11px] text-muted-foreground">
                  {hint()
                    ? "A blank page? The server may refuse to be framed: open it in your browser."
                    : ""}
                </Text>
              </View>
            </View>
          </If>
        </View>
      </If>
    </View>
  );
}

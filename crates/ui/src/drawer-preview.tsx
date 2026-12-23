import { effect, openUrl, signal, Storage, Text, untracked, View, WebView } from "nsh";
import { t } from "nsh/i18n";
import { Button, Input, Spinner } from "nsh-glyph";
import type { AppModel } from "./app-model";
import {
  normalizePreviewUrl,
  previewHostOf,
  previewNavigationAllowed,
} from "./preview-url";
import { EmptyState, IconButton, NoticeBanner } from "./ui-kit";
import { parseJson } from "./workspace-state";

const PREVIEW_KEY = "dotcode.previewURLs";

export function PreviewPanel(props: { model: AppModel; tick: () => number }) {
  const model = props.model;
  const address = signal("");
  const currentUrl = signal("");
  const phone = signal(false);
  const error = signal<string | null>(null);
  const hint = signal(false);
  const loading = signal(false);
  const loadError = signal<string | null>(null);
  const available = signal<boolean | null>(null);
  const webRef = signal<{ reload(): void; stopLoading(): void } | undefined>(undefined);
  let loadedSession: string | null = null;

  effect(() => {
    const sessionId = model.activeId();
    const tick = props.tick();
    if (sessionId !== loadedSession) {
      loadedSession = sessionId;
      error.set(null);
      loadError.set(null);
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
          } catch (failure) {
            currentUrl.set("");
            error.set(
              failure instanceof Error ? failure.message : String(failure),
            );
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
      loadError.set(null);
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
      loadError.set(null);
      error.set(failure instanceof Error ? failure.message : String(failure));
    }
  };

  const reload = () => {
    const previous = currentUrl();
    load();
    if (currentUrl().length > 0 && currentUrl() === previous) {
      loading.set(true);
      error.set(null);
      loadError.set(null);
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
          model.toast(t("drawer.preview.error.open_browser"), undefined, "danger");
        }
      })
      .catch(() =>
        model.toast(t("drawer.preview.error.open_browser"), undefined, "danger"),
      );
  };

  return (
    <View class="flex w-full min-w-0 flex-col">
      <If when={!model.activeId()}>
        <EmptyState
          icon="globe"
          title={t("drawer.preview.empty.no_conversation_title")}
          description={t("drawer.preview.empty.no_conversation_description")}
        >
          <Button
            label={t("drawer.preview.empty.start_conversation")}
            icon="plus"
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
              label={t("drawer.preview.action.load_again")}
              tooltipPlacement="top"
              tooltipAlign="start"
              onPress={reload}
            />
            <Input
              value={address()}
              placeholder="localhost:3000"
              accessibilityLabel={t("drawer.preview.url_accessibility")}
              autoCorrect={false}
              submitBehavior="submit"
              class="h-8 min-w-38 flex-1"
              onChange={(event) => {
                address.set(event.value);
                error.set(null);
              }}
              onSubmit={load}
            />
            <Button
              label={t("drawer.preview.action.panel")}
              icon="layout"
              variant={phone() ? "ghost" : "secondary"}
              size="xs"
              accessibilityLabel={t("drawer.preview.panel_accessibility")}
              accessibilityState={{ pressed: !phone() }}
              onPress={() => phone.set(false)}
            />
            <Button
              label={t("drawer.preview.action.phone")}
              icon="phone"
              variant={phone() ? "secondary" : "ghost"}
              size="xs"
              accessibilityLabel={t("drawer.preview.phone_accessibility")}
              accessibilityState={{ pressed: phone() }}
              onPress={() => phone.set(true)}
            />
            <IconButton
              icon="external-link"
              terminalGlyph="↗"
              label={t("drawer.preview.action.open_browser")}
              tooltipPlacement="top"
              tooltipAlign="end"
              onPress={openBrowser}
            />
          </View>

          <If when={(error() ?? "").length > 0}>
            <NoticeBanner
              tone="warning"
              title={t("drawer.preview.notice.address_title")}
              body={error() ?? ""}
            />
          </If>
          <If when={(loadError() ?? "").length > 0}>
            <NoticeBanner
              tone="warning"
              title={t("drawer.preview.notice.load_title")}
              body={loadError() ?? ""}
            />
          </If>
          <If when={available() === false}>
            <NoticeBanner
              tone="warning"
              title={t("drawer.preview.notice.unavailable_title")}
              body={t("drawer.preview.notice.unavailable_body")}
            />
          </If>
          <If when={currentUrl().length === 0}>
            <EmptyState
              icon="globe"
              title={t("drawer.preview.empty.preview_title")}
              description={t("drawer.preview.empty.preview_description")}
            >
              <View class="flex flex-row flex-wrap items-center gap-2">
                <Button
                  label={t("drawer.preview.action.open_terminal")}
                  icon="terminal"
                  variant="outline"
                  size="sm"
                  onPress={() => model.terminalOpen.set(true)}
                />
                <Button label={t("drawer.preview.action.open")} size="sm" onPress={load} icon="external-link" />
              </View>
            </EmptyState>
          </If>
          <If
            when={
              currentUrl().length > 0 &&
              available() !== false &&
              previewHostOf(currentUrl()) !== null
            }
          >
            <View class="flex w-full min-w-0 flex-col gap-1">
              <View class="flex w-full min-w-0 flex-row justify-center">
                <View class={phone() ? "w-95 max-w-full" : "w-full min-w-0"}>
                  <WebView
                    ref={(node) => webRef.set(node)}
                    src={currentUrl()}
                    javaScriptEnabled={true}
                    incognito={true}
                    allowNavigation={[previewHostOf(currentUrl()) ?? "localhost"]}
                    accessibilityLabel={t("drawer.preview.webview_accessibility")}
                    class="h-105 w-full border border-border bg-background"
                    onLoadStart={() => {
                      loading.set(true);
                      loadError.set(null);
                    }}
                    onLoad={() => {
                      loading.set(false);
                      error.set(null);
                      loadError.set(null);
                      hint.set(true);
                    }}
                    onNavigationStateChange={(event) => {
                      if (!event.url || previewNavigationAllowed(event.url)) {
                        return;
                      }
                      webRef()?.stopLoading();
                      loading.set(false);
                      loadError.set(
                        t("drawer.preview.error.blocked_navigation"),
                      );
                    }}
                    onError={(event) => {
                      loading.set(false);
                      loadError.set(
                        event.code === "ERR_ACCESS_DENIED"
                          ? t("drawer.preview.error.blocked_navigation")
                          : event.message || t("drawer.preview.error.load_failed"),
                      );
                    }}
                  />
                </View>
              </View>
              <View class="flex w-full flex-row items-center gap-2">
                <If when={loading()}>
                  <Spinner
                    variant="matrix"
                    size="sm"
                    accessibilityLabel={t("drawer.preview.loading_accessibility")}
                  />
                </If>
                <Text class="min-w-0 flex-1 font-mono text-meta text-muted-foreground">
                  {hint() ? t("drawer.preview.hint.blank_page") : ""}
                </Text>
              </View>
            </View>
          </If>
        </View>
      </If>
    </View>
  );
}

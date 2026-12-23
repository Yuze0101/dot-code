import { Clipboard, effect, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Button, CodeText, Spinner } from "nsh-glyph";
import type { AppModel } from "./app-model";
import { EmptyState, MenuHeading } from "./ui-kit";
import { formatBytes, formatTokens, parseOutputChunk } from "./workspace-state";

const CONTEXT_CHUNK = 65_536;

export function ContextPanel(props: { model: AppModel; tick: () => number }) {
  const model = props.model;
  const text = signal("");
  const nextOffset = signal(0);
  const eof = signal(true);
  const size = signal(0);
  const loading = signal(false);
  const error = signal<string | null>(null);
  const path = signal<string>("");
  let lastKey = "";

  const snapshot = () => model.state();
  const details = () => snapshot().contextDetails;

  const load = (append: boolean, sessionId: string) => {
    const offset = append ? nextOffset() : 0;
    loading.set(true);
    error.set(null);
    const raw = model.client.loadContext(sessionId, offset, CONTEXT_CHUNK);
    const chunk = parseOutputChunk(raw);
    loading.set(false);
    if (!chunk.ok) {
      error.set(chunk.error ?? t("drawer.context.error.load_failed"));
      return;
    }
    if (chunk.path) {
      path.set(chunk.path);
    }
    text.set(append ? text() + (chunk.text ?? "") : chunk.text ?? "");
    nextOffset.set(chunk.nextOffset ?? offset);
    eof.set(chunk.eof ?? true);
    size.set(chunk.size ?? size());
  };

  effect(() => {
    const sessionId = model.activeId();
    const tick = props.tick();
    const key = `${sessionId ?? ""}:${tick}`;
    if (!sessionId) {
      lastKey = "";
      text.set("");
      error.set(null);
      return;
    }
    if (key === lastKey) {
      return;
    }
    lastKey = key;
    load(false, sessionId);
  });

  const copyPath = () => {
    const sessionId = model.activeId();
    if (!sessionId) {
      return;
    }
    const chunk = parseOutputChunk(model.client.loadContext(sessionId, 0, 1));
    const target = chunk.path ?? path();
    if (!target) {
      model.toast(t("drawer.context.toast.path_unavailable"), undefined, "danger");
      return;
    }
    Promise.resolve(Clipboard.writeText(target))
      .then((result) => {
        if (result === "failed") {
          model.toast(t("drawer.context.toast.copy_failed"), undefined, "danger");
        } else {
          model.toast(t("drawer.context.toast.copied"));
        }
      })
      .catch(() => model.toast(t("drawer.context.toast.copy_failed"), undefined, "danger"));
  };

  const info = () => details();
  const breakdown = () => info()?.breakdown;
  const rows = () => {
    const current = info();
    if (!current) {
      return [];
    }
    const parts = breakdown();
    return [
      { label: t("drawer.context.row.system"), tokens: parts?.systemTokens ?? 0, color: "bg-primary" },
      { label: t("drawer.context.row.tool_schemas"), tokens: parts?.toolSchemaTokens ?? 0, color: "bg-muted-foreground" },
      { label: t("drawer.context.row.tool_results"), tokens: parts?.toolResultTokens ?? 0, color: "bg-muted-foreground/60" },
      { label: t("drawer.context.row.messages"), tokens: parts?.messageTokens ?? 0, color: "bg-foreground/30" },
      { label: t("drawer.context.row.images"), tokens: parts?.imageTokens ?? 0, color: "bg-primary/40" },
    ];
  };
  const tokenTotal = () => rows().reduce((sum, row) => sum + row.tokens, 0);
  const share = (tokens: number) => {
    const total = tokenTotal();
    if (total <= 0) {
      return 0;
    }
    return Math.round((tokens / total) * 100);
  };
  const widthFor = (tokens: number) => {
    const total = tokenTotal();
    if (total <= 0) {
      return "0%";
    }
    return `${Math.max(0, Math.min(100, (tokens / total) * 100))}%` as `${number}%`;
  };

  return (
    <View class="flex w-full min-w-0 flex-col">
      <If when={!model.activeId()}>
        <EmptyState
          icon="file-text"
          title={t("drawer.context.empty.no_conversation_title")}
          description={t("drawer.context.empty.no_conversation_description")}
        />
      </If>
      <If when={model.activeId() !== null}>
        <View class="flex w-full min-w-0 flex-col gap-3">
      <If when={info() !== null}>
        <View class="flex w-full min-w-0 flex-col gap-2">
          <MenuHeading text={t("drawer.context.heading")} />
          <Text class="font-mono text-meta text-foreground">
            {snapshot().contextWindow
              ? t("drawer.context.tokens.summary_window", {
                  tokens: formatTokens(
                    snapshot().contextTokens > 0
                      ? snapshot().contextTokens
                      : info()?.estimatedTokens ?? 0,
                  ),
                  window: formatTokens(snapshot().contextWindow!),
                })
              : t("drawer.context.tokens.summary", {
                  tokens: formatTokens(
                    snapshot().contextTokens > 0
                      ? snapshot().contextTokens
                      : info()?.estimatedTokens ?? 0,
                  ),
                })}
          </Text>
          <Text class="font-mono text-meta text-muted-foreground">
            {info()?.tokensSource === "provider_usage"
              ? t("drawer.context.source.provider_usage")
              : t("drawer.context.source.estimated")}
          </Text>
          <View class="flex h-3 w-full min-w-0 flex-row overflow-hidden border border-border bg-background">
            {rows().map((row) => (
              <If when={row.tokens > 0}>
                <View
                  class={`h-full ${row.color}`}
                  style={{ width: widthFor(row.tokens) }}
                />
              </If>
            ))}
          </View>
          <View class="flex w-full min-w-0 flex-col gap-1">
            {rows().map((row) => (
              <View class="flex w-full flex-row items-center gap-2">
                <View class={`h-2 w-2 shrink-0 ${row.color}`} />
                <Text class="w-28 shrink-0 font-mono text-meta text-muted-foreground">
                  {row.label}
                </Text>
                <Text class="font-mono text-meta text-foreground">
                  {formatTokens(row.tokens)}
                </Text>
                <View class="flex-1" />
                <Text class="font-mono text-meta text-muted-foreground">
                  {`${share(row.tokens)}%`}
                </Text>
              </View>
            ))}
          </View>
          <Text class="font-mono text-meta text-muted-foreground">
            {t("drawer.context.note")}
          </Text>
          <View class="flex w-full flex-wrap flex-row gap-x-4 gap-y-1">
            <Text class="font-mono text-meta text-muted-foreground">
              {t("drawer.context.cache_read", {
                tokens: formatTokens(info()?.cacheReadTokens ?? 0),
              })}
            </Text>
            <If when={info()?.freeTokens !== null && info()?.freeTokens !== undefined}>
              <Text class="font-mono text-meta text-muted-foreground">
                {t("drawer.context.free", {
                  tokens: formatTokens(info()?.freeTokens ?? 0),
                })}
              </Text>
            </If>
            <If when={info()?.compactionThresholdTokens !== null && info()?.compactionThresholdTokens !== undefined}>
              <Text class="font-mono text-meta text-muted-foreground">
                {t("drawer.context.compaction_threshold", {
                  tokens: formatTokens(info()?.compactionThresholdTokens ?? 0),
                })}
              </Text>
            </If>
          </View>
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border border-border bg-background p-2">
            <Text class="min-w-40 flex-1 font-mono text-meta text-muted-foreground">
              {t("drawer.context.compaction_note")}
            </Text>
            <Button
              label={t("drawer.context.action.compact_now")}
              icon="archive"
              variant="outline"
              size="xs"
              disabled
              accessibilityLabel={t("drawer.context.compact_now_accessibility")}
            />
          </View>
        </View>
      </If>
      <If when={info() === null}>
        <Text class="font-mono text-meta text-muted-foreground">
          {t("drawer.context.no_readings")}
        </Text>
      </If>

      <View class="flex w-full flex-row items-center gap-2">
        <Button
          label={t("drawer.context.action.copy_path")}
          variant="outline"
          size="xs"
          icon="copy"
          onPress={copyPath}
        />
        <View class="flex-1" />
        <If when={!eof()}>
          <Text class="font-mono text-meta text-muted-foreground">
            {t("drawer.context.progress", {
              offset: formatBytes(nextOffset()),
              total: formatBytes(size()),
            })}
          </Text>
        </If>
      </View>

      <If when={loading() && text().length === 0}>
        <View class="flex flex-row items-center gap-2">
          <Spinner
            variant="matrix"
            size="sm"
            accessibilityLabel={t("drawer.context.loading_accessibility")}
          />
          <Text class="font-mono text-meta text-muted-foreground">
            {t("drawer.context.loading")}
          </Text>
        </View>
      </If>
      <If when={error() !== null}>
        <View class="flex flex-col gap-1 border border-destructive bg-background p-2">
          <Text class="font-mono text-meta text-destructive">{error() ?? ""}</Text>
          <Button
            label={t("drawer.context.action.try_again")}
            icon="refresh"
            variant="outline"
            size="xs"
            onPress={() => {
              const sessionId = model.activeId();
              if (sessionId) {
                load(false, sessionId);
              }
            }}
          />
        </View>
      </If>
      <If when={text().length > 0}>
        <View class="flex w-full min-w-0 flex-col gap-2 border border-border bg-background p-2">
          <CodeText
            text={text()}
            selectable
            wrap
            accessibilityLabel={t("drawer.context.code_accessibility")}
          />
        </View>
        <View class="flex w-full flex-row items-center gap-2">
          <If when={!eof()}>
            <Button
              label={t("drawer.context.action.load_more")}
              icon="chevron-down"
              variant="outline"
              size="xs"
              loading={loading()}
              onPress={() => {
                const sessionId = model.activeId();
                if (sessionId) {
                  load(true, sessionId);
                }
              }}
            />
          </If>
          <Text class="font-mono text-meta text-muted-foreground">
            {path().length > 0 ? path() : t("drawer.context.read_only")}
          </Text>
        </View>
      </If>
        </View>
      </If>
    </View>
  );
}

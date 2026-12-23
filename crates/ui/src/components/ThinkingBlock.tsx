import { computed, effect, Scroll, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { ElapsedTimer, PixelIcon } from "nsh-glyph";
import { read, type Readable } from "./shared";

const DEFAULT_MAX_LINES = 40;
const DEFAULT_MAX_CHARS = 4000;
const CONTENT_SCROLL_CLASS = "max-h-[200px] w-full min-w-0";

export interface ThinkingBlockProps {
  text: Readable<string>;
  collapsed?: Readable<boolean | null>;
  defaultCollapsed?: boolean;
  running?: Readable<boolean>;
  paused?: Readable<boolean>;
  elapsedMs?: Readable<number | null>;
  startedAtMs?: Readable<number | null>;
  maxLines?: number;
  maxChars?: number;
  interrupted?: Readable<boolean>;
  onCollapsedChange?: (collapsed: boolean) => void;
}

export function ThinkingBlock(props: ThinkingBlockProps) {
  const ownCollapsed = signal(props.defaultCollapsed ?? true);
  const collapsed = () => read(props.collapsed ?? null) ?? ownCollapsed();
  const text = () => read(props.text);
  const running = () => read(props.running ?? false);
  const paused = () => read(props.paused ?? false);
  const elapsedMs = () => read(props.elapsedMs ?? null);
  const startedAtMs = () => read(props.startedAtMs ?? null);
  const interrupted = () => read(props.interrupted ?? false);
  const scrollRef = signal<
    | { scrollTo(options: { x?: number; y?: number; animated?: boolean }): void }
    | undefined
  >(undefined);

  const toggle = () => {
    const next = !collapsed();
    ownCollapsed.set(next);
    props.onCollapsedChange?.(next);
  };

  const hasTimer = () =>
    elapsedMs() !== null || startedAtMs() !== null;

  const maxLines = Math.max(1, props.maxLines ?? DEFAULT_MAX_LINES);
  const maxChars = Math.max(1, props.maxChars ?? DEFAULT_MAX_CHARS);

  const preview = computed(() => {
    const full = text();
    if (full.length === 0) {
      return { text: "", notice: "" };
    }
    let start = Math.max(0, full.length - maxChars);
    if (start > 0) {
      const code = full.charCodeAt(start);
      if (code >= 0xdc00 && code <= 0xdfff && start + 1 < full.length) {
        start += 1;
      }
    }
    const tail = start > 0 ? full.slice(start) : full;
    const lines = tail.split("\n");
    const hiddenLines = Math.max(0, lines.length - maxLines);
    const kept = hiddenLines > 0 ? lines.slice(hiddenLines) : lines;
    let notice = "";
    if (hiddenLines > 0) {
      notice = t("components.thinking_block.earlier_lines", {
        count: hiddenLines,
      });
    } else if (start > 0) {
      notice = t("components.thinking_block.earlier_chars", {
        count: start,
      });
    }
    return {
      text: kept.join("\n"),
      notice,
    };
  });

  const summary = () => {
    if (running()) {
      return t("components.thinking_block.summary.running");
    }
    if (interrupted()) {
      return t("components.thinking_block.summary.stopped");
    }
    return t("components.thinking_block.summary.done");
  };

  const duration = () => {
    if (elapsedMs() !== null) {
      return (
        <ElapsedTimer
          elapsedMs={elapsedMs()}
          running={running()}
          paused={paused()}
          compact
          accessibilityLabel={t("components.thinking_block.duration_accessibility")}
        />
      );
    }
    if (startedAtMs() !== null) {
      return (
        <ElapsedTimer
          startedAtMs={startedAtMs()}
          running={running()}
          paused={paused()}
          compact
          accessibilityLabel={t("components.thinking_block.duration_accessibility")}
        />
      );
    }
    return null;
  };

  let lastScrollKey = "";
  effect(() => {
    const expanded = !collapsed();
    const streaming = running();
    const body = preview().text;
    const node = scrollRef();
    if (!expanded || !streaming || !node || body.length === 0) {
      lastScrollKey = "";
      return;
    }
    const key = `${body.length}:${body.slice(-64)}`;
    if (key === lastScrollKey) {
      return;
    }
    lastScrollKey = key;
    setTimeout(() => {
      scrollRef()?.scrollTo({ y: 1_000_000, animated: false });
    }, 0);
  });

  return (
    <View testID="thinking-block" class="flex w-full min-w-0 flex-col">
      <View
        testID="thinking-toggle"
        role="button"
        focusable
        captureKeys={["enter", "space"]}
        accessibilityLabel={t("components.thinking_block.accessibility", {
          summary: summary(),
          state: collapsed()
            ? t("components.thinking_block.collapsed")
            : t("components.thinking_block.expanded"),
        })}
        accessibilityState={{ expanded: !collapsed() }}
        onPress={toggle}
        onKeyDown={(event) => {
          if (event.key === "Enter" || event.key === " ") {
            toggle();
          }
        }}
        class="flex min-h-7 w-full min-w-0 cursor-pointer flex-row items-center gap-2 px-1 py-1 hover:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        <PixelIcon
          name={collapsed() ? "chevron-right" : "chevron-down"}
          size="xs"
          tone="muted"
        />
        <Text
          class={`min-w-0 flex-1 truncate font-mono text-xs ${
            running() ? "text-foreground" : "text-muted-foreground"
          }`}
        >
          {summary()}
        </Text>
        <View class="flex shrink-0 flex-row items-center gap-2">
          <If when={running() && !hasTimer()}>
            <Text class="font-mono text-[11px] text-primary">⠋</Text>
          </If>
          {duration()}
        </View>
      </View>
      <If when={!collapsed()}>
        <View class="flex w-full min-w-0 flex-col pb-1 pl-5 pr-2">
          <Scroll
            testID="thinking-scroll"
            ref={(node) => scrollRef.set(node)}
            class={CONTENT_SCROLL_CLASS}
            contentClass="w-full min-w-0"
          >
            <View class="flex w-full min-w-0 flex-col gap-1">
              <If when={preview().notice.length > 0}>
                <Text
                  testID="thinking-truncated"
                  class="font-mono text-[11px] text-muted-foreground"
                >
                  {preview().notice}
                </Text>
              </If>
              <Text
                testID="thinking-text"
                class="w-full font-mono text-[13px] leading-relaxed text-muted-foreground"
              >
                {preview().text}
              </Text>
              <If when={interrupted()}>
                <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                  {t("components.thinking_block.stopped_marker")}
                </Text>
              </If>
            </View>
          </Scroll>
        </View>
      </If>
    </View>
  );
}

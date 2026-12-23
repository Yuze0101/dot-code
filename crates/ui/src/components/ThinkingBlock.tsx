import { computed, Scroll, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
  ElapsedTimer,
} from "nsh-glyph";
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

  return (
    <View testID="thinking-block" class="flex w-full min-w-0 flex-col">
      <Collapsible
        open={!collapsed()}
        onOpenChange={(event) => {
          const nextCollapsed = !event.open;
          ownCollapsed.set(nextCollapsed);
          props.onCollapsedChange?.(nextCollapsed);
        }}
      >
        <CollapsibleTrigger
          testID="thinking-toggle"
          label={summary()}
          accessibilityLabel={t("components.thinking_block.accessibility", {
            summary: summary(),
            state: collapsed()
              ? t("components.thinking_block.collapsed")
              : t("components.thinking_block.expanded"),
          })}
        >
          <View class="flex min-w-0 flex-row items-center gap-2">
            <If when={running() && !hasTimer()}>
              <Text class="font-mono text-[11px] text-primary">⠋</Text>
            </If>
            {duration()}
          </View>
        </CollapsibleTrigger>
        <CollapsibleContent contentClass="px-3">
          <If when={!collapsed()}>
            <Scroll
              testID="thinking-scroll"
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
          </If>
        </CollapsibleContent>
      </Collapsible>
    </View>
  );
}

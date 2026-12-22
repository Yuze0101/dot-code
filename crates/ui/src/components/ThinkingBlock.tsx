import { signal, Text, View } from "nsh";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
  ElapsedTimer,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

export interface ThinkingBlockProps {
  text: Readable<string>;
  collapsed?: Readable<boolean | null>;
  defaultCollapsed?: boolean;
  running?: Readable<boolean>;
  paused?: Readable<boolean>;
  elapsedMs?: Readable<number | null>;
  startedAtMs?: Readable<number | null>;
  maxLines?: number;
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

  const windowed = () => {
    const lines = text().split("\n");
    const limit = Math.max(1, props.maxLines ?? 200);
    if (lines.length <= limit) {
      return { lines, hidden: 0 };
    }
    return { lines: lines.slice(lines.length - limit), hidden: lines.length - limit };
  };

  const summary = () => {
    if (running()) {
      return "Thinking";
    }
    if (interrupted()) {
      return "Thought stopped";
    }
    return "Thought";
  };

  const duration = () => {
    if (elapsedMs() !== null) {
      return (
        <ElapsedTimer
          elapsedMs={elapsedMs()}
          running={running()}
          paused={paused()}
          compact
          accessibilityLabel="Thinking duration"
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
          accessibilityLabel="Thinking duration"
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
          label={summary()}
          accessibilityLabel={`${summary()}; ${collapsed() ? "collapsed" : "expanded"}`}
        >
          <View class="flex min-w-0 flex-row items-center gap-2">
            <If when={running() && !hasTimer()}>
              <Text class="font-mono text-[11px] text-primary">⠋</Text>
            </If>
            {duration()}
          </View>
        </CollapsibleTrigger>
        <CollapsibleContent contentClass="px-3">
          <If when={windowed().hidden > 0}>
            <Text class="pb-1 font-mono text-[11px] text-muted-foreground">
              {`… earlier ${windowed().hidden} lines`}
            </Text>
          </If>
          <Text
            testID="thinking-text"
            class="w-full font-mono text-[13px] leading-relaxed text-muted-foreground"
          >
            {windowed().lines.join("\n")}
          </Text>
          <If when={interrupted()}>
            <Text class="pt-1 font-mono text-[11px] font-bold text-muted-foreground">
              [stopped]
            </Text>
          </If>
        </CollapsibleContent>
      </Collapsible>
    </View>
  );
}

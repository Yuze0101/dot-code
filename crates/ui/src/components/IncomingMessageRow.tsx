import { signal, Text, View } from "nsh";
import { Button, PixelIcon } from "nsh-glyph";
import { read, type Readable } from "./shared";

export interface IncomingMessage {
  id?: string;
  sender: string;
  body: string;
  time?: string | null;
  unread?: boolean;
}

export interface IncomingMessageRowProps {
  message: Readable<IncomingMessage | null>;
  expanded?: Readable<boolean>;
  onExpandedChange?: (expanded: boolean) => void;
  onMarkRead?: () => void;
  onOpen?: () => void;
}

function oneLine(value: string): string {
  return value.replace(/\s+/g, " ").trim();
}

export function IncomingMessageRow(props: IncomingMessageRowProps) {
  const message = () => read(props.message);
  const valid = () => {
    const current = message();
    return (
      current !== null &&
      current.sender.trim().length > 0 &&
      current.body.trim().length > 0
    );
  };
  const ownExpanded = signal(false);
  const expanded = () => read(props.expanded ?? ownExpanded());
  const unread = () => message()?.unread === true;
  const setExpanded = (next: boolean) => {
    if (props.expanded === undefined) {
      ownExpanded.set(next);
    }
    props.onExpandedChange?.(next);
    if (next && unread()) {
      props.onMarkRead?.();
    }
  };
  const toggle = () => setExpanded(!expanded());

  return (
    <If when={valid()}>
      <View
        testID="incoming-message-row"
        class={`flex w-full min-w-0 flex-col border-l-2 ${
          unread() ? "border-l-primary" : "border-l-transparent"
        }`}
      >
        <View
          role="button"
          focusable
          accessibilityLabel={`来自 @${message()?.sender ?? ""} 的消息：${oneLine(
            message()?.body ?? "",
          )}。${expanded() ? "已展开" : "已折叠"}`}
          accessibilityState={{ expanded: expanded() }}
          captureKeys="all"
          onPress={toggle}
          onKeyDown={(event) => {
            if (event.isComposing) {
              return;
            }
            if (event.key === "Enter" || event.key === " ") {
              toggle();
            } else if (event.key === "ArrowDown") {
              setExpanded(true);
            } else if (event.key === "ArrowUp") {
              setExpanded(false);
            }
          }}
          class="flex min-h-9 w-full min-w-0 cursor-pointer flex-row items-center gap-2 px-2 py-1.5 hover:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          <PixelIcon
            name={expanded() ? "mail-open" : "mail"}
            size="xs"
            tone={unread() ? "primary" : "muted"}
            accessibilityLabel={unread() ? "未读消息" : "消息"}
          />
          <If when={unread()}>
            <Text class="shrink-0 font-mono text-[11px] font-bold text-primary">
              [i]
            </Text>
          </If>
          <Text class="shrink-0 font-mono text-[11px] font-bold text-foreground">
            {`Message from @${message()?.sender ?? ""}`}
          </Text>
          <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">
            {oneLine(message()?.body ?? "")}
          </Text>
          <If when={(message()?.time ?? "").length > 0}>
            <Text class="shrink-0 font-mono text-[11px] tabular-nums text-muted-foreground">
              {message()?.time ?? ""}
            </Text>
          </If>
          <View class="flex shrink-0 flex-row items-center gap-1 font-mono text-[11px] text-muted-foreground">
            <PixelIcon
              name={expanded() ? "chevron-down" : "chevron-right"}
              size="xs"
              tone="muted"
            />
            <Text class="font-mono text-[11px] text-muted-foreground">
              {expanded() ? "收起" : "展开"}
            </Text>
          </View>
        </View>
        <If when={expanded()}>
          <View class="flex w-full min-w-0 flex-col gap-2 bg-secondary px-3 py-2">
            <Text class="w-full font-mono text-[13px] leading-relaxed text-foreground">
              {message()?.body ?? ""}
            </Text>
            <If when={props.onOpen !== undefined}>
              <View class="flex w-full min-w-0 flex-row items-center gap-2">
                <Button
                  label="打开会话"
                  variant="ghost"
                  size="xs"
                  icon="external-link"
                  accessibilityLabel={`打开 @${message()?.sender ?? ""} 的会话`}
                  onPress={props.onOpen}
                />
                <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">
                  仅显示与跳转，不会自动成为命令或输入内容
                </Text>
              </View>
            </If>
            <If when={props.onOpen === undefined}>
              <Text class="font-mono text-[11px] text-muted-foreground">
                不打断当前轮 · 无自动聚焦或弹窗 · 不自动变成命令或输入内容
              </Text>
            </If>
          </View>
        </If>
      </View>
    </If>
  );
}

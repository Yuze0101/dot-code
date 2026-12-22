import { signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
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
          accessibilityLabel={t(
            "components.incoming_message_row.accessibility",
            {
              sender: message()?.sender ?? "",
              body: oneLine(message()?.body ?? ""),
              state: expanded()
                ? t("components.incoming_message_row.expanded")
                : t("components.incoming_message_row.collapsed"),
            },
          )}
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
            accessibilityLabel={
              unread()
                ? t("components.incoming_message_row.unread_accessible")
                : t("components.incoming_message_row.message_accessible")
            }
          />
          <If when={unread()}>
            <Text class="shrink-0 font-mono text-[11px] font-bold text-primary">
              [i]
            </Text>
          </If>
          <Text class="shrink-0 font-mono text-[11px] font-bold text-foreground">
            {t("components.incoming_message_row.header", {
              sender: message()?.sender ?? "",
            })}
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
              {expanded()
                ? t("components.incoming_message_row.collapse")
                : t("components.incoming_message_row.expand")}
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
                  label={t("components.incoming_message_row.open_session")}
                  variant="ghost"
                  size="xs"
                  icon="external-link"
                  accessibilityLabel={t(
                    "components.incoming_message_row.open_session_accessible",
                    { sender: message()?.sender ?? "" },
                  )}
                  onPress={props.onOpen}
                />
                <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">
                  {t("components.incoming_message_row.display_note")}
                </Text>
              </View>
            </If>
            <If when={props.onOpen === undefined}>
              <Text class="font-mono text-[11px] text-muted-foreground">
                {t("components.incoming_message_row.passive_note")}
              </Text>
            </If>
          </View>
        </If>
      </View>
    </If>
  );
}

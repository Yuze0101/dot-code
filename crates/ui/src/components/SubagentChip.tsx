import { Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Badge, PixelIcon } from "nsh-glyph";
import { localizeHostMessage } from "../host-messages";
import { read, type Readable } from "./shared";

export type SubagentChipStatus = "running" | "completed" | "failed" | "stopped";

export interface SubagentChipProps {
  name: Readable<string>;
  status: Readable<SubagentChipStatus>;
  reason?: Readable<string | null>;
  readonly?: Readable<boolean>;
  collapsed?: Readable<boolean>;
  onOpen?: () => void;
}

function statusSymbol(status: SubagentChipStatus): string {
  switch (status) {
    case "running":
      return "●";
    case "completed":
      return "[OK]";
    case "failed":
      return "[!]";
    case "stopped":
      return "/";
  }
}

function statusWord(status: SubagentChipStatus): string {
  switch (status) {
    case "running":
      return t("components.subagent_chip.status.running");
    case "completed":
      return t("components.subagent_chip.status.completed");
    case "failed":
      return t("components.subagent_chip.status.failed");
    case "stopped":
      return t("components.subagent_chip.status.stopped");
  }
}

function statusTone(status: SubagentChipStatus): string {
  switch (status) {
    case "running":
      return "text-primary";
    case "completed":
      return "text-foreground";
    case "failed":
      return "text-destructive";
    case "stopped":
      return "text-muted-foreground";
  }
}

export function SubagentChip(props: SubagentChipProps) {
  const name = () => read(props.name);
  const status = () => read(props.status);
  const reason = () => read(props.reason ?? null);
  const readonly = () => read(props.readonly ?? false);
  const collapsed = () => read(props.collapsed ?? false);
  const interactive = () => !readonly() && props.onOpen !== undefined;

  return (
    <View
      testID={`subagent-chip-${name()}`}
      role={interactive() ? "button" : "group"}
      focusable={interactive()}
      accessibilityLabel={
        interactive()
          ? t("components.subagent_chip.accessibility.open", {
              name: name(),
              status: statusWord(status()),
            })
          : t("components.subagent_chip.accessibility.via", {
              name: name(),
              status: statusWord(status()),
            })
      }
      accessibilityHint={
        reason() === null ? undefined : localizeHostMessage(reason())
      }
      captureKeys="all"
      onPress={interactive() ? props.onOpen : undefined}
      onKeyDown={(event) => {
        if (
          interactive() &&
          (event.key === "Enter" || event.key === " ")
        ) {
          props.onOpen?.();
        }
      }}
      class={`inline-flex min-h-6 max-w-full shrink-0 cursor-default flex-row flex-wrap items-center gap-1.5 border border-border bg-card px-1.5 py-0.5 font-mono text-[11px] ${
        interactive()
          ? "cursor-pointer hover:border-foreground hover:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          : "opacity-80"
      }`}
    >
      <If when={!collapsed()}>
        <Text class="shrink-0 text-muted-foreground">
          {t("components.subagent_chip.via_prefix")}
        </Text>
      </If>
      <Text class="min-w-0 max-w-[180px] truncate font-bold text-foreground">
        {name()}
      </Text>
      <Text class={`shrink-0 font-bold ${statusTone(status())}`}>
        {`${statusSymbol(status())} ${statusWord(status())}`}
      </Text>
      <If when={interactive()}>
        <PixelIcon name="external-link" size="xs" tone="muted" />
      </If>
      <If when={interactive()}>
        <Text class="shrink-0 text-[11px] text-muted-foreground">
          {t("components.subagent_chip.open")}
        </Text>
      </If>
      <If when={!interactive() && !readonly() && props.onOpen === undefined}>
        <Badge
          label={t("components.subagent_chip.badge.no_link")}
          variant="outline"
        />
      </If>
      <If when={readonly()}>
        <Badge
          label={t("components.subagent_chip.badge.readonly")}
          variant="outline"
        />
      </If>
      <If when={(reason() ?? "").length > 0}>
        <Text class="min-w-0 max-w-[220px] truncate text-[11px] text-destructive">
          {localizeHostMessage(reason())}
        </Text>
      </If>
    </View>
  );
}

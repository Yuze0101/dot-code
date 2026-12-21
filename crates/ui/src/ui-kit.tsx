import type { JSX } from "nsh";
import { Text, View } from "nsh";
import { Button, Kbd, PixelIcon } from "nsh-glyph";

export function IconButton(props: {
  icon: string;
  label: string;
  onPress?: () => void;
  disabled?: boolean;
  active?: boolean;
  testID?: string;
}) {
  return (
    <Button
      label={null}
      icon={props.icon}
      variant={props.active ? "secondary" : "ghost"}
      size="icon-sm"
      accessibilityLabel={props.label}
      disabled={props.disabled}
      testID={props.testID}
      onPress={props.onPress}
    />
  );
}

export function MenuRow(props: {
  label: string;
  icon?: string | null;
  hint?: string | null;
  danger?: boolean;
  disabled?: boolean;
  selected?: boolean;
  onPress?: () => void;
}) {
  const activate = () => {
    if (!props.disabled) {
      props.onPress?.();
    }
  };
  return (
    <View
      role="button"
      focusable={!props.disabled}
      accessibilityLabel={props.label}
      onPress={activate}
      onKeyDown={(event) => {
        if (event.key === "Enter" || event.key === " ") {
          activate();
        }
      }}
      class={`flex min-h-8 w-full min-w-0 flex-row items-center gap-2 px-2.5 py-1.5 text-left ${
        props.disabled ? "opacity-50" : "cursor-pointer hover:bg-secondary"
      }`}
    >
      <If when={(props.icon ?? "").length > 0}>
        <PixelIcon name={props.icon ?? ""} size="sm" tone="muted" />
      </If>
      <Text
        class={`min-w-0 flex-1 truncate font-mono text-xs ${
          props.danger ? "text-destructive" : "text-foreground"
        }`}
      >
        {props.selected ? `✓ ${props.label}` : props.label}
      </Text>
      <If when={(props.hint ?? "").length > 0}>
        <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
          {props.hint ?? ""}
        </Text>
      </If>
    </View>
  );
}

export function MenuHeading(props: { text: string }) {
  return (
    <Text class="w-full px-2.5 pb-1 pt-2 font-mono text-[11px] font-bold text-muted-foreground">
      {props.text}
    </Text>
  );
}

export function Divider() {
  return <View class="my-1 h-px w-full shrink-0 bg-border" />;
}

export function MenuPanel(props: {
  children?: JSX.Element;
  class?: string;
}) {
  return (
    <View
      class={`flex min-w-[220px] max-w-[380px] flex-col gap-0.5 border border-border bg-popover p-1 text-popover-foreground ${
        props.class ?? ""
      }`}
    >
      {props.children}
    </View>
  );
}

export function EmptyState(props: {
  icon: string;
  title: string;
  description?: string | null;
  children?: JSX.Element;
}) {
  return (
    <View class="flex min-h-40 w-full flex-col items-center justify-center gap-2 p-6 text-center">
      <PixelIcon name={props.icon} size="lg" tone="muted" />
      <Text class="font-mono text-sm font-bold text-foreground">{props.title}</Text>
      <If when={(props.description ?? "").length > 0}>
        <Text class="max-w-[420px] font-mono text-xs leading-relaxed text-muted-foreground">
          {props.description ?? ""}
        </Text>
      </If>
      {props.children}
    </View>
  );
}

export function ShortcutHint(props: { keyLabel: string }) {
  return <Kbd label={props.keyLabel} />;
}

export function baseName(path: string): string {
  const parts = path.split(/[\\/]/).filter((part) => part.length > 0);
  return parts.length > 0 ? parts[parts.length - 1] : path;
}

export function formatTime(iso: string): string {
  if (!iso) {
    return "";
  }
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) {
    return "";
  }
  const now = new Date();
  const sameDay =
    date.getFullYear() === now.getFullYear() &&
    date.getMonth() === now.getMonth() &&
    date.getDate() === now.getDate();
  const pad = (value: number) => String(value).padStart(2, "0");
  if (sameDay) {
    return `${pad(date.getHours())}:${pad(date.getMinutes())}`;
  }
  return `${date.getMonth() + 1}/${date.getDate()}`;
}

export function formatClock(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) {
    return "";
  }
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}

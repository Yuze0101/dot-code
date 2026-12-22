import type { JSX } from "nsh";
import { platform, Text, View } from "nsh";
import { t } from "nsh/i18n";
import {
  Button,
  Kbd,
  NoticeBanner as GlyphNoticeBanner,
  PixelIcon,
  Tooltip,
  TooltipContent,
} from "nsh-glyph";

export type TooltipPlacement = "top" | "bottom" | "left" | "right";
export type TooltipAlign = "start" | "center" | "end";

export function WithTooltip(props: {
  label: string;
  placement?: TooltipPlacement;
  align?: TooltipAlign;
  children: JSX.Element;
}) {
  if (platform.idiom === "terminal") {
    return props.children;
  }
  return (
    <Tooltip
      placement={props.placement ?? "top"}
      align={props.align ?? "center"}
      trigger={props.children}
    >
      <TooltipContent text={props.label} />
    </Tooltip>
  );
}

export interface NoticeBannerAction {
  id: string;
  label: string;
  primary?: boolean;
}

export interface NoticeBannerProps {
  tone?: "info" | "success" | "warning" | "danger";
  title: string;
  body?: string;
  dismissible?: boolean;
  onDismiss?: () => void;
  actions?: NoticeBannerAction[];
  onAction?: (event: { id: string }) => void;
}

const NOTICE_TONES = {
  info: { symbol: "[i]", border: "border-l-foreground", ink: "text-foreground" },
  success: { symbol: "[OK]", border: "border-l-primary", ink: "text-accent-foreground" },
  warning: { symbol: "[~]", border: "border-l-primary", ink: "text-accent-foreground" },
  danger: { symbol: "[!]", border: "border-l-destructive", ink: "text-destructive" },
} as const;

export function NoticeBanner(props: NoticeBannerProps) {
  if (platform.idiom === "terminal") {
    return (
      <GlyphNoticeBanner
        tone={props.tone ?? "info"}
        title={props.title}
        body={props.body ?? ""}
        dismissible={props.dismissible ?? false}
        onDismiss={props.onDismiss}
        actions={props.actions ?? []}
        onAction={props.onAction}
      />
    );
  }
  const tone = NOTICE_TONES[props.tone ?? "info"];
  const actions = props.actions ?? [];
  return (
    <View
      role="status"
      class={`flex w-full min-w-0 flex-row items-start gap-3 border-l-2 bg-card px-3 py-2.5 font-mono text-foreground ${tone.border}`}
    >
      <Text class={`mt-0.5 shrink-0 font-mono text-[13px] font-bold ${tone.ink}`}>
        {tone.symbol}
      </Text>
      <View class="flex min-w-0 flex-1 flex-col gap-1">
        <Text class="font-mono text-[13px] font-bold text-foreground">{props.title}</Text>
        <If when={(props.body ?? "").length > 0}>
          <Text class="font-mono text-[13px] leading-relaxed text-muted-foreground">
            {props.body ?? ""}
          </Text>
        </If>
      </View>
      <If when={actions.length > 0}>
        <View class="ml-auto flex shrink-0 flex-row flex-wrap items-center gap-2">
          {actions.map((action) => (
            <Button
              label={action.label}
              variant={action.primary ? "default" : "outline"}
              size="xs"
              onPress={() => props.onAction?.({ id: action.id })}
            />
          ))}
        </View>
      </If>
      <If when={props.dismissible === true}>
        <WithTooltip label={t("ui_kit.notice_banner.dismiss")}>
          <Button
            label="×"
            variant="ghost"
            size="xs"
            accessibilityLabel={t("ui_kit.notice_banner.dismiss")}
            onPress={props.onDismiss}
          />
        </WithTooltip>
      </If>
    </View>
  );
}

export function IconButton(props: {
  icon: string;
  label: string;
  terminalGlyph?: string;
  glyph?: string;
  onPress?: () => void;
  disabled?: boolean;
  active?: boolean;
  compact?: boolean;
  testID?: string;
  tooltipPlacement?: TooltipPlacement;
  tooltipAlign?: TooltipAlign;
}) {
  const button = (
    <Button
      label={
        (platform.idiom === "terminal" ? props.terminalGlyph : props.glyph) ??
        null
      }
      icon={platform.idiom === "terminal" || props.glyph ? undefined : props.icon}
      variant={props.active ? "secondary" : "ghost"}
      size={
        platform.idiom === "terminal"
          ? "xs"
          : props.compact
            ? "icon-xs"
            : "icon-sm"
      }
      accessibilityLabel={props.label}
      disabled={props.disabled}
      testID={props.testID}
      onPress={props.onPress}
    />
  );
  return (
    <WithTooltip
      label={props.label}
      placement={props.tooltipPlacement}
      align={props.tooltipAlign}
    >
      {button}
    </WithTooltip>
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
      class={`flex min-h-8 w-full min-w-0 flex-row items-center gap-2 px-2.5 py-1.5 text-left focus-visible:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary ${
        props.disabled ? "opacity-60" : "cursor-pointer hover:bg-secondary"
      }`}
    >
      <If when={(props.icon ?? "").length > 0}>
        <PixelIcon name={props.icon ?? ""} size="sm" tone="muted" />
      </If>
      <Text
        class={`min-w-0 flex-1 truncate font-mono text-[13px] ${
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
      class={`flex min-w-[220px] max-w-[380px] flex-col gap-0.5 p-1 text-popover-foreground ${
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
        <Text class="max-w-[420px] font-mono text-[13px] leading-relaxed text-muted-foreground">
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

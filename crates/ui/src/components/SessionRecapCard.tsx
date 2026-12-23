import { signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import {
  Badge,
  Button,
  Kbd,
  ShimmerLabel,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

export type SessionRecapState = "generating" | "ready" | "read";

export interface SessionRecapView {
  eligible: boolean;
  state: SessionRecapState;
  agoLabel: string;
  summary: string;
  detail?: string | null;
  notificationWake?: boolean;
  regenerating?: boolean;
}

export interface SessionRecapCardProps {
  recap: Readable<SessionRecapView>;
  expanded?: Readable<boolean | null>;
  onToggle?: (expanded: boolean) => void;
  onRegenerate?: () => void;
  onMarkRead?: () => void;
}

export function SessionRecapCard(props: SessionRecapCardProps) {
  const recap = () => read(props.recap);
  const ownOpen = signal(false);
  const expanded = () => read(props.expanded ?? null) ?? ownOpen();
  const busy = () =>
    recap().state === "generating" || recap().regenerating === true;
  const toggle = () => {
    const next = !expanded();
    ownOpen.set(next);
    props.onToggle?.(next);
  };
  const regenerate = () => {
    if (busy() || props.onRegenerate === undefined) {
      return;
    }
    props.onRegenerate();
  };

  return (
    <View testID="session-recap-card" class="w-full min-w-0">
      <If when={recap().eligible}>
        <View class="flex w-full min-w-0 flex-col border-t border-border bg-card">
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 px-3 py-2">
            <View
              role="button"
              focusable
              accessibilityLabel={
                expanded()
                  ? t("components.session_recap_card.collapse_accessibility")
                  : t("components.session_recap_card.expand_accessibility")
              }
              accessibilityState={{ expanded: expanded() }}
              captureKeys="all"
              onPress={toggle}
              onKeyDown={(event) => {
                if (event.key === "Enter" || event.key === " ") {
                  toggle();
                }
              }}
              class="flex min-h-7 min-w-0 flex-1 cursor-pointer flex-row items-center gap-2 hover:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
            >
              <Text class="shrink-0 font-mono text-meta text-muted-foreground">
                {expanded() ? "▾" : "▸"}
              </Text>
              <Text class="shrink-0 font-mono text-meta font-bold text-foreground">
                {t("components.session_recap_card.while_away")}
              </Text>
              <Text class="shrink-0 font-mono text-meta text-muted-foreground">
                {`· ${recap().agoLabel}`}
              </Text>
              <If when={recap().notificationWake === true && !expanded()}>
                <Badge
                  label={t("components.session_recap_card.notification_wake_badge")}
                  variant="outline"
                />
              </If>
            </View>
            <If when={recap().state === "read"}>
              <Badge
                label={t("components.session_recap_card.read_badge")}
                variant="outline"
              />
            </If>
            <View
              role="button"
              focusable={!busy() && props.onRegenerate !== undefined}
              accessibilityLabel={t(
                "components.session_recap_card.regenerate_accessibility",
              )}
              captureKeys="all"
              onPress={regenerate}
              onKeyDown={(event) => {
                if (event.key === "Enter" || event.key === " ") {
                  regenerate();
                }
              }}
              class={`flex min-h-7 shrink-0 flex-row items-center gap-1 px-1 ${
                busy() || props.onRegenerate === undefined
                  ? "opacity-60"
                  : "cursor-pointer hover:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
              }`}
            >
              <Kbd label="/recap" />
              <Text class="font-mono text-meta text-muted-foreground">
                {t("components.session_recap_card.regenerate")}
              </Text>
            </View>
          </View>

          <If when={recap().state === "generating"}>
            <View class="flex w-full min-w-0 flex-row items-center gap-2 border-t border-border px-3 py-2">
              <ShimmerLabel
                label={t("components.session_recap_card.generating_label")}
                state="running"
                count={
                  recap().regenerating
                    ? t("components.session_recap_card.count_manual")
                    : t("components.session_recap_card.count_auto")
                }
              />
            </View>
          </If>

          <If when={recap().state !== "generating" && expanded()}>
            <View
              testID="session-recap-body"
              class="flex w-full min-w-0 flex-col gap-2 border-t border-border px-3 py-2"
            >
              <Text class="font-mono text-body leading-relaxed text-foreground">
                {recap().summary}
              </Text>
              <If when={(recap().detail ?? "").length > 0}>
                <Text class="font-mono text-body leading-relaxed text-muted-foreground">
                  {recap().detail ?? ""}
                </Text>
              </If>
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                <If when={recap().state !== "read" && props.onMarkRead !== undefined}>
                  <Button
                    label={t("components.session_recap_card.mark_read")}
                    icon="check"
                    variant="outline"
                    size="xs"
                    accessibilityLabel={t(
                      "components.session_recap_card.mark_read_accessibility",
                    )}
                    onPress={props.onMarkRead}
                  />
                </If>
                <If when={props.onMarkRead === undefined && recap().state !== "read"}>
                  <Text class="font-mono text-meta text-muted-foreground">
                    {t("components.session_recap_card.mark_read_unavailable")}
                  </Text>
                </If>
                <View class="flex-1" />
                <Text class="font-mono text-meta text-muted-foreground">
                  {t("components.session_recap_card.eligibility_note")}
                </Text>
              </View>
            </View>
          </If>
        </View>
      </If>
    </View>
  );
}

import { signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Badge, Button, Textarea } from "nsh-glyph";
import { formatClock, read, type Readable } from "./shared";

export type PlanHandoffState =
  | "awaiting"
  | "editing"
  | "started"
  | "cancelled";

export interface PlanHandoffProps {
  state: Readable<PlanHandoffState>;
  prompt?: Readable<string | null>;
  startedAt?: Readable<string | null>;
  planTitle?: Readable<string | null>;
  draft?: Readable<string | null>;
  onDraftChange?: (value: string) => void;
  onStart?: () => void;
  onEdit?: (note: string) => void;
  onThinkAgain?: () => void;
  onCancelEdit?: () => void;
}

export function PlanHandoff(props: PlanHandoffProps) {
  const editing = signal(false);
  const note = signal(read(props.draft ?? "") ?? "");
  const state = () => {
    const current = read(props.state);
    return current === "awaiting" && editing() ? "editing" : current;
  };
  const prompt = () =>
    read(props.prompt ?? null) ?? t("components.plan_handoff.prompt.default");
  const startedAt = () => read(props.startedAt ?? null);
  const planTitle = () => read(props.planTitle ?? null);

  const setNote = (value: string) => {
    note.set(value);
    props.onDraftChange?.(value);
  };

  const sendNote = () => {
    const value = note().trim();
    if (!value) {
      return;
    }
    props.onEdit?.(value);
    editing.set(false);
  };

  return (
    <View testID="plan-handoff" class="flex w-full min-w-0 flex-col">
      <If when={state() === "started"}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 border-l-primary bg-card px-3 py-2">
          <Badge label={t("components.plan_handoff.started.badge")} variant="accent" />
          <Text class="min-w-0 flex-1 truncate font-mono text-meta text-muted-foreground">
            {t("components.plan_handoff.started.detail", {
              title:
                planTitle() ??
                t("components.plan_handoff.started.default_title"),
              time: formatClock(startedAt()),
            })}
          </Text>
        </View>
      </If>

      <If when={state() === "cancelled"}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 border-l-border bg-card px-3 py-2">
          <Badge label={t("components.plan_handoff.cancelled.badge")} variant="outline" />
          <Text class="min-w-0 flex-1 truncate font-mono text-meta text-muted-foreground">
            {t("components.plan_handoff.cancelled.detail")}
          </Text>
        </View>
      </If>

      <If when={state() === "awaiting"}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 border-l-primary bg-card px-3 py-2">
          <View class="flex min-w-0 flex-1 flex-col gap-1">
            <Text class="font-mono text-body font-semibold text-foreground">
              {prompt()}
            </Text>
            <Text class="truncate font-mono text-meta text-muted-foreground">
              {planTitle() ?? t("components.plan_handoff.review_ready")}
            </Text>
          </View>
          <View class="flex shrink-0 flex-row flex-wrap items-center gap-2">
            <Button
              label={t("components.plan_handoff.action.start")}
              size="sm"
              icon="play"
              accessibilityLabel={t(
                "components.plan_handoff.action.start_accessibility",
              )}
              onPress={props.onStart}
            />
            <If when={props.onEdit !== undefined || props.onDraftChange !== undefined}>
              <Button
                label={t("components.plan_handoff.action.modify")}
                variant="outline"
                size="sm"
                icon="pencil"
                accessibilityLabel={t(
                  "components.plan_handoff.action.modify_accessibility",
                )}
                onPress={() => editing.set(true)}
              />
            </If>
            <If when={props.onThinkAgain !== undefined}>
              <Button
                label={t("components.plan_handoff.action.think_again")}
                icon="refresh"
                variant="ghost"
                size="sm"
                accessibilityLabel={t(
                  "components.plan_handoff.action.think_again_accessibility",
                )}
                onPress={props.onThinkAgain}
              />
            </If>
          </View>
        </View>
      </If>

      <If when={state() === "editing"}>
        <View class="flex w-full min-w-0 flex-col gap-2 border-l-2 border-l-primary bg-card px-3 py-2">
          <Text class="font-mono text-meta font-bold text-accent-foreground">
            {t("components.plan_handoff.editing.title")}
          </Text>
          <Textarea
            testID="plan-handoff-note"
            value={note()}
            placeholder={t("components.plan_handoff.editing.placeholder")}
            accessibilityLabel={t("components.plan_handoff.editing.accessibility")}
            submitBehavior="submit"
            class="w-full min-h-16"
            onChange={(event) => setNote(event.value)}
            onSubmit={() => sendNote()}
          />
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center justify-end gap-2">
            <Button
              label={t("components.plan_handoff.editing.back")}
              icon="arrow-left"
              variant="ghost"
              size="xs"
              accessibilityLabel={t(
                "components.plan_handoff.editing.back_accessibility",
              )}
              onPress={() => {
                editing.set(false);
                props.onCancelEdit?.();
              }}
            />
            <Button
              label={t("components.plan_handoff.editing.add_note")}
              icon="plus"
              size="xs"
              disabled={note().trim().length === 0}
              accessibilityLabel={t(
                "components.plan_handoff.editing.add_note_accessibility",
              )}
              onPress={sendNote}
            />
          </View>
        </View>
      </If>
    </View>
  );
}

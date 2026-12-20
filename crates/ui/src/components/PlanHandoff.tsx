import { signal, Text, View } from "nsh";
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
    read(props.prompt ?? null) ?? "Ready to start coding?";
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
          <Badge label="[OK] ACT" variant="accent" />
          <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">
            {`Plan started · ${planTitle() ?? "Plan"} · ${formatClock(startedAt())}`}
          </Text>
        </View>
      </If>

      <If when={state() === "cancelled"}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 border-l-border bg-card px-3 py-2">
          <Badge label="[~] PLAN KEPT" variant="outline" />
          <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">
            Stayed in Plan mode; the draft was preserved.
          </Text>
        </View>
      </If>

      <If when={state() === "awaiting"}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 border-l-primary bg-card px-3 py-2">
          <View class="flex min-w-0 flex-1 flex-col gap-0.5">
            <Text class="font-sans text-sm font-semibold text-foreground">
              {prompt()}
            </Text>
            <Text class="truncate font-mono text-[11px] text-muted-foreground">
              {planTitle() ?? "The plan is ready for review."}
            </Text>
          </View>
          <View class="flex shrink-0 flex-row flex-wrap items-center gap-2">
            <Button
              label="START CODING"
              size="sm"
              icon="play"
              accessibilityLabel="Start coding from the plan"
              onPress={props.onStart}
            />
            <If when={props.onEdit !== undefined || props.onDraftChange !== undefined}>
              <Button
                label="MODIFY PLAN"
                variant="outline"
                size="sm"
                icon="pencil"
                accessibilityLabel="Modify the plan"
                onPress={() => editing.set(true)}
              />
            </If>
            <If when={props.onThinkAgain !== undefined}>
              <Button
                label="THINK AGAIN"
                variant="ghost"
                size="sm"
                accessibilityLabel="Think again about the plan"
                onPress={props.onThinkAgain}
              />
            </If>
          </View>
        </View>
      </If>

      <If when={state() === "editing"}>
        <View class="flex w-full min-w-0 flex-col gap-2 border-l-2 border-l-primary bg-card px-3 py-2">
          <Text class="font-mono text-[11px] font-bold text-primary">
            :: WHAT SHOULD CHANGE?
          </Text>
          <Textarea
            testID="plan-handoff-note"
            value={note()}
            placeholder="Describe the changes to the plan..."
            accessibilityLabel="Plan revision note"
            submitBehavior="submit"
            class="w-full min-h-16"
            onChange={(event) => setNote(event.value)}
            onSubmit={() => sendNote()}
          />
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center justify-end gap-2">
            <Button
              label="BACK"
              variant="ghost"
              size="xs"
              accessibilityLabel="Cancel plan edit"
              onPress={() => {
                editing.set(false);
                props.onCancelEdit?.();
              }}
            />
            <Button
              label="ADD NOTE TO COMPOSER"
              size="xs"
              disabled={note().trim().length === 0}
              accessibilityLabel="Add plan revision note to composer"
              onPress={sendNote}
            />
          </View>
        </View>
      </If>
    </View>
  );
}

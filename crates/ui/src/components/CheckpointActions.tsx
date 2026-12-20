import { signal, Text, View } from "nsh";
import { DecisionCard, NoticeBanner } from "nsh-glyph";
import { formatClock, read, type Readable } from "./shared";

export type CheckpointActionState =
  | "pending"
  | "kept"
  | "discarded"
  | "editing"
  | "expired";

export interface CheckpointActionView {
  id: string;
  turn: number;
  fileCount: number;
  createdAt?: string | null;
  files?: { path: string; added: number; removed: number }[];
}

export interface CheckpointActionsProps {
  checkpoint: Readable<CheckpointActionView>;
  state?: Readable<CheckpointActionState>;
  submitting?: Readable<boolean>;
  onKeep?: () => void;
  onDiscard?: () => void;
  onRevise?: (note: string) => void;
  onCancel?: () => void;
}

export function CheckpointActions(props: CheckpointActionsProps) {
  const requested = () => read(props.state ?? "pending");
  const checkpoint = () => read(props.checkpoint);
  const submitting = () => read(props.submitting ?? false);
  const localState = signal<CheckpointActionState | null>(null);
  const editing = signal(false);
  const state = () => {
    const local = localState();
    if (local !== null) {
      return local;
    }
    const current = requested();
    if (current === "pending" && editing()) {
      return "editing";
    }
    return current;
  };
  const remember = (next: CheckpointActionState) => {
    if (props.state === undefined) {
      localState.set(next);
    }
  };

  const preview = () => {
    const files = checkpoint().files ?? [];
    if (files.length === 0) {
      return `${checkpoint().fileCount} file${checkpoint().fileCount === 1 ? "" : "s"} saved for this turn`;
    }
    return files
      .slice(0, 3)
      .map((file) => `${file.path} +${file.added} −${file.removed}`)
      .join("\n");
  };

  return (
    <View testID="checkpoint-actions" class="flex w-full min-w-0 flex-col gap-1">
      <If when={state() === "kept"}>
        <View class="flex w-full min-w-0 flex-row items-center gap-2 border-l-2 border-l-primary bg-card px-3 py-2">
          <Text class="font-mono text-[11px] font-bold text-primary">[OK]</Text>
          <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-foreground">
            {`Kept checkpoint · turn ${checkpoint().turn} · ${checkpoint().fileCount} file${
              checkpoint().fileCount === 1 ? "" : "s"
            }`}
          </Text>
          <Text class="font-mono text-[11px] text-muted-foreground">
            {formatClock(checkpoint().createdAt)}
          </Text>
        </View>
      </If>

      <If when={state() === "discarded"}>
        <View class="flex w-full min-w-0 flex-row items-center gap-2 border-l-2 border-l-destructive bg-card px-3 py-2">
          <Text class="font-mono text-[11px] font-bold text-destructive">[~]</Text>
          <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-foreground">
            {`Discarded checkpoint · turn ${checkpoint().turn}`}
          </Text>
        </View>
      </If>

      <If when={state() === "pending" || state() === "expired"}>
        <If when={state() === "expired"}>
          <NoticeBanner
            tone="warning"
            title="CHECKPOINT STILL PENDING"
            body="The decision window closed, but the checkpoint remains on disk until you answer."
          />
        </If>
        <DecisionCard
          testID="checkpoint-decision"
          tone="caution"
          title={`Checkpoint saved · ${checkpoint().fileCount} file${
            checkpoint().fileCount === 1 ? "" : "s"
          }`}
          toneLabel={`[~] TURN ${checkpoint().turn} · ${formatClock(checkpoint().createdAt)}`}
          status={submitting() ? "submitting" : "pending"}
          body="Keep the changes, discard them, or send the checkpoint back for another pass."
          preview={preview()}
          options={[
            { id: "keep", label: "Keep", kind: "primary", safe: true },
            { id: "discard", label: "Discard", kind: "destructive" },
            { id: "revise", label: "Revise...", kind: "outline" },
          ]}
          defaultSelected="keep"
          showNote={false}
          accessibilityLabel={`Checkpoint for turn ${checkpoint().turn}`}
          onDecide={(event) => {
            if (event.option === "keep") {
              remember("kept");
              props.onKeep?.();
            } else if (event.option === "discard") {
              remember("discarded");
              props.onDiscard?.();
            } else if (event.option === "revise") {
              editing.set(true);
            }
          }}
          onCancel={props.onCancel}
        />
      </If>

      <If when={state() === "editing"}>
        <DecisionCard
          testID="checkpoint-revise"
          tone="neutral"
          title="Send the checkpoint back?"
          toneLabel="[i] NEXT PASS"
          status={submitting() ? "submitting" : "pending"}
          body="The note is added to the composer, not sent automatically. The checkpoint stays intact."
          preview={preview()}
          options={[
            { id: "send", label: "Add note to composer", kind: "primary", safe: true },
            { id: "back", label: "Back", kind: "ghost" },
          ]}
          defaultSelected="send"
          showNote={true}
          noteLabel="What should change?"
          notePlaceholder="Describe the next pass"
          accessibilityLabel="Checkpoint revision note"
          onDecide={(event) => {
            if (event.option === "send") {
              editing.set(false);
              props.onRevise?.(event.note ?? "");
            } else {
              editing.set(false);
            }
          }}
          onCancel={() => editing.set(false)}
        />
      </If>
    </View>
  );
}

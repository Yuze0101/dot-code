import { signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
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
      return checkpoint().fileCount === 1
        ? t("components.checkpoint_actions.preview.saved_one")
        : t("components.checkpoint_actions.preview.saved_many", {
            count: checkpoint().fileCount,
          });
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
          <Text class="font-mono text-meta font-bold text-accent-foreground">[OK]</Text>
          <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
            {checkpoint().fileCount === 1
              ? t("components.checkpoint_actions.kept.one", {
                  turn: checkpoint().turn,
                })
              : t("components.checkpoint_actions.kept.many", {
                  turn: checkpoint().turn,
                  count: checkpoint().fileCount,
                })}
          </Text>
          <Text class="font-mono text-meta text-muted-foreground">
            {formatClock(checkpoint().createdAt)}
          </Text>
        </View>
      </If>

      <If when={state() === "discarded"}>
        <View class="flex w-full min-w-0 flex-row items-center gap-2 border-l-2 border-l-destructive bg-card px-3 py-2">
          <Text class="font-mono text-meta font-bold text-destructive">[~]</Text>
          <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
            {t("components.checkpoint_actions.discarded", {
              turn: checkpoint().turn,
            })}
          </Text>
        </View>
      </If>

      <If when={state() === "pending" || state() === "expired"}>
        <If when={state() === "expired"}>
          <NoticeBanner
            tone="warning"
            title={t("components.checkpoint_actions.expired.title")}
            body={t("components.checkpoint_actions.expired.body")}
          />
        </If>
        <DecisionCard
          testID="checkpoint-decision"
          tone="caution"
          title={
            checkpoint().fileCount === 1
              ? t("components.checkpoint_actions.pending.title_one")
              : t("components.checkpoint_actions.pending.title_many", {
                  count: checkpoint().fileCount,
                })
          }
          toneLabel={t("components.checkpoint_actions.pending.tone_label", {
            turn: checkpoint().turn,
            time: formatClock(checkpoint().createdAt),
          })}
          status={submitting() ? "submitting" : "pending"}
          body={t("components.checkpoint_actions.pending.body")}
          preview={preview()}
          options={[
            {
              id: "keep",
              label: t("components.checkpoint_actions.pending.option.keep"),
              kind: "primary",
              safe: true,
            },
            {
              id: "discard",
              label: t("components.checkpoint_actions.pending.option.discard"),
              kind: "destructive",
            },
            {
              id: "revise",
              label: t("components.checkpoint_actions.pending.option.revise"),
              kind: "outline",
            },
          ]}
          defaultSelected="keep"
          showNote={false}
          accessibilityLabel={t(
            "components.checkpoint_actions.pending.accessibility",
            { turn: checkpoint().turn },
          )}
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
          title={t("components.checkpoint_actions.editing.title")}
          toneLabel={t("components.checkpoint_actions.editing.tone_label")}
          status={submitting() ? "submitting" : "pending"}
          body={t("components.checkpoint_actions.editing.body")}
          preview={preview()}
          options={[
            {
              id: "send",
              label: t("components.checkpoint_actions.editing.option.send"),
              kind: "primary",
              safe: true,
            },
            {
              id: "back",
              label: t("components.checkpoint_actions.editing.option.back"),
              kind: "ghost",
            },
          ]}
          defaultSelected="send"
          showNote={true}
          noteLabel={t("components.checkpoint_actions.editing.note_label")}
          notePlaceholder={t(
            "components.checkpoint_actions.editing.note_placeholder",
          )}
          accessibilityLabel={t(
            "components.checkpoint_actions.editing.accessibility",
          )}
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

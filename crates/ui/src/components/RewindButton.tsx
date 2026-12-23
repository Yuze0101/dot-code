import { cleanup, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import {
  AlertDialog,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  Button,
  DialogBody,
  NoticeBanner,
} from "nsh-glyph";
import { UndoPreviewDialog, type UndoPreviewView } from "./UndoPreviewDialog";
import { read, type Readable } from "./shared";

export interface RewindButtonProps {
  messageText: Readable<string>;
  canRewind?: Readable<boolean>;
  reason?: Readable<string | null>;
  readonly?: Readable<boolean>;
  open?: Readable<boolean>;
  preview?: Readable<UndoPreviewView | null>;
  loading?: Readable<boolean>;
  error?: Readable<string | null>;
  confirming?: Readable<boolean>;
  previewAvailable?: Readable<boolean>;
  onOpenPreview?: () => void;
  onOpenChange?: (open: boolean) => void;
  onConfirmRestore?: (
    preview: UndoPreviewView | null,
    overwriteConfirmed: boolean,
  ) => void;
  onCancelTurn?: () => void;
  onReturnToComposer?: (text: string) => void;
}

function previewMessageText(value: string): string {
  const collapsed = value.replace(/\s+/g, " ").trim();
  return collapsed.length > 64 ? `${collapsed.slice(0, 63)}…` : collapsed;
}

export function RewindButton(props: RewindButtonProps) {
  const messageText = () => read(props.messageText);
  const readonly = () => read(props.readonly ?? false);
  const canRewind = () => read(props.canRewind ?? true);
  const previewAvailable = () => read(props.previewAvailable ?? true);
  const ownOpen = signal(false);
  const open = () =>
    props.open !== undefined ? read(props.open) : ownOpen();
  const disabled = () => readonly() || !canRewind();
  const disabledReason = () =>
    read(props.reason ?? null) ??
    (readonly()
      ? t("components.rewind_button.readonly_reason")
      : !canRewind()
        ? t("components.rewind_button.before_first_turn_reason")
        : null);
  const setOpen = (next: boolean) => {
    if (props.open === undefined) {
      ownOpen.set(next);
    }
    props.onOpenChange?.(next);
  };
  const openPreview = () => {
    if (disabled()) {
      return;
    }
    if (props.onOpenPreview !== undefined) {
      props.onOpenPreview();
      if (props.open === undefined) {
        ownOpen.set(true);
      }
      return;
    }
    setOpen(true);
  };
  const finishRestore = (preview: UndoPreviewView | null, overwrite: boolean) => {
    props.onConfirmRestore?.(preview, overwrite);
    props.onReturnToComposer?.(messageText());
    setOpen(false);
  };

  return (
    <View testID="rewind-button" class="flex w-full min-w-0 flex-col gap-1">
      <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
        <Text class="min-w-0 flex-1 truncate font-mono text-meta text-muted-foreground">
          {t("components.rewind_button.you_prefix", {
            text: previewMessageText(messageText()),
          })}
        </Text>
        <Button
          label={t("components.rewind_button.rewind_button")}
          variant="outline"
          size="xs"
          icon="undo"
          disabled={disabled()}
          accessibilityLabel={t("components.rewind_button.rewind_accessibility", {
            text: previewMessageText(messageText()),
          })}
          accessibilityHint={disabledReason() ?? undefined}
          onPress={openPreview}
        />
      </View>
      <If when={disabled()}>
        <Text class="font-mono text-meta text-muted-foreground">
          {t("components.rewind_button.unavailable_note", {
            reason:
              disabledReason() ??
              t("components.rewind_button.unavailable_default_reason"),
          })}
        </Text>
      </If>
      <If when={!disabled() && props.onOpenPreview === undefined && props.open === undefined}>
        <Text class="font-mono text-meta text-muted-foreground">
          {t("components.rewind_button.local_preview_hint")}
        </Text>
      </If>

      <If when={open() && previewAvailable()}>
        <UndoPreviewDialog
          open={open}
          preview={props.preview ?? null}
          loading={props.loading ?? false}
          error={props.error ?? null}
          confirming={props.confirming ?? false}
          cancelTurnLabel={t("components.rewind_button.cancel_turn")}
          onCancelTurn={
            props.onCancelTurn
              ? () => {
                  props.onCancelTurn?.();
                  setOpen(false);
                }
              : undefined
          }
          onOpenChange={setOpen}
          onConfirm={(preview, overwrite) => finishRestore(preview, overwrite)}
        />
      </If>

      <If when={open() && !previewAvailable()}>
        <AlertDialog open={open()} onOpenChange={(event) => setOpen(event.open)}>
          <AlertDialogContent class="max-w-reading">
            <AlertDialogHeader>
              <AlertDialogTitle
                text={t("components.rewind_button.confirm_title")}
              />
              <AlertDialogDescription
                text={t("components.rewind_button.confirm_description")}
              />
            </AlertDialogHeader>
            <DialogBody
              size="sm"
              accessibilityLabel={t(
                "components.rewind_button.whole_step_description_accessibility",
              )}
            >
              <View class="flex w-full min-w-0 flex-col gap-2">
                <NoticeBanner
                  tone="warning"
                  title={t("components.rewind_button.whole_step_only_title")}
                  body={t("components.rewind_button.whole_step_only_body")}
                />
                <Text class="font-mono text-meta text-muted-foreground">
                  {t("components.rewind_button.you_prefix", {
                    text: previewMessageText(messageText()),
                  })}
                </Text>
              </View>
            </DialogBody>
            <AlertDialogFooter>
              <If when={props.onCancelTurn !== undefined}>
                <Button
                  label={t("components.rewind_button.cancel_turn")}
                  icon="close"
                  variant="outline"
                  size="sm"
                  accessibilityLabel={t("components.rewind_button.cancel_turn")}
                  onPress={() => {
                    props.onCancelTurn?.();
                    setOpen(false);
                  }}
                />
              </If>
              <Button
                label={t("components.rewind_button.cancel")}
                icon="close"
                variant="ghost"
                size="sm"
                accessibilityLabel={t(
                  "components.rewind_button.cancel_rewind_accessibility",
                )}
                onPress={() => setOpen(false)}
              />
              <Button
                label={t("components.rewind_button.confirm_whole_step")}
                icon="undo"
                variant="destructive"
                size="sm"
                accessibilityLabel={t(
                  "components.rewind_button.confirm_whole_step",
                )}
                onPress={() => finishRestore(null, false)}
              />
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>
      </If>
    </View>
  );
}

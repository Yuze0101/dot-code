import { cleanup, signal, Text, View } from "nsh";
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
      ? "只读会话不可回退"
      : !canRewind()
        ? "首轮之前不可回退"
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
        <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">
          {`YOU：${previewMessageText(messageText())}`}
        </Text>
        <Button
          label="回到这里"
          variant="outline"
          size="xs"
          icon="undo"
          disabled={disabled()}
          accessibilityLabel={`回到这条消息：${previewMessageText(messageText())}`}
          accessibilityHint={disabledReason() ?? undefined}
          onPress={openPreview}
        />
      </View>
      <If when={disabled()}>
        <Text class="font-mono text-[11px] text-muted-foreground">
          {`回退不可用 · ${disabledReason() ?? "当前不可回退"}`}
        </Text>
      </If>
      <If when={!disabled() && props.onOpenPreview === undefined && props.open === undefined}>
        <Text class="font-mono text-[11px] text-muted-foreground">
          预览由组件内本地状态驱动；宿主确认后会把原消息放回输入框。
        </Text>
      </If>

      <If when={open() && previewAvailable()}>
        <UndoPreviewDialog
          open={open}
          preview={props.preview ?? null}
          loading={props.loading ?? false}
          error={props.error ?? null}
          confirming={props.confirming ?? false}
          cancelTurnLabel="只取消这一轮"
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
          <AlertDialogContent class="max-w-[560px]">
            <AlertDialogHeader>
              <AlertDialogTitle text="回到这条消息？" />
              <AlertDialogDescription text="当前宿主不提供逐文件回退预览，将按整步撤销处理。" />
            </AlertDialogHeader>
            <DialogBody size="sm" accessibilityLabel="整步回退说明">
              <View class="flex w-full min-w-0 flex-col gap-2">
                <NoticeBanner
                  tone="warning"
                  title="仅整步回退"
                  body="此轮及之后的所有改动会一起撤销；确认后原消息回到输入框，可再次改写。"
                />
                <Text class="font-mono text-[11px] text-muted-foreground">
                  {`YOU：${previewMessageText(messageText())}`}
                </Text>
              </View>
            </DialogBody>
            <AlertDialogFooter>
              <If when={props.onCancelTurn !== undefined}>
                <Button
                  label="只取消这一轮"
                  variant="outline"
                  size="sm"
                  accessibilityLabel="只取消这一轮"
                  onPress={() => {
                    props.onCancelTurn?.();
                    setOpen(false);
                  }}
                />
              </If>
              <Button
                label="取消"
                variant="ghost"
                size="sm"
                accessibilityLabel="取消回退"
                onPress={() => setOpen(false)}
              />
              <Button
                label="确认整步回退"
                variant="destructive"
                size="sm"
                accessibilityLabel="确认整步回退"
                onPress={() => finishRestore(null, false)}
              />
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>
      </If>
    </View>
  );
}

import { effect, signal, Text, View } from "nsh";
import {
  AlertDialog,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  Badge,
  Button,
  DialogBody,
  NoticeBanner,
  Spinner,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

export type UndoFileStatus = "restore" | "delete" | "preserve" | "overwrite";

export interface UndoPreviewFile {
  path: string;
  status: UndoFileStatus;
  added?: number;
  removed?: number;
  binary?: boolean;
  detail?: string;
}

export interface UndoPreviewView {
  sessionId: string;
  step: number;
  title?: string;
  targetLabel?: string;
  files: UndoPreviewFile[];
  canRevert: boolean;
  overwriteCount: number;
  reason?: string | null;
}

export interface UndoPreviewDialogProps {
  open: Readable<boolean>;
  preview: Readable<UndoPreviewView | null>;
  loading?: Readable<boolean>;
  error?: Readable<string | null>;
  confirming?: Readable<boolean>;
  cancelTurnLabel?: string | null;
  onCancelTurn?: () => void;
  onOpenChange: (open: boolean) => void;
  onConfirm: (preview: UndoPreviewView, overwriteConfirmed: boolean) => void;
}

function statusLabel(status: UndoFileStatus): string {
  switch (status) {
    case "restore":
      return "[RESTORE]";
    case "delete":
      return "[DELETE]";
    case "preserve":
      return "[KEEP]";
    case "overwrite":
      return "[OVERWRITE!]";
  }
}

function statusClass(status: UndoFileStatus): string {
  switch (status) {
    case "overwrite":
      return "text-destructive";
    case "delete":
      return "text-destructive";
    case "preserve":
      return "text-muted-foreground";
    case "restore":
      return "text-primary";
  }
}

export function UndoPreviewDialog(props: UndoPreviewDialogProps) {
  const open = () => read(props.open);
  const preview = () => read(props.preview);
  const loading = () => read(props.loading ?? false);
  const error = () => read(props.error ?? null);
  const confirming = () => read(props.confirming ?? false);
  const overwriteArmed = signal(false);

  let lastKey = "";
  effect(() => {
    const key = `${open()}:${preview()?.sessionId ?? ""}:${
      preview()?.targetLabel ?? preview()?.step ?? 0
    }`;
    if (key !== lastKey) {
      lastKey = key;
      overwriteArmed.set(false);
    }
  });
  const dialogTitle = () =>
    preview()?.title ??
    (preview() ? `Undo step ${preview()!.step}?` : "Undo recent changes?");

  const overwriteCount = () =>
    preview()?.overwriteCount ??
    preview()?.files.filter((file) => file.status === "overwrite").length ??
    0;
  const isOverwriteRisk = () => overwriteCount() > 0;
  const canProceed = () => {
    const value = preview();
    if (!value || loading() || confirming()) {
      return false;
    }
    return value.canRevert || overwriteCount() > 0;
  };
  const restoreCount = () =>
    preview()?.files.filter(
      (file) => file.status === "restore" || file.status === "delete",
    ).length ?? 0;
  const preserveCount = () =>
    preview()?.files.filter((file) => file.status === "preserve").length ?? 0;

  return (
    <AlertDialog
      open={open()}
      onOpenChange={(event) => props.onOpenChange(event.open)}
    >
      <AlertDialogContent class="max-w-[760px]">
        <AlertDialogHeader>
          <AlertDialogTitle
            text={dialogTitle()}
          />
          <AlertDialogDescription text="This is a dry run. No project files have been written yet." />
        </AlertDialogHeader>
        <DialogBody
          testID="undo-preview-body"
          size="md"
          accessibilityLabel="Undo preview"
        >
          <View class="flex w-full min-w-0 flex-col gap-3">
            <If when={loading()}>
              <View class="flex w-full min-w-0 flex-row items-center gap-2 border border-border bg-background p-2">
                <Spinner
                  variant="matrix"
                  size="sm"
                  accessibilityLabel="Checking revert preview"
                />
                <Text class="font-mono text-[11px] text-muted-foreground">
                  CHECKING STEP· DRY RUN ONLY
                </Text>
              </View>
            </If>

            <If when={error() !== null}>
              <NoticeBanner
                tone="danger"
                title="PREVIEW FAILED"
                body={error() ?? ""}
                accessibilityLabel="Revert preview failed"
              />
            </If>

            <If when={!loading() && preview() !== null}>
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                <Badge
                  label={`${preview()!.files.length} FILES`}
                  variant="outline"
                />
                <Badge
                  label={`${restoreCount()} RESTORE`}
                  variant={restoreCount() > 0 ? "accent" : "outline"}
                />
                <Badge
                  label={`${preserveCount()} KEEP`}
                  variant="outline"
                />
                <Badge
                  label={`${overwriteCount()} OVERWRITE`}
                  variant={overwriteCount() > 0 ? "destructive" : "outline"}
                />
              </View>
            </If>

            <If when={isOverwriteRisk()}>
              <NoticeBanner
                tone="danger"
                title="OVERWRITE RISK"
                body="Some files changed after this step. Confirming a whole-step revert may overwrite your newer edits, or the host may refuse the conflicting patch."
                accessibilityLabel="Overwrite risk"
              />
            </If>

            <If when={(preview()?.reason ?? "").length > 0}>
              <NoticeBanner
                tone={isOverwriteRisk() ? "warning" : "info"}
                title="NO SAFE FILE LEFT TO APPLY"
                body={preview()?.reason ?? ""}
              />
            </If>

            <If when={preview() !== null && preview()!.files.length > 0}>
              <View
                testID="undo-preview-files"
                class="flex max-h-72 w-full min-w-0 flex-col overflow-hidden border border-border bg-background"
              >
                {preview()!.files.map((file) => (
                  <View class="flex w-full min-w-0 flex-col gap-1 border-b border-border px-3 py-2 last:border-b-0">
                    <View class="flex w-full min-w-0 flex-row items-center gap-2">
                      <Text
                        class={`w-28 shrink-0 font-mono text-[11px] font-bold ${statusClass(
                          file.status,
                        )}`}
                      >
                        {statusLabel(file.status)}
                      </Text>
                      <Text class="min-w-0 flex-1 truncate font-mono text-xs text-foreground">
                        {file.path}
                      </Text>
                      <Text class="shrink-0 font-mono text-[11px] tabular-nums text-muted-foreground">
                        {file.binary
                          ? "BINARY"
                          : `+${file.added ?? 0} −${file.removed ?? 0}`}
                      </Text>
                    </View>
                    <Text class="font-mono text-[11px] text-muted-foreground">
                      {file.detail ?? ""}
                    </Text>
                  </View>
                ))}
              </View>
            </If>

            <Text class="font-mono text-[11px] leading-relaxed text-muted-foreground">
              Revert applies this whole step. Newer changes outside the step stay
              where possible; overlapping changes can be preserved or refused by
              the host.
            </Text>
          </View>
        </DialogBody>
        <AlertDialogFooter>
          <If when={props.onCancelTurn !== undefined}>
            <Button
              label={props.cancelTurnLabel ?? "CANCEL TURN"}
              variant="outline"
              size="sm"
              disabled={confirming()}
              accessibilityLabel={props.cancelTurnLabel ?? "Cancel this turn"}
              onPress={() => props.onCancelTurn?.()}
            />
          </If>
          <Button
            label="CANCEL"
            variant="ghost"
            size="sm"
            disabled={confirming()}
            accessibilityLabel="Cancel undo"
            onPress={() => props.onOpenChange(false)}
          />
          <If when={isOverwriteRisk() && !overwriteArmed()}>
            <Button
              label={`REVIEW OVERWRITE (${overwriteCount()})`}
              variant="destructive"
              size="sm"
              disabled={!canProceed()}
              accessibilityLabel="Review overwrite before undo"
              onPress={() => overwriteArmed.set(true)}
            />
          </If>
          <If when={!isOverwriteRisk() || overwriteArmed()}>
            <Button
              label={
                confirming()
                  ? "REVERTING..."
                  : overwriteArmed()
                    ? "OVERWRITE AND REVERT"
                    : "REVERT STEP"
              }
              variant={overwriteArmed() ? "destructive" : "default"}
              size="sm"
              loading={confirming()}
              disabled={!canProceed()}
              accessibilityLabel={
                overwriteArmed()
                  ? "Confirm overwrite and revert step"
                  : "Revert step"
              }
              onPress={() => {
                const value = preview();
                if (value && canProceed()) {
                  props.onConfirm(value, overwriteArmed());
                }
              }}
            />
          </If>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}

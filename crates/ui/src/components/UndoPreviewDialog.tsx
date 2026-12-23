import { effect, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { localizeHostMessage } from "../host-messages";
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
      return t("components.undo_preview_dialog.status.restore");
    case "delete":
      return t("components.undo_preview_dialog.status.delete");
    case "preserve":
      return t("components.undo_preview_dialog.status.preserve");
    case "overwrite":
      return t("components.undo_preview_dialog.status.overwrite");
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
      return "text-accent-foreground";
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
    (preview()
      ? t("components.undo_preview_dialog.title.step", {
          step: preview()!.step,
        })
      : t("components.undo_preview_dialog.title.generic"));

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
      <AlertDialogContent class="max-w-dialog-wide">
        <AlertDialogHeader>
          <AlertDialogTitle
            text={dialogTitle()}
          />
          <AlertDialogDescription
            text={t("components.undo_preview_dialog.description")}
          />
        </AlertDialogHeader>
        <DialogBody
          testID="undo-preview-body"
          size="md"
          accessibilityLabel={t(
            "components.undo_preview_dialog.body.accessibility",
          )}
        >
          <View class="flex w-full min-w-0 flex-col gap-3">
            <If when={loading()}>
              <View class="flex w-full min-w-0 flex-row items-center gap-2 border border-border bg-background p-2">
                <Spinner
                  variant="matrix"
                  size="sm"
                  accessibilityLabel={t(
                    "components.undo_preview_dialog.loading.accessibility",
                  )}
                />
                <Text class="font-mono text-meta text-muted-foreground">
                  {t("components.undo_preview_dialog.loading.text")}
                </Text>
              </View>
            </If>

            <If when={error() !== null}>
              <NoticeBanner
                tone="danger"
                title={t("components.undo_preview_dialog.error.title")}
                body={localizeHostMessage(error())}
                accessibilityLabel={t(
                  "components.undo_preview_dialog.error.accessibility",
                )}
              />
            </If>

            <If when={!loading() && preview() !== null}>
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                <Badge
                  label={t("components.undo_preview_dialog.badge.files", {
                    count: preview()!.files.length,
                  })}
                  variant="outline"
                />
                <Badge
                  label={t("components.undo_preview_dialog.badge.restore", {
                    count: restoreCount(),
                  })}
                  variant={restoreCount() > 0 ? "accent" : "outline"}
                />
                <Badge
                  label={t("components.undo_preview_dialog.badge.keep", {
                    count: preserveCount(),
                  })}
                  variant="outline"
                />
                <Badge
                  label={t("components.undo_preview_dialog.badge.overwrite", {
                    count: overwriteCount(),
                  })}
                  variant={overwriteCount() > 0 ? "destructive" : "outline"}
                />
              </View>
            </If>

            <If when={isOverwriteRisk()}>
              <NoticeBanner
                tone="danger"
                title={t("components.undo_preview_dialog.overwrite_risk.title")}
                body={t("components.undo_preview_dialog.overwrite_risk.body")}
                accessibilityLabel={t(
                  "components.undo_preview_dialog.overwrite_risk.accessibility",
                )}
              />
            </If>

            <If when={(preview()?.reason ?? "").length > 0}>
              <NoticeBanner
                tone={isOverwriteRisk() ? "warning" : "info"}
                title={t("components.undo_preview_dialog.no_safe.title")}
                body={localizeHostMessage(preview()?.reason)}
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
                        class={`w-28 shrink-0 font-mono text-meta font-bold ${statusClass(
                          file.status,
                        )}`}
                      >
                        {statusLabel(file.status)}
                      </Text>
                      <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
                        {file.path}
                      </Text>
                      <Text class="shrink-0 font-mono text-meta tabular-nums text-muted-foreground">
                        {file.binary
                          ? t("components.undo_preview_dialog.file.binary")
                          : `+${file.added ?? 0} −${file.removed ?? 0}`}
                      </Text>
                    </View>
                    <Text class="font-mono text-meta text-muted-foreground">
                      {localizeHostMessage(file.detail)}
                    </Text>
                  </View>
                ))}
              </View>
            </If>

            <Text class="font-mono text-body leading-relaxed text-muted-foreground">
              {t("components.undo_preview_dialog.note")}
            </Text>
          </View>
        </DialogBody>
        <AlertDialogFooter>
          <If when={props.onCancelTurn !== undefined}>
            <Button
              label={
                props.cancelTurnLabel ??
                t("components.undo_preview_dialog.action.cancel_turn")
              }
              icon="close"
              variant="outline"
              size="sm"
              disabled={confirming()}
              accessibilityLabel={
                props.cancelTurnLabel ??
                t(
                  "components.undo_preview_dialog.action.cancel_turn_accessibility",
                )
              }
              onPress={() => props.onCancelTurn?.()}
            />
          </If>
          <Button
            label={t("components.undo_preview_dialog.action.cancel")}
            icon="close"
            variant="ghost"
            size="sm"
            disabled={confirming()}
            accessibilityLabel={t(
              "components.undo_preview_dialog.action.cancel_accessibility",
            )}
            onPress={() => props.onOpenChange(false)}
          />
          <If when={isOverwriteRisk() && !overwriteArmed()}>
            <Button
              label={t(
                "components.undo_preview_dialog.action.review_overwrite",
                { count: overwriteCount() },
              )}
              icon="square-alert"
              variant="destructive"
              size="sm"
              disabled={!canProceed()}
              accessibilityLabel={t(
                "components.undo_preview_dialog.action.review_overwrite_accessibility",
              )}
              onPress={() => overwriteArmed.set(true)}
            />
          </If>
          <If when={!isOverwriteRisk() || overwriteArmed()}>
            <Button
              label={
                confirming()
                  ? t("components.undo_preview_dialog.action.reverting")
                  : overwriteArmed()
                    ? t(
                        "components.undo_preview_dialog.action.overwrite_and_revert",
                      )
                    : t("components.undo_preview_dialog.action.revert_step")
              }
              icon="undo"
              variant={overwriteArmed() ? "destructive" : "default"}
              size="sm"
              loading={confirming()}
              disabled={!canProceed()}
              accessibilityLabel={
                overwriteArmed()
                  ? t(
                      "components.undo_preview_dialog.action.overwrite_and_revert_accessibility",
                    )
                  : t(
                      "components.undo_preview_dialog.action.revert_step_accessibility",
                    )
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

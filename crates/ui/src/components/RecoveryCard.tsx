import { signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import {
  AlertDialog,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  Button,
  KeyValueList,
  type KeyValueItem,
} from "nsh-glyph";
import { localizeHostMessage } from "../host-messages";
import { read, type Readable } from "./shared";

export type RecoveryState =
  | "idle"
  | "recovering"
  | "recovered"
  | "failed"
  | "exporting";

export interface RecoveryView {
  state: RecoveryState;
  tone?: "warning" | "danger";
  title: string;
  detail: string;
  summary?: KeyValueItem[];
  backupAvailable?: boolean;
  backupReason?: string | null;
  dataDirAvailable?: boolean;
  dataDirReason?: string | null;
  diagnosticsAvailable?: boolean;
  diagnosticsReason?: string | null;
  error?: string | null;
  recoveredLabel?: string | null;
}

export interface RecoveryCardProps {
  view: Readable<RecoveryView | null>;
  onRecover?: () => void;
  onReset?: () => void;
  onExport?: () => void;
  onOpenDataDir?: () => void;
  onViewDiagnostics?: () => void;
}

export function RecoveryCard(props: RecoveryCardProps) {
  const view = () => read(props.view);
  const confirmReset = signal(false);
  const state = () => view()?.state ?? "idle";
  const tone = () => view()?.tone ?? "warning";
  const backupAvailable = () => view()?.backupAvailable !== false;
  const backupReason = () =>
    localizeHostMessage(
      view()?.backupReason ?? t("components.recovery_card.backup_unavailable"),
    );
  const dataDirAvailable = () => view()?.dataDirAvailable !== false;
  const diagnosticsAvailable = () => view()?.diagnosticsAvailable !== false;
  const busy = () => state() === "recovering" || state() === "exporting";
  const reasons = () => {
    const parts: string[] = [];
    if (!backupAvailable()) {
      parts.push(backupReason());
    }
    if (!dataDirAvailable()) {
      parts.push(
        localizeHostMessage(
          view()?.dataDirReason ?? t("components.recovery_card.data_dir_unreadable"),
        ),
      );
    }
    if (!diagnosticsAvailable()) {
      parts.push(
        localizeHostMessage(
          view()?.diagnosticsReason ??
            t("components.recovery_card.diagnostics_unavailable"),
        ),
      );
    }
    if (props.onViewDiagnostics === undefined && state() === "recovered") {
      parts.push(
        t("components.recovery_card.diagnostics_no_callback_reason"),
      );
    }
    return parts;
  };

  return (
    <View testID="recovery-card" class="flex w-full min-w-0 flex-col gap-2">
      <If when={view() !== null}>
        <If when={state() === "recovered"}>
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-t border-b border-border px-1 py-2">
            <Text class="shrink-0 font-mono text-meta font-bold text-accent-foreground">
              [OK]
            </Text>
            <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
              {(view()?.recoveredLabel ?? "").length > 0
                ? t("components.recovery_card.recovered_with_label", {
                    label: localizeHostMessage(view()?.recoveredLabel),
                  })
                : t("components.recovery_card.recovered")}
            </Text>
            <Button
              label={t("components.recovery_card.view_diagnostics")}
              variant="ghost"
              size="xs"
              icon="file-text"
              disabled={
                props.onViewDiagnostics === undefined || !diagnosticsAvailable()
              }
              accessibilityLabel={t(
                "components.recovery_card.view_diagnostics_accessible",
              )}
              accessibilityHint={
                props.onViewDiagnostics === undefined
                  ? t("components.recovery_card.diagnostics_no_callback_hint")
                  : !diagnosticsAvailable()
                    ? t("components.recovery_card.diagnostics_unavailable")
                    : undefined
              }
              onPress={props.onViewDiagnostics}
            />
          </View>
        </If>

        <If when={state() !== "recovered"}>
          <View
            class={`flex w-full min-w-0 flex-col gap-2 border-l-2 bg-card px-3 py-2 ${
              tone() === "danger"
                ? "border-l-destructive"
                : "border-l-primary"
            }`}
          >
            <View class="flex w-full min-w-0 flex-col gap-1">
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                <Text
                  class={`shrink-0 font-mono text-meta font-bold ${
                    tone() === "danger" ? "text-destructive" : "text-accent-foreground"
                  }`}
                >
                  {tone() === "danger" ? "[!]" : "[~]"}
                </Text>
                <Text class="min-w-0 flex-1 font-mono text-body font-bold text-foreground">
                  {localizeHostMessage(view()?.title)}
                </Text>
              </View>
              <Text class="w-full font-mono text-body leading-relaxed text-muted-foreground">
                {localizeHostMessage(view()?.detail)}
              </Text>
            </View>

            <If when={(view()?.summary ?? []).length > 0}>
              <KeyValueList rows={view()?.summary ?? []} dense />
            </If>

            <If when={state() === "failed"}>
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 border-l-destructive bg-background p-2">
                <Text class="shrink-0 font-mono text-meta font-bold text-destructive">
                  [ERR]
                </Text>
                <Text class="min-w-0 flex-1 font-mono text-meta text-destructive">
                  {localizeHostMessage(
                    view()?.error ??
                      t("components.recovery_card.recover_failed_fallback"),
                  )}
                </Text>
              </View>
            </If>

            <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
              <Button
                label={
                  state() === "recovering"
                    ? t("components.recovery_card.recovering")
                    : t("components.recovery_card.recover_from_backup")
                }
                variant="default"
                size="sm"
                icon="refresh"
                disabled={busy() || !backupAvailable()}
                accessibilityLabel={t(
                  "components.recovery_card.recover_from_backup",
                )}
                accessibilityHint={
                  !backupAvailable() ? backupReason() : undefined
                }
                onPress={props.onRecover}
              />
              <Button
                label={t("components.recovery_card.reset_to_defaults")}
                variant="destructive"
                size="sm"
                icon="trash"
                disabled={busy()}
                accessibilityLabel={t(
                  "components.recovery_card.reset_to_defaults",
                )}
                onPress={() => confirmReset.set(true)}
              />
              <Button
                label={
                  state() === "exporting"
                    ? t("components.recovery_card.exporting")
                    : t("components.recovery_card.export_diagnostics")
                }
                variant="ghost"
                size="sm"
                icon="download"
                disabled={busy() || !diagnosticsAvailable()}
                accessibilityLabel={t(
                  "components.recovery_card.export_diagnostics",
                )}
                accessibilityHint={
                  !diagnosticsAvailable()
                    ? t("components.recovery_card.diagnostics_unavailable")
                    : undefined
                }
                onPress={props.onExport}
              />
              <Button
                label={t("components.recovery_card.open_data_dir")}
                variant="ghost"
                size="sm"
                icon="folder"
                disabled={busy() || !dataDirAvailable()}
                accessibilityLabel={t(
                  "components.recovery_card.open_data_dir",
                )}
                accessibilityHint={
                  !dataDirAvailable()
                    ? t("components.recovery_card.data_dir_unreadable")
                    : undefined
                }
                onPress={props.onOpenDataDir}
              />
            </View>

            <If when={reasons().length > 0}>
              <Text class="w-full font-mono text-meta text-muted-foreground">
                {t("components.recovery_card.unavailable_reasons", {
                  reasons: reasons().join(" · "),
                })}
              </Text>
            </If>
            <If when={state() === "recovering"}>
              <Text class="w-full font-mono text-meta text-accent-foreground">
                {t("components.recovery_card.recovering_note")}
              </Text>
            </If>
            <If when={state() === "exporting"}>
              <Text class="w-full font-mono text-meta text-accent-foreground">
                {t("components.recovery_card.exporting_note")}
              </Text>
            </If>
          </View>
        </If>
      </If>

      <AlertDialog
        open={confirmReset()}
        onOpenChange={(event) => confirmReset.set(event.open)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle text={t("components.recovery_card.reset_title")} />
            <AlertDialogDescription
              text={t("components.recovery_card.reset_description")}
            />
          </AlertDialogHeader>
          <AlertDialogFooter>
            <Button
              label={t("components.recovery_card.cancel")}
              icon="close"
              variant="ghost"
              size="sm"
              accessibilityLabel={t(
                "components.recovery_card.cancel_reset_accessible",
              )}
              onPress={() => confirmReset.set(false)}
            />
            <Button
              label={t("components.recovery_card.confirm_reset")}
              icon="refresh"
              variant="destructive"
              size="sm"
              accessibilityLabel={t(
                "components.recovery_card.confirm_reset_accessible",
              )}
              onPress={() => {
                confirmReset.set(false);
                props.onReset?.();
              }}
            />
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </View>
  );
}

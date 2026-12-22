import { cleanup, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Dialog as ModalDialog } from "nsh/base";
import {
  AsciiMeter,
  Badge,
  Button,
  DialogBody,
  DialogFooter,
  DialogHeader,
  KeyValueList,
  NoticeBanner,
  type KeyValueGroup,
} from "nsh-glyph";
import { formatTokens, read, type Readable } from "./shared";

export interface SessionInfoView {
  sessionId: string;
  title?: string | null;
  model: string;
  effort?: string | null;
  connection?: string | null;
  directory: string;
  branch?: string | null;
  contextUsed?: number | null;
  contextWindow?: number | null;
  cacheHitPercent?: number | null;
  costUsd?: number | null;
  createdAt?: string | null;
  updatedAt?: string | null;
  contextFilePath?: string | null;
  archived?: boolean;
  archivedAt?: string | null;
  readOnly?: boolean;
}

export interface SessionInfoPanelProps {
  open: Readable<boolean>;
  info: Readable<SessionInfoView>;
  onOpenChange?: (open: boolean) => void;
  onCopy?: (text: string) => void;
  onViewContext?: () => void;
  onArchive?: () => void;
  onRestore?: () => void;
}

function percentOf(used: number | null | undefined, window: number | null | undefined): number | null {
  if (
    used === null ||
    used === undefined ||
    window === null ||
    window === undefined ||
    window <= 0
  ) {
    return null;
  }
  return Math.min(100, Math.max(0, (used / window) * 100));
}

export function SessionInfoPanel(props: SessionInfoPanelProps) {
  const open = () => read(props.open);
  const info = () => read(props.info);
  const copied = signal(false);
  let timer: number | null = null;
  cleanup(() => {
    if (timer !== null) {
      clearTimeout(timer);
    }
  });
  const copyId = () => {
    if (info().readOnly === true) {
      return;
    }
    props.onCopy?.(info().sessionId);
    copied.set(true);
    if (timer !== null) {
      clearTimeout(timer);
    }
    timer = setTimeout(() => copied.set(false), 1600);
  };
  const percent = () =>
    percentOf(info().contextUsed, info().contextWindow);
  const description = () =>
    info().title
      ? t("components.session_info_panel.subtitle_with_title", {
          title: info().title ?? "",
          session_id: info().sessionId,
        })
      : t("components.session_info_panel.subtitle_session", {
          session_id: info().sessionId,
        });
  const groups = (): KeyValueGroup[] => {
    const result: KeyValueGroup[] = [];
    const modelRows = [
      {
        label: t("components.session_info_panel.field.model"),
        value: `${info().model}${
          info().effort ? ` · ${info().effort}` : ""
        }`,
      },
    ];
    if ((info().connection ?? "").length > 0) {
      modelRows.push({
        label: t("components.session_info_panel.field.connection"),
        value: info().connection ?? "",
      });
    }
    result.push({
      title: t("components.session_info_panel.group.model"),
      rows: modelRows,
    });

    const workspaceRows = [
      {
        label: t("components.session_info_panel.field.directory"),
        value: info().directory,
      },
    ];
    if ((info().branch ?? "").length > 0) {
      workspaceRows.push({
        label: t("components.session_info_panel.field.branch"),
        value: `⎇ ${info().branch ?? ""}`,
      });
    }
    result.push({
      title: t("components.session_info_panel.group.workspace"),
      rows: workspaceRows,
    });

    const usageRows = [];
    if (
      info().contextUsed !== null ||
      info().contextWindow !== null ||
      percent() !== null
    ) {
      const used = formatTokens(info().contextUsed);
      const window = formatTokens(info().contextWindow);
      usageRows.push({
        label: t("components.session_info_panel.field.context"),
        value:
          info().contextWindow !== null && info().contextWindow !== undefined
            ? `${used} / ${window}${
                percent() !== null ? ` · ${Math.round(percent()!)}%` : ""
              }`
            : used,
      });
    }
    if (
      info().cacheHitPercent !== null &&
      info().cacheHitPercent !== undefined
    ) {
      usageRows.push({
        label: t("components.session_info_panel.field.cache"),
        value: `${Math.round(info().cacheHitPercent ?? 0)}`,
        unit: "%",
      });
    }
    if (info().costUsd !== null && info().costUsd !== undefined) {
      usageRows.push({
        label: t("components.session_info_panel.field.cost"),
        value: `$${info().costUsd!.toFixed(2)}`,
      });
    }
    if (usageRows.length > 0) {
      result.push({
        title: t("components.session_info_panel.group.usage"),
        rows: usageRows,
      });
    }

    const timeRows = [];
    if ((info().createdAt ?? "").length > 0) {
      timeRows.push({
        label: t("components.session_info_panel.field.created"),
        value: info().createdAt ?? "",
      });
    }
    if ((info().updatedAt ?? "").length > 0) {
      timeRows.push({
        label: t("components.session_info_panel.field.updated"),
        value: info().updatedAt ?? "",
      });
    }
    if (info().archived === true && (info().archivedAt ?? "").length > 0) {
      timeRows.push({
        label: t("components.session_info_panel.field.archived_at"),
        value: info().archivedAt ?? "",
      });
    }
    if (timeRows.length > 0) {
      result.push({
        title: t("components.session_info_panel.group.time"),
        rows: timeRows,
      });
    }
    return result;
  };

  return (
    <ModalDialog
      open={open()}
      animation="fade"
      role="dialog"
      accessibilityLabel={t("components.session_info_panel.title")}
      accessibilityDescription={description()}
      class="pointer-events-none fixed inset-0 z-50 flex items-center justify-center p-4"
      backdropClass="fixed inset-0 z-50 bg-muted-foreground/50"
      onOpenChange={(event) => props.onOpenChange?.(event.open)}
    >
      <View
        testID="session-info-panel"
        class="pointer-events-auto relative z-50 flex max-h-full min-h-0 w-full max-w-[720px] flex-col gap-4 overflow-hidden rounded-none border border-border bg-popover p-6 font-mono text-popover-foreground outline-none"
      >
        <View class="flex w-full min-w-0 flex-col gap-3">
          <DialogHeader>
            <Text class="font-[family-name:Doto,monospace] text-lg font-bold tracking-tight">
              {t("components.session_info_panel.title")}
            </Text>
            <Text class="text-sm leading-relaxed text-muted-foreground">
              {description()}
            </Text>
          </DialogHeader>
          <DialogBody
            size="lg"
            accessibilityLabel={t("components.session_info_panel.title")}
          >
            <View class="flex w-full min-w-0 flex-col gap-3">
              <If when={info().archived === true}>
                <NoticeBanner
                  tone="warning"
                  title={t("components.session_info_panel.archived_title")}
                  body={t("components.session_info_panel.archived_body", {
                    archived_at:
                      info().archivedAt ??
                      t("components.session_info_panel.unknown_time"),
                  })}
                />
              </If>
              <KeyValueList groups={groups()} dense />
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-t border-border pt-2">
                <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                  {t("components.session_info_panel.session_id_label")}
                </Text>
                <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-foreground">
                  {info().sessionId}
                </Text>
                <Button
                  label={
                    copied()
                      ? t("components.session_info_panel.copied")
                      : t("components.session_info_panel.copy")
                  }
                  variant="outline"
                  size="xs"
                  icon="copy"
                  disabled={info().readOnly === true || props.onCopy === undefined}
                  accessibilityLabel={t(
                    "components.session_info_panel.copy_id_accessible",
                  )}
                  onPress={copyId}
                />
                <If when={copied()}>
                  <Badge
                    label={t("components.session_info_panel.copied_badge")}
                    variant="accent"
                  />
                </If>
              </View>
              <If when={info().readOnly === true}>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  {t("components.session_info_panel.read_only_hint")}
                </Text>
              </If>
              <If when={(info().contextFilePath ?? "").length > 0}>
                <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-t border-border pt-2">
                  <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                    {t("components.session_info_panel.context_file_label")}
                  </Text>
                  <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-foreground">
                    {info().contextFilePath ?? ""}
                  </Text>
                  <Button
                    label={t("components.session_info_panel.view")}
                    variant="ghost"
                    size="xs"
                    icon="file-text"
                    disabled={
                      info().readOnly === true ||
                      props.onViewContext === undefined
                    }
                    accessibilityLabel={t(
                      "components.session_info_panel.view_context_accessible",
                    )}
                    onPress={props.onViewContext}
                  />
                  <If when={props.onViewContext === undefined}>
                    <Text class="font-mono text-[11px] text-muted-foreground">
                      {t("components.session_info_panel.view_unavailable")}
                    </Text>
                  </If>
                </View>
              </If>
              <If when={percent() !== null}>
                <AsciiMeter
                  value={percent() ?? 0}
                  width={28}
                  style="blocks"
                  accessibilityLabel={t(
                    "components.session_info_panel.context_meter_accessible",
                    { percent: Math.round(percent() ?? 0) },
                  )}
                />
              </If>
            </View>
          </DialogBody>
          <DialogFooter>
            <If when={info().archived === true && info().readOnly !== true}>
              <Button
                label={t("components.session_info_panel.restore_session")}
                variant="outline"
                size="sm"
                icon="refresh"
                disabled={props.onRestore === undefined}
                accessibilityLabel={t(
                  "components.session_info_panel.restore_accessible",
                )}
                onPress={props.onRestore}
              />
              <If when={props.onRestore === undefined}>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  {t("components.session_info_panel.restore_unavailable")}
                </Text>
              </If>
            </If>
            <If when={info().archived !== true && info().readOnly !== true}>
              <Button
                label={t("components.session_info_panel.archive_session")}
                variant="outline"
                size="sm"
                icon="archive"
                disabled={props.onArchive === undefined}
                accessibilityLabel={t(
                  "components.session_info_panel.archive_accessible",
                )}
                onPress={props.onArchive}
              />
              <If when={props.onArchive === undefined}>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  {t("components.session_info_panel.archive_unavailable")}
                </Text>
              </If>
            </If>
            <Button
              label={t("components.session_info_panel.close")}
              variant="ghost"
              size="sm"
              accessibilityLabel={t(
                "components.session_info_panel.close_accessible",
              )}
              onPress={() => props.onOpenChange?.(false)}
            />
          </DialogFooter>
        </View>
      </View>
    </ModalDialog>
  );
}

import { signal, Text, View } from "nsh";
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
    view()?.backupReason ?? "没有可用备份，无法从备份恢复";
  const dataDirAvailable = () => view()?.dataDirAvailable !== false;
  const diagnosticsAvailable = () => view()?.diagnosticsAvailable !== false;
  const busy = () => state() === "recovering" || state() === "exporting";
  const reasons = () => {
    const parts: string[] = [];
    if (!backupAvailable()) {
      parts.push(backupReason());
    }
    if (!dataDirAvailable()) {
      parts.push(view()?.dataDirReason ?? "数据目录不可读");
    }
    if (!diagnosticsAvailable()) {
      parts.push(view()?.diagnosticsReason ?? "诊断导出不可用");
    }
    if (props.onViewDiagnostics === undefined && state() === "recovered") {
      parts.push("查看诊断不可用：宿主未提供回调");
    }
    return parts;
  };

  return (
    <View testID="recovery-card" class="flex w-full min-w-0 flex-col gap-2">
      <If when={view() !== null}>
        <If when={state() === "recovered"}>
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-t border-b border-border px-1 py-2">
            <Text class="shrink-0 font-mono text-[11px] font-bold text-primary">
              [OK]
            </Text>
            <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-foreground">
              {`已恢复${
                (view()?.recoveredLabel ?? "").length > 0
                  ? ` · ${view()?.recoveredLabel ?? ""}`
                  : ""
              }`}
            </Text>
            <Button
              label="查看诊断"
              variant="ghost"
              size="xs"
              icon="file-text"
              disabled={
                props.onViewDiagnostics === undefined || !diagnosticsAvailable()
              }
              accessibilityLabel="查看恢复诊断"
              accessibilityHint={
                props.onViewDiagnostics === undefined
                  ? "宿主未提供查看诊断回调"
                  : !diagnosticsAvailable()
                    ? "诊断导出不可用"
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
                  class={`shrink-0 font-mono text-[11px] font-bold ${
                    tone() === "danger" ? "text-destructive" : "text-primary"
                  }`}
                >
                  {tone() === "danger" ? "[!]" : "[~]"}
                </Text>
                <Text class="min-w-0 flex-1 font-mono text-[13px] font-bold text-foreground">
                  {view()?.title ?? ""}
                </Text>
              </View>
              <Text class="w-full font-mono text-[11px] leading-relaxed text-muted-foreground">
                {view()?.detail ?? ""}
              </Text>
            </View>

            <If when={(view()?.summary ?? []).length > 0}>
              <KeyValueList rows={view()?.summary ?? []} dense />
            </If>

            <If when={state() === "failed"}>
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 border-l-destructive bg-background px-2 py-1.5">
                <Text class="shrink-0 font-mono text-[11px] font-bold text-destructive">
                  [ERR]
                </Text>
                <Text class="min-w-0 flex-1 font-mono text-[11px] text-destructive">
                  {view()?.error ?? "恢复失败，诊断信息已保留"}
                </Text>
              </View>
            </If>

            <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
              <Button
                label={state() === "recovering" ? "[~] 恢复中…" : "从备份恢复"}
                variant="default"
                size="sm"
                icon="refresh"
                disabled={busy() || !backupAvailable()}
                accessibilityLabel="从备份恢复"
                accessibilityHint={
                  !backupAvailable() ? backupReason() : undefined
                }
                onPress={props.onRecover}
              />
              <Button
                label="重置为默认"
                variant="destructive"
                size="sm"
                icon="trash"
                disabled={busy()}
                accessibilityLabel="重置为默认"
                onPress={() => confirmReset.set(true)}
              />
              <Button
                label={state() === "exporting" ? "[~] 导出中…" : "导出诊断"}
                variant="ghost"
                size="sm"
                icon="download"
                disabled={busy() || !diagnosticsAvailable()}
                accessibilityLabel="导出诊断"
                accessibilityHint={
                  !diagnosticsAvailable() ? "诊断导出不可用" : undefined
                }
                onPress={props.onExport}
              />
              <Button
                label="打开数据目录"
                variant="ghost"
                size="sm"
                icon="folder"
                disabled={busy() || !dataDirAvailable()}
                accessibilityLabel="打开数据目录"
                accessibilityHint={
                  !dataDirAvailable() ? "数据目录不可读" : undefined
                }
                onPress={props.onOpenDataDir}
              />
            </View>

            <If when={reasons().length > 0}>
              <Text class="w-full font-mono text-[11px] text-muted-foreground">
                {`不可用 · ${reasons().join(" · ")}`}
              </Text>
            </If>
            <If when={state() === "recovering"}>
              <Text class="w-full font-mono text-[11px] text-primary">
                [~] 恢复中… 不会修改未恢复的草稿与诊断。
              </Text>
            </If>
            <If when={state() === "exporting"}>
              <Text class="w-full font-mono text-[11px] text-primary">
                [~] 导出中… 诊断包只保存在本机。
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
            <AlertDialogTitle text="重置为默认？" />
            <AlertDialogDescription text="将把配置恢复为默认值；当前诊断会保留，草稿不会被恢复。" />
          </AlertDialogHeader>
          <AlertDialogFooter>
            <Button
              label="取消"
              variant="ghost"
              size="sm"
              accessibilityLabel="取消重置"
              onPress={() => confirmReset.set(false)}
            />
            <Button
              label="确认重置"
              variant="destructive"
              size="sm"
              accessibilityLabel="确认重置为默认"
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

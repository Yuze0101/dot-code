import { cleanup, signal, Text, View } from "nsh";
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
      ? `${info().title} · ${info().sessionId}`
      : `会话 ${info().sessionId}`;
  const groups = (): KeyValueGroup[] => {
    const result: KeyValueGroup[] = [];
    const modelRows = [
      {
        label: "模型",
        value: `${info().model}${
          info().effort ? ` · ${info().effort}` : ""
        }`,
      },
    ];
    if ((info().connection ?? "").length > 0) {
      modelRows.push({ label: "连接", value: info().connection ?? "" });
    }
    result.push({ title: "模型", rows: modelRows });

    const workspaceRows = [
      { label: "目录", value: info().directory },
    ];
    if ((info().branch ?? "").length > 0) {
      workspaceRows.push({
        label: "分支",
        value: `⎇ ${info().branch ?? ""}`,
      });
    }
    result.push({ title: "工作区", rows: workspaceRows });

    const usageRows = [];
    if (
      info().contextUsed !== null ||
      info().contextWindow !== null ||
      percent() !== null
    ) {
      const used = formatTokens(info().contextUsed);
      const window = formatTokens(info().contextWindow);
      usageRows.push({
        label: "上下文",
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
        label: "缓存",
        value: `${Math.round(info().cacheHitPercent ?? 0)}`,
        unit: "%",
      });
    }
    if (info().costUsd !== null && info().costUsd !== undefined) {
      usageRows.push({
        label: "费用",
        value: `$${info().costUsd!.toFixed(2)}`,
      });
    }
    if (usageRows.length > 0) {
      result.push({ title: "用量", rows: usageRows });
    }

    const timeRows = [];
    if ((info().createdAt ?? "").length > 0) {
      timeRows.push({ label: "创建", value: info().createdAt ?? "" });
    }
    if ((info().updatedAt ?? "").length > 0) {
      timeRows.push({ label: "更新", value: info().updatedAt ?? "" });
    }
    if (info().archived === true && (info().archivedAt ?? "").length > 0) {
      timeRows.push({ label: "归档于", value: info().archivedAt ?? "" });
    }
    if (timeRows.length > 0) {
      result.push({ title: "时间", rows: timeRows });
    }
    return result;
  };

  return (
    <ModalDialog
      open={open()}
      animation="fade"
      role="dialog"
      accessibilityLabel="会话信息"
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
              会话信息
            </Text>
            <Text class="text-sm leading-relaxed text-muted-foreground">
              {description()}
            </Text>
          </DialogHeader>
          <DialogBody size="lg" accessibilityLabel="会话信息">
            <View class="flex w-full min-w-0 flex-col gap-3">
              <If when={info().archived === true}>
                <NoticeBanner
                  tone="warning"
                  title="会话已归档"
                  body={`归档于 ${info().archivedAt ?? "未知时间"} · 归档不会修改项目文件。`}
                />
              </If>
              <KeyValueList groups={groups()} dense />
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-t border-border pt-2">
                <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                  会话 ID
                </Text>
                <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-foreground">
                  {info().sessionId}
                </Text>
                <Button
                  label={copied() ? "已复制" : "复制"}
                  variant="outline"
                  size="xs"
                  icon="copy"
                  disabled={info().readOnly === true || props.onCopy === undefined}
                  accessibilityLabel="复制会话 ID"
                  onPress={copyId}
                />
                <If when={copied()}>
                  <Badge label="[OK] 已复制" variant="accent" />
                </If>
              </View>
              <If when={info().readOnly === true}>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  只读会话 · 无可用操作。
                </Text>
              </If>
              <If when={(info().contextFilePath ?? "").length > 0}>
                <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-t border-border pt-2">
                  <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                    context 文件
                  </Text>
                  <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-foreground">
                    {info().contextFilePath ?? ""}
                  </Text>
                  <Button
                    label="查看"
                    variant="ghost"
                    size="xs"
                    icon="file-text"
                    disabled={
                      info().readOnly === true ||
                      props.onViewContext === undefined
                    }
                    accessibilityLabel="查看 context 文件"
                    onPress={props.onViewContext}
                  />
                  <If when={props.onViewContext === undefined}>
                    <Text class="font-mono text-[11px] text-muted-foreground">
                      查看不可用：宿主未提供回调。
                    </Text>
                  </If>
                </View>
              </If>
              <If when={percent() !== null}>
                <AsciiMeter
                  value={percent() ?? 0}
                  width={28}
                  style="blocks"
                  accessibilityLabel={`上下文占用 ${Math.round(percent() ?? 0)}%`}
                />
              </If>
            </View>
          </DialogBody>
          <DialogFooter>
            <If when={info().archived === true && info().readOnly !== true}>
              <Button
                label="恢复会话"
                variant="outline"
                size="sm"
                icon="refresh"
                disabled={props.onRestore === undefined}
                accessibilityLabel="恢复已归档会话"
                onPress={props.onRestore}
              />
              <If when={props.onRestore === undefined}>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  恢复不可用：宿主未提供回调。
                </Text>
              </If>
            </If>
            <If when={info().archived !== true && info().readOnly !== true}>
              <Button
                label="归档会话"
                variant="outline"
                size="sm"
                icon="archive"
                disabled={props.onArchive === undefined}
                accessibilityLabel="归档当前会话"
                onPress={props.onArchive}
              />
              <If when={props.onArchive === undefined}>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  归档不可用：宿主未提供回调。
                </Text>
              </If>
            </If>
            <Button
              label="关闭"
              variant="ghost"
              size="sm"
              accessibilityLabel="关闭会话信息"
              onPress={() => props.onOpenChange?.(false)}
            />
          </DialogFooter>
        </View>
      </View>
    </ModalDialog>
  );
}

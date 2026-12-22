import { cleanup, signal, Text, View } from "nsh";
import {
  AlertDialog,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  Button,
  PixelIcon,
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

export interface WorktreeView {
  branch: string;
  path: string;
  shortPath?: string | null;
  dirty?: boolean;
  dirtyLabel?: string | null;
  runningSessions?: number;
  merging?: boolean;
  removing?: boolean;
  canMerge?: boolean;
  mergeReason?: string | null;
  canRemove?: boolean;
  removeReason?: string | null;
  notice?: string | null;
  error?: string | null;
}

export interface WorktreeBadgeProps {
  worktree: Readable<WorktreeView | null>;
  onMerge?: () => void;
  onRemove?: () => void;
  onCopyPath?: (path: string) => void;
}

function middleTruncate(value: string, limit: number): string {
  if (value.length <= limit) {
    return value;
  }
  const head = Math.ceil((limit - 1) / 2);
  const tail = Math.floor((limit - 1) / 2);
  return `${value.slice(0, head)}…${value.slice(value.length - tail)}`;
}

export function WorktreeBadge(props: WorktreeBadgeProps) {
  const worktree = () => read(props.worktree);
  const copied = signal(false);
  const confirmRemove = signal(false);
  let copyTimer: number | null = null;
  cleanup(() => {
    if (copyTimer !== null) {
      clearTimeout(copyTimer);
    }
  });
  const shortPath = () =>
    worktree()?.shortPath ??
    middleTruncate(worktree()?.path ?? "", 30);
  const busy = () =>
    worktree()?.merging === true || worktree()?.removing === true;
  const mergeReason = () => {
    if (worktree()?.canMerge === false) {
      return worktree()?.mergeReason ?? "当前不可合并工作树";
    }
    if (worktree()?.dirty === true) {
      return "有未提交改动，先提交或暂存后再合并";
    }
    if (busy()) {
      return "工作树操作执行中";
    }
    if (props.onMerge === undefined) {
      return "宿主未提供合并回调";
    }
    return null;
  };
  const removeReason = () => {
    if ((worktree()?.runningSessions ?? 0) > 0) {
      return `${worktree()?.runningSessions ?? 0} 个会话运行中，先停止再移除`;
    }
    if (busy()) {
      return "工作树操作执行中";
    }
    if (worktree()?.canRemove === false) {
      return worktree()?.removeReason ?? "当前不可移除工作树";
    }
    if (props.onRemove === undefined) {
      return "宿主未提供移除回调";
    }
    return null;
  };
  const copyPath = () => {
    const current = worktree();
    if (!current || props.onCopyPath === undefined) {
      return;
    }
    copied.set(true);
    if (copyTimer !== null) {
      clearTimeout(copyTimer);
    }
    copyTimer = setTimeout(() => copied.set(false), 1600);
    props.onCopyPath(current.path);
  };

  return (
    <View testID="worktree-badge" class="min-w-0 max-w-full">
      <If when={worktree() !== null}>
        <Popover placement="bottom" align="start">
          <PopoverTrigger
            label={null}
            accessibilityLabel={`工作树 ${worktree()?.branch ?? ""} · ${
              worktree()?.path ?? ""
            }。打开工作树菜单。`}
            class="min-w-0 max-w-full cursor-pointer focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            <View class="flex min-w-0 max-w-full cursor-pointer flex-row items-center gap-1.5 border border-border bg-card px-2 py-1 hover:border-foreground">
              <Text class="shrink-0 font-mono text-[11px] font-bold text-primary">
                [WT]
              </Text>
              <PixelIcon name="git-branch" size="xs" tone="muted" />
              <Text class="min-w-0 max-w-[160px] truncate font-mono text-[11px] font-bold text-foreground">
                {worktree()?.branch ?? ""}
              </Text>
              <Text class="min-w-0 max-w-[150px] truncate font-mono text-[11px] text-muted-foreground">
                {shortPath()}
              </Text>
              <If when={worktree()?.dirty === true}>
                <Text class="shrink-0 font-mono text-[11px] font-bold text-destructive">
                  [!] 未提交
                </Text>
              </If>
            </View>
          </PopoverTrigger>
          <PopoverContent contentClass="w-[380px]">
            <View class="flex w-full min-w-0 flex-col gap-2">
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center justify-between gap-2">
                <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                  :: 工作树
                </Text>
                <If when={worktree()?.dirty === true}>
                  <Text class="font-mono text-[11px] font-bold text-destructive">
                    {`[!] ${worktree()?.dirtyLabel ?? "有未提交改动"}`}
                  </Text>
                </If>
              </View>
              <View class="flex w-full min-w-0 flex-row items-start gap-2">
                <Text class="min-w-0 flex-1 font-mono text-[11px] text-foreground">
                  {worktree()?.path ?? ""}
                </Text>
                <Button
                  label={copied() ? "已复制" : "复制"}
                  variant="ghost"
                  size="xs"
                  icon="copy"
                  disabled={props.onCopyPath === undefined}
                  accessibilityLabel="复制工作树路径"
                  accessibilityHint={
                    props.onCopyPath === undefined
                      ? "宿主未提供复制回调"
                      : undefined
                  }
                  onPress={copyPath}
                />
              </View>
              <If when={copied()}>
                <Text class="font-mono text-[11px] font-bold text-primary">
                  [OK] 已复制路径
                </Text>
              </If>
              <If when={worktree()?.merging === true}>
                <Text class="font-mono text-[11px] text-primary">
                  [~] 合并中…
                </Text>
              </If>
              <If when={worktree()?.removing === true}>
                <Text class="font-mono text-[11px] text-primary">
                  [~] 移除中…
                </Text>
              </If>
              <If when={(worktree()?.notice ?? "").length > 0}>
                <Text class="font-mono text-[11px] font-bold text-primary">
                  {`[OK] ${worktree()?.notice ?? ""}`}
                </Text>
              </If>
              <If when={(worktree()?.error ?? "").length > 0}>
                <Text class="font-mono text-[11px] text-destructive">
                  {`[ERR] ${worktree()?.error ?? ""}`}
                </Text>
              </If>
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-t border-border pt-2">
                <Button
                  label="合并回主分支"
                  variant="default"
                  size="xs"
                  icon="git-merge"
                  disabled={mergeReason() !== null}
                  accessibilityLabel="合并回主分支"
                  accessibilityHint={mergeReason() ?? undefined}
                  onPress={props.onMerge}
                />
                <Button
                  label="移除工作树"
                  variant="destructive"
                  size="xs"
                  icon="trash"
                  disabled={removeReason() !== null}
                  accessibilityLabel="移除工作树"
                  accessibilityHint={removeReason() ?? undefined}
                  onPress={() => confirmRemove.set(true)}
                />
              </View>
              <If when={mergeReason() !== null || removeReason() !== null}>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  {[
                    mergeReason() !== null ? `合并不可用：${mergeReason()}` : null,
                    removeReason() !== null ? `移除不可用：${removeReason()}` : null,
                  ]
                    .filter((part) => part !== null)
                    .join(" · ")}
                </Text>
              </If>
            </View>
          </PopoverContent>
        </Popover>
      </If>

      <AlertDialog
        open={confirmRemove()}
        onOpenChange={(event) => confirmRemove.set(event.open)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle text="移除工作树？" />
            <AlertDialogDescription
              text={`将删除 ${worktree()?.path ?? "工作树目录"}；${
                worktree()?.dirty === true
                  ? "其中有未提交改动，移除后不会保留。"
                  : "该工作树会被清理，主分支不受影响。"
              }`}
            />
          </AlertDialogHeader>
          <AlertDialogFooter>
            <Button
              label="取消"
              variant="ghost"
              size="sm"
              accessibilityLabel="取消移除工作树"
              onPress={() => confirmRemove.set(false)}
            />
            <Button
              label="确认移除"
              variant="destructive"
              size="sm"
              accessibilityLabel="确认移除工作树"
              onPress={() => {
                confirmRemove.set(false);
                props.onRemove?.();
              }}
            />
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </View>
  );
}

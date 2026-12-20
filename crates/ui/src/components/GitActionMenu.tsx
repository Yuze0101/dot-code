import { signal, Text, View } from "nsh";
import {
  AlertDialog,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  Badge,
  Button,
  DropdownMenu,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

export type GitAction = "fetch" | "pull" | "push" | "stash";

export interface GitMenuView {
  isRepo: boolean;
  notRepoReason?: string | null;
  hasRemote: boolean;
  remoteLabel?: string | null;
  branch: string;
  ahead: number;
  behind: number;
  dirty?: boolean;
  canFastForwardPull?: boolean;
  pullReason?: string | null;
  running?: GitAction | null;
  readOnly?: boolean;
  readOnlyReason?: string | null;
  pushCommits?: number;
  stashOverwrite?: boolean;
  notice?: string | null;
  error?: string | null;
}

export interface GitActionMenuProps {
  view: Readable<GitMenuView>;
  onFetch?: () => void;
  onPull?: () => void;
  onPush?: () => void;
  onStash?: () => void;
}

function actionLabel(action: GitAction | null | undefined): string {
  switch (action) {
    case "fetch":
      return "Fetch";
    case "pull":
      return "Pull";
    case "push":
      return "Push";
    case "stash":
      return "Stash";
    default:
      return "";
  }
}

function MenuNote(props: { text: string; badge?: string | null }) {
  return (
    <View class="ml-auto flex flex-row items-center gap-1.5">
      <If when={(props.badge ?? "").length > 0}>
        <Badge label={props.badge ?? ""} variant="outline" />
      </If>
      <Text class="font-mono text-[10px] text-muted-foreground">
        {props.text}
      </Text>
    </View>
  );
}

export function GitActionMenu(props: GitActionMenuProps) {
  const view = () => read(props.view);
  const pending = signal<GitAction | null>(null);
  const running = () => view().running ?? null;
  const readOnly = () => view().readOnly === true;
  const remote = () => view().remoteLabel ?? "origin";
  const fetchReason = () => {
    if (readOnly()) {
      return view().readOnlyReason ?? "只读 · 无可用操作";
    }
    if (!view().hasRemote) {
      return "未配置远程";
    }
    if (running() !== null) {
      return "执行中…";
    }
    if (props.onFetch === undefined) {
      return "宿主未提供 Fetch 回调";
    }
    return null;
  };
  const pullReason = () => {
    if (readOnly()) {
      return view().readOnlyReason ?? "只读 · 无可用操作";
    }
    if (!view().hasRemote) {
      return "未配置远程";
    }
    if (running() !== null) {
      return "执行中…";
    }
    if (view().canFastForwardPull === false) {
      return view().pullReason ?? "当前分支需 rebase/merge";
    }
    if ((view().pullReason ?? "").length > 0) {
      return view().pullReason ?? null;
    }
    if (props.onPull === undefined) {
      return "宿主未提供 Pull 回调";
    }
    return null;
  };
  const pushReason = () => {
    if (readOnly()) {
      return view().readOnlyReason ?? "只读 · 无可用操作";
    }
    if (!view().hasRemote) {
      return "未配置远程";
    }
    if (running() !== null) {
      return "执行中…";
    }
    if (props.onPush === undefined) {
      return "宿主未提供 Push 回调";
    }
    return null;
  };
  const stashReason = () => {
    if (readOnly()) {
      return view().readOnlyReason ?? "只读 · 无可用操作";
    }
    if (running() !== null) {
      return "执行中…";
    }
    if (view().dirty === false) {
      return "没有可暂存的改动";
    }
    if (props.onStash === undefined) {
      return "宿主未提供 Stash 回调";
    }
    return null;
  };
  const runAction = (action: GitAction) => {
    if (action === "fetch") {
      props.onFetch?.();
    } else if (action === "pull") {
      props.onPull?.();
    } else if (action === "push") {
      pending.set("push");
    } else if (view().stashOverwrite === true) {
      pending.set("stash");
    } else {
      props.onStash?.();
    }
  };
  const confirmPending = () => {
    const action = pending();
    pending.set(null);
    if (action === "push") {
      props.onPush?.();
    } else if (action === "stash") {
      props.onStash?.();
    }
  };
  const confirmTitle = () =>
    pending() === "push" ? "推送到远程？" : "覆盖现有暂存？";
  const confirmDescription = () => {
    if (pending() === "push") {
      const count = view().pushCommits ?? view().ahead;
      return `将推送 ${count} 个提交到 ${remote()}；远程操作只在你确认后执行，不会自动触发。`;
    }
    return "新的暂存会覆盖现有暂存，原有暂存内容将不可恢复。";
  };

  return (
    <View testID="git-action-menu" class="flex w-full min-w-0 flex-col gap-1">
      <If when={!view().isRepo}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
          <Button
            label="Git ▾"
            variant="outline"
            size="sm"
            icon="git-branch"
            disabled
            accessibilityLabel="Git 操作菜单不可用"
            accessibilityHint={
              view().notRepoReason ?? "当前目录不是 Git 仓库"
            }
          />
          <Text class="font-mono text-[11px] text-muted-foreground">
            {view().notRepoReason ?? "当前目录不是 Git 仓库"}
          </Text>
        </View>
      </If>

      <If when={view().isRepo}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
          <DropdownMenu
            placement="bottom"
            align="start"
            contentClass="min-w-[280px]"
            trigger={
              <DropdownMenuTrigger
                label="Git ▾"
                accessibilityLabel="打开 Git 动作菜单"
              />
            }
          >
            <DropdownMenuItem
              label="Fetch"
              disabled={fetchReason() !== null}
              onSelect={() => runAction("fetch")}
            >
              <MenuNote
                text={fetchReason() ?? "获取远程更新"}
                badge={view().hasRemote ? remote() : null}
              />
            </DropdownMenuItem>
            <DropdownMenuItem
              label="Pull（仅 fast-forward）"
              disabled={pullReason() !== null}
              onSelect={() => runAction("pull")}
            >
              <MenuNote
                text={
                  pullReason() ??
                  `仅 fast-forward · ↓${view().behind}`
                }
              />
            </DropdownMenuItem>
            <DropdownMenuItem
              label="Push"
              disabled={pushReason() !== null}
              onSelect={() => runAction("push")}
            >
              <MenuNote
                text={
                  pushReason() ??
                  `将推送 ↑${view().pushCommits ?? view().ahead} 个提交`
                }
              />
            </DropdownMenuItem>
            <DropdownMenuItem
              label="Stash"
              disabled={stashReason() !== null}
              onSelect={() => runAction("stash")}
            >
              <MenuNote
                text={
                  stashReason() ??
                  (view().stashOverwrite === true
                    ? "覆盖现有暂存"
                    : "暂存当前改动")
                }
              />
            </DropdownMenuItem>
          </DropdownMenu>
          <Text class="font-mono text-[11px] tabular-nums text-muted-foreground">
            {`↑${view().ahead} ↓${view().behind}`}
          </Text>
          <If when={running() !== null}>
            <Text class="font-mono text-[11px] text-primary">
              {`[~] ${actionLabel(running())} 执行中…`}
            </Text>
          </If>
          <If when={(view().notice ?? "").length > 0}>
            <Text class="font-mono text-[11px] font-bold text-primary">
              {`[OK] ${view().notice ?? ""}`}
            </Text>
          </If>
          <If when={(view().error ?? "").length > 0}>
            <Text class="font-mono text-[11px] text-destructive">
              {`[ERR] ${view().error ?? ""}`}
            </Text>
          </If>
        </View>
      </If>

      <AlertDialog
        open={pending() !== null}
        onOpenChange={(event) => {
          if (!event.open) {
            pending.set(null);
          }
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle text={confirmTitle()} />
            <AlertDialogDescription text={confirmDescription()} />
          </AlertDialogHeader>
          <AlertDialogFooter>
            <Button
              label="取消"
              variant="ghost"
              size="sm"
              accessibilityLabel="取消 Git 动作"
              onPress={() => pending.set(null)}
            />
            <Button
              label={pending() === "push" ? "确认推送" : "确认覆盖"}
              variant={pending() === "stash" ? "destructive" : "default"}
              size="sm"
              accessibilityLabel={
                pending() === "push" ? "确认推送" : "确认覆盖暂存"
              }
              onPress={confirmPending}
            />
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </View>
  );
}

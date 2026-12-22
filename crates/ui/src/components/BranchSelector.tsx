import { Text, View } from "nsh";
import {
  Badge,
  Button,
  ListPicker,
  PixelIcon,
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

export interface BranchInfo {
  name: string;
  current?: boolean;
  ahead?: number | null;
  behind?: number | null;
  updatedLabel?: string | null;
  conflict?: boolean;
}

export interface BranchSelectorProps {
  branch: Readable<string | null>;
  branches?: Readable<BranchInfo[]>;
  dirty?: Readable<boolean>;
  ahead?: Readable<number | null>;
  behind?: Readable<number | null>;
  switching?: Readable<boolean>;
  error?: Readable<string | null>;
  canCreateBranch?: Readable<boolean>;
  canCreateWorktree?: Readable<boolean>;
  disabledReason?: Readable<string | null>;
  branchListReason?: Readable<string | null>;
  newBranchReason?: Readable<string | null>;
  newWorktreeReason?: Readable<string | null>;
  newBranchLabel?: string | null;
  newWorktreeLabel?: string | null;
  onSwitch?: (branch: string) => void;
  onCreateBranch?: () => void;
  onCreateWorktree?: () => void;
}

function branchMeta(branch: BranchInfo): string | null {
  const parts: string[] = [];
  if (branch.current === true) {
    parts.push("当前");
  }
  if (branch.ahead !== null && branch.ahead !== undefined && branch.ahead > 0) {
    parts.push(`ahead ${branch.ahead}`);
  }
  if (
    branch.behind !== null &&
    branch.behind !== undefined &&
    branch.behind > 0
  ) {
    parts.push(`behind ${branch.behind}`);
  }
  if ((branch.updatedLabel ?? "").length > 0) {
    parts.push(branch.updatedLabel ?? "");
  }
  return parts.length > 0 ? parts.join(" · ") : null;
}

export function BranchSelector(props: BranchSelectorProps) {
  const branch = () => read(props.branch);
  const branches = () => {
    const list = read(props.branches ?? []);
    const current = branch();
    if (!current) {
      return list;
    }
    if (list.some((item) => item.name === current)) {
      return list.map((item) => ({
        ...item,
        current: item.name === current,
      }));
    }
    return [{ name: current, current: true }, ...list];
  };
  const dirty = () => read(props.dirty ?? false);
  const ahead = () => read(props.ahead ?? null);
  const behind = () => read(props.behind ?? null);
  const switching = () => read(props.switching ?? false);
  const error = () => read(props.error ?? null);
  const disabledReason = () => read(props.disabledReason ?? null);
  const branchListReason = () => read(props.branchListReason ?? null);
  const newBranchReason = () => read(props.newBranchReason ?? null);
  const newWorktreeReason = () => read(props.newWorktreeReason ?? null);
  const canCreateBranch = () => read(props.canCreateBranch ?? true);
  const canCreateWorktree = () => read(props.canCreateWorktree ?? true);
  const aheadCount = () => ahead() ?? 0;
  const behindCount = () => behind() ?? 0;
  const showNewBranch = () =>
    props.onCreateBranch !== undefined || newBranchReason() !== null;
  const showNewWorktree = () =>
    props.onCreateWorktree !== undefined || newWorktreeReason() !== null;
  const items = () =>
    branches().map((entry) => {
      const isCurrent = entry.name === branch();
      const conflict = entry.conflict === true;
      const dirtyBlocked = dirty() && !isCurrent;
      const noCallback = !isCurrent && props.onSwitch === undefined;
      const hostBlocked = branchListReason() !== null;
      const blocked =
        conflict || dirtyBlocked || switching() || noCallback || hostBlocked;
      const reason =
        branchListReason() ??
        (conflict
          ? "冲突中，先解决再切换"
          : dirtyBlocked
            ? "需先提交或暂存"
            : switching()
              ? "正在切换分支..."
              : noCallback
                ? "宿主未提供分支切换回调"
                : null);
      return {
        id: entry.name,
        label: entry.name,
        description: isCurrent ? "当前分支" : branchMeta(entry) ?? undefined,
        meta: branchMeta(entry) ?? undefined,
        badge: isCurrent
          ? "当前"
          : conflict
            ? "[!] 冲突"
            : dirtyBlocked
              ? "[!] 需先提交"
              : undefined,
        disabled: blocked,
        disabledReason: reason ?? undefined,
      };
    });
  const switchTo = (name: string) => {
    if (name === branch() || switching() || branchListReason() !== null) {
      return;
    }
    const entry = branches().find((item) => item.name === name);
    if (!entry || entry.conflict === true || (dirty() && name !== branch())) {
      return;
    }
    props.onSwitch?.(name);
  };

  return (
    <View testID="branch-selector" class="min-w-0 max-w-full">
      <If when={(branch() ?? "").length > 0}>
        <Popover placement="bottom" align="start">
          <PopoverTrigger
            label={null}
            accessibilityLabel={`当前分支 ${branch()}。打开分支选择器。`}
            class="min-w-0 max-w-full cursor-pointer focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            <View
              class={`flex min-w-0 max-w-full cursor-pointer flex-row items-center gap-1.5 border bg-background px-2 py-1 hover:border-primary ${
                error() !== null ? "border-destructive" : "border-border"
              }`}
            >
              <PixelIcon
                name="git-branch"
                size="xs"
                tone={error() !== null ? "danger" : "muted"}
              />
              <Text class="min-w-0 max-w-[160px] truncate font-mono text-[11px] font-bold text-foreground">
                {branch() ?? ""}
              </Text>
              <If when={dirty()}>
                <Text class="shrink-0 font-mono text-[11px] font-bold text-primary">
                  [!]
                </Text>
              </If>
              <If when={aheadCount() > 0}>
                <Text class="shrink-0 font-mono text-[11px] tabular-nums text-muted-foreground">
                  {`↑${aheadCount()}`}
                </Text>
              </If>
              <If when={behindCount() > 0}>
                <Text class="shrink-0 font-mono text-[11px] tabular-nums text-muted-foreground">
                  {`↓${behindCount()}`}
                </Text>
              </If>
              <If when={switching()}>
                <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                  [~]
                </Text>
              </If>
              <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                ▾
              </Text>
            </View>
          </PopoverTrigger>
          <PopoverContent contentClass="w-[360px]">
            <View class="flex w-full min-w-0 flex-col gap-2">
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center justify-between gap-2">
                <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                  {branchListReason() === null
                    ? ":: 切换分支"
                    : ":: 分支（切换不可用）"}
                </Text>
                <If when={dirty()}>
                  <Badge label="[!] 工作区未提交" variant="outline" />
                </If>
              </View>
              <ListPicker
                items={items()}
                value={branch()}
                loading={switching()}
                disabled={switching() || branchListReason() !== null}
                filterable
                favoritesEnabled={false}
                placeholder="搜索分支..."
                emptyLabel="没有可用分支"
                noResultsLabel="没有匹配“{query}”的分支"
                accessibilityLabel="分支列表"
                onSelect={(event) => switchTo(event.id)}
              />
              <If when={dirty()}>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  脏工作区不能悄悄切换；其余分支需先提交或暂存。
                </Text>
              </If>
              <If when={branchListReason() !== null}>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  {branchListReason() ?? ""}
                </Text>
              </If>
              <If when={showNewBranch()}>
                <Button
                  label={props.newBranchLabel ?? "＋ 新建分支…"}
                  variant="ghost"
                  size="xs"
                  icon="plus"
                  disabled={
                    !canCreateBranch() ||
                    newBranchReason() !== null ||
                    switching()
                  }
                  accessibilityLabel="新建分支"
                  accessibilityHint={
                    newBranchReason() ??
                    (!canCreateBranch()
                      ? "宿主未提供分支创建能力。"
                      : undefined)
                  }
                  onPress={props.onCreateBranch}
                />
                <If when={newBranchReason() !== null || !canCreateBranch()}>
                  <Text class="font-mono text-[11px] text-muted-foreground">
                    {newBranchReason() ??
                      "新建分支不可用：宿主未提供分支创建能力。"}
                  </Text>
                </If>
              </If>
              <If when={showNewWorktree()}>
                <Button
                  label={props.newWorktreeLabel ?? "[WT] 新建工作树 隔离文件"}
                  variant="ghost"
                  size="xs"
                  icon="git-branch"
                  disabled={
                    !canCreateWorktree() ||
                    newWorktreeReason() !== null ||
                    switching()
                  }
                  accessibilityLabel="新建工作树"
                  accessibilityHint={
                    newWorktreeReason() ??
                    (!canCreateWorktree()
                      ? "宿主未提供工作树能力。"
                      : undefined)
                  }
                  onPress={props.onCreateWorktree}
                />
                <If
                  when={
                    newWorktreeReason() !== null || !canCreateWorktree()
                  }
                >
                  <Text class="font-mono text-[11px] text-muted-foreground">
                    {newWorktreeReason() ??
                      "新建工作树不可用：宿主未提供工作树能力。"}
                  </Text>
                </If>
              </If>
            </View>
          </PopoverContent>
        </Popover>
      </If>
      <If when={error() !== null}>
        <Text class="mt-1 font-mono text-[11px] font-bold text-destructive">
          {`[!] 切换失败：${error()} · 仍留在 ${branch() ?? "原分支"}`}
        </Text>
      </If>
      <If when={disabledReason() !== null}>
        <Text class="mt-1 font-mono text-[11px] text-muted-foreground">
          {disabledReason() ?? ""}
        </Text>
      </If>
    </View>
  );
}

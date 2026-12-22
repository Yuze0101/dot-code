import { Text, View } from "nsh";
import { t } from "nsh/i18n";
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
    parts.push(t("components.branch_selector.current"));
  }
  if (branch.ahead !== null && branch.ahead !== undefined && branch.ahead > 0) {
    parts.push(
      t("components.branch_selector.meta_ahead", { count: branch.ahead }),
    );
  }
  if (
    branch.behind !== null &&
    branch.behind !== undefined &&
    branch.behind > 0
  ) {
    parts.push(
      t("components.branch_selector.meta_behind", { count: branch.behind }),
    );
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
          ? t("components.branch_selector.reason_conflict")
          : dirtyBlocked
            ? t("components.branch_selector.reason_dirty")
            : switching()
              ? t("components.branch_selector.reason_switching")
              : noCallback
                ? t("components.branch_selector.reason_no_callback")
                : null);
      return {
        id: entry.name,
        label: entry.name,
        description: isCurrent
          ? t("components.branch_selector.description_current")
          : branchMeta(entry) ?? undefined,
        meta: branchMeta(entry) ?? undefined,
        badge: isCurrent
          ? t("components.branch_selector.current")
          : conflict
            ? t("components.branch_selector.badge_conflict")
            : dirtyBlocked
              ? t("components.branch_selector.badge_dirty")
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
            accessibilityLabel={t(
              "components.branch_selector.trigger_accessible",
              { branch: branch() ?? "" },
            )}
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
                    ? t("components.branch_selector.header")
                    : t("components.branch_selector.header_unavailable")}
                </Text>
                <If when={dirty()}>
                  <Badge
                    label={t("components.branch_selector.dirty_badge")}
                    variant="outline"
                  />
                </If>
              </View>
              <ListPicker
                items={items()}
                value={branch()}
                loading={switching()}
                disabled={switching() || branchListReason() !== null}
                filterable
                favoritesEnabled={false}
                placeholder={t("components.branch_selector.search_placeholder")}
                emptyLabel={t("components.branch_selector.empty_label")}
                noResultsLabel={t("components.branch_selector.no_results", {
                  query: "{query}",
                })}
                accessibilityLabel={t(
                  "components.branch_selector.list_accessible",
                )}
                onSelect={(event) => switchTo(event.id)}
              />
              <If when={dirty()}>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  {t("components.branch_selector.dirty_hint")}
                </Text>
              </If>
              <If when={branchListReason() !== null}>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  {branchListReason() ?? ""}
                </Text>
              </If>
              <If when={showNewBranch()}>
                <Button
                  label={
                    props.newBranchLabel ??
                    t("components.branch_selector.new_branch_default")
                  }
                  variant="ghost"
                  size="xs"
                  icon="plus"
                  disabled={
                    !canCreateBranch() ||
                    newBranchReason() !== null ||
                    switching()
                  }
                  accessibilityLabel={t(
                    "components.branch_selector.new_branch_accessible",
                  )}
                  accessibilityHint={
                    newBranchReason() ??
                    (!canCreateBranch()
                      ? t("components.branch_selector.new_branch_no_capability")
                      : undefined)
                  }
                  onPress={props.onCreateBranch}
                />
                <If when={newBranchReason() !== null || !canCreateBranch()}>
                  <Text class="font-mono text-[11px] text-muted-foreground">
                    {newBranchReason() ??
                      t("components.branch_selector.new_branch_unavailable")}
                  </Text>
                </If>
              </If>
              <If when={showNewWorktree()}>
                <Button
                  label={
                    props.newWorktreeLabel ??
                    t("components.branch_selector.new_worktree_default")
                  }
                  variant="ghost"
                  size="xs"
                  icon="git-branch"
                  disabled={
                    !canCreateWorktree() ||
                    newWorktreeReason() !== null ||
                    switching()
                  }
                  accessibilityLabel={t(
                    "components.branch_selector.new_worktree_accessible",
                  )}
                  accessibilityHint={
                    newWorktreeReason() ??
                    (!canCreateWorktree()
                      ? t("components.branch_selector.new_worktree_no_capability")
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
                      t("components.branch_selector.new_worktree_unavailable")}
                  </Text>
                </If>
              </If>
            </View>
          </PopoverContent>
        </Popover>
      </If>
      <If when={error() !== null}>
        <Text class="mt-1 font-mono text-[11px] font-bold text-destructive">
          {t("components.branch_selector.switch_failed", {
            error: error() ?? "",
            branch: branch() ?? t("components.branch_selector.original_branch"),
          })}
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

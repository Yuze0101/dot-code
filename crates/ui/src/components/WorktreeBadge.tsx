import { cleanup, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { localizeHostMessage } from "../host-messages";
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
      return localizeHostMessage(
        worktree()?.mergeReason,
        t("components.worktree_badge.cannot_merge"),
      );
    }
    if (worktree()?.dirty === true) {
      return t("components.worktree_badge.merge_dirty_reason");
    }
    if (busy()) {
      return t("components.worktree_badge.operation_in_progress");
    }
    if (props.onMerge === undefined) {
      return t("components.worktree_badge.no_merge_callback");
    }
    return null;
  };
  const removeReason = () => {
    const runningCount = worktree()?.runningSessions ?? 0;
    if (runningCount > 0) {
      return t(
        runningCount === 1
          ? "components.worktree_badge.running_sessions_one"
          : "components.worktree_badge.running_sessions_other",
        { count: runningCount },
      );
    }
    if (busy()) {
      return t("components.worktree_badge.operation_in_progress");
    }
    if (worktree()?.canRemove === false) {
      return localizeHostMessage(
        worktree()?.removeReason,
        t("components.worktree_badge.cannot_remove"),
      );
    }
    if (props.onRemove === undefined) {
      return t("components.worktree_badge.no_remove_callback");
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
            accessibilityLabel={t(
              "components.worktree_badge.trigger_accessible",
              {
                branch: worktree()?.branch ?? "",
                path: worktree()?.path ?? "",
              },
            )}
            class="min-w-0 max-w-full cursor-pointer focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            <View class="flex min-w-0 max-w-full cursor-pointer flex-row items-center gap-2 border border-border bg-card px-2 py-1 hover:border-foreground">
              <Text class="shrink-0 font-mono text-meta font-bold text-accent-foreground">
                [WT]
              </Text>
              <PixelIcon name="git-branch" size="xs" tone="muted" />
              <Text class="min-w-0 max-w-40 truncate font-mono text-meta font-bold text-foreground">
                {worktree()?.branch ?? ""}
              </Text>
              <Text class="min-w-0 max-w-38 truncate font-mono text-meta text-muted-foreground">
                {shortPath()}
              </Text>
              <If when={worktree()?.dirty === true}>
                <Text class="shrink-0 font-mono text-meta font-bold text-destructive">
                  {t("components.worktree_badge.dirty_badge")}
                </Text>
              </If>
            </View>
          </PopoverTrigger>
          <PopoverContent contentClass="w-95">
            <View class="flex w-full min-w-0 flex-col gap-2">
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center justify-between gap-2">
                <Text class="font-mono text-meta font-bold text-muted-foreground">
                  {t("components.worktree_badge.popover_heading")}
                </Text>
                <If when={worktree()?.dirty === true}>
                  <Text class="font-mono text-meta font-bold text-destructive">
                    {`[!] ${localizeHostMessage(
                      worktree()?.dirtyLabel,
                      t("components.worktree_badge.dirty_fallback"),
                    )}`}
                  </Text>
                </If>
              </View>
              <View class="flex w-full min-w-0 flex-row items-start gap-2">
                <Text class="min-w-0 flex-1 font-mono text-meta text-foreground">
                  {worktree()?.path ?? ""}
                </Text>
                <Button
                  label={
                    copied()
                      ? t("components.worktree_badge.copied")
                      : t("components.worktree_badge.copy")
                  }
                  variant="ghost"
                  size="xs"
                  icon="copy"
                  disabled={props.onCopyPath === undefined}
                  accessibilityLabel={t(
                    "components.worktree_badge.copy_path_accessible",
                  )}
                  accessibilityHint={
                    props.onCopyPath === undefined
                      ? t("components.worktree_badge.no_copy_callback")
                      : undefined
                  }
                  onPress={copyPath}
                />
              </View>
              <If when={copied()}>
                <Text class="font-mono text-meta font-bold text-accent-foreground">
                  {t("components.worktree_badge.copied_path")}
                </Text>
              </If>
              <If when={worktree()?.merging === true}>
                <Text class="font-mono text-meta text-accent-foreground">
                  {t("components.worktree_badge.merging")}
                </Text>
              </If>
              <If when={worktree()?.removing === true}>
                <Text class="font-mono text-meta text-accent-foreground">
                  {t("components.worktree_badge.removing")}
                </Text>
              </If>
              <If when={(worktree()?.notice ?? "").length > 0}>
                <Text class="font-mono text-meta font-bold text-accent-foreground">
                  {`[OK] ${localizeHostMessage(worktree()?.notice)}`}
                </Text>
              </If>
              <If when={(worktree()?.error ?? "").length > 0}>
                <Text class="font-mono text-meta text-destructive">
                  {`[ERR] ${localizeHostMessage(worktree()?.error)}`}
                </Text>
              </If>
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-t border-border pt-2">
                <Button
                  label={t("components.worktree_badge.merge_into_main")}
                  variant="default"
                  size="xs"
                  icon="git-merge"
                  disabled={mergeReason() !== null}
                  accessibilityLabel={t(
                    "components.worktree_badge.merge_into_main",
                  )}
                  accessibilityHint={mergeReason() ?? undefined}
                  onPress={props.onMerge}
                />
                <Button
                  label={t("components.worktree_badge.remove_worktree")}
                  variant="destructive"
                  size="xs"
                  icon="trash"
                  disabled={removeReason() !== null}
                  accessibilityLabel={t(
                    "components.worktree_badge.remove_worktree",
                  )}
                  accessibilityHint={removeReason() ?? undefined}
                  onPress={() => confirmRemove.set(true)}
                />
              </View>
              <If when={mergeReason() !== null || removeReason() !== null}>
                <Text class="font-mono text-meta text-muted-foreground">
                  {[
                    mergeReason() !== null
                      ? t("components.worktree_badge.merge_unavailable_reason", {
                          reason: mergeReason() ?? "",
                        })
                      : null,
                    removeReason() !== null
                      ? t(
                          "components.worktree_badge.remove_unavailable_reason",
                          {
                            reason: removeReason() ?? "",
                          },
                        )
                      : null,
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
            <AlertDialogTitle
              text={t("components.worktree_badge.remove_title")}
            />
            <AlertDialogDescription
              text={t(
                worktree()?.dirty === true
                  ? "components.worktree_badge.remove_description_dirty"
                  : "components.worktree_badge.remove_description_clean",
                {
                  path:
                    worktree()?.path ??
                    t("components.worktree_badge.worktree_directory"),
                },
              )}
            />
          </AlertDialogHeader>
          <AlertDialogFooter>
            <Button
              label={t("components.worktree_badge.cancel")}
              icon="close"
              variant="ghost"
              size="sm"
              accessibilityLabel={t(
                "components.worktree_badge.cancel_remove_accessible",
              )}
              onPress={() => confirmRemove.set(false)}
            />
            <Button
              label={t("components.worktree_badge.confirm_remove")}
              icon="trash"
              variant="destructive"
              size="sm"
              accessibilityLabel={t(
                "components.worktree_badge.confirm_remove_accessible",
              )}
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

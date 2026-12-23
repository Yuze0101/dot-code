import { signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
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
      return t("components.git_action_menu.action.fetch");
    case "pull":
      return t("components.git_action_menu.action.pull");
    case "push":
      return t("components.git_action_menu.action.push");
    case "stash":
      return t("components.git_action_menu.action.stash");
    default:
      return "";
  }
}

function MenuNote(props: { text: string; badge?: string | null }) {
  return (
    <View class="ml-auto flex flex-row items-center gap-2">
      <If when={(props.badge ?? "").length > 0}>
        <Badge label={props.badge ?? ""} variant="outline" />
      </If>
      <Text class="font-mono text-meta text-muted-foreground">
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
      return view().readOnlyReason ?? t("components.git_action_menu.read_only");
    }
    if (!view().hasRemote) {
      return t("components.git_action_menu.no_remote");
    }
    if (running() !== null) {
      return t("components.git_action_menu.in_progress");
    }
    if (props.onFetch === undefined) {
      return t("components.git_action_menu.no_fetch_callback");
    }
    return null;
  };
  const pullReason = () => {
    if (readOnly()) {
      return view().readOnlyReason ?? t("components.git_action_menu.read_only");
    }
    if (!view().hasRemote) {
      return t("components.git_action_menu.no_remote");
    }
    if (running() !== null) {
      return t("components.git_action_menu.in_progress");
    }
    if (view().canFastForwardPull === false) {
      return (
        view().pullReason ??
        t("components.git_action_menu.pull_needs_rebase_merge")
      );
    }
    if ((view().pullReason ?? "").length > 0) {
      return view().pullReason ?? null;
    }
    if (props.onPull === undefined) {
      return t("components.git_action_menu.no_pull_callback");
    }
    return null;
  };
  const pushReason = () => {
    if (readOnly()) {
      return view().readOnlyReason ?? t("components.git_action_menu.read_only");
    }
    if (!view().hasRemote) {
      return t("components.git_action_menu.no_remote");
    }
    if (running() !== null) {
      return t("components.git_action_menu.in_progress");
    }
    if (props.onPush === undefined) {
      return t("components.git_action_menu.no_push_callback");
    }
    return null;
  };
  const stashReason = () => {
    if (readOnly()) {
      return view().readOnlyReason ?? t("components.git_action_menu.read_only");
    }
    if (running() !== null) {
      return t("components.git_action_menu.in_progress");
    }
    if (view().dirty === false) {
      return t("components.git_action_menu.nothing_to_stash");
    }
    if (props.onStash === undefined) {
      return t("components.git_action_menu.no_stash_callback");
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
    pending() === "push"
      ? t("components.git_action_menu.confirm_push_title")
      : t("components.git_action_menu.confirm_stash_title");
  const confirmDescription = () => {
    if (pending() === "push") {
      const count = view().pushCommits ?? view().ahead;
      return t(
        count === 1
          ? "components.git_action_menu.confirm_push_description_one"
          : "components.git_action_menu.confirm_push_description_other",
        { count, remote: remote() },
      );
    }
    return t("components.git_action_menu.confirm_stash_description");
  };

  return (
    <View testID="git-action-menu" class="flex w-full min-w-0 flex-col gap-1">
      <If when={!view().isRepo}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
          <Button
            label={t("components.git_action_menu.trigger")}
            variant="outline"
            size="sm"
            icon="git-branch"
            disabled
            accessibilityLabel={t(
              "components.git_action_menu.git_menu_unavailable_accessible",
            )}
            accessibilityHint={
              view().notRepoReason ??
              t("components.git_action_menu.not_git_repo")
            }
          />
          <Text class="font-mono text-meta text-muted-foreground">
            {view().notRepoReason ??
              t("components.git_action_menu.not_git_repo")}
          </Text>
        </View>
      </If>

      <If when={view().isRepo}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
          <DropdownMenu
            placement="bottom"
            align="start"
            contentClass="min-w-70"
            trigger={
              <DropdownMenuTrigger
                label={t("components.git_action_menu.trigger")}
                accessibilityLabel={t(
                  "components.git_action_menu.open_git_menu_accessible",
                )}
              />
            }
          >
            <DropdownMenuItem
              label={t("components.git_action_menu.action.fetch")}
              disabled={fetchReason() !== null}
              onSelect={() => runAction("fetch")}
            >
              <MenuNote
                text={fetchReason() ?? t("components.git_action_menu.fetch_note")}
                badge={view().hasRemote ? remote() : null}
              />
            </DropdownMenuItem>
            <DropdownMenuItem
              label={t("components.git_action_menu.pull_fast_forward_label")}
              disabled={pullReason() !== null}
              onSelect={() => runAction("pull")}
            >
              <MenuNote
                text={
                  pullReason() ??
                  t("components.git_action_menu.pull_note", {
                    behind: view().behind,
                  })
                }
              />
            </DropdownMenuItem>
            <DropdownMenuItem
              label={t("components.git_action_menu.action.push")}
              disabled={pushReason() !== null}
              onSelect={() => runAction("push")}
            >
              <MenuNote
                text={
                  pushReason() ??
                  t(
                    (view().pushCommits ?? view().ahead) === 1
                      ? "components.git_action_menu.push_note_one"
                      : "components.git_action_menu.push_note_other",
                    { count: view().pushCommits ?? view().ahead },
                  )
                }
              />
            </DropdownMenuItem>
            <DropdownMenuItem
              label={t("components.git_action_menu.action.stash")}
              disabled={stashReason() !== null}
              onSelect={() => runAction("stash")}
            >
              <MenuNote
                text={
                  stashReason() ??
                  (view().stashOverwrite === true
                    ? t("components.git_action_menu.stash_overwrite_note")
                    : t("components.git_action_menu.stash_note"))
                }
              />
            </DropdownMenuItem>
          </DropdownMenu>
          <Text class="font-mono text-meta tabular-nums text-muted-foreground">
            {`↑${view().ahead} ↓${view().behind}`}
          </Text>
          <If when={running() !== null}>
            <Text class="font-mono text-meta text-accent-foreground">
              {t("components.git_action_menu.running_action", {
                action: actionLabel(running()),
              })}
            </Text>
          </If>
          <If when={(view().notice ?? "").length > 0}>
            <Text class="font-mono text-meta font-bold text-accent-foreground">
              {`[OK] ${view().notice ?? ""}`}
            </Text>
          </If>
          <If when={(view().error ?? "").length > 0}>
            <Text class="font-mono text-meta text-destructive">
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
              label={t("components.git_action_menu.cancel")}
              icon="close"
              variant="ghost"
              size="sm"
              accessibilityLabel={t(
                "components.git_action_menu.cancel_git_action_accessible",
              )}
              onPress={() => pending.set(null)}
            />
            <Button
              label={
                pending() === "push"
                  ? t("components.git_action_menu.confirm_push")
                  : t("components.git_action_menu.confirm_overwrite")
              }
              icon="check"
              variant={pending() === "stash" ? "destructive" : "default"}
              size="sm"
              accessibilityLabel={
                pending() === "push"
                  ? t("components.git_action_menu.confirm_push")
                  : t(
                      "components.git_action_menu.confirm_stash_overwrite_accessible",
                    )
              }
              onPress={confirmPending}
            />
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </View>
  );
}

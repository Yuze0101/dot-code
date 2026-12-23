import { effect, keymap, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Button, Textarea } from "nsh-glyph";
import { read, type Readable } from "./shared";

export interface CommitView {
  isRepo?: boolean;
  notRepoReason?: string | null;
  stagedCount: number;
  additions: number;
  deletions: number;
  unstagedCount?: number;
  conflict?: boolean;
  submitting?: boolean;
  error?: string | null;
  notice?: string | null;
  canUndo?: boolean;
  undoExpired?: boolean;
  undoReason?: string | null;
}

export interface CommitBoxProps {
  view: Readable<CommitView>;
  message?: Readable<string>;
  onMessageChange?: (value: string) => void;
  onSubmit?: (message: string) => void;
  onUndo?: () => void;
  onUnstage?: () => void;
  onViewUnstaged?: () => void;
}

export function CommitBox(props: CommitBoxProps) {
  const view = () => read(props.view);
  const ownMessage = signal("");
  const message = () => read(props.message ?? ownMessage());
  const focused = signal(false);
  const firstLine = () => message().split("\n")[0] ?? "";
  const overlong = () => firstLine().length > 72;
  const submitting = () => view().submitting === true;
  const isRepo = () => view().isRepo !== false;
  const blockedReason = () => {
    if (!isRepo()) {
      return view().notRepoReason ?? t("components.commit_box.not_repo");
    }
    if (view().conflict === true) {
      return t("components.commit_box.conflict_reason");
    }
    if (view().stagedCount <= 0) {
      return t("components.commit_box.nothing_staged");
    }
    if (message().trim().length === 0) {
      return t("components.commit_box.message_required");
    }
    if (submitting()) {
      return t("components.commit_box.submitting_reason");
    }
    return null;
  };
  const setMessage = (value: string) => {
    if (props.message === undefined) {
      ownMessage.set(value);
    }
    props.onMessageChange?.(value);
  };
  const submit = () => {
    if (blockedReason() !== null) {
      return;
    }
    props.onSubmit?.(message().trim());
  };
  effect(() =>
    keymap.bind(
      "mod+enter",
      () => {
        if (focused()) {
          submit();
        }
      },
      { when: "always" },
    ),
  );

  return (
    <View testID="commit-box" class="flex w-full min-w-0 flex-col">
      <If when={!isRepo()}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-t border-b border-border px-1 py-2">
          <Text class="font-mono text-meta font-bold text-foreground">
            {t("components.commit_box.heading")}
          </Text>
          <Button
            label={t("components.commit_box.submit")}
            icon="git-commit"
            variant="default"
            size="sm"
            disabled
            accessibilityLabel={t(
              "components.commit_box.submit_unavailable_accessible",
            )}
            accessibilityHint={blockedReason() ?? undefined}
          />
          <Text class="font-mono text-meta text-muted-foreground">
            {blockedReason() ?? ""}
          </Text>
        </View>
      </If>

      <If when={isRepo()}>
        <View class="flex w-full min-w-0 flex-col gap-2 border-t border-b border-border px-1 py-2">
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
            <Text class="font-mono text-body font-bold text-foreground">
              {t("components.commit_box.heading")}
            </Text>
            <Text class="font-mono text-meta tabular-nums text-muted-foreground">
              {t("components.commit_box.staged_count", {
                count: view().stagedCount,
              })}
            </Text>
            <Text class="font-mono text-meta tabular-nums text-accent-foreground">
              {`+${view().additions}`}
            </Text>
            <Text class="font-mono text-meta tabular-nums text-destructive">
              {`−${view().deletions}`}
            </Text>
            <If when={props.onUnstage !== undefined && view().stagedCount > 0}>
              <Button
                label={t("components.commit_box.unstage")}
                icon="undo"
                variant="ghost"
                size="xs"
                disabled={submitting()}
                accessibilityLabel={t("components.commit_box.unstage_accessible")}
                onPress={props.onUnstage}
              />
            </If>
          </View>

          <Textarea
            value={message()}
            placeholder={t("components.commit_box.message_placeholder")}
            disabled={submitting()}
            invalid={overlong() || view().conflict === true}
            accessibilityLabel={t(
              "components.commit_box.message_accessible",
            )}
            class="w-full min-h-20"
            onFocus={() => focused.set(true)}
            onBlur={() => focused.set(false)}
            onChange={(event) => setMessage(event.value)}
          />
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
            <If when={firstLine().length > 0}>
              <Text
                class={`font-mono text-meta tabular-nums ${
                  overlong() ? "text-destructive" : "text-muted-foreground"
                }`}
              >
                {`${firstLine().length}/72`}
              </Text>
            </If>
            <If when={overlong()}>
              <Text class="font-mono text-meta text-destructive">
                {t("components.commit_box.overlong_warning", {
                  length: firstLine().length,
                })}
              </Text>
            </If>
            <View class="flex-1" />
            <Text class="font-mono text-meta text-muted-foreground">
              {t("components.commit_box.shortcut_hint")}
            </Text>
          </View>

          <If when={(view().unstagedCount ?? 0) > 0}>
            <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 border-l-primary bg-card p-2">
              <Text class="shrink-0 font-mono text-meta font-bold text-accent-foreground">
                [~]
              </Text>
              <Text class="min-w-0 flex-1 font-mono text-meta text-foreground">
                {t(
                  (view().unstagedCount ?? 0) === 1
                    ? "components.commit_box.unstaged_note_one"
                    : "components.commit_box.unstaged_note_other",
                  { count: view().unstagedCount ?? 0 },
                )}
              </Text>
              <Button
                label={t("components.commit_box.view")}
                variant="ghost"
                size="xs"
                icon="eye"
                disabled={props.onViewUnstaged === undefined}
                accessibilityLabel={t(
                  "components.commit_box.view_unstaged_accessible",
                )}
                accessibilityHint={
                  props.onViewUnstaged === undefined
                    ? t("components.commit_box.no_view_callback")
                    : undefined
                }
                onPress={props.onViewUnstaged}
              />
              <If when={props.onViewUnstaged === undefined}>
                <Text class="font-mono text-meta text-muted-foreground">
                  {t("components.commit_box.view_unavailable")}
                </Text>
              </If>
            </View>
          </If>

          <If when={view().conflict === true}>
            <Text class="font-mono text-meta text-destructive">
              {t("components.commit_box.conflict_warning")}
            </Text>
          </If>

          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
            <Button
              label={
                submitting()
                  ? t("components.commit_box.submitting")
                  : t("components.commit_box.submit")
              }
              variant="default"
              size="sm"
              icon="git-commit"
              disabled={blockedReason() !== null}
              accessibilityLabel={t("components.commit_box.submit")}
              accessibilityHint={blockedReason() ?? undefined}
              onPress={submit}
            />
            <If when={blockedReason() !== null && !submitting()}>
              <Text class="font-mono text-meta text-muted-foreground">
                {blockedReason() ?? ""}
              </Text>
            </If>
          </View>

          <If when={(view().error ?? "").length > 0}>
            <Text class="w-full font-mono text-meta text-destructive">
              {`[!] ${view().error ?? ""}`}
            </Text>
          </If>

          <If when={(view().notice ?? "").length > 0}>
            <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-t border-border pt-2">
              <Text class="font-mono text-meta font-bold text-accent-foreground">
                {`[OK] ${view().notice ?? ""}`}
              </Text>
              <View class="flex-1" />
              <If when={view().canUndo === true && props.onUndo !== undefined}>
                <Button
                  label={t("components.commit_box.undo_commit")}
                  variant="outline"
                  size="xs"
                  icon="undo"
                  accessibilityLabel={t("components.commit_box.undo_commit")}
                  onPress={props.onUndo}
                />
              </If>
              <If when={view().canUndo !== true || props.onUndo === undefined}>
                <Text class="font-mono text-meta text-muted-foreground">
                  {view().undoExpired === true
                    ? t("components.commit_box.undo_expired")
                    : t("components.commit_box.undo_unavailable", {
                        reason:
                          view().undoReason ??
                          t("components.commit_box.no_undo_callback"),
                      })}
                </Text>
              </If>
            </View>
          </If>
        </View>
      </If>
    </View>
  );
}

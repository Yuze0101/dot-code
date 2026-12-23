import { linkedSignal, signal, Text, View } from "nsh";
import { Dialog as ModalDialog } from "nsh/base";
import { t } from "nsh/i18n";
import {
  Button,
  DialogBody,
  DialogFooter,
  DialogHeader,
  Input,
  RadioGroup,
  RadioGroupItem,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

export type ForkScope = "all" | "from_message";
export type ForkDestination = "current" | "worktree";

export interface ForkRequest {
  scope: ForkScope;
  name: string;
  destination: ForkDestination;
}

export interface SessionForkDialogProps {
  open: Readable<boolean>;
  message?: Readable<string | null>;
  defaultName?: Readable<string>;
  isGitRepo?: Readable<boolean>;
  worktreeReason?: Readable<string | null>;
  submitting?: Readable<boolean>;
  error?: Readable<string | null>;
  onOpenChange?: (open: boolean) => void;
  onSubmit?: (request: ForkRequest) => void;
}

export function SessionForkDialog(props: SessionForkDialogProps) {
  const open = () => read(props.open);
  const message = () => (read(props.message ?? null) ?? "").trim();
  const submitting = () => read(props.submitting ?? false);
  const error = () => read(props.error ?? null);
  const isGitRepo = () => read(props.isGitRepo ?? true);
  const worktreeReason = () =>
    read(props.worktreeReason ?? null) ??
    t("components.session_fork_dialog.not_git_repo");
  const scope = linkedSignal<ForkScope>(() => {
    open();
    return "from_message";
  });
  const name = linkedSignal<string>(() => {
    open();
    return read(props.defaultName ?? "new-session");
  });
  const destination = linkedSignal<ForkDestination>(() => {
    open();
    return "current";
  });
  const showFull = signal(false);
  const nameEmpty = () => name().trim().length === 0;
  const effectiveDestination = () =>
    !isGitRepo() && destination() === "worktree" ? "current" : destination();
  const submit = () => {
    if (nameEmpty() || submitting()) {
      return;
    }
    props.onSubmit?.({
      scope: scope(),
      name: name().trim(),
      destination: effectiveDestination(),
    });
  };

  return (
    <ModalDialog
      open={open() && message().length > 0}
      animation="fade"
      role="dialog"
      accessibilityLabel={t("components.session_fork_dialog.title")}
      accessibilityDescription={t("components.session_fork_dialog.description")}
      class="pointer-events-none fixed inset-0 z-50 flex items-center justify-center p-4"
      backdropClass="fixed inset-0 z-50 bg-muted-foreground/50"
      onOpenChange={(event) => props.onOpenChange?.(event.open)}
    >
      <View
        testID="session-fork-dialog"
        class="pointer-events-auto relative z-50 flex max-h-full min-h-0 w-full max-w-dialog flex-col gap-4 overflow-hidden border border-border bg-background p-6 font-mono text-foreground outline-none"
      >
        <View class="flex w-full min-w-0 flex-col gap-3">
          <DialogHeader>
            <Text class="font-display text-heading font-bold tracking-tight">
              {t("components.session_fork_dialog.title")}
            </Text>
            <Text class="font-mono text-body leading-relaxed text-muted-foreground">
              {t("components.session_fork_dialog.description")}
            </Text>
          </DialogHeader>
          <DialogBody
            size="md"
            accessibilityLabel={t(
              "components.session_fork_dialog.options_accessible",
            )}
          >
            <View class="flex w-full min-w-0 flex-col gap-3">
              <View class="flex w-full min-w-0 flex-col gap-1 border-l-2 border-l-border bg-secondary px-3 py-2">
                <View class="flex w-full min-w-0 flex-row items-center gap-2">
                  <Text class="min-w-0 flex-1 truncate font-mono text-meta text-muted-foreground">
                    {message().replace(/\s+/g, " ")}
                  </Text>
                  <Button
                    label={
                      showFull()
                        ? t("components.session_fork_dialog.collapse")
                        : t("components.session_fork_dialog.view_full")
                    }
                    icon={showFull() ? "chevron-up" : "chevron-down"}
                    variant="ghost"
                    size="xs"
                    accessibilityLabel={
                      showFull()
                        ? t(
                            "components.session_fork_dialog.collapse_source_accessible",
                          )
                        : t(
                            "components.session_fork_dialog.view_full_source_accessible",
                          )
                    }
                    onPress={() => showFull.set(!showFull())}
                  />
                </View>
                <If when={showFull()}>
                  <Text class="w-full font-mono text-body leading-relaxed text-foreground">
                    {message()}
                  </Text>
                </If>
              </View>

              <View class="flex w-full min-w-0 flex-col gap-1">
                <Text class="font-mono text-meta font-bold text-muted-foreground">
                  {t("components.session_fork_dialog.scope_heading")}
                </Text>
                <RadioGroup
                  value={scope()}
                  accessibilityLabel={t(
                    "components.session_fork_dialog.scope_accessible",
                  )}
                  onValueChange={(event) =>
                    scope.set(event.value as ForkScope)
                  }
                >
                  <RadioGroupItem
                    value="all"
                    label={t("components.session_fork_dialog.scope_all_label")}
                    disabled={submitting()}
                  >
                    <Text class="font-mono text-meta font-normal text-muted-foreground">
                      {t(
                        "components.session_fork_dialog.scope_all_description",
                      )}
                    </Text>
                  </RadioGroupItem>
                  <RadioGroupItem
                    value="from_message"
                    label={t(
                      "components.session_fork_dialog.scope_from_message_label",
                    )}
                    disabled={submitting()}
                  >
                    <Text class="font-mono text-meta font-normal text-muted-foreground">
                      {t(
                        "components.session_fork_dialog.scope_from_message_description",
                      )}
                    </Text>
                  </RadioGroupItem>
                </RadioGroup>
              </View>

              <View class="flex w-full min-w-0 flex-col gap-1">
                <Text class="font-mono text-meta font-bold text-muted-foreground">
                  {t("components.session_fork_dialog.name_heading")}
                </Text>
                <Input
                  value={name()}
                  placeholder={read(props.defaultName ?? "new-session")}
                  disabled={submitting()}
                  invalid={nameEmpty()}
                  accessibilityLabel={t(
                    "components.session_fork_dialog.name_accessible",
                  )}
                  onChange={(event) => name.set(event.value)}
                />
                <If when={nameEmpty()}>
                  <Text class="font-mono text-meta text-destructive">
                    {t("components.session_fork_dialog.name_empty")}
                  </Text>
                </If>
              </View>

              <View class="flex w-full min-w-0 flex-col gap-1">
                <Text class="font-mono text-meta font-bold text-muted-foreground">
                  {t("components.session_fork_dialog.destination_heading")}
                </Text>
                <RadioGroup
                  value={effectiveDestination()}
                  accessibilityLabel={t(
                    "components.session_fork_dialog.destination_accessible",
                  )}
                  onValueChange={(event) =>
                    destination.set(event.value as ForkDestination)
                  }
                >
                  <RadioGroupItem
                    value="current"
                    label={t(
                      "components.session_fork_dialog.destination_current",
                    )}
                    disabled={submitting()}
                  />
                  <RadioGroupItem
                    value="worktree"
                    label={t(
                      "components.session_fork_dialog.destination_worktree",
                    )}
                    disabled={submitting() || !isGitRepo()}
                  />
                </RadioGroup>
                <If when={!isGitRepo()}>
                  <Text class="font-mono text-meta text-muted-foreground">
                    {t("components.session_fork_dialog.worktree_unavailable", {
                      reason: worktreeReason(),
                    })}
                  </Text>
                </If>
              </View>

              <If when={(error() ?? "").length > 0}>
                <Text class="w-full font-mono text-meta text-destructive">
                  {`[!] ${error() ?? ""}`}
                </Text>
              </If>
            </View>
          </DialogBody>
          <DialogFooter>
            <Button
              label={t("components.session_fork_dialog.cancel")}
              icon="close"
              variant="ghost"
              size="sm"
              disabled={submitting()}
              accessibilityLabel={t(
                "components.session_fork_dialog.cancel_accessible",
              )}
              onPress={() => props.onOpenChange?.(false)}
            />
            <Button
              label={
                submitting()
                  ? t("components.session_fork_dialog.creating")
                  : t("components.session_fork_dialog.create")
              }
              icon="git-branch"
              variant="default"
              size="sm"
              disabled={submitting() || nameEmpty()}
              accessibilityLabel={t("components.session_fork_dialog.create")}
              accessibilityHint={
                nameEmpty()
                  ? t("components.session_fork_dialog.name_required_hint")
                  : undefined
              }
              onPress={submit}
            />
          </DialogFooter>
        </View>
      </View>
    </ModalDialog>
  );
}

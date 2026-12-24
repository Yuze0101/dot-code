import { Clipboard, cleanup, effect, keymap, platform, signal } from "nsh";
import { t, type TranslationKey } from "nsh/i18n";
import { Dialog as ModalDialog } from "nsh/base";
import { FileDialog } from "nsh/desktop";
import { writeFile } from "fs/promises";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  Badge,
  Button,
  Checkbox,
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Input,
  Spinner,
  Textarea,
} from "nsh-glyph";
import { Image, Scroll, Text, View } from "nsh";
import type { AppModel, ImageLightboxItem } from "./app-model";
import { BUILTIN_COMMANDS, BUILTIN_MESSAGE_COMMANDS } from "./commands";
import { SHORTCUT_ACTIONS, prettyShortcut } from "./shortcuts";
import { parseJson } from "./workspace-state";
import { localizeHostMessage } from "./host-messages";
import type { UserCommandRow } from "./workspace-types";

const FILE_STATUS_LABEL: Record<string, TranslationKey> = {
  restore: "dialogs.rewind.file_status.restore",
  delete: "dialogs.rewind.file_status.delete",
  preserve: "dialogs.rewind.file_status.preserve",
  overwrite: "dialogs.rewind.file_status.overwrite",
};

function confirmLabel(status: string): string {
  const key = FILE_STATUS_LABEL[status];
  return key ? t(key) : status;
}

export function GlobalDialogs(props: { model: AppModel }) {
  const model = props.model;
  const promptValue = signal("");
  let lastPrompt: unknown = null;

  effect(() => {
    const request = model.promptRequest();
    if (request === lastPrompt) {
      return;
    }
    lastPrompt = request;
    promptValue.set(request?.value ?? "");
  });

  const confirm = () => model.confirmRequest();
  const prompt = () => model.promptRequest();
  const rewind = () => model.rewindState();

  const submitPrompt = () => {
    const request = prompt();
    if (!request) {
      return;
    }
    const value = promptValue();
    model.promptRequest.set(null);
    request.onConfirm(value);
  };

  return (
    <View>
      <AlertDialog
        open={confirm() !== null}
        onOpenChange={({ open }) => {
          if (!open) {
            model.confirmRequest.set(null);
          }
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle text={localizeHostMessage(confirm()?.title)} />
            <AlertDialogDescription text={localizeHostMessage(confirm()?.body)} />
          </AlertDialogHeader>
          <If when={(confirm()?.details ?? "").length > 0}>
            <DialogBody size="sm" gutter={false} accessibilityLabel={t("dialogs.global.details_accessibility")}>
              <Text class="font-mono text-body leading-relaxed text-foreground">
                {localizeHostMessage(confirm()?.details)}
              </Text>
            </DialogBody>
          </If>
          <AlertDialogFooter>
            <AlertDialogCancel
              label={t("dialogs.global.cancel")}
              onPress={() => model.confirmRequest.set(null)}
            />
            <AlertDialogAction
              testID="confirm-dialog-action"
              label={localizeHostMessage(confirm()?.confirmLabel, t("dialogs.global.confirm"))}
              variant={confirm()?.danger ? "destructive" : "default"}
              onPress={() => {
                const request = confirm();
                model.confirmRequest.set(null);
                request?.onConfirm();
              }}
            />
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <Dialog
        open={prompt() !== null}
        onOpenChange={({ open }) => {
          if (!open) {
            model.promptRequest.set(null);
          }
        }}
      >
        <DialogContent showCloseButton={false} class="max-w-compact">
          <DialogHeader>
            <DialogTitle text={localizeHostMessage(prompt()?.title)} />
            <If when={(prompt()?.body ?? "").length > 0}>
              <DialogDescription text={localizeHostMessage(prompt()?.body)} />
            </If>
          </DialogHeader>
          <DialogBody size="sm" gutter={false} accessibilityLabel={localizeHostMessage(prompt()?.title, t("dialogs.global.input"))}>
            <If
              when={prompt()?.multiline === true}
              else={
                <Input
                  value={promptValue()}
                  placeholder={localizeHostMessage(prompt()?.placeholder)}
                  accessibilityLabel={localizeHostMessage(prompt()?.title, t("dialogs.global.input"))}
                  autoFocus
                  autoCorrect={false}
                  submitBehavior="submit"
                  class="w-full"
                  onChange={(event) => promptValue.set(event.value)}
                  onSubmit={submitPrompt}
                />
              }
            >
              <Textarea
                value={promptValue()}
                placeholder={localizeHostMessage(prompt()?.placeholder)}
                accessibilityLabel={localizeHostMessage(prompt()?.title, t("dialogs.global.input"))}
                autoFocus
                autoCorrect={false}
                submitBehavior="submit"
                class="min-h-24 w-full"
                onChange={(event) => promptValue.set(event.value)}
                onSubmit={submitPrompt}
              />
            </If>
          </DialogBody>
          <DialogFooter>
            <Button
              label={t("dialogs.global.cancel")}
              icon="close"
              variant="ghost"
              size="sm"
              onPress={() => model.promptRequest.set(null)}
            />
            <Button
              testID="prompt-confirm"
              label={localizeHostMessage(prompt()?.confirmLabel, t("dialogs.global.save"))}
              size="sm"
              disabled={promptValue().trim().length === 0}
              onPress={submitPrompt}
            />
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <Dialog
        open={rewind() !== null}
        onOpenChange={({ open }) => {
          if (!open) {
            model.cancelRewind();
          }
        }}
      >
        <DialogContent showCloseButton={false} class="max-w-dialog">
          <DialogHeader>
            <DialogTitle text={t("dialogs.rewind.title")} />
            <DialogDescription
              text={
                rewind()
                  ? t("dialogs.rewind.description", { title: rewind()!.request.title })
                  : ""
              }
            />
          </DialogHeader>
          <DialogBody size="md" gutter accessibilityLabel={t("dialogs.rewind.preview_accessibility")}>
            <If when={rewind()?.loading ?? false}>
              <View class="flex flex-row items-center gap-2 py-2">
                <Spinner variant="matrix" size="sm" accessibilityLabel={t("dialogs.rewind.loading_accessibility")} />
                <Text class="font-mono text-meta text-muted-foreground">
                  {t("dialogs.rewind.checking")}
                </Text>
              </View>
            </If>
            <If when={(rewind()?.error ?? "").length > 0}>
              <View class="flex w-full flex-col gap-2 border border-destructive bg-background p-2">
                <Text class="font-mono text-meta font-bold text-destructive">
                  {t("dialogs.rewind.preview_unavailable")}
                </Text>
                <Text class="font-mono text-meta text-destructive">
                  {localizeHostMessage(rewind()?.error)}
                </Text>
                <View class="flex flex-row flex-wrap gap-2">
                  <Button
                    label={t("dialogs.rewind.try_again")}
                    icon="refresh"
                    variant="outline"
                    size="xs"
                    onPress={() => model.refreshRewindPreview()}
                  />
                </View>
              </View>
            </If>
            <If when={rewind()?.preview !== null && rewind()?.preview !== undefined}>
              <View class="flex w-full flex-col gap-2">
                <If when={rewind()!.preview!.files.length > 0}>
                  <Text class="font-mono text-meta text-muted-foreground">
                    {t("dialogs.rewind.files_affected", { title: rewind()!.request.title })}
                  </Text>
                  <View class="flex w-full flex-row items-center gap-2 border border-border bg-card p-2">
                    <Checkbox
                      checked={rewind()?.revertFiles ?? true}
                      label={t("dialogs.rewind.revert_files")}
                      disabled={
                        (rewind()?.loading ?? false) || (rewind()?.confirming ?? false)
                      }
                      onCheckedChange={(event) => {
                        const current = rewind();
                        if (current) {
                          model.rewindState.set({ ...current, revertFiles: event.checked });
                        }
                      }}
                    />
                  </View>
                </If>
                <If
                  when={
                    (rewind()?.revertFiles ?? true) &&
                    (rewind()!.preview!.overwriteCount ?? 0) > 0
                  }
                >
                  <View class="flex flex-col gap-1 border border-destructive bg-background p-2">
                    <Text class="font-mono text-meta font-bold text-destructive">
                      {t(
                        rewind()!.preview!.overwriteCount === 1
                          ? "dialogs.rewind.overwrite_warning_one"
                          : "dialogs.rewind.overwrite_warning_many",
                        { count: rewind()!.preview!.overwriteCount },
                      )}
                    </Text>
                    <Text class="font-mono text-meta text-muted-foreground">
                      {t("dialogs.rewind.overwrite_explanation")}
                    </Text>
                  </View>
                </If>
                <If when={rewind()!.preview!.files.length > 0}>
                  <Scroll class="max-h-65 w-full">
                    <View class="flex w-full flex-col gap-1 border border-border bg-card p-2">
                      {rewind()!.preview!.files.map((file) => (
                        <View class="flex w-full flex-row items-center gap-2 py-1">
                          <Badge
                            label={confirmLabel(file.status)}
                            variant={
                              file.status === "overwrite"
                                ? "destructive"
                                : file.status === "preserve"
                                  ? "outline"
                                  : "secondary"
                            }
                          />
                          <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
                            {file.path}
                          </Text>
                          <Text class="shrink-0 font-mono text-meta text-muted-foreground">
                            {file.binary
                              ? t("dialogs.rewind.binary")
                              : `+${file.added} -${file.removed}`}
                          </Text>
                        </View>
                      ))}
                    </View>
                  </Scroll>
                </If>
                <If when={rewind()!.preview!.files.length === 0}>
                  <Text class="font-mono text-meta text-muted-foreground">
                    {t("dialogs.rewind.no_file_changes")}
                  </Text>
                </If>
                <If when={!rewind()!.preview!.contextAvailable}>
                  <Text class="font-mono text-meta text-destructive">
                    {t("dialogs.rewind.no_context_snapshot")}
                  </Text>
                </If>
                <If when={!rewind()!.preview!.canRewind && (rewind()!.preview!.reason ?? "").length > 0}>
                  <Text class="font-mono text-meta text-destructive">
                    {localizeHostMessage(rewind()!.preview!.reason)}
                  </Text>
                </If>
              </View>
            </If>
          </DialogBody>
          <DialogFooter>
            <Button
              label={t("dialogs.rewind.cancel")}
              icon="close"
              variant="ghost"
              size="sm"
              disabled={rewind()?.confirming ?? false}
              onPress={() => model.cancelRewind()}
            />
            <Button
              label={
                rewind()?.confirming
                  ? t("dialogs.rewind.rewinding")
                  : (rewind()?.revertFiles ?? true) &&
                      (rewind()?.preview?.overwriteCount ?? 0) > 0
                    ? t("dialogs.rewind.revert_anyway")
                    : t("dialogs.rewind.confirm")
              }
              variant={
                (rewind()?.revertFiles ?? true) &&
                (rewind()?.preview?.overwriteCount ?? 0) > 0
                  ? "destructive"
                  : "default"
              }
              size="sm"
              loading={rewind()?.confirming ?? false}
              disabled={
                (rewind()?.confirming ?? false) ||
                ((rewind()?.revertFiles ?? true) &&
                  ((rewind()?.loading ?? false) ||
                    (rewind()?.error ?? "").length > 0)) ||
                !(rewind()?.preview?.canRewind ?? false)
              }
              onPress={() =>
                model.confirmRewind(
                  (rewind()?.revertFiles ?? true) &&
                    (rewind()?.preview?.overwriteCount ?? 0) > 0,
                  rewind()?.revertFiles ?? true,
                )
              }
            />
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </View>
  );
}

export function GlobalHelp(props: { model: AppModel }) {
  const model = props.model;
  const commands = signal<UserCommandRow[]>([]);

  effect(() => {
    if (!model.helpOpen()) {
      return;
    }
    const cwd = model.state().cwd;
    let parsed: UserCommandRow[] = [];
    const raw = model.client.getCommands?.(cwd);
    if (raw) {
      const result = parseJson<{ ok: boolean; commands?: UserCommandRow[] }>(raw, {
        ok: false,
      });
      parsed = result.ok && Array.isArray(result.commands) ? result.commands : [];
    }
    const seen: Record<string, true> = {};
    const items: UserCommandRow[] = [];
    const add = (item: UserCommandRow) => {
      const name = item.name.replace(/^\//, "").toLowerCase();
      if (!name || seen[name]) {
        return;
      }
      seen[name] = true;
      items.push({ ...item, name });
    };
    for (const command of parsed) {
      add(command);
    }
    for (const command of BUILTIN_MESSAGE_COMMANDS) {
      add({ ...command, kind: "message" });
    }
    for (const skill of model.state().skills) {
      add({
        name: skill.name,
        description: skill.description || t("dialogs.help.skill_default_description"),
        body: skill.content ?? "",
        kind: "skill",
      });
    }
    commands.set(items);
  });

  const fixedKeys: { keys: string; label: string }[] = [
    { keys: "Enter", label: t("dialogs.help.fixed.send_or_steer") },
    { keys: prettyShortcut("mod+enter"), label: t("dialogs.help.fixed.send_after_turn") },
    { keys: "Shift+Enter", label: t("dialogs.help.fixed.new_line") },
    { keys: "↑ / ↓", label: t("dialogs.help.fixed.jump_turns") },
    { keys: "Esc", label: t("dialogs.help.fixed.stop_turn") },
    { keys: "F2", label: t("dialogs.help.fixed.rename_conversation") },
    { keys: prettyShortcut("mod+f"), label: t("dialogs.help.fixed.find") },
    { keys: prettyShortcut("mod+/"), label: t("dialogs.help.fixed.keys_and_commands") },
  ];

  return (
    <ModalDialog
      open={model.helpOpen()}
      animation="fade"
      role="dialog"
      accessibilityLabel={t("dialogs.help.title")}
      class={`pointer-events-none fixed inset-0 z-50 flex items-center justify-center ${
        platform.idiom === "terminal" ? "p-0" : "p-4"
      }`}
      backdropClass="fixed inset-0 z-50 bg-muted-foreground/50"
      onOpenChange={(event) => {
        if (!event.open) {
          model.closeHelp();
        }
      }}
    >
      <View
        testID="help-dialog"
        class={`pointer-events-auto relative z-50 flex min-h-0 flex-col overflow-hidden border border-border bg-background font-mono text-foreground outline-none ${
          platform.idiom === "terminal"
            ? "h-full w-full"
            : "h-43/50 max-h-155 w-23/25 max-w-dialog-wide"
        }`}
      >
        <View class="flex shrink-0 flex-row items-center gap-2 border-b border-border px-3 py-2">
          <Text class="min-w-0 flex-1 font-mono text-body font-bold text-foreground">
            {t("dialogs.help.title")}
          </Text>
          <Button label={t("dialogs.help.close")} icon="close" variant="ghost" size="xs" onPress={() => model.closeHelp()} />
        </View>
        <Scroll class="min-h-0 flex-1">
          <View class="flex w-full min-w-0 flex-col gap-4 p-3">
            <View class="flex w-full flex-col gap-1">
              <Text class="font-mono text-meta font-bold text-muted-foreground">{t("dialogs.help.section.keyboard")}</Text>
              <View class="flex w-full flex-col border border-border bg-background">
                {fixedKeys.map((row) => (
                  <View class="flex w-full flex-row items-center gap-3 border-b border-border p-2 last:border-b-0">
                    <Text class="w-32 shrink-0 font-mono text-meta font-bold text-foreground">
                      {row.keys}
                    </Text>
                    <Text class="min-w-0 flex-1 font-mono text-meta text-muted-foreground">
                      {row.label}
                    </Text>
                  </View>
                ))}
                {SHORTCUT_ACTIONS.map((action) => (
                  <View class="flex w-full flex-row items-center gap-3 border-b border-border p-2 last:border-b-0">
                    <Text class="w-32 shrink-0 font-mono text-meta font-bold text-foreground">
                      {prettyShortcut(model.shortcut(action.id))}
                    </Text>
                    <Text class="min-w-0 flex-1 font-mono text-meta text-muted-foreground">
                      {action.label}
                    </Text>
                  </View>
                ))}
              </View>
            </View>
            <View class="flex w-full flex-col gap-1">
              <Text class="font-mono text-meta font-bold text-muted-foreground">{t("dialogs.help.section.commands")}</Text>
              <View class="flex w-full flex-col border border-border bg-background">
                {BUILTIN_COMMANDS.map((command) => (
                  <View class="flex w-full flex-row items-center gap-3 border-b border-border p-2 last:border-b-0">
                    <Text class="w-32 shrink-0 font-mono text-meta font-bold text-foreground">
                      {command.name}
                    </Text>
                    <Text class="min-w-0 flex-1 font-mono text-meta text-muted-foreground">
                      {command.description}
                    </Text>
                  </View>
                ))}
              </View>
            </View>
            <If when={commands().length > 0}>
              <View class="flex w-full flex-col gap-1">
                <Text class="font-mono text-meta font-bold text-muted-foreground">
                  {t("dialogs.help.section.this_folder")}
                </Text>
                <View class="flex w-full flex-col border border-border bg-background">
                  {commands().map((command) => (
                    <View class="flex w-full flex-row items-center gap-3 border-b border-border p-2 last:border-b-0">
                      <Text class="w-32 shrink-0 truncate font-mono text-meta font-bold text-foreground">
                        {`/${command.name}`}
                      </Text>
                      <Text class="min-w-0 flex-1 font-mono text-meta text-muted-foreground">
                        {command.description}
                      </Text>
                    </View>
                  ))}
                </View>
              </View>
            </If>
            <View class="flex w-full flex-col gap-1">
              <Text class="font-mono text-meta font-bold text-muted-foreground">
                {t("dialogs.help.section.mentions_and_shell")}
              </Text>
              <View class="flex w-full flex-col border border-border bg-background">
                <View class="flex w-full flex-row items-center gap-3 border-b border-border p-2">
                  <Text class="w-32 shrink-0 font-mono text-meta font-bold text-foreground">@path</Text>
                  <Text class="min-w-0 flex-1 font-mono text-meta text-muted-foreground">
                    {t("dialogs.help.mentions.include_file")}
                  </Text>
                </View>
                <View class="flex w-full flex-row items-center gap-3 border-b border-border p-2">
                  <Text class="w-32 shrink-0 font-mono text-meta font-bold text-foreground">!command</Text>
                  <Text class="min-w-0 flex-1 font-mono text-meta text-muted-foreground">
                    {t("dialogs.help.mentions.run_and_share")}
                  </Text>
                </View>
                <View class="flex w-full flex-row items-center gap-3 p-2">
                  <Text class="w-32 shrink-0 font-mono text-meta font-bold text-foreground">!!command</Text>
                  <Text class="min-w-0 flex-1 font-mono text-meta text-muted-foreground">
                    {t("dialogs.help.mentions.run_without_sharing")}
                  </Text>
                </View>
              </View>
            </View>
          </View>
        </Scroll>
      </View>
    </ModalDialog>
  );
}

export function ImageLightbox(props: { model: AppModel }) {
  const model = props.model;
  const imageSize = signal<{ width: number; height: number } | null>(null);
  const saving = signal(false);
  const lightbox = () => model.lightbox();
  const items = () => lightbox()?.items ?? [];
  const index = () => lightbox()?.index ?? 0;
  const current = (): ImageLightboxItem | null => items()[index()] ?? null;
  const zoom = () => lightbox()?.zoom ?? 1;
  const fit = () => lightbox()?.fit ?? true;

  effect(() => {
    const item = current();
    if (item) {
      imageSize.set(null);
    }
  });

  effect(() => {
    const active = lightbox() !== null;
    if (!active) {
      return;
    }
    const cleanups = [
      keymap.bind(
        "left",
        () => {
          const state = lightbox();
          if (!state || state.items.length < 2) {
            return;
          }
          const next = (state.index - 1 + state.items.length) % state.items.length;
          model.updateLightbox({ index: next, zoom: 1, fit: true });
        },
        { when: "always" },
      ),
      keymap.bind(
        "right",
        () => {
          const state = lightbox();
          if (!state || state.items.length < 2) {
            return;
          }
          const next = (state.index + 1) % state.items.length;
          model.updateLightbox({ index: next, zoom: 1, fit: true });
        },
        { when: "always" },
      ),
    ];
    cleanup(() => {
      for (const dispose of cleanups) {
        dispose();
      }
    });
  });

  const copy = () => {
    const item = current();
    if (!item) {
      return;
    }
    Promise.resolve(Clipboard.writeImage(item.src))
      .then(() => model.toast(t("dialogs.lightbox.copied")))
      .catch(() => model.toast(t("dialogs.lightbox.copy_failed"), undefined, "danger"));
  };

  const save = async () => {
    const item = current();
    if (!item || saving()) {
      return;
    }
    saving.set(true);
    try {
      let extension = "png";
      const mime = /^data:image\/([a-zA-Z0-9.+-]+)/.exec(item.src)?.[1];
      if (mime === "jpeg" || mime === "jpg") {
        extension = "jpg";
      } else if (mime === "webp" || mime === "gif") {
        extension = mime;
      } else {
        const dot = /\\.([a-zA-Z0-9]+)$/.exec(item.title);
        if (dot) {
          extension = dot[1].toLowerCase();
        }
      }
      const destination = await FileDialog.saveFile({
        fileName: item.title || `image.${extension}`,
        title: t("dialogs.lightbox.save_title"),
        buttonLabel: t("dialogs.lightbox.save_button"),
        filters: [{ name: t("dialogs.lightbox.image_filter"), extensions: [extension] }],
      });
      if (!destination) {
        saving.set(false);
        return;
      }
      const response = await fetch(item.src);
      const buffer = await response.arrayBuffer();
      await writeFile(destination, new Uint8Array(buffer));
      model.toast(t("dialogs.lightbox.saved", { destination }));
    } catch {
      model.toast(t("dialogs.lightbox.save_failed"), undefined, "danger");
    } finally {
      saving.set(false);
    }
  };

  return (
    <ModalDialog
      open={lightbox() !== null}
      animation="fade"
      role="dialog"
      accessibilityLabel={t("dialogs.lightbox.title")}
      class="pointer-events-none fixed inset-0 z-50 flex items-center justify-center p-4"
      backdropClass="fixed inset-0 z-50 bg-muted-foreground/50"
      onOpenChange={(event) => {
        if (!event.open) {
          model.closeLightbox();
        }
      }}
    >
      <View
        testID="image-lightbox"
        class="pointer-events-auto relative z-50 flex h-43/50 max-h-full min-h-0 w-23/25 max-w-viewer flex-col overflow-hidden border border-border bg-background font-mono text-foreground outline-none"
      >
        <View class="flex shrink-0 flex-row flex-wrap items-center gap-2 border-b border-border px-3 py-2">
          <Text class="min-w-0 flex-1 truncate font-mono text-meta font-bold text-foreground">
            {current()?.title ?? t("dialogs.lightbox.title")}
          </Text>
          <If when={items().length > 1}>
            <Text class="font-mono text-meta text-muted-foreground">
              {`${index() + 1} / ${items().length}`}
            </Text>
            <Button
              label={t("dialogs.lightbox.previous_image")}
              icon="chevron-left"
              variant="ghost"
              size="xs"
              onPress={() => {
                const state = lightbox();
                if (state) {
                  model.updateLightbox({
                    index: (state.index - 1 + state.items.length) % state.items.length,
                    zoom: 1,
                    fit: true,
                  });
                }
              }}
            />
            <Button
              label={t("dialogs.lightbox.next_image")}
              icon="chevron-right"
              variant="ghost"
              size="xs"
              onPress={() => {
                const state = lightbox();
                if (state) {
                  model.updateLightbox({
                    index: (state.index + 1) % state.items.length,
                    zoom: 1,
                    fit: true,
                  });
                }
              }}
            />
          </If>
          <If when={platform.idiom !== "terminal"}>
            <Button
              label={t("dialogs.lightbox.zoom_out")}
              icon="minus"
              variant="ghost"
              size="xs"
              disabled={!fit() && zoom() <= 0.25}
              onPress={() => model.updateLightbox({ fit: false, zoom: Math.max(0.25, zoom() - 0.25) })}
            />
            <Text class="w-10 text-center font-mono text-meta text-muted-foreground">
              {fit() ? t("dialogs.lightbox.fit") : `${Math.round(zoom() * 100)}%`}
            </Text>
            <Button
              label={t("dialogs.lightbox.zoom_in")}
              icon="plus"
              variant="ghost"
              size="xs"
              disabled={!fit() && zoom() >= 8}
              onPress={() => model.updateLightbox({ fit: false, zoom: Math.min(8, zoom() + 0.25) })}
            />
            <Button
              label={t("dialogs.lightbox.actual_size")}
              icon="expand"
              variant="ghost"
              size="xs"
              onPress={() => model.updateLightbox({ fit: false, zoom: 1 })}
            />
            <Button
              label={t("dialogs.lightbox.fit_to_window")}
              icon="layout"
              variant="ghost"
              size="xs"
              onPress={() => model.updateLightbox({ fit: true, zoom: 1 })}
            />
          </If>
          <If when={platform.idiom !== "terminal"}>
            <Button label={t("dialogs.lightbox.copy_image")} icon="copy" variant="ghost" size="xs" onPress={copy} />
            <Button
              label={t("dialogs.lightbox.download_image")}
              icon="download"
              variant="ghost"
              size="xs"
              loading={saving()}
              onPress={() => void save()}
            />
          </If>
          <Button
            label={t("dialogs.lightbox.close_image")}
            icon="close"
            variant="ghost"
            size="xs"
            onPress={() => model.closeLightbox()}
          />
        </View>
        <View class="relative flex min-h-0 w-full flex-1 items-center justify-center bg-background">
          <If when={current() !== null}>
            <If when={platform.idiom === "terminal"}>
              <View class="flex h-full w-full min-h-0 flex-col items-center justify-center gap-3 p-4">
                <View class="w-full max-w-compact border border-border bg-background px-3 py-2">
                  <Text class="font-mono text-meta font-bold text-foreground">
                    {current()?.title ?? t("dialogs.lightbox.title")}
                  </Text>
                  <Text class="font-mono text-meta text-muted-foreground">
                    {current()?.path ?? t("dialogs.lightbox.conversation_attachment")}
                  </Text>
                </View>
                <Text class="max-w-compact text-center font-mono text-body leading-relaxed text-muted-foreground">
                  {t("dialogs.lightbox.terminal_unavailable")}
                </Text>
              </View>
            </If>
            <If when={platform.idiom !== "terminal"}>
              <Scroll horizontal class="h-full w-full" contentClass="h-full min-w-full">
                <Scroll class="h-full w-full" contentClass="min-h-full min-w-full items-center justify-center p-3">
                  <Image
                    src={current()?.src ?? ""}
                    accessibilityLabel={current()?.title ?? t("dialogs.lightbox.title")}
                    onLoad={(event) => imageSize.set(event.size)}
                    style={
                      fit()
                        ? { width: "100%", height: "100%", objectFit: "contain" }
                        : imageSize() !== null
                          ? {
                              width: Math.round(imageSize()!.width * zoom()),
                              height: Math.round(imageSize()!.height * zoom()),
                            }
                          : { width: "100%", height: "100%", objectFit: "contain" }
                    }
                  />
                </Scroll>
              </Scroll>
            </If>
          </If>
        </View>
      </View>
    </ModalDialog>
  );
}

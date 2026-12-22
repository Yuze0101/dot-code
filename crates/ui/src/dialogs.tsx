import { Clipboard, cleanup, effect, keymap, platform, signal } from "nsh";
import { Dialog as ModalDialog } from "nsh/base";
import { pickSavePath } from "nsh/desktop";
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
import { tr } from "./i18n";
import type { UserCommandRow } from "./workspace-types";

const FILE_STATUS_LABEL: Record<string, string> = {
  restore: "Restore",
  delete: "Delete",
  preserve: "Keep",
  overwrite: "Overwrite",
};

function confirmLabel(status: string): string {
  return FILE_STATUS_LABEL[status] ?? status;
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
            <AlertDialogTitle text={confirm()?.title ?? ""} />
            <AlertDialogDescription text={confirm()?.body ?? ""} />
          </AlertDialogHeader>
          <If when={(confirm()?.details ?? "").length > 0}>
            <DialogBody size="sm" gutter={false} accessibilityLabel="Details">
              <Text class="font-mono text-xs leading-relaxed text-foreground">
                {confirm()?.details ?? ""}
              </Text>
            </DialogBody>
          </If>
          <AlertDialogFooter>
            <AlertDialogCancel
              label={tr("Cancel")}
              onPress={() => model.confirmRequest.set(null)}
            />
            <AlertDialogAction
              testID="confirm-dialog-action"
              label={confirm()?.confirmLabel ?? tr("Confirm")}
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
        <DialogContent showCloseButton={false} class="max-w-[460px]">
          <DialogHeader>
            <DialogTitle text={prompt()?.title ?? ""} />
            <If when={(prompt()?.body ?? "").length > 0}>
              <DialogDescription text={prompt()?.body ?? ""} />
            </If>
          </DialogHeader>
          <DialogBody size="sm" gutter={false} accessibilityLabel={prompt()?.title ?? "Input"}>
            <If
              when={prompt()?.multiline === true}
              else={
                <Input
                  value={promptValue()}
                  placeholder={prompt()?.placeholder ?? ""}
                  accessibilityLabel={prompt()?.title ?? "Input"}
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
                placeholder={prompt()?.placeholder ?? ""}
                accessibilityLabel={prompt()?.title ?? "Input"}
                autoFocus
                autoCorrect={false}
                submitBehavior="submit"
                class="min-h-[96px] w-full"
                onChange={(event) => promptValue.set(event.value)}
                onSubmit={submitPrompt}
              />
            </If>
          </DialogBody>
          <DialogFooter>
            <Button
              label={tr("Cancel")}
              variant="ghost"
              size="sm"
              onPress={() => model.promptRequest.set(null)}
            />
            <Button
              label={prompt()?.confirmLabel ?? tr("Save")}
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
        <DialogContent showCloseButton={false} class="max-w-[580px]">
          <DialogHeader>
            <DialogTitle text={tr("Go back to before this message?")} />
            <DialogDescription
              text={
                rewind()
                  ? `Revert file changes to put them back as they were before “${rewind()!.request.title}”, or leave them as they are now. The message returns to the input so you can edit and send it again.`
                  : ""
              }
            />
          </DialogHeader>
          <DialogBody size="md" gutter accessibilityLabel="Rewind preview">
            <If when={rewind()?.loading ?? false}>
              <View class="flex flex-row items-center gap-2 py-2">
                <Spinner variant="matrix" size="sm" accessibilityLabel="Loading rewind preview" />
                <Text class="font-mono text-xs text-muted-foreground">
                  Checking files and context…
                </Text>
              </View>
            </If>
            <If when={(rewind()?.error ?? "").length > 0}>
              <View class="flex w-full flex-col gap-2 border border-destructive bg-background p-2">
                <Text class="font-mono text-xs font-bold text-destructive">
                  File preview unavailable. Your selection has not changed.
                </Text>
                <Text class="font-mono text-xs text-destructive">
                  {rewind()?.error ?? ""}
                </Text>
                <View class="flex flex-row flex-wrap gap-2">
                  <Button
                    label="Try again"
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
                  <Text class="font-mono text-xs text-muted-foreground">
                    {`Files affected since “${rewind()!.request.title}”`}
                  </Text>
                  <View class="flex w-full flex-row items-center gap-1.5 border border-border bg-card p-2">
                    <Checkbox
                      checked={rewind()?.revertFiles ?? true}
                      label={tr("Revert file changes")}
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
                    <Text class="font-mono text-xs font-bold text-destructive">
                      {`${rewind()!.preview!.overwriteCount} file${
                        rewind()!.preview!.overwriteCount === 1 ? "" : "s"
                      } also changed after the agent edited ${
                        rewind()!.preview!.overwriteCount === 1 ? "it" : "them"
                      }.`}
                    </Text>
                    <Text class="font-mono text-xs text-muted-foreground">
                      Reverting them replaces those files with the state from before this message.
                    </Text>
                  </View>
                </If>
                <If when={rewind()!.preview!.files.length > 0}>
                  <Scroll class="max-h-[260px] w-full">
                    <View class="flex w-full flex-col gap-1 border border-border bg-card p-1.5">
                      {rewind()!.preview!.files.map((file) => (
                        <View class="flex w-full flex-row items-center gap-2 py-0.5">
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
                          <Text class="min-w-0 flex-1 truncate font-mono text-xs text-foreground">
                            {file.path}
                          </Text>
                          <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                            {file.binary
                              ? "binary"
                              : `+${file.added} -${file.removed}`}
                          </Text>
                        </View>
                      ))}
                    </View>
                  </Scroll>
                </If>
                <If when={rewind()!.preview!.files.length === 0}>
                  <Text class="font-mono text-xs text-muted-foreground">
                    No file changes. Only the conversation and its context will be restored.
                  </Text>
                </If>
                <If when={!rewind()!.preview!.contextAvailable}>
                  <Text class="font-mono text-xs text-destructive">
                    This turn has no context snapshot; conversation rewind is unavailable.
                  </Text>
                </If>
                <If when={!rewind()!.preview!.canRewind && (rewind()!.preview!.reason ?? "").length > 0}>
                  <Text class="font-mono text-xs text-destructive">
                    {rewind()!.preview!.reason}
                  </Text>
                </If>
              </View>
            </If>
          </DialogBody>
          <DialogFooter>
            <Button
              label={tr("Cancel")}
              variant="ghost"
              size="sm"
              disabled={rewind()?.confirming ?? false}
              onPress={() => model.cancelRewind()}
            />
            <Button
              label={
                rewind()?.confirming
                  ? tr("Rewinding…")
                  : (rewind()?.revertFiles ?? true) &&
                      (rewind()?.preview?.overwriteCount ?? 0) > 0
                    ? tr("Revert anyway")
                    : tr("Confirm")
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
        description: skill.description || "Use this skill",
        body: skill.content ?? "",
        kind: "skill",
      });
    }
    commands.set(items);
  });

  const fixedKeys: { keys: string; label: string }[] = [
    { keys: "Enter", label: "Send a message or steer" },
    { keys: prettyShortcut("mod+enter"), label: "Send a message for after this turn" },
    { keys: "Shift+Enter", label: "New line" },
    { keys: "↑ / ↓", label: "Jump between timeline turns" },
    { keys: "Esc", label: "Stop a turn or shell" },
    { keys: "F2", label: "Rename conversation" },
    { keys: prettyShortcut("mod+f"), label: "Find" },
    { keys: prettyShortcut("mod+/"), label: "Keys and commands" },
  ];

  return (
    <ModalDialog
      open={model.helpOpen()}
      animation="fade"
      role="dialog"
      accessibilityLabel="Keys and commands"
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
        style={
          platform.idiom === "terminal"
            ? { width: "100%", height: "100%" }
            : { width: 720, maxWidth: "92%", height: 620, maxHeight: "86%" }
        }
        class="pointer-events-auto relative z-50 flex min-h-0 w-full flex-col overflow-hidden rounded-none border border-border bg-popover font-mono text-popover-foreground outline-none"
      >
        <View class="flex shrink-0 flex-row items-center gap-2 border-b border-border px-3 py-2">
          <Text class="min-w-0 flex-1 font-mono text-sm font-bold text-foreground">
            {tr("Keys and commands")}
          </Text>
          <Button label={tr("Close")} variant="ghost" size="xs" onPress={() => model.closeHelp()} />
        </View>
        <Scroll class="min-h-0 flex-1">
          <View class="flex w-full min-w-0 flex-col gap-4 p-3">
            <View class="flex w-full flex-col gap-1">
              <Text class="font-mono text-[11px] font-bold text-muted-foreground">KEYBOARD</Text>
              <View class="flex w-full flex-col border border-border bg-background">
                {fixedKeys.map((row) => (
                  <View class="flex w-full flex-row items-center gap-3 border-b border-border px-2 py-1.5 last:border-b-0">
                    <Text class="w-32 shrink-0 font-mono text-xs font-bold text-foreground">
                      {row.keys}
                    </Text>
                    <Text class="min-w-0 flex-1 font-mono text-xs text-muted-foreground">
                      {row.label}
                    </Text>
                  </View>
                ))}
                {SHORTCUT_ACTIONS.map((action) => (
                  <View class="flex w-full flex-row items-center gap-3 border-b border-border px-2 py-1.5 last:border-b-0">
                    <Text class="w-32 shrink-0 font-mono text-xs font-bold text-foreground">
                      {prettyShortcut(model.shortcut(action.id))}
                    </Text>
                    <Text class="min-w-0 flex-1 font-mono text-xs text-muted-foreground">
                      {action.label}
                    </Text>
                  </View>
                ))}
              </View>
            </View>
            <View class="flex w-full flex-col gap-1">
              <Text class="font-mono text-[11px] font-bold text-muted-foreground">COMMANDS</Text>
              <View class="flex w-full flex-col border border-border bg-background">
                {BUILTIN_COMMANDS.map((command) => (
                  <View class="flex w-full flex-row items-center gap-3 border-b border-border px-2 py-1.5 last:border-b-0">
                    <Text class="w-32 shrink-0 font-mono text-xs font-bold text-foreground">
                      {command.name}
                    </Text>
                    <Text class="min-w-0 flex-1 font-mono text-xs text-muted-foreground">
                      {command.description}
                    </Text>
                  </View>
                ))}
              </View>
            </View>
            <If when={commands().length > 0}>
              <View class="flex w-full flex-col gap-1">
                <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                  THIS FOLDER
                </Text>
                <View class="flex w-full flex-col border border-border bg-background">
                  {commands().map((command) => (
                    <View class="flex w-full flex-row items-center gap-3 border-b border-border px-2 py-1.5 last:border-b-0">
                      <Text class="w-32 shrink-0 truncate font-mono text-xs font-bold text-foreground">
                        {`/${command.name}`}
                      </Text>
                      <Text class="min-w-0 flex-1 font-mono text-xs text-muted-foreground">
                        {command.description}
                      </Text>
                    </View>
                  ))}
                </View>
              </View>
            </If>
            <View class="flex w-full flex-col gap-1">
              <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                MENTIONS AND SHELL
              </Text>
              <View class="flex w-full flex-col border border-border bg-background">
                <View class="flex w-full flex-row items-center gap-3 border-b border-border px-2 py-1.5">
                  <Text class="w-32 shrink-0 font-mono text-xs font-bold text-foreground">@path</Text>
                  <Text class="min-w-0 flex-1 font-mono text-xs text-muted-foreground">
                    Include a file
                  </Text>
                </View>
                <View class="flex w-full flex-row items-center gap-3 border-b border-border px-2 py-1.5">
                  <Text class="w-32 shrink-0 font-mono text-xs font-bold text-foreground">!command</Text>
                  <Text class="min-w-0 flex-1 font-mono text-xs text-muted-foreground">
                    Run in this folder and share the output
                  </Text>
                </View>
                <View class="flex w-full flex-row items-center gap-3 px-2 py-1.5">
                  <Text class="w-32 shrink-0 font-mono text-xs font-bold text-foreground">!!command</Text>
                  <Text class="min-w-0 flex-1 font-mono text-xs text-muted-foreground">
                    Run in this folder, without sharing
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
      .then(() => model.toast("Image copied."))
      .catch(() => model.toast("Could not copy the image.", undefined, "danger"));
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
      const destination = await pickSavePath({
        fileName: item.title || `image.${extension}`,
        title: "Save image",
        buttonLabel: "Save",
        filters: [{ name: "Image", extensions: [extension] }],
      });
      if (!destination) {
        saving.set(false);
        return;
      }
      const response = await fetch(item.src);
      const buffer = await response.arrayBuffer();
      await writeFile(destination, new Uint8Array(buffer));
      model.toast(`Saved to ${destination}`);
    } catch {
      model.toast("Could not save the image on this platform.", undefined, "danger");
    } finally {
      saving.set(false);
    }
  };

  return (
    <ModalDialog
      open={lightbox() !== null}
      animation="fade"
      role="dialog"
      accessibilityLabel="Image preview"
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
        style={{ width: "92%", height: "86%", maxWidth: 1200 }}
        class="pointer-events-auto relative z-50 flex min-h-0 w-full flex-col overflow-hidden rounded-none border border-border bg-popover font-mono text-popover-foreground outline-none"
      >
        <View class="flex shrink-0 flex-row flex-wrap items-center gap-1.5 border-b border-border px-3 py-2">
          <Text class="min-w-0 flex-1 truncate font-mono text-xs font-bold text-foreground">
            {current()?.title ?? "Image preview"}
          </Text>
          <If when={items().length > 1}>
            <Text class="font-mono text-[11px] text-muted-foreground">
              {`${index() + 1} / ${items().length}`}
            </Text>
            <Button
              label="Previous image"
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
              label="Next image"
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
              label="Zoom out"
              variant="ghost"
              size="xs"
              disabled={!fit() && zoom() <= 0.25}
              onPress={() => model.updateLightbox({ fit: false, zoom: Math.max(0.25, zoom() - 0.25) })}
            />
            <Text class="w-10 text-center font-mono text-[11px] text-muted-foreground">
              {fit() ? "Fit" : `${Math.round(zoom() * 100)}%`}
            </Text>
            <Button
              label="Zoom in"
              variant="ghost"
              size="xs"
              disabled={!fit() && zoom() >= 8}
              onPress={() => model.updateLightbox({ fit: false, zoom: Math.min(8, zoom() + 0.25) })}
            />
            <Button
              label="Actual size"
              variant="ghost"
              size="xs"
              onPress={() => model.updateLightbox({ fit: false, zoom: 1 })}
            />
            <Button
              label="Fit to window"
              variant="ghost"
              size="xs"
              onPress={() => model.updateLightbox({ fit: true, zoom: 1 })}
            />
          </If>
          <If when={platform.idiom !== "terminal"}>
            <Button label="Copy image" variant="ghost" size="xs" onPress={copy} />
            <Button
              label="Download image"
              variant="ghost"
              size="xs"
              loading={saving()}
              onPress={() => void save()}
            />
          </If>
          <Button
            label="Close image preview"
            variant="ghost"
            size="xs"
            onPress={() => model.closeLightbox()}
          />
        </View>
        <View class="relative flex min-h-0 w-full flex-1 items-center justify-center bg-background">
          <If when={current() !== null}>
            <If when={platform.idiom === "terminal"}>
              <View class="flex h-full w-full min-h-0 flex-col items-center justify-center gap-3 p-4">
                <View class="w-full max-w-[420px] border border-border bg-background px-3 py-2">
                  <Text class="font-mono text-xs font-bold text-foreground">
                    {current()?.title ?? "Image preview"}
                  </Text>
                  <Text class="font-mono text-[11px] text-muted-foreground">
                    {current()?.path ?? "Conversation attachment"}
                  </Text>
                </View>
                <Text class="max-w-[420px] text-center font-mono text-xs leading-relaxed text-muted-foreground">
                  Image previews, copying, and downloads are unavailable in the terminal. The file remains attached to the conversation.
                </Text>
              </View>
            </If>
            <If when={platform.idiom !== "terminal"}>
              <Scroll horizontal class="h-full w-full" contentClass="h-full min-w-full">
                <Scroll class="h-full w-full" contentClass="min-h-full min-w-full items-center justify-center p-3">
                  <Image
                    src={current()?.src ?? ""}
                    accessibilityLabel={current()?.title ?? "Image preview"}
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

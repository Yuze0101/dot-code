import { effect, signal, Storage, Text, View } from "nsh";
import { t, type TranslationKey } from "nsh/i18n";
import { Badge, Button, DiffView, Spinner } from "nsh-glyph";
import type { AppModel } from "./app-model";
import { EmptyState, baseName } from "./ui-kit";
import { formatBytes, parseJson, parseOutputChunk } from "./workspace-state";

const PATCH_CHUNK = 65_536;
const LAYOUT_KEY = "dotcode.changesLayout";
const WRAP_KEY = "dotcode.changesWrap";

const STATUS_LABEL: Record<string, TranslationKey> = {
  added: "drawer.changes.status.added",
  modified: "drawer.changes.status.modified",
  deleted: "drawer.changes.status.deleted",
};

interface LineTarget {
  side: "old" | "new";
  line: number;
  number: number;
  file?: number | null;
}

function parseFileBlocks(patch: string): { path: string; lines: string[] }[] {
  const blocks: { path: string; lines: string[] }[] = [];
  let current: { path: string; lines: string[] } | null = null;
  for (const line of patch.split("\n")) {
    if (line.startsWith("diff --git ")) {
      const parts = line.split(" ");
      const raw = parts[parts.length - 1] ?? "";
      const path = raw.replace(/^b\//, "");
      current = { path, lines: [] };
      blocks.push(current);
      continue;
    }
    if (line.startsWith("+++ b/")) {
      if (current) {
        current.path = line.slice(6);
      }
      continue;
    }
    if (current) {
      current.lines.push(line);
    }
  }
  return blocks;
}

function patchQuote(patch: string, path: string, side: "old" | "new", number: number): string {
  const blocks = parseFileBlocks(patch);
  const block =
    blocks.find((item) => item.path === path) ??
    blocks.find((item) => item.path.endsWith(path)) ??
    blocks[0];
  if (!block) {
    return "";
  }
  let oldNumber = 0;
  let newNumber = 0;
  for (const line of block.lines) {
    const header = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(line);
    if (header) {
      oldNumber = Number(header[1]);
      newNumber = Number(header[2]);
      continue;
    }
    if (line.startsWith("---") || line.startsWith("+++") || line.startsWith("index ") || line.startsWith("new file") || line.startsWith("deleted file")) {
      continue;
    }
    if (line.startsWith("+")) {
      if (side === "new" && newNumber === number) {
        return line.slice(1);
      }
      newNumber += 1;
    } else if (line.startsWith("-")) {
      if (side === "old" && oldNumber === number) {
        return line.slice(1);
      }
      oldNumber += 1;
    } else if (line.startsWith(" ")) {
      if (side === "old" && oldNumber === number) {
        return line.slice(1);
      }
      if (side === "new" && newNumber === number) {
        return line.slice(1);
      }
      oldNumber += 1;
      newNumber += 1;
    }
  }
  return "";
}

export function ChangesPanel(props: { model: AppModel; tick: () => number }) {
  const model = props.model;
  const patchText = signal("");
  const loading = signal(false);
  const error = signal<string | null>(null);
  const truncated = signal(false);
  const layout = signal<"unified" | "split">("unified");
  const wrap = signal(false);
  const patchSize = signal(0);
  const stagedPaths = signal<Record<string, true>>({});
  let lastKey = "";
  let prefsLoaded = false;

  const snapshot = () => model.state();
  const checkpoint = () => {
    const current = snapshot().checkpoints;
    return current.find((item) => item.current) ?? [...current].reverse().find((item) => !item.reverted) ?? null;
  };
  const files = () => checkpoint()?.files ?? [];
  const added = () => files().reduce((sum, file) => sum + file.added, 0);
  const removed = () => files().reduce((sum, file) => sum + file.removed, 0);
  const stagedOverlap = () =>
    files().filter((file) => stagedPaths()[file.path] === true);

  effect(() => {
    if (prefsLoaded) {
      return;
    }
    prefsLoaded = true;
    Promise.resolve(Storage.getItem(LAYOUT_KEY))
      .then((value) => {
        if (value === "split" || value === "unified") {
          layout.set(value);
        }
      })
      .catch(() => {});
    Promise.resolve(Storage.getItem(WRAP_KEY))
      .then((value) => {
        if (value === "true") {
          wrap.set(true);
        }
      })
      .catch(() => {});
  });

  const changeLayout = () => {
    layout.update((value) => (value === "unified" ? "split" : "unified"));
    Promise.resolve(Storage.setItem(LAYOUT_KEY, layout())).catch(() => {});
  };

  const changeWrap = () => {
    wrap.update((value) => !value);
    Promise.resolve(Storage.setItem(WRAP_KEY, wrap() ? "true" : "false")).catch(() => {});
  };

  const load = (sessionId: string, steps: number[]) => {
    loading.set(true);
    error.set(null);
    const pieces: string[] = [];
    let cut = false;
    let size = 0;
    for (const step of steps) {
      const chunk = parseOutputChunk(model.client.loadPatch(sessionId, step, 0, PATCH_CHUNK));
      if (!chunk.ok) {
        loading.set(false);
        error.set(chunk.error ?? t("drawer.changes.error.load_failed"));
        patchText.set("");
        return;
      }
      pieces.push(chunk.text ?? "");
      size += chunk.size ?? 0;
      if (!(chunk.eof ?? true)) {
        cut = true;
      }
    }
    patchText.set(pieces.join(pieces.length > 0 && !pieces[pieces.length - 1].endsWith("\n") ? "\n" : ""));
    truncated.set(cut);
    patchSize.set(size);
    loading.set(false);
  };

  effect(() => {
    const sessionId = model.activeId();
    const cp = checkpoint();
    const tick = props.tick();
    const key = `${sessionId ?? ""}:${cp?.id ?? ""}:${cp?.steps.map((step) => step.step).join(",") ?? ""}:${tick}`;
    if (!sessionId || !cp) {
      if (key !== lastKey) {
        lastKey = key;
        patchText.set("");
        error.set(null);
        truncated.set(false);
        stagedPaths.set({});
      }
      return;
    }
    if (key === lastKey) {
      return;
    }
    lastKey = key;
    load(sessionId, cp.steps.map((step) => step.step));
  });

  effect(() => {
    const current = snapshot();
    props.tick();
    if (!current.git.isRepo || current.running || !current.cwd || !model.client.gitFiles) {
      stagedPaths.set({});
      return;
    }
    const raw = model.client.gitFiles(current.cwd);
    const parsed = parseJson<{ ok?: boolean; files?: { path: string; staged?: boolean }[] }>(raw, {
      ok: false,
    });
    const next: Record<string, true> = {};
    if (parsed.ok && Array.isArray(parsed.files)) {
      for (const file of parsed.files) {
        if (file.staged && file.path) {
          next[file.path] = true;
        }
      }
    }
    stagedPaths.set(next);
  });

  const appendFeedback = (path: string, line: number | null, quote: string, note: string) => {
    const target = line !== null ? `${path}:${line}` : path;
    const header = t("drawer.changes.feedback.header", { target });
    const parts = [header];
    if (quote.trim().length > 0) {
      parts.push(`\`\`\`\n${quote}\n\`\`\``);
    }
    parts.push(note.trim());
    model.appendDraft(parts.join("\n"));
    model.toast(t("drawer.changes.feedback.toast_added"));
  };

  const promptFeedback = (path: string, line: number | null, quote: string) => {
    model.prompt({
      title: line !== null
        ? t("drawer.changes.feedback.title_line", { path, line })
        : t("drawer.changes.feedback.title_file", { path }),
      body: t("drawer.changes.feedback.body"),
      placeholder: t("drawer.changes.feedback.placeholder"),
      confirmLabel: t("drawer.changes.feedback.confirm"),
      multiline: true,
      onConfirm: (note) => {
        if (note.trim().length > 0) {
          appendFeedback(path, line, quote, note);
        }
      },
    });
  };

  const lineFeedback = (line: LineTarget) => {
    const path =
      files()[line.file ?? 0]?.path ??
      files()[0]?.path ??
      "";
    if (!path) {
      return;
    }
    const quote = patchQuote(patchText(), path, line.side, line.number);
    promptFeedback(path, line.number, quote);
  };

  return (
    <View class="flex w-full min-w-0 flex-col">
      <If when={!model.activeId()}>
        <EmptyState
          icon="pencil"
          title={t("drawer.changes.empty.no_conversation_title")}
          description={t("drawer.changes.empty.no_conversation_description")}
        >
          <Button
            label={t("drawer.changes.empty.start_conversation")}
            variant="outline"
            size="sm"
            onPress={() => model.newChat()}
          />
        </EmptyState>
      </If>
      <If when={model.activeId() !== null && checkpoint() === null}>
        <EmptyState
          icon="pencil"
          title={t("drawer.changes.empty.no_changes_title")}
          description={t("drawer.changes.empty.no_changes_description")}
        />
      </If>
      <If when={model.activeId() !== null && checkpoint() !== null}>
        <View testID="changes-panel" class="flex w-full min-w-0 flex-col gap-2">
          <View class="flex w-full min-w-0 flex-col gap-1.5">
            <Text class="min-w-0 font-mono text-xs text-foreground">
              {t(
                files().length === 1
                  ? "drawer.changes.summary.files_one"
                  : "drawer.changes.summary.files_many",
                { count: files().length, added: added(), removed: removed() },
              )}
            </Text>
            <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
              <Button
                label={
                  layout() === "split"
                    ? t("drawer.changes.action.unified")
                    : t("drawer.changes.action.side_by_side")
                }
                variant="outline"
                size="xs"
                onPress={changeLayout}
              />
              <Button
                label={
                  wrap()
                    ? t("drawer.changes.action.unwrap")
                    : t("drawer.changes.action.wrap")
                }
                variant={wrap() ? "secondary" : "outline"}
                size="xs"
                onPress={changeWrap}
              />
              <Button
                label={t("drawer.changes.action.undo_all")}
                variant="destructive"
                size="xs"
                disabled={snapshot().running}
                onPress={() => model.undoAllChanges()}
              />
            </View>
          </View>

          <If when={stagedOverlap().length > 0}>
            <View class="flex w-full min-w-0 flex-col gap-0.5 border border-primary bg-background px-2 py-1.5">
              <Text class="font-mono text-[11px] text-foreground">
                {t(
                  stagedOverlap().length === 1
                    ? "drawer.changes.staged_warning_one"
                    : "drawer.changes.staged_warning_many",
                  { count: stagedOverlap().length },
                )}
              </Text>
              <Text class="font-mono text-[11px] text-primary">
                {t("drawer.changes.staged_confirm")}
              </Text>
            </View>
          </If>

          <If when={files().length > 0}>
            <View class="flex w-full min-w-0 flex-col border border-border bg-background">
              {files().map((file) => (
                <View class="flex min-h-8 w-full min-w-0 flex-row flex-wrap items-center gap-1.5 border-b border-border px-2 py-1 last:border-b-0">
                  <View
                    role="button"
                    focusable
                    accessibilityLabel={t("drawer.changes.open_file_accessibility", {
                      path: file.path,
                    })}
                    onPress={() =>
                      model.openDrawer("files", {
                        root: "work",
                        path: file.path,
                        name: baseName(file.path),
                      })
                    }
                    class="flex min-w-[210px] flex-1 cursor-pointer flex-row items-center gap-2 hover:bg-secondary"
                  >
                    <Badge
                      label={
                        STATUS_LABEL[file.status] ? t(STATUS_LABEL[file.status]) : file.status
                      }
                      variant={
                        file.status === "added"
                          ? "accent"
                          : file.status === "deleted"
                            ? "destructive"
                            : "secondary"
                      }
                    />
                    <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-foreground">
                      {file.path}
                    </Text>
                    <Text class="shrink-0 font-mono text-[11px] text-primary">{`+${file.added}`}</Text>
                    <Text class="shrink-0 font-mono text-[11px] text-destructive">{`−${file.removed}`}</Text>
                  </View>
                  <View class="flex shrink-0 flex-row items-center gap-1">
                    <Button
                      label={t("drawer.changes.action.revert")}
                      variant="ghost"
                      size="xs"
                      accessibilityLabel={t("drawer.changes.revert_file_accessibility", {
                        path: file.path,
                      })}
                      disabled={snapshot().running}
                      onPress={() => model.revertFiles([file.path])}
                    />
                    <Button
                      label={t("drawer.changes.action.comment")}
                      variant="ghost"
                      size="xs"
                      accessibilityLabel={t("drawer.changes.comment_accessibility", {
                        path: file.path,
                      })}
                      onPress={() => promptFeedback(file.path, null, "")}
                    />
                  </View>
                </View>
              ))}
            </View>
          </If>

          <If when={loading() && patchText().length === 0}>
            <View class="flex flex-row items-center gap-2">
              <Spinner
                variant="matrix"
                size="sm"
                accessibilityLabel={t("drawer.changes.loading_accessibility")}
              />
              <Text class="font-mono text-xs text-muted-foreground">
                {t("drawer.changes.loading")}
              </Text>
            </View>
          </If>
          <If when={error() !== null}>
            <View class="flex flex-col gap-1 border border-destructive bg-background p-2">
              <Text class="font-mono text-[11px] text-destructive">{error() ?? ""}</Text>
              <Button
                label={t("drawer.changes.action.try_again")}
                variant="outline"
                size="xs"
                onPress={() => {
                  const sessionId = model.activeId();
                  const cp = checkpoint();
                  if (sessionId && cp) {
                    load(sessionId, cp.steps.map((step) => step.step));
                  }
                }}
              />
            </View>
          </If>
          <If when={patchText().length > 0}>
            <DiffView
              patch={patchText()}
              layout={layout()}
              inline="word"
              indicators="classic"
              contextLines={3}
              maxHeight={320}
              softWrap={wrap()}
              selectLineOnPress
              onLineNumberPress={(event) => lineFeedback(event.line)}
              class="w-full"
            />
            <View class="flex w-full flex-row items-center gap-2">
              <Text class="font-mono text-[11px] text-muted-foreground">
                {truncated()
                  ? t("drawer.changes.diff.size_truncated", {
                      size: formatBytes(patchSize() || patchText().length),
                    })
                  : t("drawer.changes.diff.size", {
                      size: formatBytes(patchSize() || patchText().length),
                    })}
              </Text>
            </View>
          </If>
          <If when={patchText().length === 0 && !loading() && error() === null}>
            <Text class="font-mono text-[11px] text-muted-foreground">
              {(checkpoint()?.steps.length ?? 0) === 0 || files().length === 0
                ? t("drawer.changes.empty_diff.no_tracked")
                : t("drawer.changes.empty_diff.no_textual")}
            </Text>
          </If>
        </View>
      </If>
    </View>
  );
}

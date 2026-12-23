import { effect, Scroll, signal, Storage, Text, View } from "nsh";
import { t, type TranslationKey } from "nsh/i18n";
import { Badge, Button, DiffView, Spinner, type DiffLine, type DiffLineRange } from "nsh-glyph";
import type { AppModel } from "./app-model";
import { openInEditor } from "./editor";
import { patchQuote, patchQuoteSelection, type PatchSelectionQuote } from "./patch-review";
import { EmptyState, baseName } from "./ui-kit";
import { formatBytes, parseJson, parseOutputChunk } from "./workspace-state";

const PATCH_CHUNK = 65_536;
const MAX_PATCH_BYTES = 8 * 1024 * 1024;
const LAYOUT_KEY = "dotcode.changesLayout";
const WRAP_KEY = "dotcode.changesWrap";

const STATUS_LABEL: Record<string, TranslationKey> = {
  added: "drawer.changes.status.added",
  modified: "drawer.changes.status.modified",
  deleted: "drawer.changes.status.deleted",
};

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
  const selection = signal<DiffLineRange | null>(null);
  const currentFile = signal<string | null>(null);
  const currentLine = signal<number | null>(null);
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
  const selectedQuote = (): PatchSelectionQuote | null => {
    const range = selection();
    if (!range) {
      return null;
    }
    return patchQuoteSelection(patchText(), range.side, range.start, range.end);
  };
  const quoteTarget = (quote: PatchSelectionQuote) =>
    quote.start === quote.end
      ? `${quote.path}:${quote.start}`
      : `${quote.path}:${quote.start}-${quote.end}`;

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
    let totalSize = 0;
    let loadedBytes = 0;
    let previous = "";
    for (const step of steps) {
      const stepPieces: string[] = [];
      let offset = 0;
      let stepSize = 0;
      let chunkIndex = 0;
      while (true) {
        if (chunkIndex > 512) {
          cut = true;
          break;
        }
        chunkIndex += 1;
        const chunk = parseOutputChunk(
          model.client.loadPatch(sessionId, step, offset, PATCH_CHUNK),
        );
        if (!chunk.ok) {
          loading.set(false);
          error.set(chunk.error ?? t("drawer.changes.error.load_failed"));
          return;
        }
        const text = chunk.text ?? "";
        stepPieces.push(text);
        loadedBytes += text.length;
        const nextOffset = chunk.nextOffset ?? offset + text.length;
        if (chunk.size !== undefined) {
          stepSize = chunk.size;
        }
        const eof = chunk.eof ?? true;
        if (eof) {
          offset = nextOffset;
          break;
        }
        if (nextOffset <= offset) {
          cut = true;
          break;
        }
        offset = nextOffset;
        if (loadedBytes >= MAX_PATCH_BYTES) {
          cut = true;
          break;
        }
      }
      const stepText = stepPieces.join("");
      if (!stepText) {
        continue;
      }
      if (previous.length > 0 && !previous.endsWith("\n")) {
        pieces.push("\n");
      }
      pieces.push(stepText);
      previous = stepText;
      totalSize += stepSize || stepText.length;
      if (cut) {
        totalSize = loadedBytes;
        break;
      }
    }
    patchText.set(pieces.join(""));
    truncated.set(cut);
    patchSize.set(totalSize || loadedBytes);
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
        selection.set(null);
        currentFile.set(null);
        currentLine.set(null);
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
    const paths = files().map((file) => file.path);
    const current = currentFile();
    if (current && paths.includes(current)) {
      return;
    }
    currentFile.set(paths[0] ?? null);
    currentLine.set(null);
  });

  effect(() => {
    const current = snapshot();
    props.tick();
    if (!current.git.isRepo || !current.cwd || !model.client.gitFiles) {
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

  const appendFeedback = (target: string, quote: string, note: string) => {
    const header = t("drawer.changes.feedback.header", { target });
    const parts = [header];
    if (quote.trim().length > 0) {
      parts.push(`\`\`\`\n${quote}\n\`\`\``);
    }
    parts.push(note.trim());
    model.appendDraft(parts.join("\n"));
    model.toast(t("drawer.changes.feedback.toast_added"));
  };

  const promptFeedback = (target: string, title: string, quote: string) => {
    model.prompt({
      title,
      body: t("drawer.changes.feedback.body"),
      placeholder: t("drawer.changes.feedback.placeholder"),
      confirmLabel: t("drawer.changes.feedback.confirm"),
      multiline: true,
      onConfirm: (note) => {
        if (note.trim().length > 0) {
          appendFeedback(target, quote, note);
        }
      },
    });
  };

  const promptQuote = (quote: PatchSelectionQuote) => {
    if (quote.count > 1) {
      const target = `${quote.path}:${quote.start}-${quote.end}`;
      promptFeedback(
        target,
        t("drawer.changes.feedback.title_lines", {
          path: quote.path,
          start: quote.start,
          end: quote.end,
        }),
        quote.quote,
      );
      return;
    }
    const target = `${quote.path}:${quote.start}`;
    promptFeedback(
      target,
      t("drawer.changes.feedback.title_line", { path: quote.path, line: quote.start }),
      quote.quote,
    );
  };

  const onSelectionChange = (range: DiffLineRange | null) => {
    selection.set(range);
    if (!range) {
      return;
    }
    const quote = patchQuoteSelection(patchText(), range.side, range.start, range.end);
    if (quote) {
      currentFile.set(quote.path);
      currentLine.set(quote.end);
    }
  };

  const lineFeedback = (line: DiffLine) => {
    const path =
      files()[line.file ?? 0]?.path ??
      files()[0]?.path ??
      "";
    if (!path) {
      return;
    }
    currentFile.set(path);
    currentLine.set(line.number);
    const range = selection();
    if (
      range &&
      range.side === line.side &&
      range.end > range.start &&
      line.line >= range.start &&
      line.line <= range.end
    ) {
      const quote = patchQuoteSelection(patchText(), range.side, range.start, range.end);
      if (quote) {
        promptQuote(quote);
        return;
      }
    }
    const quote = patchQuote(patchText(), path, line.side, line.number);
    promptFeedback(
      `${path}:${line.number}`,
      t("drawer.changes.feedback.title_line", { path, line: line.number }),
      quote,
    );
  };

  const openEditor = async (path: string, line: number | null) => {
    const result = await openInEditor(model, path, line);
    if (!result.ok) {
      model.toast(result.error ?? t("drawer.changes.editor_failed"), undefined, "danger");
    }
  };

  return (
    <View testID="changes-panel" class="flex min-h-0 w-full min-w-0 flex-1 flex-col">
      <If when={!model.activeId()}>
        <View class="flex min-h-0 w-full min-w-0 flex-1 flex-col justify-center">
          <EmptyState
            icon="pencil"
            title={t("drawer.changes.empty.no_conversation_title")}
            description={t("drawer.changes.empty.no_conversation_description")}
          >
            <Button
              label={t("drawer.changes.empty.start_conversation")}
              icon="plus"
              variant="outline"
              size="sm"
              onPress={() => model.newChat()}
            />
          </EmptyState>
        </View>
      </If>
      <If when={model.activeId() !== null && checkpoint() === null}>
        <View class="flex min-h-0 w-full min-w-0 flex-1 flex-col justify-center">
          <EmptyState
            icon="pencil"
            title={t("drawer.changes.empty.no_changes_title")}
            description={t("drawer.changes.empty.no_changes_description")}
          />
        </View>
      </If>
      <If when={model.activeId() !== null && checkpoint() !== null}>
        <View class="flex min-h-0 w-full min-w-0 flex-1 flex-col gap-2">
          <View class="flex w-full min-w-0 shrink-0 flex-col gap-2">
            <Text class="min-w-0 font-mono text-meta text-foreground">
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
                icon="layout"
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
                icon="text-align-left"
                variant={wrap() ? "secondary" : "outline"}
                size="xs"
                onPress={changeWrap}
              />
              <Button
                label={t("drawer.changes.action.undo_all")}
                icon="undo"
                variant="destructive"
                size="xs"
                disabled={snapshot().running}
                onPress={() => model.undoAllChanges()}
              />
            </View>
          </View>

          <If when={stagedOverlap().length > 0}>
            <View class="flex w-full min-w-0 shrink-0 flex-col gap-1 border border-primary bg-background p-2">
              <Text class="font-mono text-meta text-foreground">
                {t(
                  stagedOverlap().length === 1
                    ? "drawer.changes.staged_warning_one"
                    : "drawer.changes.staged_warning_many",
                  { count: stagedOverlap().length },
                )}
              </Text>
              <Text class="font-mono text-meta text-accent-foreground">
                {t("drawer.changes.staged_confirm")}
              </Text>
            </View>
          </If>

          <If when={files().length > 0}>
            <Scroll
              testID="changes-file-list"
              class="flex max-h-2/5 min-h-0 w-full min-w-0 flex-col border border-border bg-background"
            >
              <View class="flex w-full min-w-0 flex-col">
                {files().map((file) => {
                  const active = currentFile() === file.path;
                  const line = active ? currentLine() : null;
                  return (
                    <View
                      class={`flex min-h-8 w-full min-w-0 flex-row flex-wrap items-center gap-2 border-b border-border px-2 py-1 last:border-b-0 ${
                        active ? "border-l-2 border-l-primary bg-secondary" : ""
                      }`}
                    >
                      <View
                        role="button"
                        focusable
                        accessibilityLabel={t("drawer.changes.open_file_accessibility", {
                          path: file.path,
                        })}
                        onPress={() => {
                          currentFile.set(file.path);
                          model.openDrawer("files", {
                            root: "work",
                            path: file.path,
                            name: baseName(file.path),
                          });
                        }}
                        class="flex min-w-53 flex-1 cursor-pointer flex-row items-center gap-2 hover:bg-secondary"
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
                        <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
                          {file.path}
                        </Text>
                        <If when={active}>
                          <Badge label={t("drawer.changes.current_file")} variant="accent" />
                        </If>
                        <Text class="shrink-0 font-mono text-meta text-accent-foreground">{`+${file.added}`}</Text>
                        <Text class="shrink-0 font-mono text-meta text-destructive">{`−${file.removed}`}</Text>
                      </View>
                      <View class="flex shrink-0 flex-row items-center gap-1">
                        <Button
                          label={t("drawer.changes.action.editor")}
                          icon="code"
                          variant="ghost"
                          size="xs"
                          accessibilityLabel={t("drawer.changes.editor_accessibility", {
                            path: file.path,
                          })}
                          onPress={() => void openEditor(file.path, active ? line : null)}
                        />
                        <Button
                          label={t("drawer.changes.action.revert")}
                          icon="undo"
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
                          icon="pencil"
                          variant="ghost"
                          size="xs"
                          accessibilityLabel={t("drawer.changes.comment_accessibility", {
                            path: file.path,
                          })}
                          onPress={() =>
                            promptFeedback(
                              file.path,
                              t("drawer.changes.feedback.title_file", { path: file.path }),
                              "",
                            )
                          }
                        />
                      </View>
                    </View>
                  );
                })}
              </View>
            </Scroll>
          </If>

          <If when={selection() !== null && selectedQuote() !== null}>
            <View class="flex w-full min-w-0 shrink-0 flex-row flex-wrap items-center gap-2 border border-border bg-secondary px-2 py-1">
              <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
                {quoteTarget(selectedQuote()!)}
              </Text>
              <Button
                label={t("drawer.changes.action.comment_selection", {
                  count: selectedQuote()?.count ?? 0,
                })}
                icon="pencil"
                variant="outline"
                size="xs"
                onPress={() => {
                  const quote = selectedQuote();
                  if (quote) {
                    promptQuote(quote);
                  }
                }}
              />
              <Button
                label={t("drawer.changes.action.editor")}
                icon="code"
                variant="outline"
                size="xs"
                onPress={() => {
                  const quote = selectedQuote();
                  if (quote) {
                    void openEditor(quote.path, quote.end);
                  }
                }}
              />
            </View>
          </If>

          <If when={loading() && patchText().length === 0}>
            <View class="flex shrink-0 flex-row items-center gap-2">
              <Spinner
                variant="matrix"
                size="sm"
                accessibilityLabel={t("drawer.changes.loading_accessibility")}
              />
              <Text class="font-mono text-meta text-muted-foreground">
                {t("drawer.changes.loading")}
              </Text>
            </View>
          </If>
          <If when={error() !== null}>
            <View class="flex w-full min-w-0 shrink-0 flex-col gap-1 border border-destructive bg-background p-2">
              <Text class="font-mono text-meta text-destructive">{error() ?? ""}</Text>
              <Button
                label={t("drawer.changes.action.try_again")}
                icon="refresh"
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
            <View
              testID="changes-diff"
              class="flex min-h-0 w-full min-w-0 flex-1 flex-col gap-2"
            >
              <DiffView
                testID="changes-diff-view"
                patch={patchText()}
                layout={layout()}
                inline="word"
                indicators="classic"
                contextLines={3}
                softWrap={wrap()}
                selectLineOnPress
                onLineNumberPress={(event) => lineFeedback(event.line)}
                onLineSelectionChange={(event) => onSelectionChange(event.range)}
                class="min-h-0 w-full flex-1"
              />
              <View class="flex w-full shrink-0 flex-row items-center gap-2">
                <Text class="font-mono text-meta text-muted-foreground">
                  {truncated()
                    ? t("drawer.changes.diff.size_truncated", {
                        size: formatBytes(patchSize() || patchText().length),
                      })
                    : t("drawer.changes.diff.size", {
                        size: formatBytes(patchSize() || patchText().length),
                      })}
                </Text>
              </View>
            </View>
          </If>
          <If when={patchText().length === 0 && !loading() && error() === null}>
            <View class="flex min-h-0 w-full min-w-0 flex-1 flex-col">
              <Text class="font-mono text-meta text-muted-foreground">
                {(checkpoint()?.steps.length ?? 0) === 0 || files().length === 0
                  ? t("drawer.changes.empty_diff.no_tracked")
                  : t("drawer.changes.empty_diff.no_textual")}
              </Text>
            </View>
          </If>
        </View>
      </If>
    </View>
  );
}

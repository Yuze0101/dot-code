import { Clipboard, cleanup, computed, effect, Image, keymap, linkedSignal, openUrl, platform, reduceMotion, Scroll, signal, Text, View } from "nsh";
import {
  Attachment,
  Button,
  DiffView,
  MessageScroller,
  PixelIcon,
  Spinner,
  TextView,
} from "nsh-glyph";
import type { AppModel } from "./app-model";
import {
  formatBytes,
  imageAttachmentMeta,
  emptyToolDiff,
  emptyToolOutput,
  parseJson,
  parseOutputChunk,
} from "./workspace-state";
import type {
  EventRow,
  FileContentRow,
  Snapshot,
  ToolDiffView,
  ToolOutputView,
} from "./workspace-types";
import { Welcome } from "./welcome";
import { compactUi } from "./i18n";
import { t } from "nsh/i18n";
import { localizeHostMessage } from "./host-messages";
import { NoticeBanner, WithTooltip } from "./ui-kit";
import { FileTypeIcon } from "./file-type-icon";
import { fileTypeDescriptor } from "./file-types";
import { MarkdownCodeBlock } from "./code-preview";
import { ThinkingBlock } from "./components/ThinkingBlock";

const OUTPUT_CHUNK = 65_536;
const DIFF_CHUNK = 65_536;
const PAGE_SIZE = 10;

export type LinkAction =
  | { kind: "external"; url: string }
  | { kind: "local"; path: string }
  | { kind: "anchor" }
  | { kind: "unsupported" };

export function classifyLink(url: string): LinkAction {
  const raw = String(url ?? "").trim();
  if (!raw || raw.startsWith("#")) {
    return { kind: "anchor" };
  }
  if (/^https?:\/\//i.test(raw)) {
    return { kind: "external", url: raw };
  }
  if (raw.startsWith("//") || raw.startsWith("/") || raw.startsWith("\\")) {
    return { kind: "unsupported" };
  }
  if (/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(raw)) {
    return { kind: "unsupported" };
  }
  const path = raw.replace(/^\.\//, "").split("#")[0].split("?")[0];
  if (!path) {
    return { kind: "anchor" };
  }
  let decoded = path;
  try {
    decoded = decodeURIComponent(path);
  } catch {
    return { kind: "unsupported" };
  }
  if (decoded.split(/[\\/]/).some((part) => part === "..")) {
    return { kind: "unsupported" };
  }
  return { kind: "local", path: decoded };
}

export interface MessageFileRef {
  name: string;
  path: string;
}

function messageFileToken(token: string): MessageFileRef | null {
  let path = token;
  if (token.startsWith('"')) {
    try {
      path = JSON.parse(token) as string;
    } catch {
      return null;
    }
  } else if (/[\s"'`|<>;$]/.test(token)) {
    return null;
  }
  if (
    typeof path !== "string" ||
    /[\x00-\x1f\x7f]/.test(path) ||
    !/^(?:\/(?!\/)|[a-z]:[\\/]|\\\\[^\\]+\\[^\\]+\\)/i.test(path)
  ) {
    return null;
  }
  const name = path.startsWith("/")
    ? path.split("/").pop()
    : path.split(/[\\/]/).pop();
  if (!name || !/\.[a-z0-9]{1,12}$/i.test(name)) {
    return null;
  }
  return { name, path };
}

function splitBlockTokens(source: string): string[] | null {
  const tokens: string[] = [];
  let index = 0;
  while (index < source.length) {
    while (index < source.length && /\s/.test(source[index])) {
      index += 1;
    }
    if (index >= source.length) {
      break;
    }
    const rest = source.slice(index);
    const quoted = /^"(?:[^"\\]|\\.)*"/.exec(rest);
    if (quoted) {
      tokens.push(quoted[0]);
      index += quoted[0].length;
      continue;
    }
    if (rest.startsWith('"')) {
      return null;
    }
    const plain = /^[^\s"]+/.exec(rest);
    if (!plain) {
      return null;
    }
    tokens.push(plain[0]);
    index += plain[0].length;
  }
  return tokens.length > 0 ? tokens : null;
}

export function splitMessageFiles(text: string): {
  text: string;
  files: MessageFileRef[];
} {
  const chunks = String(text || "").split(/(\r?\n[ \t]*\r?\n)/);
  const files: MessageFileRef[] = [];
  let fence: string | null = null;
  for (let index = 0; index < chunks.length; index += 2) {
    const block = chunks[index];
    const inCode = Boolean(fence);
    for (const line of block.split(/\r?\n/)) {
      const match = /^ {0,3}(`{3,}|~{3,})(.*)$/.exec(line);
      if (!match) {
        continue;
      }
      if (!fence) {
        fence = match[1];
      } else if (
        match[1][0] === fence[0] &&
        match[1].length >= fence.length &&
        !match[2].trim()
      ) {
        fence = null;
      }
    }
    if (inCode || fence || /^(?: {4}|\t)/m.test(block)) {
      continue;
    }
    const source = block.trim();
    if (!source) {
      continue;
    }
    const tokens = splitBlockTokens(source);
    if (!tokens) {
      continue;
    }
    const refs = tokens.map(messageFileToken);
    if (refs.some((file) => !file)) {
      continue;
    }
    files.push(...(refs as MessageFileRef[]));
    chunks[index] = "";
    if (index > 0) {
      chunks[index - 1] = "";
    } else if (index + 1 < chunks.length) {
      chunks[index + 1] = "";
    }
  }
  return {
    text: files.length > 0 ? chunks.join("").trim() : String(text || ""),
    files,
  };
}

export function outputViewKey(snapshot: Snapshot, event: EventRow): string {
  return `${snapshot.activeId ?? ""}:${event.callId || event.outputPath || event.command}`;
}

export function eventMatchesFind(
  event: EventRow,
  snapshot: Snapshot,
  outputs: Record<string, ToolOutputView>,
  query: string,
): boolean {
  const needle = query.trim().toLowerCase();
  if (!needle) {
    return false;
  }
  if (
    event.text.toLowerCase().includes(needle) ||
    event.description.toLowerCase().includes(needle) ||
    event.command.toLowerCase().includes(needle)
  ) {
    return true;
  }
  if (event.kind === "tool") {
    const view = outputs[outputViewKey(snapshot, event)];
    if (view?.loaded && view.text.toLowerCase().includes(needle)) {
      return true;
    }
  }
  return false;
}

export function findMatches(
  snapshot: Snapshot,
  outputs: Record<string, ToolOutputView>,
  query: string,
): EventRow[] {
  if (!query.trim()) {
    return [];
  }
  return snapshot.events.filter((event) =>
    eventMatchesFind(event, snapshot, outputs, query),
  );
}

function relativeLocalPath(path: string, cwd: string): string {
  if (cwd && path.startsWith(`${cwd.replace(/\/$/, "")}/`)) {
    return path.slice(cwd.replace(/\/$/, "").length + 1);
  }
  return path;
}

function openLocalFile(model: AppModel, path: string) {
  const cwd = model.state().cwd;
  const relative = relativeLocalPath(path, cwd);
  model.openDrawer("files", {
    root: "work",
    path: relative,
    name: path.split(/[\\/]/).pop() ?? path,
  });
}

function localImageSource(model: AppModel, src: string): string | null {
  if (/^(?:https?:|data:|asset:|blob:)/i.test(src)) {
    return src;
  }
  const raw = src.replace(/^file:\/\//, "");
  const cwd = model.state().cwd;
  const relative = relativeLocalPath(raw, cwd);
  const response = model.client.readFile?.("work", relative) ?? "";
  const parsed = parseJson<FileContentRow | null>(response, null);
  if (parsed?.ok && parsed.kind === "image" && parsed.dataUrl) {
    return parsed.dataUrl;
  }
  return null;
}

function MarkdownImage(props: { image: { src: string; alt?: string; title?: string }; model: AppModel }) {
  const title = () => props.image.alt || props.image.title || props.image.src;
  const resolved = () => localImageSource(props.model, props.image.src);
  const open = () => {
    const src = resolved() ?? props.image.src;
    props.model.openLightbox([{ src, title: title(), path: null }], 0);
  };
  return (
    <View
      role="button"
      focusable
      accessibilityLabel={title()}
      onPress={open}
      onKeyDown={(event) => {
        if (event.key === "Enter" || event.key === " ") {
          open();
        }
      }}
      class="flex min-w-0 max-w-full cursor-pointer flex-col focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
    >
      <If when={resolved() !== null}>
        <Image
          src={resolved() ?? ""}
          accessibilityLabel={title()}
          class="max-h-90 max-w-full object-contain"
        />
      </If>
      <If when={resolved() === null}>
        <Text class="font-mono text-meta text-muted-foreground">
          {props.image.alt || props.image.src}
        </Text>
      </If>
    </View>
  );
}

function CopyActionButton(props: {
  model: AppModel;
  text: string;
  label: string;
  copiedLabel: string;
  terminalLabel: string;
  terminalCopiedLabel: string;
}) {
  const copied = signal(false);
  let timer: number | null = null;
  cleanup(() => {
    if (timer !== null) {
      clearTimeout(timer);
    }
  });
  if (platform.idiom === "terminal") {
    return (
      <Button
        label={props.terminalLabel}
        copyValue={props.text}
        copiedLabel={props.terminalCopiedLabel}
        copiedAccessibilityLabel={props.copiedLabel}
        variant="ghost"
        size="xs"
        accessibilityLabel={props.label}
      />
    );
  }
  const copy = () => {
    Promise.resolve(Clipboard.writeText(props.text))
      .then((result) => {
        if (result === "failed") {
          props.model.toast(t("transcript.message.copy_failed"), undefined, "danger");
          return;
        }
        copied.set(true);
        if (timer !== null) {
          clearTimeout(timer);
        }
        timer = setTimeout(() => copied.set(false), 1600);
      })
      .catch(() => {
        props.model.toast(t("transcript.message.copy_failed"), undefined, "danger");
      });
  };
  return (
    <WithTooltip label={copied() ? props.copiedLabel : props.label}>
      <Button
        label={null}
        icon={copied() ? "check" : "copy"}
        variant="ghost"
        size="icon-xs"
        accessibilityLabel={copied() ? props.copiedLabel : props.label}
        onPress={copy}
      />
    </WithTooltip>
  );
}

function durationLabel(ms: number): string {
  if (ms < 1000) {
    return `${ms}ms`;
  }
  const seconds = Math.round(ms / 100) / 10;
  if (seconds < 60) {
    return `${seconds}s`;
  }
  const minutes = Math.floor(seconds / 60);
  const rest = Math.round(seconds % 60);
  return `${minutes}m ${rest}s`;
}

function toolLabel(event: EventRow): string {
  if (event.description.trim().length > 0) {
    return event.description.trim();
  }
  const command = event.command.trim();
  if (command.length > 0) {
    return `$ ${command.split("\n")[0]}`;
  }
  return "bash";
}

function toolFailed(event: EventRow): boolean {
  return (
    event.error ||
    event.status === "failed" ||
    event.status === "error" ||
    (event.exitCode !== null && event.exitCode !== 0 && !event.running && event.status !== "cancelled" && event.status !== "stopped")
  );
}

function toolStopped(event: EventRow): boolean {
  return event.status === "cancelled" || event.status === "stopped";
}

function isShellEvent(event: EventRow): boolean {
  return event.kind === "tool" && (event.callId.startsWith("shell-shared-") || event.callId.startsWith("shell-local-"));
}

function isSharedShell(event: EventRow): boolean {
  return event.callId.startsWith("shell-shared-");
}

function shellLabel(event: EventRow): string {
  const command = event.command.trim() || event.description.trim();
  return `$ ${command.split("\n")[0]}`;
}

function shellStatus(event: EventRow): string {
  if (event.running) {
    return t("transcript.status.running");
  }
  const status = event.status.trim();
  if (status.length > 0) {
    return status;
  }
  return t("transcript.shell.you_ran");
}

function toolStatusText(event: EventRow): string {
  if (event.running) {
    return event.durationMs > 0
      ? t("transcript.status.running_with_duration", {
          duration: durationLabel(event.durationMs),
        })
      : t("transcript.status.running");
  }
  if (toolStopped(event)) {
    return t("transcript.status.stopped");
  }
  const parts: string[] = [];
  if (event.exitCode !== null) {
    parts.push(t("transcript.status.exit_code", { code: event.exitCode }));
  } else if (toolFailed(event)) {
    parts.push(t("transcript.status.failed"));
  } else if (event.status === "changed") {
    parts.push(t("transcript.status.changed_files"));
  } else if (event.status === "ok") {
    parts.push(t("transcript.status.ok"));
  }
  if (event.durationMs > 0) {
    parts.push(durationLabel(event.durationMs));
  }
  return parts.join(" · ");
}

function MarkdownBlock(props: { text: string; streaming?: boolean; model: AppModel }) {
  const model = props.model;
  return (
    <TextView
      markdown={props.text}
      selectable
      links="report"
      tableScrollbar={true}
      tableLayout="fit"
      options={{ streaming: props.streaming === true }}
      codeBlockActions={[{ id: "copy" }]}
      renderCodeBlock={(block) => <MarkdownCodeBlock block={block} />}
      streamingCaret={
        props.streaming ? (
          <Text class="font-mono text-meta text-accent-foreground">▌</Text>
        ) : undefined
      }
      renderImage={(value) => <MarkdownImage image={value} model={model} />}
      class="w-full min-w-0"
      onLinkPress={(event) => {
        const action = classifyLink(event.url);
        if (action.kind === "external") {
          void Promise.resolve(openUrl(action.url))
            .then((result) => {
              if (!result.opened) {
                model.toast(t("transcript.error.open_link_failed"), undefined, "danger");
              }
            })
            .catch(() => {
              model.toast(t("transcript.error.open_link_failed"), undefined, "danger");
            });
          return;
        }
        if (action.kind === "local") {
          openLocalFile(model, action.path);
        }
      }}
      onImagePress={(event) => {
        const image = event.image;
        const src = localImageSource(model, image.src) ?? image.src;
        const title = image.alt || image.title || image.src;
        model.openLightbox([{ src, title, path: null }], 0);
      }}
    />
  );
}

function ToolStep(props: {
  event: EventRow;
  model: AppModel;
  output: () => ToolOutputView | undefined;
  diff: () => ToolDiffView | undefined;
  onLoadOutput: (event: EventRow, append: boolean) => void;
  onLoadDiff: (event: EventRow, append: boolean) => void;
}) {
  const model = props.model;
  const shell = () => isShellEvent(props.event);
  const expanded = signal(toolFailed(props.event) || shell());
  const outputOpen = signal(false);
  const diffOpen = signal(false);

  effect(() => {
    if ((toolFailed(props.event) || shell()) && !expanded()) {
      expanded.set(true);
    }
  });

  effect(() => {
    const query = model.findQuery().trim();
    if (!query) {
      return;
    }
    if (!eventMatchesFind(props.event, model.state(), model.outputs(), query)) {
      return;
    }
    if (!expanded()) {
      expanded.set(true);
    }
    const output = model.outputs()[outputViewKey(model.state(), props.event)];
    if (output?.loaded && output.text.toLowerCase().includes(query.toLowerCase()) && !outputOpen()) {
      outputOpen.set(true);
    }
  });

  const output = () => props.output() ?? emptyToolOutput();
  const diff = () => props.diff() ?? emptyToolDiff();
  const hasDiff = () => !shell() && props.event.files.length > 0 && props.event.step > 0;
  const failed = () => !shell() && toolFailed(props.event);
  const stopped = () => toolStopped(props.event);
  const status = () => (shell() ? shellStatus(props.event) : toolStatusText(props.event));
  const label = () => (shell() ? shellLabel(props.event) : toolLabel(props.event));

  const toggleOutput = () => {
    const next = !outputOpen();
    outputOpen.set(next);
    if (next && !output().loaded && !output().loading) {
      props.onLoadOutput(props.event, false);
    }
  };

  const toggleDiff = () => {
    const next = !diffOpen();
    diffOpen.set(next);
    if (next && !diff().loaded && !diff().loading) {
      props.onLoadDiff(props.event, false);
    }
  };

  return (
    <View
      testID="tool-call"
      class={`flex w-full min-w-0 flex-col border-l-2 ${
        failed()
          ? "border-l-destructive"
          : props.event.running
            ? "border-l-primary"
            : "border-l-border"
      }`}
    >
      <View
        role="button"
        focusable
        captureKeys={["enter", "space"]}
        accessibilityLabel={`${label()} ${status()}`}
        accessibilityState={{ expanded: expanded() }}
        onPress={() => expanded.update((value) => !value)}
        onKeyDown={(event) => {
          if (event.key === "Enter" || event.key === " ") {
            expanded.update((value) => !value);
          }
        }}
        class="flex min-h-8 w-full min-w-0 cursor-pointer flex-row items-center gap-2 p-2 hover:bg-secondary"
      >
        <PixelIcon
          name={expanded() ? "chevron-down" : "chevron-right"}
          size="xs"
          tone="muted"
        />
        <If when={props.event.running}>
          <Spinner
            variant="matrix"
            size="sm"
            accessibilityLabel={t("transcript.tool.command_running")}
          />
        </If>
        <Text
          class={`min-w-0 flex-1 truncate font-mono text-meta ${
            failed() ? "text-destructive" : "text-foreground"
          }`}
        >
          {label()}
        </Text>
        <If when={props.event.files.length > 0}>
          <Text class="shrink-0 font-mono text-meta text-muted-foreground">
            {props.event.files.length === 1
              ? t("transcript.tool.file_count_one", {
                  count: props.event.files.length,
                })
              : t("transcript.tool.file_count_many", {
                  count: props.event.files.length,
                })}
          </Text>
        </If>
        <Text
          class={`shrink-0 font-mono text-meta ${
            failed()
              ? "text-destructive"
              : props.event.running
                ? "text-accent-foreground"
                : "text-muted-foreground"
          }`}
        >
          {status()}
        </Text>
      </View>

      <If when={expanded()}>
        <View testID="tool-call-body" class="flex w-full min-w-0 flex-col gap-2 p-2">
          <If when={props.event.description.trim().length > 0}>
            <View class="flex w-full min-w-0 flex-col gap-1">
              <Text class="font-mono text-meta font-bold text-muted-foreground">
                {t("transcript.tool.section.command")}
              </Text>
              <Text class="font-mono text-meta text-foreground">
                {`$ ${props.event.command || t("transcript.tool.command_unavailable")}`}
              </Text>
            </View>
          </If>
          <If when={props.event.command.trim().length === 0 && props.event.description.trim().length === 0}>
            <Text class="font-mono text-meta text-muted-foreground">
              No command was recorded for this step.
            </Text>
          </If>

          <If when={props.event.files.length > 0}>
            <View class="flex w-full min-w-0 flex-col gap-1">
              <View class="flex w-full flex-row items-center gap-2">
                <Text class="font-mono text-meta font-bold text-muted-foreground">
                  {t("transcript.tool.section.files")}
                </Text>
                <View class="flex-1" />
                <If when={hasDiff()}>
                  <Button
                    label={
                      diffOpen()
                        ? t("transcript.tool.diff.hide")
                        : t("transcript.tool.diff.show")
                    }
                    icon={diffOpen() ? "chevron-up" : "chevron-down"}
                    variant="outline"
                    size="xs"
                    onPress={toggleDiff}
                  />
                  <Button
                    label={t("transcript.tool.diff.open_patch")}
                    icon="file-text"
                    variant="ghost"
                    size="xs"
                    onPress={() => {
                      const sessionId = model.activeId();
                      if (!sessionId || !model.client.openPatch(sessionId, props.event.step)) {
                        model.toast(
                          t("transcript.tool.diff.open_patch_failed"),
                          undefined,
                          "danger",
                        );
                      }
                    }}
                  />
                </If>
              </View>
              <View class="flex w-full min-w-0 flex-col">
                <Each of={props.event.files} key={(file, index) => `${file.path}:${index}`}>
                  {(file) => (
                    <View class="flex w-full min-w-0 flex-row items-center gap-2 py-1">
                      <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
                        {file().path}
                      </Text>
                      <Text class="shrink-0 font-mono text-meta text-muted-foreground">
                        {file().binary
                          ? t("transcript.tool.file_binary")
                          : `+${file().added} -${file().removed}`}
                      </Text>
                    </View>
                  )}
                </Each>
              </View>
            </View>
          </If>

          <If when={diffOpen()}>
            <View class="flex w-full min-w-0 flex-col gap-1">
              <If when={diff().loading && !diff().loaded}>
                <View class="flex flex-row items-center gap-2">
                  <Spinner
                    variant="matrix"
                    size="sm"
                    accessibilityLabel={t("transcript.tool.diff.loading_accessibility")}
                  />
                  <Text class="font-mono text-meta text-muted-foreground">
                    {t("transcript.tool.diff.loading")}
                  </Text>
                </View>
              </If>
              <If when={(diff().loadError ?? "").length > 0}>
                <Text class="font-mono text-meta text-destructive">
                  {diff().loadError ?? ""}
                </Text>
              </If>
              <If when={diff().loaded && diff().text.length > 0}>
                <DiffView
                  patch={diff().text}
                  layout="unified"
                  inline="word"
                  indicators="classic"
                  contextLines={3}
                  maxHeight={360}
                  class="w-full"
                />
              </If>
              <If when={diff().loaded && diff().text.length === 0}>
                <Text class="font-mono text-meta text-muted-foreground">
                  {t("transcript.tool.diff.no_text")}
                </Text>
              </If>
              <View class="flex flex-row items-center gap-2">
                <If when={diff().loaded && !diff().eof}>
                  <Button
                    label={t("transcript.tool.diff.load_more")}
                    icon="chevron-down"
                    variant="outline"
                    size="xs"
                    onPress={() => props.onLoadDiff(props.event, true)}
                  />
                </If>
                <If when={diff().loaded && diff().text.length > 0}>
                  <Text class="font-mono text-meta text-muted-foreground">
                    {t("transcript.tool.diff.size", {
                      size: formatBytes(diff().size),
                    })}
                  </Text>
                </If>
              </View>
            </View>
          </If>

          <View class="flex w-full min-w-0 flex-col gap-1">
            <View class="flex w-full flex-row items-center gap-2">
              <Text class="font-mono text-meta font-bold text-muted-foreground">
                {t("transcript.tool.section.output")}
              </Text>
              <View class="flex-1" />
              <Button
                label={
                  outputOpen()
                    ? t("transcript.tool.output.hide")
                    : t("transcript.tool.output.show")
                }
                icon={outputOpen() ? "chevron-up" : "chevron-down"}
                variant="outline"
                size="xs"
                onPress={toggleOutput}
              />
              <If when={props.event.outputPath.length > 0}>
                <Button
                  label={t("transcript.tool.output.open")}
                  icon="file-text"
                  variant="ghost"
                  size="xs"
                  onPress={() => {
                    if (!model.client.openOutput(props.event.outputPath)) {
                      model.toast(
                        t("transcript.tool.output.open_failed"),
                        undefined,
                        "danger",
                      );
                    }
                  }}
                />
              </If>
            </View>
            <If when={!outputOpen()}>
              <Scroll class="max-h-24 w-full">
                <Text class="font-mono text-meta text-muted-foreground">
                  {props.event.outputPreview || t("transcript.tool.output.empty")}
                </Text>
              </Scroll>
            </If>
            <If when={outputOpen()}>
              <If when={output().error !== null}>
                <View class="flex flex-col gap-1">
                  <Text class="font-mono text-meta text-destructive">
                    {output().error ?? ""}
                  </Text>
                  <Button
                    label={t("transcript.tool.output.retry")}
                    icon="refresh"
                    variant="outline"
                    size="xs"
                    onPress={() => props.onLoadOutput(props.event, false)}
                  />
                </View>
              </If>
              <If when={output().loaded}>
                <Scroll class="max-h-75 w-full">
                  <View testID="tool-call-output" class="flex w-full flex-col p-2">
                    <Text class="font-mono text-meta text-foreground">
                      {output().text || t("transcript.tool.output.empty")}
                    </Text>
                  </View>
                </Scroll>
                <View class="flex flex-row flex-wrap items-center gap-2">
                  <If when={!output().eof}>
                    <Button
                      label={t("transcript.tool.output.load_more")}
                      icon="chevron-down"
                      variant="outline"
                      size="xs"
                      onPress={() => props.onLoadOutput(props.event, true)}
                    />
                  </If>
                  <Text class="font-mono text-meta text-muted-foreground">
                    {t("transcript.tool.output.offset", {
                      offset: formatBytes(output().nextOffset),
                      size: formatBytes(output().size),
                    })}
                  </Text>
                </View>
              </If>
              <If when={output().loading && !output().loaded}>
                <View class="flex flex-row items-center gap-2">
                  <Spinner
                    variant="matrix"
                    size="sm"
                    accessibilityLabel={t("transcript.tool.output.loading_accessibility")}
                  />
                  <Text class="font-mono text-meta text-muted-foreground">
                    {t("transcript.tool.output.loading")}
                  </Text>
                </View>
              </If>
            </If>
          </View>
          <If when={shell()}>
            <Text class="font-mono text-meta text-muted-foreground">
              {isSharedShell(props.event)
                ? t("transcript.shell.shared_note")
                : t("transcript.shell.local_note")}
            </Text>
          </If>
          <If when={failed() || stopped()}>
            <Text class="font-mono text-meta text-destructive">
              {failed()
                ? props.event.exitCode !== null
                  ? t("transcript.command.failed_exit", {
                      code: props.event.exitCode,
                    })
                  : t("transcript.command.failed")
                : t("transcript.command.stopped")}
            </Text>
          </If>
        </View>
      </If>
    </View>
  );
}

function TranscriptThinking(props: {
  event: EventRow;
  interrupted?: () => boolean;
  open: () => boolean;
  onOpenChange: (next: boolean) => void;
}) {
  return (
    <View testID="transcript-thinking" class="w-full min-w-0">
      <ThinkingBlock
        text={() => props.event.text}
        running={() => props.event.streaming}
        interrupted={props.interrupted}
        collapsed={() => !props.open()}
        defaultCollapsed={true}
        onCollapsedChange={(collapsed) => props.onOpenChange(!collapsed)}
      />
    </View>
  );
}

function transcriptEventKey(event: EventRow, index: number): string {
  if (event.kind === "tool") {
    return event.callId ? `tool:${event.callId}` : `tool:${event.step || index}:${index}`;
  }
  return `${event.kind}:${index}`;
}

interface TranscriptRow {
  key: string;
  index: number;
  event: EventRow;
}

function WorkFold(props: {
  rows: TranscriptRow[];
  live: boolean;
  runningLabel: string;
  model: AppModel;
  open: () => boolean;
  onOpenChange: (next: boolean) => void;
  outputFor: (event: EventRow) => ToolOutputView | undefined;
  diffFor: (event: EventRow) => ToolDiffView | undefined;
  interrupted?: (row: TranscriptRow) => boolean;
  onLoadOutput: (event: EventRow, append: boolean) => void;
  onLoadDiff: (event: EventRow, append: boolean) => void;
  thinkingOpenFor: (key: string, event: EventRow) => boolean;
  onThinkingOpenChange: (key: string, next: boolean) => void;
}) {
  const open = () => props.open();
  let openedForFind = "";
  effect(() => {
    const query = props.model.findQuery().trim();
    if (!query) {
      openedForFind = "";
      return;
    }
    if (openedForFind === query) {
      return;
    }
    if (
      props.rows.some((row) =>
        eventMatchesFind(row.event, props.model.state(), props.model.outputs(), query),
      )
    ) {
      openedForFind = query;
      if (!open()) {
        props.onOpenChange(true);
      }
    }
  });
  const tools = () =>
    props.rows
      .map((row) => row.event)
      .filter((event) => event.kind === "tool");
  const failedCount = () => tools().filter(toolFailed).length;
  const stoppedCount = () => tools().filter(toolStopped).length;
  const totalDuration = () =>
    tools().reduce((sum, event) => sum + (event.running ? 0 : event.durationMs), 0);
  const summary = () => {
    if (props.live) {
      if (props.runningLabel.trim().length > 0) {
        return props.runningLabel;
      }
      return t("transcript.work.working");
    }
    const parts = [t("transcript.work.worked")];
    const duration = totalDuration();
    if (duration >= 1200) {
      parts[0] = t("transcript.work.worked_for", {
        duration: durationLabel(duration),
      });
    }
    if (failedCount() > 0) {
      parts.push(t("transcript.work.failed", { count: failedCount() }));
    }
    if (stoppedCount() > 0) {
      parts.push(t("transcript.work.stopped", { count: stoppedCount() }));
    }
    return parts.join(" · ");
  };
  const renderable = () =>
    props.rows.some((row) =>
      row.event.kind === "thinking" ||
      row.event.kind === "assistant" ||
      row.event.kind === "note"
        ? row.event.text.trim().length > 0
        : true,
    );
  return (
    <View testID="work-fold" class="flex w-full min-w-0 flex-col">
      <View
        testID="work-fold-toggle"
        role="button"
        focusable
        captureKeys={["enter", "space"]}
        accessibilityLabel={summary()}
        accessibilityState={{ expanded: open() }}
        onPress={() => props.onOpenChange(!open())}
        onKeyDown={(event) => {
          if (event.key === "Enter" || event.key === " ") {
            props.onOpenChange(!open());
          }
        }}
        class="flex min-h-7 w-full min-w-0 cursor-pointer flex-row items-center gap-2 p-1 hover:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        <PixelIcon
          name={open() ? "chevron-down" : "chevron-right"}
          size="xs"
          tone="muted"
        />
        <If when={props.live}>
          <Spinner
            variant="matrix"
            size="sm"
            accessibilityLabel={props.runningLabel.trim() || t("transcript.work.working")}
          />
        </If>
        <Text
          class={`min-w-0 flex-1 truncate font-mono text-meta ${
            props.live ? "text-foreground" : "text-muted-foreground"
          }`}
        >
          {summary()}
        </Text>
      </View>
      <If when={open()}>
        <View testID="work-fold-body" class="flex w-full min-w-0 flex-col gap-2 py-1">
          <Each of={props.rows} key={(row) => row.key}>
            {(row) => (
              <>
                <If when={row().event.kind === "thinking" && row().event.text.trim().length > 0}>
                  <TranscriptThinking
                    event={row().event}
                    interrupted={() => props.interrupted?.(row()) ?? false}
                    open={() => props.thinkingOpenFor(row().key, row().event)}
                    onOpenChange={(next) => props.onThinkingOpenChange(row().key, next)}
                  />
                </If>
                <If when={row().event.kind === "tool"}>
                  <ToolStep
                    event={row().event}
                    model={props.model}
                    output={() => props.outputFor(row().event)}
                    diff={() => props.diffFor(row().event)}
                    onLoadOutput={props.onLoadOutput}
                    onLoadDiff={props.onLoadDiff}
                  />
                </If>
                <If when={row().event.kind === "assistant" && row().event.text.trim().length > 0}>
                  <View testID="work-fold-assistant" class="py-1">
                    <MarkdownBlock text={row().event.text} model={props.model} />
                  </View>
                </If>
                <If when={row().event.kind === "note"}>
                  <Text
                    class={`p-1 font-mono text-meta ${
                      row().event.error ? "text-destructive" : "text-muted-foreground"
                    }`}
                  >
                    {localizeHostMessage(row().event.text)}
                  </Text>
                </If>
                <If when={row().event.kind === "cancelled"}>
                  <View class="flex w-full flex-row items-center gap-2 p-1">
                    <View class="h-px flex-1 bg-border" />
                    <Text class="font-mono text-meta font-bold text-muted-foreground">
                      {t("transcript.cancelled")}
                    </Text>
                    <View class="h-px flex-1 bg-border" />
                  </View>
                </If>
              </>
            )}
          </Each>
        </View>
      </If>
    </View>
  );
}

function UserMessage(props: { event: EventRow; model: AppModel; active: boolean }) {
  const model = props.model;
  const event = props.event;
  const message = () => splitMessageFiles(event.text);
  const imageKey = (image: EventRow["images"][number], index: number) =>
    `${image.name}:${image.mime}:${image.bytes}:${index}`;
  const previewImages = () =>
    event.images.filter((image) => (image.dataUrl ?? "").length > 0);
  const plainImages = () =>
    event.images.filter((image) => (image.dataUrl ?? "").length === 0);
  const openImagePreview = (image: EventRow["images"][number]) => {
    const items = event.images
      .filter((item) => (item.dataUrl ?? "").length > 0)
      .map((item) => ({
        src: item.dataUrl ?? "",
        title: item.name,
        path: null,
      }));
    if (items.length === 0) {
      return;
    }
    const index = items.findIndex((item) => item.src === image.dataUrl);
    model.openLightbox(items, index < 0 ? 0 : index);
  };
  return (
    <View
      testID="user-message"
      class="flex w-full min-w-0 flex-col items-end gap-1"
    >
      <If when={event.images.length > 0}>
        <View class="flex max-w-18/25 min-w-0 flex-col items-end gap-2">
          <If when={platform.idiom === "terminal"}>
            <View class="flex flex-wrap flex-row justify-end gap-2">
              <Each of={event.images} key={(image, index) => imageKey(image, index)}>
                {(image) => (
                  <>
                    <If when={(image().dataUrl ?? "").length > 0}>
                      <View
                        role="button"
                        focusable
                        accessibilityLabel={t("transcript.image.attached_accessibility", {
                          name: image().name,
                        })}
                        onPress={() => openImagePreview(image())}
                        class="min-w-0 max-w-compact cursor-pointer border border-border bg-background px-2 py-1"
                      >
                        <Text class="truncate font-mono text-meta text-foreground">
                          {`IMG ${image().name} · ${imageAttachmentMeta(image())}`}
                        </Text>
                      </View>
                    </If>
                    <If when={(image().dataUrl ?? "").length === 0}>
                      <View
                        role="group"
                        accessibilityLabel={t("transcript.image.attached_accessibility", {
                          name: image().name,
                        })}
                        class="min-w-0 max-w-compact border border-border bg-background px-2 py-1"
                      >
                        <Text class="truncate font-mono text-meta text-foreground">
                          {`IMG ${image().name} · ${imageAttachmentMeta(image())}`}
                        </Text>
                      </View>
                    </If>
                  </>
                )}
              </Each>
            </View>
          </If>
          <If when={platform.idiom !== "terminal"}>
            <If when={event.images.some((image) => (image.dataUrl ?? "").length > 0)}>
              <View class="flex flex-wrap flex-row justify-end gap-2">
                <Each of={previewImages()} key={(image, index) => imageKey(image, index)}>
                  {(image) => (
                    <View
                      role="button"
                      focusable
                      accessibilityLabel={t("transcript.image.attached_accessibility", {
                        name: image().name,
                      })}
                      onPress={() => openImagePreview(image())}
                      class="cursor-pointer border border-border bg-card"
                    >
                      <Image
                        src={image().dataUrl ?? ""}
                        class="max-h-60 max-w-80 object-contain"
                      />
                    </View>
                  )}
                </Each>
              </View>
            </If>
            <View class="flex flex-wrap flex-row justify-end gap-2">
              <Each of={plainImages()} key={(image, index) => imageKey(image, index)}>
                {(image) => (
                  <Attachment
                    name={image().name}
                    meta={imageAttachmentMeta(image())}
                    glyph="IMG"
                    status="ready"
                    size="xs"
                    accessibilityLabel={t("transcript.image.attached_accessibility", {
                      name: image().name,
                    })}
                  />
                )}
              </Each>
            </View>
          </If>
        </View>
      </If>
      <If when={message().files.length > 0}>
        <View
          testID="user-message-files"
          role="group"
          accessibilityLabel={t("transcript.file.attached_files")}
          class="flex max-w-18/25 min-w-0 flex-wrap flex-row justify-end gap-2"
        >
          <Each of={message().files} key={(file, index) => `${file.path}:${index}`}>
            {(file) => (
              <View
                role="button"
                focusable
                accessibilityLabel={t("transcript.file.open_accessibility", {
                  name: file().name,
                })}
                onPress={() => openLocalFile(model, file().path)}
                onKeyDown={(event) => {
                  if (event.key === "Enter" || event.key === " ") {
                    openLocalFile(model, file().path);
                  }
                }}
                class="flex min-w-0 max-w-65 cursor-pointer flex-row items-center gap-2 border border-border bg-card px-2 py-1 hover:border-primary focus-visible:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
              >
                <FileTypeIcon path={file().path} size="xs" />
                <Text class="min-w-0 truncate font-mono text-meta text-foreground">
                  {file().name}
                </Text>
                <Text class="shrink-0 font-mono text-meta text-muted-foreground">
                  {fileTypeDescriptor(file().path).label}
                </Text>
              </View>
            )}
          </Each>
        </View>
      </If>
      <If when={message().text.trim().length > 0}>
        <View class="flex max-w-18/25 min-w-0 flex-col border border-border bg-card px-3 py-2">
          <Text class="font-mono text-body leading-relaxed text-foreground">
            {message().text}
          </Text>
        </View>
      </If>
      <View class="flex flex-row items-center gap-1">
        <CopyActionButton
          model={model}
          text={event.text}
          label={t("transcript.message.copy")}
          copiedLabel={t("transcript.message.copied")}
          terminalLabel={t("transcript.common.copy")}
          terminalCopiedLabel={t("transcript.common.copied_terminal")}
        />
        <If when={event.turn !== null && event.turn !== undefined}>
          <WithTooltip label={t("transcript.message.rewind")}>
            <Button
              label={platform.idiom === "terminal" ? t("transcript.message.rewind_action") : null}
              icon={platform.idiom === "terminal" ? undefined : "undo"}
              variant="ghost"
              size={platform.idiom === "terminal" ? "xs" : "icon-xs"}
              accessibilityLabel={t("transcript.message.rewind")}
              disabled={model.state().running}
              onPress={() => model.requestRewind(event)}
            />
          </WithTooltip>
        </If>
      </View>
    </View>
  );
}

function ChangesChip(props: { model: AppModel; turn: number }) {
  const checkpoint = () =>
    props.model
      .state()
      .checkpoints.find((item) => item.turn === props.turn) ?? null;
  const files = () => checkpoint()?.files ?? [];
  const added = () => files().reduce((sum, file) => sum + file.added, 0);
  const removed = () => files().reduce((sum, file) => sum + file.removed, 0);
  return (
    <If when={(checkpoint()?.fileCount ?? 0) > 0}>
      <View class="flex w-full flex-row items-center gap-2">
        <View
          role="button"
          focusable
          accessibilityLabel={t("transcript.changes.accessibility", {
            count: checkpoint()?.fileCount ?? 0,
          })}
          onPress={() => props.model.openDrawer("changes")}
          class="flex cursor-pointer flex-row items-center gap-2 border border-border bg-background px-2 py-1 hover:border-primary"
        >
          <PixelIcon name="pencil" size="xs" tone="muted" />
          <Text class="font-mono text-meta text-foreground">
            {(checkpoint()?.fileCount ?? 0) === 1
              ? t("transcript.changes.label_one", {
                  count: checkpoint()?.fileCount ?? 0,
                })
              : t("transcript.changes.label_many", {
                  count: checkpoint()?.fileCount ?? 0,
                })}
          </Text>
          <Text class="font-mono text-meta text-accent-foreground">{`+${added()}`}</Text>
          <Text class="font-mono text-meta text-destructive">{`-${removed()}`}</Text>
        </View>
      </View>
    </If>
  );
}

export function TranscriptView(props: { model: AppModel }) {
  const model = props.model;
  const snapshot = () => model.state();
  const active = () => snapshot().activeId !== null;
  const events = () => snapshot().events;
  const untrustedProject = () => {
    const project = snapshot().currentProject;
    return project.cwd.length > 0 && project.exists && !project.trusted ? project : null;
  };
  const currentSessionId = computed(() => snapshot().activeId);
  const visibleCount = linkedSignal(() => {
    currentSessionId();
    return PAGE_SIZE;
  });
  const transcriptHeight = signal(0);
  const railBounds = signal({ x: 0, y: 0, width: 0, height: 0 });
  const dotCenters = signal<Record<string, number>>({});
  const previewHeight = signal(0);
  const workFoldOpen = signal<Record<string, boolean>>({});
  const setWorkFoldOpen = (key: string, next: boolean) => {
    workFoldOpen.update((current) =>
      current[key] === next ? current : { ...current, [key]: next },
    );
  };
  const thinkingOpen = linkedSignal<Record<string, boolean>>(() => {
    model.findQuery();
    return {};
  });
  const setThinkingOpen = (key: string, next: boolean) => {
    thinkingOpen.update((current) =>
      current[key] === next ? current : { ...current, [key]: next },
    );
  };
  const thinkingIsOpen = (key: string, event: EventRow) => {
    const stored = thinkingOpen()[key];
    if (stored !== undefined) {
      return stored;
    }
    if (event.streaming && event.text.trim().length > 0) {
      return true;
    }
    const query = model.findQuery().trim().toLowerCase();
    return query.length > 0 && event.text.toLowerCase().includes(query);
  };
  const groupKey = (
    group: { user: EventRow | null; events: EventRow[] },
    index = 0,
  ) => {
    const session = snapshot().activeId ?? "";
    const turn = group.user?.turn;
    if (turn !== null && turn !== undefined) {
      return `${session}:turn:${turn}`;
    }
    const anchor = group.user ?? group.events[0];
    return `${session}:${anchor?.kind ?? "empty"}:${
      anchor?.callId || anchor?.step || index
    }`;
  };
  const following = signal(true);
  const newContentBaseline = signal("");
  const newContentCount = computed(() => {
    const current = snapshot();
    if (following()) {
      return 0;
    }
    const baseline = newContentBaseline();
    if (!baseline) {
      return 0;
    }
    const currentEvents = current.events;
    const last = currentEvents[currentEvents.length - 1];
    const streamed = last ? last.text.length : 0;
    const [baselineSession, baselineCount, baselineStreamed] = baseline.split(":");
    if (baselineSession !== (current.activeId ?? "")) {
      return 0;
    }
    const newEvents = Math.max(0, currentEvents.length - Number(baselineCount));
    const grew = newEvents === 0 && streamed !== Number(baselineStreamed);
    return newEvents + (grew ? 1 : 0);
  });
  const hoverTurn = linkedSignal<number | null>(() => {
    currentSessionId();
    return null;
  });
  const railFocus = linkedSignal(() => {
    currentSessionId();
    return -1;
  });
  const railFocused = linkedSignal(() => {
    currentSessionId();
    return false;
  });
  const turnRefs: Record<
    string,
    {
      reveal: (options?: {
        vertical?: "start" | "center" | "end" | "nearest";
        animated?: boolean;
      }) => void;
    }
  > = {};

  const outputKey = (event: EventRow) =>
    `${snapshot().activeId ?? ""}:${event.callId || event.outputPath || event.command}`;
  const diffKey = (event: EventRow) =>
    `${snapshot().activeId ?? ""}:${event.callId || event.patchPath || String(event.step)}`;

  const updateOutput = (key: string, patch: (current: ToolOutputView) => ToolOutputView) => {
    model.outputs.update((current) => ({
      ...current,
      [key]: patch(current[key] ?? emptyToolOutput()),
    }));
  };
  const updateDiff = (key: string, patch: (current: ToolDiffView) => ToolDiffView) => {
    model.diffs.update((current) => ({
      ...current,
      [key]: patch(current[key] ?? emptyToolDiff()),
    }));
  };

  const loadOutput = (event: EventRow, append: boolean) => {
    if (!event.outputPath) {
      updateOutput(outputKey(event), (current) => ({
        ...current,
        loaded: true,
        loading: false,
        error: t("transcript.output.no_file_recorded"),
      }));
      return;
    }
    const key = outputKey(event);
    const current = model.outputs()[key] ?? emptyToolOutput();
    const offset = append ? current.nextOffset : 0;
    updateOutput(key, (value) => ({ ...value, loading: true, error: null }));
    const chunk = parseOutputChunk(
      model.client.loadOutput(event.outputPath, offset, OUTPUT_CHUNK),
    );
    if (!chunk.ok) {
      updateOutput(key, (value) => ({
        ...value,
        loading: false,
        error: chunk.error ?? t("transcript.output.unavailable"),
      }));
      return;
    }
    updateOutput(key, (value) => ({
      ...value,
      loading: false,
      loaded: true,
      text: append ? value.text + (chunk.text ?? "") : chunk.text ?? "",
      nextOffset: chunk.nextOffset ?? offset,
      eof: chunk.eof ?? true,
      size: chunk.size ?? value.size,
      error: null,
    }));
  };

  const loadDiff = (event: EventRow, append: boolean) => {
    const sessionId = snapshot().activeId;
    if (!sessionId || event.step <= 0) {
      updateDiff(diffKey(event), (value) => ({
        ...value,
        loaded: true,
        loading: false,
        loadError: t("transcript.diff.no_patch_recorded"),
      }));
      return;
    }
    const key = diffKey(event);
    const current = model.diffs()[key] ?? emptyToolDiff();
    const offset = append ? current.text.length : 0;
    updateDiff(key, (value) => ({ ...value, loading: true, loadError: null }));
    const chunk = parseOutputChunk(
      model.client.loadPatch(sessionId, event.step, offset, DIFF_CHUNK),
    );
    if (!chunk.ok) {
      updateDiff(key, (value) => ({
        ...value,
        loading: false,
        loadError: chunk.error ?? t("transcript.diff.unavailable"),
      }));
      return;
    }
    updateDiff(key, (value) => ({
      ...value,
      loading: false,
      loaded: true,
      text: append ? value.text + (chunk.text ?? "") : chunk.text ?? "",
      eof: chunk.eof ?? true,
      size: chunk.size ?? value.size,
      loadError: null,
    }));
  };

  const groupTurns = () => {
    const groups: { user: EventRow | null; events: EventRow[] }[] = [];
    let current: { user: EventRow | null; events: EventRow[] } = {
      user: null,
      events: [],
    };
    for (const event of events()) {
      if (event.kind === "user") {
        if (current.user || current.events.length > 0) {
          groups.push(current);
        }
        current = { user: event, events: [] };
      } else {
        current.events.push(event);
      }
    }
    if (current.user || current.events.length > 0) {
      groups.push(current);
    }
    return groups;
  };

  const runningLabel = (group: { events: EventRow[] }) => {
    const runningTools = group.events.filter((event) => event.kind === "tool" && event.running);
    const last = runningTools[runningTools.length - 1];
    if (last) {
      return last.description.trim() || last.command.trim() || t("transcript.work.working");
    }
    if (
      group.events.some(
        (event) =>
          event.kind === "assistant" && event.streaming && event.text.trim().length > 0,
      )
    ) {
      return t("transcript.work.responding");
    }
    if (group.events.some((event) => event.kind === "thinking" && event.streaming)) {
      return t("components.thinking_block.summary.running");
    }
    return t("transcript.work.working");
  };

  const isContentEvent = (event: EventRow) =>
    event.kind === "tool" ||
    ((event.kind === "assistant" ||
      event.kind === "thinking" ||
      event.kind === "note") &&
      event.text.trim().length > 0);
  const thinkingInterrupted = (
    group: { user: EventRow | null; events: EventRow[] },
    position: number,
  ) => {
    if (position >= 0) {
      const after = group.events.slice(position + 1);
      if (after.some((item) => item.kind === "cancelled")) {
        return !after.some(
          (item) => item.kind !== "cancelled" && !isShellEvent(item) && isContentEvent(item),
        );
      }
    }
    const current = snapshot();
    if (
      !current.activeId ||
      !["cancelled", "interrupted", "stopped"].includes(current.status)
    ) {
      return false;
    }
    const lastUser = [...current.events]
      .reverse()
      .find((item) => item.kind === "user");
    if ((lastUser?.turn ?? null) !== (group.user?.turn ?? null)) {
      return false;
    }
    let lastContentPosition = -1;
    for (let index = group.events.length - 1; index >= 0; index -= 1) {
      const item = group.events[index];
      if (item.kind !== "cancelled" && !isShellEvent(item) && isContentEvent(item)) {
        lastContentPosition = index;
        break;
      }
    }
    return lastContentPosition === position;
  };

  const currentFindEvent = () => {
    const query = model.findQuery().trim();
    if (!query) {
      return null;
    }
    const matches = findMatches(snapshot(), model.outputs(), query);
    return matches.length > 0
      ? matches[Math.min(Math.max(model.findIndex(), 0), matches.length - 1)] ?? null
      : null;
  };

  const renderShells = (events: EventRow[]) => {
    const shells = events.filter(isShellEvent);
    if (shells.length === 0) {
      return null;
    }
    return (
      <Each of={shells} key={(event, index) => transcriptEventKey(event, index)}>
        {(event) => (
          <ToolStep
            event={event()}
            model={model}
            output={() => model.outputs()[outputKey(event())]}
            diff={() => model.diffs()[diffKey(event())]}
            onLoadOutput={loadOutput}
            onLoadDiff={loadDiff}
          />
        )}
      </Each>
    );
  };

  const renderWork = (group: { user: EventRow | null; events: EventRow[] }, live: boolean) => {
    const turn = group.user?.turn ?? 0;
    const foldKey = groupKey(group);
    const rowsFor = (predicate: (event: EventRow, index: number) => boolean) => {
      const rows: TranscriptRow[] = [];
      for (let index = 0; index < group.events.length; index += 1) {
        const event = group.events[index];
        if (predicate(event, index)) {
          rows.push({
            key: `${foldKey}:${transcriptEventKey(event, index)}`,
            index,
            event,
          });
        }
      }
      return rows;
    };
    const answerIndex = (() => {
      for (let index = group.events.length - 1; index >= 0; index -= 1) {
        const event = group.events[index];
        if (event.kind === "assistant" && event.text.trim().length > 0) {
          return index;
        }
      }
      return -1;
    })();
    if (live) {
      const assistantRows = rowsFor(
        (event) => event.kind === "assistant" && event.text.trim().length > 0,
      );
      const workRows = rowsFor(
        (event) => event.kind !== "assistant" && !isShellEvent(event),
      );
      return (
        <View class="flex w-full min-w-0 flex-col gap-2">
          <Each of={assistantRows} key={(row) => row.key}>
            {(row) => (
              <MarkdownBlock
                text={row().event.text}
                streaming={row().event.streaming}
                model={model}
              />
            )}
          </Each>
          <WorkFold
            rows={workRows}
            live
            runningLabel={runningLabel(group)}
            model={model}
            open={() => workFoldOpen()[foldKey] ?? false}
            onOpenChange={(next) => setWorkFoldOpen(foldKey, next)}
            outputFor={(event) => model.outputs()[outputKey(event)]}
            diffFor={(event) => model.diffs()[diffKey(event)]}
            interrupted={(row) => thinkingInterrupted(group, row.index)}
            onLoadOutput={loadOutput}
            onLoadDiff={loadDiff}
            thinkingOpenFor={thinkingIsOpen}
            onThinkingOpenChange={setThinkingOpen}
          />
          {renderShells(group.events)}
        </View>
      );
    }
    const answer = answerIndex >= 0 ? group.events[answerIndex] : null;
    const workRows = rowsFor(
      (event, index) =>
        (answer === null || index < answerIndex) &&
        event.kind !== "cancelled" &&
        !isShellEvent(event),
    );
    const trailingRows = answer
      ? rowsFor((event, index) => index > answerIndex && !isShellEvent(event))
      : rowsFor((event) => event.kind === "cancelled" && !isShellEvent(event));
    const renderableWork = workRows.some(
      (row) =>
        row.event.kind === "tool" ||
        row.event.kind === "note" ||
        ((row.event.kind === "assistant" || row.event.kind === "thinking") &&
          row.event.text.trim().length > 0),
    );
    return (
      <View class="flex w-full min-w-0 flex-col gap-2">
        <If when={renderableWork}>
          <WorkFold
            rows={workRows}
            live={false}
            runningLabel=""
            model={model}
            open={() => workFoldOpen()[foldKey] ?? false}
            onOpenChange={(next) => setWorkFoldOpen(foldKey, next)}
            outputFor={(event) => model.outputs()[outputKey(event)]}
            diffFor={(event) => model.diffs()[diffKey(event)]}
            interrupted={(row) => thinkingInterrupted(group, row.index)}
            onLoadOutput={loadOutput}
            onLoadDiff={loadDiff}
            thinkingOpenFor={thinkingIsOpen}
            onThinkingOpenChange={setThinkingOpen}
          />
        </If>
        <If when={answer !== null}>
          <View testID="assistant-message" class="flex w-full min-w-0 flex-col gap-1">
            <MarkdownBlock text={answer?.text ?? ""} model={model} />
            <View class="flex flex-row items-center gap-1">
              <CopyActionButton
                model={model}
                text={answer?.text ?? ""}
                label={t("transcript.reply.copy")}
                copiedLabel={t("transcript.reply.copied")}
                terminalLabel={t("transcript.common.copy")}
                terminalCopiedLabel={t("transcript.common.copied_terminal")}
              />
              <If when={turn > 0}>
                <WithTooltip label={t("transcript.reply.branch")}>
                  <Button
                    label={platform.idiom === "terminal" ? t("transcript.reply.branch_action") : null}
                    icon={platform.idiom === "terminal" ? undefined : "git-branch"}
                    variant="ghost"
                    size={platform.idiom === "terminal" ? "xs" : "icon-xs"}
                    accessibilityLabel={t("transcript.reply.branch")}
                    disabled={snapshot().running}
                    onPress={() => model.branchAtTurn(turn)}
                  />
                </WithTooltip>
              </If>
            </View>
          </View>
        </If>
        <If when={group.user?.turn !== null && group.user?.turn !== undefined}>
          <ChangesChip model={model} turn={group.user?.turn ?? 0} />
        </If>
        <Each of={trailingRows} key={(row) => row.key}>
          {(row) => (
            <>
              <If when={row().event.kind === "thinking" && row().event.text.trim().length > 0}>
                <TranscriptThinking
                  event={row().event}
                  interrupted={() => thinkingInterrupted(group, row().index)}
                  open={() => thinkingIsOpen(row().key, row().event)}
                  onOpenChange={(next) => setThinkingOpen(row().key, next)}
                />
              </If>
              <If when={row().event.kind === "tool"}>
                <ToolStep
                  event={row().event}
                  model={model}
                  output={() => model.outputs()[outputKey(row().event)]}
                  diff={() => model.diffs()[diffKey(row().event)]}
                  onLoadOutput={loadOutput}
                  onLoadDiff={loadDiff}
                />
              </If>
              <If when={row().event.kind === "assistant" && row().event.text.trim().length > 0}>
                <MarkdownBlock text={row().event.text} model={model} />
              </If>
              <If when={row().event.kind === "note"}>
                <Text
                  class={`px-1 font-mono text-meta ${
                    row().event.error ? "text-destructive" : "text-muted-foreground"
                  }`}
                >
                  {localizeHostMessage(row().event.text)}
                </Text>
              </If>
              <If when={row().event.kind === "cancelled"}>
                <View class="flex w-full flex-row items-center gap-2 py-1">
                  <View class="h-px flex-1 bg-border" />
                  <Text class="font-mono text-meta font-bold text-muted-foreground">
                    {t("transcript.cancelled")}
                  </Text>
                  <View class="h-px flex-1 bg-border" />
                </View>
              </If>
            </>
          )}
        </Each>
        {renderShells(group.events)}
      </View>
    );
  };

  const turns = () => groupTurns();
  const currentMatch = () => currentFindEvent();
  const visibleStart = () => Math.max(0, turns().length - visibleCount());
  const visibleTurns = () => {
    const all = turns();
    return all.slice(visibleStart());
  };
  const railTurns = () => {
    const all = turns();
    const height = railBounds().height;
    const maxDots = height > 0 ? Math.max(1, Math.floor(height / 4)) : all.length;
    if (all.length <= maxDots) {
      return all.map((group, index) => ({ group, index }));
    }
    const focus = hoverTurn() ?? railFocus();
    const anchor = focus >= 0 && focus < all.length ? focus : all.length - 1;
    const start = Math.max(
      0,
      Math.min(all.length - maxDots, anchor - Math.floor(maxDots / 2)),
    );
    return all
      .slice(start, start + maxDots)
      .map((group, offset) => ({ group, index: start + offset }));
  };
  const railDotSize = () => {
    const height = railBounds().height;
    const count = railTurns().length;
    if (height <= 0 || count <= 1) {
      return 8;
    }
    return Math.max(2, Math.min(8, Math.floor(height / count)));
  };
  const railDotGap = () => {
    const height = railBounds().height;
    const count = railTurns().length;
    if (height <= 0 || count <= 1) {
      return 4;
    }
    const size = railDotSize();
    return Math.max(
      0,
      Math.min(4, Math.floor((height - count * size) / Math.max(1, count - 1))),
    );
  };
  const previewTargetKey = () => {
    const index = hoverTurn();
    if (index === null) {
      return "";
    }
    const all = turns();
    if (index < 0 || index >= all.length) {
      return "";
    }
    return groupKey(all[index], index);
  };
  const previewTop = () => {
    const index = hoverTurn();
    const rail = railBounds();
    let center: number | null = null;
    if (index !== null) {
      const dot = dotCenters()[previewTargetKey()];
      center =
        dot !== undefined
          ? rail.y + dot
          : rail.height > 0
            ? rail.y + rail.height / 2
            : null;
    }
    if (center === null) {
      return 8;
    }
    const height = previewHeight();
    const top = center - height / 2;
    const room = transcriptHeight();
    if (room > 0) {
      return Math.max(8, Math.min(Math.max(8, room - height - 8), top));
    }
    return Math.max(8, top);
  };
  const turnTitle = (group: { user: EventRow | null; events: EventRow[] }) => {
    const userText = (group.user?.text ?? "").trim().split("\n")[0] ?? "";
    if (userText.length > 0) {
      return userText.length > 48 ? `${userText.slice(0, 48)}…` : userText;
    }
    const shell = group.events.find(isShellEvent);
    if (shell) {
      const command = shell.command.trim().split("\n")[0] ?? "";
      return command.length > 0 ? `$ ${command}` : t("transcript.turn.shell_command");
    }
    const text = group.events
      .map((event) => event.text.trim().split("\n")[0] ?? "")
      .find((value) => value.length > 0);
    return text && text.length > 48 ? `${text.slice(0, 48)}…` : text || t("transcript.turn.fallback");
  };
  const turnPreview = (group: { user: EventRow | null; events: EventRow[] }) => {
    for (let index = group.events.length - 1; index >= 0; index -= 1) {
      const event = group.events[index];
      if ((event.kind === "assistant" || event.kind === "note") && event.text.trim().length > 0) {
        const text = event.text.trim().replace(/\s+/g, " ");
        return text.length > 180 ? `${text.slice(0, 180)}…` : text;
      }
    }
    const userText = (group.user?.text ?? "").trim().replace(/\s+/g, " ");
    if (userText.length > 0) {
      return userText.length > 180 ? `${userText.slice(0, 180)}…` : userText;
    }
    return group.events.some(isShellEvent)
      ? t("transcript.turn.preview_shell")
      : t("transcript.turn.preview_waiting");
  };
  const jumpToTurn = (index: number) => {
    const all = turns();
    if (index < 0 || index >= all.length) {
      return;
    }
    const start = visibleStart();
    if (index < start) {
      visibleCount.set(Math.max(PAGE_SIZE, all.length - index));
    }
    railFocus.set(index);
    const target = all[index];
    const key =
      target?.user?.turn !== null && target?.user?.turn !== undefined
        ? `turn:${target.user.turn}`
        : `index:${index}`;
    setTimeout(() => {
      turnRefs[key]?.reveal({
        vertical: "start",
        animated: !reduceMotion(),
      });
    }, 0);
  };
  const moveRailFocus = (delta: number | "first" | "last") => {
    const total = turns().length;
    if (total === 0) {
      return;
    }
    let next = railFocus();
    if (next < 0) {
      next = total - 1;
    } else if (delta === "first") {
      next = 0;
    } else if (delta === "last") {
      next = total - 1;
    } else {
      next = Math.max(0, Math.min(total - 1, next + delta));
    }
    railFocus.set(next);
    hoverTurn.set(next);
    const start = visibleStart();
    if (next < start) {
      visibleCount.set(Math.max(PAGE_SIZE, total - next));
    }
  };
  effect(() => {
    if (!railFocused()) {
      return;
    }
    cleanup(
      keymap.bind("up", () => moveRailFocus(-1), {
        overFocused: true,
        repeat: true,
      }),
    );
    cleanup(
      keymap.bind("down", () => moveRailFocus(1), {
        overFocused: true,
        repeat: true,
      }),
    );
    cleanup(
      keymap.bind("home", () => moveRailFocus("first"), { overFocused: true }),
    );
    cleanup(
      keymap.bind("end", () => moveRailFocus("last"), { overFocused: true }),
    );
    cleanup(
      keymap.bind(
        "enter",
        () => {
          if (railFocus() >= 0) {
            jumpToTurn(railFocus());
          }
        },
        { overFocused: true },
      ),
    );
    cleanup(
      keymap.bind(
        "space",
        () => {
          if (railFocus() >= 0) {
            jumpToTurn(railFocus());
          }
        },
        { overFocused: true },
      ),
    );
  });

  let lastFindReveal = "";
  effect(() => {
    const query = model.findQuery().trim();
    if (!query) {
      lastFindReveal = "";
      return;
    }
    const matches = findMatches(snapshot(), model.outputs(), query);
    if (matches.length === 0) {
      return;
    }
    const index = Math.min(Math.max(model.findIndex(), 0), matches.length - 1);
    const target = matches[index];
    const key = `${query}|${index}|${target.kind}|${target.callId || target.text.slice(0, 48)}`;
    if (key === lastFindReveal) {
      return;
    }
    lastFindReveal = key;
    const all = groupTurns();
    const groupIndex = all.findIndex(
      (group) => group.user === target || group.events.includes(target),
    );
    if (groupIndex < 0) {
      return;
    }
    if (groupIndex < visibleStart()) {
      visibleCount.set(Math.max(PAGE_SIZE, all.length - groupIndex));
    }
    const targetGroup = all[groupIndex];
    const targetKey =
      targetGroup?.user?.turn !== null && targetGroup?.user?.turn !== undefined
        ? `turn:${targetGroup.user.turn}`
        : `index:${groupIndex}`;
    setTimeout(() => {
      turnRefs[targetKey]?.reveal({
        vertical: "center",
        animated: !reduceMotion(),
      });
    }, 0);
  });

  return (
    <View testID="transcript" class="flex min-h-0 min-w-0 flex-1 flex-col bg-background">
      <If when={untrustedProject() !== null}>
        <View class="flex w-full shrink-0 flex-col p-3 pb-0">
          <NoticeBanner
            tone="warning"
            title={t("transcript.trust.title")}
            body={t("transcript.trust.body")}
            actions={[
              { id: "trust", label: t("transcript.trust.action"), primary: true },
            ]}
            onAction={() => {
              const project = untrustedProject();
              if (project) {
                model.trustProject(project.cwd);
              }
            }}
          />
        </View>
      </If>
      <If when={!active()}>
        <Welcome model={model} />
      </If>
      <If when={active()}>
        <If when={snapshot().loading && events().length === 0}>
          <View class="flex w-full flex-row items-center gap-2 px-4 py-2">
            <Spinner
              variant="matrix"
              size="sm"
              accessibilityLabel={t("transcript.loading")}
            />
            <Text class="font-mono text-meta text-muted-foreground">
              {t("transcript.waiting_host_events")}
            </Text>
          </View>
        </If>
        <If when={events().length === 0 && !snapshot().loading}>
          <View class="flex min-h-0 min-w-0 flex-1 flex-col items-center justify-center gap-2 p-6">
            <Text class="font-mono text-meta text-muted-foreground">
              {t("transcript.empty.no_messages")}
            </Text>
          </View>
        </If>
        <If when={events().length > 0}>
          <View
            class="relative flex min-h-0 min-w-0 flex-1 flex-col"
            onLayout={(event) => {
              const height = event.bounds.size.height;
              if (height !== transcriptHeight()) {
                transcriptHeight.set(height);
              }
            }}
          >
            <MessageScroller
              testID="transcript-list"
              accessibilityLabel={t("transcript.conversation.accessibility")}
              class="min-h-0 flex-1"
              showScrollToBottom
              scrollToBottomLabel={t("transcript.back_to_latest")}
              newMessageCount={newContentCount()}
              threshold={32}
              initialScrollAtEnd
              onFollowChange={(event) => {
                if (!event.follow && following()) {
                  const current = snapshot();
                  const currentEvents = current.events;
                  const last = currentEvents[currentEvents.length - 1];
                  newContentBaseline.set(
                    `${current.activeId ?? ""}:${currentEvents.length}:${
                      last ? last.text.length : 0
                    }`,
                  );
                }
                following.set(event.follow);
                if (event.follow) {
                  newContentBaseline.set("");
                }
              }}
            >
              <View
                class={`mx-auto flex w-full max-w-content flex-col ${
                  compactUi() ? "gap-3 px-3 py-2" : "gap-4 px-4 py-4"
                }`}
              >
                <If when={visibleStart() > 0}>
                  <View class="flex w-full justify-center">
                    <Button
                      label={t("transcript.load_earlier")}
                      icon="chevron-up"
                      variant="outline"
                      size="xs"
                      onPress={() => visibleCount.update((value) => value + PAGE_SIZE)}
                    />
                  </View>
                </If>
                <Each
                  of={visibleTurns()}
                  key={(group, offset) => groupKey(group, visibleStart() + offset)}
                >
                  {(groupValue, offsetValue) => {
                    const group = () => groupValue();
                    const index = () => visibleStart() + offsetValue();
                    const live = () => {
                      const current = group();
                      const all = turns();
                      return (
                        index() === all.length - 1 &&
                        current.user !== null &&
                        snapshot().running
                      );
                    };
                    const containsMatch = () => {
                      const current = group();
                      const match = currentMatch();
                      return (
                        (match !== null &&
                          current.events.some((event) => event === match)) ||
                        (match !== null && current.user === match)
                      );
                    };
                    const anchor = () => {
                      const turn = group().user?.turn;
                      return turn !== null && turn !== undefined
                        ? `turn:${turn}`
                        : `index:${index()}`;
                    };
                    return (
                      <View
                        ref={(node) => {
                          if (node) {
                            turnRefs[anchor()] = node;
                          }
                        }}
                        testID="turn"
                        class={`flex w-full min-w-0 flex-col gap-2 ${
                          containsMatch() ? "border-l-2 border-l-primary pl-2" : ""
                        }`}
                      >
                        <If when={group().user !== null}>
                          <UserMessage
                            event={group().user!}
                            model={model}
                            active={index() === turns().length - 1}
                          />
                        </If>
                        <If when={group().user !== null && live()}>
                          {renderWork(group(), true)}
                        </If>
                        <If when={!(group().user !== null && live())}>
                          {renderWork(group(), false)}
                        </If>
                      </View>
                    );
                  }}
                </Each>
              </View>
            </MessageScroller>
            <If when={platform.idiom !== "terminal" && turns().length > 1}>
              <View
                testID="timeline-rail"
                role="navigation"
                accessibilityLabel={t("transcript.timeline.accessibility")}
                onMouseLeave={() => {
                  if (!railFocused()) {
                    hoverTurn.set(null);
                  }
                }}
                onLayout={(event) => {
                  const bounds = event.bounds;
                  if (
                    bounds.origin.x !== railBounds().x ||
                    bounds.origin.y !== railBounds().y ||
                    bounds.size.width !== railBounds().width ||
                    bounds.size.height !== railBounds().height
                  ) {
                    railBounds.set({
                      x: bounds.origin.x,
                      y: bounds.origin.y,
                      width: bounds.size.width,
                      height: bounds.size.height,
                    });
                  }
                }}
                style={{ gap: railDotGap() }}
                class="absolute bottom-3 right-1 top-3 z-20 flex w-4 flex-col items-center justify-center overflow-hidden"
              >
                <Each
                  of={railTurns()}
                  key={(item) => groupKey(item.group, item.index)}
                >
                  {(item) => {
                    const index = () => item().index;
                    const group = () => item().group;
                    return (
                      <View
                        testID={`timeline-dot-${index()}`}
                        role="button"
                        focusable
                        captureKeys="all"
                        accessibilityLabel={t("transcript.turn.jump", {
                          index: index() + 1,
                          title: turnTitle(group()),
                        })}
                        onFocus={() => {
                          railFocused.set(true);
                          const position = index();
                          railFocus.set(position);
                          hoverTurn.set(position);
                        }}
                        onBlur={() => {
                          if (railFocus() === index()) {
                            railFocused.set(false);
                            hoverTurn.set(null);
                          }
                        }}
                                onLayout={(event) => {
                          const center =
                            event.bounds.origin.y + event.bounds.size.height / 2;
                          const key = groupKey(group(), index());
                          dotCenters.update((current) =>
                            current[key] === center
                              ? current
                              : { ...current, [key]: center },
                          );
                        }}
                        onMouseEnter={() => {
                          const position = index();
                          hoverTurn.set(position);
                          if (railFocused()) {
                            railFocus.set(position);
                          }
                        }}
                        onMouseLeave={() => {
                          const position = index();
                          if (!railFocused() && hoverTurn() === position) {
                            hoverTurn.set(null);
                          }
                        }}
                        onPress={() => {
                          const position = index();
                          railFocus.set(position);
                          hoverTurn.set(position);
                          jumpToTurn(position);
                        }}
                        style={{ width: railDotSize(), height: railDotSize() }}
                        class={`shrink-0 cursor-pointer border ${
                          railFocus() === index() &&
                          (railFocused() || hoverTurn() === index())
                            ? "border-primary bg-primary"
                            : hoverTurn() === index()
                              ? "border-primary bg-background"
                              : "border-border bg-muted-foreground/40"
                        }`}
                      />
                    );
                  }}
                </Each>
              </View>
              <If when={hoverTurn() !== null && turns()[hoverTurn()!] !== undefined}>
                <View
                  testID="timeline-preview"
                  class="pointer-events-none absolute right-6 z-30 flex w-70 flex-col gap-1 border border-border bg-popover p-2"
                  onLayout={(event) => {
                    const height = event.bounds.size.height;
                    if (height !== previewHeight()) {
                      previewHeight.set(height);
                    }
                  }}
                  style={{ top: previewTop() }}
                >
                  <Text class="font-mono text-meta font-bold text-muted-foreground">
                    {t("transcript.turn.preview_turn", {
                      turn: turns()[hoverTurn()!]?.user?.turn ?? (hoverTurn() ?? 0) + 1,
                    })}
                  </Text>
                  <Text class="min-w-0 font-mono text-meta font-bold text-foreground">
                    {turnTitle(turns()[hoverTurn()!]!)}
                  </Text>
                  <Text class="min-w-0 font-mono text-meta text-muted-foreground">
                    {turnPreview(turns()[hoverTurn()!]!)}
                  </Text>
                </View>
              </If>
            </If>
          </View>
        </If>
      </If>
    </View>
  );
}

import { Clipboard, effect, Image, platform, Scroll, signal, Storage, Text, View, WebView } from "nsh";
import {
  Button,
  CodeText,
  Input,
  PixelIcon,
  Popover,
  PopoverContent,
  PopoverTrigger,
  Spinner,
  TextView,
} from "nsh-glyph";
import type { AppModel, FilePreviewTarget } from "./app-model";
import { tr } from "./i18n";
import {
  baseName,
  Divider,
  EmptyState,
  IconButton,
  MenuHeading,
  MenuPanel,
  MenuRow,
  NoticeBanner,
  WithTooltip,
} from "./ui-kit";
import type { FileBrowseRow, FileContentRow, FileEntryRow } from "./workspace-types";
import { formatBytes, parseActionResult, parseJson } from "./workspace-state";

type FileRoot = "work" | "session";
type SortOrder = "name" | "modified";
type FileMode = "all" | "changed";

interface CsvTable {
  rows: string[][];
  cut: boolean;
}

function normalizeRelative(path: string): string {
  return path.replace(/^\.\//, "").replace(/^\/+/, "");
}

function isImagePath(path: string): boolean {
  return /\.(png|jpe?g|gif|webp)$/i.test(path);
}

export function fileIconName(path: string): string {
  const lower = path.toLowerCase();
  if (
    /\.(md|markdown|mdx|txt|text|json|jsonc|toml|yaml|yml|rs|ts|tsx|js|jsx|mjs|cjs|py|go|java|c|h|cc|cpp|hpp|css|scss|html|htm|xml|csv|log|sh|bash|zsh|sql)$/.test(
      lower,
    )
  ) {
    return "file-text";
  }
  return "file";
}

function isMarkdownFile(data: FileContentRow): boolean {
  return data.kind === "markdown" || /\.(md|markdown|mdx)$/i.test(data.name);
}

function isHtmlFile(data: FileContentRow): boolean {
  return data.kind === "html" || /\.(html?)$/i.test(data.name);
}

function isCsvFile(data: FileContentRow): boolean {
  if (data.kind === "binary") {
    return false;
  }
  return (
    (data.kind as string) === "csv" ||
    /\.csv$/i.test(data.name) ||
    data.mime.toLowerCase().includes("text/csv")
  );
}

function parseCsv(text: string): CsvTable {
  const rows: string[][] = [];
  let row: string[] = [];
  let field = "";
  let fieldStarted = false;
  let inQuotes = false;
  let cut = false;
  const endField = () => {
    if (row.length < 100) {
      row.push(field);
    } else {
      cut = true;
    }
    field = "";
    fieldStarted = false;
  };
  const endRow = () => {
    endField();
    if (rows.length < 1000) {
      rows.push(row);
    } else {
      cut = true;
    }
    row = [];
  };
  for (let index = 0; index < text.length; index += 1) {
    const ch = text[index];
    if (inQuotes) {
      if (ch === "\"") {
        if (text[index + 1] === "\"") {
          field += "\"";
          index += 1;
        } else {
          inQuotes = false;
        }
      } else {
        field += ch;
      }
      continue;
    }
    if (ch === "\"" && !fieldStarted && field.length === 0) {
      inQuotes = true;
      fieldStarted = true;
    } else if (ch === "\"") {
      field += ch;
    } else if (ch === ",") {
      endField();
    } else if (ch === "\r") {
      if (text[index + 1] === "\n") {
        index += 1;
      }
      endRow();
    } else if (ch === "\n") {
      endRow();
    } else {
      field += ch;
      fieldStarted = true;
    }
  }
  if (field.length > 0 || fieldStarted || row.length > 0) {
    endRow();
  }
  return { rows, cut };
}

function csvTableFor(data: FileContentRow): CsvTable {
  const extra = data as FileContentRow & { rows?: string[][]; cut?: boolean };
  if (Array.isArray(extra.rows)) {
    const rows = extra.rows
      .slice(0, 1000)
      .map((entry) => entry.slice(0, 100).map((cell) => String(cell)));
    const cut = extra.cut === true || extra.rows.length > 1000 || extra.rows.some((entry) => entry.length > 100);
    return { rows, cut };
  }
  const parsed = parseCsv(data.content ?? "");
  return { rows: parsed.rows, cut: parsed.cut || data.truncated === true };
}

function rowMenuContent(
  model: AppModel,
  root: FileRoot,
  rootPath: string,
  item: FileEntryRow,
  close: () => void,
) {
  const runAction = (action: string, editor: string | null = null) => {
    close();
    if (!model.client.fileAction) {
      model.toast("File actions are not available in this host build.", undefined, "danger");
      return;
    }
    const result = parseActionResult(model.client.fileAction(root, item.path, action, editor));
    if (!result.ok) {
      model.toast(result.error ?? "The file action failed.", undefined, "danger");
    }
  };
  const runEditor = () => {
    close();
    Promise.resolve(Storage.getItem("dotcode.editor"))
      .catch(() => null)
      .then((stored) => runAction("editor", stored || "code"));
  };
  const copyPath = () => {
    close();
    const full = `${rootPath.replace(/\/+$/, "")}/${normalizeRelative(item.path)}`;
    Promise.resolve(Clipboard.writeText(full))
      .then((result) => {
        if (result === "failed") {
          model.toast("Could not copy to the clipboard.", undefined, "danger");
        } else {
          model.toast("file path copied");
        }
      })
      .catch(() => model.toast("Could not copy to the clipboard.", undefined, "danger"));
  };
  return (
    <PopoverContent contentClass="min-w-[210px] p-0">
      <MenuPanel>
        <MenuHeading text={item.name} />
        <If when={!item.directory}>
          <MenuRow
            label="Preview in sidebar"
            icon="eye"
            onPress={() => {
              close();
              model.openDrawer("files", { root, path: item.path, name: item.name });
            }}
          />
        </If>
        <If when={model.client.fileAction !== undefined}>
          <MenuRow
            label="Open in browser"
            icon="external-link"
            onPress={() => runAction("browser")}
          />
        </If>
        <MenuRow
          label="Open with default app"
          icon="external-link"
          onPress={() => runAction("open")}
        />
        <MenuRow
          label="Show in file manager"
          icon="folder"
          onPress={() => runAction("reveal")}
        />
        <If when={model.client.fileAction !== undefined}>
          <MenuRow
            label="Open in editor"
            icon="code"
            onPress={runEditor}
          />
        </If>
        <Divider />
        <MenuRow label="Copy path" icon="copy" onPress={copyPath} />
      </MenuPanel>
    </PopoverContent>
  );
}

function FileBrowser(props: { model: AppModel; tick: () => number }) {
  const model = props.model;
  const root = signal<FileRoot>("work");
  const folder = signal(".");
  const order = signal<SortOrder>("name");
  const mode = signal<FileMode>("all");
  const query = signal("");
  const listing = signal<FileBrowseRow | null>(null);
  const loading = signal(false);
  const error = signal<string | null>(null);
  const optionsOpen = signal(false);
  const rowMenuKey = signal<string | null>(null);
  let lastKey = "";
  let lastSession: string | null = null;

  const snapshot = () => model.state();

  const browse = (targetRoot: FileRoot, targetFolder: string) => {
    if (!model.client.browseFiles) {
      error.set("File browsing is not available in this host build.");
      listing.set(null);
      return;
    }
    loading.set(true);
    error.set(null);
    const raw = model.client.browseFiles(targetRoot, targetFolder);
    const parsed = parseJson<FileBrowseRow | null>(raw, null);
    loading.set(false);
    if (!parsed || !parsed.ok) {
      listing.set(null);
      error.set(
        parsed && "error" in parsed && parsed.error
          ? parsed.error
          : "Could not read this folder.",
      );
      return;
    }
    listing.set(parsed);
  };

  effect(() => {
    const sessionId = model.activeId();
    const tick = props.tick();
    if (sessionId !== lastSession) {
      lastSession = sessionId;
      if (sessionId === null) {
        lastKey = "";
        listing.set(null);
        return;
      }
      folder.set(".");
      root.set("work");
      lastKey = "";
    }
    const key = `${sessionId ?? ""}:${tick}:${root()}:${folder()}`;
    if (sessionId === null || key === lastKey) {
      return;
    }
    lastKey = key;
    browse(root(), folder());
  });

  const rootPath = () => listing()?.rootPath ?? "";
  const rootLabel = () =>
    root() === "session"
      ? "Conversation data"
      : baseName(listing()?.rootPath ?? snapshot().currentProject.name ?? "Project");
  const folderSteps = () => {
    const rel = normalizeRelative(folder());
    if (!rel || rel === ".") {
      return [] as string[];
    }
    return rel.split("/").filter((part) => part.length > 0);
  };
  const changedPaths = () => {
    const cp = snapshot().checkpoints.find((item) => item.current) ?? null;
    if (!cp) {
      return new Set<string>();
    }
    return new Set(cp.files.map((file) => normalizeRelative(file.path)));
  };
  const visibleItems = () => {
    const data = listing();
    if (!data) {
      return [];
    }
    const q = query().trim().toLowerCase();
    const changed = mode() === "changed" ? changedPaths() : null;
    const items = data.items.filter((item) => {
      if (q && !item.name.toLowerCase().includes(q)) {
        return false;
      }
      if (changed && !item.directory) {
        const rel = normalizeRelative(item.path);
        if (!changed.has(rel)) {
          return false;
        }
      }
      return true;
    });
    return [...items].sort((left, right) => {
      if (left.directory !== right.directory) {
        return left.directory ? -1 : 1;
      }
      if (order() === "modified") {
        return (right.modified ?? "").localeCompare(left.modified ?? "");
      }
      return left.name.localeCompare(right.name);
    });
  };

  const goTo = (next: string) => {
    folder.set(next || ".");
    rowMenuKey.set(null);
  };

  const stepTo = (index: number) => {
    const parts = folderSteps().slice(0, index);
    goTo(parts.length > 0 ? parts.join("/") : ".");
  };

  const openAction = (action: string, editor: string | null = null) => {
    optionsOpen.set(false);
    if (!model.client.fileAction) {
      model.toast("File actions are not available in this host build.", undefined, "danger");
      return;
    }
    const result = parseActionResult(model.client.fileAction("work", ".", action, editor));
    if (!result.ok) {
      model.toast(result.error ?? "The file action failed.", undefined, "danger");
    }
  };

  const openFolderEditor = () => {
    optionsOpen.set(false);
    Promise.resolve(Storage.getItem("dotcode.editor"))
      .catch(() => null)
      .then((stored) => openAction("editor", stored || "code"));
  };

  const openFile = (item: FileEntryRow) => {
    if (item.directory) {
      goTo(item.path);
      return;
    }
    if (isImagePath(item.name) && model.client.readFile) {
      const parsed = parseJson<FileContentRow | null>(
        model.client.readFile(root(), item.path),
        null,
      );
      if (parsed?.ok && parsed.kind === "image" && (parsed.dataUrl ?? "").length > 0) {
        const base = rootPath().replace(/\/+$/, "");
        const full = base ? `${base}/${normalizeRelative(item.path)}` : item.path;
        model.openLightbox(
          [{ src: parsed.dataUrl ?? "", title: item.name, path: parsed.absPath || full }],
          0,
        );
        return;
      }
    }
    model.openDrawer("files", {
      root: root(),
      path: item.path,
      name: item.name,
    });
  };

  return (
    <View class="flex w-full min-w-0 flex-col">
      <If when={!model.activeId()}>
        <EmptyState
          icon="folder"
          title={tr("No conversation yet")}
          description={tr("A conversation's files, Git and preview show here. Starting one does not call a model.")}
        >
          <Button
            label={tr("Start a conversation")}
            variant="outline"
            size="sm"
            onPress={() => model.newChat()}
          />
        </EmptyState>
      </If>
      <If when={model.activeId() !== null}>
    <View testID="files-panel" class="flex w-full min-w-0 flex-col gap-2">
      <View class="flex w-full min-w-0 flex-row items-center gap-1">
        <View class="flex min-w-0 flex-1 flex-row flex-wrap items-center gap-0.5">
          <Button
            label={rootLabel()}
            variant="ghost"
            size="xs"
            onPress={() => goTo(".")}
          />
          {folderSteps().map((part, index) => (
            <View class="flex flex-row items-center gap-0.5">
              <Text class="font-mono text-[11px] text-muted-foreground">/</Text>
              <Button
                label={part}
                variant="ghost"
                size="xs"
                disabled={index === folderSteps().length - 1}
                onPress={() => stepTo(index + 1)}
              />
            </View>
          ))}
        </View>
        <Popover
          placement="bottom"
          align="end"
          open={optionsOpen()}
          onOpenChange={({ open }) => optionsOpen.set(open)}
        >
          <WithTooltip label="Folder actions" placement="bottom" align="end">
            <PopoverTrigger
              label={null}
              accessibilityLabel="Folder actions"
              class="flex h-7 w-7 items-center justify-center hover:bg-secondary"
            >
              <PixelIcon name="more-horizontal" size="xs" tone="muted" />
            </PopoverTrigger>
          </WithTooltip>
          <PopoverContent contentClass="min-w-[220px] p-0">
            <MenuPanel>
              <MenuHeading text="SHOW" />
              <MenuRow
                label="All files"
                icon="file"
                selected={root() === "work" && mode() === "all"}
                onPress={() => {
                  optionsOpen.set(false);
                  root.set("work");
                  mode.set("all");
                  folder.set(".");
                }}
              />
              <MenuRow
                label="Changed files"
                icon="pencil"
                selected={root() === "work" && mode() === "changed"}
                onPress={() => {
                  optionsOpen.set(false);
                  root.set("work");
                  mode.set("changed");
                  folder.set(".");
                }}
              />
              <MenuRow
                label="Conversation data"
                icon="archive"
                selected={root() === "session"}
                onPress={() => {
                  optionsOpen.set(false);
                  root.set("session");
                  mode.set("all");
                  folder.set(".");
                }}
              />
              <Divider />
              <MenuHeading text="SORT BY" />
              <MenuRow
                label="Name"
                selected={order() === "name"}
                onPress={() => {
                  order.set("name");
                  optionsOpen.set(false);
                }}
              />
              <MenuRow
                label="Recently modified"
                selected={order() === "modified"}
                onPress={() => {
                  order.set("modified");
                  optionsOpen.set(false);
                }}
              />
              <Divider />
              <MenuRow
                label="Open working folder"
                icon="folder"
                onPress={() => openAction("open")}
              />
              <MenuRow
                label="Open in editor"
                icon="code"
                onPress={openFolderEditor}
              />
            </MenuPanel>
          </PopoverContent>
        </Popover>
      </View>

      <Input
        value={query()}
        placeholder="Filter this folder"
        accessibilityLabel="Filter this folder"
        autoCorrect={false}
        class="h-8 w-full"
        onChange={(event) => query.set(event.value)}
      />

      <If when={loading() && listing() === null}>
        <View class="flex flex-row items-center gap-2">
          <Spinner variant="matrix" size="sm" accessibilityLabel="Loading files" />
          <Text class="font-mono text-xs text-muted-foreground">Loading files…</Text>
        </View>
      </If>
      <If when={error() !== null}>
        <View class="flex w-full flex-col gap-1 border border-destructive bg-background p-2">
          <Text class="font-mono text-[11px] text-destructive">{error() ?? ""}</Text>
          <Button
            label="Try again"
            variant="outline"
            size="xs"
            onPress={() => browse(root(), folder())}
          />
        </View>
      </If>

      <If when={listing() !== null}>
        <View class="flex w-full min-w-0 flex-col border border-border bg-background">
          {visibleItems().map((item) => {
            const key = `${root()}:${item.path}`;
            return (
              <View class="flex w-full min-w-0 flex-row items-center gap-1 border-b border-border last:border-b-0">
                <View
                  role="button"
                  focusable
                  accessibilityLabel={item.directory ? `Open folder ${item.name}` : `Preview ${item.name}`}
                  onPress={() => openFile(item)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" || event.key === " ") {
                      openFile(item);
                    }
                  }}
                  class="flex min-h-8 min-w-0 flex-1 cursor-pointer flex-row items-center gap-2 px-2 py-1.5 hover:bg-secondary"
                >
                  <PixelIcon
                    name={item.directory ? "folder" : fileIconName(item.path)}
                    size="sm"
                    tone="muted"
                  />
                  <Text class="min-w-0 flex-1 truncate font-mono text-xs text-foreground">
                    {item.name}
                  </Text>
                  <If when={!item.directory}>
                    <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                      {formatBytes(item.size)}
                    </Text>
                  </If>
                </View>
                <Popover
                  placement="bottom"
                  align="end"
                  open={rowMenuKey() === key}
                  onOpenChange={({ open }) => rowMenuKey.set(open ? key : null)}
                >
                  <WithTooltip
                    label={`More for ${item.name}`}
                    placement="bottom"
                    align="end"
                  >
                    <PopoverTrigger
                      label={null}
                      accessibilityLabel={`More for ${item.name}`}
                      class="flex h-7 w-7 shrink-0 items-center justify-center hover:bg-secondary"
                    >
                      <PixelIcon name="more-horizontal" size="xs" tone="muted" />
                    </PopoverTrigger>
                  </WithTooltip>
                  {rowMenuContent(model, root(), rootPath(), item, () => rowMenuKey.set(null))}
                </Popover>
              </View>
            );
          })}
          <If when={visibleItems().length === 0}>
            <Text class="px-2.5 py-3 font-mono text-[11px] text-muted-foreground">
              {query().trim().length > 0
                ? "Nothing here matches."
                : mode() === "changed"
                  ? "No files in this folder changed."
                  : "This folder is empty."}
            </Text>
          </If>
        </View>
      </If>
    </View>
      </If>
    </View>
  );
}

export function FilePreviewPanel(props: {
  model: AppModel;
  target: FilePreviewTarget;
  active: boolean;
  tick: () => number;
}) {
  const model = props.model;
  const target = () => props.target;
  const content = signal<FileContentRow | null>(null);
  const loading = signal(false);
  const error = signal<string | null>(null);
  const source = signal(false);
  const localTick = signal(0);
  const available = signal<boolean | null>(null);
  const webError = signal<string | null>(null);
  const actionsOpen = signal(false);
  const csvTable = signal<CsvTable | null>(null);
  let lastKey = "";

  const load = (file: FilePreviewTarget) => {
    if (!model.client.readFile) {
      content.set(null);
      csvTable.set(null);
      loading.set(false);
      error.set("File preview is not available in this host build.");
      return;
    }
    loading.set(true);
    error.set(null);
    webError.set(null);
    content.set(null);
    csvTable.set(null);
    const raw = model.client.readFile(file.root, file.path);
    const parsed = parseJson<FileContentRow | null>(raw, null);
    loading.set(false);
    if (!parsed || !parsed.ok) {
      content.set(null);
      error.set(
        parsed && "error" in parsed && parsed.error
          ? parsed.error
          : "Could not read this file.",
      );
      return;
    }
    content.set(parsed);
    if (isCsvFile(parsed)) {
      csvTable.set(csvTableFor(parsed));
    }
  };

  effect(() => {
    const file = target();
    const tick = props.tick();
    const local = localTick();
    const key = `${file.root}:${file.path}:${tick}:${local}`;
    if (key === lastKey) {
      return;
    }
    lastKey = key;
    load(file);
  });

  effect(() => {
    WebView.available()
      .then((supported) => available.set(supported))
      .catch(() => available.set(false));
  });

  const fileName = () => baseName(target().path);
  const fullPath = () => content()?.absPath || target().path;
  const parentName = () => {
    const full = fullPath().replace(/\\/g, "/");
    const parent = full.split("/").slice(0, -1).join("/");
    if (!parent || parent === "/") {
      return "";
    }
    return baseName(parent);
  };
  const loadedIsHtml = () => {
    const loaded = content();
    return loaded !== null && isHtmlFile(loaded) && !isCsvFile(loaded);
  };
  const loadedIsMarkdown = () => {
    const loaded = content();
    return loaded !== null && isMarkdownFile(loaded) && !isCsvFile(loaded);
  };
  const canToggle = () => loadedIsHtml() || loadedIsMarkdown();
  const toggleLabel = () => {
    if (source()) {
      return loadedIsHtml() ? "Show rendered HTML" : "Show rendered Markdown";
    }
    return loadedIsHtml() ? "Show HTML source" : "Show Markdown source";
  };
  const showSizeLede = () => {
    const loaded = content();
    if (!loaded) {
      return false;
    }
    if (isCsvFile(loaded) || loaded.kind === "image" || loaded.kind === "pdf" || loaded.kind === "binary") {
      return false;
    }
    if (loadedIsHtml()) {
      return source();
    }
    return true;
  };

  const runAction = (action: string, editor: string | null = null) => {
    actionsOpen.set(false);
    if (!model.client.fileAction) {
      model.toast("File actions are not available in this host build.", undefined, "danger");
      return;
    }
    const current = target();
    const result = parseActionResult(
      model.client.fileAction(current.root, current.path, action, editor),
    );
    if (!result.ok) {
      model.toast(result.error ?? "The file action failed.", undefined, "danger");
    }
  };

  const runEditor = () => {
    actionsOpen.set(false);
    Promise.resolve(Storage.getItem("dotcode.editor"))
      .catch(() => null)
      .then((stored) => runAction("editor", stored || "code"));
  };

  const copyPath = () => {
    actionsOpen.set(false);
    const path = fullPath();
    Promise.resolve(Clipboard.writeText(path))
      .then((result) => {
        if (result === "failed") {
          model.toast("Could not copy to the clipboard.", undefined, "danger");
        } else {
          model.toast("file path copied");
        }
      })
      .catch(() => model.toast("Could not copy to the clipboard.", undefined, "danger"));
  };

  const openImage = () => {
    const loaded = content();
    if (!loaded || !loaded.dataUrl) {
      return;
    }
    model.openLightbox(
      [{ src: loaded.dataUrl, title: loaded.name || fileName(), path: loaded.absPath || fullPath() }],
      0,
    );
  };

  const errorActions = () => (
    <View class="flex flex-row flex-wrap items-center gap-2">
      <If when={model.client.fileAction !== undefined}>
        <Button
          label="Open in browser"
          variant="outline"
          size="sm"
          onPress={() => runAction("browser")}
        />
        <Button
          label="Open with default app"
          variant="outline"
          size="sm"
          onPress={() => runAction("open")}
        />
        <Button
          label="Open in editor"
          variant="outline"
          size="sm"
          onPress={runEditor}
        />
      </If>
      <Button label="Copy path" variant="outline" size="sm" onPress={copyPath} />
      <Button
        label="Try again"
        variant="outline"
        size="sm"
        onPress={() => localTick.update((value) => value + 1)}
      />
    </View>
  );

  const binaryActions = () => (
    <View class="flex flex-row flex-wrap items-center gap-2">
      <Button
        label="Open with default app"
        variant="outline"
        size="sm"
        onPress={() => runAction("open")}
      />
      <Button
        label="Show in file manager"
        variant="outline"
        size="sm"
        onPress={() => runAction("reveal")}
      />
      <If when={model.client.fileAction !== undefined}>
        <Button
          label="Open in browser"
          variant="outline"
          size="sm"
          onPress={() => runAction("browser")}
        />
      </If>
    </View>
  );

  const body = () => {
    const loaded = content();
    if (!loaded) {
      return null;
    }
    const name = fileName();
    if (loaded.kind === "image") {
      if ((loaded.dataUrl ?? "").length === 0) {
        return (
          <EmptyState
            icon="file"
            title="Image preview unavailable"
            description="This image is too large to preview here. Open it in its default app or reveal it in the file manager."
          >
            {binaryActions()}
          </EmptyState>
        );
      }
      if (platform.idiom === "terminal") {
        return (
          <View testID="image-file-preview" class="flex w-full min-w-0 flex-col gap-2 p-2">
            <View class="flex w-full min-w-0 flex-row items-center gap-2 border border-border bg-background px-2 py-1">
              <Text class="shrink-0 font-mono text-[11px] font-bold text-muted-foreground">IMG</Text>
              <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-foreground">
                {loaded.name || name}
              </Text>
              <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                {`${loaded.mime || "image"} · ${formatBytes(loaded.size)}`}
              </Text>
            </View>
            <Text class="font-mono text-[11px] leading-relaxed text-muted-foreground">
              Image previews are unavailable in the terminal. Open the file in its default app or browser.
            </Text>
            {binaryActions()}
          </View>
        );
      }
      return (
        <View
          role="button"
          focusable
          accessibilityLabel={`Preview ${loaded.name || name}`}
          onPress={openImage}
          onKeyDown={(event) => {
            if (event.key === "Enter" || event.key === " ") {
              openImage();
            }
          }}
          class="flex w-full min-w-0 cursor-pointer items-center justify-center border border-border bg-background p-2"
        >
          <Image
            src={loaded.dataUrl ?? ""}
            accessibilityLabel={loaded.name || name}
            class="max-h-[360px] w-full object-contain"
          />
        </View>
      );
    }
    if (isCsvFile(loaded)) {
      const table = csvTable();
      const rows = table?.rows ?? [];
      return (
        <View class="flex w-full min-w-0 flex-col gap-1">
          <Text class="font-mono text-[11px] text-muted-foreground">
            Read only · first 1,000 rows / 100 columns
          </Text>
          <Scroll horizontal scrollbar={false} class="w-full min-w-0">
            <View class="flex w-fit flex-col border border-border bg-background">
              {rows.map((row, rowIndex) => (
                <View
                  class={`flex w-fit flex-row border-b border-border last:border-b-0 ${
                    rowIndex === 0 ? "bg-card" : ""
                  }`}
                >
                  <Text class="w-[48px] shrink-0 border-r border-border px-2 py-1 text-right font-mono text-[11px] text-muted-foreground">
                    {rowIndex + 1}
                  </Text>
                  {row.map((cell) => (
                    <Text
                      class={`w-[140px] shrink-0 truncate border-r border-border px-2 py-1 font-mono text-[11px] text-foreground last:border-r-0 ${
                        rowIndex === 0 ? "font-bold" : ""
                      }`}
                    >
                      {cell}
                    </Text>
                  ))}
                </View>
              ))}
              <If when={rows.length === 0}>
                <Text class="px-2 py-2 font-mono text-[11px] text-muted-foreground">
                  This file has no rows.
                </Text>
              </If>
            </View>
          </Scroll>
          <If when={(table?.cut ?? false) || loaded.truncated === true}>
            <Text class="font-mono text-[11px] text-muted-foreground">
              More rows available in the downloaded file.
            </Text>
          </If>
        </View>
      );
    }
    if (loadedIsHtml()) {
      if (source()) {
        return <CodeText text={loaded.content ?? ""} selectable wrap accessibilityLabel={name} />;
      }
      if (available() === false) {
        return (
          <View class="flex w-full min-w-0 flex-col gap-1">
            <NoticeBanner
              tone="warning"
              title="Web preview is unavailable"
              body="This platform cannot show HTML in a web view. Showing the source instead."
            />
            <CodeText text={loaded.content ?? ""} selectable wrap accessibilityLabel={name} />
          </View>
        );
      }
      if (available() === null) {
        return (
          <View class="flex flex-row items-center gap-2">
            <Spinner variant="matrix" size="sm" accessibilityLabel="Loading file" />
            <Text class="font-mono text-xs text-muted-foreground">Loading file…</Text>
          </View>
        );
      }
      return (
        <View class="flex w-full min-w-0 flex-col gap-1">
          <If when={(webError() ?? "").length > 0}>
            <NoticeBanner tone="warning" title="HTML preview" body={webError() ?? ""} />
          </If>
          <WebView
            html={loaded.content ?? ""}
            javaScriptEnabled={true}
            accessibilityLabel={loaded.name || name}
            class="h-[460px] w-full border border-border bg-white"
            onLoad={() => webError.set(null)}
            onError={(event) =>
              webError.set(event.message || "The page could not be shown.")
            }
          />
        </View>
      );
    }
    if (loaded.kind === "pdf") {
      const dataUrl = loaded.dataUrl ?? "";
      if (!dataUrl) {
        return (
          <EmptyState
            icon="file"
            title="Preview unavailable"
            description="This PDF is too large to preview here. Open it in its default app or in your browser."
          >
            {errorActions()}
          </EmptyState>
        );
      }
      const embedHtml = `<html><body style="margin:0"><embed src="${dataUrl.replace(/"/g, "&quot;")}" type="application/pdf" width="100%" height="100%"/></body></html>`;
      return (
        <View class="flex w-full min-w-0 flex-col gap-2">
          <View class="flex flex-row flex-wrap items-center gap-2">
            <Button
              label="Open with default app"
              variant="outline"
              size="sm"
              onPress={() => runAction("open")}
            />
            <Button
              label="Open in browser"
              variant="outline"
              size="sm"
              onPress={() => runAction("browser")}
            />
            <Button
              label="Show in file manager"
              variant="outline"
              size="sm"
              onPress={() => runAction("reveal")}
            />
          </View>
          <If when={available() === false}>
            <EmptyState
              icon="file"
              title="Preview unavailable"
              description="This platform cannot show PDF in a web view. Open it in its default app or in your browser."
            >
              {errorActions()}
            </EmptyState>
          </If>
          <If when={available() === null}>
            <View class="flex flex-row items-center gap-2">
              <Spinner variant="matrix" size="sm" accessibilityLabel="Loading file" />
              <Text class="font-mono text-xs text-muted-foreground">Loading file…</Text>
            </View>
          </If>
          <If when={available() === true}>
            <If when={(webError() ?? "").length > 0}>
              <NoticeBanner tone="warning" title="PDF preview" body={webError() ?? ""} />
            </If>
            <WebView
              html={embedHtml}
              javaScriptEnabled={true}
              accessibilityLabel={loaded.name || name}
              class="h-[520px] w-full border border-border bg-white"
              onLoad={() => webError.set(null)}
              onError={(event) =>
                webError.set(event.message || "The PDF could not be shown.")
              }
            />
          </If>
        </View>
      );
    }
    if (loaded.kind === "binary") {
      return (
        <EmptyState
          icon="file"
          title="No preview for this file"
          description={`${loaded.mime || "Unknown type"} · ${formatBytes(loaded.size)}. Open it in its default app or reveal it in the file manager.`}
        >
          {binaryActions()}
        </EmptyState>
      );
    }
    if (loadedIsMarkdown() && !source()) {
      return <TextView markdown={loaded.content ?? ""} selectable links="report" />;
    }
    return <CodeText text={loaded.content ?? ""} selectable wrap accessibilityLabel={name} />;
  };

  return (
    <View
      testID={props.active ? "file-preview" : undefined}
      role="tabpanel"
      accessibilityLabel={fileName()}
      accessibilityState={{ busy: loading() }}
      class={props.active ? "flex w-full min-w-0 flex-col gap-2" : "hidden"}
    >
      <View class="flex w-full min-w-0 flex-row items-center gap-1">
        <IconButton
          icon="folder"
          terminalGlyph="←"
          label="Browse files"
          tooltipPlacement="bottom"
          tooltipAlign="start"
          onPress={() => model.openDrawer("files", null)}
        />
        <View
          accessibilityLabel={fullPath()}
          class="flex min-w-0 flex-1 flex-row items-center gap-1"
        >
          <If when={parentName().length > 0 && platform.idiom !== "terminal"}>
            <Text class="max-w-[130px] shrink-0 truncate font-mono text-[11px] text-muted-foreground">
              {parentName()}
            </Text>
            <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">›</Text>
          </If>
          <Text class="min-w-0 flex-1 truncate font-mono text-xs font-bold text-foreground">
            {fileName()}
          </Text>
        </View>
        <If when={canToggle()}>
          <Button
            label={source() ? "Rendered" : "Source"}
            variant="outline"
            size="xs"
            accessibilityLabel={toggleLabel()}
            onPress={() => source.update((value) => !value)}
          />
        </If>
        <If when={model.client.fileAction !== undefined}>
          <IconButton
            icon="external-link"
            terminalGlyph="↗"
            label="Open in browser"
            tooltipPlacement="bottom"
            tooltipAlign="end"
            disabled={loading()}
            onPress={() => runAction("browser")}
          />
        </If>
        <IconButton
          icon="refresh"
          terminalGlyph="↻"
          label="Refresh"
          tooltipPlacement="bottom"
          tooltipAlign="end"
          disabled={loading()}
          onPress={() => localTick.update((value) => value + 1)}
        />
        <Popover
          placement="bottom"
          align="end"
          open={actionsOpen()}
          onOpenChange={({ open }) => actionsOpen.set(open)}
        >
          <WithTooltip label="File actions" placement="bottom" align="end">
            <PopoverTrigger
              label={null}
              accessibilityLabel="File actions"
              class="flex h-7 w-7 items-center justify-center hover:bg-secondary"
            >
              <If when={platform.idiom === "terminal"}>
                <Text class="font-mono text-[11px] text-muted-foreground">⋯</Text>
              </If>
              <If when={platform.idiom !== "terminal"}>
                <PixelIcon name="more-horizontal" size="xs" tone="muted" />
              </If>
            </PopoverTrigger>
          </WithTooltip>
          <PopoverContent contentClass="min-w-[220px] p-0">
            <MenuPanel>
              <MenuHeading text={fileName()} />
              <MenuRow
                label="Open in browser"
                icon="external-link"
                onPress={() => runAction("browser")}
              />
              <MenuRow label="Open in editor" icon="code" onPress={runEditor} />
              <MenuRow
                label="Open with default app"
                icon="external-link"
                onPress={() => runAction("open")}
              />
              <MenuRow
                label="Show in file manager"
                icon="folder"
                onPress={() => runAction("reveal")}
              />
              <Divider />
              <MenuRow label="Copy path" icon="copy" onPress={copyPath} />
            </MenuPanel>
          </PopoverContent>
        </Popover>
      </View>

      <If when={loading() && content() === null}>
        <View class="flex flex-row items-center gap-2">
          <Spinner variant="matrix" size="sm" accessibilityLabel="Loading file" />
          <Text class="font-mono text-xs text-muted-foreground">Loading file…</Text>
        </View>
      </If>
      <If when={error() !== null}>
        <EmptyState
          icon="file"
          title="Preview unavailable"
          description={error() ?? ""}
        >
          {errorActions()}
        </EmptyState>
      </If>
      <If when={content() !== null}>
        <View class="flex w-full min-w-0 flex-col gap-2">
          <If when={content()?.truncated === true}>
            <Text class="font-mono text-[11px] text-muted-foreground">
              File is large; only the beginning is shown.
            </Text>
          </If>
          <If when={showSizeLede()}>
            <Text class="font-mono text-[11px] text-muted-foreground">
              {`Read only · ${formatBytes(content()?.size ?? 0)}`}
            </Text>
          </If>
          {body()}
        </View>
        <Text class="font-mono text-[11px] text-muted-foreground">
          {`${content()?.mime || "unknown type"} · ${formatBytes(content()?.size ?? 0)}`}
        </Text>
      </If>
    </View>
  );
}

export function FilesPanel(props: { model: AppModel; tick: () => number }) {
  const model = props.model;
  const sameTarget = (left: FilePreviewTarget, right: FilePreviewTarget) =>
    left.root === right.root && left.path === right.path;
  return (
    <View class="flex w-full min-w-0 flex-col">
      <View
        class={model.filePreview() === null ? "flex w-full min-w-0 flex-col" : "hidden"}
      >
        <FileBrowser model={model} tick={props.tick} />
      </View>
      {model.fileTabs().map((tab) => (
        <FilePreviewPanel
          model={model}
          target={tab}
          active={
            model.filePreview() !== null && sameTarget(model.filePreview()!, tab)
          }
          tick={props.tick}
        />
      ))}
    </View>
  );
}

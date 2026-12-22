import { Clipboard, effect, Image, platform, Scroll, signal, Storage, Text, untracked, View, WebView } from "nsh";
import {
  Button,
  Input,
  PixelIcon,
  Popover,
  PopoverContent,
  PopoverTrigger,
  Spinner,
  TextView,
  Tree,
} from "nsh-glyph";
import type { TreeEntry, TreeFile, TreeItem } from "nsh-glyph";
import type { AppModel, FilePreviewTarget } from "./app-model";
import { CodePreview } from "./code-preview";
import { fileLanguage, fileTypeDescriptor } from "./file-types";
import { FileTypeIcon } from "./file-type-icon";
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

const FILES_SPLIT_MIN_WIDTH = 560;
const FILES_TREE_PANE_WIDTH = 200;

interface CsvTable {
  rows: string[][];
  cut: boolean;
}

function normalizeRelative(path: string): string {
  return path.replace(/^\.\//, "").replace(/^\/+/, "");
}

function isImagePath(path: string): boolean {
  return fileTypeDescriptor(path).type === "image";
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

interface FolderListing {
  items: FileEntryRow[];
  error: string | null;
}

function FileBrowser(props: { model: AppModel; tick: () => number }) {
  const model = props.model;
  const root = signal<FileRoot>("work");
  const expanded = signal<string[]>([]);
  const selected = signal<string | null>(null);
  const order = signal<SortOrder>("name");
  const mode = signal<FileMode>("all");
  const query = signal("");
  const listings = signal<Record<string, FolderListing>>({});
  const entries = signal<Record<string, FileEntryRow>>({});
  const rootPath = signal("");
  const loading = signal(false);
  const error = signal<string | null>(null);
  const optionsOpen = signal(false);
  const rowMenuKey = signal<string | null>(null);
  const treeWidth = signal(0);
  const refreshSeq = signal(0);
  let lastSession: string | null | undefined = undefined;
  let lastKey = "";
  let lastChangedKey = "";

  const snapshot = () => model.state();
  const changedRows = () => {
    const checkpoint = snapshot().checkpoints.find((item) => item.current) ?? null;
    return checkpoint?.files ?? [];
  };
  const changedInfo = (id: string) => {
    const target = normalizeRelative(id);
    return (
      changedRows().find((file) => normalizeRelative(file.path) === target) ?? null
    );
  };

  const resetTree = () => {
    lastChangedKey = "";
    listings.set({});
    entries.set({});
    expanded.set([]);
    selected.set(null);
    rowMenuKey.set(null);
    rootPath.set("");
    error.set(null);
    loading.set(false);
  };

  const storeListing = (
    path: string,
    items: FileEntryRow[],
    listingError: string | null,
  ) => {
    listings.update((current) => ({
      ...current,
      [path]: { items, error: listingError },
    }));
    if (items.length > 0) {
      entries.update((current) => {
        const next = { ...current };
        for (const item of items) {
          next[item.path] = item;
        }
        return next;
      });
    }
  };

  const loadFolder = (path: string, isRoot = false) => {
    if (!model.client.browseFiles) {
      const message = "File browsing is not available in this host build.";
      if (isRoot) {
        loading.set(false);
        error.set(message);
        rootPath.set("");
      }
      storeListing(path, [], message);
      return;
    }
    const raw = model.client.browseFiles(root(), path);
    const parsed = parseJson<FileBrowseRow | null>(raw, null);
    if (!parsed || !parsed.ok) {
      const message =
        parsed && "error" in parsed && parsed.error
          ? parsed.error
          : "Could not read this folder.";
      if (isRoot) {
        loading.set(false);
        error.set(message);
        rootPath.set("");
      }
      storeListing(path, [], message);
      return;
    }
    if (isRoot) {
      rootPath.set(parsed.rootPath ?? "");
      error.set(null);
      loading.set(false);
    }
    storeListing(path, parsed.items, null);
  };

  effect(() => {
    const sessionId = model.activeId();
    const tick = props.tick();
    const currentRoot = root();
    const seq = refreshSeq();
    if (sessionId !== lastSession) {
      lastSession = sessionId;
      lastKey = "";
      resetTree();
    }
    if (sessionId === null) {
      return;
    }
    const key = `${sessionId}:${currentRoot}:${tick}:${seq}`;
    if (key === lastKey) {
      return;
    }
    lastKey = key;
    loading.set(true);
    error.set(null);
    const paths = [
      ".",
      ...Object.keys(untracked(() => listings())).filter((path) => path !== "."),
    ];
    for (const path of paths) {
      loadFolder(path, path === ".");
    }
  });

  effect(() => {
    const sessionId = model.activeId();
    const currentRoot = root();
    const currentMode = mode();
    if (sessionId === null || currentMode !== "changed" || currentRoot !== "work") {
      return;
    }
    const paths = changedRows()
      .map((file) => normalizeRelative(file.path))
      .filter((path) => path.length > 0)
      .sort();
    const key = `${sessionId}:${currentRoot}:${paths.join("|")}`;
    if (key === lastChangedKey) {
      return;
    }
    lastChangedKey = key;
    if (untracked(() => listings())["."] === undefined) {
      loading.set(true);
      loadFolder(".", true);
    }
    const dirs = new Set<string>();
    for (const path of paths) {
      const parts = path.split("/").filter((part) => part.length > 0);
      for (let index = 1; index < parts.length; index += 1) {
        dirs.add(parts.slice(0, index).join("/"));
      }
    }
    const ordered = Array.from(dirs).sort(
      (left, right) => left.split("/").length - right.split("/").length,
    );
    for (const dir of ordered) {
      const listing = untracked(() => listings())[dir];
      if (!listing || listing.error) {
        loadFolder(dir, false);
      }
    }
    if (ordered.length > 0) {
      expanded.update((current) => {
        const next = [...current];
        for (const dir of ordered) {
          if (!next.includes(dir)) {
            next.push(dir);
          }
        }
        return next;
      });
    }
  });

  const rootLabel = () =>
    root() === "session"
      ? "Conversation data"
      : baseName(rootPath() || snapshot().currentProject.name || "Project");

  const resetRootView = () => {
    expanded.set([]);
    selected.set(null);
    rowMenuKey.set(null);
  };

  const selectRootMode = (nextRoot: FileRoot, nextMode: FileMode) => {
    optionsOpen.set(false);
    resetTree();
    root.set(nextRoot);
    mode.set(nextMode);
    refreshSeq.update((value) => value + 1);
  };

  const sortEntries = (items: FileEntryRow[]) => {
    const currentOrder = order();
    return [...items].sort((left, right) => {
      if (left.directory !== right.directory) {
        return left.directory ? -1 : 1;
      }
      if (currentOrder === "modified") {
        return (right.modified ?? "").localeCompare(left.modified ?? "");
      }
      return left.name.localeCompare(right.name);
    });
  };

  const buildItems = (folderPath: string, seen: Set<string>): TreeItem[] => {
    const listing = listings()[folderPath];
    if (!listing || listing.error) {
      return [];
    }
    return sortEntries(listing.items).map((item) => {
      if (!item.directory) {
        return { id: item.path, label: item.name };
      }
      const loaded = listings()[item.path];
      const children =
        loaded && !loaded.error && !seen.has(item.path)
          ? buildItems(item.path, new Set([...seen, item.path]))
          : [];
      return {
        id: item.path,
        label: item.name,
        expandable: true,
        children,
      };
    });
  };
  const treeItems = () => buildItems(".", new Set(["."]));

  const fileMeta = () => {
    const meta: TreeFile[] = [];
    for (const file of changedRows()) {
      meta.push({
        id: normalizeRelative(file.path),
        status: file.status,
        added: file.added,
        removed: file.removed,
      });
    }
    for (const [id, listing] of Object.entries(listings())) {
      if (listing.error) {
        meta.push({ id, error: listing.error });
      }
    }
    return meta;
  };

  const statusLetter = (status: string | null) =>
    status === "added"
      ? "A"
      : status === "deleted"
        ? "D"
        : status === "modified"
          ? "M"
          : "";
  const statusClass = (status: string | null) =>
    status === "deleted" ? "text-destructive" : "text-primary";

  const openFile = (item: FileEntryRow) => {
    if (item.directory) {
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

  const activate = (id: string) => {
    const item = entries()[id];
    if (item && !item.directory) {
      openFile(item);
    }
  };

  const loadChildren = (id: string) => {
    const listing = listings()[id];
    if (listing && !listing.error) {
      return;
    }
    loadFolder(id, false);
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

  const rowMenu = (entry: TreeEntry) => {
    const item = () => entries()[entry.id];
    return (
      <Popover
        placement="bottom"
        align="end"
        open={rowMenuKey() === entry.id}
        onOpenChange={({ open }) => rowMenuKey.set(open ? entry.id : null)}
      >
        <WithTooltip
          label={tr("File actions")}
          placement="bottom"
          align="end"
        >
          <PopoverTrigger
            label={null}
            accessibilityLabel={`${tr("File actions")}: ${entry.label}`}
            class="flex h-6 w-6 shrink-0 items-center justify-center hover:bg-secondary"
          >
            <If when={platform.idiom === "terminal"}>
              <Text class="font-mono text-[11px] text-muted-foreground">⋯</Text>
            </If>
            <If when={platform.idiom !== "terminal"}>
              <PixelIcon name="more-horizontal" size="xs" tone="muted" />
            </If>
          </PopoverTrigger>
        </WithTooltip>
        {item()
          ? rowMenuContent(model, root(), rootPath(), item()!, () => rowMenuKey.set(null))
          : null}
      </Popover>
    );
  };

  const rowWidth = () =>
    treeWidth() > 0 ? Math.max(120, treeWidth() - 60) : undefined;

  const renderRow = (entry: TreeEntry) => {
    const item = () => entries()[entry.id];
    const listing = () => listings()[entry.id];
    const change = () => changedInfo(entry.id);
    if (entry.folder) {
      return (
        <View
          class="flex min-w-0 flex-row items-center gap-1.5"
          style={{ width: rowWidth(), paddingLeft: entry.depth * 14 }}
          onContextMenu={() => rowMenuKey.set(entry.id)}
          onLongPress={() => rowMenuKey.set(entry.id)}
        >
          <View class="flex w-3 shrink-0 items-center justify-center">
            <PixelIcon
              name={expanded().includes(entry.id) ? "chevron-down" : "chevron-right"}
              size="xs"
              tone="muted"
            />
          </View>
          <FileTypeIcon path={entry.id} directory scope="tree" />
          <Text class="min-w-0 flex-1 truncate font-mono text-xs">{entry.label}</Text>
          <If when={(listing()?.error ?? null) !== null}>
            <Text class="min-w-0 max-w-[45%] truncate font-mono text-[10px] font-bold text-destructive">
              {listing()?.error ?? ""}
            </Text>
          </If>
          {rowMenu(entry)}
        </View>
      );
    }
    return (
      <View
        class="flex min-w-0 flex-row items-center gap-1.5"
        style={{ width: rowWidth(), paddingLeft: entry.depth * 14 }}
        onContextMenu={() => rowMenuKey.set(entry.id)}
        onLongPress={() => rowMenuKey.set(entry.id)}
      >
        <If when={change() !== null}>
          <Text
            class={`w-3 shrink-0 font-mono text-[11px] font-bold ${statusClass(change()!.status)}`}
          >
            {statusLetter(change()!.status)}
          </Text>
        </If>
        <FileTypeIcon path={entry.id} scope="tree" />
        <Text class="min-w-0 flex-1 truncate font-mono text-xs">{entry.label}</Text>
        <If when={change() !== null}>
          <If when={(change()?.added ?? 0) > 0}>
            <Text class="shrink-0 font-mono text-[10px] text-primary">
              {`+${change()!.added}`}
            </Text>
          </If>
          <If when={(change()?.removed ?? 0) > 0}>
            <Text class="shrink-0 font-mono text-[10px] text-destructive">
              {`-${change()!.removed}`}
            </Text>
          </If>
        </If>
        <If when={item() !== undefined}>
          <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
            {formatBytes(item()?.size ?? 0)}
          </Text>
        </If>
        {rowMenu(entry)}
      </View>
    );
  };

  return (
    <View class="flex min-h-0 min-w-0 flex-1 flex-col">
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
        <View testID="files-panel" class="flex min-h-0 min-w-0 flex-1 flex-col gap-2">
          <View class="flex w-full min-w-0 flex-row items-center gap-1">
            <View class="flex min-w-0 flex-1 flex-row flex-wrap items-center gap-0.5">
              <Button
                label={rootLabel()}
                variant="ghost"
                size="xs"
                onPress={resetRootView}
              />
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
                    onPress={() => selectRootMode("work", "all")}
                  />
                  <MenuRow
                    label="Changed files"
                    icon="pencil"
                    selected={root() === "work" && mode() === "changed"}
                    onPress={() => selectRootMode("work", "changed")}
                  />
                  <MenuRow
                    label="Conversation data"
                    icon="archive"
                    selected={root() === "session"}
                    onPress={() => selectRootMode("session", "all")}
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
            placeholder="Filter files"
            accessibilityLabel="Filter files"
            autoCorrect={false}
            class="h-8 w-full"
            onChange={(event) => query.set(event.value)}
          />

          <If when={loading() && listings()["."] === undefined}>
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
                onPress={() => {
                  loading.set(true);
                  error.set(null);
                  loadFolder(".", true);
                }}
              />
            </View>
          </If>

          <If when={listings()["."] !== undefined && error() === null}>
            <Tree
              testID="files-tree"
              class="min-h-0 w-full flex-1"
              style={{ minHeight: 0 }}
              onLayout={(event) => treeWidth.set(event.bounds.size.width)}
              accessibilityLabel="Files"
              items={treeItems()}
              expanded={expanded()}
              selected={selected()}
              fileMode
              fileMeta={fileMeta()}
              fileFilter={mode() === "changed" ? "modified" : "all"}
              fileQuery={query().trim().length > 0 ? query().trim() : null}
              showReviewed={false}
              renderItem={renderRow}
              onExpandedChange={({ expanded: next }) => expanded.set(next)}
              onSelectedChange={({ selected: id }) => {
                const item = entries()[id];
                if (item && !item.directory) {
                  selected.set(null);
                  openFile(item);
                  return;
                }
                selected.set(id);
              }}
              onAction={({ id }) => activate(id)}
              onLoadChildren={({ id }) => loadChildren(id)}
              onContextMenu={({ id }) => rowMenuKey.set(id)}
            />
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
        return (
          <CodePreview
            code={loaded.content ?? ""}
            fileName={name}
            language="html"
          />
        );
      }
      if (available() === false) {
        return (
          <View class="flex w-full min-w-0 flex-col gap-1">
            <NoticeBanner
              tone="warning"
              title="Web preview is unavailable"
              body="This platform cannot show HTML in a web view. Showing the source instead."
            />
            <CodePreview
              code={loaded.content ?? ""}
              fileName={name}
              language="html"
            />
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
    const language = loadedIsMarkdown()
      ? "markdown"
      : fileLanguage(target().path);
    return (
      <CodePreview
        code={loaded.content ?? ""}
        fileName={name}
        language={language}
      />
    );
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
          <FileTypeIcon path={target().path} scope="header" />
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
  const paneWidth = signal(0);
  const sameTarget = (left: FilePreviewTarget, right: FilePreviewTarget) =>
    left.root === right.root && left.path === right.path;
  const previewOpen = () => model.filePreview() !== null;
  const split = () =>
    platform.idiom !== "terminal" &&
    previewOpen() &&
    paneWidth() >= FILES_SPLIT_MIN_WIDTH;
  const treeClass = () => {
    if (split()) {
      return "flex min-h-0 min-w-0 shrink-0 flex-col";
    }
    return previewOpen()
      ? "hidden"
      : "flex min-h-0 min-w-0 flex-1 flex-col";
  };
  const treeStyle = () => (split() ? { width: FILES_TREE_PANE_WIDTH } : undefined);
  return (
    <View
      testID="files-panel-layout"
      onLayout={(event) => paneWidth.set(event.bounds.size.width)}
      class={
        split()
          ? "flex min-h-0 min-w-0 flex-1 flex-row"
          : "flex min-h-0 min-w-0 flex-1 flex-col"
      }
    >
      <View testID="files-tree-pane" class={treeClass()} style={treeStyle()}>
        <FileBrowser model={model} tick={props.tick} />
      </View>
      <View class={split() ? "w-px shrink-0 bg-border" : "hidden"} />
      <View
        testID="files-preview-pane"
        class={previewOpen() ? "flex min-h-0 min-w-0 flex-1 flex-col" : "hidden"}
      >
        {model.fileTabs().map((tab) => {
          const active =
            model.filePreview() !== null && sameTarget(model.filePreview()!, tab);
          return (
            <Scroll class={active ? "min-h-0 min-w-0 flex-1" : "hidden"}>
              <FilePreviewPanel
                model={model}
                target={tab}
                active={active}
                tick={props.tick}
              />
            </Scroll>
          );
        })}
      </View>
    </View>
  );
}

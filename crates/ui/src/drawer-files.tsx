import { Clipboard, effect, Image, platform, Scroll, signal, Storage, Text, untracked, View, WebView } from "nsh";
import { t } from "nsh/i18n";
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
import { CodePreview, MarkdownCodeBlock } from "./code-preview";
import { fileLanguage, fileTypeDescriptor } from "./file-types";
import { FileTypeIcon } from "./file-type-icon";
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

function isHtmlPath(path: string): boolean {
  return /\.(html?)$/i.test(path);
}

function isTablePath(path: string): boolean {
  return /\.(csv|tsv)$/i.test(path);
}

function isCsvFile(data: FileContentRow): boolean {
  if (data.kind === "binary") {
    return false;
  }
  return (
    data.kind === "csv" ||
    isTablePath(data.name) ||
    data.mime.toLowerCase().includes("text/csv") ||
    data.mime.toLowerCase().includes("tab-separated-values")
  );
}

function parseCsv(text: string, delimiter: string, truncated = false): CsvTable {
  const rows: string[][] = [];
  let row: string[] = [];
  let field = "";
  let fieldStarted = false;
  let inQuotes = false;
  let cut = truncated;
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
    } else if (ch === delimiter) {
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
  if (!truncated && (field.length > 0 || fieldStarted || row.length > 0)) {
    endRow();
  }
  return { rows, cut };
}

function csvTableFor(data: FileContentRow): CsvTable {
  if (Array.isArray(data.rows)) {
    const rows = data.rows
      .slice(0, 1000)
      .map((entry) => entry.slice(0, 100).map((cell) => String(cell)));
    const cut =
      data.cut === true ||
      data.rows.length > 1000 ||
      data.rows.some((entry) => entry.length > 100);
    return { rows, cut };
  }
  const delimiter = isTablePath(data.name) && /\.tsv$/i.test(data.name) ? "\t" : ",";
  const parsed = parseCsv(data.content ?? "", delimiter, data.truncated === true);
  return { rows: parsed.rows, cut: parsed.cut || data.truncated === true };
}

function sameTableRows(
  left: string[][] | undefined,
  right: string[][] | undefined,
): boolean {
  if (left === undefined || right === undefined) {
    return left === right;
  }
  if (left.length !== right.length) {
    return false;
  }
  for (let row = 0; row < left.length; row += 1) {
    const leftRow = left[row];
    const rightRow = right[row];
    if (leftRow.length !== rightRow.length) {
      return false;
    }
    for (let column = 0; column < leftRow.length; column += 1) {
      if (leftRow[column] !== rightRow[column]) {
        return false;
      }
    }
  }
  return true;
}

function sameFileContent(left: FileContentRow, right: FileContentRow): boolean {
  return (
    left.kind === right.kind &&
    left.path === right.path &&
    left.size === right.size &&
    left.mime === right.mime &&
    left.content === right.content &&
    left.dataUrl === right.dataUrl &&
    left.truncated === right.truncated &&
    left.cut === right.cut &&
    sameTableRows(left.rows, right.rows)
  );
}

function directoryOf(path: string): string {
  const normalized = path.replace(/\\/g, "/");
  const index = normalized.lastIndexOf("/");
  return index > 0 ? normalized.slice(0, index) : "";
}

function saveFileCopy(
  model: AppModel,
  root: FileRoot,
  path: string,
  name: string,
  fullPath: string,
  close?: () => void,
) {
  close?.();
  if (!model.client.saveFileAs) {
    model.toast(t("drawer.files.save_unavailable"), undefined, "danger");
    return;
  }
  const copyTo = (destination: string) => {
    const target = destination.trim();
    if (!target) {
      return;
    }
    const result = parseActionResult(
      model.client.saveFileAs!(root, path, target),
    );
    if (!result.ok) {
      model.toast(
        result.error ?? t("drawer.files.save_failed"),
        undefined,
        "danger",
      );
    } else {
      model.toast(t("drawer.files.saved_copy", { path: target }));
    }
  };
  if (platform.idiom === "terminal" || !model.client.chooseSavePath) {
    if (platform.idiom === "terminal") {
      model.prompt({
        title: t("drawer.files.save_copy_title"),
        body: t("drawer.files.save_copy_body"),
        placeholder: t("drawer.files.save_copy_placeholder"),
        confirmLabel: t("drawer.files.save_copy_confirm"),
        onConfirm: copyTo,
      });
      return;
    }
    if (!model.client.chooseSavePath) {
      model.toast(t("drawer.files.save_unavailable"), undefined, "danger");
      return;
    }
  }
  Promise.resolve(
    model.client.chooseSavePath(
      name,
      t("drawer.files.save_copy_title"),
      t("drawer.files.save_copy_confirm"),
      directoryOf(fullPath),
    ),
  )
    .then((raw) => {
      const dialog = parseActionResult(raw);
      if (!dialog.ok) {
        model.toast(
          dialog.error ?? t("drawer.files.save_dialog_failed"),
          undefined,
          "danger",
        );
        return;
      }
      if (dialog.cancelled || !dialog.path) {
        return;
      }
      copyTo(dialog.path);
    })
    .catch(() =>
      model.toast(t("drawer.files.save_dialog_failed"), undefined, "danger"),
    );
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
      model.toast(t("drawer.files.actions_unavailable"), undefined, "danger");
      return;
    }
    const result = parseActionResult(model.client.fileAction(root, item.path, action, editor));
    if (!result.ok) {
      model.toast(result.error ?? t("drawer.files.action_failed"), undefined, "danger");
    }
  };
  const runEditor = () => {
    close();
    Promise.resolve(Storage.getItem("dotcode.editor"))
      .catch(() => null)
      .then((stored) => runAction("editor", stored || "code"));
  };
  const fullPath = `${rootPath.replace(/\/+$/, "")}/${normalizeRelative(item.path)}`;
  const copyPath = () => {
    close();
    Promise.resolve(Clipboard.writeText(fullPath))
      .then((result) => {
        if (result === "failed") {
          model.toast(t("drawer.files.copy_failed"), undefined, "danger");
        } else {
          model.toast(t("drawer.files.path_copied"));
        }
      })
      .catch(() => model.toast(t("drawer.files.copy_failed"), undefined, "danger"));
  };
  return (
    <PopoverContent contentClass="min-w-53 p-0">
      <MenuPanel>
        <MenuHeading text={item.name} />
        <If when={!item.directory}>
          <MenuRow
            label={t("drawer.files.preview_in_sidebar")}
            icon="eye"
            onPress={() => {
              close();
              model.openDrawer("files", { root, path: item.path, name: item.name });
            }}
          />
          <If when={model.client.saveFileAs !== undefined}>
            <MenuRow
              label={t("drawer.files.save_copy")}
              icon="download"
              onPress={() =>
                saveFileCopy(model, root, item.path, item.name, fullPath, close)
              }
            />
          </If>
        </If>
        <If when={!item.directory && isHtmlPath(item.path) && model.client.fileAction !== undefined}>
          <MenuRow
            label={t("drawer.common.open_in_browser")}
            icon="external-link"
            onPress={() => runAction("browser")}
          />
        </If>
        <MenuRow
          label={t("drawer.common.open_with_default_app")}
          icon="external-link"
          onPress={() => runAction("open")}
        />
        <MenuRow
          label={t("drawer.common.show_in_file_manager")}
          icon="folder"
          onPress={() => runAction("reveal")}
        />
        <If when={model.client.fileAction !== undefined}>
          <MenuRow
            label={t("drawer.common.open_in_editor")}
            icon="code"
            onPress={runEditor}
          />
        </If>
        <Divider />
        <MenuRow label={t("drawer.common.copy_path")} icon="copy" onPress={copyPath} />
      </MenuPanel>
    </PopoverContent>
  );
}

interface FolderListing {
  items: FileEntryRow[];
  error: string | null;
  cut: boolean;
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
    cut = false,
  ) => {
    listings.update((current) => ({
      ...current,
      [path]: { items, error: listingError, cut },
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
      const message = t("drawer.files.browsing_unavailable");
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
          : t("drawer.files.read_folder_failed");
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
    storeListing(path, parsed.items, null, parsed.cut === true);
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

  const rootLabel = () => {
    if (root() === "session") {
      return t("drawer.files.root_conversation_data");
    }
    const current = snapshot();
    if (current.activeId && current.currentProject.cwd.length === 0) {
      return t("drawer.files.local_workspace");
    }
    return baseName(rootPath() || current.currentProject.name || t("drawer.files.project_fallback"));
  };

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

  const hasCutEntries = () =>
    Object.values(listings()).some((listing) => listing.cut);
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
    status === "deleted" ? "text-destructive" : "text-accent-foreground";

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
      model.toast(t("drawer.files.actions_unavailable"), undefined, "danger");
      return;
    }
    const result = parseActionResult(model.client.fileAction("work", ".", action, editor));
    if (!result.ok) {
      model.toast(result.error ?? t("drawer.files.action_failed"), undefined, "danger");
    }
  };

  const openFolderEditor = () => {
    optionsOpen.set(false);
    Promise.resolve(Storage.getItem("dotcode.editor"))
      .catch(() => null)
      .then((stored) => openAction("editor", stored || "code"));
  };

  const activeSessionRow = () => {
    const current = snapshot();
    if (!current.activeId) {
      return null;
    }
    return (
      current.conversations.find((session) => session.id === current.activeId) ??
      current.sessions.find((session) => session.id === current.activeId) ??
      null
    );
  };

  const isProjectlessWorkspace = () => {
    const current = snapshot();
    return (
      current.activeId !== null &&
      (current.currentProject.cwd.length === 0 ||
        activeSessionRow()?.noProject === true)
    );
  };

  const promoteWorkspace = (moveFiles: boolean) => {
    optionsOpen.set(false);
    const sessionId = model.activeId();
    if (!sessionId || !model.client.promoteWorkspace) {
      model.toast(t("drawer.files.promote_unavailable"), undefined, "danger");
      return;
    }
    const run = (destination: string) => {
      const target = destination.trim();
      if (!target) {
        return;
      }
      const result = parseActionResult(
        model.client.promoteWorkspace!(sessionId, target, moveFiles),
      );
      if (!result.ok) {
        model.toast(
          result.error ?? t("drawer.files.promote_failed"),
          undefined,
          "danger",
        );
        return;
      }
      model.refresh();
      model.toast(
        t("drawer.files.promoted_to", {
          path: result.path ?? target,
        }),
      );
    };
    model.prompt({
      title: moveFiles
        ? t("drawer.files.move_to_project_title")
        : t("drawer.files.copy_to_project_title"),
      body: moveFiles
        ? t("drawer.files.move_to_project_body")
        : t("drawer.files.copy_to_project_body"),
      placeholder: t("drawer.files.promote_placeholder"),
      confirmLabel: moveFiles
        ? t("drawer.files.move_to_project_confirm")
        : t("drawer.files.copy_to_project_confirm"),
      onConfirm: (value) => {
        if (!moveFiles) {
          run(value);
          return;
        }
        model.confirm({
          title: t("drawer.files.move_confirm_title"),
          body: t("drawer.files.move_confirm_body"),
          confirmLabel: t("drawer.files.move_confirm_label"),
          danger: true,
          onConfirm: () => run(value),
        });
      },
    });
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
          label={t("drawer.files.file_actions")}
          placement="bottom"
          align="end"
        >
          <PopoverTrigger
            label={null}
            accessibilityLabel={t("drawer.files.file_actions_for", {
              label: entry.label,
            })}
            class="flex h-6 w-6 shrink-0 items-center justify-center hover:bg-secondary"
          >
            <If when={platform.idiom === "terminal"}>
              <Text class="font-mono text-meta text-muted-foreground">⋯</Text>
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
          class="flex min-w-0 flex-row items-center gap-2"
          style={{ width: rowWidth(), paddingLeft: entry.depth * 16 }}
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
          <Text class="min-w-0 flex-1 truncate font-mono text-meta">{entry.label}</Text>
          <If when={(listing()?.error ?? null) !== null}>
            <Text class="min-w-0 max-w-9/20 truncate font-mono text-meta font-bold text-destructive">
              {listing()?.error ?? ""}
            </Text>
          </If>
          {rowMenu(entry)}
        </View>
      );
    }
    return (
      <View
        class="flex min-w-0 flex-row items-center gap-2"
        style={{ width: rowWidth(), paddingLeft: entry.depth * 16 }}
        onContextMenu={() => rowMenuKey.set(entry.id)}
        onLongPress={() => rowMenuKey.set(entry.id)}
      >
        <If when={change() !== null}>
          <Text
            class={`w-3 shrink-0 font-mono text-meta font-bold ${statusClass(change()!.status)}`}
          >
            {statusLetter(change()!.status)}
          </Text>
        </If>
        <FileTypeIcon path={entry.id} scope="tree" />
        <Text class="min-w-0 flex-1 truncate font-mono text-meta">{entry.label}</Text>
        <If when={change() !== null}>
          <If when={(change()?.added ?? 0) > 0}>
            <Text class="shrink-0 font-mono text-meta text-accent-foreground">
              {`+${change()!.added}`}
            </Text>
          </If>
          <If when={(change()?.removed ?? 0) > 0}>
            <Text class="shrink-0 font-mono text-meta text-destructive">
              {`-${change()!.removed}`}
            </Text>
          </If>
        </If>
        <If when={item() !== undefined}>
          <Text class="shrink-0 font-mono text-meta text-muted-foreground">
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
          title={t("drawer.files.no_conversation")}
          description={t("drawer.files.empty_description")}
        >
          <Button
            label={t("drawer.files.start_conversation")}
            icon="plus"
            variant="outline"
            size="sm"
            onPress={() => model.newChat()}
          />
        </EmptyState>
      </If>
      <If when={model.activeId() !== null}>
        <View testID="files-panel" class="flex min-h-0 min-w-0 flex-1 flex-col gap-2">
          <View class="flex w-full min-w-0 flex-row items-center gap-1">
            <View class="flex min-w-0 flex-1 flex-row flex-wrap items-center gap-1">
              <Button
                label={rootLabel()}
                icon="folder"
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
              <WithTooltip label={t("drawer.files.folder_actions")} placement="bottom" align="end">
                <PopoverTrigger
                  label={null}
                  accessibilityLabel={t("drawer.files.folder_actions")}
                  class="flex h-7 w-7 items-center justify-center hover:bg-secondary"
                >
                  <PixelIcon name="more-horizontal" size="xs" tone="muted" />
                </PopoverTrigger>
              </WithTooltip>
              <PopoverContent contentClass="min-w-menu p-0">
                <MenuPanel>
                  <MenuHeading text={t("drawer.files.menu_show")} />
                  <MenuRow
                    label={t("drawer.files.all_files")}
                    icon="file"
                    selected={root() === "work" && mode() === "all"}
                    onPress={() => selectRootMode("work", "all")}
                  />
                  <MenuRow
                    label={t("drawer.files.changed_files")}
                    icon="pencil"
                    selected={root() === "work" && mode() === "changed"}
                    onPress={() => selectRootMode("work", "changed")}
                  />
                  <MenuRow
                    label={t("drawer.files.root_conversation_data")}
                    icon="archive"
                    selected={root() === "session"}
                    onPress={() => selectRootMode("session", "all")}
                  />
                  <Divider />
                  <MenuHeading text={t("drawer.files.menu_sort_by")} />
                  <MenuRow
                    label={t("drawer.files.sort_name")}
                    icon="file-text"
                    selected={order() === "name"}
                    onPress={() => {
                      order.set("name");
                      optionsOpen.set(false);
                    }}
                  />
                  <MenuRow
                    label={t("drawer.files.sort_recently_modified")}
                    icon="clock"
                    selected={order() === "modified"}
                    onPress={() => {
                      order.set("modified");
                      optionsOpen.set(false);
                    }}
                  />
                  <Divider />
                  <MenuRow
                    label={t("drawer.files.open_working_folder")}
                    icon="folder"
                    onPress={() => openAction("open")}
                  />
                  <MenuRow
                    label={t("drawer.common.open_in_editor")}
                    icon="code"
                    onPress={openFolderEditor}
                  />
                  <If
                    when={
                      isProjectlessWorkspace() &&
                      model.client.promoteWorkspace !== undefined
                    }
                  >
                    <Divider />
                    <MenuRow
                      label={t("drawer.files.copy_to_project")}
                      icon="folder"
                      onPress={() => promoteWorkspace(false)}
                    />
                    <MenuRow
                      label={t("drawer.files.move_to_project")}
                      icon="folder"
                      onPress={() => promoteWorkspace(true)}
                    />
                  </If>
                </MenuPanel>
              </PopoverContent>
            </Popover>
          </View>

          <Input
            value={query()}
            placeholder={t("drawer.files.filter_files")}
            accessibilityLabel={t("drawer.files.filter_files")}
            autoCorrect={false}
            class="h-8 w-full"
            onChange={(event) => query.set(event.value)}
          />

          <If when={hasCutEntries()}>
            <Text class="font-mono text-meta text-muted-foreground">
              {t("drawer.files.entries_truncated")}
            </Text>
          </If>
          <If when={loading() && listings()["."] === undefined}>
            <View class="flex flex-row items-center gap-2">
              <Spinner variant="matrix" size="sm" accessibilityLabel={t("drawer.files.loading_files")} />
              <Text class="font-mono text-meta text-muted-foreground">{t("drawer.files.loading_files_ellipsis")}</Text>
            </View>
          </If>
          <If when={error() !== null}>
            <View class="flex w-full flex-col gap-1 border border-destructive bg-background p-2">
              <Text class="font-mono text-meta text-destructive">{error() ?? ""}</Text>
              <Button
                label={t("drawer.common.try_again")}
                icon="refresh"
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
              accessibilityLabel={t("drawer.common.tab_files")}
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
  const scrollRef = signal<
    | { scrollTo(options: { x?: number; y?: number; animated?: boolean }): void }
    | undefined
  >(undefined);
  let lastKey = "";
  let lastTarget = "";
  let scrollY = 0;

  const load = (file: FilePreviewTarget) => {
    const fileKey = `${file.root}:${file.path}`;
    const reloading = lastTarget === fileKey && content() !== null;
    const preservedScroll = reloading ? scrollY : 0;
    lastTarget = fileKey;
    if (!model.client.readFile) {
      content.set(null);
      csvTable.set(null);
      loading.set(false);
      error.set(t("drawer.files.preview_unavailable_host"));
      return;
    }
    loading.set(true);
    error.set(null);
    webError.set(null);
    if (!reloading) {
      content.set(null);
      csvTable.set(null);
    }
    const raw = model.client.readFile(file.root, file.path);
    const parsed = parseJson<FileContentRow | null>(raw, null);
    loading.set(false);
    if (!parsed || !parsed.ok) {
      const message =
        parsed && "error" in parsed && parsed.error
          ? parsed.error
          : t("drawer.files.read_file_failed");
      if (reloading && content() !== null) {
        model.toast(message, undefined, "danger");
      } else {
        content.set(null);
        csvTable.set(null);
        error.set(message);
      }
      return;
    }
    const restoreScroll = () => {
      if (preservedScroll > 0) {
        setTimeout(
          () =>
            scrollRef()?.scrollTo({ y: preservedScroll, animated: false }),
          0,
        );
      }
    };
    const previous = content();
    if (reloading && previous && sameFileContent(previous, parsed)) {
      restoreScroll();
      return;
    }
    content.set(parsed);
    csvTable.set(isCsvFile(parsed) ? csvTableFor(parsed) : null);
    restoreScroll();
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
  const canToggle = () => loadedIsMarkdown();
  const toggleLabel = () =>
    source()
      ? t("drawer.files.toggle_show_rendered_markdown")
      : t("drawer.files.toggle_show_markdown_source");
  const showSizeLede = () => {
    const loaded = content();
    if (!loaded) {
      return false;
    }
    if (isCsvFile(loaded) || loaded.kind === "image" || loaded.kind === "pdf" || loaded.kind === "binary") {
      return false;
    }
    return true;
  };

  const runAction = (action: string, editor: string | null = null) => {
    actionsOpen.set(false);
    if (!model.client.fileAction) {
      model.toast(t("drawer.files.actions_unavailable"), undefined, "danger");
      return;
    }
    const current = target();
    const result = parseActionResult(
      model.client.fileAction(current.root, current.path, action, editor),
    );
    if (!result.ok) {
      model.toast(result.error ?? t("drawer.files.action_failed"), undefined, "danger");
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
          model.toast(t("drawer.files.copy_failed"), undefined, "danger");
        } else {
          model.toast(t("drawer.files.path_copied"));
        }
      })
      .catch(() => model.toast(t("drawer.files.copy_failed"), undefined, "danger"));
  };

  const saveCopy = () =>
    saveFileCopy(
      model,
      target().root,
      target().path,
      fileName(),
      fullPath(),
      () => actionsOpen.set(false),
    );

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
      <If when={isHtmlPath(target().path) && model.client.fileAction !== undefined}>
        <Button
          label={t("drawer.common.open_in_browser")}
          icon="external-link"
          variant="outline"
          size="sm"
          onPress={() => runAction("browser")}
        />
      </If>
      <If when={model.client.fileAction !== undefined}>
        <Button
          label={t("drawer.common.open_with_default_app")}
          icon="external-link"
          variant="outline"
          size="sm"
          onPress={() => runAction("open")}
        />
        <Button
          label={t("drawer.common.open_in_editor")}
          icon="code"
          variant="outline"
          size="sm"
          onPress={runEditor}
        />
      </If>
      <If when={model.client.saveFileAs !== undefined}>
        <Button
          label={t("drawer.files.save_copy")}
          icon="download"
          variant="outline"
          size="sm"
          onPress={() => saveCopy()}
        />
      </If>
      <Button label={t("drawer.common.copy_path")} icon="copy" variant="outline" size="sm" onPress={copyPath} />
      <Button
        label={t("drawer.common.try_again")}
        icon="refresh"
        variant="outline"
        size="sm"
        onPress={() => localTick.update((value) => value + 1)}
      />
    </View>
  );

  const binaryActions = () => (
    <View class="flex flex-row flex-wrap items-center gap-2">
      <Button
        label={t("drawer.common.open_with_default_app")}
        icon="external-link"
        variant="outline"
        size="sm"
        onPress={() => runAction("open")}
      />
      <Button
        label={t("drawer.common.show_in_file_manager")}
        icon="folder"
        variant="outline"
        size="sm"
        onPress={() => runAction("reveal")}
      />
      <If when={model.client.saveFileAs !== undefined}>
        <Button
          label={t("drawer.files.save_copy")}
          icon="download"
          variant="outline"
          size="sm"
          onPress={() => saveCopy()}
        />
      </If>
      <Button label={t("drawer.common.copy_path")} icon="copy" variant="outline" size="sm" onPress={copyPath} />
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
            title={t("drawer.files.image_unavailable_title")}
            description={t("drawer.files.image_unavailable_body")}
          >
            {binaryActions()}
          </EmptyState>
        );
      }
      if (platform.idiom === "terminal") {
        return (
          <View testID="image-file-preview" class="flex w-full min-w-0 flex-col gap-2 p-2">
            <View class="flex w-full min-w-0 flex-row items-center gap-2 border border-border bg-background px-2 py-1">
              <Text class="shrink-0 font-mono text-meta font-bold text-muted-foreground">IMG</Text>
              <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
                {loaded.name || name}
              </Text>
              <Text class="shrink-0 font-mono text-meta text-muted-foreground">
                {`${loaded.mime || "image"} · ${formatBytes(loaded.size)}`}
              </Text>
            </View>
            <Text class="font-mono text-body leading-relaxed text-muted-foreground">
              {t("drawer.files.image_terminal_note")}
            </Text>
            {binaryActions()}
          </View>
        );
      }
      return (
        <View
          role="button"
          focusable
          accessibilityLabel={t("drawer.files.preview_image_a11y", { name: loaded.name || name })}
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
            class="max-h-90 w-full object-contain"
          />
        </View>
      );
    }
    if (isCsvFile(loaded)) {
      const table = csvTable();
      const rows = table?.rows ?? [];
      return (
        <View class="flex w-full min-w-0 flex-col gap-1">
          <Text class="font-mono text-meta text-muted-foreground">
            {t("drawer.files.csv_read_only_note")}
          </Text>
          <Scroll horizontal scrollbar={false} class="w-full min-w-0">
            <View class="flex w-fit flex-col border border-border bg-background">
              {rows.map((row, rowIndex) => (
                <View
                  class={`flex w-fit flex-row border-b border-border last:border-b-0 ${
                    rowIndex === 0 ? "bg-card" : ""
                  }`}
                >
                  <Text class="w-12 shrink-0 border-r border-border px-2 py-1 text-right font-mono text-meta text-muted-foreground">
                    {rowIndex + 1}
                  </Text>
                  {row.map((cell) => (
                    <Text
                      class={`w-35 shrink-0 truncate border-r border-border px-2 py-1 font-mono text-meta text-foreground last:border-r-0 ${
                        rowIndex === 0 ? "font-bold" : ""
                      }`}
                    >
                      {cell}
                    </Text>
                  ))}
                </View>
              ))}
              <If when={rows.length === 0}>
                <Text class="p-2 font-mono text-meta text-muted-foreground">
                  {t("drawer.files.csv_no_rows")}
                </Text>
              </If>
            </View>
          </Scroll>
          <If when={(table?.cut ?? false) || loaded.truncated === true}>
            <Text class="font-mono text-meta text-muted-foreground">
              {t("drawer.files.csv_more_rows")}
            </Text>
          </If>
        </View>
      );
    }
    if (loadedIsHtml()) {
      return (
        <View class="flex w-full min-w-0 flex-col gap-1">
          <NoticeBanner
            tone="warning"
            title={t("drawer.files.html_preview_disabled_title")}
            body={t("drawer.files.html_preview_disabled_body")}
          />
          <CodePreview
            code={loaded.content ?? ""}
            fileName={name}
            language="html"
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
            title={t("drawer.files.preview_unavailable_title")}
            description={t("drawer.files.pdf_unavailable_body")}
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
              label={t("drawer.common.open_with_default_app")}
              icon="external-link"
              variant="outline"
              size="sm"
              onPress={() => runAction("open")}
            />
            <If when={model.client.saveFileAs !== undefined}>
              <Button
                label={t("drawer.files.save_copy")}
                icon="download"
                variant="outline"
                size="sm"
                onPress={() => saveCopy()}
              />
            </If>
            <Button
              label={t("drawer.common.show_in_file_manager")}
              icon="folder"
              variant="outline"
              size="sm"
              onPress={() => runAction("reveal")}
            />
          </View>
          <If when={available() === false}>
            <EmptyState
              icon="file"
              title={t("drawer.files.preview_unavailable_title")}
              description={t("drawer.files.pdf_platform_unavailable_body")}
            >
              {errorActions()}
            </EmptyState>
          </If>
          <If when={available() === null}>
            <View class="flex flex-row items-center gap-2">
              <Spinner variant="matrix" size="sm" accessibilityLabel={t("drawer.files.loading_file")} />
              <Text class="font-mono text-meta text-muted-foreground">{t("drawer.files.loading_file_ellipsis")}</Text>
            </View>
          </If>
          <If when={available() === true}>
            <If when={(webError() ?? "").length > 0}>
              <NoticeBanner tone="warning" title={t("drawer.files.pdf_preview")} body={webError() ?? ""} />
            </If>
            <WebView
              html={embedHtml}
              javaScriptEnabled={false}
              accessibilityLabel={loaded.name || name}
              class="h-130 w-full border border-border bg-background"
              onLoad={() => webError.set(null)}
              onError={(event) =>
                webError.set(event.message || t("drawer.files.pdf_load_failed"))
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
          title={t("drawer.files.no_preview_title")}
          description={t("drawer.files.binary_description", {
            mime: loaded.mime || t("drawer.files.unknown_type"),
            size: formatBytes(loaded.size),
          })}
        >
          {binaryActions()}
        </EmptyState>
      );
    }
    if (loadedIsMarkdown() && !source()) {
      return (
        <TextView
          markdown={loaded.content ?? ""}
          selectable
          links="report"
          tableScrollbar={true}
          tableLayout="fit"
          codeBlockActions={[{ id: "copy" }]}
          renderCodeBlock={(block) => <MarkdownCodeBlock block={block} />}
        />
      );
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
      class={
        props.active
          ? "flex min-h-0 min-w-0 flex-1 flex-col"
          : "hidden"
      }
    >
      <Scroll
        testID={props.active ? "file-preview-scroll" : undefined}
        ref={(node) => scrollRef.set(node)}
        onScroll={(event) => {
          scrollY = event.offset.y;
        }}
        onScrollEnd={(event) => {
          scrollY = event.offset.y;
        }}
        class="min-h-0 min-w-0 flex-1"
      >
        <View class="flex w-full min-w-0 flex-col gap-2">
      <View class="flex w-full min-w-0 flex-row items-center gap-1">
        <IconButton
          icon="folder"
          terminalGlyph="←"
          label={t("drawer.files.browse_files")}
          tooltipPlacement="bottom"
          tooltipAlign="start"
          onPress={() => model.openDrawer("files", null)}
        />
        <View
          accessibilityLabel={fullPath()}
          class="flex min-w-0 flex-1 flex-row items-center gap-1"
        >
          <If when={parentName().length > 0 && platform.idiom !== "terminal"}>
            <Text class="max-w-33 shrink-0 truncate font-mono text-meta text-muted-foreground">
              {parentName()}
            </Text>
            <Text class="shrink-0 font-mono text-meta text-muted-foreground">›</Text>
          </If>
          <FileTypeIcon path={target().path} scope="header" />
          <Text class="min-w-0 flex-1 truncate font-mono text-meta font-bold text-foreground">
            {fileName()}
          </Text>
        </View>
        <If when={canToggle()}>
          <Button
            label={source() ? t("drawer.common.rendered") : t("drawer.common.source")}
            icon={source() ? "eye" : "code"}
            variant="outline"
            size="xs"
            accessibilityLabel={toggleLabel()}
            onPress={() => source.update((value) => !value)}
          />
        </If>
        <If when={model.client.saveFileAs !== undefined}>
          <IconButton
            icon="download"
            terminalGlyph="↓"
            label={t("drawer.files.save_copy_a11y", { name: fileName() })}
            tooltipPlacement="bottom"
            tooltipAlign="end"
            onPress={() => saveCopy()}
          />
        </If>
        <If when={isHtmlPath(target().path) && model.client.fileAction !== undefined}>
          <IconButton
            icon="external-link"
            terminalGlyph="↗"
            label={t("drawer.common.open_in_browser")}
            tooltipPlacement="bottom"
            tooltipAlign="end"
            disabled={loading()}
            onPress={() => runAction("browser")}
          />
        </If>
        <IconButton
          icon="refresh"
          terminalGlyph="↻"
          label={t("drawer.common.refresh")}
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
          <WithTooltip label={t("drawer.files.file_actions")} placement="bottom" align="end">
            <PopoverTrigger
              label={null}
              accessibilityLabel={t("drawer.files.file_actions")}
              class="flex h-7 w-7 items-center justify-center hover:bg-secondary"
            >
              <If when={platform.idiom === "terminal"}>
                <Text class="font-mono text-meta text-muted-foreground">⋯</Text>
              </If>
              <If when={platform.idiom !== "terminal"}>
                <PixelIcon name="more-horizontal" size="xs" tone="muted" />
              </If>
            </PopoverTrigger>
          </WithTooltip>
          <PopoverContent contentClass="min-w-menu p-0">
            <MenuPanel>
              <MenuHeading text={fileName()} />
              <If when={model.client.saveFileAs !== undefined}>
                <MenuRow
                  label={t("drawer.files.save_copy")}
                  icon="download"
                  onPress={saveCopy}
                />
              </If>
              <If when={isHtmlPath(target().path) && model.client.fileAction !== undefined}>
                <MenuRow
                  label={t("drawer.common.open_in_browser")}
                  icon="external-link"
                  onPress={() => runAction("browser")}
                />
              </If>
              <MenuRow label={t("drawer.common.open_in_editor")} icon="code" onPress={runEditor} />
              <MenuRow
                label={t("drawer.common.open_with_default_app")}
                icon="external-link"
                onPress={() => runAction("open")}
              />
              <MenuRow
                label={t("drawer.common.show_in_file_manager")}
                icon="folder"
                onPress={() => runAction("reveal")}
              />
              <Divider />
              <MenuRow label={t("drawer.common.copy_path")} icon="copy" onPress={copyPath} />
            </MenuPanel>
          </PopoverContent>
        </Popover>
      </View>

      <If when={loading() && content() === null}>
        <View class="flex flex-row items-center gap-2">
          <Spinner variant="matrix" size="sm" accessibilityLabel={t("drawer.files.loading_file")} />
          <Text class="font-mono text-meta text-muted-foreground">{t("drawer.files.loading_file_ellipsis")}</Text>
        </View>
      </If>
      <If when={error() !== null}>
        <EmptyState
          icon="file"
          title={t("drawer.files.preview_unavailable_title")}
          description={error() ?? ""}
        >
          {errorActions()}
        </EmptyState>
      </If>
      <If when={content() !== null}>
        <View class="flex w-full min-w-0 flex-col gap-2">
          <If when={content()?.truncated === true}>
            <Text class="font-mono text-meta text-muted-foreground">
              {t("drawer.files.large_file_notice")}
            </Text>
          </If>
          <If when={showSizeLede()}>
            <Text class="font-mono text-meta text-muted-foreground">
              {t("drawer.files.read_only_size", { size: formatBytes(content()?.size ?? 0) })}
            </Text>
          </If>
          {body()}
        </View>
        <Text class="font-mono text-meta text-muted-foreground">
          {t("drawer.files.meta_mime_size", {
            mime: content()?.mime || t("drawer.files.unknown_type_lower"),
            size: formatBytes(content()?.size ?? 0),
          })}
        </Text>
      </If>
        </View>
      </Scroll>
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
            <FilePreviewPanel
              model={model}
              target={tab}
              active={active}
              tick={props.tick}
            />
          );
        })}
      </View>
    </View>
  );
}

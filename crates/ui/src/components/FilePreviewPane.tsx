import { t } from "nsh/i18n";
import { effect, signal, Text, View, Image } from "nsh";
import {
  Badge,
  Button,
  CodeText,
  ImageViewer,
  NoticeBanner,
  ScrollArea,
  Skeleton,
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
  TextView,
} from "nsh-glyph";
import { formatBytes, read, type Readable } from "./shared";

export type FilePreviewKind =
  | "code"
  | "markdown"
  | "csv"
  | "image"
  | "pdf"
  | "html"
  | "svg"
  | "text"
  | "binary"
  | "unsupported";

export type FilePreviewStatus =
  | "ready"
  | "loading"
  | "unsupported"
  | "too_large"
  | "out_of_bounds"
  | "empty"
  | "error";

export interface FilePreviewView {
  path: string;
  name?: string | null;
  bytes: number;
  kind: FilePreviewKind;
  status: FilePreviewStatus;
  text?: string | null;
  lines?: number | null;
  language?: string | null;
  imageSrc?: string | null;
  dimensions?: string | null;
  markdown?: string | null;
  error?: string | null;
  reason?: string | null;
  projectRoot?: string | null;
  truncated?: boolean;
  totalRows?: number | null;
  totalColumns?: number | null;
}

export interface FilePreviewPaneProps {
  file: Readable<FilePreviewView | null>;
  loading?: Readable<boolean>;
  onRefresh?: () => void;
  onOpenExternal?: () => void;
  onDownload?: () => void;
  onTabChange?: (tab: string) => void;
}

const MAX_TEXT_BYTES = 2 * 1024 * 1024;
const LINE_WINDOW = 200;
const CSV_MAX_ROWS = 1000;
const CSV_MAX_COLUMNS = 100;

function isOutOfBounds(file: FilePreviewView): boolean {
  if (file.status === "out_of_bounds") {
    return true;
  }
  const path = file.path;
  if (path.split("/").includes("..")) {
    return true;
  }
  const absolute = path.startsWith("/") || /^[A-Za-z]:[\\/]/.test(path);
  const root = (file.projectRoot ?? "").replace(/\/+$/, "");
  if (absolute && root.length > 0 && !path.startsWith(`${root}/`) && path !== root) {
    return true;
  }
  return false;
}

function isTextKind(kind: FilePreviewKind): boolean {
  return (
    kind === "code" ||
    kind === "markdown" ||
    kind === "csv" ||
    kind === "html" ||
    kind === "svg" ||
    kind === "text"
  );
}

function parseCsv(text: string): {
  rows: string[][];
  truncatedRows: boolean;
  truncatedColumns: boolean;
  totalRows: number;
  totalColumns: number;
} {
  const rawLines = text.split(/\r?\n/).filter((line) => line.length > 0);
  const allRows = rawLines.map((line) => line.split(","));
  const totalRows = allRows.length;
  const totalColumns = allRows.reduce(
    (max, cells) => Math.max(max, cells.length),
    0,
  );
  const rows = allRows
    .slice(0, CSV_MAX_ROWS)
    .map((cells) => cells.slice(0, CSV_MAX_COLUMNS));
  return {
    rows,
    truncatedRows: totalRows > CSV_MAX_ROWS,
    truncatedColumns: totalColumns > CSV_MAX_COLUMNS,
    totalRows,
    totalColumns,
  };
}

export function FilePreviewPane(props: FilePreviewPaneProps) {
  const file = () => read(props.file);
  const loading = () => read(props.loading ?? false);
  const visibleLines = signal(LINE_WINDOW);
  const imageOpen = signal(false);
  const mode = signal("source");
  let lastPath = "";

  effect(() => {
    const current = file();
    const path = current?.path ?? "";
    if (path !== lastPath) {
      lastPath = path;
      visibleLines.set(LINE_WINDOW);
      imageOpen.set(false);
      mode.set("source");
    }
  });

  const text = () => file()?.text ?? "";
  const lines = () => text().split("\n");
  const lineCount = () => lines().length;
  const isHtmlLike = () =>
    file()?.kind === "html" || file()?.kind === "svg";
  const tooLarge = () =>
    file()?.status === "too_large" ||
    (file() !== null &&
      isTextKind(file()!.kind) &&
      file()!.bytes > MAX_TEXT_BYTES &&
      file()!.status !== "out_of_bounds" &&
      file()!.status !== "unsupported");
  const breadcrumb = () => {
    const current = file();
    if (!current) {
      return "";
    }
    const root = (current.projectRoot ?? "").replace(/\/+$/, "");
    const relative =
      root.length > 0 && current.path.startsWith(`${root}/`)
        ? current.path.slice(root.length + 1)
        : current.path;
    return relative;
  };
  const hasContent = () =>
    file() !== null &&
    (text().length > 0 ||
      (file()!.imageSrc ?? "").length > 0 ||
      (file()!.markdown ?? "").length > 0);
  const externalActions = () => (
    <View class="flex flex-row flex-wrap items-center gap-2">
      <If when={props.onOpenExternal !== undefined}>
        <Button
          label={t("components.file_preview_pane.open_external")}
          variant="outline"
          size="xs"
          icon="external-link"
          accessibilityLabel={t(
            "components.file_preview_pane.open_external_accessible",
          )}
          onPress={props.onOpenExternal}
        />
      </If>
      <If when={props.onDownload !== undefined}>
        <Button
          label={t("components.file_preview_pane.download")}
          variant="ghost"
          size="xs"
          icon="download"
          accessibilityLabel={t("components.file_preview_pane.download_accessible")}
          onPress={props.onDownload}
        />
      </If>
      <If when={props.onOpenExternal === undefined && props.onDownload === undefined}>
        <Text class="font-mono text-[11px] text-muted-foreground">
          {t("components.file_preview_pane.external_unavailable")}
        </Text>
      </If>
    </View>
  );
  const codeLines = () => (
    <View class="flex w-full min-w-0 flex-col">
      {lines()
        .slice(0, visibleLines())
        .map((line, index) => (
          <View class="flex w-full min-w-0 flex-row items-start gap-2">
            <Text class="w-10 shrink-0 text-right font-mono text-[11px] tabular-nums leading-relaxed text-muted-foreground">
              {index + 1}
            </Text>
            <Text class="min-w-0 flex-1 font-mono text-xs leading-relaxed text-foreground">
              {line.length > 0 ? line : " "}
            </Text>
          </View>
        ))}
      <If when={lineCount() > visibleLines()}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-t border-border py-2">
          <Text class="font-mono text-[11px] text-muted-foreground">
            {t("components.file_preview_pane.rendered_lines", {
              rendered: visibleLines(),
              total: lineCount(),
            })}
          </Text>
          <Button
            label={t("components.file_preview_pane.load_more")}
            variant="outline"
            size="xs"
            accessibilityLabel={t(
              "components.file_preview_pane.load_more_accessible",
            )}
            onPress={() => visibleLines.set(visibleLines() + LINE_WINDOW)}
          />
        </View>
      </If>
    </View>
  );
  const markdownPreview = () => {
    const current = file();
    if (!current) {
      return null;
    }
    return (
      <Tabs
        value={mode()}
        onValueChange={(event) => {
          mode.set(event.value);
          props.onTabChange?.(event.value);
        }}
      >
        <TabsList
          variant="line"
          accessibilityLabel={t(
            "components.file_preview_pane.markdown_mode_accessible",
          )}
        >
          <TabsTrigger
            value="source"
            label={t("components.file_preview_pane.tab_source")}
          />
          <TabsTrigger
            value="rendered"
            label={t("components.file_preview_pane.tab_rendered")}
          />
        </TabsList>
        <TabsContent value="source">
          <View class="pt-2">{codeLines()}</View>
        </TabsContent>
        <TabsContent value="rendered">
          <View class="pt-2">
            <TextView
              markdown={current.markdown ?? current.text ?? ""}
              selectable
              class="w-full text-[13px]"
            />
          </View>
        </TabsContent>
      </Tabs>
    );
  };
  const csvPreview = () => {
    const current = file();
    if (!current) {
      return null;
    }
    const parsed = parseCsv(current.text ?? "");
    const rows = parsed.rows;
    const columns = parsed.totalColumns;
    return (
      <View class="flex w-full min-w-0 flex-col gap-1">
        <Text class="font-mono text-[11px] text-muted-foreground">
          {parsed.truncatedRows || parsed.truncatedColumns
            ? t("components.file_preview_pane.csv_summary_truncated", {
                rows: rows.length,
                columns: Math.min(columns, CSV_MAX_COLUMNS),
                total_rows: parsed.totalRows,
                total_columns: parsed.totalColumns,
              })
            : t("components.file_preview_pane.csv_summary", {
                rows: rows.length,
                columns: Math.min(columns, CSV_MAX_COLUMNS),
              })}
        </Text>
        <ScrollArea
          orientation="horizontal"
          class="max-h-[320px] w-full min-w-0 border border-border bg-card"
        >
          <View class="flex w-full min-w-0 flex-col">
            {rows.map((cells, rowIndex) => (
              <View
                class={`flex w-full min-w-0 flex-row border-b border-border last:border-b-0 ${
                  rowIndex === 0 ? "bg-secondary" : ""
                }`}
              >
                {cells.map((cell) => (
                  <Text
                    class={`w-[140px] shrink-0 truncate px-2 py-1 font-mono text-[11px] ${
                      rowIndex === 0
                        ? "font-bold text-foreground"
                        : "text-muted-foreground"
                    }`}
                  >
                    {cell.length > 0 ? cell : " "}
                  </Text>
                ))}
              </View>
            ))}
          </View>
        </ScrollArea>
      </View>
    );
  };
  const imagePreview = () => {
    const current = file();
    if (!current) {
      return null;
    }
    if ((current.imageSrc ?? "").length === 0) {
      return (
        <NoticeBanner
          tone="warning"
          title={t("components.file_preview_pane.image_unavailable_title")}
          body={
            current.reason ??
            t("components.file_preview_pane.image_no_src")
          }
        />
      );
    }
    return (
      <View class="flex w-full min-w-0 flex-col items-start gap-2 bg-secondary p-3">
        <Image
          src={current.imageSrc ?? ""}
          accessibilityLabel={t(
            "components.file_preview_pane.image_accessible",
            { name: current.name ?? current.path },
          )}
          class="max-h-[360px] w-full object-contain"
        />
        <Button
          label={t("components.file_preview_pane.fullscreen")}
          variant="outline"
          size="xs"
          icon="eye"
          accessibilityLabel={t(
            "components.file_preview_pane.image_fullscreen_accessible",
          )}
          onPress={() => imageOpen.set(true)}
        />
        <ImageViewer
          open={imageOpen()}
          src={current.imageSrc ?? ""}
          alt={current.name ?? current.path}
          onClose={() => imageOpen.set(false)}
        />
      </View>
    );
  };
  const pdfPreview = () => {
    const current = file();
    if (!current) {
      return null;
    }
    return (
      <View class="flex w-full min-w-0 flex-col gap-2">
        <If when={(current.imageSrc ?? "").length > 0}>
          <View class="flex w-full min-w-0 flex-col items-start gap-2 bg-secondary p-3">
            <Image
              src={current.imageSrc ?? ""}
              accessibilityLabel={t(
                "components.file_preview_pane.pdf_page_accessible",
                { name: current.name ?? current.path },
              )}
              class="max-h-[360px] w-full object-contain"
            />
            <Button
              label={t("components.file_preview_pane.fullscreen")}
              variant="outline"
              size="xs"
              icon="eye"
              accessibilityLabel={t(
                "components.file_preview_pane.pdf_fullscreen_accessible",
              )}
              onPress={() => imageOpen.set(true)}
            />
            <ImageViewer
              open={imageOpen()}
              src={current.imageSrc ?? ""}
              alt={t("components.file_preview_pane.pdf_page_accessible", {
                name: current.name ?? current.path,
              })}
              onClose={() => imageOpen.set(false)}
            />
          </View>
        </If>
        <If when={(current.imageSrc ?? "").length === 0}>
          <NoticeBanner
            tone="info"
            title={t("components.file_preview_pane.pdf_unavailable_title")}
            body={
              current.reason ??
              t("components.file_preview_pane.pdf_unavailable_body")
            }
          />
          {externalActions()}
        </If>
      </View>
    );
  };

  return (
    <View
      testID="file-preview-pane"
      class="flex w-full min-w-0 flex-col bg-background text-foreground"
    >
      <If when={file() !== null}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-b border-border bg-card px-3 py-2">
          <Text
            testID="file-preview-breadcrumb"
            class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground"
          >
            {breadcrumb().split("/").join(" / ")}
          </Text>
          <Badge
            label={t("components.file_preview_pane.readonly_badge")}
            variant="outline"
          />
          <Text class="shrink-0 font-mono text-[11px] tabular-nums text-muted-foreground">
            {formatBytes(file()!.bytes)}
          </Text>
          <If when={(file()!.dimensions ?? "").length > 0}>
            <Text class="shrink-0 font-mono text-[11px] tabular-nums text-muted-foreground">
              {file()!.dimensions ?? ""}
            </Text>
          </If>
          <If when={loading() && hasContent()}>
            <Text class="font-mono text-[11px] text-muted-foreground">
              {t("components.file_preview_pane.refreshing")}
            </Text>
          </If>
          <If when={props.onRefresh !== undefined}>
            <Button
              label={t("components.file_preview_pane.refresh")}
              variant="ghost"
              size="xs"
              icon="refresh"
              loading={loading()}
              disabled={loading()}
              accessibilityLabel={t(
                "components.file_preview_pane.refresh_accessible",
              )}
              onPress={props.onRefresh}
            />
          </If>
        </View>
      </If>

      <If when={isOutOfBounds(file() ?? { path: "", bytes: 0, kind: "unsupported", status: "out_of_bounds" })}>
        <NoticeBanner
          tone="danger"
          title={t("components.file_preview_pane.out_of_bounds_title")}
          body={t("components.file_preview_pane.out_of_bounds_body")}
        />
      </If>

      <If when={file() === null}>
        <Text class="px-3 py-6 font-mono text-[11px] text-muted-foreground">
          {t("components.file_preview_pane.no_file_selected")}
        </Text>
      </If>

      <If when={file() !== null && !isOutOfBounds(file()!)}>
        <If when={file()!.status === "loading" && !hasContent()}>
          <View class="flex w-full min-w-0 flex-col gap-2 p-3">
            <Skeleton class="h-3 w-3/4" />
            <Skeleton class="h-3 w-full" />
            <Skeleton class="h-3 w-5/6" />
            <Skeleton class="h-3 w-2/3" />
          </View>
        </If>

        <If when={file()!.status === "error"}>
          <NoticeBanner
            tone="danger"
            title={t("components.file_preview_pane.error_title")}
            body={
              file()!.error ??
              file()!.reason ??
              t("components.file_preview_pane.error_body")
            }
          />
        </If>

        <If when={file()!.status === "empty"}>
          <NoticeBanner
            tone="info"
            title={t("components.file_preview_pane.empty_title")}
            body={
              file()!.reason ??
              t("components.file_preview_pane.empty_body")
            }
          />
        </If>

        <If when={file()!.status === "unsupported" && !tooLarge()}>
          <NoticeBanner
            tone="info"
            title={t("components.file_preview_pane.unsupported_title")}
            body={
              file()!.reason ??
              t("components.file_preview_pane.unsupported_body")
            }
          />
        </If>

        <If when={tooLarge()}>
          <NoticeBanner
            tone="warning"
            title={t("components.file_preview_pane.too_large_title")}
            body={
              file()!.reason ??
              t("components.file_preview_pane.too_large_body")
            }
          />
        </If>

        <If
          when={
            !tooLarge() &&
            file()!.status !== "error" &&
            file()!.status !== "empty" &&
            file()!.status !== "unsupported" &&
            file()!.status !== "loading"
          }
        >
          <If when={isHtmlLike()}>
            <View class="flex w-full min-w-0 flex-col gap-1">
              <NoticeBanner
                tone="info"
                title={t("components.file_preview_pane.source_only_title")}
                body={t("components.file_preview_pane.source_only_body")}
              />
              <View class="w-full min-w-0 p-2">
                <CodeText
                  text={file()!.text ?? ""}
                  selectable
                  wrap={false}
                  accessibilityLabel={t(
                    "components.file_preview_pane.source_only_accessible",
                  )}
                />
              </View>
            </View>
          </If>

          <If when={file()!.kind === "code" || file()!.kind === "text"}>
            <View class="w-full min-w-0 p-2">
              {codeLines()}
            </View>
          </If>

          <If when={file()!.kind === "markdown"}>
            <View class="w-full min-w-0 p-2">{markdownPreview()}</View>
          </If>

          <If when={file()!.kind === "csv"}>
            <View class="w-full min-w-0 p-2">{csvPreview()}</View>
          </If>

          <If when={file()!.kind === "image"}>
            <View class="w-full min-w-0 p-2">{imagePreview()}</View>
          </If>

          <If when={file()!.kind === "pdf"}>
            <View class="w-full min-w-0 p-2">{pdfPreview()}</View>
          </If>

          <If
            when={
              file()!.kind === "binary" ||
              file()!.kind === "unsupported"
            }
          >
            <NoticeBanner
              tone="warning"
              title={t("components.file_preview_pane.binary_title")}
              body={
                file()!.reason ??
                t("components.file_preview_pane.binary_body")
              }
            />
            {externalActions()}
          </If>
        </If>

        <If when={props.onOpenExternal !== undefined || props.onDownload !== undefined}>
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-t border-border px-3 py-1.5">
            {externalActions()}
          </View>
        </If>

        <Text class="border-t border-border px-3 py-1.5 font-mono text-[11px] text-muted-foreground">
          {t("components.file_preview_pane.footer", {
            size: formatBytes(file()!.bytes),
            status: tooLarge()
              ? t("components.file_preview_pane.status_too_large")
              : file()!.status === "unsupported"
                ? t("components.file_preview_pane.status_unsupported")
                : file()!.status === "empty"
                  ? t("components.file_preview_pane.status_empty")
                  : file()!.status === "error"
                    ? t("components.file_preview_pane.status_error")
                    : t("components.file_preview_pane.status_ready"),
          })}
        </Text>
      </If>
    </View>
  );
}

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
          label="系统打开"
          variant="outline"
          size="xs"
          icon="external-link"
          accessibilityLabel="使用系统应用打开文件"
          onPress={props.onOpenExternal}
        />
      </If>
      <If when={props.onDownload !== undefined}>
        <Button
          label="下载"
          variant="ghost"
          size="xs"
          icon="download"
          accessibilityLabel="下载文件"
          onPress={props.onDownload}
        />
      </If>
      <If when={props.onOpenExternal === undefined && props.onDownload === undefined}>
        <Text class="font-mono text-[11px] text-muted-foreground">
          系统打开与下载不可用：宿主未提供回调。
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
            {`已渲染 ${visibleLines()} / ${lineCount()} 行`}
          </Text>
          <Button
            label="加载更多"
            variant="outline"
            size="xs"
            accessibilityLabel="加载更多代码行"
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
        <TabsList variant="line" accessibilityLabel="Markdown 预览模式">
          <TabsTrigger value="source" label="源" />
          <TabsTrigger value="rendered" label="渲染" />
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
          {`CSV 预览 · 前 ${rows.length} 行 × 前 ${Math.min(
            columns,
            CSV_MAX_COLUMNS,
          )} 列${
            parsed.truncatedRows || parsed.truncatedColumns
              ? `（原 ${parsed.totalRows} × ${parsed.totalColumns}，上限 1000×100）`
              : ""
          }`}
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
          title="图片不可预览"
          body={current.reason ?? "宿主没有返回图片地址。"}
        />
      );
    }
    return (
      <View class="flex w-full min-w-0 flex-col items-start gap-2 bg-secondary p-3">
        <Image
          src={current.imageSrc ?? ""}
          accessibilityLabel={`图片 ${current.name ?? current.path}`}
          class="max-h-[360px] w-full object-contain"
        />
        <Button
          label="全屏查看"
          variant="outline"
          size="xs"
          icon="eye"
          accessibilityLabel="全屏查看图片"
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
              accessibilityLabel={`${current.name ?? current.path} 第一页`}
              class="max-h-[360px] w-full object-contain"
            />
            <Button
              label="全屏查看"
              variant="outline"
              size="xs"
              icon="eye"
              accessibilityLabel="全屏查看 PDF 页"
              onPress={() => imageOpen.set(true)}
            />
            <ImageViewer
              open={imageOpen()}
              src={current.imageSrc ?? ""}
              alt={`${current.name ?? current.path} 第一页`}
              onClose={() => imageOpen.set(false)}
            />
          </View>
        </If>
        <If when={(current.imageSrc ?? "").length === 0}>
          <NoticeBanner
            tone="info"
            title="PDF 内嵌预览不可用"
            body={
              current.reason ??
              "当前运行时未提供 PDF 渲染器；可使用系统打开或下载。"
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
          <Badge label="只读" variant="outline" />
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
              [~] 刷新中...
            </Text>
          </If>
          <If when={props.onRefresh !== undefined}>
            <Button
              label="刷新"
              variant="ghost"
              size="xs"
              icon="refresh"
              loading={loading()}
              disabled={loading()}
              accessibilityLabel="刷新文件预览"
              onPress={props.onRefresh}
            />
          </If>
        </View>
      </If>

      <If when={isOutOfBounds(file() ?? { path: "", bytes: 0, kind: "unsupported", status: "out_of_bounds" })}>
        <NoticeBanner
          tone="danger"
          title="路径越界"
          body="只允许预览项目内文件；已拒绝访问该路径。"
        />
      </If>

      <If when={file() === null}>
        <Text class="px-3 py-6 font-mono text-[11px] text-muted-foreground">
          未选择文件。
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
            title="预览失败"
            body={file()!.error ?? file()!.reason ?? "无法读取该文件。"}
          />
        </If>

        <If when={file()!.status === "empty"}>
          <NoticeBanner
            tone="info"
            title="空文件"
            body={file()!.reason ?? "文件存在，但没有可显示的内容。"}
          />
        </If>

        <If when={file()!.status === "unsupported" && !tooLarge()}>
          <NoticeBanner
            tone="info"
            title="不支持预览"
            body={file()!.reason ?? "当前运行时无法内嵌预览此类型。"}
          />
        </If>

        <If when={tooLarge()}>
          <NoticeBanner
            tone="warning"
            title="[!] 文件过大"
            body={
              file()!.reason ??
              "文本超过 2 MB 预览上限，已放弃预览，避免卡死。"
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
                title="仅显示源码"
                body="HTML / SVG 永不执行，也不使用 iframe 或网页视图。"
              />
              <View class="w-full min-w-0 p-2">
                <CodeText
                  text={file()!.text ?? ""}
                  selectable
                  wrap={false}
                  accessibilityLabel="HTML 或 SVG 源码"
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
              title="二进制文件"
              body={file()!.reason ?? "无法以只读文本方式预览。"}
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
          {`:: 只读预览 · ${formatBytes(file()!.bytes)} · ${
            tooLarge()
              ? "过大已放弃"
              : file()!.status === "unsupported"
                ? "不支持内嵌预览"
                : file()!.status === "empty"
                  ? "空文件"
                  : file()!.status === "error"
                    ? "读取失败"
                    : "支持的模式可切换标签；HTML/SVG 仅源码"
          }`}
        </Text>
      </If>
    </View>
  );
}

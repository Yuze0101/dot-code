import { signal, Text, View } from "nsh";
import {
  Badge,
  Button,
  DiffView,
  NoticeBanner,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

export interface CheckpointTimelineItem {
  id: string;
  turn: number;
  title: string;
  time: string;
  fileCount: number;
  current?: boolean;
  reverted?: boolean;
  patch?: string | null;
  files?: { path: string; added: number; removed: number }[];
}

export interface CheckpointTimelineProps {
  checkpoints: Readable<CheckpointTimelineItem[]>;
  selectedId?: Readable<string | null>;
  onSelect?: (id: string) => void;
  previewRevertAvailable?: Readable<boolean>;
  previewLoading?: Readable<boolean>;
  previewError?: Readable<string | null>;
  confirmingId?: Readable<string | null>;
  onRequestRevert?: (id: string) => void;
  onRevert?: (id: string) => void;
  onCancelRevert?: () => void;
  hideWhenEmpty?: boolean;
}

export function CheckpointTimeline(props: CheckpointTimelineProps) {
  const checkpoints = () => read(props.checkpoints);
  const previewAvailable = () => read(props.previewRevertAvailable ?? true);
  const previewLoading = () => read(props.previewLoading ?? false);
  const previewError = () => read(props.previewError ?? null);
  const ownSelected = signal<string | null>(null);
  const ownConfirming = signal<string | null>(null);
  const selectedId = () => {
    if (props.selectedId !== undefined) {
      return read(props.selectedId);
    }
    if (ownSelected() !== null) {
      return ownSelected();
    }
    const list = checkpoints();
    return list.find((item) => item.current === true)?.id ?? list[0]?.id ?? null;
  };
  const confirming = () =>
    props.confirmingId !== undefined
      ? read(props.confirmingId)
      : ownConfirming();
  const selected = () =>
    checkpoints().find((item) => item.id === selectedId()) ?? null;
  const select = (id: string) => {
    if (props.selectedId === undefined) {
      ownSelected.set(id);
    }
    props.onSelect?.(id);
  };
  const selectRelative = (delta: number) => {
    const list = checkpoints();
    if (list.length === 0) {
      return;
    }
    const index = Math.max(
      0,
      list.findIndex((item) => item.id === selectedId()),
    );
    const next = list[Math.max(0, Math.min(list.length - 1, index + delta))];
    if (next && next.id !== selectedId()) {
      select(next.id);
    }
  };
  const chainCount = () => {
    const current = selected();
    if (!current) {
      return 0;
    }
    const list = checkpoints();
    const index = list.findIndex((item) => item.id === current.id);
    return list
      .slice(index + 1)
      .filter((item) => item.reverted !== true).length;
  };
  const askRevert = () => {
    const current = selected();
    if (!current) {
      return;
    }
    if (props.confirmingId === undefined) {
      ownConfirming.set(current.id);
    }
    props.onRequestRevert?.(current.id);
  };
  const confirmRevert = () => {
    const current = selected();
    if (!current) {
      return;
    }
    if (props.confirmingId === undefined) {
      ownConfirming.set(null);
    }
    props.onRevert?.(current.id);
  };
  const cancelRevert = () => {
    if (props.confirmingId === undefined) {
      ownConfirming.set(null);
    }
    props.onCancelRevert?.();
  };

  return (
    <View testID="checkpoint-timeline" class="w-full min-w-0">
      <If when={checkpoints().length === 0 && props.hideWhenEmpty !== true}>
        <Text class="py-2 font-mono text-[11px] text-muted-foreground">
          尚无检查点 · 完成一轮后可从这里回到该轮。
        </Text>
      </If>
      <If when={checkpoints().length > 0}>
        <View class="flex w-full min-w-0 flex-col">
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-b border-border pb-1.5">
            <Text class="font-mono text-[11px] font-bold text-muted-foreground">
              :: 检查点时间线
            </Text>
            <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">
              ↑↓ 选择 · Enter 预览 · 回滚会撤销此后的所有轮次
            </Text>
            <If when={previewAvailable() === false}>
              <Badge label="仅整步回退" variant="outline" />
            </If>
          </View>
          <View
            class="flex w-full min-w-0 flex-col"
            onKeyDown={(event) => {
              if (event.isComposing) {
                return;
              }
              if (event.key === "ArrowUp") {
                selectRelative(-1);
              } else if (event.key === "ArrowDown") {
                selectRelative(1);
              }
            }}
          >
            {checkpoints().map((item) => {
              const active = item.id === selectedId();
              return (
                <View
                  testID={`checkpoint-${item.id}`}
                  role="button"
                  focusable
                  accessibilityLabel={`第 ${item.turn} 轮 · ${item.title} · ${item.fileCount} 文件${
                    item.current ? " · 当前" : ""
                  }${item.reverted ? " · 已撤销" : ""}`}
                  accessibilityState={{ selected: active }}
                  captureKeys="all"
                  onPress={() => select(item.id)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" || event.key === " ") {
                      select(item.id);
                    } else if (event.key === "ArrowUp") {
                      selectRelative(-1);
                    } else if (event.key === "ArrowDown") {
                      selectRelative(1);
                    }
                  }}
                  class={`flex min-h-9 w-full min-w-0 cursor-pointer flex-row flex-wrap items-center gap-2 border-b border-border px-2 py-1.5 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring ${
                    active
                      ? "border-l-2 border-l-primary bg-secondary"
                      : "border-l-2 border-l-transparent hover:bg-secondary"
                  } ${item.reverted ? "opacity-60" : ""}`}
                >
                  <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                    {active ? "▸" : " "}
                  </Text>
                  <Text class="w-16 shrink-0 font-mono text-[11px] tabular-nums text-muted-foreground">
                    {item.time}
                  </Text>
                  <Text
                    class={`min-w-0 flex-1 truncate font-mono text-[13px] ${
                      item.reverted
                        ? "text-muted-foreground line-through"
                        : "text-foreground"
                    }`}
                  >
                    {`第 ${item.turn} 轮 · ${item.title}`}
                  </Text>
                  <Text class="shrink-0 font-mono text-[11px] tabular-nums text-muted-foreground">
                    {`${item.fileCount} 文件`}
                  </Text>
                  <If when={item.current === true}>
                    <Badge label="当前" variant="accent" />
                  </If>
                  <If when={item.reverted === true}>
                    <Badge label="/ 已撤销" variant="outline" />
                  </If>
                </View>
              );
            })}
          </View>

          <If when={selected() !== null}>
            <View class="flex w-full min-w-0 flex-col gap-2 bg-card px-3 py-2">
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                <Text class="font-mono text-[11px] font-bold text-foreground">
                  {`第 ${selected()!.turn} 轮 · ${selected()!.title}`}
                </Text>
                <Badge
                  label={`${selected()!.fileCount} 文件`}
                  variant="outline"
                />
                <If when={selected()!.reverted === true}>
                  <Badge label="已撤销" variant="outline" />
                </If>
                <View class="flex-1" />
                <If when={selected()!.reverted !== true}>
                  <Button
                    label="回滚到这一轮"
                    variant="destructive"
                    size="xs"
                    icon="undo"
                    disabled={
                      props.onRevert === undefined ||
                      previewLoading() ||
                      previewError() !== null
                    }
                    accessibilityLabel={`回滚到第 ${selected()!.turn} 轮`}
                    onPress={askRevert}
                  />
                </If>
              </View>

              <If when={props.onRevert === undefined}>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  回滚不可用：宿主未提供回滚回调。
                </Text>
              </If>

              <If when={confirming() === selected()!.id}>
                <View class="flex w-full min-w-0 flex-col gap-2 border-l-2 border-l-destructive bg-background px-3 py-2">
                  <Text class="font-mono text-[13px] leading-relaxed text-foreground">
                    {`从这里继续？第 ${selected()!.turn} 轮${
                      chainCount() > 0
                        ? `及其后的 ${chainCount()} 轮`
                        : ""
                    }将标记为已撤销。`}
                  </Text>
                  <If when={chainCount() > 0}>
                    <Text class="font-mono text-[11px] text-primary">
                      {`[!] 链式回滚：会把后面的 ${chainCount()} 轮一起撤销`}
                    </Text>
                  </If>
                  <If when={previewAvailable() === false}>
                    <Text class="font-mono text-[11px] text-muted-foreground">
                      当前宿主不提供逐文件预览，将按整步执行回退。
                    </Text>
                  </If>
                  <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                    <Button
                      label="确认回滚"
                      variant="destructive"
                      size="xs"
                      accessibilityLabel={`确认回滚到第 ${selected()!.turn} 轮`}
                      onPress={confirmRevert}
                    />
                    <Button
                      label="取消"
                      variant="ghost"
                      size="xs"
                      accessibilityLabel="取消回滚"
                      onPress={cancelRevert}
                    />
                  </View>
                </View>
              </If>

              <If when={previewAvailable()}>
                <If when={previewError() !== null}>
                  <NoticeBanner
                    tone="danger"
                    title="预览失败"
                    body={previewError() ?? ""}
                  />
                </If>
                <If when={previewLoading()}>
                  <Text class="font-mono text-[11px] text-muted-foreground">
                    [~] 正在加载该轮 diff 预览...
                  </Text>
                </If>
                <If
                  when={
                    !previewLoading() &&
                    previewError() === null &&
                    (selected()!.patch ?? "").length > 0
                  }
                >
                  <DiffView
                    patch={selected()!.patch ?? null}
                    layout="unified"
                    maxHeight={240}
                    testID="checkpoint-diff-preview"
                  />
                </If>
                <If
                  when={
                    !previewLoading() &&
                    previewError() === null &&
                    (selected()!.patch ?? "").length === 0
                  }
                >
                  <Text class="font-mono text-[11px] text-muted-foreground">
                    该轮没有可显示的 diff 预览。
                  </Text>
                </If>
              </If>
              <If when={previewAvailable() === false}>
                <NoticeBanner
                  tone="warning"
                  title="无逐文件预览"
                  body="宿主未提供 preview_revert；回滚仍按整步执行，后续轮次一并撤销。"
                />
              </If>
            </View>
          </If>
        </View>
      </If>
    </View>
  );
}

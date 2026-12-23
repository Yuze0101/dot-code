import { signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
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

function checkpointAccessibility(item: CheckpointTimelineItem): string {
  const params = { turn: item.turn, title: item.title, count: item.fileCount };
  if (item.current && item.reverted) {
    return t(
      "components.checkpoint_timeline.item_accessibility_current_reverted",
      params,
    );
  }
  if (item.current) {
    return t(
      "components.checkpoint_timeline.item_accessibility_current",
      params,
    );
  }
  if (item.reverted) {
    return t(
      "components.checkpoint_timeline.item_accessibility_reverted",
      params,
    );
  }
  return t("components.checkpoint_timeline.item_accessibility", params);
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
        <Text class="py-2 font-mono text-meta text-muted-foreground">
          {t("components.checkpoint_timeline.empty")}
        </Text>
      </If>
      <If when={checkpoints().length > 0}>
        <View class="flex w-full min-w-0 flex-col">
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-b border-border pb-2">
            <Text class="font-mono text-meta font-bold text-muted-foreground">
              {t("components.checkpoint_timeline.header")}
            </Text>
            <Text class="min-w-0 flex-1 truncate font-mono text-meta text-muted-foreground">
              {t("components.checkpoint_timeline.header_hint")}
            </Text>
            <If when={previewAvailable() === false}>
              <Badge
                label={t("components.checkpoint_timeline.whole_step_only_badge")}
                variant="outline"
              />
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
                  accessibilityLabel={checkpointAccessibility(item)}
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
                  class={`flex min-h-9 w-full min-w-0 cursor-pointer flex-row flex-wrap items-center gap-2 border-b border-border p-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring ${
                    active
                      ? "border-l-2 border-l-primary bg-secondary"
                      : "border-l-2 border-l-transparent hover:bg-secondary"
                  } ${item.reverted ? "opacity-60" : ""}`}
                >
                  <Text class="shrink-0 font-mono text-meta text-muted-foreground">
                    {active ? "▸" : " "}
                  </Text>
                  <Text class="w-16 shrink-0 font-mono text-meta tabular-nums text-muted-foreground">
                    {item.time}
                  </Text>
                  <Text
                    class={`min-w-0 flex-1 truncate font-mono text-body ${
                      item.reverted
                        ? "text-muted-foreground line-through"
                        : "text-foreground"
                    }`}
                  >
                    {t("components.checkpoint_timeline.item_label", {
                      turn: item.turn,
                      title: item.title,
                    })}
                  </Text>
                  <Text class="shrink-0 font-mono text-meta tabular-nums text-muted-foreground">
                    {t("components.checkpoint_timeline.file_count", {
                      count: item.fileCount,
                    })}
                  </Text>
                  <If when={item.current === true}>
                    <Badge
                      label={t("components.checkpoint_timeline.current_badge")}
                      variant="accent"
                    />
                  </If>
                  <If when={item.reverted === true}>
                    <Badge
                      label={t("components.checkpoint_timeline.reverted_badge_slash")}
                      variant="outline"
                    />
                  </If>
                </View>
              );
            })}
          </View>

          <If when={selected() !== null}>
            <View class="flex w-full min-w-0 flex-col gap-2 bg-card px-3 py-2">
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                <Text class="font-mono text-meta font-bold text-foreground">
                  {t("components.checkpoint_timeline.item_label", {
                    turn: selected()!.turn,
                    title: selected()!.title,
                  })}
                </Text>
                <Badge
                  label={t("components.checkpoint_timeline.file_count", {
                    count: selected()!.fileCount,
                  })}
                  variant="outline"
                />
                <If when={selected()!.reverted === true}>
                  <Badge
                    label={t("components.checkpoint_timeline.reverted_badge")}
                    variant="outline"
                  />
                </If>
                <View class="flex-1" />
                <If when={selected()!.reverted !== true}>
                  <Button
                    label={t("components.checkpoint_timeline.revert_button")}
                    variant="destructive"
                    size="xs"
                    icon="undo"
                    disabled={
                      props.onRevert === undefined ||
                      previewLoading() ||
                      previewError() !== null
                    }
                    accessibilityLabel={t(
                      "components.checkpoint_timeline.revert_accessibility",
                      { turn: selected()!.turn },
                    )}
                    onPress={askRevert}
                  />
                </If>
              </View>

              <If when={props.onRevert === undefined}>
                <Text class="font-mono text-meta text-muted-foreground">
                  {t("components.checkpoint_timeline.revert_unavailable")}
                </Text>
              </If>

              <If when={confirming() === selected()!.id}>
                <View class="flex w-full min-w-0 flex-col gap-2 border-l-2 border-l-destructive bg-background px-3 py-2">
                  <Text class="font-mono text-body leading-relaxed text-foreground">
                    {chainCount() > 0
                      ? t("components.checkpoint_timeline.confirm_chain", {
                          turn: selected()!.turn,
                          count: chainCount(),
                        })
                      : t("components.checkpoint_timeline.confirm_single", {
                          turn: selected()!.turn,
                        })}
                  </Text>
                  <If when={chainCount() > 0}>
                    <Text class="font-mono text-meta text-accent-foreground">
                      {t("components.checkpoint_timeline.chain_warning", {
                        count: chainCount(),
                      })}
                    </Text>
                  </If>
                  <If when={previewAvailable() === false}>
                    <Text class="font-mono text-meta text-muted-foreground">
                      {t("components.checkpoint_timeline.preview_unavailable_note")}
                    </Text>
                  </If>
                  <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                    <Button
                      label={t("components.checkpoint_timeline.confirm_revert")}
                      icon="undo"
                      variant="destructive"
                      size="xs"
                      accessibilityLabel={t(
                        "components.checkpoint_timeline.confirm_revert_accessibility",
                        { turn: selected()!.turn },
                      )}
                      onPress={confirmRevert}
                    />
                    <Button
                      label={t("components.checkpoint_timeline.cancel")}
                      icon="close"
                      variant="ghost"
                      size="xs"
                      accessibilityLabel={t(
                        "components.checkpoint_timeline.cancel_revert_accessibility",
                      )}
                      onPress={cancelRevert}
                    />
                  </View>
                </View>
              </If>

              <If when={previewAvailable()}>
                <If when={previewError() !== null}>
                  <NoticeBanner
                    tone="danger"
                    title={t("components.checkpoint_timeline.preview_failed")}
                    body={previewError() ?? ""}
                  />
                </If>
                <If when={previewLoading()}>
                  <Text class="font-mono text-meta text-muted-foreground">
                    {t("components.checkpoint_timeline.preview_loading")}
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
                  <Text class="font-mono text-meta text-muted-foreground">
                    {t("components.checkpoint_timeline.preview_empty")}
                  </Text>
                </If>
              </If>
              <If when={previewAvailable() === false}>
                <NoticeBanner
                  tone="warning"
                  title={t("components.checkpoint_timeline.no_file_preview_title")}
                  body={t("components.checkpoint_timeline.no_file_preview_body")}
                />
              </If>
            </View>
          </If>
        </View>
      </If>
    </View>
  );
}

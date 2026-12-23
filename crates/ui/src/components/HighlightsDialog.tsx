import { Image, linkedSignal, signal, Text, View } from "nsh";
import { Dialog as ModalDialog } from "nsh/base";
import { t } from "nsh/i18n";
import {
  Badge,
  Button,
  Carousel,
  CarouselContent,
  CarouselItem,
  Checkbox,
  DialogBody,
  DialogFooter,
  DialogHeader,
  PixelIcon,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

export interface HighlightRelease {
  id?: string;
  version: string;
  title: string;
  body: string;
  icon?: string | null;
  imageSrc?: string | null;
}

export interface HighlightsDialogProps {
  open: Readable<boolean>;
  releases: Readable<HighlightRelease[]>;
  index?: Readable<number>;
  hideVersion?: Readable<boolean>;
  onIndexChange?: (index: number) => void;
  onHideVersion?: (version: string) => void;
  onDismiss?: (version: string) => void;
  onOpenChange?: (open: boolean) => void;
}

export function HighlightsDialog(props: HighlightsDialogProps) {
  const open = () => read(props.open);
  const pages = () =>
    read(props.releases).filter(
      (entry) => entry.title.length > 0 || entry.body.length > 0,
    );
  const ownIndex = signal(0);
  const index = () => {
    const count = pages().length;
    if (count === 0) {
      return 0;
    }
    const requested = read(props.index ?? ownIndex());
    return Math.max(0, Math.min(requested, count - 1));
  };
  const version = () => pages()[0]?.version ?? "";
  const hideChecked = linkedSignal(() => {
    open();
    return read(props.hideVersion ?? false);
  });
  const setIndex = (next: number) => {
    const count = pages().length;
    if (count === 0) {
      return;
    }
    const clamped = Math.max(0, Math.min(next, count - 1));
    if (props.index === undefined) {
      ownIndex.set(clamped);
    }
    if (clamped !== index()) {
      props.onIndexChange?.(clamped);
    }
  };
  const dismiss = () => {
    props.onDismiss?.(version());
    props.onOpenChange?.(false);
  };
  const previousReason = () =>
    index() <= 0 ? t("components.highlights_dialog.previous_reason") : null;
  const nextReason = () =>
    index() >= pages().length - 1
      ? t("components.highlights_dialog.next_reason")
      : null;

  return (
    <If when={pages().length > 0}>
      <ModalDialog
        open={open()}
        animation="fade"
        role="dialog"
        accessibilityLabel={t("components.highlights_dialog.title", {
          version: version(),
        })}
        accessibilityDescription={t("components.highlights_dialog.description")}
        class="pointer-events-none fixed inset-0 z-50 flex items-center justify-center p-4"
        backdropClass="fixed inset-0 z-50 bg-muted-foreground/50"
        onOpenChange={(event) => {
          if (!event.open) {
            dismiss();
          }
        }}
      >
        <View
          testID="highlights-dialog"
          class="pointer-events-auto relative z-50 flex max-h-full min-h-0 w-full max-w-dialog flex-col gap-4 overflow-hidden border border-border bg-background p-6 font-mono text-foreground outline-none"
        >
          <View
            class="flex w-full min-w-0 flex-col gap-3"
            onKeyDown={(event) => {
              if (
                event.isComposing ||
                event.modifiers.control ||
                event.modifiers.platform ||
                event.modifiers.alt
              ) {
                return;
              }
              if (event.key === "ArrowLeft") {
                setIndex(index() - 1);
              } else if (event.key === "ArrowRight") {
                setIndex(index() + 1);
              }
            }}
          >
            <DialogHeader>
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                <Text class="font-display text-heading font-bold tracking-tight">
                  {t("components.highlights_dialog.title", {
                    version: version(),
                  })}
                </Text>
                <Badge
                  label={t("components.highlights_dialog.badge")}
                  variant="outline"
                />
              </View>
              <Text class="font-mono text-body leading-relaxed text-muted-foreground">
                {t("components.highlights_dialog.description")}
              </Text>
            </DialogHeader>
            <DialogBody
              size="md"
              accessibilityLabel={t("components.highlights_dialog.pages_accessible")}
            >
              <Carousel
                index={index()}
                looping={false}
                accessibilityLabel={t("components.highlights_dialog.carousel_accessible")}
                onChange={(event) => setIndex(event.index)}
              >
                <CarouselContent>
                  {pages().map((entry, page) => (
                    <CarouselItem
                      accessibilityLabel={t(
                        "components.highlights_dialog.page_item_accessible",
                        { page: page + 1, title: entry.title },
                      )}
                    >
                      <View class="flex w-full min-w-0 flex-col gap-2 bg-card p-3">
                        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                          <If when={(entry.icon ?? "").length > 0}>
                            <PixelIcon
                              name={entry.icon ?? "info-box"}
                              size="sm"
                              tone="primary"
                              accessibilityLabel={t(
                                "components.highlights_dialog.icon_accessible",
                                { title: entry.title },
                              )}
                            />
                          </If>
                          <If when={(entry.icon ?? "").length === 0}>
                            <Text class="shrink-0 font-mono text-body font-bold text-accent-foreground">
                              [i]
                            </Text>
                          </If>
                          <Text class="min-w-0 flex-1 font-mono text-body font-bold text-foreground">
                            {entry.title}
                          </Text>
                          <Badge label={`v${entry.version}`} variant="outline" />
                        </View>
                        <Text class="w-full font-mono text-body leading-relaxed text-foreground">
                          {entry.body}
                        </Text>
                        <If when={(entry.imageSrc ?? "").length > 0}>
                          <Image
                            src={entry.imageSrc ?? ""}
                            accessibilityLabel={entry.title}
                            class="max-h-45 w-full object-contain"
                          />
                        </If>
                      </View>
                    </CarouselItem>
                  ))}
                </CarouselContent>
              </Carousel>
            </DialogBody>
            <View class="flex w-full min-w-0 flex-col gap-1">
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                <Button
                  label={t("components.highlights_dialog.previous")}
                  icon="chevron-left"
                  variant="outline"
                  size="xs"
                  disabled={index() <= 0}
                  accessibilityLabel={t("components.highlights_dialog.previous")}
                  accessibilityHint={previousReason() ?? undefined}
                  onPress={() => setIndex(index() - 1)}
                />
                <View class="flex min-w-0 flex-1 flex-row flex-wrap items-center justify-center gap-1">
                  {pages().map((entry, page) => (
                    <Button
                      label={page === index() ? `▸ ${page + 1}` : `${page + 1}`}
                      variant={page === index() ? "default" : "outline"}
                      size="xs"
                      accessibilityLabel={
                        page === index()
                          ? t(
                              "components.highlights_dialog.page_current_accessible",
                              { page: page + 1 },
                            )
                          : t(
                              "components.highlights_dialog.page_go_accessible",
                              { page: page + 1 },
                            )
                      }
                      onPress={() => setIndex(page)}
                    />
                  ))}
                </View>
                <Text
                  testID="highlights-page-count"
                  class="shrink-0 font-mono text-meta tabular-nums text-muted-foreground"
                >
                  {`${index() + 1}/${pages().length}`}
                </Text>
                <Button
                  label={t("components.highlights_dialog.next")}
                  icon="chevron-right"
                  variant="outline"
                  size="xs"
                  disabled={index() >= pages().length - 1}
                  accessibilityLabel={t("components.highlights_dialog.next")}
                  accessibilityHint={nextReason() ?? undefined}
                  onPress={() => setIndex(index() + 1)}
                />
              </View>
              <If when={previousReason() !== null || nextReason() !== null}>
                <Text class="font-mono text-meta text-muted-foreground">
                  {[previousReason(), nextReason()]
                    .filter((part) => part !== null)
                    .join(" · ")}
                </Text>
              </If>
            </View>
            <DialogFooter>
              <View class="flex min-w-0 flex-1 flex-row items-center">
                <Checkbox
                  checked={hideChecked()}
                  label={t("components.highlights_dialog.hide_checkbox")}
                  accessibilityLabel={t(
                    "components.highlights_dialog.hide_checkbox_accessible",
                    { version: version() },
                  )}
                  onCheckedChange={(event) => {
                    if (!event.checked) {
                      hideChecked.set(false);
                      return;
                    }
                    hideChecked.set(true);
                    props.onHideVersion?.(version());
                    dismiss();
                  }}
                />
              </View>
              <Button
                label={t("components.highlights_dialog.dismiss")}
                icon="check"
                size="sm"
                accessibilityLabel={t(
                  "components.highlights_dialog.dismiss_accessible",
                )}
                onPress={dismiss}
              />
            </DialogFooter>
          </View>
        </View>
      </ModalDialog>
    </If>
  );
}

import { cleanup, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import {
  Badge,
  Button,
  CodeText,
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Input,
  Kbd,
  NoticeBanner,
  Spinner,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

export type SideQuestionState = "asking" | "answered" | "failed";

export interface SideQuestionSheetProps {
  open: Readable<boolean>;
  question: Readable<string>;
  answer?: Readable<string>;
  state?: Readable<SideQuestionState>;
  error?: Readable<string | null>;
  draft?: Readable<string>;
  onOpenChange?: (open: boolean) => void;
  onAsk?: (question: string) => void;
  onRetry?: () => void;
  onCopy?: (text: string) => void;
}

export function SideQuestionSheet(props: SideQuestionSheetProps) {
  const open = () => read(props.open);
  const question = () => read(props.question);
  const answer = () => read(props.answer ?? "");
  const state = () => read(props.state ?? "asking");
  const error = () => read(props.error ?? null);
  const initialDraft = read(props.draft ?? "");
  const draft = signal(initialDraft);
  const copied = signal(false);
  let copyTimer: number | null = null;
  cleanup(() => {
    if (copyTimer !== null) {
      clearTimeout(copyTimer);
    }
  });
  const copyAnswer = () => {
    if (state() !== "answered" || answer().length === 0) {
      return;
    }
    props.onCopy?.(answer());
    copied.set(true);
    if (copyTimer !== null) {
      clearTimeout(copyTimer);
    }
    copyTimer = setTimeout(() => copied.set(false), 1600);
  };
  const submit = () => {
    const text = draft().trim();
    if (text.length === 0 || state() === "asking") {
      return;
    }
    props.onAsk?.(text);
    draft.set("");
  };
  const stateLabel = () => {
    switch (state()) {
      case "asking":
        return t("components.side_question_sheet.state.asking");
      case "answered":
        return t("components.side_question_sheet.state.answered");
      case "failed":
        return t("components.side_question_sheet.state.failed");
    }
  };

  return (
    <Dialog
      open={open()}
      onOpenChange={(event) => props.onOpenChange?.(event.open)}
    >
      <DialogContent showCloseButton={false} class="max-w-panel">
        <View
          testID="side-question-sheet"
          class="flex w-full min-w-0 flex-col"
          onKeyDown={(event) => {
            if (event.isComposing || event.modifiers.control || event.modifiers.platform) {
              return;
            }
            if (event.key.toLowerCase() === "c" && state() === "answered") {
              copyAnswer();
            }
          }}
        >
          <DialogHeader>
            <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
              <DialogTitle text={stateLabel()} />
              <Badge
                label={t("components.side_question_sheet.badge_btw")}
                variant="outline"
              />
              <Badge
                label={t("components.side_question_sheet.badge_no_history")}
                variant="secondary"
              />
            </View>
            <DialogDescription
              text={t("components.side_question_sheet.description")}
            />
          </DialogHeader>
          <DialogBody
            testID="side-question-body"
            size="md"
            accessibilityLabel={t(
              "components.side_question_sheet.body_accessibility",
            )}
          >
            <View class="flex w-full min-w-0 flex-col gap-3">
              <View class="flex w-full min-w-0 flex-col gap-1 border-l-2 border-l-primary bg-secondary px-3 py-2">
                <Text class="font-mono text-meta font-bold text-muted-foreground">
                  {t("components.side_question_sheet.question_marker")}
                </Text>
                <Text class="font-mono text-body leading-relaxed text-foreground">
                  {question()}
                </Text>
              </View>

              <If when={state() === "asking"}>
                <View class="flex w-full min-w-0 flex-row items-center gap-2 bg-card px-3 py-4">
                  <Spinner
                    variant="matrix"
                    size="sm"
                    label={t("components.side_question_sheet.reading_context")}
                    accessibilityLabel={t(
                      "components.side_question_sheet.reading_context",
                    )}
                  />
                  <Text class="font-mono text-meta text-muted-foreground">
                    {t("components.side_question_sheet.asking_note")}
                  </Text>
                </View>
              </If>

              <If when={state() === "answered"}>
                <View
                  testID="side-question-answer"
                  class="flex w-full min-w-0 flex-col gap-2 bg-card p-3"
                >
                  <CodeText
                    text={answer()}
                    selectable
                    wrap
                    accessibilityLabel={t(
                      "components.side_question_sheet.answer_accessibility",
                    )}
                    class="w-full text-body"
                  />
                  <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-t border-border pt-2">
                    <Kbd label="C" />
                    <Text class="font-mono text-meta text-muted-foreground">
                      {t("components.side_question_sheet.copy_full_text")}
                    </Text>
                    <If when={copied()}>
                      <Text class="font-mono text-meta font-bold text-accent-foreground">
                        {t("components.side_question_sheet.copied")}
                      </Text>
                    </If>
                    <View class="flex-1" />
                    <Button
                      label={t("components.side_question_sheet.copy_full_text")}
                      variant="outline"
                      size="xs"
                      icon="copy"
                      disabled={answer().length === 0}
                      accessibilityLabel={t(
                        "components.side_question_sheet.copy_answer_accessibility",
                      )}
                      onPress={copyAnswer}
                    />
                  </View>
                </View>
              </If>

              <If when={state() === "failed"}>
                <NoticeBanner
                  tone="danger"
                  title={t("components.side_question_sheet.failed_title")}
                  body={
                    error() ??
                    t("components.side_question_sheet.failed_body_fallback")
                  }
                  accessibilityLabel={t(
                    "components.side_question_sheet.failed_accessibility",
                  )}
                />
                <View class="flex w-full min-w-0 flex-row items-center gap-2">
                  <Button
                    label={t("components.side_question_sheet.retry")}
                    variant="outline"
                    size="sm"
                    icon="refresh"
                    disabled={props.onRetry === undefined}
                    accessibilityLabel={t(
                      "components.side_question_sheet.retry_accessibility",
                    )}
                    onPress={props.onRetry}
                  />
                  <If when={props.onRetry === undefined}>
                    <Text class="font-mono text-meta text-muted-foreground">
                      {t("components.side_question_sheet.retry_unavailable")}
                    </Text>
                  </If>
                </View>
              </If>
            </View>
          </DialogBody>
          <DialogFooter>
            <View class="flex w-full min-w-0 flex-col gap-1">
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                <Input
                  testID="side-question-input"
                  value={draft()}
                  placeholder={t(
                    "components.side_question_sheet.input_placeholder",
                  )}
                  accessibilityLabel={t(
                    "components.side_question_sheet.input_accessibility",
                  )}
                  autoCorrect={false}
                  submitBehavior="submit"
                  class="min-w-0 flex-1"
                  onChange={(event) => draft.set(event.value)}
                  onSubmit={submit}
                />
                <Button
                  label={t("components.side_question_sheet.submit")}
                  variant="outline"
                  size="sm"
                  icon="send"
                  disabled={
                    props.onAsk === undefined ||
                    draft().trim().length === 0 ||
                    state() === "asking"
                  }
                  accessibilityLabel={t(
                    "components.side_question_sheet.submit_accessibility",
                  )}
                  onPress={submit}
                />
                <Button
                  label={t("components.side_question_sheet.close")}
                  icon="close"
                  variant="ghost"
                  size="sm"
                  accessibilityLabel={t(
                    "components.side_question_sheet.close_accessibility",
                  )}
                  onPress={() => props.onOpenChange?.(false)}
                />
              </View>
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                <Text class="font-mono text-meta text-muted-foreground">
                  {t("components.side_question_sheet.badge_btw")}
                </Text>
                <Text class="font-mono text-meta text-muted-foreground">
                  {t("components.side_question_sheet.footer_note")}
                </Text>
                <If when={props.onAsk === undefined}>
                  <Text class="font-mono text-meta text-destructive">
                    {t("components.side_question_sheet.no_callback_error")}
                  </Text>
                </If>
              </View>
            </View>
          </DialogFooter>
        </View>
      </DialogContent>
    </Dialog>
  );
}

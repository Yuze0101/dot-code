import { cleanup, signal, Text, View } from "nsh";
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
        return "SIDE QUESTION · 进行中";
      case "answered":
        return "SIDE QUESTION · 已回答";
      case "failed":
        return "SIDE QUESTION · 失败";
    }
  };

  return (
    <Dialog
      open={open()}
      onOpenChange={(event) => props.onOpenChange?.(event.open)}
    >
      <DialogContent showCloseButton={false} class="max-w-[680px]">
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
              <Badge label=":: btw" variant="outline" />
              <Badge label="不写入会话历史" variant="secondary" />
            </View>
            <DialogDescription text="侧问在当前会话之外读取上下文并作答，不会中断主轮次，也不会写回会话历史。" />
          </DialogHeader>
          <DialogBody
            testID="side-question-body"
            size="md"
            accessibilityLabel="侧问内容"
          >
            <View class="flex w-full min-w-0 flex-col gap-3">
              <View class="flex w-full min-w-0 flex-col gap-1 border-l-2 border-l-primary bg-secondary px-3 py-2">
                <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                  :: QUESTION
                </Text>
                <Text class="font-mono text-[13px] leading-relaxed text-foreground">
                  {question()}
                </Text>
              </View>

              <If when={state() === "asking"}>
                <View class="flex w-full min-w-0 flex-row items-center gap-2 bg-card px-3 py-4">
                  <Spinner
                    variant="matrix"
                    size="sm"
                    label="正在读取上下文"
                    accessibilityLabel="正在读取上下文"
                  />
                  <Text class="font-mono text-[11px] text-muted-foreground">
                    :: 主线程继续运行 · 回答不会写入会话历史
                  </Text>
                </View>
              </If>

              <If when={state() === "answered"}>
                <View
                  testID="side-question-answer"
                  class="flex w-full min-w-0 flex-col gap-2 bg-card px-3 py-3"
                >
                  <CodeText
                    text={answer()}
                    selectable
                    wrap
                    accessibilityLabel="侧问回答"
                    class="w-full text-[13px]"
                  />
                  <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-t border-border pt-2">
                    <Kbd label="C" />
                    <Text class="font-mono text-[11px] text-muted-foreground">
                      复制全文
                    </Text>
                    <If when={copied()}>
                      <Text class="font-mono text-[11px] font-bold text-primary">
                        [OK] 已复制
                      </Text>
                    </If>
                    <View class="flex-1" />
                    <Button
                      label="复制全文"
                      variant="outline"
                      size="xs"
                      icon="copy"
                      disabled={answer().length === 0}
                      accessibilityLabel="复制回答全文"
                      onPress={copyAnswer}
                    />
                  </View>
                </View>
              </If>

              <If when={state() === "failed"}>
                <NoticeBanner
                  tone="danger"
                  title="SIDE QUESTION FAILED"
                  body={error() ?? "侧问失败，主轮次未受影响。"}
                  accessibilityLabel="侧问失败"
                />
                <View class="flex w-full min-w-0 flex-row items-center gap-2">
                  <Button
                    label="重试"
                    variant="outline"
                    size="sm"
                    icon="refresh"
                    disabled={props.onRetry === undefined}
                    accessibilityLabel="重试侧问"
                    onPress={props.onRetry}
                  />
                  <If when={props.onRetry === undefined}>
                    <Text class="font-mono text-[11px] text-muted-foreground">
                      宿主未提供重试回调。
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
                  placeholder="再问一个侧问..."
                  accessibilityLabel="侧问输入"
                  autoCorrect={false}
                  submitBehavior="submit"
                  class="min-w-0 flex-1"
                  onChange={(event) => draft.set(event.value)}
                  onSubmit={submit}
                />
                <Button
                  label="提问"
                  variant="outline"
                  size="sm"
                  icon="send"
                  disabled={
                    props.onAsk === undefined ||
                    draft().trim().length === 0 ||
                    state() === "asking"
                  }
                  accessibilityLabel="提交侧问"
                  onPress={submit}
                />
                <Button
                  label="关闭"
                  variant="ghost"
                  size="sm"
                  accessibilityLabel="关闭侧问"
                  onPress={() => props.onOpenChange?.(false)}
                />
              </View>
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                <Text class="font-mono text-[11px] text-muted-foreground">
                  :: btw
                </Text>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  Esc 关闭不打断主轮次 · 不写入会话历史
                </Text>
                <If when={props.onAsk === undefined}>
                  <Text class="font-mono text-[11px] text-destructive">
                    [ERR] 宿主未提供侧问回调，输入已禁用。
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

import { effect, keymap, signal, Text, View } from "nsh";
import { Button, Textarea } from "nsh-glyph";
import { read, type Readable } from "./shared";

export interface CommitView {
  isRepo?: boolean;
  notRepoReason?: string | null;
  stagedCount: number;
  additions: number;
  deletions: number;
  unstagedCount?: number;
  conflict?: boolean;
  submitting?: boolean;
  error?: string | null;
  notice?: string | null;
  canUndo?: boolean;
  undoExpired?: boolean;
  undoReason?: string | null;
}

export interface CommitBoxProps {
  view: Readable<CommitView>;
  message?: Readable<string>;
  onMessageChange?: (value: string) => void;
  onSubmit?: (message: string) => void;
  onUndo?: () => void;
  onUnstage?: () => void;
  onViewUnstaged?: () => void;
}

export function CommitBox(props: CommitBoxProps) {
  const view = () => read(props.view);
  const ownMessage = signal("");
  const message = () => read(props.message ?? ownMessage());
  const focused = signal(false);
  const firstLine = () => message().split("\n")[0] ?? "";
  const overlong = () => firstLine().length > 72;
  const submitting = () => view().submitting === true;
  const isRepo = () => view().isRepo !== false;
  const blockedReason = () => {
    if (!isRepo()) {
      return view().notRepoReason ?? "当前目录不是 Git 仓库";
    }
    if (view().conflict === true) {
      return "有未解决的冲突，先解决后再提交";
    }
    if (view().stagedCount <= 0) {
      return "没有已暂存的改动，暂存改动后可提交";
    }
    if (message().trim().length === 0) {
      return "请输入提交信息";
    }
    if (submitting()) {
      return "提交中，请稍候";
    }
    return null;
  };
  const setMessage = (value: string) => {
    if (props.message === undefined) {
      ownMessage.set(value);
    }
    props.onMessageChange?.(value);
  };
  const submit = () => {
    if (blockedReason() !== null) {
      return;
    }
    props.onSubmit?.(message().trim());
  };
  effect(() =>
    keymap.bind(
      "mod+enter",
      () => {
        if (focused()) {
          submit();
        }
      },
      { when: "always" },
    ),
  );

  return (
    <View testID="commit-box" class="flex w-full min-w-0 flex-col">
      <If when={!isRepo()}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-t border-b border-border px-1 py-2">
          <Text class="font-mono text-[11px] font-bold text-foreground">
            提交
          </Text>
          <Button
            label="提交"
            variant="default"
            size="sm"
            disabled
            accessibilityLabel="提交不可用"
            accessibilityHint={blockedReason() ?? undefined}
          />
          <Text class="font-mono text-[11px] text-muted-foreground">
            {blockedReason() ?? ""}
          </Text>
        </View>
      </If>

      <If when={isRepo()}>
        <View class="flex w-full min-w-0 flex-col gap-2 border-t border-b border-border px-1 py-2">
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
            <Text class="font-mono text-[13px] font-bold text-foreground">
              提交
            </Text>
            <Text class="font-mono text-[11px] tabular-nums text-muted-foreground">
              {`${view().stagedCount} 个文件已暂存`}
            </Text>
            <Text class="font-mono text-[11px] tabular-nums text-primary">
              {`+${view().additions}`}
            </Text>
            <Text class="font-mono text-[11px] tabular-nums text-destructive">
              {`−${view().deletions}`}
            </Text>
            <If when={props.onUnstage !== undefined && view().stagedCount > 0}>
              <Button
                label="取消暂存"
                variant="ghost"
                size="xs"
                disabled={submitting()}
                accessibilityLabel="取消全部暂存"
                onPress={props.onUnstage}
              />
            </If>
          </View>

          <Textarea
            value={message()}
            placeholder="提交信息（首行 ≤ 72 字）"
            disabled={submitting()}
            invalid={overlong() || view().conflict === true}
            accessibilityLabel="提交信息"
            class="w-full min-h-20"
            onFocus={() => focused.set(true)}
            onBlur={() => focused.set(false)}
            onChange={(event) => setMessage(event.value)}
          />
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
            <If when={firstLine().length > 0}>
              <Text
                class={`font-mono text-[11px] tabular-nums ${
                  overlong() ? "text-destructive" : "text-muted-foreground"
                }`}
              >
                {`${firstLine().length}/72`}
              </Text>
            </If>
            <If when={overlong()}>
              <Text class="font-mono text-[11px] text-destructive">
                {`[!] 首行过长（${firstLine().length}/72），不会截断，请自行精简`}
              </Text>
            </If>
            <View class="flex-1" />
            <Text class="font-mono text-[11px] text-muted-foreground">
              Ctrl/Cmd+Enter 提交
            </Text>
          </View>

          <If when={(view().unstagedCount ?? 0) > 0}>
            <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 border-l-primary bg-card px-2 py-1.5">
              <Text class="shrink-0 font-mono text-[11px] font-bold text-primary">
                [~]
              </Text>
              <Text class="min-w-0 flex-1 font-mono text-[11px] text-foreground">
                {`还有 ${view().unstagedCount ?? 0} 个未暂存文件，不会包含在本次提交中`}
              </Text>
              <Button
                label="查看"
                variant="ghost"
                size="xs"
                icon="eye"
                disabled={props.onViewUnstaged === undefined}
                accessibilityLabel="查看未暂存改动"
                accessibilityHint={
                  props.onViewUnstaged === undefined
                    ? "宿主未提供查看回调"
                    : undefined
                }
                onPress={props.onViewUnstaged}
              />
              <If when={props.onViewUnstaged === undefined}>
                <Text class="font-mono text-[10px] text-muted-foreground">
                  查看不可用：宿主未提供回调
                </Text>
              </If>
            </View>
          </If>

          <If when={view().conflict === true}>
            <Text class="font-mono text-[11px] text-destructive">
              [!] 有未解决的冲突，先解决后再提交
            </Text>
          </If>

          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
            <Button
              label={submitting() ? "[~] 提交中…" : "提交"}
              variant="default"
              size="sm"
              icon="git-commit"
              disabled={blockedReason() !== null}
              accessibilityLabel="提交"
              accessibilityHint={blockedReason() ?? undefined}
              onPress={submit}
            />
            <If when={blockedReason() !== null && !submitting()}>
              <Text class="font-mono text-[11px] text-muted-foreground">
                {blockedReason() ?? ""}
              </Text>
            </If>
          </View>

          <If when={(view().error ?? "").length > 0}>
            <Text class="w-full font-mono text-[11px] text-destructive">
              {`[!] ${view().error ?? ""}`}
            </Text>
          </If>

          <If when={(view().notice ?? "").length > 0}>
            <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-t border-border pt-2">
              <Text class="font-mono text-[11px] font-bold text-primary">
                {`[OK] ${view().notice ?? ""}`}
              </Text>
              <View class="flex-1" />
              <If when={view().canUndo === true && props.onUndo !== undefined}>
                <Button
                  label="撤销提交"
                  variant="outline"
                  size="xs"
                  icon="undo"
                  accessibilityLabel="撤销提交"
                  onPress={props.onUndo}
                />
              </If>
              <If when={view().canUndo !== true || props.onUndo === undefined}>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  {view().undoExpired === true
                    ? "撤销已过期"
                    : `撤销不可用 · ${
                        view().undoReason ?? "宿主未提供撤销回调"
                      }`}
                </Text>
              </If>
            </View>
          </If>
        </View>
      </If>
    </View>
  );
}

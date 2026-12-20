import { linkedSignal, signal, Text, View } from "nsh";
import {
  Button,
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Input,
  RadioGroup,
  RadioGroupItem,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

export type ForkScope = "all" | "from_message";
export type ForkDestination = "current" | "worktree";

export interface ForkRequest {
  scope: ForkScope;
  name: string;
  destination: ForkDestination;
}

export interface SessionForkDialogProps {
  open: Readable<boolean>;
  message?: Readable<string | null>;
  defaultName?: Readable<string>;
  isGitRepo?: Readable<boolean>;
  worktreeReason?: Readable<string | null>;
  submitting?: Readable<boolean>;
  error?: Readable<string | null>;
  onOpenChange?: (open: boolean) => void;
  onSubmit?: (request: ForkRequest) => void;
}

export function SessionForkDialog(props: SessionForkDialogProps) {
  const open = () => read(props.open);
  const message = () => (read(props.message ?? null) ?? "").trim();
  const submitting = () => read(props.submitting ?? false);
  const error = () => read(props.error ?? null);
  const isGitRepo = () => read(props.isGitRepo ?? true);
  const worktreeReason = () =>
    read(props.worktreeReason ?? null) ?? "当前目录不是 Git 仓库";
  const scope = linkedSignal<ForkScope>(() => {
    open();
    return "from_message";
  });
  const name = linkedSignal<string>(() => {
    open();
    return read(props.defaultName ?? "new-session");
  });
  const destination = linkedSignal<ForkDestination>(() => {
    open();
    return "current";
  });
  const showFull = signal(false);
  const nameEmpty = () => name().trim().length === 0;
  const effectiveDestination = () =>
    !isGitRepo() && destination() === "worktree" ? "current" : destination();
  const submit = () => {
    if (nameEmpty() || submitting()) {
      return;
    }
    props.onSubmit?.({
      scope: scope(),
      name: name().trim(),
      destination: effectiveDestination(),
    });
  };

  return (
    <Dialog
      open={open() && message().length > 0}
      onOpenChange={(event) => props.onOpenChange?.(event.open)}
    >
      <DialogContent showCloseButton={false} class="max-w-[620px]">
        <View testID="session-fork-dialog" class="flex w-full min-w-0 flex-col gap-3">
          <DialogHeader>
            <DialogTitle text="从这条消息分叉" />
            <DialogDescription text="选择范围、名称与落点；创建成功后由宿主打开新标签。" />
          </DialogHeader>
          <DialogBody size="md" accessibilityLabel="分叉对话选项">
            <View class="flex w-full min-w-0 flex-col gap-3">
              <View class="flex w-full min-w-0 flex-col gap-1 border-l-2 border-l-border bg-secondary px-3 py-2">
                <View class="flex w-full min-w-0 flex-row items-center gap-2">
                  <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">
                    {message().replace(/\s+/g, " ")}
                  </Text>
                  <Button
                    label={showFull() ? "收起" : "查看全文"}
                    variant="ghost"
                    size="xs"
                    accessibilityLabel={showFull() ? "收起源消息" : "查看源消息全文"}
                    onPress={() => showFull.set(!showFull())}
                  />
                </View>
                <If when={showFull()}>
                  <Text class="w-full font-mono text-[11px] leading-relaxed text-foreground">
                    {message()}
                  </Text>
                </If>
              </View>

              <View class="flex w-full min-w-0 flex-col gap-1">
                <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                  :: 分叉范围
                </Text>
                <RadioGroup
                  value={scope()}
                  accessibilityLabel="分叉范围"
                  onValueChange={(event) =>
                    scope.set(event.value as ForkScope)
                  }
                >
                  <RadioGroupItem
                    value="all"
                    label="含此前全部轮次"
                    disabled={submitting()}
                  >
                    <Text class="font-mono text-[11px] font-normal text-muted-foreground">
                      保留此前全部对话历史后再分叉
                    </Text>
                  </RadioGroupItem>
                  <RadioGroupItem
                    value="from_message"
                    label="从这条消息起"
                    disabled={submitting()}
                  >
                    <Text class="font-mono text-[11px] font-normal text-muted-foreground">
                      只带这条消息作为新会话起点
                    </Text>
                  </RadioGroupItem>
                </RadioGroup>
              </View>

              <View class="flex w-full min-w-0 flex-col gap-1">
                <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                  :: 新会话名
                </Text>
                <Input
                  value={name()}
                  placeholder={read(props.defaultName ?? "new-session")}
                  disabled={submitting()}
                  invalid={nameEmpty()}
                  accessibilityLabel="新会话名"
                  onChange={(event) => name.set(event.value)}
                />
                <If when={nameEmpty()}>
                  <Text class="font-mono text-[11px] text-destructive">
                    [!] 名称不能为空
                  </Text>
                </If>
              </View>

              <View class="flex w-full min-w-0 flex-col gap-1">
                <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                  :: 落点
                </Text>
                <RadioGroup
                  value={effectiveDestination()}
                  accessibilityLabel="分叉落点"
                  onValueChange={(event) =>
                    destination.set(event.value as ForkDestination)
                  }
                >
                  <RadioGroupItem
                    value="current"
                    label="当前目录"
                    disabled={submitting()}
                  />
                  <RadioGroupItem
                    value="worktree"
                    label="新工作树"
                    disabled={submitting() || !isGitRepo()}
                  />
                </RadioGroup>
                <If when={!isGitRepo()}>
                  <Text class="font-mono text-[11px] text-muted-foreground">
                    {`新工作树不可用 · ${worktreeReason()}`}
                  </Text>
                </If>
              </View>

              <If when={(error() ?? "").length > 0}>
                <Text class="w-full font-mono text-[11px] text-destructive">
                  {`[!] ${error() ?? ""}`}
                </Text>
              </If>
            </View>
          </DialogBody>
          <DialogFooter>
            <Button
              label="取消"
              variant="ghost"
              size="sm"
              disabled={submitting()}
              accessibilityLabel="取消分叉"
              onPress={() => props.onOpenChange?.(false)}
            />
            <Button
              label={submitting() ? "[~] 创建中…" : "创建分叉"}
              variant="default"
              size="sm"
              disabled={submitting() || nameEmpty()}
              accessibilityLabel="创建分叉"
              accessibilityHint={
                nameEmpty() ? "请输入新会话名" : undefined
              }
              onPress={submit}
            />
          </DialogFooter>
        </View>
      </DialogContent>
    </Dialog>
  );
}

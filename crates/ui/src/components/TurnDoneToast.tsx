import { Text, View } from "nsh";
import {
  Button,
  Toast,
  ToastHost,
  type ToastTone,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

export type TurnDoneKind = "completed" | "failed" | "needs_you";

export interface TurnDoneNotice {
  id: string;
  sessionId: string;
  sessionName: string;
  kind: TurnDoneKind;
  summary: string;
  result?: string | null;
  at?: number;
}

export interface TurnDoneToastProps {
  notices: Readable<TurnDoneNotice[]>;
  activeSessionId?: Readable<string | null>;
  foreground?: Readable<boolean>;
  durationMs?: number;
  maxVisible?: number;
  onOpen?: (notice: TurnDoneNotice) => void;
  onMarkRead?: (notice: TurnDoneNotice) => void;
  onGoApprove?: (notice: TurnDoneNotice) => void;
  onDismiss?: (notice: TurnDoneNotice) => void;
}

function kindTone(kind: TurnDoneKind): ToastTone {
  switch (kind) {
    case "completed":
      return "success";
    case "failed":
      return "danger";
    case "needs_you":
      return "warning";
  }
}

function kindTitle(kind: TurnDoneKind): string {
  switch (kind) {
    case "completed":
      return "[OK] 会话完成";
    case "failed":
      return "[!] 会话失败";
    case "needs_you":
      return "[~] 需要你";
  }
}

export function TurnDoneToast(props: TurnDoneToastProps) {
  const durationMs = props.durationMs ?? 10000;
  const maxVisible = props.maxVisible ?? 3;
  const foreground = () => read(props.foreground ?? false);
  const activeSessionId = () => read(props.activeSessionId ?? null);
  const visibleNotices = () => {
    if (foreground()) {
      return [];
    }
    const active = activeSessionId();
    const latest = new Map<string, TurnDoneNotice>();
    for (const notice of read(props.notices)) {
      if (active !== null && notice.sessionId === active) {
        continue;
      }
      latest.delete(notice.sessionId);
      latest.set(notice.sessionId, notice);
    }
    const list = Array.from(latest.values());
    return list.length > maxVisible ? list.slice(list.length - maxVisible) : list;
  };
  const openNotice = (notice: TurnDoneNotice) => {
    if (notice.kind === "needs_you" && props.onGoApprove !== undefined) {
      props.onGoApprove(notice);
    } else {
      props.onOpen?.(notice);
    }
    props.onMarkRead?.(notice);
  };

  return (
    <View testID="turn-done-toast" class="w-full min-w-0">
      <If when={visibleNotices().length > 0}>
        <ToastHost placement="bottomRight">
          {visibleNotices().map((notice) => (
            <Toast
              testID={`turn-done-toast-${notice.sessionId}`}
              title={`${notice.sessionName} · ${kindTitle(notice.kind)}`}
              description={`${notice.summary}${
                (notice.result ?? "").length > 0 ? ` · ${notice.result}` : ""
              }`}
              tone={kindTone(notice.kind)}
              duration={durationMs}
              closable
              action={
                <View class="flex flex-row flex-wrap items-center gap-1">
                  <Button
                    label={
                      notice.kind === "needs_you" && props.onGoApprove !== undefined
                        ? "去审批"
                        : "打开"
                    }
                    variant={
                      notice.kind === "needs_you" ? "default" : "outline"
                    }
                    size="xs"
                    accessibilityLabel={
                      notice.kind === "needs_you"
                        ? `去处理 ${notice.sessionName} 的审批`
                        : `打开会话 ${notice.sessionName}`
                    }
                    onPress={() => openNotice(notice)}
                  />
                  <Button
                    label="标为已读"
                    variant="ghost"
                    size="xs"
                    accessibilityLabel={`将 ${notice.sessionName} 标记为已读`}
                    onPress={() => props.onMarkRead?.(notice)}
                  />
                </View>
              }
              onTimeout={() => props.onDismiss?.(notice)}
              onClose={() => props.onDismiss?.(notice)}
              onDismissRequest={() => props.onDismiss?.(notice)}
            />
          ))}
        </ToastHost>
      </If>
      <If when={foreground()}>
        <Text class="font-mono text-[11px] text-muted-foreground">
          前台不弹通知；离开会话后，同一会话仅保留最新一条。
        </Text>
      </If>
    </View>
  );
}

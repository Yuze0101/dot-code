import { Text, View } from "nsh";
import {
  Badge,
  Button,
  CodeText,
  CommandMeta,
  type CommandMetaStatus,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

export type JobStatus =
  | "running"
  | "backgrounded"
  | "completed"
  | "failed"
  | "timed_out"
  | "cancelled";

export interface JobView {
  id: string;
  command: string;
  description?: string | null;
  cwd?: string | null;
  port?: string | null;
  duration?: string | null;
  status: JobStatus;
  exitCode?: number | null;
  outputTail?: string[] | null;
  outputPath?: string | null;
  timeoutHint?: string | null;
}

export interface JobRowProps {
  job: Readable<JobView>;
  onBackground?: () => void;
  onKill?: () => void;
  onViewOutput?: () => void;
}

function commandStatus(status: JobStatus): CommandMetaStatus {
  switch (status) {
    case "running":
      return "running";
    case "backgrounded":
      return "backgrounded";
    case "completed":
      return "completed";
    case "failed":
      return "failed";
    case "timed_out":
      return "timedOut";
    case "cancelled":
      return "cancelled";
  }
}

function statusText(status: JobStatus): string {
  switch (status) {
    case "running":
      return "运行中";
    case "backgrounded":
      return "已后台化";
    case "completed":
      return "已完成";
    case "failed":
      return "失败";
    case "timed_out":
      return "已超时";
    case "cancelled":
      return "已取消";
  }
}

export function JobRow(props: JobRowProps) {
  const job = () => read(props.job);
  const background = () =>
    job().status === "backgrounded" || job().status === "running";
  const tail = () => (job().outputTail ?? []).slice(-5);
  const description = () => {
    const parts: string[] = [];
    if ((job().description ?? "").length > 0) {
      parts.push(job().description ?? "");
    }
    if ((job().port ?? "").length > 0) {
      parts.push(`:${job().port}`);
    }
    return parts.join(" · ");
  };
  const exitCode = () => {
    if (job().exitCode !== undefined) {
      return job().exitCode ?? null;
    }
    if (job().status === "completed") {
      return 0;
    }
    return null;
  };

  return (
    <View testID={`job-row-${job().id}`} class="flex w-full min-w-0 flex-col">
      <CommandMeta
        description={description().length > 0 ? description() : job().command}
        command={job().command}
        cwd={job().cwd ?? null}
        duration={job().duration ?? null}
        status={commandStatus(job().status)}
        exitCode={exitCode()}
        background={background()}
        backgroundKey="Ctrl+B"
        onBackground={props.onBackground}
        onKill={props.onKill}
        onViewOutput={props.onViewOutput}
      />
      <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 px-3 py-1.5">
        <If when={job().status === "backgrounded"}>
          <Badge label="[BG] 已后台化" variant="accent" />
        </If>
        <If when={job().status === "timed_out"}>
          <Text class="font-mono text-[11px] text-primary">
            {job().timeoutHint ?? "已超时 · 可移入后台并继续"}
          </Text>
        </If>
        <Text class="font-mono text-[11px] text-muted-foreground">
          {`${statusText(job().status)} · 输出仅保存在本机，不自动写入模型上下文`}
        </Text>
        <View class="flex-1" />
        <If
          when={
            props.onViewOutput !== undefined &&
            (job().status === "completed" || job().status === "failed")
          }
        >
          <Button
            label="查看日志"
            variant="ghost"
            size="xs"
            icon="terminal"
            accessibilityLabel="查看任务日志"
            onPress={props.onViewOutput}
          />
        </If>
      </View>
      <If when={(job().status === "failed" || job().status === "cancelled") && tail().length > 0}>
        <View class="flex w-full min-w-0 flex-col gap-1 bg-secondary px-3 py-2">
          <Text class="font-mono text-[11px] font-bold text-destructive">
            {job().status === "failed"
              ? "[!] 最后 5 行输出"
              : "/ 最后 5 行输出"}
          </Text>
          <CodeText
            text={tail().join("\n")}
            selectable
            wrap
            accessibilityLabel="任务最后五行输出"
          />
        </View>
      </If>
    </View>
  );
}

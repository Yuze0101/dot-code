import { Text, View } from "nsh";
import { t } from "nsh/i18n";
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
      return t("components.job_row.status.running");
    case "backgrounded":
      return t("components.job_row.status.backgrounded");
    case "completed":
      return t("components.job_row.status.completed");
    case "failed":
      return t("components.job_row.status.failed");
    case "timed_out":
      return t("components.job_row.status.timed_out");
    case "cancelled":
      return t("components.job_row.status.cancelled");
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
      <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 px-3 py-2">
        <If when={job().status === "backgrounded"}>
          <Badge
            label={t("components.job_row.background_badge")}
            variant="accent"
          />
        </If>
        <If when={job().status === "timed_out"}>
          <Text class="font-mono text-meta text-accent-foreground">
            {job().timeoutHint ?? t("components.job_row.timeout_hint")}
          </Text>
        </If>
        <Text class="font-mono text-meta text-muted-foreground">
          {t("components.job_row.status_note", {
            status: statusText(job().status),
          })}
        </Text>
        <View class="flex-1" />
        <If
          when={
            props.onViewOutput !== undefined &&
            (job().status === "completed" || job().status === "failed")
          }
        >
          <Button
            label={t("components.job_row.view_logs")}
            variant="ghost"
            size="xs"
            icon="terminal"
            accessibilityLabel={t("components.job_row.view_logs_accessibility")}
            onPress={props.onViewOutput}
          />
        </If>
      </View>
      <If when={(job().status === "failed" || job().status === "cancelled") && tail().length > 0}>
        <View class="flex w-full min-w-0 flex-col gap-1 bg-secondary px-3 py-2">
          <Text class="font-mono text-meta font-bold text-destructive">
            {job().status === "failed"
              ? t("components.job_row.tail_failed")
              : t("components.job_row.tail_cancelled")}
          </Text>
          <CodeText
            text={tail().join("\n")}
            selectable
            wrap
            accessibilityLabel={t("components.job_row.tail_accessibility")}
          />
        </View>
      </If>
    </View>
  );
}

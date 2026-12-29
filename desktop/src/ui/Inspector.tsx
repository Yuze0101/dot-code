import { Text, View } from "nsh";
import {
  ToneBadge,
  ToneDiffViewer,
  ToneEmptyState,
  ToneScrollArea,
  ToneTabs,
  type ToneDiffFile,
  type ToneDiffHunk,
  type ToneDiffLine,
  type ToneTabItem,
} from "nsh-tone";
import {
  connection,
  sessionContextTokens,
  sessionContextWindow,
  sessionCwd,
  sessionEdits,
  sessionEffort,
  sessionJobs,
  sessionModel,
  sessionTitle,
} from "../store/session";
import { activeEditFile, inspectorTab } from "../store/ui";
import type { EditFile, WireJob } from "../model/types";
import { ink, muted, borderSubtle } from "../tokens";

function parseDiffFile(edit: EditFile): ToneDiffFile {
  const hunks: ToneDiffHunk[] = [];
  let header: string | null = null;
  let lines: ToneDiffLine[] = [];
  let oldLine = 0;
  let newLine = 0;
  const flush = () => {
    if (header !== null) hunks.push({ id: edit.path + ":" + hunks.length, header, lines });
  };
  for (const raw of edit.diff.split("\n")) {
    if (raw.startsWith("@@")) {
      flush();
      header = raw;
      lines = [];
      const match = raw.match(/@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/);
      oldLine = match ? Number(match[1]) : 1;
      newLine = match ? Number(match[2]) : 1;
      continue;
    }
    if (header === null) continue;
    if (raw.startsWith("+++") || raw.startsWith("---") || raw.startsWith("\\")) continue;
    if (raw.startsWith("+")) {
      lines.push({ kind: "add", newLine: newLine++, content: raw.slice(1) });
    } else if (raw.startsWith("-")) {
      lines.push({ kind: "del", oldLine: oldLine++, content: raw.slice(1) });
    } else {
      lines.push({
        kind: "context",
        oldLine: oldLine++,
        newLine: newLine++,
        content: raw.startsWith(" ") ? raw.slice(1) : raw,
      });
    }
  }
  flush();
  if (hunks.length === 0 && edit.diff) {
    hunks.push({
      id: edit.path + ":0",
      header: "",
      lines: edit.diff.split("\n").map((raw) => ({
        kind: raw.startsWith("+")
          ? ("add" as const)
          : raw.startsWith("-")
            ? ("del" as const)
            : ("context" as const),
        content: raw.replace(/^[+\- ]/, ""),
      })),
    });
  }
  const parts = edit.path.split("/").filter(Boolean);
  return {
    id: edit.path,
    filename: parts.length ? parts[parts.length - 1] : edit.path,
    hunks,
  };
}

function InfoRow(props: { label: string; value: string }) {
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "flex-start",
        gap: 12,
        paddingVertical: 8,
        borderBottomWidth: 1,
        borderBottomColor: borderSubtle(),
      }}
    >
      <Text style={{ width: 84, fontSize: 12, color: muted() }}>{props.label}</Text>
      <Text style={{ flex: 1, fontSize: 13, color: ink() }}>{props.value}</Text>
    </View>
  );
}

function ChangesPanel() {
  const edits = () => sessionEdits();
  const files = () => edits().map(parseDiffFile);
  if (!edits().length) {
    return (
      <View style={{ paddingTop: 12 }}>
        <ToneEmptyState
          compact
          icon="file-diff"
          title="No changes yet"
          description="File edits from tool calls will appear here as reviewable diffs."
        />
      </View>
    );
  }
  return (
    <View style={{ flex: 1, minHeight: 0, paddingTop: 12 }}>
      <ToneScrollArea padding={0} style={{ flex: 1 }}>
        <ToneDiffViewer
          files={files()}
          activeFileId={activeEditFile() ?? files()[0]?.id}
          onActiveFileChange={(id) => activeEditFile.set(id)}
        />
      </ToneScrollArea>
    </View>
  );
}

function JobsPanel() {
  const jobs = () => sessionJobs();
  if (!jobs().length) {
    return (
      <View style={{ paddingTop: 12 }}>
        <ToneEmptyState
          compact
          icon="terminal"
          title="No background jobs"
          description="Long-running commands and their output show up here."
        />
      </View>
    );
  }
  return (
    <View style={{ paddingTop: 12, gap: 8 }}>
      <Each of={jobs()} key={(job: WireJob) => String(job.id)}>
        {(job) => {
          const current = job();
          return (
            <View
              style={{
                padding: 10,
                gap: 6,
                borderRadius: 10,
                borderWidth: 1,
                borderColor: borderSubtle(),
              }}
            >
              <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
                <ToneBadge
                  label={current.state}
                  tone={
                    current.state === "running"
                      ? "accent"
                      : current.state === "failed"
                        ? "danger"
                        : current.state === "done"
                          ? "success"
                          : "neutral"
                  }
                  size="sm"
                />
                <View style={{ flex: 1 }} />
                <Text style={{ fontSize: 12, color: muted() }}>
                  {current.elapsed_s !== undefined ? current.elapsed_s + "s" : ""}
                </Text>
              </View>
              <Text style={{ fontSize: 12, color: ink() }}>{current.command}</Text>
            </View>
          );
        }}
      </Each>
    </View>
  );
}

function SessionPanel() {
  const tokens = () => sessionContextTokens();
  const window = () => sessionContextWindow();
  return (
    <View style={{ paddingTop: 12, gap: 2 }}>
      <InfoRow label="Thread" value={sessionTitle() || "—"} />
      <InfoRow label="Workspace" value={sessionCwd() || "—"} />
      <InfoRow label="Model" value={sessionModel() || "—"} />
      <InfoRow label="Effort" value={sessionEffort() || "—"} />
      <InfoRow
        label="Context"
        value={
          tokens() !== undefined
            ? (window() ? tokens() + " / " + window() : String(tokens()))
            : "—"
        }
      />
      <InfoRow label="Daemon" value={connection().status === "ready" ? "Online" : connection().status} />
      {connection().home ? <InfoRow label="Home" value={connection().home} /> : null}
    </View>
  );
}

export function Inspector() {
  const items: ToneTabItem[] = [
    { id: "changes", label: "Changes", content: <ChangesPanel /> },
    { id: "jobs", label: "Jobs", content: <JobsPanel /> },
    { id: "session", label: "Session", content: <SessionPanel /> },
  ];

  return (
    <View style={{ flex: 1, minHeight: 0 }}>
      <ToneTabs
        testID="inspector-tabs"
        variant="underline"
        value={inspectorTab()}
        onValueChange={(value) => inspectorTab.set(value)}
        items={items}
        accessibilityLabel="Inspector sections"
        contentStyle={{ flex: 1, minHeight: 0 }}
      />
    </View>
  );
}

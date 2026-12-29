import { computed, View } from "nsh";
import {
  ToneBadge,
  ToneCard,
  ToneDescriptions,
  ToneDiffViewer,
  ToneEmptyState,
  ToneScrollArea,
  ToneTabs,
  type ToneDescriptionItem,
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

function jobTone(state: string) {
  if (state === "running") return "accent" as const;
  if (state === "failed") return "danger" as const;
  if (state === "done") return "success" as const;
  return "neutral" as const;
}

function ChangesPanel() {
  const files = computed(() => sessionEdits().map(parseDiffFile));
  return (
    <View style={{ flex: 1, minHeight: 0, paddingTop: 12 }}>
      {sessionEdits().length === 0 ? (
        <ToneEmptyState
          compact
          icon="file-diff"
          title="No changes yet"
          description="File edits from tool calls will appear here as reviewable diffs."
        />
      ) : (
        <ToneScrollArea padding={0} style={{ flex: 1 }}>
          <ToneDiffViewer
            files={files()}
            activeFileId={activeEditFile() ?? files()[0]?.id}
            onActiveFileChange={(id) => activeEditFile.set(id)}
          />
        </ToneScrollArea>
      )}
    </View>
  );
}

function JobsPanel() {
  const jobs = () => sessionJobs();
  return (
    <View style={{ paddingTop: 12, gap: 8 }}>
      {jobs().length === 0 ? (
        <ToneEmptyState
          compact
          icon="terminal"
          title="No background jobs"
          description="Long-running commands and their output show up here."
        />
      ) : (
        <Each of={jobs()} key={(job: WireJob) => String(job.id)}>
          {(job) => {
            const current = job();
            const meta: string[] = [];
            if (current.pid) meta.push("pid " + current.pid);
            if (current.elapsed_s !== undefined) meta.push(current.elapsed_s + "s");
            if (current.exit_code !== null && current.exit_code !== undefined) {
              meta.push("exit " + current.exit_code);
            }
            return (
              <ToneCard
                variant="outline"
                padding={12}
                icon="terminal"
                title={current.command || "Job " + current.id}
                description={meta.join(" · ") || undefined}
                actions={
                  <ToneBadge label={current.state} tone={jobTone(current.state)} size="sm" />
                }
              />
            );
          }}
        </Each>
      )}
    </View>
  );
}

function SessionPanel() {
  const items = computed<ToneDescriptionItem[]>(() => {
    const tokens = sessionContextTokens();
    const window = sessionContextWindow();
    const list: ToneDescriptionItem[] = [
      { label: "Thread", value: sessionTitle() || "—" },
      {
        label: "Workspace",
        value: sessionCwd() || "—",
        mono: true,
        copyable: Boolean(sessionCwd()),
      },
      { label: "Model", value: sessionModel() || "—", mono: true },
      { label: "Effort", value: sessionEffort() || "—" },
      {
        label: "Context",
        value:
          tokens !== undefined
            ? window
              ? tokens + " / " + window
              : String(tokens)
            : "—",
        mono: true,
      },
      {
        label: "Daemon",
        value: connection().status === "ready" ? "Online" : connection().status,
      },
    ];
    if (connection().home) {
      list.push({ label: "Home", value: connection().home, mono: true, copyable: true });
    }
    return list;
  });
  return (
    <View style={{ paddingTop: 12 }}>
      <ToneDescriptions
        testID="session-info"
        columns={1}
        layout="vertical"
        density="compact"
        bordered={false}
        items={items()}
      />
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

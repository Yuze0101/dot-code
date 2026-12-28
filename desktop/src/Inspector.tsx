import { Text, View } from "nsh";
import {
  ToneDiffViewer,
  ToneIcon,
  ToneListCell,
  ToneScrollArea,
  ToneStatusView,
  ToneTabs,
  type ToneDiffFile,
  type ToneDiffHunk,
  type ToneDiffLine,
  type ToneTabItem,
} from "nsh-tone";
import {
  edits,
  jobs,
  inspectorTab,
  activeEditFile,
  activeTitle,
  activeCwd,
  activeId,
  activeModel,
  activeEffort,
  activeTool,
  contextPercent,
  contextTokens,
  peerAlerts,
  type EditFile,
} from "./state";

function parseDiffFile(edit: EditFile): ToneDiffFile {
  const hunks: ToneDiffHunk[] = [];
  let header: string | null = null;
  let lines: ToneDiffLine[] = [];
  let oldLine = 0;
  let newLine = 0;
  const flush = () => {
    if (header !== null) {
      hunks.push({ id: edit.path + ":" + hunks.length, header, lines });
    }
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
        kind: raw.startsWith("+") ? ("add" as const) : raw.startsWith("-") ? ("del" as const) : ("context" as const),
        content: raw.replace(/^[+\- ]/, ""),
      })),
    });
  }
  const nameParts = edit.path.split("/").filter(Boolean);
  return {
    id: edit.path,
    filename: nameParts.length ? nameParts[nameParts.length - 1] : edit.path,
    hunks,
  };
}

function InfoRow(props: { label: string; value: string }) {
  return (
    <View style={{ flexDirection: "row", alignItems: "flex-start", gap: 12, paddingVertical: 6 }}>
      <Text class="text-tone-ink-muted" style={{ width: 88, fontSize: 13 }}>{props.label}</Text>
      <Text class="text-tone-ink" style={{ flex: 1, fontSize: 13 }}>{props.value}</Text>
    </View>
  );
}

function ChangesPanel() {
  const files = () => edits().map(parseDiffFile);
  if (!edits().length) {
    return (
      <View style={{ flex: 1, padding: 12 }}>
        <ToneStatusView
          status="empty"
          title="No changes yet"
          description="File edits from tool calls will show up here as reviewable diffs."
          compact
        />
      </View>
    );
  }
  return (
    <View style={{ flex: 1, minHeight: 0 }}>
      <ToneScrollArea padding={12} style={{ flex: 1 }}>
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
  if (!jobs().length) {
    return (
      <View style={{ flex: 1, padding: 12 }}>
        <ToneStatusView
          status="empty"
          title="No running jobs"
          description="Background commands started by dot-code appear here."
          compact
        />
      </View>
    );
  }
  return (
    <ToneScrollArea padding={12} style={{ flex: 1 }}>
      <View style={{ gap: 8 }}>
        {jobs().map((job) => (
          <ToneListCell
            title={job.command}
            description={job.state + " · " + String(job.elapsed_s ?? 0) + "s · pid " + String(job.pid ?? 0)}
            value={job.exit_code === null || job.exit_code === undefined ? job.state : "exit " + job.exit_code}
            leadingIcon={<ToneIcon name="terminal" size={16} />}
            showChevron={false}
            density="compact"
          />
        ))}
      </View>
    </ToneScrollArea>
  );
}

function SessionPanel() {
  return (
    <ToneScrollArea padding={12} style={{ flex: 1 }}>
      <View style={{ flexDirection: "column" }}>
        <InfoRow label="Title" value={activeTitle()} />
        <InfoRow label="Session" value={activeId() ?? "—"} />
        <InfoRow label="Workspace" value={activeCwd() || "—"} />
        <InfoRow label="Model" value={activeModel() || "default"} />
        <InfoRow label="Effort" value={activeEffort() ?? "default"} />
        <InfoRow label="Tool" value={activeTool()} />
        <InfoRow
          label="Context"
          value={
            contextTokens() !== undefined
              ? String(contextTokens()) + " tokens" + (contextPercent() !== undefined ? " (" + contextPercent() + "%)" : "")
              : "—"
          }
        />
        <InfoRow label="Peers" value={peerAlerts().length ? peerAlerts().join(" · ") : "none"} />
      </View>
    </ToneScrollArea>
  );
}

export function Inspector() {
  const items: ToneTabItem[] = [
    { id: "changes", label: "Changes", icon: "file-diff" },
    { id: "jobs", label: "Jobs", icon: "terminal" },
    { id: "session", label: "Session", icon: "info" },
  ];
  return (
    <View style={{ flex: 1, minHeight: 0 }}>
      <View style={{ paddingHorizontal: 12, paddingTop: 10, paddingBottom: 8 }}>
        <ToneTabs
          items={items}
          value={inspectorTab()}
          onValueChange={(value) => inspectorTab.set(value)}
          variant="segmented"
          accessibilityLabel="Inspector"
        />
      </View>
      <View style={{ flex: 1, minHeight: 0 }}>
        {inspectorTab() === "changes" ? <ChangesPanel /> : inspectorTab() === "jobs" ? <JobsPanel /> : <SessionPanel />}
      </View>
    </View>
  );
}

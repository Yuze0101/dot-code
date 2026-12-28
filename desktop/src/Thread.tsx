import { View } from "nsh";
import {
  ToneAlert,
  ToneChatThread,
  ToneReasoningPanel,
  ToneStatusView,
  ToneStreamMarkdown,
  ToneToolCallCard,
  type ToneChatThreadMessage,
  type ToneToolCallKind,
} from "nsh-tone";
import { rows, streaming, stop, type ToolRow, type UiRow } from "./state";

function toolKind(row: ToolRow): ToneToolCallKind {
  const name = (row.tool + " " + row.action).toLowerCase();
  if (name.includes("sql") || name.includes("duckdb")) return "sql";
  if (name.includes("bash") || name.includes("shell") || name.includes("terminal")) return "terminal";
  if (name.includes("search") || name.includes("grep") || name.includes("find")) return "search";
  return "generic";
}

function toolCard(row: ToolRow) {
  const kind = toolKind(row);
  return (
    <ToneToolCallCard
      kind={kind}
      toolName={row.tool || "tool"}
      title={row.description || row.action || undefined}
      status={row.status}
      durationMs={row.durationMs}
      command={kind === "terminal" ? row.code || row.description || row.action : undefined}
      logs={row.outputPreview}
      exitCode={row.exitCode}
      query={kind === "sql" ? row.code : undefined}
      sqlResult={kind === "sql" && row.table ? { columns: row.table.columns, rows: row.table.rows } : undefined}
      error={row.status === "error" && !row.outputPreview ? (row.exitCode ? "exit " + row.exitCode : "failed") : undefined}
      defaultExpanded={row.status === "running" || row.status === "error"}
    />
  );
}

function toMessage(row: UiRow): ToneChatThreadMessage {
  switch (row.kind) {
    case "user":
      return { id: row.id, role: "user", content: row.text };
    case "assistant":
      return {
        id: row.id,
        role: "assistant",
        content: <ToneStreamMarkdown content={row.text} isAnimating={!!row.streaming} size="base" />,
        copyText: row.text,
        streaming: row.streaming,
      };
    case "reasoning":
      return {
        id: row.id,
        role: "assistant",
        content: (
          <ToneReasoningPanel
            status={row.streaming ? "thinking" : "done"}
            title="Reasoning"
            content={<ToneStreamMarkdown content={row.text} mode="static" size="sm" controls={false} />}
          />
        ),
      };
    case "tool":
      return { id: row.id, role: "assistant", content: toolCard(row) };
    case "error":
      return {
        id: row.id,
        role: "assistant",
        content: <ToneAlert tone="destructive">{row.message}</ToneAlert>,
      };
    case "notice":
      return { id: row.id, role: "system", content: row.message };
    case "queued":
      return { id: row.id, role: "system", content: "Queued: " + row.text };
  }
}

export function Thread() {
  return (
    <View style={{ flex: 1, minHeight: 0 }}>
      <ToneChatThread
        messages={rows().map(toMessage)}
        streaming={streaming()}
        onStop={() => void stop()}
        emptyState={
          <ToneStatusView
            status="empty"
            title="What are we building?"
            description="Ask dot-code to inspect the workspace, edit files, or run a command. Tool calls and diffs appear inline."
            compact
          />
        }
      />
    </View>
  );
}

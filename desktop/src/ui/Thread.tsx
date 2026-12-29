import { List, Text, View } from "nsh";
import {
  ToneAlert,
  ToneButton,
  ToneChatMessage,
  ToneEmptyState,
  ToneIcon,
  ToneKbd,
  ToneReasoningPanel,
  ToneStatusView,
  ToneStreamMarkdown,
  ToneToolCallCard,
  type ToneToolCallKind,
} from "nsh-tone";
import {
  activeSessionId,
  connection,
  openSession,
  retryBootstrap,
  sessionError,
  sessionLoading,
  sessionRows,
} from "../store/session";
import { input } from "../store/ui";
import type { ToolRow, UiRow } from "../model/types";
import { muted } from "../tokens";

const SUGGESTIONS: ReadonlyArray<string> = [
  "Explain this repository",
  "Fix a failing test",
  "Review my changes",
];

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
      sqlResult={
        kind === "sql" && row.table
          ? { columns: row.table.columns, rows: row.table.rows }
          : undefined
      }
      error={
        row.status === "error" && !row.outputPreview
          ? row.exitCode
            ? "exit " + row.exitCode
            : "failed"
          : undefined
      }
      defaultExpanded={row.status === "running" || row.status === "error"}
    />
  );
}

function rowContent(row: UiRow) {
  switch (row.kind) {
    case "user":
      return <ToneChatMessage role="user" content={row.text} />;
    case "assistant":
      return (
        <ToneChatMessage
          role="assistant"
          content={
            <ToneStreamMarkdown
              content={row.text}
              isAnimating={!!row.streaming}
              size="base"
            />
          }
          streaming={row.streaming}
          copyText={row.text}
        />
      );
    case "reasoning":
      return (
        <ToneReasoningPanel
          status={row.streaming ? "thinking" : "done"}
          title="Reasoning"
          content={
            <ToneStreamMarkdown
              content={row.text}
              mode="static"
              size="sm"
              controls={false}
            />
          }
        />
      );
    case "tool":
      return toolCard(row);
    case "error":
      return <ToneAlert tone="destructive">{row.message}</ToneAlert>;
    case "notice":
      return <ToneChatMessage role="system" content={row.message} />;
    case "queued":
      return <ToneChatMessage role="system" content={"Queued: " + row.text} />;
  }
}

function retryCurrent() {
  const id = activeSessionId();
  if (id) void openSession(id);
  else retryBootstrap();
}

function EmptyView() {
  if (sessionLoading()) {
    return (
      <ToneEmptyState
        testID="thread-loading"
        illustration="empty"
        title="Opening thread…"
        description="Connecting to the local daemon and loading the transcript."
      />
    );
  }
  if (sessionError() || connection().status === "error") {
    return (
      <ToneStatusView
        status="offline"
        title="Daemon unavailable"
        description={sessionError() || connection().error || "Cannot reach the local dot-code daemon."}
        compact
        primaryAction={{
          label: "Retry",
          icon: "refresh-cw",
          onClick: sessionError() ? retryCurrent : retryBootstrap,
        }}
      />
    );
  }
  return (
    <View style={{ gap: 16, alignItems: "center", padding: 32 }}>
      <ToneEmptyState
        testID="thread-empty"
        illustration="empty"
        title="What are we building?"
        description="Ask dot-code to inspect the workspace, fix a bug, or implement a change. Tool calls, reasoning and diffs appear inline."
      />
      <View
        style={{
          flexDirection: "row",
          flexWrap: "wrap",
          gap: 8,
          justifyContent: "center",
        }}
      >
        <Each of={SUGGESTIONS} key={(text: string) => text}>
          {(text) => (
            <ToneButton
              variant="ghost"
              size="sm"
              label={text()}
              onPress={() => input.set(text())}
            />
          )}
        </Each>
      </View>
      <View style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
        <ToneIcon name="terminal" size={13} tint={muted()} />
        <ToneKbd keys={["⌘", "K"]} size="sm" />
        <Text style={{ fontSize: 12, color: muted() }}>commands</Text>
        <ToneKbd keys={["⌘", "N"]} size="sm" />
        <Text style={{ fontSize: 12, color: muted() }}>new thread</Text>
      </View>
    </View>
  );
}

export function Thread() {
  const rows = () => sessionRows();
  return (
    <View style={{ flex: 1, minHeight: 0 }}>
      {rows().length === 0 ? (
        <View style={{ flex: 1, minHeight: 0, justifyContent: "center", alignItems: "center" }}>
          <EmptyView />
        </View>
      ) : (
        <List
          testID="thread-list"
          each={rows()}
          keyExtractor={(row: UiRow) => row.id}
          estimatedItemSize={140}
          initialScrollAtEnd
          maintainVisibleContentPosition={{ autoscrollToBottomThreshold: 64, animated: true }}
          alignment="bottom"
          style={{ flexGrow: 1, flexShrink: 1, minHeight: 0 }}
          contentStyle={{ paddingHorizontal: 24, paddingVertical: 20, gap: 20 }}
        >
          {(item) => (
            <View
              testID={"row-" + item().id}
              style={{ width: "100%", maxWidth: 760, alignSelf: "center" }}
            >
              {rowContent(item())}
            </View>
          )}
        </List>
      )}
    </View>
  );
}

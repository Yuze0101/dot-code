import { List, View } from "nsh";
import {
  ToneAlert,
  ToneButton,
  ToneChatMessage,
  ToneEmptyState,
  ToneReasoningPanel,
  ToneStatusView,
  ToneStreamMarkdown,
  ToneToolCallCard,
  type ToneToolCallKind,
} from "nsh-tone";
import {
  connection,
  retryBootstrap,
  sessionError,
  sessionLoading,
  sessionRows,
} from "../store/session";
import { input } from "../store/ui";
import type { Row, ToolRow } from "../model/types";
import { THREAD_COLUMN_WIDTH } from "./layout";

const SUGGESTIONS: ReadonlyArray<string> = [
  "Explain this repository",
  "Fix a failing test",
  "Review my changes",
];

function toolKind(row: ToolRow): ToneToolCallKind {
  const name = (row.tool + " " + row.action).toLowerCase();
  if (name.includes("sql") || name.includes("duckdb")) return "sql";
  if (name.includes("bash") || name.includes("shell") || name.includes("terminal")) {
    return "terminal";
  }
  if (name.includes("search") || name.includes("grep") || name.includes("find")) {
    return "search";
  }
  return "generic";
}

function toolCard(row: ToolRow) {
  const kind = toolKind(row);
  return (
    <ToneToolCallCard
      testID={"tool-" + row.callId}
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

function rowContent(row: Row) {
  switch (row.kind) {
    case "user":
      return <ToneChatMessage role="user" content={row.text} />;
    case "peer":
      return (
        <ToneChatMessage
          testID={"peer-" + row.id}
          role="user"
          author={"⇄ peer · " + row.from}
          content={row.text}
        />
      );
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

function EmptyView() {
  return (
    <View
      style={{
        flex: 1,
        alignItems: "center",
        justifyContent: "center",
        padding: 32,
      }}
    >
      {sessionLoading() ? (
        <ToneEmptyState
          testID="thread-loading"
          illustration="empty"
          title="Opening session…"
          description="Connecting to the local daemon and loading the transcript."
        />
      ) : sessionError() || connection().status === "error" ? (
        <ToneStatusView
          testID="thread-error"
          status="offline"
          title="Daemon unavailable"
          description={
            sessionError() ||
            connection().error ||
            "Cannot reach the local dot-code daemon."
          }
          compact
          primaryAction={{
            label: "Retry",
            icon: "refresh-cw",
            onClick: retryBootstrap,
          }}
        />
      ) : (
        <View style={{ alignItems: "center", gap: 16, maxWidth: 540 }}>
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
              justifyContent: "center",
              gap: 8,
            }}
          >
            <Each of={SUGGESTIONS} key={(text: string) => text}>
              {(text) => (
                <ToneButton
                  variant="secondary"
                  size="sm"
                  testID={
                    "suggestion-" +
                    text().toLowerCase().replace(/[^a-z0-9]+/g, "-")
                  }
                  label={text()}
                  onPress={() => input.set(text())}
                />
              )}
            </Each>
          </View>
        </View>
      )}
    </View>
  );
}

export function Thread() {
  const rows = () => sessionRows();
  return (
    <View style={{ flex: 1, minHeight: 0 }}>
      {rows().length === 0 ? (
        <EmptyView />
      ) : (
        <List
          testID="thread-list"
          each={rows()}
          keyExtractor={(row: Row) => row.id}
          estimatedItemSize={140}
          alignment="bottom"
          maintainVisibleContentPosition={{ autoscrollToBottomThreshold: 0.2 }}
          style={{
            flex: 1,
            width: "100%",
            maxWidth: THREAD_COLUMN_WIDTH,
            alignSelf: "center",
          }}
          contentStyle={{ paddingHorizontal: 24, paddingVertical: 24, gap: 24 }}
        >
          {(item) => (
            <View testID={"row-" + item().id} style={{ width: "100%" }}>
              {rowContent(item())}
            </View>
          )}
        </List>
      )}
    </View>
  );
}

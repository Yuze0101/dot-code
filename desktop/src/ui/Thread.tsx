import { List, View, windowSize } from "nsh";
import {
  ToneAlert,
  ToneButton,
  ToneButtonGroup,
  ToneChatMessage,
  ToneEmptyState,
  ToneKbd,
  ToneLabel,
  ToneReasoningPanel,
  ToneStatusView,
  ToneStreamMarkdown,
  ToneToolCallCard,
  ToneToolbar,
  ToneToolbarGroup,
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
import { input, inspectorOpen } from "../store/ui";
import type { ToolRow, UiRow } from "../model/types";
import { INSPECTOR_WIDTH, SIDEBAR_WIDTH, THREAD_COLUMN_MAX_WIDTH } from "./layout";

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
  return (
    <View style={{ gap: 16, alignItems: "center", padding: 32 }}>
      {sessionLoading() ? (
        <ToneEmptyState
          testID="thread-loading"
          illustration="empty"
          title="Opening thread…"
          description="Connecting to the local daemon and loading the transcript."
        />
      ) : sessionError() || connection().status === "error" ? (
        <ToneStatusView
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
            onClick: sessionError() ? retryCurrent : retryBootstrap,
          }}
        />
      ) : (
        <>
          <ToneEmptyState
            testID="thread-empty"
            illustration="empty"
            title="What are we building?"
            description="Ask dot-code to inspect the workspace, fix a bug, or implement a change. Tool calls, reasoning and diffs appear inline."
          />
          <ToneButtonGroup
            accessibilityLabel="Prompt suggestions"
            attached={false}
            size="sm"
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
          </ToneButtonGroup>
          <ToneToolbar accessibilityLabel="Shortcuts" variant="ghost" size="sm">
            <ToneToolbarGroup accessibilityLabel="Commands">
              <ToneKbd keys={["⌘", "K"]} size="sm" />
              <ToneLabel label="commands" size="sm" tone="muted" />
            </ToneToolbarGroup>
            <ToneToolbarGroup accessibilityLabel="New thread">
              <ToneKbd keys={["⌘", "N"]} size="sm" />
              <ToneLabel label="new thread" size="sm" tone="muted" />
            </ToneToolbarGroup>
          </ToneToolbar>
        </>
      )}
    </View>
  );
}

function threadColumnWidth(): number {
  const windowWidth = windowSize().width || 0;
  const mainWidth = Math.max(
    320,
    windowWidth - SIDEBAR_WIDTH - (inspectorOpen() ? INSPECTOR_WIDTH : 0),
  );
  return Math.min(THREAD_COLUMN_MAX_WIDTH, mainWidth);
}

export function Thread() {
  const rows = () => sessionRows();
  return (
    <View style={{ flex: 1, minHeight: 0, alignItems: "center" }}>
      {rows().length === 0 ? (
        <View
          style={{
            flex: 1,
            minHeight: 0,
            width: "100%",
            justifyContent: "center",
            alignItems: "center",
          }}
        >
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
          style={{
            flexGrow: 1,
            flexShrink: 1,
            minHeight: 0,
            alignSelf: "center",
            width: threadColumnWidth(),
          }}
          contentStyle={{ paddingHorizontal: 24, paddingVertical: 20, gap: 20 }}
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

import { cleanup, computed, effect, signal, Text, View } from "nsh";
import {
  ToneAlert,
  ToneButton,
  ToneChatThread,
  ToneCollapsible,
  ToneDiffViewer,
  ToneEmptyState,
  TonePresetTile,
  ToneReasoningPanel,
  ToneStatusView,
  ToneStreamMarkdown,
  ToneThinkingShimmer,
  ToneToolTrace,
  chatThreadDensityMetrics,
  type ToneChatThreadMessage,
  type ToneDiffFile,
  type ToneToolTraceStep,
} from "nsh-tone";
import {
  activeSessionId,
  connection,
  retryBootstrap,
  sessionError,
  sessionLoading,
  sessionRows,
  sessionRunning,
  sessionTurnMeta,
} from "../store/session";
import { markdownDensity } from "../store/settings";
import { input } from "../store/ui";
import { parseUnifiedDiff } from "../model/diff";
import { formatDuration } from "../model/models";
import {
  groupThreadBlocks,
  type ThreadBlock,
  type WorkedActivity,
  type WorkedItem,
  type WorkedTurn,
} from "../model/worked";
import type { EditFile, Row, ToolRow, ToolStatus } from "../model/types";
import {
  borderSubtle,
  dangerInk,
  inkMuted,
  successInk,
} from "./theme";

const INITIAL_MESSAGE_LIMIT = 60;

const SUGGESTIONS = [
  { label: "Explain this repository", icon: "folder-search" },
  { label: "Fix a failing test", icon: "wrench" },
  { label: "Review my changes", icon: "file-diff" },
] as const;

function mergedEdits(activity: WorkedActivity): EditFile[] {
  const byPath = new Map<string, EditFile>();
  for (const row of activity.rows) {
    for (const edit of row.edits) byPath.set(edit.path, edit);
  }
  return Array.from(byPath.values());
}

function diffFiles(activity: WorkedActivity): ToneDiffFile[] {
  return mergedEdits(activity)
    .map((edit) => ({
      id: edit.path,
      filename: edit.path,
      hunks: parseUnifiedDiff(edit.diff, edit.path),
    }))
    .filter((file) => file.hunks.length > 0);
}

function editTotals(edits: EditFile[]): { added: number; removed: number } {
  let added = 0;
  let removed = 0;
  for (const edit of edits) {
    added += edit.added;
    removed += edit.removed;
  }
  return { added, removed };
}

function activityTitle(activity: WorkedActivity): string {
  const count = activity.rows.length;
  if (activity.activityKind === "edits") {
    const edits = mergedEdits(activity);
    const totals = editTotals(edits);
    const suffix =
      totals.added > 0 || totals.removed > 0
        ? " +" + totals.added + " -" + totals.removed
        : "";
    return (
      "Edited " +
      edits.length +
      " file" +
      (edits.length === 1 ? "" : "s") +
      suffix
    );
  }
  if (activity.activityKind === "explore") {
    return (
      "Explored files · ran " +
      count +
      " command" +
      (count === 1 ? "" : "s")
    );
  }
  if (activity.activityKind === "notebook") {
    return "Notebook · " + count + " cell" + (count === 1 ? "" : "s");
  }
  return "Ran " + count + " command" + (count === 1 ? "" : "s");
}

function traceStatus(status: ToolStatus): ToneToolTraceStep["status"] {
  if (status === "success") return "done";
  if (status === "error") return "error";
  return "running";
}

function traceSteps(rows: ToolRow[]): ToneToolTraceStep[] {
  return rows.map((row) => ({
    id: row.id,
    tool: row.tool || "tool",
    label: row.description || row.action || row.tool || "tool",
    status: traceStatus(row.status),
    durationMs: row.durationMs,
    input: row.code || undefined,
    output: row.outputPreview || row.table
      ? row.outputPreview || JSON.stringify(row.table)
      : undefined,
  }));
}

function ActivityEdits(props: { activity: WorkedActivity }) {
  const open = signal(false);
  const edits = () => mergedEdits(props.activity);
  const totals = () => editTotals(edits());
  return (
    <If when={edits().length > 0}>
      {() => (
        <ToneCollapsible
          testID={"worked-edits-" + props.activity.id}
          variant="bordered"
          open={open()}
          onOpenChange={open.set}
          trigger={
            edits().length +
            " changed file" +
            (edits().length === 1 ? "" : "s") +
            "  +" +
            totals().added +
            " -" +
            totals().removed
          }
        >
          {open() ? (
            <ToneDiffViewer
              locale="en"
              testID={"worked-diff-" + props.activity.id}
              files={diffFiles(props.activity)}
              collapseThreshold={4}
              style={{ width: "100%" }}
            />
          ) : null}
        </ToneCollapsible>
      )}
    </If>
  );
}

function ActivityView(props: { activity: WorkedActivity }) {
  return (
    <View style={{ width: "100%", gap: 4 }}>
      <ToneToolTrace
        locale="en"
        testID={"worked-activity-" + props.activity.id}
        steps={traceSteps(props.activity.rows)}
        title={activityTitle(props.activity)}
        defaultOpen
      />
      {props.activity.activityKind === "edits" ? (
        <ActivityEdits activity={props.activity} />
      ) : null}
    </View>
  );
}

function reasoningView(item: Extract<WorkedItem, { kind: "reasoning" }>) {
  return (
    <ToneReasoningPanel
      locale="en"
      testID={"worked-reasoning-" + item.id}
      status={item.streaming ? "thinking" : "done"}
      title={item.streaming ? "Reasoning" : "Thought"}
      defaultOpen={!!item.streaming}
      content={
        <ToneStreamMarkdown
          locale="en"
          density={markdownDensity()}
          content={item.text}
          mode="static"
          size="sm"
          controls={false}
        />
      }
    />
  );
}

function narrationView(item: Extract<WorkedItem, { kind: "narration" }>) {
  return (
    <View
      style={{
        paddingLeft: 12,
        borderLeftWidth: 2,
        borderColor: borderSubtle(),
      }}
    >
      <ToneStreamMarkdown
        locale="en"
        density={markdownDensity()}
        content={item.text}
        mode="static"
        size="sm"
        controls={false}
      />
    </View>
  );
}

function workItemView(item: WorkedItem) {
  if (item.kind === "reasoning") return reasoningView(item);
  if (item.kind === "narration") return narrationView(item);
  return <ActivityView activity={item} />;
}

function WorkedTurnBlock(props: { turn: WorkedTurn }) {
  const turn = () => props.turn;
  const open = signal(!turn().running && !turn().collapsed);
  const now = signal(Date.now());
  let timer: ReturnType<typeof setInterval> | undefined;
  let wasRunning = turn().running;

  const elapsed = () => {
    if (!turn().running) return turn().durationMs;
    const started = turn().startedAtMs;
    return started
      ? Math.max(0, now() - started)
      : turn().durationMs;
  };

  effect(() => {
    const running = turn().running;
    if (running && timer === undefined) {
      timer = setInterval(() => now.set(Date.now()), 1000);
    } else if (!running && timer !== undefined) {
      clearInterval(timer);
      timer = undefined;
    }
    if (wasRunning && !running) {
      open.set(!turn().collapsed);
    }
    wasRunning = running;
  });
  cleanup(() => {
    if (timer !== undefined) clearInterval(timer);
  });

  const latestDescription = () => {
    for (let i = turn().work.length - 1; i >= 0; i -= 1) {
      const item = turn().work[i];
      if (item.kind === "activity") {
        const row = item.rows[item.rows.length - 1];
        if (row) return row.description || row.action || row.tool;
      }
    }
    return "";
  };

  const header = () => {
    if (turn().running) {
      const detail = latestDescription();
      return (
        <View
          style={{
            flexDirection: "row",
            alignItems: "center",
            gap: 6,
            flexWrap: "wrap",
            minWidth: 0,
          }}
        >
          <ToneThinkingShimmer
            testID={"worked-running-" + turn().id}
            text={"Working for " + formatDuration(elapsed())}
          />
          {detail ? (
            <Text style={{ fontSize: 13, color: inkMuted() }}>· {detail}</Text>
          ) : null}
          {turn().files > 0 ? (
            <Text style={{ fontSize: 12, color: inkMuted() }}>
              · editing {turn().files} file{turn().files === 1 ? "" : "s"}
            </Text>
          ) : null}
          {turn().added > 0 || turn().removed > 0 ? (
            <Text style={{ fontSize: 12, color: successInk() }}>
              +{turn().added}
            </Text>
          ) : null}
          {turn().added > 0 || turn().removed > 0 ? (
            <Text style={{ fontSize: 12, color: dangerInk() }}>
              -{turn().removed}
            </Text>
          ) : null}
        </View>
      );
    }
    return (
      <View
        style={{
          flexDirection: "row",
          alignItems: "center",
          flexWrap: "wrap",
          gap: 2,
        }}
      >
        <Text style={{ fontSize: 13, fontWeight: 600, color: inkMuted() }}>
          Worked
        </Text>
        {elapsed() > 0 ? (
          <Text style={{ fontSize: 13, color: inkMuted() }}>
            {" for " + formatDuration(elapsed())}
          </Text>
        ) : null}
        <Text style={{ fontSize: 13, color: inkMuted() }}>
          {" · " + turn().calls + " call" + (turn().calls === 1 ? "" : "s")}
        </Text>
        {turn().files > 0 ? (
          <Text style={{ fontSize: 13, color: inkMuted() }}>
            {" · " +
              turn().files +
              " file" +
              (turn().files === 1 ? "" : "s") +
              " changed"}
          </Text>
        ) : null}
        {turn().files > 0 && (turn().added > 0 || turn().removed > 0) ? (
          <>
            <Text style={{ fontSize: 13, color: successInk() }}>
              {" "}
              +{turn().added}
            </Text>
            <Text style={{ fontSize: 13, color: dangerInk() }}>
              {" "}
              -{turn().removed}
            </Text>
          </>
        ) : null}
        {turn().failures > 0 ? (
          <Text style={{ fontSize: 13, fontWeight: 600, color: dangerInk() }}>
            {" · " + turn().failures + " failed"}
          </Text>
        ) : null}
      </View>
    );
  };

  const body = () => (
    <View style={{ width: "100%", gap: 4 }}>
      <Each of={turn().work} key={(item) => item.id}>
        {(item) => (
          <View style={{ width: "100%" }}>{workItemView(item())}</View>
        )}
      </Each>
    </View>
  );

  const final = () => {
    const answer = turn().final;
    if (!answer || !answer.text.trim()) return null;
    return (
      <View testID={"worked-final-" + turn().id} style={{ width: "100%" }}>
        <ToneStreamMarkdown
          locale="en"
          density={markdownDensity()}
          content={answer.text}
          isAnimating={!!answer.streaming}
          size="base"
        />
      </View>
    );
  };

  return (
    <>
      <If when={turn().showWorkedHeader || turn().running}>
        {() => (
          <View testID={"worked-" + turn().id} style={{ width: "100%", gap: 6 }}>
            <ToneCollapsible
              testID={"worked-toggle-" + turn().id}
              open={open()}
              onOpenChange={(next) => open.set(next)}
              trigger={header()}
              style={{ width: "100%" }}
            >
              {open() ? body() : null}
            </ToneCollapsible>
            {final()}
          </View>
        )}
      </If>
      <If when={!turn().showWorkedHeader && !turn().running}>
        {() => (
          <View style={{ width: "100%", gap: 6 }}>
            {body()}
            {final()}
          </View>
        )}
      </If>
    </>
  );
}

function rowToMessage(row: Row): ToneChatThreadMessage | null {
  switch (row.kind) {
    case "user":
      return { id: row.id, role: "user", content: row.text };
    case "peer":
      return {
        id: row.id,
        role: "user",
        author: "⇄ peer · " + row.from,
        content: row.text,
      };
    case "assistant":
      return {
        id: row.id,
        role: "assistant",
        content: (
          <ToneStreamMarkdown
            locale="en"
            density={markdownDensity()}
            content={row.text}
            isAnimating={!!row.streaming}
            size="base"
          />
        ),
        streaming: row.streaming,
        copyText: row.text,
      };
    case "reasoning":
      return {
        id: row.id,
        role: "assistant",
        content: reasoningView({
          kind: "reasoning",
          id: row.id,
          text: row.text,
          streaming: row.streaming,
        }),
      };
    case "tool":
      return {
        id: row.id,
        role: "assistant",
        content: (
          <View testID={"row-" + row.id} style={{ width: "100%" }}>
            <ToneToolTrace
              locale="en"
              testID={"tool-" + row.callId}
              steps={traceSteps([row])}
              title={row.description || row.action || row.tool}
              defaultOpen
            />
          </View>
        ),
      };
    case "error":
      return {
        id: row.id,
        role: "assistant",
        content: <ToneAlert tone="destructive">{row.message}</ToneAlert>,
      };
    case "notice":
      return { id: row.id, role: "system", content: row.message };
    case "queued":
      return null;
  }
}

function blockToMessage(block: ThreadBlock): ToneChatThreadMessage | null {
  if (block.kind === "row") return rowToMessage(block.row);
  const finalText = block.final?.text;
  return {
    id: block.id,
    role: "assistant",
    content: <WorkedTurnBlock turn={block} />,
    streaming: !!block.final?.streaming,
    copyText: finalText && finalText.trim() ? finalText : undefined,
  };
}

function EmptyView(props: { fill: boolean }) {
  return (
    <View
      style={{
        flex: props.fill ? 1 : undefined,
        alignItems: "center",
        justifyContent: "center",
        padding: props.fill ? 32 : 24,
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
        <View style={{ alignItems: "center", gap: 16, maxWidth: 620 }}>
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
            <Each of={SUGGESTIONS} key={(item) => item.label}>
              {(item) => (
                <TonePresetTile
                  icon={item().icon}
                  label={item().label}
                  testID={
                    "suggestion-" +
                    item().label.toLowerCase().replace(/[^a-z0-9]+/g, "-")
                  }
                  style={{ width: 190 }}
                  onPress={() => input.set(item().label)}
                />
              )}
            </Each>
          </View>
        </View>
      )}
    </View>
  );
}

export function Thread(props: {
  fill?: boolean;
  topInset?: number;
  onScroll?: (offsetY: number) => void;
}) {
  const fill = () => props.fill !== false;
  const topInset = () => props.topInset ?? 0;
  // Long sessions render only their newest blocks first; grouping happens over
  // all rows so a window never cuts a Worked turn in half.
  const expandedSession = signal<string | null>(null);
  const allBlocks = computed(() =>
    groupThreadBlocks(sessionRows(), sessionTurnMeta(), {
      running: sessionRunning(),
      now: Date.now(),
    }),
  );
  const showAll = () => expandedSession() === activeSessionId();
  const visibleBlocks = computed(() => {
    const blocks = allBlocks();
    if (showAll() || blocks.length <= INITIAL_MESSAGE_LIMIT) return blocks;
    return blocks.slice(-INITIAL_MESSAGE_LIMIT);
  });
  const hiddenCount = computed(() => {
    if (showAll()) return 0;
    return Math.max(0, allBlocks().length - INITIAL_MESSAGE_LIMIT);
  });
  const messages = computed(() =>
    visibleBlocks()
      .map(blockToMessage)
      .filter((message): message is ToneChatThreadMessage => message !== null),
  );

  return (
    <View
      style={{
        flex: fill() ? 1 : undefined,
        minHeight: 0,
        position: "relative",
        overflow: "hidden",
      }}
    >
      {messages().length === 0 ? (
        <EmptyView fill={fill()} />
      ) : (
        <>
          {hiddenCount() > 0 ? (
            <View
              style={{
                alignItems: "center",
                paddingTop: topInset() + 8,
              }}
            >
              <ToneButton
                testID="thread-show-earlier"
                variant="ghost"
                size="sm"
                icon="chevron-up"
                label={
                  "Show " + hiddenCount() + " earlier message" +
                  (hiddenCount() === 1 ? "" : "s")
                }
                onPress={() => expandedSession.set(activeSessionId())}
              />
            </View>
          ) : null}
          <ToneChatThread
            locale="en"
            testID="thread-list"
            messages={messages()}
            density={markdownDensity()}
            stickThreshold={64}
            onScroll={(offsetY) => props.onScroll?.(offsetY)}
            contentStyle={{
              paddingTop: topInset() + chatThreadDensityMetrics(markdownDensity()).padY,
            }}
            style={{
              flex: 1,
              minHeight: 0,
              borderWidth: 0,
              borderRadius: 0,
              backgroundColor: "transparent",
            }}
          />
        </>
      )}
    </View>
  );
}

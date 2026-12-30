import {
  cleanup,
  computed,
  effect,
  linkedSignal,
  signal,
  Text,
  View,
  type JSX,
} from "nsh";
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
  sessionStreaming,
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
  dangerInk,
  ink,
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
          <If when={open()}>
            {() => (
              <ToneDiffViewer
                locale="en"
                testID={"worked-diff-" + props.activity.id}
                files={diffFiles(props.activity)}
                collapseThreshold={4}
                style={{ width: "100%" }}
              />
            )}
          </If>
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
      <If when={props.activity.activityKind === "edits"}>
        {() => <ActivityEdits activity={props.activity} />}
      </If>
    </View>
  );
}

/** Compact live view mirroring `src/tui/render/transcript.rs`: the latest
 * instruction (command or edit totals), the last two lines of reasoning and
 * background work counters, rendered below the Working header while collapsed. */
const RUNNING_PREVIEW_LINES = 5;

function plural(count: number, singular: string, pluralForm: string): string {
  return count + " " + (count === 1 ? singular : pluralForm);
}

function lastNonEmptyLine(text: string): string {
  const lines = text.split("\n");
  for (let i = lines.length - 1; i >= 0; i -= 1) {
    const line = lines[i]!.trim();
    if (line) return line;
  }
  return "";
}

function tailLines(text: string, keep: number): string[] {
  const result: string[] = [];
  for (const line of text.trim().split("\n").reverse()) {
    if (result.length >= keep) break;
    const trimmed = line.trim();
    if (trimmed) result.unshift(trimmed);
  }
  return result;
}

function isSearchCell(row: ToolRow): boolean {
  const code = row.code.toLowerCase();
  return row.tool === "bash" && (code.includes("rg ") || code.includes("grep "));
}

function isReadCell(row: ToolRow): boolean {
  if (row.action === "inspect") return true;
  const code = row.code.toLowerCase();
  return (
    row.tool === "bash" &&
    ["sed -n", "cat ", "head ", "tail ", "ls "].some((needle) => code.includes(needle))
  );
}

function runningWorkCounters(turn: WorkedTurn): string[] {
  let searches = 0;
  let reads = 0;
  let tools = 0;
  let shells = 0;
  for (const item of turn.work) {
    if (item.kind !== "activity") continue;
    for (const row of item.rows) {
      if (row.edits.length > 0) continue;
      if (isSearchCell(row)) searches += 1;
      else if (isReadCell(row)) reads += 1;
      else if (row.tool === "bash") shells += 1;
      else tools += 1;
    }
  }
  const counters: string[] = [];
  if (searches > 0) counters.push("searching for " + plural(searches, "pattern", "patterns"));
  if (reads > 0) counters.push("reading " + plural(reads, "file", "files"));
  if (tools > 0) counters.push("calling " + plural(tools, "tool", "tools"));
  if (shells > 0) counters.push("running " + plural(shells, "shell command", "shell commands"));
  return counters;
}

function runningTaskDescription(turn: WorkedTurn): string {
  for (let i = turn.work.length - 1; i >= 0; i -= 1) {
    const item = turn.work[i]!;
    if (item.kind === "activity") {
      const row = item.rows[item.rows.length - 1];
      if (row) {
        const description = (row.description || "").trim();
        if (description) return description;
      }
    }
  }
  for (let i = turn.work.length - 1; i >= 0; i -= 1) {
    const item = turn.work[i]!;
    if (item.kind === "narration") {
      const line = lastNonEmptyLine(item.text);
      if (line) return line;
    }
  }
  return "";
}

function latestInstruction(turn: WorkedTurn): ToolRow | undefined {
  for (let i = turn.work.length - 1; i >= 0; i -= 1) {
    const item = turn.work[i]!;
    if (item.kind === "activity" && item.activityKind !== "notebook") {
      return item.rows[item.rows.length - 1];
    }
  }
  return undefined;
}

interface RunningPreviewInstruction {
  editFiles: number;
  added: number;
  removed: number;
  lines: string[];
}

interface RunningPreviewModel {
  instruction: RunningPreviewInstruction | null;
  reasoning: string[];
}

/** Build the compact live preview mirroring the TUI: latest instruction
 * (command body or edit totals), its first lines, and the last two lines of
 * the latest reasoning block. */
function runningPreviewModel(turn: WorkedTurn): RunningPreviewModel {
  const row = latestInstruction(turn);
  let instruction: RunningPreviewInstruction | null = null;
  if (row) {
    const activity: WorkedActivity = {
      kind: "activity",
      id: "preview",
      activityKind: "commands",
      rows: [row],
    };
    const edits = mergedEdits(activity);
    if (edits.length > 0) {
      const totals = editTotals(edits);
      instruction = {
        editFiles: edits.length,
        added: totals.added,
        removed: totals.removed,
        lines: [],
      };
    } else {
      const codeLines: string[] = [];
      for (const source of (row.code || "").trim().split("\n")) {
        if (!source.trim()) continue;
        codeLines.push(source.trim());
        if (codeLines.length >= RUNNING_PREVIEW_LINES) break;
      }
      const body =
        codeLines.length > 0
          ? codeLines
          : (row.description || "")
              .trim()
              .split("\n")
              .map((line) => line.trim())
              .filter(Boolean)
              .slice(0, RUNNING_PREVIEW_LINES);
      if (body.length > 0) {
        const prefix = codeLines.length > 0 ? "$ " : "";
        instruction = {
          editFiles: 0,
          added: 0,
          removed: 0,
          lines: body.map(
            (line, index) => (index === 0 ? "  └ " : "    ") + prefix + line,
          ),
        };
      }
    }
  }
  let reasoning: string[] = [];
  for (let i = turn.work.length - 1; i >= 0; i -= 1) {
    const item = turn.work[i]!;
    if (item.kind === "reasoning" && item.text.trim()) {
      reasoning = tailLines(item.text, 2);
      break;
    }
  }
  return { instruction, reasoning };
}

/** Compact live preview below the Working header while collapsed. Each part
 * binds to computed values instead of rebuilding fresh elements, so streaming
 * deltas update the text in place without remounting the block. */
function RunningPreview(props: { turn: WorkedTurn }) {
  const turn = () => props.turn;
  const model = computed(() => runningPreviewModel(turn()));
  const instruction = computed(() => model().instruction);
  const instructionLines = computed(() => instruction()?.lines ?? []);
  const reasoning = computed(() => model().reasoning);
  return (
    <View testID={"worked-preview-" + turn().id} style={{ width: "100%", gap: 3 }}>
      <If when={!!instruction()}>
        {() => {
          const info = (): RunningPreviewInstruction => instruction()!;
          return (
            <>
              <If when={info().editFiles > 0}>
                {() => (
                  <View
                    testID="running-preview-instruction"
                    style={{
                      flexDirection: "row",
                      flexWrap: "wrap",
                      gap: 6,
                      paddingLeft: 12,
                    }}
                  >
                    <Text style={{ fontSize: 12, color: inkMuted() }}>
                      {"  └ editing " + plural(info().editFiles, "file", "files")}
                    </Text>
                    <If when={info().added > 0 || info().removed > 0}>
                      {() => (
                        <>
                          <Text style={{ fontSize: 12, color: successInk() }}>
                            +{info().added}
                          </Text>
                          <Text style={{ fontSize: 12, color: dangerInk() }}>
                            -{info().removed}
                          </Text>
                        </>
                      )}
                    </If>
                  </View>
                )}
              </If>
              <If when={instructionLines().length > 0}>
                {() => (
                  <View
                    testID="running-preview-instruction"
                    style={{ paddingLeft: 12 }}
                  >
                    <Each of={instructionLines()} key={(_, index) => index}>
                      {(line) => (
                        <Text style={{ fontSize: 12, color: inkMuted() }}>
                          {line()}
                        </Text>
                      )}
                    </Each>
                  </View>
                )}
              </If>
            </>
          );
        }}
      </If>
      <If when={reasoning().length > 0}>
        {() => (
          <View style={{ paddingLeft: 12 }}>
            <Each of={reasoning()} key={(_, index) => index}>
              {(line, index) => (
                <Text style={{ fontSize: 12, color: ink(), opacity: 0.75 }}>
                  {(index() === 0 ? "∴ " : "  ") + line()}
                </Text>
              )}
            </Each>
          </View>
        )}
      </If>
    </View>
  );
}

/** Renders one work item with a stable tree; the kind for an id never changes,
 * so props are read reactively inside the returned bindings. */
function WorkedItemView(props: { item: WorkedItem }) {
  const kind = props.item.kind;
  const item = () => props.item;
  if (kind === "reasoning") {
    const reasoning = () => item() as Extract<WorkedItem, { kind: "reasoning" }>;
    // Fine-grained primitives keep ToneReasoningPanel's header/effects from
    // re-running when only the streamed text changed.
    const streaming = computed(() => !!reasoning().streaming);
    const status = computed(() => (streaming() ? "thinking" : "done"));
    const title = computed(() => (streaming() ? "Reasoning" : "Thought"));
    const content = (
      <ToneStreamMarkdown
        locale="en"
        density={markdownDensity()}
        content={reasoning().text}
        mode={streaming() ? "streaming" : "static"}
        size="sm"
        muted
        controls={false}
      />
    );
    return (
      <ToneReasoningPanel
        variant="plain"
        locale="en"
        testID={"worked-reasoning-" + props.item.id}
        status={status()}
        title={title()}
        defaultOpen={streaming()}
        content={content}
      />
    );
  }
  if (kind === "narration") {
    const narration = () => item() as Extract<WorkedItem, { kind: "narration" }>;
    return (
      <View style={{ paddingLeft: 12 }}>
        <ToneStreamMarkdown
          locale="en"
          density={markdownDensity()}
          content={narration().text}
          mode="static"
          size="sm"
          controls={false}
        />
      </View>
    );
  }
  const activity = () => item() as Extract<WorkedItem, { kind: "activity" }>;
  return <ActivityView activity={activity()} />;
}

function WorkedTurnBlock(props: { turn: WorkedTurn }) {
  const turn = () => props.turn;
  // Mirror `TurnView` in the TUI: running turns start compact (`live_expanded`
  // false); a manual toggle persists across streaming deltas; finishing drops
  // live expansion and falls back to the completed turn's collapse state.
  // The state key changes only on an actual lifecycle transition, so ordinary
  // delta frames do not reset the user's expansion.
  const stateKey = computed(() => {
    const current = turn();
    return (
      current.id +
      "|" +
      (current.running ? "1" : "0") +
      "|" +
      (current.collapsed ? "1" : "0")
    );
  });
  const open = linkedSignal(() => {
    const parts = stateKey().split("|");
    return parts[1] === "0" && parts[2] === "0";
  });
  const toggleOpen = (next: boolean) => open.set(next);
  const now = signal(Date.now());
  let timer: ReturnType<typeof setInterval> | undefined;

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
  });
  cleanup(() => {
    if (timer !== undefined) clearInterval(timer);
  });

  const header = () => (
    <>
      <If when={turn().running}>
        {() => (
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
              text="Working"
            />
            <Text style={{ fontSize: 13, color: inkMuted() }}>
              {" for " + formatDuration(elapsed())}
            </Text>
            <If when={runningTaskDescription(turn())}>
              {(detail) => (
                <Text style={{ fontSize: 13, color: inkMuted() }}>· {detail()}</Text>
              )}
            </If>
            <If when={turn().files > 0}>
              {() => (
                <Text style={{ fontSize: 12, color: inkMuted() }}>
                  · editing {turn().files} file{turn().files === 1 ? "" : "s"}
                </Text>
              )}
            </If>
            <If when={runningWorkCounters(turn()).length > 0}>
              {() => (
                <Text style={{ fontSize: 12, color: inkMuted() }}>
                  {" · " + runningWorkCounters(turn()).join(", ") + "…"}
                </Text>
              )}
            </If>
            <If when={turn().added > 0 || turn().removed > 0}>
              {() => (
                <>
                  <Text style={{ fontSize: 12, color: successInk() }}>
                    +{turn().added}
                  </Text>
                  <Text style={{ fontSize: 12, color: dangerInk() }}>
                    -{turn().removed}
                  </Text>
                </>
              )}
            </If>
          </View>
        )}
      </If>
      <If when={!turn().running}>
        {() => (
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
            <If when={elapsed() > 0}>
              {() => (
                <Text style={{ fontSize: 13, color: inkMuted() }}>
                  {" for " + formatDuration(elapsed())}
                </Text>
              )}
            </If>
            <Text style={{ fontSize: 13, color: inkMuted() }}>
              {" · " + turn().calls + " call" + (turn().calls === 1 ? "" : "s")}
            </Text>
            <If when={turn().files > 0}>
              {() => (
                <Text style={{ fontSize: 13, color: inkMuted() }}>
                  {" · " +
                    turn().files +
                    " file" +
                    (turn().files === 1 ? "" : "s") +
                    " changed"}
                </Text>
              )}
            </If>
            <If when={turn().files > 0 && (turn().added > 0 || turn().removed > 0)}>
              {() => (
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
              )}
            </If>
            <If when={turn().failures > 0}>
              {() => (
                <Text style={{ fontSize: 13, fontWeight: 600, color: dangerInk() }}>
                  {" · " + turn().failures + " failed"}
                </Text>
              )}
            </If>
          </View>
        )}
      </If>
    </>
  );

  const makeBody = () => (
    <View style={{ width: "100%", gap: 4 }}>
      <If when={!turn().running || open()}>
        {() => (
          <Each of={turn().work} key={(item) => item.id}>
            {(item) => <WorkedItemView item={item()} />}
          </Each>
        )}
      </If>
    </View>
  );

  const finalView = () => (
    <If when={!!turn().final && !!turn().final!.text.trim()}>
      {() => (
        <View testID={"worked-final-" + turn().id} style={{ width: "100%" }}>
          <ToneStreamMarkdown
            locale="en"
            density={markdownDensity()}
            content={turn().final?.text ?? ""}
            mode={turn().final?.streaming ? "streaming" : "static"}
            isAnimating={!!turn().final?.streaming}
            size="base"
          />
        </View>
      )}
    </If>
  );

  const trigger = header();

  return (
    <>
      <If when={turn().showWorkedHeader || turn().running}>
        {() => {
          const body = makeBody();
          return (
            <View testID={"worked-" + turn().id} style={{ width: "100%", gap: 6 }}>
              <ToneCollapsible
                testID={"worked-toggle-" + turn().id}
                open={open()}
                onOpenChange={toggleOpen}
                chevronSide="start"
                trigger={trigger}
                style={{ width: "100%" }}
              >
                {body}
              </ToneCollapsible>
              <If when={turn().running && !open()}>
                {() => (
                  <View
                    testID={"worked-preview-toggle-" + turn().id}
                    role="button"
                    focusable
                    accessibilityLabel="Show working details"
                    accessibilityState={{ expanded: false }}
                    onPress={() => open.set(true)}
                    style={{ width: "100%" }}
                  >
                    <RunningPreview turn={turn()} />
                  </View>
                )}
              </If>
              {finalView()}
            </View>
          );
        }}
      </If>
      <If when={!turn().showWorkedHeader && !turn().running}>
        {() => {
          const body = makeBody();
          return (
            <View style={{ width: "100%", gap: 6 }}>
              {body}
              {finalView()}
            </View>
          );
        }}
      </If>
    </>
  );
}

/** Lazily creates a row's content element during render (never inside the
 * messages computed, whose recomputation would clean up owned computations)
 * and reuses it so streaming updates patch props instead of remounting. */
function elementFor(
  elements: Map<string, JSX.Element>,
  id: string,
  make: () => JSX.Element,
): JSX.Element {
  const cached = elements.get(id);
  if (cached) return cached;
  const created = make();
  elements.set(id, created);
  return created;
}

/** Builds one message whose content element is created once and reads its row
 * through a reactive binding, so streaming updates patch props instead of
 * remounting the row's components (which would drop expand/scroll state). */
function createRowMessage(
  id: string,
  initial: Row,
  get: () => Row,
  elements: Map<string, JSX.Element>,
): ToneChatThreadMessage | null {
  switch (initial.kind) {
    case "user": {
      const row = () => get() as Extract<Row, { kind: "user" }>;
      return {
        id,
        role: "user",
        get content() {
          return row().text;
        },
      };
    }
    case "peer": {
      const row = () => get() as Extract<Row, { kind: "peer" }>;
      return {
        id,
        role: "user",
        get author() {
          return "⇄ peer · " + row().from;
        },
        get content() {
          return row().text;
        },
      };
    }
    case "assistant": {
      const row = () => get() as Extract<Row, { kind: "assistant" }>;
      const make = () => (
        <ToneStreamMarkdown
          locale="en"
          density={markdownDensity()}
          content={row().text}
          mode={row().streaming ? "streaming" : "static"}
          isAnimating={!!row().streaming}
          size="base"
        />
      );
      return {
        id,
        role: "assistant",
        get content() {
          return elementFor(elements, id, make);
        },
        get streaming() {
          return row().streaming;
        },
        get copyText() {
          return row().text;
        },
      };
    }
    case "reasoning": {
      const row = () => get() as Extract<Row, { kind: "reasoning" }>;
      const make = () => {
        const streaming = computed(() => !!row().streaming);
        const status = computed(() => (streaming() ? "thinking" : "done"));
        const title = computed(() => (streaming() ? "Reasoning" : "Thought"));
        const content = (
          <ToneStreamMarkdown
            locale="en"
            density={markdownDensity()}
            content={row().text}
            mode={streaming() ? "streaming" : "static"}
            size="sm"
            muted
            controls={false}
          />
        );
        return (
          <ToneReasoningPanel
            variant="plain"
            locale="en"
            testID={"worked-reasoning-" + id}
            status={status()}
            title={title()}
            defaultOpen={!!initial.streaming}
            content={content}
          />
        );
      };
      return {
        id,
        role: "assistant",
        get content() {
          return elementFor(elements, id, make);
        },
      };
    }
    case "tool": {
      const row = () => get() as ToolRow;
      const make = () => (
        <View testID={"row-" + id} style={{ width: "100%" }}>
          <ToneToolTrace
            locale="en"
            testID={"tool-" + initial.callId}
            steps={traceSteps([row()])}
            title={row().description || row().action || row().tool}
            defaultOpen
          />
        </View>
      );
      return {
        id,
        role: "assistant",
        get content() {
          return elementFor(elements, id, make);
        },
      };
    }
    case "error": {
      const row = () => get() as Extract<Row, { kind: "error" }>;
      const make = () => <ToneAlert tone="destructive">{row().message}</ToneAlert>;
      return {
        id,
        role: "assistant",
        get content() {
          return elementFor(elements, id, make);
        },
      };
    }
    case "notice": {
      const row = () => get() as Extract<Row, { kind: "notice" }>;
      return {
        id,
        role: "system",
        get content() {
          return row().message;
        },
      };
    }
    case "queued":
      return null;
  }
}

function createWorkedMessage(
  id: string,
  get: () => WorkedTurn,
  elements: Map<string, JSX.Element>,
): ToneChatThreadMessage {
  const turn = () => get();
  const make = () => <WorkedTurnBlock turn={turn()} />;
  return {
    id,
    role: "assistant",
    get content() {
      return elementFor(elements, id, make);
    },
    get streaming() {
      return !!turn().final?.streaming;
    },
    get copyText() {
      const text = turn().final?.text;
      return text && text.trim() ? text : undefined;
    },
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
  // Long sessions render their newest blocks first and reveal earlier ones in
  // pages; grouping happens over all rows so a window never cuts a Worked turn
  // in half.
  const limitState = signal<{ session: string | null; count: number }>({
    session: null,
    count: 0,
  });
  const visibleLimit = computed(() => {
    const sid = activeSessionId();
    const state = limitState();
    return state.session === sid ? state.count : INITIAL_MESSAGE_LIMIT;
  });
  let previousBlocks: ThreadBlock[] = [];
  let previousBlocksSession: string | null | undefined = undefined;
  const allBlocks = computed(() => {
    const sid = activeSessionId();
    const next = groupThreadBlocks(sessionRows(), sessionTurnMeta(), {
      running: sessionRunning(),
      now: Date.now(),
      previous: sid === previousBlocksSession ? previousBlocks : undefined,
    });
    previousBlocksSession = sid;
    previousBlocks = next;
    return next;
  });
  const visibleBlocks = computed(() => {
    const blocks = allBlocks();
    const limit = visibleLimit();
    if (blocks.length <= limit) return blocks;
    return blocks.slice(-limit);
  });
  const hiddenCount = computed(() =>
    Math.max(0, allBlocks().length - visibleLimit()),
  );
  const hiddenStep = computed(() =>
    Math.min(INITIAL_MESSAGE_LIMIT, hiddenCount()),
  );
  const showEarlier = () => {
    const sid = activeSessionId();
    const state = limitState();
    const current =
      state.session === sid ? state.count : INITIAL_MESSAGE_LIMIT;
    limitState.set({ session: sid, count: current + INITIAL_MESSAGE_LIMIT });
  };
  // Messages are cached by id; their content elements bind reactively to the
  // latest row/turn, so streaming frames update props without remounting
  // components or replacing unchanged message objects.
  const blocksById = computed(() => {
    const map = new Map<string, ThreadBlock>();
    for (const block of visibleBlocks()) {
      map.set(block.kind === "row" ? block.row.id : block.id, block);
    }
    return map;
  });
  const getRow = (id: string, fallback: Row): Row => {
    const block = blocksById().get(id);
    return block && block.kind === "row" ? block.row : fallback;
  };
  const getWorked = (id: string, fallback: WorkedTurn): WorkedTurn => {
    const block = blocksById().get(id);
    return block && block.kind === "worked" ? block : fallback;
  };
  const rowMessages = new Map<
    string,
    { kind: Row["kind"]; message: ToneChatThreadMessage }
  >();
  const workedMessages = new Map<string, ToneChatThreadMessage>();
  const rowElements = new Map<string, JSX.Element>();
  const workedElements = new Map<string, JSX.Element>();
  let cacheSession: string | null | undefined = undefined;
  let previousMessages: ToneChatThreadMessage[] | null = null;
  const messages = computed(() => {
    const sid = activeSessionId();
    if (sid !== cacheSession) {
      cacheSession = sid;
      rowMessages.clear();
      workedMessages.clear();
      rowElements.clear();
      workedElements.clear();
      previousMessages = null;
    }
    const list: ToneChatThreadMessage[] = [];
    const keptRows = new Set<string>();
    const keptWorked = new Set<string>();
    for (const block of visibleBlocks()) {
      if (block.kind === "row") {
        const row = block.row;
        if (row.kind === "queued") continue;
        keptRows.add(row.id);
        const cached = rowMessages.get(row.id);
        if (cached && cached.kind === row.kind) {
          list.push(cached.message);
          continue;
        }
        rowElements.delete(row.id);
        const message = createRowMessage(
          row.id,
          row,
          () => getRow(row.id, row),
          rowElements,
        );
        if (!message) continue;
        rowMessages.set(row.id, { kind: row.kind, message });
        list.push(message);
      } else {
        keptWorked.add(block.id);
        const cached = workedMessages.get(block.id);
        if (cached) {
          list.push(cached);
          continue;
        }
        const message = createWorkedMessage(
          block.id,
          () => getWorked(block.id, block),
          workedElements,
        );
        workedMessages.set(block.id, message);
        list.push(message);
      }
    }
    for (const id of Array.from(rowMessages.keys())) {
      if (!keptRows.has(id)) {
        rowMessages.delete(id);
        rowElements.delete(id);
      }
    }
    for (const id of Array.from(workedMessages.keys())) {
      if (!keptWorked.has(id)) {
        workedMessages.delete(id);
        workedElements.delete(id);
      }
    }
    if (
      previousMessages &&
      previousMessages.length === list.length &&
      list.every((message, index) => message === previousMessages![index])
    ) {
      return previousMessages;
    }
    previousMessages = list;
    return list;
  });

  return (
    <View
      style={{
        flex: fill() ? 1 : undefined,
        minHeight: 0,
        position: "relative",
        overflow: "hidden",
      }}
    >
      <If when={messages().length === 0}>
        {() => <EmptyView fill={fill()} />}
      </If>
      <If when={messages().length > 0}>
        {() => (
          <ToneChatThread
            locale="en"
            testID="thread-list"
            messages={messages()}
            density={markdownDensity()}
            streaming={sessionStreaming()}
            stickThreshold={64}
            onScroll={(offsetY) => props.onScroll?.(offsetY)}
            resetKey={activeSessionId() ?? "draft"}
            leading={
              hiddenCount() > 0 ? (
                <ToneButton
                  testID="thread-show-earlier"
                  variant="ghost"
                  size="sm"
                  icon="chevron-up"
                  label={
                    "Show " + hiddenStep() + " earlier message" +
                    (hiddenStep() === 1 ? "" : "s")
                  }
                  onPress={showEarlier}
                />
              ) : undefined
            }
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
        )}
      </If>
    </View>
  );
}

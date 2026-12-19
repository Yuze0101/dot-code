import {
  cleanup,
  computed,
  effect,
  keymap,
  List,
  platform,
  Scroll,
  signal,
  Text,
  View,
  type ListRef,
  type ScrollEvent,
} from "nsh";
import { Input as BaseInput } from "nsh/base";
import {
  Alert,
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  Badge,
  Button,
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Empty,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
  Input,
  Spinner,
  Theme,
} from "nsh-glyph";

export interface FileChangeRow {
  path: string;
  status: "added" | "modified" | "deleted";
  added: number;
  removed: number;
  binary: boolean;
}

export interface EventRow {
  kind: "user" | "assistant" | "tool" | "note";
  text: string;
  streaming: boolean;
  callId: string;
  command: string;
  status: string;
  running: boolean;
  exitCode: number | null;
  durationMs: number;
  outputPath: string;
  outputPreview: string;
  files: FileChangeRow[];
  error: boolean;
}

export interface SessionRow {
  id: string;
  title: string;
  model: string;
  status: string;
  updatedAt: string;
  running: boolean;
}

export interface Snapshot {
  revision: number;
  loading: boolean;
  error: string | null;
  busy: boolean;
  running: boolean;
  cancelling: boolean;
  sessions: SessionRow[];
  totalSessions: number;
  query: string;
  activeId: string | null;
  title: string;
  model: string;
  status: string;
  contextTokens: number;
  costUsd: number | null;
  events: EventRow[];
}

export interface OutputChunk {
  ok: boolean;
  text?: string;
  nextOffset?: number;
  eof?: boolean;
  size?: number;
  error?: string;
}

export interface WorkbenchClient {
  refresh(): string;
  poll(since: number): string | null;
  select(id: string): boolean;
  newSession(): boolean;
  send(text: string): boolean;
  cancel(): boolean;
  setQuery(query: string): boolean;
  renameSession(id: string, title: string): boolean;
  deleteSession(id: string): boolean;
  loadOutput(path: string, offset: number, limit: number): string;
  openOutput(path: string): boolean;
}

interface ToolOutputView {
  expanded: boolean;
  loaded: boolean;
  loading: boolean;
  text: string;
  nextOffset: number;
  eof: boolean;
  size: number;
  error: string | null;
  openState: "idle" | "opened" | "failed";
}

const OUTPUT_CHUNK_BYTES = 65_536;

const EMPTY_SNAPSHOT: Snapshot = {
  revision: 0,
  loading: true,
  error: null,
  busy: false,
  running: false,
  cancelling: false,
  sessions: [],
  totalSessions: 0,
  query: "",
  activeId: null,
  title: "NO SESSION",
  model: "NO MODEL",
  status: "idle",
  contextTokens: 0,
  costUsd: null,
  events: [],
};

Theme.selectTheme("ascii");

function emptyToolOutput(): ToolOutputView {
  return {
    expanded: false,
    loaded: false,
    loading: false,
    text: "",
    nextOffset: 0,
    eof: false,
    size: 0,
    error: null,
    openState: "idle",
  };
}

export function parseSnapshot(raw: string): Snapshot {
  try {
    const value = JSON.parse(raw) as Partial<Snapshot>;
    if (!value || !Array.isArray(value.sessions) || !Array.isArray(value.events)) {
      return EMPTY_SNAPSHOT;
    }
    return {
      ...EMPTY_SNAPSHOT,
      ...value,
      totalSessions: value.totalSessions ?? value.sessions.length,
      query: value.query ?? "",
      cancelling: value.cancelling ?? false,
      status: value.status ?? "idle",
      sessions: value.sessions,
      events: value.events,
    };
  } catch {
    return EMPTY_SNAPSHOT;
  }
}

function parseOutputChunk(raw: string): OutputChunk {
  try {
    return JSON.parse(raw) as OutputChunk;
  } catch {
    return { ok: false, error: "invalid output response" };
  }
}

function formatTokens(value: number): string {
  if (value >= 1_000_000) {
    return `${(value / 1_000_000).toFixed(1)}M`;
  }
  if (value >= 1_000) {
    return `${(value / 1_000).toFixed(1)}K`;
  }
  return String(value);
}

function formatCost(value: number | null): string {
  return value === null ? "$--" : `$${value.toFixed(4)}`;
}

function formatDuration(value: number): string {
  if (value >= 1_000) {
    return `${(value / 1_000).toFixed(1)}s`;
  }
  return `${value}ms`;
}

function shortId(id: string): string {
  return id.length > 10 ? id.slice(-8) : id;
}

function boundedPreview(raw: string): string {
  if (!raw) {
    return "(no output)";
  }
  const normalized = raw.replace(/\r\n/g, "\n");
  const lines = normalized.split("\n");
  const lineLimit = 6;
  const charLimit = 900;
  const lineWidth = 220;
  const kept = lines
    .slice(0, lineLimit)
    .map((line) => (line.length > lineWidth ? `${line.slice(0, lineWidth - 3)}...` : line));
  let text = kept.join("\n");
  if (text.length > charLimit) {
    text = text.slice(0, charLimit);
  }
  if (lines.length > lineLimit || normalized.length > charLimit) {
    return `${text}\n... PREVIEW TRUNCATED`;
  }
  return text;
}

function preserveIndent(raw: string): string {
  if (platform.idiom !== "terminal") {
    return raw;
  }
  return raw
    .replace(/\r\n/g, "\n")
    .split("\n")
    .map((line) => {
      let index = 0;
      let columns = 0;
      while (index < line.length) {
        if (line[index] === " ") {
          columns += 1;
          index += 1;
        } else if (line[index] === "\t") {
          columns = Math.ceil((columns + 1) / 8) * 8;
          index += 1;
        } else {
          break;
        }
      }
      return columns === 0 ? line : `${"\u00A0".repeat(columns)}${line.slice(index)}`;
    })
    .join("\n");
}

function changeMark(status: string): string {
  if (status === "added") {
    return "A";
  }
  if (status === "deleted") {
    return "D";
  }
  return "M";
}

function toolStatusLabel(status: string): string {
  if (status === "ok") {
    return "OK";
  }
  if (status === "cancelled") {
    return "CANCELLED";
  }
  if (status === "stopped") {
    return "STOPPED";
  }
  return status ? status.toUpperCase() : "STOPPED";
}

function toolStatusVariant(status: string): "accent" | "outline" | "destructive" {
  if (status === "ok") {
    return "accent";
  }
  if (status === "cancelled" || status === "stopped") {
    return "outline";
  }
  return "destructive";
}

function StatusBar(props: { snapshot: () => Snapshot }) {
  const status = () => props.snapshot().status.toUpperCase();
  return (
    <View
      testID="status-bar"
      class="flex w-full shrink-0 flex-row items-center gap-2 border-b border-border bg-card px-3 py-2"
    >
      <Badge label="DOT CODE" variant="default" />
      <Text
        testID="active-title"
        class="min-w-0 flex-1 truncate font-mono text-xs font-bold text-foreground"
      >
        {props.snapshot().title}
      </Text>
      <View
        testID="status-model"
        class="flex w-40 shrink-0 items-center overflow-hidden border border-border bg-background px-2 py-1"
      >
        <Text class="w-full truncate font-mono text-[10px] font-bold text-muted-foreground">
          {props.snapshot().model}
        </Text>
      </View>
      <View
        testID="status-context"
        class="flex w-24 shrink-0 items-center justify-end border border-border bg-background px-2 py-1"
      >
        <Text class="font-mono text-[10px] font-bold text-muted-foreground">
          {`CTX ${formatTokens(props.snapshot().contextTokens)}`}
        </Text>
      </View>
      <View
        testID="status-cost"
        class="flex w-20 shrink-0 items-center justify-end border border-border bg-background px-2 py-1"
      >
        <Text class="font-mono text-[10px] font-bold text-muted-foreground">
          {formatCost(props.snapshot().costUsd)}
        </Text>
      </View>
      <View
        testID="status-state"
        class="flex w-24 shrink-0 items-center justify-center border border-border bg-background px-2 py-1"
      >
        <Text class="w-full truncate text-center font-mono text-[10px] font-bold text-foreground">
          {status()}
        </Text>
      </View>
    </View>
  );
}

function SessionRail(props: {
  snapshot: () => Snapshot;
  query: () => string;
  onQuery: (value: string) => void;
  onSelect: (id: string) => void;
  onNew: () => void;
  onRename: () => void;
  onDelete: () => void;
}) {
  const terminal = platform.idiom === "terminal";
  return (
    <View
      testID="session-rail"
      class={`flex ${terminal ? "w-44" : "w-56"} min-h-0 shrink-0 flex-col border-r border-border bg-card`}
    >
      <View class="flex shrink-0 flex-row items-center justify-between gap-2 border-b border-border px-3 py-2">
        <Text class="font-mono text-xs font-bold text-muted-foreground">SESSIONS</Text>
        <Button
          label="NEW"
          variant="ascii"
          size="xs"
          accessibilityLabel="New session"
          disabled={props.snapshot().busy}
          onPress={props.onNew}
        />
      </View>
      <View class="shrink-0 border-b border-border px-2 py-2">
        <Input
          testID="session-filter"
          value={props.query()}
          placeholder="Filter sessions"
          accessibilityLabel="Filter sessions"
          autoCorrect={false}
          autoCapitalize="none"
          class="w-full"
          onChange={(event) => props.onQuery(event.value)}
        />
      </View>
      <Scroll testID="session-list" class="min-h-0 flex-1">
        <View class="flex w-full min-w-0 flex-col gap-1 p-2">
          {props.snapshot().sessions.length === 0 ? (
            <Text class="px-2 py-1 font-mono text-[11px] text-muted-foreground">
              {props.snapshot().totalSessions === 0 ? "NO SESSIONS" : "NO MATCHES"}
            </Text>
          ) : (
            props.snapshot().sessions.map((session) => (
              <View
                testID={`session-row-${session.id}`}
                role="button"
                accessibilityLabel={session.title}
                onPress={() => props.onSelect(session.id)}
                class={`flex w-full min-w-0 flex-row items-center gap-2 py-1.5 pl-2 pr-4 ${
                  session.id === props.snapshot().activeId
                    ? "bg-secondary"
                    : "bg-transparent"
                }`}
              >
                <View class="flex w-4 shrink-0 items-center justify-center">
                  {session.running ? (
                    <Spinner variant="matrix" size="sm" label="Running" />
                  ) : (
                    <Text class="font-mono text-xs text-muted-foreground">●</Text>
                  )}
                </View>
                <Text
                  testID={`session-title-${session.id}`}
                  class="min-w-0 flex-1 truncate font-mono text-xs text-foreground"
                >
                  {session.title}
                </Text>
              </View>
            ))
          )}
        </View>
      </Scroll>
      <View class="flex shrink-0 flex-col gap-1 border-t border-border p-2">
        <Button
          label="RENAME"
          variant="ghost"
          size="xs"
          class="w-full"
          accessibilityLabel="Rename session"
          disabled={props.snapshot().activeId === null || props.snapshot().busy}
          onPress={props.onRename}
        />
        <Button
          label="DELETE"
          variant="ghost"
          size="xs"
          class="w-full"
          accessibilityLabel="Delete session"
          disabled={props.snapshot().activeId === null || props.snapshot().busy}
          onPress={props.onDelete}
        />
        <Text class="pt-1 font-mono text-[10px] text-muted-foreground">
          {props.snapshot().activeId === null
            ? "NO ACTIVE SESSION"
            : `ACTIVE ${shortId(props.snapshot().activeId ?? "")}`}
        </Text>
        <Text class="font-mono text-[10px] text-muted-foreground">
          {props.snapshot().busy ? "HOST BUSY" : "HOST READY"}
        </Text>
      </View>
    </View>
  );
}

function ToolBlock(props: {
  event: () => EventRow;
  output: () => ToolOutputView | undefined;
  onToggle: (event: EventRow) => void;
  onLoadMore: (event: EventRow) => void;
  onOpen: (event: EventRow) => void;
}) {
  const view = () => props.output() ?? emptyToolOutput();
  const displayedOutput = () => {
    const state = view();
    if (!state.expanded) {
      return preserveIndent(boundedPreview(props.event().outputPreview));
    }
    if (state.error !== null) {
      return `OUTPUT ERROR: ${state.error}`;
    }
    if (!state.loaded) {
      return state.loading ? "LOADING OUTPUT..." : "(no output)";
    }
    return preserveIndent(state.text);
  };
  return (
    <View
      testID="tool-call"
      class="flex w-full min-w-0 flex-col gap-2 border border-border bg-card p-3"
    >
      <View class="flex w-full flex-row flex-wrap items-center gap-2">
        <Text class="font-mono text-[11px] font-bold text-primary">BASH</Text>
        {props.event().running ? (
          <Spinner variant="matrix" size="sm" label="Running" />
        ) : (
          <Badge
            label={toolStatusLabel(props.event().status)}
            variant={toolStatusVariant(props.event().status)}
          />
        )}
        {!props.event().running && props.event().exitCode !== null ? (
          <Text class="font-mono text-[10px] text-muted-foreground">
            {`EXIT ${props.event().exitCode}`}
          </Text>
        ) : null}
        {!props.event().running ? (
          <Text class="font-mono text-[10px] text-muted-foreground">
            {formatDuration(props.event().durationMs)}
          </Text>
        ) : null}
      </View>

      <Text testID="tool-command" class="min-w-0 font-mono text-xs font-bold text-foreground">
        {props.event().command ? `$ ${props.event().command}` : "$ command unavailable"}
      </Text>

      {props.event().files.length > 0 ? (
        <View class="flex w-full flex-col gap-1 border-t border-border pt-2">
          {props.event().files.map((file) => (
            <View class="flex w-full flex-row items-center gap-2">
              <Text class="w-4 shrink-0 text-center font-mono text-[11px] font-bold text-primary">
                {changeMark(file.status)}
              </Text>
              <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-foreground">
                {file.path}
              </Text>
              <Text class="shrink-0 font-mono text-[10px] text-muted-foreground">
                {file.binary ? "BIN" : `+${file.added} -${file.removed}`}
              </Text>
            </View>
          ))}
        </View>
      ) : null}

      <View class="flex w-full flex-row items-center gap-2 border-t border-border pt-2">
        <Text class="font-mono text-[10px] font-bold text-muted-foreground">OUTPUT</Text>
        <View class="flex-1" />
        <Button
          label="OPEN FILE"
          variant="ghost"
          size="xs"
          accessibilityLabel="Open output file"
          disabled={!props.event().outputPath}
          onPress={() => props.onOpen(props.event())}
        />
        <Button
          label={view().expanded ? "COLLAPSE" : "EXPAND"}
          variant="ghost"
          size="xs"
          accessibilityLabel={view().expanded ? "Collapse output" : "Expand output"}
          onPress={() => props.onToggle(props.event())}
        />
      </View>

      <Scroll
        class={`w-full border border-border bg-background p-2 ${
          view().expanded ? "max-h-[320px]" : "max-h-[112px]"
        }`}
      >
        <Text
          testID="tool-output"
          class="w-full font-mono text-[11px] leading-relaxed text-foreground"
        >
          {displayedOutput()}
        </Text>
      </Scroll>

      <If when={view().expanded && view().loaded && !view().eof}>
        <View class="flex w-full flex-row items-center gap-2">
          <Text
            testID="output-progress"
            class="min-w-0 flex-1 font-mono text-[10px] text-muted-foreground"
          >
            {`${view().nextOffset} / ${view().size} BYTES`}
          </Text>
          <Button
            label="LOAD MORE"
            variant="outline"
            size="xs"
            accessibilityLabel="Load more output"
            onPress={() => props.onLoadMore(props.event())}
          />
        </View>
      </If>

      <If when={view().openState !== "idle"}>
        <Text
          testID="open-output-state"
          class={`font-mono text-[10px] font-bold ${
            view().openState === "opened" ? "text-muted-foreground" : "text-destructive"
          }`}
        >
          {view().openState === "opened" ? "OPENED OUTPUT FILE" : "COULD NOT OPEN OUTPUT FILE"}
        </Text>
      </If>

      <Text
        testID="tool-output-path"
        class="w-full font-mono text-[10px] text-muted-foreground"
      >
        {props.event().outputPath || "NO OUTPUT FILE"}
      </Text>
    </View>
  );
}

function EventView(props: {
  event: () => EventRow;
  last: () => boolean;
  output: () => ToolOutputView | undefined;
  onToggleOutput: (event: EventRow) => void;
  onLoadMoreOutput: (event: EventRow) => void;
  onOpenOutput: (event: EventRow) => void;
}) {
  return (
    <View testID={props.last() ? "last-event" : undefined} class="w-full min-w-0">
      <If when={props.event().kind === "user"}>
        <View
          testID="user-message"
          class="flex w-full min-w-0 flex-col gap-1 border-l-2 border-primary py-1 pl-3"
        >
          <Text class="font-mono text-[11px] font-bold text-primary">YOU</Text>
          <Text class="w-full font-mono text-sm leading-relaxed text-foreground">
            {props.event().text}
          </Text>
        </View>
      </If>
      <If when={props.event().kind === "assistant"}>
        <View
          testID="assistant-message"
          class="flex w-full min-w-0 flex-col gap-1 py-1"
        >
          <View class="flex flex-row items-center gap-2">
            <Text class="font-mono text-[11px] font-bold text-primary">ASSISTANT</Text>
            <If when={props.event().streaming}>
              <View class="flex flex-row items-center gap-2">
                <Spinner variant="matrix" size="sm" label="Streaming" />
                <Badge label="STREAMING" variant="outline" />
              </View>
            </If>
          </View>
          <Text class="w-full font-mono text-sm leading-relaxed text-foreground">
            {props.event().text}
          </Text>
        </View>
      </If>
      <If when={props.event().kind === "tool"}>
        <ToolBlock
          event={props.event}
          output={props.output}
          onToggle={props.onToggleOutput}
          onLoadMore={props.onLoadMoreOutput}
          onOpen={props.onOpenOutput}
        />
      </If>
      <If when={props.event().kind === "note"}>
        <View
          testID="note-row"
          class={`flex w-full min-w-0 flex-row items-start gap-2 border-l-2 px-2 py-1 ${
            props.event().error ? "border-destructive" : "border-border"
          }`}
        >
          <Text
            class={`font-mono text-[11px] font-bold ${
              props.event().error ? "text-destructive" : "text-muted-foreground"
            }`}
          >
            {props.event().error ? "ERR" : "NOTE"}
          </Text>
          <Text class="min-w-0 flex-1 font-mono text-xs text-muted-foreground">
            {props.event().text}
          </Text>
        </View>
      </If>
    </View>
  );
}

function Transcript(props: {
  snapshot: () => Snapshot;
  client: WorkbenchClient;
  onRetry: () => void;
}) {
  const events = () => props.snapshot().events;
  const outputs = signal<Record<string, ToolOutputView>>({});
  const following = signal(true);
  const list = signal<ListRef | undefined>(undefined);
  const outputKey = (event: EventRow) =>
    `${props.snapshot().activeId ?? ""}:${event.callId || event.outputPath || event.command}`;

  const updateOutput = (key: string, patch: (current: ToolOutputView) => ToolOutputView) => {
    outputs.update((current) => ({
      ...current,
      [key]: patch(current[key] ?? emptyToolOutput()),
    }));
  };

  const loadChunk = (key: string, path: string, offset: number, append: boolean) => {
    updateOutput(key, (current) => ({ ...current, loading: true, error: null }));
    const chunk = parseOutputChunk(props.client.loadOutput(path, offset, OUTPUT_CHUNK_BYTES));
    if (!chunk.ok) {
      updateOutput(key, (current) => ({
        ...current,
        loading: false,
        error: chunk.error ?? "output unavailable",
      }));
      return;
    }
    updateOutput(key, (current) => ({
      ...current,
      loaded: true,
      loading: false,
      error: null,
      text: append ? current.text + (chunk.text ?? "") : (chunk.text ?? ""),
      nextOffset: chunk.nextOffset ?? current.nextOffset,
      eof: chunk.eof ?? true,
      size: chunk.size ?? current.size,
    }));
  };

  const toggleOutput = (event: EventRow) => {
    const key = outputKey(event);
    const current = outputs()[key] ?? emptyToolOutput();
    if (current.expanded) {
      updateOutput(key, (state) => ({ ...state, expanded: false }));
      return;
    }
    updateOutput(key, (state) => ({ ...state, expanded: true }));
    if (!current.loaded) {
      loadChunk(key, event.outputPath, 0, false);
    }
  };

  const loadMoreOutput = (event: EventRow) => {
    const key = outputKey(event);
    const current = outputs()[key] ?? emptyToolOutput();
    if (!current.loaded || current.eof || current.loading) {
      return;
    }
    loadChunk(key, event.outputPath, current.nextOffset, true);
  };

  const openOutput = (event: EventRow) => {
    const key = outputKey(event);
    const opened = props.client.openOutput(event.outputPath);
    updateOutput(key, (current) => ({
      ...current,
      openState: opened ? "opened" : "failed",
    }));
  };

  const scrollToEnd = () => {
    following.set(true);
    list()?.scrollToEnd({ animated: false });
  };

  const onScroll = (event: ScrollEvent) => {
    const remaining = event.contentSize.height - event.offset.y - event.size.height;
    following.set(remaining <= 32);
  };

  const emptyState = () => {
    if (props.snapshot().loading) {
      return (
        <View
          testID="loading-state"
          class="flex w-full flex-row items-center gap-2 border border-border bg-card p-3"
        >
          <Spinner variant="matrix" size="sm" label="Loading" />
          <Text class="font-mono text-xs text-muted-foreground">
            WAITING FOR HOST EVENTS
          </Text>
        </View>
      );
    }
    return (
      <Empty testID="empty-state" class="w-full">
        <EmptyHeader>
          <EmptyMedia variant="icon" icon="terminal" />
          <EmptyTitle
            title={
              props.snapshot().totalSessions === 0
                ? "Start a session"
                : "No messages yet"
            }
          />
          <EmptyDescription
            description={
              props.snapshot().totalSessions === 0
                ? "Create a session, then describe the task for Dot Code."
                : "Write a message below to continue this session."
            }
          />
        </EmptyHeader>
      </Empty>
    );
  };

  return (
    <View testID="transcript" class="flex min-h-0 min-w-0 flex-1 flex-col bg-background">
      <View class="flex w-full shrink-0 flex-row items-center gap-2 border-b border-border px-4 py-2">
        <Text class="font-mono text-xs font-bold text-muted-foreground">TRANSCRIPT</Text>
        <View class="flex-1" />
        <Text class="font-mono text-[10px] text-muted-foreground">
          {`${events().length} EVENTS`}
        </Text>
        <Text
          testID="follow-state"
          class="font-mono text-[10px] font-bold text-muted-foreground"
        >
          {following() ? "FOLLOWING" : "PAUSED"}
        </Text>
        <If when={!following()}>
          <Button
            label="LATEST"
            variant="ghost"
            size="xs"
            accessibilityLabel="Scroll to latest"
            onPress={scrollToEnd}
          />
        </If>
      </View>

      <List
        testID="transcript-list"
        accessibilityLabel="Conversation"
        class="min-h-0 flex-1"
        contentClass="gap-3 p-4"
        each={events()}
        keyExtractor={(event, index) => `${index}:${event.kind}:${event.callId}`}
        initialScrollAtEnd
        maintainVisibleContentPosition={{ autoscrollToBottomThreshold: 32 }}
        ref={(node) => list.set(node)}
        onScroll={onScroll}
        header={() => {
          if (props.snapshot().error !== null) {
            return (
              <View class="w-full pb-3">
                <Alert title="HOST ERROR" tone="danger" class="w-full">
                  <Text class="font-mono text-xs text-foreground">
                    {props.snapshot().error ?? ""}
                  </Text>
                  <View class="flex w-full flex-row gap-2 pt-1">
                    <Button label="RETRY" variant="outline" size="xs" onPress={props.onRetry} />
                  </View>
                </Alert>
              </View>
            );
          }
          return null;
        }}
        empty={() => <View class="w-full">{emptyState()}</View>}
      >
        {(event, index) => (
          <EventView
            event={event}
            last={() => index() === events().length - 1}
            output={() => outputs()[outputKey(event())]}
            onToggleOutput={toggleOutput}
            onLoadMoreOutput={loadMoreOutput}
            onOpenOutput={openOutput}
          />
        )}
      </List>
    </View>
  );
}

function Composer(props: {
  snapshot: () => Snapshot;
  draft: () => string;
  onDraft: (value: string) => void;
  onSend: () => void;
  onCancel: () => void;
}) {
  const statusLabel = () => {
    if (props.snapshot().running) {
      return props.snapshot().cancelling ? "CANCELLING" : "RUNNING";
    }
    return props.snapshot().status.toUpperCase();
  };
  const statusVariant = (): "accent" | "outline" | "destructive" => {
    if (props.snapshot().running) {
      return "accent";
    }
    if (props.snapshot().status === "error") {
      return "destructive";
    }
    return "outline";
  };
  return (
    <View
      testID="composer"
      class="flex w-full shrink-0 flex-col gap-2 border-t border-border bg-card px-4 py-3"
    >
      <View class="flex w-full flex-row items-center gap-2">
        <Text class="font-mono text-sm font-bold text-primary">{">"}</Text>
        <Text class="min-w-0 flex-1 truncate font-mono text-[10px] text-muted-foreground">
          {props.snapshot().activeId === null
            ? "NEW SESSION"
            : `SESSION ${shortId(props.snapshot().activeId ?? "")}`}
        </Text>
        <Badge
          testID="composer-status"
          label={statusLabel()}
          variant={statusVariant()}
          dot={props.snapshot().running}
        />
      </View>
      <View class="flex w-full flex-row items-end gap-2">
        <BaseInput
          testID="composer-input"
          value={props.draft()}
          multiline
          submitBehavior="submit"
          autoCorrect={false}
          placeholder="Describe the next coding task..."
          accessibilityLabel="Message Dot Code"
          class="min-h-16 min-w-0 flex-1 border border-input bg-card p-3 font-mono text-sm leading-relaxed text-foreground outline-none focus-visible:border-primary"
          onChange={(event) => props.onDraft(event.value)}
          onSubmit={() => props.onSend()}
        />
        <If
          when={props.snapshot().running}
          else={
            <Button
              label="SEND"
              size="sm"
              disabled={props.snapshot().busy || props.draft().trim().length === 0}
              onPress={props.onSend}
            />
          }
        >
          <Button
            label={props.snapshot().cancelling ? "CANCELLING" : "CANCEL"}
            variant="destructive"
            size="sm"
            disabled={props.snapshot().cancelling}
            accessibilityLabel="Cancel run"
            onPress={props.onCancel}
          />
        </If>
      </View>
    </View>
  );
}

export function WorkspaceView(props: { client: WorkbenchClient }) {
  const state = signal<Snapshot>(parseSnapshot(props.client.refresh()));
  let seen = state().revision;
  const draft = signal("");
  const query = signal(state().query);
  const renaming = signal<string | null>(null);
  const renameDraft = signal("");
  const pendingDelete = signal<string | null>(null);

  const applySnapshot = (next: Snapshot) => {
    seen = next.revision;
    state.set(next);
    query.set(next.query);
  };

  const timer = setInterval(() => {
    const raw = props.client.poll(seen);
    if (raw !== null) {
      applySnapshot(parseSnapshot(raw));
    }
  }, 80);
  cleanup(() => clearInterval(timer));

  const refresh = () => applySnapshot(parseSnapshot(props.client.refresh()));
  const select = (id: string) => {
    props.client.select(id);
  };
  const newSession = () => {
    if (props.client.newSession()) {
      draft.set("");
    }
  };
  const changeQuery = (value: string) => {
    query.set(value);
    props.client.setQuery(value);
  };
  const send = () => {
    const text = draft().trim();
    if (!text) {
      return;
    }
    if (props.client.send(text)) {
      draft.set("");
    }
  };
  const cancelRun = () => {
    if (state().running && !state().cancelling) {
      props.client.cancel();
    }
  };
  const startRename = () => {
    const id = state().activeId;
    if (!id) {
      return;
    }
    const session = state().sessions.find((item) => item.id === id);
    renameDraft.set(session?.title ?? state().title);
    renaming.set(id);
  };
  const finishRename = () => {
    const id = renaming();
    const title = renameDraft().trim();
    if (!id || !title) {
      return;
    }
    if (props.client.renameSession(id, title)) {
      renaming.set(null);
      renameDraft.set("");
    }
  };
  const requestDelete = () => {
    if (state().activeId) {
      pendingDelete.set(state().activeId);
    }
  };
  const confirmDelete = () => {
    const id = pendingDelete();
    if (!id) {
      return;
    }
    if (props.client.deleteSession(id)) {
      pendingDelete.set(null);
      if (state().activeId === id) {
        draft.set("");
      }
    }
  };
  const pendingDeleteTitle = () => {
    const id = pendingDelete();
    return state().sessions.find((session) => session.id === id)?.title ?? "this session";
  };
  const canCancelWithEscape = computed(
    () =>
      state().running &&
      !state().cancelling &&
      renaming() === null &&
      pendingDelete() === null,
  );

  effect(() => {
    if (!canCancelWithEscape()) {
      return;
    }
    return keymap.bind("escape", () => cancelRun(), { when: "always" });
  });

  return (
    <View
      testID={platform.idiom === "terminal" ? "terminal-shell" : "app-shell"}
      class="flex h-full min-h-0 w-full flex-1 flex-col bg-background text-foreground"
    >
      <StatusBar snapshot={state} />
      <View class="flex min-h-0 flex-1 flex-row">
        <SessionRail
          snapshot={state}
          query={query}
          onQuery={changeQuery}
          onSelect={select}
          onNew={newSession}
          onRename={startRename}
          onDelete={requestDelete}
        />
        <View testID="conversation-pane" class="flex min-h-0 min-w-0 flex-1 flex-col">
          <Transcript snapshot={state} client={props.client} onRetry={refresh} />
          <Composer
            snapshot={state}
            draft={draft}
            onDraft={(value) => draft.set(value)}
            onSend={send}
            onCancel={cancelRun}
          />
        </View>
      </View>

      <Dialog
        open={renaming() !== null}
        onOpenChange={({ open }) => {
          if (!open) {
            renaming.set(null);
            renameDraft.set("");
          }
        }}
      >
        <DialogContent showCloseButton={false}>
          <DialogHeader>
            <DialogTitle text="Rename session" />
          </DialogHeader>
          <View class="w-full py-2">
            <Input
              testID="rename-input"
              value={renameDraft()}
              placeholder="Session title"
              accessibilityLabel="Session title"
              autoFocus
              autoCorrect={false}
              submitBehavior="submit"
              class="w-full"
              onChange={(event) => renameDraft.set(event.value)}
              onSubmit={() => finishRename()}
            />
          </View>
          <DialogFooter>
            <Button
              label="CANCEL"
              variant="ghost"
              size="sm"
              accessibilityLabel="Cancel rename"
              onPress={() => {
                renaming.set(null);
                renameDraft.set("");
              }}
            />
            <Button
              label="SAVE"
              size="sm"
              accessibilityLabel="Save session title"
              disabled={renameDraft().trim().length === 0}
              onPress={finishRename}
            />
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <AlertDialog
        open={pendingDelete() !== null}
        onOpenChange={({ open }) => {
          if (!open) {
            pendingDelete.set(null);
          }
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle text="Delete session?" />
            <AlertDialogDescription text={`Move "${pendingDeleteTitle()}" to trash?`} />
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel
              label="CANCEL"
              accessibilityLabel="Cancel delete"
              onPress={() => pendingDelete.set(null)}
            />
            <AlertDialogAction
              label="DELETE"
              variant="destructive"
              accessibilityLabel="Confirm delete session"
              onPress={confirmDelete}
            />
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </View>
  );
}

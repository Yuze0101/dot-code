import {
  cleanup,
  platform,
  Scroll,
  signal,
  Text,
  View,
} from "nsh";
import {
  Alert,
  Badge,
  Button,
  Empty,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
  Spinner,
  Textarea,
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
  sessions: SessionRow[];
  activeId: string | null;
  title: string;
  model: string;
  contextTokens: number;
  costUsd: number | null;
  events: EventRow[];
}

export interface WorkbenchClient {
  refresh(): string;
  poll(since: number): string | null;
  select(id: string): boolean;
  newSession(): boolean;
  send(text: string): boolean;
}

const EMPTY_SNAPSHOT: Snapshot = {
  revision: 0,
  loading: true,
  error: null,
  busy: false,
  running: false,
  sessions: [],
  activeId: null,
  title: "NO SESSION",
  model: "NO MODEL",
  contextTokens: 0,
  costUsd: null,
  events: [],
};

Theme.selectTheme("ascii");

export function parseSnapshot(raw: string): Snapshot {
  try {
    const value = JSON.parse(raw) as Partial<Snapshot>;
    if (!value || !Array.isArray(value.sessions) || !Array.isArray(value.events)) {
      return EMPTY_SNAPSHOT;
    }
    return { ...EMPTY_SNAPSHOT, ...value, sessions: value.sessions, events: value.events };
  } catch {
    return EMPTY_SNAPSHOT;
  }
}

function clip(value: string, max: number): string {
  return value.length > max ? `${value.slice(0, max - 3)}...` : value;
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

function boundedPreview(raw: string, expanded: boolean): string {
  if (!raw) {
    return "(no output)";
  }
  const normalized = raw.replace(/\r\n/g, "\n");
  const lines = normalized.split("\n");
  const lineLimit = expanded ? 24 : 6;
  const charLimit = expanded ? 3_200 : 900;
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

function changeMark(status: string): string {
  if (status === "added") {
    return "A";
  }
  if (status === "deleted") {
    return "D";
  }
  return "M";
}

function StatusBar(props: { snapshot: () => Snapshot }) {
  return (
    <View
      testID="status-bar"
      class="flex w-full shrink-0 flex-row items-center gap-3 border-b border-border bg-card px-3 py-2"
    >
      <Badge label="DOT CODE" variant="default" />
      <Text
        testID="active-title"
        class="min-w-0 flex-1 truncate font-mono text-xs font-bold text-foreground"
      >
        {props.snapshot().title}
      </Text>
      <Badge label={clip(props.snapshot().model, 26)} variant="outline" />
      <Badge label={`CTX ${formatTokens(props.snapshot().contextTokens)}`} variant="secondary" />
      <Badge label={formatCost(props.snapshot().costUsd)} variant="outline" />
      {props.snapshot().running ? <Spinner variant="matrix" size="sm" label="Running" /> : null}
    </View>
  );
}

function SessionRail(props: {
  snapshot: () => Snapshot;
  onSelect: (id: string) => void;
  onNew: () => void;
}) {
  const terminal = platform.idiom === "terminal";
  const titleLimit = terminal ? 15 : 24;
  return (
    <View
      testID="session-rail"
      class={`flex ${terminal ? "w-40" : "w-56"} min-h-0 shrink-0 flex-col border-r border-border bg-card`}
    >
      <View class="flex shrink-0 flex-row items-center justify-between gap-2 border-b border-border px-3 py-2">
        <Text class="font-mono text-xs font-bold text-muted-foreground">
          {terminal ? "SESSIONS" : "SESSIONS"}
        </Text>
        <Button
          label="NEW"
          variant="ascii"
          size="xs"
          accessibilityLabel="New session"
          disabled={props.snapshot().busy}
          onPress={props.onNew}
        />
      </View>
      <Scroll class="min-h-0 flex-1">
        <View class="flex w-full flex-col gap-1 p-2">
          {props.snapshot().sessions.length === 0 ? (
            <Text class="px-2 py-1 font-mono text-[11px] text-muted-foreground">NO SESSIONS</Text>
          ) : (
            props.snapshot().sessions.map((session) => (
              <View class="flex w-full flex-row items-center gap-1">
                {session.running ? (
                  <Spinner variant="matrix" size="sm" label="Running" />
                ) : (
                  <Text class="w-4 shrink-0 text-center font-mono text-xs text-muted-foreground">
                    ●
                  </Text>
                )}
                <Button
                  label={clip(session.title, titleLimit)}
                  variant={session.id === props.snapshot().activeId ? "secondary" : "ghost"}
                  size="xs"
                  class="min-w-0 flex-1 justify-start"
                  accessibilityLabel={session.title}
                  onPress={() => props.onSelect(session.id)}
                />
              </View>
            ))
          )}
        </View>
      </Scroll>
      <View class="flex shrink-0 flex-col gap-1 border-t border-border px-3 py-2">
        <Text class="font-mono text-[10px] text-muted-foreground">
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

function ToolBlock(props: { event: EventRow }) {
  const expanded = signal(false);
  return (
    <View
      testID="tool-call"
      class="flex w-full min-w-0 flex-col gap-2 border border-border bg-card p-3"
    >
      <View class="flex w-full flex-row flex-wrap items-center gap-2">
        <Text class="font-mono text-[11px] font-bold text-primary">BASH</Text>
        {props.event.running ? (
          <Spinner variant="matrix" size="sm" label="Running" />
        ) : (
          <Badge
            label={props.event.status === "ok" ? "OK" : clip(props.event.status.toUpperCase(), 12)}
            variant={props.event.status === "ok" ? "accent" : "destructive"}
          />
        )}
        {!props.event.running && props.event.exitCode !== null ? (
          <Text class="font-mono text-[10px] text-muted-foreground">
            {`EXIT ${props.event.exitCode}`}
          </Text>
        ) : null}
        {!props.event.running ? (
          <Text class="font-mono text-[10px] text-muted-foreground">
            {formatDuration(props.event.durationMs)}
          </Text>
        ) : null}
      </View>

      <Text testID="tool-command" class="min-w-0 font-mono text-xs font-bold text-foreground">
        {props.event.command ? `$ ${props.event.command}` : "$ command unavailable"}
      </Text>

      {props.event.files.length > 0 ? (
        <View class="flex w-full flex-col gap-1 border-t border-border pt-2">
          {props.event.files.map((file) => (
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

      <View class="flex w-full flex-row items-center justify-between gap-2 border-t border-border pt-2">
        <Text class="font-mono text-[10px] font-bold text-muted-foreground">OUTPUT</Text>
        <Button
          label={expanded() ? "COLLAPSE" : "EXPAND"}
          variant="ghost"
          size="xs"
          expanded={expanded()}
          onPress={() => expanded.update((value) => !value)}
        />
      </View>

      <Scroll
        class={`w-full border border-border bg-background p-2 ${
          expanded() ? "max-h-[320px]" : "max-h-[112px]"
        }`}
      >
        <Text
          testID="tool-output"
          class="w-full font-mono text-[11px] leading-relaxed text-foreground"
        >
          {boundedPreview(props.event.outputPreview, expanded())}
        </Text>
      </Scroll>

      <Text
        testID="tool-output-path"
        class="w-full font-mono text-[10px] text-muted-foreground"
      >
        {props.event.outputPath || "NO OUTPUT FILE"}
      </Text>
    </View>
  );
}

function Transcript(props: { snapshot: () => Snapshot; onRetry: () => void }) {
  const events = () => props.snapshot().events;
  const empty = () => events().length === 0 && !props.snapshot().loading && props.snapshot().error === null;
  return (
    <View testID="transcript" class="flex min-h-0 min-w-0 flex-1 flex-col bg-background">
      <View class="flex w-full shrink-0 flex-row items-center gap-2 border-b border-border px-4 py-2">
        <Text class="font-mono text-xs font-bold text-muted-foreground">TRANSCRIPT</Text>
        <View class="flex-1" />
        <Text class="font-mono text-[10px] text-muted-foreground">
          {`${events().length} EVENTS`}
        </Text>
      </View>

      <Scroll class="min-h-0 flex-1">
        <View class="flex w-full min-w-0 flex-col gap-3 p-4">
          {props.snapshot().error !== null ? (
            <Alert title="HOST ERROR" tone="danger" class="w-full">
              <Text class="font-mono text-xs text-foreground">{props.snapshot().error ?? ""}</Text>
              <View class="flex w-full flex-row gap-2 pt-1">
                <Button label="RETRY" variant="outline" size="xs" onPress={props.onRetry} />
              </View>
            </Alert>
          ) : null}

          {props.snapshot().loading && events().length === 0 ? (
            <View
              testID="loading-state"
              class="flex w-full flex-row items-center gap-2 border border-border bg-card p-3"
            >
              <Spinner variant="matrix" size="sm" label="Loading" />
              <Text class="font-mono text-xs text-muted-foreground">
                WAITING FOR HOST EVENTS
              </Text>
            </View>
          ) : null}

          {empty() ? (
            <Empty testID="empty-state" class="w-full">
              <EmptyHeader>
                <EmptyMedia variant="icon" icon="terminal" />
                <EmptyTitle
                  title={
                    props.snapshot().sessions.length === 0
                      ? "Start a session"
                      : "No messages yet"
                  }
                />
                <EmptyDescription
                  description={
                    props.snapshot().sessions.length === 0
                      ? "Create a session, then describe the task for Dot Code."
                      : "Write a message below to continue this session."
                  }
                />
              </EmptyHeader>
            </Empty>
          ) : null}

          {events().map((event) => {
            if (event.kind === "user") {
              return (
                <View
                  testID="user-message"
                  class="flex w-full min-w-0 flex-col gap-1 border-l-2 border-primary py-1 pl-3"
                >
                  <Text class="font-mono text-[11px] font-bold text-primary">YOU</Text>
                  <Text class="w-full font-mono text-sm leading-relaxed text-foreground">
                    {event.text}
                  </Text>
                </View>
              );
            }
            if (event.kind === "assistant") {
              return (
                <View
                  testID="assistant-message"
                  class="flex w-full min-w-0 flex-col gap-1 py-1"
                >
                  <View class="flex flex-row items-center gap-2">
                    <Text class="font-mono text-[11px] font-bold text-primary">ASSISTANT</Text>
                    {event.streaming ? (
                      <Spinner variant="matrix" size="sm" label="Streaming" />
                    ) : null}
                    {event.streaming ? (
                      <Badge label="STREAMING" variant="outline" />
                    ) : null}
                  </View>
                  <Text class="w-full font-mono text-sm leading-relaxed text-foreground">
                    {event.text}
                  </Text>
                </View>
              );
            }
            if (event.kind === "tool") {
              return <ToolBlock event={event} />;
            }
            return (
              <View
                testID="note-row"
                class={`flex w-full min-w-0 flex-row items-start gap-2 border-l-2 px-2 py-1 ${
                  event.error ? "border-destructive" : "border-border"
                }`}
              >
                <Text
                  class={`font-mono text-[11px] font-bold ${
                    event.error ? "text-destructive" : "text-muted-foreground"
                  }`}
                >
                  {event.error ? "ERR" : "NOTE"}
                </Text>
                <Text class="min-w-0 flex-1 font-mono text-xs text-muted-foreground">
                  {event.text}
                </Text>
              </View>
            );
          })}
        </View>
      </Scroll>
    </View>
  );
}

function Composer(props: {
  snapshot: () => Snapshot;
  draft: () => string;
  onDraft: (value: string) => void;
  onSend: () => void;
}) {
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
        {props.snapshot().running ? (
          <Badge label="RUNNING" variant="accent" dot />
        ) : (
          <Badge label="IDLE" variant="outline" />
        )}
      </View>
      <View class="flex w-full flex-row items-end gap-2">
        <Textarea
          value={props.draft()}
          placeholder="Describe the next coding task..."
          accessibilityLabel="Message Dot Code"
          class="min-h-16 min-w-0 flex-1"
          onChange={(event) => props.onDraft(event.value)}
        />
        <Button
          label="SEND"
          size="sm"
          loading={props.snapshot().running}
          disabled={props.snapshot().busy || props.draft().trim().length === 0}
          onPress={props.onSend}
        />
      </View>
    </View>
  );
}

export function WorkspaceView(props: { client: WorkbenchClient }) {
  const state = signal<Snapshot>(parseSnapshot(props.client.refresh()));
  let seen = state().revision;
  const draft = signal("");
  const timer = setInterval(() => {
    const raw = props.client.poll(seen);
    if (raw !== null) {
      const next = parseSnapshot(raw);
      seen = next.revision;
      state.set(next);
    }
  }, 80);
  cleanup(() => clearInterval(timer));

  const refresh = () => state.set(parseSnapshot(props.client.refresh()));
  const select = (id: string) => {
    props.client.select(id);
  };
  const newSession = () => {
    if (props.client.newSession()) {
      draft.set("");
    }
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

  return (
    <View
      testID={platform.idiom === "terminal" ? "terminal-shell" : "app-shell"}
      class="flex h-full min-h-0 w-full flex-col bg-background text-foreground"
    >
      <StatusBar snapshot={state} />
      <View class="flex min-h-0 flex-1 flex-row">
        <SessionRail snapshot={state} onSelect={select} onNew={newSession} />
        <View testID="conversation-pane" class="flex min-h-0 min-w-0 flex-1 flex-col">
          <Transcript snapshot={state} onRetry={refresh} />
          <Composer
            snapshot={state}
            draft={draft}
            onDraft={(value) => draft.set(value)}
            onSend={send}
          />
        </View>
      </View>
    </View>
  );
}

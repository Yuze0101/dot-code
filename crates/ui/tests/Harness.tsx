import { host, mount } from "nsh";
import { Window } from "nsh/desktop";
import {
  type EventRow,
  type SessionRow,
  type Snapshot,
  type WorkbenchClient,
  WorkspaceView,
} from "../src/workspace";

interface StreamChunk {
  afterPolls: number;
  text: string;
}

interface Fixture {
  snapshot: Snapshot;
  eventsBySession?: Record<string, EventRow[]>;
  outputs?: Record<string, string>;
  outputChunkSize?: number;
  holdRun?: boolean;
  stream?: StreamChunk[];
}

const fallback: Fixture = {
  snapshot: {
    revision: 1,
    loading: false,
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
  },
};

function readFixture(): Fixture {
  const raw = host.params.fixture;
  if (typeof raw !== "string") {
    return fallback;
  }
  try {
    return JSON.parse(raw) as Fixture;
  } catch {
    return fallback;
  }
}

function blankEvent(kind: EventRow["kind"]): EventRow {
  return {
    kind,
    text: "",
    streaming: false,
    callId: "",
    command: "",
    status: "",
    running: false,
    exitCode: null,
    durationMs: 0,
    outputPath: "",
    outputPreview: "",
    files: [],
    error: false,
  };
}

function filterSessions(sessions: SessionRow[], query: string): SessionRow[] {
  const needle = query.trim().toLowerCase();
  if (!needle) {
    return sessions;
  }
  return sessions.filter((session) =>
    [session.title, session.model, session.status, session.id].some((value) =>
      value.toLowerCase().includes(needle),
    ),
  );
}

class FakeWorkbench implements WorkbenchClient {
  current: Snapshot;
  allSessions: SessionRow[];
  eventsBySession: Record<string, EventRow[]>;
  outputs: Record<string, string>;
  outputChunkSize?: number;
  holdRun: boolean;
  stream: StreamChunk[];
  streamIndex = 0;
  pollCount = 0;
  runningSession: string | null;
  revision: number;
  nextSession = 1;

  constructor(fixture: Fixture) {
    this.current = {
      ...fixture.snapshot,
      query: fixture.snapshot.query ?? "",
      totalSessions: fixture.snapshot.sessions.length,
    };
    this.allSessions = fixture.snapshot.sessions.map((session) => ({ ...session }));
    this.eventsBySession = {};
    for (const [id, events] of Object.entries(fixture.eventsBySession ?? {})) {
      this.eventsBySession[id] = events.map((event) => ({ ...event, files: event.files.map((file) => ({ ...file })) }));
    }
    if (this.current.activeId) {
      this.eventsBySession[this.current.activeId] = this.current.events.map((event) => ({
        ...event,
        files: event.files.map((file) => ({ ...file })),
      }));
    }
    this.outputs = fixture.outputs ?? {};
    this.outputChunkSize = fixture.outputChunkSize;
    this.holdRun = fixture.holdRun ?? false;
    this.stream = fixture.stream ?? [];
    this.revision = fixture.snapshot.revision;
    this.runningSession =
      fixture.snapshot.busy && fixture.snapshot.activeId ? fixture.snapshot.activeId : null;
  }

  refresh(): string {
    return JSON.stringify(this.current);
  }

  poll(since: number): string | null {
    this.pollCount += 1;
    if (this.stream.length > 0) {
      while (
        this.streamIndex < this.stream.length &&
        this.pollCount >= this.stream[this.streamIndex].afterPolls
      ) {
        this.appendStreamChunk(this.stream[this.streamIndex].text);
        this.streamIndex += 1;
      }
      if (this.streamIndex >= this.stream.length && this.runningSession) {
        this.finishStream();
      }
    }
    return this.revision === since ? null : JSON.stringify(this.current);
  }

  select(id: string): boolean {
    const session = this.allSessions.find((item) => item.id === id);
    if (!session) {
      return false;
    }
    this.current = {
      ...this.current,
      activeId: id,
      title: session.title,
      model: session.model,
      events: this.copyEvents(id),
      loading: false,
      error: null,
    };
    this.publish();
    return true;
  }

  newSession(): boolean {
    if (this.runningSession !== null) {
      return false;
    }
    const id = `session-new-${this.nextSession}`;
    this.nextSession += 1;
    const row: SessionRow = {
      id,
      title: "New chat",
      model: this.current.model,
      status: "idle",
      updatedAt: "now",
      running: false,
    };
    this.allSessions = [row, ...this.allSessions];
    this.eventsBySession[id] = [];
    this.current = {
      ...this.current,
      activeId: id,
      title: row.title,
      events: [],
      contextTokens: 0,
      costUsd: null,
      loading: false,
      error: null,
    };
    this.publish();
    return true;
  }

  send(text: string): boolean {
    if (this.runningSession !== null) {
      return false;
    }
    if (!this.current.activeId && !this.newSession()) {
      return false;
    }
    const activeId = this.current.activeId;
    if (!activeId) {
      return false;
    }
    const user = blankEvent("user");
    user.text = text;
    const assistant = blankEvent("assistant");
    assistant.text = this.holdRun ? "" : `ECHO ${text}`;
    assistant.streaming = this.holdRun;
    const events = [...this.copyEvents(activeId), user, assistant];
    const title =
      this.current.title === "New chat" || this.current.title === "NO SESSION"
        ? text
        : this.current.title;
    this.eventsBySession[activeId] = events;
    this.setSession(activeId, {
      title,
      status: this.holdRun ? "running" : "completed",
    });
    if (this.holdRun) {
      this.runningSession = activeId;
    }
    this.current = {
      ...this.current,
      events,
      title,
      loading: false,
      error: null,
    };
    this.publish();
    return true;
  }

  cancel(): boolean {
    if (this.runningSession === null) {
      return false;
    }
    const id = this.runningSession;
    const events = this.copyEvents(id).map((event) => {
      if (event.kind === "assistant" && event.streaming) {
        return { ...event, streaming: false };
      }
      if (event.kind === "tool" && event.running) {
        return { ...event, running: false, status: "cancelled" };
      }
      return event;
    });
    this.eventsBySession[id] = events;
    this.setSession(id, { status: "cancelled" });
    this.runningSession = null;
    this.current = { ...this.current, events, cancelling: false, error: null };
    this.publish();
    return true;
  }

  setQuery(query: string): boolean {
    this.current = { ...this.current, query };
    this.publish();
    return true;
  }

  renameSession(id: string, title: string): boolean {
    const trimmed = title.trim();
    if (!trimmed || this.runningSession === id) {
      return false;
    }
    this.setSession(id, { title: trimmed });
    if (this.current.activeId === id) {
      this.current = { ...this.current, title: trimmed };
    }
    this.publish();
    return true;
  }

  deleteSession(id: string): boolean {
    if (this.runningSession === id) {
      return false;
    }
    this.allSessions = this.allSessions.filter((session) => session.id !== id);
    delete this.eventsBySession[id];
    if (this.current.activeId === id) {
      const next = this.allSessions[0] ?? null;
      this.current = {
        ...this.current,
        activeId: next?.id ?? null,
        title: next?.title ?? "NO SESSION",
        model: next?.model ?? this.current.model,
        events: next ? this.copyEvents(next.id) : [],
        contextTokens: 0,
        costUsd: null,
      };
    }
    this.publish();
    return true;
  }

  loadOutput(path: string, offset: number, limit: number): string {
    const output = this.outputs[path];
    if (output === undefined) {
      return JSON.stringify({ ok: false, error: "output file unavailable" });
    }
    const chunkSize = Math.min(limit, this.outputChunkSize ?? limit);
    const end = Math.min(output.length, offset + Math.max(1, chunkSize));
    return JSON.stringify({
      ok: true,
      text: output.slice(offset, end),
      nextOffset: end,
      eof: end >= output.length,
      size: output.length,
    });
  }

  openOutput(path: string): boolean {
    return this.outputs[path] !== undefined;
  }

  copyEvents(id: string): EventRow[] {
    return (this.eventsBySession[id] ?? []).map((event) => ({
      ...event,
      files: event.files.map((file) => ({ ...file })),
    }));
  }

  setSession(id: string, patch: Partial<SessionRow>) {
    this.allSessions = this.allSessions.map((session) =>
      session.id === id ? { ...session, ...patch } : session,
    );
  }

  appendStreamChunk(chunk: string) {
    const activeId = this.current.activeId;
    if (!activeId) {
      return;
    }
    let events = this.copyEvents(activeId);
    const last = events[events.length - 1];
    if (last && last.kind === "assistant" && last.streaming) {
      events = [
        ...events.slice(0, -1),
        { ...last, text: `${last.text}${chunk}` },
      ];
    } else {
      const assistant = blankEvent("assistant");
      assistant.text = chunk;
      assistant.streaming = true;
      events = [...events, assistant];
    }
    this.eventsBySession[activeId] = events;
    this.current = { ...this.current, events, error: null };
    this.publish();
  }

  finishStream() {
    const activeId = this.current.activeId;
    if (!activeId) {
      return;
    }
    const events = this.copyEvents(activeId).map((event) =>
      event.kind === "assistant" && event.streaming
        ? { ...event, streaming: false }
        : event,
    );
    this.eventsBySession[activeId] = events;
    this.setSession(activeId, { status: "completed" });
    this.runningSession = null;
    this.current = { ...this.current, events };
    this.publish();
  }

  publish() {
    this.revision += 1;
    const active = this.allSessions.find((session) => session.id === this.current.activeId);
    const activeRunning =
      this.runningSession !== null && this.runningSession === this.current.activeId;
    const status = activeRunning
      ? this.current.cancelling
        ? "cancelling"
        : "running"
      : active?.status ?? "idle";
    const sessions = this.allSessions.map((session) => ({
      ...session,
      running: this.runningSession === session.id,
    }));
    this.current = {
      ...this.current,
      revision: this.revision,
      sessions: filterSessions(sessions, this.current.query),
      totalSessions: this.allSessions.length,
      busy: this.runningSession !== null,
      running: activeRunning,
      status,
    };
  }
}

const client = new FakeWorkbench(readFixture());

function Harness() {
  return <WorkspaceView client={client} />;
}

mount(() => (
  <Window id="main">
    <Harness />
  </Window>
));

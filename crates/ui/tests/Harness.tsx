import { host, mount } from "nsh";
import { Window } from "nsh/desktop";
import {
  type EventRow,
  type SessionRow,
  type Snapshot,
  type WorkbenchClient,
  WorkspaceView,
} from "../src/workspace";

interface Fixture {
  snapshot: Snapshot;
  eventsBySession?: Record<string, EventRow[]>;
}

const fallback: Fixture = {
  snapshot: {
    revision: 1,
    loading: false,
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

class FakeWorkbench implements WorkbenchClient {
  current: Snapshot;
  eventsBySession: Record<string, EventRow[]>;
  nextSession = 1;

  constructor(fixture: Fixture) {
    this.current = fixture.snapshot;
    this.eventsBySession = fixture.eventsBySession ?? {};
    if (this.current.activeId) {
      this.eventsBySession[this.current.activeId] = this.current.events;
    }
  }

  refresh(): string {
    return JSON.stringify(this.current);
  }

  poll(since: number): string | null {
    return this.current.revision === since ? null : JSON.stringify(this.current);
  }

  select(id: string): boolean {
    const session = this.current.sessions.find((item) => item.id === id);
    if (!session) {
      return false;
    }
    this.current = {
      ...this.current,
      activeId: id,
      title: session.title,
      model: session.model,
      events: this.eventsBySession[id] ?? [],
      loading: false,
      error: null,
    };
    this.emit();
    return true;
  }

  newSession(): boolean {
    if (this.current.busy) {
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
    this.eventsBySession[id] = [];
    this.current = {
      ...this.current,
      sessions: [row, ...this.current.sessions],
      activeId: id,
      title: row.title,
      events: [],
      contextTokens: 0,
      costUsd: null,
      loading: false,
      error: null,
    };
    this.emit();
    return true;
  }

  send(text: string): boolean {
    if (this.current.busy) {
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
    assistant.text = `ECHO ${text}`;
    const events = [...this.current.events, user, assistant];
    const title =
      this.current.title === "New chat" || this.current.title === "NO SESSION"
        ? text
        : this.current.title;
    this.eventsBySession[activeId] = events;
    this.current = {
      ...this.current,
      events,
      title,
      loading: false,
      error: null,
      sessions: this.current.sessions.map((session) =>
        session.id === activeId ? { ...session, title } : session,
      ),
    };
    this.emit();
    return true;
  }

  emit() {
    this.current = { ...this.current, revision: this.current.revision + 1 };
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

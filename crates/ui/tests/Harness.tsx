import { host, mount, signal, Text, View } from "nsh";
import { Window } from "nsh/desktop";
import { Button } from "nsh-glyph";
import {
  type EventRow,
  type ModelInfo,
  type ProfileInfo,
  type SessionRow,
  type Snapshot,
  type WorkbenchClient,
  WorkspaceView,
} from "../src/workspace";

interface StreamChunk {
  afterPolls: number;
  text: string;
}

interface DirectoryState {
  exists?: boolean;
  trusted?: boolean;
  root?: string;
}

interface SessionMetaFixture {
  cwd?: string;
  projectRoot?: string;
  trusted?: boolean;
  connection?: string;
}

interface Fixture {
  snapshot: Snapshot;
  eventsBySession?: Record<string, EventRow[]>;
  outputs?: Record<string, string>;
  outputChunkSize?: number;
  patches?: Record<string, string>;
  patchChunkSize?: number;
  contexts?: Record<string, string>;
  contextChunkSize?: number;
  holdRun?: boolean;
  stream?: StreamChunk[];
  directories?: Record<string, DirectoryState>;
  modelCatalog?: Record<string, ModelInfo[] | { error: string }>;
  newSessionEvents?: EventRow[];
  sessionMeta?: Record<string, SessionMetaFixture>;
  oauthStartError?: string;
  testUnmount?: boolean;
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
    connection: "",
    cwd: "",
    projectRoot: "",
    trusted: false,
    recentDirs: [],
    profiles: [],
    models: {
      connection: "",
      loading: false,
      models: [],
      error: null,
    },
    oauth: {
      pending: false,
      url: null,
      message: null,
      error: null,
    },
    retryText: null,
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
    step: 0,
    patchPath: "",
    files: [],
    error: false,
  };
}

function copyEvent(event: EventRow): EventRow {
  return {
    ...event,
    files: event.files.map((file) => ({ ...file })),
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

function retryFromEvents(events: EventRow[]): string | null {
  let cancelledIndex = -1;
  for (let index = events.length - 1; index >= 0; index -= 1) {
    if (events[index].kind === "cancelled") {
      cancelledIndex = index;
      break;
    }
  }
  if (cancelledIndex < 0) {
    return null;
  }
  for (let index = cancelledIndex - 1; index >= 0; index -= 1) {
    if (events[index].kind === "user") {
      return events[index].text;
    }
  }
  return null;
}

function computeRetry(events: EventRow[], status: string): string | null {
  return status === "cancelled" ? retryFromEvents(events) : null;
}

class FakeWorkbench implements WorkbenchClient {
  current: Snapshot;
  allSessions: SessionRow[];
  eventsBySession: Record<string, EventRow[]>;
  outputs: Record<string, string>;
  outputChunkSize?: number;
  patches: Record<string, string>;
  patchChunkSize?: number;
  contexts: Record<string, string>;
  contextChunkSize?: number;
  holdRun: boolean;
  stream: StreamChunk[];
  streamIndex = 0;
  pollCount = 0;
  runningSession: string | null;
  revision: number;
  directories: Record<string, DirectoryState>;
  modelCatalog: Record<string, ModelInfo[] | { error: string }>;
  newSessionEvents: EventRow[];
  sessionMeta: Record<string, SessionMetaFixture>;
  oauthStartError?: string;
  shutdownCount = 0;
  onChange?: () => void;

  constructor(fixture: Fixture) {
    this.current = {
      ...fallback.snapshot,
      ...fixture.snapshot,
      query: fixture.snapshot.query ?? "",
      totalSessions: fixture.snapshot.sessions.length,
      recentDirs: [...(fixture.snapshot.recentDirs ?? [])],
      profiles: (fixture.snapshot.profiles ?? []).map((profile) => ({ ...profile })),
      models: {
        ...fallback.snapshot.models,
        ...(fixture.snapshot.models ?? {}),
        models: (fixture.snapshot.models?.models ?? []).map((model) => ({ ...model })),
      },
      oauth: {
        ...fallback.snapshot.oauth,
        ...(fixture.snapshot.oauth ?? {}),
      },
    };
    this.allSessions = fixture.snapshot.sessions.map((session) => ({ ...session }));
    this.eventsBySession = {};
    for (const [id, events] of Object.entries(fixture.eventsBySession ?? {})) {
      this.eventsBySession[id] = events.map(copyEvent);
    }
    if (this.current.activeId) {
      this.eventsBySession[this.current.activeId] = this.current.events.map(copyEvent);
    }
    this.outputs = fixture.outputs ?? {};
    this.outputChunkSize = fixture.outputChunkSize;
    this.patches = fixture.patches ?? {};
    this.patchChunkSize = fixture.patchChunkSize;
    this.contexts = fixture.contexts ?? {};
    this.contextChunkSize = fixture.contextChunkSize;
    this.holdRun = fixture.holdRun ?? false;
    this.stream = fixture.stream ?? [];
    this.revision = fixture.snapshot.revision;
    this.runningSession =
      fixture.snapshot.busy && fixture.snapshot.activeId ? fixture.snapshot.activeId : null;
    this.directories = { ...(fixture.directories ?? {}) };
    this.modelCatalog = fixture.modelCatalog ?? {};
    this.newSessionEvents = (fixture.newSessionEvents ?? []).map(copyEvent);
    this.sessionMeta = fixture.sessionMeta ?? {};
    this.oauthStartError = fixture.oauthStartError;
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
    const events = this.copyEvents(id);
    const meta = this.sessionMeta[id];
    this.current = {
      ...this.current,
      activeId: id,
      title: session.title,
      model: session.model,
      events,
      loading: false,
      error: null,
      retryText: computeRetry(events, session.status),
      cwd: meta?.cwd ?? this.current.cwd,
      projectRoot: meta?.projectRoot ?? (meta?.cwd ?? this.current.projectRoot),
      trusted: meta?.trusted ?? this.current.trusted,
      connection: meta?.connection ?? this.current.connection,
    };
    this.publish();
    return true;
  }

  resolveDir(raw: string) {
    const path = raw.trim();
    const configured = this.directories[path];
    const exists = configured?.exists ?? true;
    const root = configured?.root ?? path;
    const rootEntry = this.directories[root];
    const trusted =
      exists &&
      (configured?.trusted ??
        rootEntry?.trusted ??
        (this.current.trusted &&
          (this.current.cwd === path || this.current.projectRoot === root)));
    return { exists, cwd: path, root, trusted };
  }

  inspectDir(path: string): string {
    const target = path.trim();
    if (!target) {
      return JSON.stringify({ ok: false, error: "working directory is required" });
    }
    const info = this.resolveDir(target);
    return JSON.stringify({ ok: true, ...info });
  }

  trustProject(path: string): string {
    const target = path.trim();
    if (!target) {
      return JSON.stringify({ ok: false, error: "working directory is required" });
    }
    const info = this.resolveDir(target);
    if (!info.exists) {
      return JSON.stringify({
        ok: false,
        error: `working directory not found: ${info.cwd}`,
      });
    }
    this.directories[target] = { exists: true, root: info.root, trusted: true };
    this.directories[info.cwd] = { exists: true, root: info.root, trusted: true };
    for (const [dir, state] of Object.entries(this.directories)) {
      if ((state.root ?? dir) === info.root && state.exists !== false) {
        this.directories[dir] = { ...state, trusted: true, root: info.root };
      }
    }
    if (
      this.current.cwd === info.cwd ||
      this.current.projectRoot === info.root ||
      this.current.cwd === target
    ) {
      this.current = { ...this.current, trusted: true };
    }
    this.publish();
    return JSON.stringify({ ok: true, root: info.root });
  }

  createSession(cwd: string): string {
    if (this.runningSession !== null) {
      return JSON.stringify({
        ok: false,
        error: "a run is active; wait for it to finish or cancel it",
      });
    }
    const target = cwd.trim();
    if (!target) {
      return JSON.stringify({ ok: false, error: "working directory is required" });
    }
    const info = this.resolveDir(target);
    if (!info.exists) {
      return JSON.stringify({
        ok: false,
        error: `working directory not found: ${info.cwd}`,
      });
    }
    let index = 1;
    while (this.allSessions.some((item) => item.id === `session-new-${index}`)) {
      index += 1;
    }
    const id = `session-new-${index}`;
    const row: SessionRow = {
      id,
      title: "New chat",
      model: this.current.model === "NO MODEL" ? "test-model" : this.current.model,
      status: "idle",
      updatedAt: "now",
      running: false,
    };
    const events = this.newSessionEvents.map(copyEvent);
    this.allSessions = [row, ...this.allSessions];
    this.eventsBySession[id] = events;
    this.directories[info.cwd] = {
      ...(this.directories[info.cwd] ?? {}),
      exists: true,
      root: info.root,
      trusted: info.trusted,
    };
    this.current = {
      ...this.current,
      activeId: id,
      title: row.title,
      model: row.model,
      events,
      cwd: info.cwd,
      projectRoot: info.root,
      trusted: info.trusted,
      recentDirs: [info.cwd, ...this.current.recentDirs.filter((dir) => dir !== info.cwd)].slice(
        0,
        8,
      ),
      retryText: computeRetry(events, row.status),
      contextTokens: 0,
      costUsd: null,
      loading: false,
      error: null,
    };
    this.publish();
    return JSON.stringify({ ok: true, cwd: info.cwd });
  }

  loadModels(connection: string): boolean {
    const name = connection.trim();
    if (!name) {
      return false;
    }
    const entry = this.modelCatalog[name];
    if (entry && !Array.isArray(entry)) {
      this.current = {
        ...this.current,
        models: { connection: name, loading: false, models: [], error: entry.error },
      };
      this.publish();
      return true;
    }
    const profile = this.current.profiles.find((item) => item.name === name);
    const models = entry ?? (profile ? [{ id: profile.model }] : []);
    this.current = {
      ...this.current,
      models: {
        connection: name,
        loading: false,
        models: models.map((model) => ({ ...model })),
        error: profile || entry ? null : `unknown connection: ${name}`,
      },
    };
    this.publish();
    return true;
  }

  saveApiKey(service: string, key: string): string {
    const trimmed = key.trim();
    if (!trimmed) {
      return JSON.stringify({ ok: false, error: "API key is empty" });
    }
    const index = this.current.profiles.findIndex((item) => item.name === service);
    if (index < 0) {
      return JSON.stringify({ ok: false, error: `unknown connection or profile: ${service}` });
    }
    const profile = this.current.profiles[index];
    if (profile.oauth) {
      return JSON.stringify({
        ok: false,
        error: `${service} uses OAuth; sign in instead of saving an API key`,
      });
    }
    const envName = profile.apiKeyEnv ?? `${service.toUpperCase()}_API_KEY`;
    const updated: ProfileInfo = {
      ...profile,
      saved: true,
      credential: `saved ${envName}`,
      credentialKind: "saved",
      credentialReady: true,
      guidance: null,
    };
    const profiles = this.current.profiles.map((item, itemIndex) =>
      itemIndex === index ? updated : item,
    );
    this.current = { ...this.current, profiles };
    this.publish();
    return JSON.stringify({
      ok: true,
      message: `Saved API key for ${service} (${envName}).`,
    });
  }

  selectModel(connection: string, model: string): string {
    if (this.runningSession !== null) {
      return JSON.stringify({
        ok: false,
        error: "cannot switch models while a run is active",
      });
    }
    const activeId = this.current.activeId;
    if (!activeId) {
      return JSON.stringify({
        ok: false,
        error: "select a session before choosing a model",
      });
    }
    const trimmed = model.trim();
    if (!trimmed) {
      return JSON.stringify({ ok: false, error: "model is empty" });
    }
    if (!this.current.profiles.some((item) => item.name === connection)) {
      return JSON.stringify({
        ok: false,
        error: `unknown connection: ${connection}`,
      });
    }
    this.setSession(activeId, { model: trimmed });
    this.current = {
      ...this.current,
      connection,
      model: trimmed,
    };
    this.publish();
    return JSON.stringify({
      ok: true,
      message: `Model set to ${trimmed} for this session on ${connection}.`,
    });
  }

  setDefaultConnection(connection: string): string {
    const profile = this.current.profiles.find((item) => item.name === connection);
    if (!profile) {
      return JSON.stringify({
        ok: false,
        error: `unknown connection: ${connection}`,
      });
    }
    const profiles = this.current.profiles.map((item) => ({
      ...item,
      default: item.name === connection,
    }));
    this.current = {
      ...this.current,
      profiles,
      ...(this.current.activeId === null
        ? { connection, model: profile.model || this.current.model }
        : {}),
    };
    this.publish();
    return JSON.stringify({
      ok: true,
      message: `Default connection set to ${connection}.`,
    });
  }

  saveCustomConnection(name: string, apiBase: string, apiKeyEnv: string): string {
    const trimmedName = name.trim();
    const trimmedBase = apiBase.trim();
    const trimmedEnv = apiKeyEnv.trim();
    if (!trimmedName) {
      return JSON.stringify({ ok: false, error: "connection name is required" });
    }
    if (!/^[A-Za-z0-9_-]+$/.test(trimmedName)) {
      return JSON.stringify({
        ok: false,
        error: "connection name may contain only letters, digits, '-' and '_'",
      });
    }
    if (this.current.profiles.some((item) => item.name === trimmedName)) {
      return JSON.stringify({
        ok: false,
        error: `connection ${trimmedName} already exists`,
      });
    }
    if (!/^https?:\/\/\S+/i.test(trimmedBase)) {
      return JSON.stringify({
        ok: false,
        error: "base URL must be a valid http:// or https:// URL",
      });
    }
    if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(trimmedEnv)) {
      return JSON.stringify({
        ok: false,
        error:
          "API key environment variable may contain only ASCII letters, digits, and '_' and cannot start with a digit",
      });
    }
    const created: ProfileInfo = {
      name: trimmedName,
      label: trimmedName,
      builtIn: false,
      saved: true,
      default: false,
      provider: "openai-chat",
      apiBase: trimmedBase,
      model: "",
      defaultModel: null,
      apiKeyEnv: trimmedEnv,
      credential: `missing ${trimmedEnv}`,
      credentialKind: "missing",
      credentialReady: false,
      oauth: false,
      oauthAccount: null,
      oauthExpiresAt: null,
      guidance: `Missing ${trimmedEnv}. Export ${trimmedEnv} in your shell or save an API key for ${trimmedName}.`,
    };
    this.current = {
      ...this.current,
      profiles: [...this.current.profiles, created],
    };
    this.publish();
    return JSON.stringify({
      ok: true,
      message: `Added custom connection ${trimmedName} (openai-chat, ${trimmedEnv}).`,
    });
  }

  signOut(service: string): string {
    const existing = this.current.profiles.find((item) => item.name === service);
    if (!existing) {
      return JSON.stringify({
        ok: true,
        message: `No saved credentials found for ${service}.`,
      });
    }
    const remaining = this.current.profiles
      .filter((item) => item.name !== service)
      .map((item) => ({ ...item }));
    if (!remaining.some((item) => item.default) && remaining.length === 1) {
      remaining[0] = { ...remaining[0], default: true };
    }
    const models =
      this.current.models.connection === service
        ? { connection: "", loading: false, models: [], error: null }
        : this.current.models;
    const nextConnection =
      this.current.activeId === null && this.current.connection === service
        ? (remaining.find((item) => item.default)?.name ?? "")
        : this.current.connection;
    this.current = {
      ...this.current,
      profiles: remaining,
      models,
      connection: nextConnection,
    };
    this.publish();
    return JSON.stringify({
      ok: true,
      message: `Removed saved credentials for ${service}.`,
    });
  }

  startOauth(noBrowser: boolean): boolean {
    if (this.current.oauth.pending) {
      return false;
    }
    if (this.oauthStartError) {
      this.current = {
        ...this.current,
        oauth: {
          pending: false,
          url: null,
          message: null,
          error: this.oauthStartError,
        },
      };
      this.publish();
      return false;
    }
    const url = "https://auth.example.test/api/accounts/authorize?client_id=offline";
    this.current = {
      ...this.current,
      oauth: {
        pending: true,
        url,
        message: noBrowser ? `Open this URL to sign in with ChatGPT:\n${url}` : "Opening browser...",
        error: null,
      },
    };
    this.publish();
    return true;
  }

  send(text: string): boolean {
    if (this.runningSession !== null) {
      return false;
    }
    if (!this.current.activeId) {
      const created = JSON.parse(this.createSession(this.current.cwd || "/tmp")) as {
        ok: boolean;
      };
      if (!created.ok) {
        return false;
      }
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
      retryText: null,
      loading: false,
      error: null,
    };
    this.publish();
    return true;
  }

  retry(): boolean {
    const text = this.current.retryText;
    if (!text || this.runningSession !== null) {
      return false;
    }
    this.current = { ...this.current, retryText: null };
    return this.send(text);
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
    const divider = blankEvent("cancelled");
    divider.text = "Turn cancelled";
    const withDivider = [...events, divider];
    this.eventsBySession[id] = withDivider;
    this.setSession(id, { status: "cancelled" });
    this.runningSession = null;
    this.current = {
      ...this.current,
      events: withDivider,
      cancelling: false,
      error: null,
      retryText: retryFromEvents(withDivider),
    };
    this.publish();
    return true;
  }

  shutdown(): boolean {
    this.shutdownCount += 1;
    const hadRun = this.runningSession !== null;
    if (hadRun) {
      this.cancel();
    }
    this.onChange?.();
    return hadRun;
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
      const events = next ? this.copyEvents(next.id) : [];
      this.current = {
        ...this.current,
        activeId: next?.id ?? null,
        title: next?.title ?? "NO SESSION",
        model: next?.model ?? this.current.model,
        events,
        contextTokens: 0,
        costUsd: null,
        retryText: next ? computeRetry(events, next.status) : null,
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

  loadPatch(sessionId: string, step: number, offset: number, limit: number): string {
    const patch = this.patches[`${sessionId}:${step}`];
    if (patch === undefined) {
      return JSON.stringify({ ok: false, error: `step ${step} has no recorded changes` });
    }
    const chunkSize = Math.min(limit, this.patchChunkSize ?? limit);
    const end = Math.min(patch.length, offset + Math.max(1, chunkSize));
    return JSON.stringify({
      ok: true,
      text: patch.slice(offset, end),
      nextOffset: end,
      eof: end >= patch.length,
      size: patch.length,
    });
  }

  openPatch(sessionId: string, step: number): boolean {
    return this.patches[`${sessionId}:${step}`] !== undefined;
  }

  loadContext(sessionId: string, offset: number, limit: number): string {
    const context = this.contexts[sessionId];
    if (context === undefined) {
      return JSON.stringify({ ok: false, error: "context file unavailable" });
    }
    const chunkSize = Math.min(limit, this.contextChunkSize ?? limit);
    const end = Math.min(context.length, offset + Math.max(1, chunkSize));
    return JSON.stringify({
      ok: true,
      path: `/tmp/dot-code/${sessionId}/context.json`,
      text: context.slice(offset, end),
      nextOffset: end,
      eof: end >= context.length,
      size: context.length,
    });
  }

  copyEvents(id: string): EventRow[] {
    return (this.eventsBySession[id] ?? []).map(copyEvent);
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
    this.current = { ...this.current, events, retryText: null };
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
    this.onChange?.();
  }
}

const fixture = readFixture();
const client = new FakeWorkbench(fixture);

function UnmountProbe() {
  const mounted = signal(true);
  const probe = signal(0);
  client.onChange = () => probe.update((value) => value + 1);
  const statusLine = () => {
    probe();
    return `SHUTDOWNS ${client.shutdownCount} STATUS ${client.current.status}`;
  };
  return (
    <View class="flex h-full min-h-0 w-full flex-1 flex-col">
      <If when={mounted()} else={<Text testID="unmounted">WORKSPACE UNMOUNTED</Text>}>
        <WorkspaceView client={client} />
      </If>
      <View class="flex w-full shrink-0 flex-row items-center gap-2 p-2">
        <Button
          label="UNMOUNT"
          accessibilityLabel="Unmount workspace"
          onPress={() => mounted.set(false)}
        />
        <Text testID="shutdown-status" class="font-mono text-[10px]">
          {statusLine()}
        </Text>
      </View>
    </View>
  );
}

function Harness() {
  if (fixture.testUnmount) {
    return <UnmountProbe />;
  }
  return <WorkspaceView client={client} />;
}

mount(() => (
  <Window id="main">
    <Harness />
  </Window>
));

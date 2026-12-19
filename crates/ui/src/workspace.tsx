import {
  cleanup,
  computed,
  effect,
  keymap,
  linkedSignal,
  List,
  platform,
  Scroll,
  signal,
  Text,
  View,
  type InputRef,
  type ListRef,
  type ScrollRef,
  type ScrollEvent,
  type Signal,
  type ViewRef,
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
  AsciiRule,
  Badge,
  Button,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DiffView,
  Empty,
  EmptyHeader,
  EmptyMedia,
  Input,
  Spinner,
  Theme,
  Toggle,
} from "nsh-glyph";

export interface FileChangeRow {
  path: string;
  status: "added" | "modified" | "deleted";
  added: number;
  removed: number;
  binary: boolean;
}

export interface EventRow {
  kind: "user" | "assistant" | "tool" | "note" | "cancelled";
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
  step: number;
  patchPath: string;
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
  cwd: string;
  branch: string;
  archived: boolean;
}

export interface ProjectRow {
  cwd: string;
  name: string;
  root: string;
  branch: string;
  trusted: boolean;
  exists: boolean;
  sessions: SessionRow[];
}

export interface ProfileInfo {
  name: string;
  label: string;
  builtIn: boolean;
  saved: boolean;
  default: boolean;
  provider: string;
  apiBase: string;
  model: string;
  defaultModel: string | null;
  apiKeyEnv: string | null;
  credential: string;
  credentialKind: string;
  credentialReady: boolean;
  oauth: boolean;
  oauthAccount: string | null;
  oauthExpiresAt: number | null;
  guidance: string | null;
}

export interface ModelInfo {
  id: string;
  display_name?: string | null;
}

export interface ModelCatalog {
  connection: string;
  loading: boolean;
  models: ModelInfo[];
  error: string | null;
}

export interface OAuthState {
  pending: boolean;
  url: string | null;
  message: string | null;
  error: string | null;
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
  activeArchived: boolean;
  connection: string;
  cwd: string;
  projectRoot: string;
  trusted: boolean;
  recentDirs: string[];
  currentProject: ProjectRow;
  projects: ProjectRow[];
  projectCatalog: ProjectRow[];
  allSessions: boolean;
  archivedView: boolean;
  profiles: ProfileInfo[];
  models: ModelCatalog;
  oauth: OAuthState;
  retryText: string | null;
  title: string;
  model: string;
  status: string;
  contextTokens: number;
  costUsd: number | null;
  events: EventRow[];
}

export interface OutputChunk {
  ok: boolean;
  path?: string;
  text?: string;
  nextOffset?: number;
  eof?: boolean;
  size?: number;
  error?: string;
}

export interface ActionResult {
  ok: boolean;
  cancelled?: boolean;
  error?: string;
  message?: string;
  cwd?: string;
  root?: string;
  trusted?: boolean;
  exists?: boolean;
  branch?: string | null;
}

export interface DirInfo {
  cwd: string;
  root: string;
  branch: string;
  trusted: boolean;
  exists: boolean;
}

export interface WorkbenchClient {
  refresh(): string;
  poll(since: number): string | null;
  select(id: string): boolean;
  newChat(cwd: string): boolean;
  addProject(path: string): string;
  selectProject(cwd: string): string;
  forgetProject(cwd: string): string;
  chooseFolder(initial: string): string | Promise<string>;
  setAllSessions(enabled: boolean): boolean;
  setArchivedView(enabled: boolean): boolean;
  inspectDir(path: string): string;
  trustProject(path: string): string;
  send(text: string): boolean;
  retry(): boolean;
  cancel(): boolean;
  shutdown(): boolean;
  setQuery(query: string): boolean;
  renameSession(id: string, title: string): boolean;
  deleteSession(id: string): boolean;
  archiveSession(id: string): boolean;
  restoreSession(id: string): boolean;
  loadOutput(path: string, offset: number, limit: number): string;
  openOutput(path: string): boolean;
  loadPatch(sessionId: string, step: number, offset: number, limit: number): string;
  openPatch(sessionId: string, step: number): boolean;
  loadContext(sessionId: string, offset: number, limit: number): string;
  loadModels(connection: string): boolean;
  saveApiKey(service: string, key: string): string;
  setDefaultConnection(connection: string): string;
  saveCustomConnection(name: string, apiBase: string, apiKeyEnv: string): string;
  signOut(service: string): string;
  selectModel(connection: string, model: string): string;
  setDefaultModel(connection: string, model: string): string;
  startOauth(noBrowser: boolean): boolean;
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

interface ToolDiffView {
  expanded: boolean;
  loaded: boolean;
  loading: boolean;
  text: string;
  eof: boolean;
  size: number;
  tall: boolean;
  error: string | null;
  openState: "idle" | "opened" | "failed";
}

interface ContextView {
  loading: boolean;
  loaded: boolean;
  path: string;
  text: string;
  nextOffset: number;
  eof: boolean;
  size: number;
  error: string | null;
}

const OUTPUT_CHUNK_BYTES = 65_536;
const DIFF_FULL_CHUNK_BYTES = 65_536;
const CONTEXT_CHUNK_BYTES = 65_536;

const EMPTY_PROJECT: ProjectRow = {
  cwd: "",
  name: "",
  root: "",
  branch: "",
  trusted: false,
  exists: false,
  sessions: [],
};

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
  activeArchived: false,
  connection: "",
  cwd: "",
  projectRoot: "",
  trusted: false,
  recentDirs: [],
  currentProject: EMPTY_PROJECT,
  projects: [],
  projectCatalog: [],
  allSessions: false,
  archivedView: false,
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

function emptyToolDiff(): ToolDiffView {
  return {
    expanded: false,
    loaded: false,
    loading: false,
    text: "",
    eof: false,
    size: 0,
    tall: false,
    error: null,
    openState: "idle",
  };
}

function emptyContextView(): ContextView {
  return {
    loading: false,
    loaded: false,
    path: "",
    text: "",
    nextOffset: 0,
    eof: false,
    size: 0,
    error: null,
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
      activeArchived: value.activeArchived ?? false,
      allSessions: value.allSessions ?? false,
      archivedView: value.archivedView ?? false,
      status: value.status ?? "idle",
      connection: value.connection ?? "",
      cwd: value.cwd ?? "",
      projectRoot: value.projectRoot ?? "",
      trusted: value.trusted ?? false,
      recentDirs: Array.isArray(value.recentDirs) ? value.recentDirs : [],
      currentProject: value.currentProject ?? EMPTY_PROJECT,
      projects: Array.isArray(value.projects) ? value.projects : [],
      projectCatalog: Array.isArray(value.projectCatalog) ? value.projectCatalog : [],
      profiles: Array.isArray(value.profiles) ? value.profiles : [],
      models: value.models ?? EMPTY_SNAPSHOT.models,
      oauth: value.oauth ?? EMPTY_SNAPSHOT.oauth,
      retryText: value.retryText ?? null,
      sessions: value.sessions.map((session) => ({
        ...session,
        cwd: session.cwd ?? value.cwd ?? "",
        branch: session.branch ?? "",
        archived: session.archived ?? false,
      })),
      events: value.events.map((event) => ({
        ...event,
        step: event.step ?? 0,
        patchPath: event.patchPath ?? "",
        files: Array.isArray(event.files) ? event.files : [],
      })),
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

export function parseActionResult(raw: string): ActionResult {
  try {
    const value = JSON.parse(raw) as ActionResult;
    if (!value || typeof value.ok !== "boolean") {
      return { ok: false, error: "invalid host response" };
    }
    return value;
  } catch {
    return { ok: false, error: "invalid host response" };
  }
}

function parseDirInfo(raw: string): ActionResult {
  return parseActionResult(raw);
}

function formatExpiry(value: number | null): string {
  if (value === null || value <= 0) {
    return "";
  }
  try {
    return `${new Date(value * 1000).toISOString().slice(0, 16).replace("T", " ")} UTC`;
  } catch {
    return "";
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

function hasUnifiedDiffHeader(text: string): boolean {
  const lines = text.split(/\r?\n/);
  if (lines.some((line) => line.startsWith("diff --git "))) {
    return true;
  }
  return (
    lines.some((line) => line.startsWith("--- ")) &&
    lines.some((line) => line.startsWith("+++ "))
  );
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

function StatusBar(props: { snapshot: () => Snapshot; onModelPress: () => void }) {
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
        role="button"
        focusable={false}
        accessibilityLabel="Open model and connection settings"
        onPress={props.onModelPress}
        class="flex w-40 shrink-0 cursor-pointer flex-row items-center gap-1 overflow-hidden border border-border bg-background px-2 py-1 hover:border-primary"
      >
        <Text class="min-w-0 flex-1 truncate font-mono text-[10px] font-bold text-muted-foreground">
          {props.snapshot().model}
        </Text>
        <Text class="shrink-0 font-mono text-[10px] text-muted-foreground">▾</Text>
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
  onNewChat: (cwd: string) => void;
  onAddProject: () => void;
  onSelectProject: (cwd: string) => void;
  onRemoveProject: (cwd: string) => void;
  onAllSessions: (enabled: boolean) => void;
  onArchived: (enabled: boolean) => void;
  onTrustProject: (cwd: string) => void;
  onInfo: () => void;
  onRename: () => void;
  onArchive: () => void;
  onRestore: () => void;
  onDelete: () => void;
  onSearchRef: (node: InputRef | undefined) => void;
}) {
  const terminal = platform.idiom === "terminal";
  const collapsed = signal<Record<string, boolean>>({});
  const focusedKey = signal<string | null>(null);
  const sidebarFocused = signal(false);
  const itemRefs = new Map<string, ViewRef>();
  const projectKey = (cwd: string) => `project:${cwd}`;
  const sessionKey = (id: string) => `session:${id}`;
  const isCollapsed = (cwd: string) => collapsed()[cwd] === true;
  const toggleCollapsed = (cwd: string) => {
    collapsed.update((current) => ({ ...current, [cwd]: !current[cwd] }));
  };
  const setItemRef = (key: string, node: ViewRef | undefined) => {
    if (node) {
      itemRefs.set(key, node);
    } else {
      itemRefs.delete(key);
    }
  };
  const navItems = () => {
    const items: { key: string }[] = [];
    for (const project of props.snapshot().projects) {
      items.push({ key: projectKey(project.cwd) });
      if (!isCollapsed(project.cwd)) {
        for (const session of project.sessions) {
          items.push({ key: sessionKey(session.id) });
        }
      }
    }
    return items;
  };
  const focusNavItem = (index: number) => {
    const items = navItems();
    if (items.length === 0) {
      return;
    }
    const clamped = Math.max(0, Math.min(items.length - 1, index));
    const item = items[clamped];
    focusedKey.set(item.key);
    itemRefs.get(item.key)?.focus();
  };
  effect(() => {
    if (!sidebarFocused()) {
      return;
    }
    const cleanups = [
      keymap.bind(
        "down",
        () => {
          const items = navItems();
          if (items.length === 0) {
            return;
          }
          const current = items.findIndex((item) => item.key === focusedKey());
          focusNavItem(current < 0 ? 0 : current + 1);
        },
        { when: "always" },
      ),
      keymap.bind(
        "up",
        () => {
          const items = navItems();
          if (items.length === 0) {
            return;
          }
          const current = items.findIndex((item) => item.key === focusedKey());
          focusNavItem(current < 0 ? items.length - 1 : current - 1);
        },
        { when: "always" },
      ),
    ];
    return () => {
      for (const cleanup of cleanups) {
        cleanup();
      }
    };
  });
  const focusItemClass =
    "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary focus-visible:bg-secondary";
  const catalogNumber = (cwd: string) => {
    const index = props.snapshot().projectCatalog.findIndex((item) => item.cwd === cwd);
    return index >= 0 && index < 9 ? String(index + 1) : "";
  };
  const emptyLabel = () => {
    if (props.snapshot().archivedView) {
      return "NO ARCHIVED SESSIONS";
    }
    if (props.snapshot().query.trim().length > 0) {
      return "NO MATCHES";
    }
    if (props.snapshot().currentProject.cwd === "" && props.snapshot().totalSessions === 0) {
      return "NO PROJECTS";
    }
    return "NO SESSIONS";
  };
  return (
    <View
      testID="session-rail"
      onFocusIn={() => sidebarFocused.set(true)}
      onFocusOut={() => {
        sidebarFocused.set(false);
        focusedKey.set(null);
      }}
      class={`flex ${terminal ? "w-48" : "w-64"} min-h-0 shrink-0 flex-col border-r border-border bg-card`}
    >
      <View class="flex shrink-0 flex-col gap-2 border-b border-border px-2 py-2">
        <BaseInput
          testID="session-filter"
          value={props.query()}
          placeholder="Filter sessions"
          accessibilityLabel="Filter sessions"
          autoCorrect={false}
          autoCapitalize="none"
          class="h-9 w-full min-w-0 shrink rounded-none border border-input bg-card px-3 font-mono text-sm text-foreground outline-none placeholder:text-muted-foreground focus-visible:border-primary focus-visible:ring-1 focus-visible:ring-ring"
          ref={(node) => props.onSearchRef(node)}
          onFocus={() => focusedKey.set(null)}
          onChange={(event) => props.onQuery(event.value)}
        />
        <View class="flex flex-row flex-wrap items-center gap-1">
          <Toggle
            label="ALL SESSIONS"
            variant="outline"
            size="xs"
            pressed={props.snapshot().allSessions}
            accessibilityLabel="Show all sessions"
            onPressedChange={(event) => props.onAllSessions(event.pressed)}
          />
          <Toggle
            label="ARCHIVED"
            variant="outline"
            size="xs"
            pressed={props.snapshot().archivedView}
            accessibilityLabel="Show archived sessions"
            onPressedChange={(event) => props.onArchived(event.pressed)}
          />
        </View>
      </View>
      <View class="flex shrink-0 flex-row items-center justify-between gap-2 border-b border-border px-3 py-1.5">
        <Text class="font-mono text-xs font-bold text-muted-foreground">PROJECTS</Text>
        <Button
          label="ADD"
          variant="ascii"
          size="xs"
          accessibilityLabel="Add or switch project"
          disabled={props.snapshot().busy}
          onPress={props.onAddProject}
        />
      </View>
      <Scroll testID="session-list" class="min-h-0 flex-1">
        <View class="flex w-full min-w-0 flex-col gap-2 p-2">
          {props.snapshot().projects.length === 0 ? (
            <Text class="px-2 py-1 font-mono text-[11px] text-muted-foreground">
              {emptyLabel()}
            </Text>
          ) : (
            props.snapshot().projects.map((project, projectIndex) => (
              <View class="flex w-full min-w-0 flex-col gap-1">
                <View
                  testID={`project-header-${projectIndex}`}
                  class="flex w-full min-w-0 flex-col gap-1 border border-border bg-background p-2"
                >
                  <View class="flex w-full min-w-0 flex-row items-center gap-1">
                    <View
                      testID={`project-toggle-${projectIndex}`}
                      role="button"
                      accessibilityLabel={
                        isCollapsed(project.cwd)
                          ? `Expand project ${project.cwd}`
                          : `Collapse project ${project.cwd}`
                      }
                      accessibilityState={{ expanded: !isCollapsed(project.cwd) }}
                      onPress={() => toggleCollapsed(project.cwd)}
                      onFocus={() => focusedKey.set(projectKey(project.cwd))}
                      onBlur={() => {
                        if (focusedKey() === projectKey(project.cwd)) {
                          focusedKey.set(null);
                        }
                      }}
                      ref={(node) => setItemRef(projectKey(project.cwd), node)}
                      class={`flex h-6 w-5 shrink-0 cursor-pointer items-center justify-center font-mono text-xs text-muted-foreground ${focusItemClass}`}
                    >
                      <Text class="font-mono text-xs text-muted-foreground">
                        {isCollapsed(project.cwd) ? "▸" : "▾"}
                      </Text>
                    </View>
                    <Text
                      testID={`project-index-${projectIndex}`}
                      class="w-3 shrink-0 font-mono text-[10px] text-muted-foreground"
                    >
                      {catalogNumber(project.cwd)}
                    </Text>
                    <View
                      testID={`project-select-${projectIndex}`}
                      role="button"
                      accessibilityLabel={`Switch to project ${project.cwd}`}
                      accessibilityState={{
                        selected: project.cwd === props.snapshot().currentProject.cwd,
                      }}
                      onPress={() => props.onSelectProject(project.cwd)}
                      onFocus={() => focusedKey.set(projectKey(project.cwd))}
                      class={`min-w-0 flex-1 cursor-pointer ${focusItemClass}`}
                    >
                      <Text
                        testID={`project-name-${projectIndex}`}
                        class="min-w-0 flex-1 truncate font-mono text-xs font-bold text-foreground"
                      >
                        {project.name || project.cwd}
                      </Text>
                    </View>
                    <Button
                      label="NEW"
                      variant="ascii"
                      size="xs"
                      accessibilityLabel={`New chat in ${project.cwd}`}
                      disabled={props.snapshot().busy || !project.exists}
                      onPress={() => props.onNewChat(project.cwd)}
                    />
                  </View>
                  <Text
                    testID={`project-path-${projectIndex}`}
                    class="w-full truncate font-mono text-[10px] text-muted-foreground"
                  >
                    {project.cwd}
                  </Text>
                  <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-1 pt-1">
                    <If when={project.branch.length > 0}>
                      <Text
                        testID={`project-branch-${projectIndex}`}
                        class="min-w-0 max-w-full truncate font-mono text-[10px] text-muted-foreground"
                      >
                        {`BRANCH ${project.branch}`}
                      </Text>
                    </If>
                    <View class="flex-1" />
                    <If when={project.trusted}>
                      <Badge label="TRUSTED" variant="outline" />
                    </If>
                    <If when={!project.trusted}>
                      <Badge label="UNTRUSTED" variant="outline" dot />
                      <Button
                        label="TRUST"
                        variant="outline"
                        size="xs"
                        accessibilityLabel={`Trust project ${project.cwd}`}
                        disabled={props.snapshot().busy || !project.exists}
                        onPress={() => props.onTrustProject(project.cwd)}
                      />
                    </If>
                    <If when={props.snapshot().recentDirs.includes(project.cwd)}>
                      <Button
                        label="REMOVE"
                        variant="ghost"
                        size="xs"
                        accessibilityLabel={`Remove recent project ${project.cwd}`}
                        disabled={props.snapshot().busy}
                        onPress={() => props.onRemoveProject(project.cwd)}
                      />
                    </If>
                  </View>
                </View>
                <If when={!isCollapsed(project.cwd)}>
                  {project.sessions.length === 0 ? (
                    <Text class="px-2 py-1 font-mono text-[11px] text-muted-foreground">
                      {emptyLabel()}
                    </Text>
                  ) : (
                    project.sessions.map((session) => (
                      <View
                        testID={`session-row-${session.id}`}
                        role="button"
                        accessibilityLabel={session.title}
                        accessibilityState={{ selected: session.id === props.snapshot().activeId }}
                        onPress={() => props.onSelect(session.id)}
                        onFocus={() => focusedKey.set(sessionKey(session.id))}
                        onBlur={() => {
                          if (focusedKey() === sessionKey(session.id)) {
                            focusedKey.set(null);
                          }
                        }}
                        ref={(node) => setItemRef(sessionKey(session.id), node)}
                        class={`flex w-full min-w-0 cursor-pointer flex-col gap-1 py-1.5 pl-2 pr-4 ${focusItemClass} ${
                          session.id === props.snapshot().activeId
                            ? "bg-secondary"
                            : "bg-transparent"
                        }`}
                      >
                        <View class="flex w-full min-w-0 flex-row items-center gap-2">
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
                          <If when={session.archived}>
                            <Badge label="ARCHIVED" variant="outline" />
                          </If>
                        </View>
                        <If when={session.branch.length > 0}>
                          <Text
                            testID={`session-branch-${session.id}`}
                            class="w-full min-w-0 truncate pl-6 font-mono text-[10px] text-muted-foreground"
                          >
                            {`BRANCH ${session.branch}`}
                          </Text>
                        </If>
                      </View>
                    ))
                  )}
                </If>
              </View>
            ))
          )}
        </View>
      </Scroll>
      <View class="flex shrink-0 flex-col gap-1 border-t border-border p-2">
        <View class={`grid w-full min-w-0 gap-1 ${terminal ? "grid-cols-2" : "grid-cols-4"}`}>
          <Button
            label="INFO"
            variant="ghost"
            size="xs"
            class="min-w-0 w-full px-1 text-[10px]"
            accessibilityLabel="Session info"
            disabled={props.snapshot().activeId === null}
            onPress={props.onInfo}
          />
          <Button
            label="RENAME"
            variant="ghost"
            size="xs"
            class="min-w-0 w-full px-1 text-[10px]"
            accessibilityLabel="Rename session"
            disabled={props.snapshot().activeId === null || props.snapshot().busy}
            onPress={props.onRename}
          />
          <Button
            label={props.snapshot().activeArchived ? "RESTORE" : "ARCHIVE"}
            variant="ghost"
            size="xs"
            class="min-w-0 w-full px-1 text-[10px]"
            accessibilityLabel={
              props.snapshot().activeArchived ? "Restore session" : "Archive session"
            }
            disabled={props.snapshot().activeId === null || props.snapshot().busy}
            onPress={props.snapshot().activeArchived ? props.onRestore : props.onArchive}
          />
          <Button
            label="DELETE"
            variant="ghost"
            size="xs"
            class="min-w-0 w-full px-1 text-[10px]"
            accessibilityLabel="Delete session"
            disabled={props.snapshot().activeId === null || props.snapshot().busy}
            onPress={props.onDelete}
          />
        </View>
        <Text
          testID="rail-hints"
          class="pt-1 font-mono text-[10px] text-muted-foreground"
        >
          ↑↓ NAV · ENTER OPEN · ESC COMPOSER
        </Text>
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
  diff: () => ToolDiffView | undefined;
  onToggle: (event: EventRow) => void;
  onLoadMore: (event: EventRow) => void;
  onOpen: (event: EventRow) => void;
  onToggleDiff: (event: EventRow) => void;
  onToggleDiffSize: (event: EventRow) => void;
  onOpenPatch: (event: EventRow) => void;
}) {
  const view = () => props.output() ?? emptyToolOutput();
  const diff = () => props.diff() ?? emptyToolDiff();
  const canDiff = () => props.event().files.length > 0 && props.event().step > 0;
  const diffTotals = () =>
    props.event().files.reduce(
      (totals, file) => ({
        added: totals.added + file.added,
        removed: totals.removed + file.removed,
        binary: totals.binary || file.binary,
      }),
      { added: 0, removed: 0, binary: false },
    );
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
          <If when={canDiff()}>
            <View class="flex w-full flex-row flex-wrap items-center gap-2 border-t border-border pt-2">
              <Text
                testID="diff-summary"
                class="min-w-0 flex-1 truncate font-mono text-[10px] font-bold text-muted-foreground"
              >
                {`DIFF · ${props.event().files.length} FILE${
                  props.event().files.length === 1 ? "" : "S"
                } · ${
                  diffTotals().binary
                    ? "BINARY"
                    : `+${diffTotals().added} -${diffTotals().removed}`
                }`}
              </Text>
              <Button
                label="OPEN PATCH"
                variant="ghost"
                size="xs"
                accessibilityLabel="Open patch file"
                onPress={() => props.onOpenPatch(props.event())}
              />
              <Button
                label={diff().expanded ? "HIDE DIFF" : "SHOW DIFF"}
                variant="outline"
                size="xs"
                accessibilityLabel={diff().expanded ? "Hide diff" : "Show diff"}
                onPress={() => props.onToggleDiff(props.event())}
              />
            </View>
          </If>
          <If when={diff().expanded}>
            <View testID="diff-section" class="flex w-full min-w-0 flex-col gap-2">
              <If when={diff().loading && !diff().loaded}>
                <View class="flex w-full flex-row items-center gap-2 border border-border bg-background p-2">
                  <Spinner variant="matrix" size="sm" label="Loading diff" />
                  <Text class="font-mono text-[10px] text-muted-foreground">LOADING DIFF...</Text>
                </View>
              </If>
              <If when={diff().error !== null}>
                <Alert title="DIFF UNAVAILABLE" tone="danger" class="w-full">
                  <Text
                    testID="diff-error"
                    class="w-full font-mono text-[10px] text-foreground"
                  >
                    {diff().error ?? ""}
                  </Text>
                </Alert>
              </If>
              <If when={diff().loaded && diff().text.length > 0}>
                <View
                  testID="diff-viewport"
                  class={`flex w-full min-w-0 flex-col overflow-hidden ${
                    diff().tall ? "h-[480px]" : "h-[220px]"
                  }`}
                >
                  <DiffView
                    testID="diff-view"
                    patch={diff().text}
                    layout="unified"
                    inline="word"
                    indicators="classic"
                    contextLines={3}
                    class="min-h-0 w-full flex-1"
                  />
                </View>
              </If>
              <If when={diff().loaded && diff().text.length === 0}>
                <Text class="p-2 font-mono text-[10px] text-muted-foreground">NO TEXT DIFF</Text>
              </If>
              <If when={diff().loaded && diff().text.length > 0}>
                <View class="flex w-full flex-row items-center gap-2">
                  <Text
                    testID="diff-full-state"
                    class="min-w-0 flex-1 font-mono text-[10px] text-muted-foreground"
                  >
                    {diff().tall
                      ? `DIFF VIEW EXPANDED · ${diff().size} BYTES`
                      : `DIFF LOADED · ${diff().size} BYTES`}
                  </Text>
                  <Button
                    label={diff().tall ? "COLLAPSE VIEW" : "EXPAND VIEW"}
                    variant="outline"
                    size="xs"
                    accessibilityLabel={
                      diff().tall ? "Collapse diff view" : "Expand diff view"
                    }
                    onPress={() => props.onToggleDiffSize(props.event())}
                  />
                </View>
              </If>
              <If when={diff().openState !== "idle"}>
                <Text
                  testID="open-patch-state"
                  class={`font-mono text-[10px] font-bold ${
                    diff().openState === "opened"
                      ? "text-muted-foreground"
                      : "text-destructive"
                  }`}
                >
                  {diff().openState === "opened"
                    ? "OPENED PATCH FILE"
                    : "COULD NOT OPEN PATCH FILE"}
                </Text>
              </If>
            </View>
          </If>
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
  diff: () => ToolDiffView | undefined;
  onToggleOutput: (event: EventRow) => void;
  onLoadMoreOutput: (event: EventRow) => void;
  onOpenOutput: (event: EventRow) => void;
  onToggleDiff: (event: EventRow) => void;
  onToggleDiffSize: (event: EventRow) => void;
  onOpenPatch: (event: EventRow) => void;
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
          diff={props.diff}
          onToggle={props.onToggleOutput}
          onLoadMore={props.onLoadMoreOutput}
          onOpen={props.onOpenOutput}
          onToggleDiff={props.onToggleDiff}
          onToggleDiffSize={props.onToggleDiffSize}
          onOpenPatch={props.onOpenPatch}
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
      <If when={props.event().kind === "cancelled"}>
        <View testID="cancelled-divider" class="flex w-full min-w-0 items-center py-2">
          <AsciiRule label="TURN CANCELLED" length={16} class="w-full justify-center" />
        </View>
      </If>
    </View>
  );
}

function Transcript(props: {
  snapshot: () => Snapshot;
  activeId: Signal<string | null>;
  client: WorkbenchClient;
  outputs: Signal<Record<string, ToolOutputView>>;
  diffs: Signal<Record<string, ToolDiffView>>;
  onRefresh: () => void;
}) {
  const events = () => props.snapshot().events;
  const outputs = props.outputs;
  const diffs = props.diffs;
  const following = linkedSignal(() => {
    props.activeId();
    return true;
  });
  const focused = signal(false);
  const list = signal<ListRef | undefined>(undefined);
  const outputKey = (event: EventRow) =>
    `${props.activeId() ?? ""}:${event.callId || event.outputPath || event.command}`;
  const diffKey = (event: EventRow) =>
    `${props.activeId() ?? ""}:${event.callId || event.patchPath || String(event.step)}`;

  let lastActive = props.activeId();
  effect(() => {
    const active = props.activeId();
    if (active === lastActive) {
      return;
    }
    lastActive = active;
    list()?.scrollToEnd({ animated: false });
    const timer = setTimeout(() => {
      list()?.scrollToEnd({ animated: false });
    }, 0);
    return () => clearTimeout(timer);
  });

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

  const updateDiff = (key: string, patch: (current: ToolDiffView) => ToolDiffView) => {
    diffs.update((current) => ({
      ...current,
      [key]: patch(current[key] ?? emptyToolDiff()),
    }));
  };

  const toggleDiff = (event: EventRow) => {
    const sessionId = props.activeId();
    const key = diffKey(event);
    const current = diffs()[key] ?? emptyToolDiff();
    if (current.expanded) {
      updateDiff(key, (state) => ({ ...state, expanded: false }));
      return;
    }
    updateDiff(key, (state) => ({ ...state, expanded: true }));
    if (!sessionId || event.step <= 0 || current.loaded) {
      return;
    }
    updateDiff(key, (state) => ({ ...state, loading: true, error: null }));
    let text = "";
    let offset = 0;
    let eof = false;
    let size = 0;
    while (!eof) {
      const chunk = parseOutputChunk(
        props.client.loadPatch(sessionId, event.step, offset, DIFF_FULL_CHUNK_BYTES),
      );
      if (!chunk.ok) {
        updateDiff(key, (state) => ({
          ...state,
          loading: false,
          error: chunk.error ?? "diff unavailable",
        }));
        return;
      }
      const nextOffset = chunk.nextOffset ?? offset;
      text += chunk.text ?? "";
      size = chunk.size ?? size;
      eof = chunk.eof ?? true;
      if (nextOffset <= offset && !eof) {
        updateDiff(key, (state) => ({
          ...state,
          loading: false,
          error: "diff load made no progress",
        }));
        return;
      }
      offset = nextOffset;
    }
    if (!hasUnifiedDiffHeader(text)) {
      updateDiff(key, (state) => ({
        ...state,
        loading: false,
        loaded: false,
        error: "patch is not a valid unified diff",
        text: "",
        eof: true,
        size,
        tall: false,
      }));
      return;
    }
    updateDiff(key, (state) => ({
      ...state,
      loading: false,
      loaded: true,
      error: null,
      text,
      eof: true,
      size,
      tall: false,
    }));
  };

  const toggleDiffSize = (event: EventRow) => {
    const key = diffKey(event);
    updateDiff(key, (current) => ({ ...current, tall: !current.tall }));
  };

  const openPatch = (event: EventRow) => {
    const sessionId = props.activeId();
    const key = diffKey(event);
    const opened =
      sessionId !== null && event.step > 0 && props.client.openPatch(sessionId, event.step);
    updateDiff(key, (current) => ({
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
    const project = props.snapshot().currentProject;
    const newChat = props.snapshot().activeId === null;
    const title = newChat
      ? project.cwd
        ? `New chat in ${project.name || project.cwd}`
        : "Add a project"
      : "No messages yet";
    const description = newChat
      ? project.cwd
        ? `Write the first message to create a session in ${project.cwd}.`
        : "Add or select a project to start a chat."
      : "Write a message below to continue this session.";
    return (
      <Empty testID="empty-state" class="w-full">
        <EmptyHeader>
          <EmptyMedia variant="icon" icon="terminal" />
          <Text
            testID="empty-title"
            class="font-mono text-lg font-medium tracking-tight text-foreground"
          >
            {title}
          </Text>
          <Text
            testID="empty-description"
            class="font-mono text-sm leading-relaxed text-muted-foreground"
          >
            {description}
          </Text>
        </EmptyHeader>
      </Empty>
    );
  };

  return (
    <View
      testID="transcript"
      focusable={true}
      onFocusIn={() => focused.set(true)}
      onFocusOut={() => focused.set(false)}
      class="flex min-h-0 min-w-0 flex-1 flex-col bg-background outline-none focus-visible:ring-2 focus-visible:ring-primary"
    >
      <View
        testID="transcript-header"
        class={`flex w-full shrink-0 flex-row items-center gap-2 border-b px-4 py-2 ${
          focused() ? "border-primary" : "border-border"
        }`}
      >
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
                    <Button label="RETRY" variant="outline" size="xs" onPress={props.onRefresh} />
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
            diff={() => diffs()[diffKey(event())]}
            onToggleOutput={toggleOutput}
            onLoadMoreOutput={loadMoreOutput}
            onOpenOutput={openOutput}
            onToggleDiff={toggleDiff}
            onToggleDiffSize={toggleDiffSize}
            onOpenPatch={openPatch}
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
  onRetry: () => void;
  onInputRef: (node: InputRef | undefined) => void;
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
  const sessionLabel = () =>
    props.snapshot().activeId === null
      ? "NEW CHAT"
      : `SESSION ${shortId(props.snapshot().activeId ?? "")}`;
  const projectLabel = () => {
    const project = props.snapshot().currentProject;
    if (!project.cwd) {
      return "NO PROJECT";
    }
    return `${project.name || project.cwd} · ${project.cwd}`;
  };
  const canRetry = () =>
    props.snapshot().activeId !== null &&
    !props.snapshot().running &&
    props.snapshot().retryText !== null;
  const shortcuts = () => {
    const projectKeys = keymap.label("mod+1").replace(/1$/, "1..9");
    return `${keymap.label("mod+n")} NEW · ${keymap.label("mod+f")} SEARCH · ${projectKeys} PROJECT · / SEARCH · ${keymap.label("escape")} CANCEL/FOCUS · ${keymap.label("enter")} SEND · ${keymap.label("shift+enter")} NEWLINE · ${keymap.label("mod+,")} MODELS`;
  };
  return (
    <View
      testID="composer"
      class="flex w-full shrink-0 flex-col gap-2 border-t border-border bg-card px-4 py-3"
    >
      <View class="flex w-full flex-row items-center gap-2">
        <Text class="font-mono text-sm font-bold text-primary">{">"}</Text>
        <Text
          testID="composer-cwd"
          class="min-w-0 flex-1 truncate font-mono text-[10px] text-muted-foreground"
        >
          {`${sessionLabel()} · ${projectLabel()}`}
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
          class="min-h-16 min-w-0 flex-1 border border-input bg-card p-3 font-mono text-sm leading-relaxed text-foreground outline-none focus-visible:border-primary focus-visible:ring-1 focus-visible:ring-ring"
          ref={(node) => props.onInputRef(node)}
          onChange={(event) => props.onDraft(event.value)}
          onSubmit={() => props.onSend()}
        />
        <If when={canRetry()}>
          <Button
            label="RETRY"
            variant="outline"
            size="sm"
            accessibilityLabel="Retry cancelled turn"
            disabled={props.snapshot().busy}
            onPress={props.onRetry}
          />
        </If>
        <If
          when={props.snapshot().running}
          else={
            <Button
              label="SEND"
              size="sm"
              disabled={
                props.snapshot().busy ||
                props.draft().trim().length === 0 ||
                props.snapshot().currentProject.cwd === ""
              }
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
      <Text
        testID="shortcut-hints"
        class="w-full truncate font-mono text-[10px] text-muted-foreground"
      >
        {shortcuts()}
      </Text>
    </View>
  );
}

function ModelDialog(props: {
  open: () => boolean;
  onOpenChange: (open: boolean) => void;
  snapshot: () => Snapshot;
  client: WorkbenchClient;
}) {
  const terminal = platform.idiom === "terminal";
  const chosen = linkedSignal(() => {
    props.open();
    return "";
  });
  const apiKey = linkedSignal(() => {
    props.open();
    return "";
  });
  const customOpen = linkedSignal(() => {
    props.open();
    return false;
  });
  const customName = linkedSignal(() => {
    props.open();
    return "";
  });
  const customBase = linkedSignal(() => {
    props.open();
    return "";
  });
  const customEnv = linkedSignal(() => {
    props.open();
    return "";
  });
  const message = linkedSignal<string | null>(() => {
    props.open();
    return null;
  });
  const error = linkedSignal<string | null>(() => {
    props.open();
    return null;
  });
  const scroll = signal<ScrollRef | undefined>(undefined);

  const selectedName = () =>
    chosen() ||
    (props.snapshot().profiles.some((item) => item.name === props.snapshot().connection)
      ? props.snapshot().connection
      : "") ||
    props.snapshot().profiles.find((item) => item.default)?.name ||
    props.snapshot().profiles[0]?.name ||
    "";

  const profile = () =>
    props.snapshot().profiles.find((item) => item.name === selectedName()) ?? null;

  const oauthProfile = () =>
    props.snapshot().profiles.find((item) => item.name === "chatgpt") ??
    props.snapshot().profiles.find((item) => item.oauth) ??
    null;

  const defaultName = () =>
    props.snapshot().profiles.find((item) => item.default)?.name ?? "";

  const signedInOAuth = () => {
    const account = oauthProfile();
    return account?.oauthAccount ? account : null;
  };

  const modelsForSelected = () => {
    const catalog = props.snapshot().models;
    return catalog.connection === selectedName() ? catalog.models : [];
  };

  const oauthStatus = () => {
    const account = oauthProfile();
    if (!account) {
      return "Not signed in. Sign in with ChatGPT to connect an OpenAI account.";
    }
    if (account.oauthAccount) {
      const expiry = formatExpiry(account.oauthExpiresAt);
      return expiry
        ? `Signed in as ${account.oauthAccount} (expires ${expiry}).`
        : `Signed in as ${account.oauthAccount}.`;
    }
    return account.guidance ?? "ChatGPT OAuth is configured.";
  };

  const oauthAccountLabel = () => {
    const account = oauthProfile();
    return account?.oauthAccount
      ? `ACCOUNT ${account.oauthAccount} · SIGNED IN`
      : "ACCOUNT NONE · NOT SIGNED IN";
  };

  const sessionModelCurrent = (modelId: string) =>
    props.snapshot().activeId !== null &&
    selectedName() === props.snapshot().connection &&
    modelId === props.snapshot().model;

  const chooseProfile = (name: string) => {
    chosen.set(name);
    apiKey.set("");
    message.set(null);
    error.set(null);
    props.client.loadModels(name);
    scroll()?.scrollTo({ y: 0, animated: false });
  };

  const reloadModels = () => {
    const name = selectedName();
    if (!name) {
      return;
    }
    props.client.loadModels(name);
  };

  const saveKey = () => {
    const current = profile();
    const key = apiKey().trim();
    if (!current || !key) {
      return;
    }
    const result = parseActionResult(props.client.saveApiKey(current.name, key));
    if (!result.ok) {
      message.set(null);
      error.set(result.error ?? `Could not save API key for ${current.name}.`);
      return;
    }
    apiKey.set("");
    error.set(null);
    message.set(result.message ?? `Saved API key for ${current.name}.`);
    props.client.loadModels(current.name);
  };

  const chooseModel = (connection: string, modelId: string) => {
    const result = parseActionResult(props.client.selectModel(connection, modelId));
    if (!result.ok) {
      message.set(null);
      error.set(result.error ?? `Could not switch to ${modelId}.`);
      return;
    }
    error.set(null);
    message.set(result.message ?? `Model set to ${modelId} for this session on ${connection}.`);
  };

  const connectionNeedsDefaultModel = () => {
    const current = profile();
    return current !== null && current.defaultModel === null && current.model === "";
  };

  const setConnectionDefaultModel = (connection: string, modelId: string) => {
    const result = parseActionResult(props.client.setDefaultModel(connection, modelId));
    if (!result.ok) {
      message.set(null);
      error.set(result.error ?? `Could not set the default model for ${connection}.`);
      return;
    }
    error.set(null);
    message.set(result.message ?? `Default model set to ${modelId} for ${connection}.`);
  };

  const setDefault = (connection: string) => {
    const result = parseActionResult(props.client.setDefaultConnection(connection));
    if (!result.ok) {
      message.set(null);
      error.set(result.error ?? `Could not set ${connection} as the default.`);
      return;
    }
    error.set(null);
    message.set(result.message ?? `Default connection set to ${connection}.`);
  };

  const createCustom = () => {
    const name = customName().trim();
    const base = customBase().trim();
    const env = customEnv().trim();
    if (!name || !base || !env) {
      message.set(null);
      error.set("Connection name, base URL, and API key environment variable are required.");
      return;
    }
    const result = parseActionResult(props.client.saveCustomConnection(name, base, env));
    if (!result.ok) {
      message.set(null);
      error.set(result.error ?? `Could not add connection ${name}.`);
      return;
    }
    customName.set("");
    customBase.set("");
    customEnv.set("");
    customOpen.set(false);
    chosen.set(name);
    apiKey.set("");
    error.set(null);
    message.set(result.message ?? `Added custom connection ${name}.`);
    props.client.loadModels(name);
  };

  const startOAuth = () => {
    message.set(null);
    error.set(null);
    const started = props.client.startOauth(terminal);
    if (!started && !props.snapshot().oauth.pending) {
      const failure = props.snapshot().oauth.error;
      error.set(failure ?? "Could not start ChatGPT sign-in.");
    }
  };

  const signOut = () => {
    const account = signedInOAuth();
    const service = account?.name ?? "chatgpt";
    const result = parseActionResult(props.client.signOut(service));
    if (!result.ok) {
      message.set(null);
      error.set(result.error ?? `Could not sign out of ${service}.`);
      return;
    }
    chosen.set("");
    apiKey.set("");
    error.set(null);
    message.set(result.message ?? `Signed out of ${service}.`);
  };

  const setOpen = (open: boolean) => {
    props.onOpenChange(open);
  };

  return (
    <Dialog open={props.open()} onOpenChange={({ open }) => setOpen(open)}>
      <DialogContent showCloseButton={false} class="max-w-[760px]">
        <DialogHeader>
          <DialogTitle text="Model and connections" />
          <DialogDescription text="Choose this session's model and manage connections, credentials, and defaults." />
        </DialogHeader>
        <Scroll
          testID="model-panel"
          accessibilityLabel="Model and connection settings"
          class="max-h-[500px] min-h-0 w-full"
          ref={(node) => scroll.set(node)}
        >
          <View class="flex w-full min-w-0 flex-col gap-3 pr-1">
            <View
              testID="connection-summary"
              class="flex w-full flex-col gap-1 border border-border bg-background px-3 py-2"
            >
              <Text
                testID="session-model-summary"
                class="w-full truncate font-mono text-[10px] font-bold text-muted-foreground"
              >
                {`SESSION ${props.snapshot().connection || "none"} · ${props.snapshot().model}`}
              </Text>
              <Text
                testID="default-connection-summary"
                class="w-full truncate font-mono text-[10px] text-muted-foreground"
              >
                {`DEFAULT ${defaultName() || "none"} · NEW SESSIONS ONLY`}
              </Text>
            </View>

            <If when={props.snapshot().activeId === null}>
              <Alert title="NO ACTIVE SESSION" tone="warning" class="w-full">
                <Text class="w-full font-mono text-[10px] text-foreground">
                  Create or select a session before choosing its model. SET DEFAULT changes only the
                  connection for new sessions.
                </Text>
              </Alert>
            </If>

            <If when={message() !== null}>
              <Alert title="CONNECTION UPDATED" tone="success" class="w-full">
                <Text testID="model-message" class="w-full font-mono text-[10px] text-foreground">
                  {message() ?? ""}
                </Text>
              </Alert>
            </If>
            <If when={error() !== null}>
              <Alert title="ACTION FAILED" tone="danger" class="w-full">
                <Text testID="model-error" class="w-full font-mono text-[10px] text-foreground">
                  {error() ?? ""}
                </Text>
              </Alert>
            </If>

            <View
              testID="oauth-section"
              class="flex w-full min-w-0 flex-col gap-2 border border-border bg-card p-3"
            >
              <Text class="font-mono text-[10px] font-bold text-muted-foreground">
                CHATGPT OAUTH
              </Text>
              <Text testID="oauth-account" class="w-full font-mono text-[10px] font-bold text-foreground">
                {oauthAccountLabel()}
              </Text>
              <Text testID="oauth-status" class="w-full font-mono text-[10px] text-foreground">
                {oauthStatus()}
              </Text>
              <View class="flex w-full flex-row flex-wrap items-center gap-2">
                <Button
                  label={props.snapshot().oauth.pending ? "SIGNING IN..." : "SIGN IN WITH CHATGPT"}
                  variant="outline"
                  size="sm"
                  accessibilityLabel="Sign in with ChatGPT"
                  disabled={props.snapshot().oauth.pending}
                  onPress={startOAuth}
                />
                <If when={signedInOAuth() !== null}>
                  <Button
                    label="SIGN OUT"
                    variant="outline"
                    size="sm"
                    accessibilityLabel="Sign out of ChatGPT"
                    disabled={props.snapshot().oauth.pending}
                    onPress={signOut}
                  />
                </If>
              </View>
              <If when={props.snapshot().oauth.url !== null}>
                <Text testID="oauth-url" class="w-full font-mono text-[10px] text-primary">
                  {props.snapshot().oauth.url ?? ""}
                </Text>
              </If>
              <If when={props.snapshot().oauth.message !== null}>
                <Text testID="oauth-message" class="w-full font-mono text-[10px] text-muted-foreground">
                  {props.snapshot().oauth.message ?? ""}
                </Text>
              </If>
              <If when={props.snapshot().oauth.error !== null}>
                <Alert title="SIGN-IN FAILED" tone="danger" class="w-full">
                  <Text testID="oauth-error" class="w-full font-mono text-[10px] text-foreground">
                    {props.snapshot().oauth.error ?? ""}
                  </Text>
                </Alert>
              </If>
            </View>

            <If when={profile() !== null}>
              <View
                testID="profile-detail"
                class="flex w-full min-w-0 flex-col gap-2 border border-border bg-card p-3"
              >
                <Text class="font-mono text-xs font-bold text-foreground">
                  {profile()?.label === profile()?.name
                    ? (profile()?.label ?? "")
                    : `${profile()?.label ?? ""} · ${profile()?.name ?? ""}`}
                </Text>
                <Text class="w-full truncate font-mono text-[10px] text-muted-foreground">
                  {`API ${profile()?.apiBase ?? ""}`}
                </Text>
                <Text class="w-full font-mono text-[10px] text-muted-foreground">
                  {`CONNECTION MODEL ${profile()?.model || "(none)"}`}
                </Text>
                <If when={connectionNeedsDefaultModel()}>
                  <Text
                    testID="connection-no-default-model"
                    class="w-full font-mono text-[10px] text-muted-foreground"
                  >
                    NO DEFAULT MODEL FOR NEW SESSIONS
                  </Text>
                </If>
                <Text testID="profile-credential" class="w-full font-mono text-[10px] font-bold text-foreground">
                  {`CREDENTIAL ${profile()?.credential ?? ""}`}
                </Text>
                <If when={(profile()?.guidance ?? "") !== ""}>
                  <Alert title="CREDENTIAL REQUIRED" tone="warning" class="w-full">
                    <Text testID="credential-guidance" class="w-full font-mono text-[10px] text-foreground">
                      {profile()?.guidance ?? ""}
                    </Text>
                  </Alert>
                </If>
                <If when={profile()?.oauth !== true}>
                  <View class="flex w-full flex-row items-center gap-2">
                    <Input
                      testID="api-key-input"
                      value={apiKey()}
                      masked
                      placeholder={
                        profile()?.apiKeyEnv ? `Save ${profile()?.apiKeyEnv}` : "Save API key"
                      }
                      accessibilityLabel="API key"
                      autoCorrect={false}
                      autoCapitalize="none"
                      submitBehavior="submit"
                      class="min-w-0 flex-1"
                      onChange={(event) => apiKey.set(event.value)}
                      onSubmit={() => saveKey()}
                    />
                    <Button
                      label="SAVE KEY"
                      size="sm"
                      accessibilityLabel="Save API key"
                      disabled={apiKey().trim().length === 0}
                      onPress={saveKey}
                    />
                  </View>
                </If>
                <If when={profile()?.oauth === true}>
                  <Text class="w-full font-mono text-[10px] text-muted-foreground">
                    {`OAUTH ${profile()?.oauthAccount ?? "not signed in"}`}
                  </Text>
                </If>
              </View>
            </If>

            <View testID="model-catalog" class="flex w-full min-w-0 flex-col gap-1">
              <View class="flex w-full flex-row items-center gap-2">
                <Text class="min-w-0 flex-1 truncate font-mono text-[10px] font-bold text-muted-foreground">
                  {`MODELS · ${selectedName() || "none"}`}
                </Text>
                <Button
                  label="REFRESH"
                  variant="ghost"
                  size="xs"
                  accessibilityLabel="Refresh models"
                  disabled={!selectedName()}
                  onPress={reloadModels}
                />
              </View>
              <If
                when={
                  props.snapshot().models.loading &&
                  props.snapshot().models.connection === selectedName()
                }
              >
                <View class="flex w-full flex-row items-center gap-2 border border-border bg-background p-2">
                  <Spinner variant="matrix" size="sm" label="Loading models" />
                  <Text class="font-mono text-[10px] text-muted-foreground">LOADING MODELS...</Text>
                </View>
              </If>
              <If
                when={
                  props.snapshot().models.error !== null &&
                  props.snapshot().models.connection === selectedName()
                }
              >
                <Alert title="MODEL CATALOG UNAVAILABLE" tone="danger" class="w-full">
                  <Text testID="model-catalog-error" class="w-full font-mono text-[10px] text-foreground">
                    {props.snapshot().models.error ?? ""}
                  </Text>
                </Alert>
              </If>
              {modelsForSelected().map((model) => (
                <View
                  testID={`model-${selectedName()}-${model.id}`}
                  class={`flex w-full min-w-0 flex-row items-center gap-2 border px-2 py-1.5 ${
                    sessionModelCurrent(model.id)
                      ? "border-primary bg-secondary"
                      : "border-border bg-card"
                  }`}
                >
                  <View
                    role="button"
                    accessibilityLabel={`Select model ${model.id}`}
                    onPress={() => chooseModel(selectedName(), model.id)}
                    class="flex min-w-0 flex-1 cursor-pointer flex-row items-center gap-2"
                  >
                    <Text class="min-w-0 flex-1 truncate font-mono text-xs text-foreground">
                      {model.display_name ? `${model.id} · ${model.display_name}` : model.id}
                    </Text>
                    <If when={sessionModelCurrent(model.id)}>
                      <Badge label="CURRENT" variant="accent" />
                    </If>
                  </View>
                  <If when={connectionNeedsDefaultModel()}>
                    <Button
                      label="SET DEFAULT MODEL"
                      variant="outline"
                      size="xs"
                      accessibilityLabel={`Set ${model.id} as default model for ${selectedName()}`}
                      onPress={() => setConnectionDefaultModel(selectedName(), model.id)}
                    />
                  </If>
                </View>
              ))}
              <If
                when={
                  props.snapshot().models.connection === selectedName() &&
                  !props.snapshot().models.loading &&
                  props.snapshot().models.error === null &&
                  modelsForSelected().length === 0
                }
              >
                <Text class="p-2 font-mono text-[10px] text-muted-foreground">
                  NO MODELS REPORTED
                </Text>
              </If>
            </View>

            <View class="flex w-full min-w-0 flex-col gap-1">
              <View class="flex w-full flex-row items-center gap-2">
                <Text class="min-w-0 flex-1 font-mono text-[10px] font-bold text-muted-foreground">
                  CONNECTIONS
                </Text>
                <Button
                  label={customOpen() ? "CANCEL" : "ADD CUSTOM"}
                  variant="ghost"
                  size="xs"
                  accessibilityLabel={
                    customOpen() ? "Cancel custom connection" : "Add custom connection"
                  }
                  onPress={() => customOpen.set(!customOpen())}
                />
              </View>
              <If when={customOpen()}>
                <View
                  testID="custom-connection-form"
                  class="flex w-full min-w-0 flex-col gap-2 border border-border bg-card p-2"
                >
                  <Text class="font-mono text-[10px] font-bold text-muted-foreground">
                    CUSTOM CONNECTION · OPENAI-CHAT · HOST STORE
                  </Text>
                  <Input
                    testID="custom-connection-name"
                    value={customName()}
                    placeholder="Connection name"
                    accessibilityLabel="Connection name"
                    autoCorrect={false}
                    autoCapitalize="none"
                    submitBehavior="submit"
                    class="w-full"
                    onChange={(event) => customName.set(event.value)}
                    onSubmit={() => createCustom()}
                  />
                  <Input
                    testID="custom-connection-base"
                    value={customBase()}
                    placeholder="https://gateway.example.com/v1"
                    accessibilityLabel="Base URL"
                    autoCorrect={false}
                    autoCapitalize="none"
                    submitBehavior="submit"
                    class="w-full"
                    onChange={(event) => customBase.set(event.value)}
                    onSubmit={() => createCustom()}
                  />
                  <Input
                    testID="custom-connection-env"
                    value={customEnv()}
                    placeholder="GATEWAY_API_KEY"
                    accessibilityLabel="API key environment variable"
                    autoCorrect={false}
                    autoCapitalize="none"
                    submitBehavior="submit"
                    class="w-full"
                    onChange={(event) => customEnv.set(event.value)}
                    onSubmit={() => createCustom()}
                  />
                  <View class="flex w-full flex-row items-center gap-2">
                    <Text class="min-w-0 flex-1 font-mono text-[10px] text-muted-foreground">
                      KEY VALUE: EXPORT THE VARIABLE OR SAVE IT ON THE CONNECTION CARD
                    </Text>
                    <Button
                      label="CREATE CONNECTION"
                      size="sm"
                      accessibilityLabel="Create connection"
                      disabled={
                        customName().trim().length === 0 ||
                        customBase().trim().length === 0 ||
                        customEnv().trim().length === 0
                      }
                      onPress={createCustom}
                    />
                  </View>
                </View>
              </If>
              {props.snapshot().profiles.map((item) => (
                <View
                  testID={`profile-${item.name}`}
                  class={`flex w-full min-w-0 flex-col gap-1 border p-2 ${
                    item.name === selectedName()
                      ? "border-primary bg-secondary"
                      : "border-border bg-card"
                  }`}
                >
                  <View
                    role="button"
                    accessibilityLabel={`Select connection ${item.label}`}
                    onPress={() => chooseProfile(item.name)}
                    class="flex w-full min-w-0 cursor-pointer flex-col gap-1"
                  >
                    <View class="flex w-full flex-row flex-wrap items-center gap-1">
                      <Text class="font-mono text-xs font-bold text-foreground">{item.label}</Text>
                      {item.default ? <Badge label="DEFAULT" variant="accent" /> : null}
                      <Badge label={item.builtIn ? "BUILT-IN" : "SAVED"} variant="outline" />
                      {item.oauth ? <Badge label="OAUTH" variant="outline" /> : null}
                      <Badge
                        testID={`profile-credential-badge-${item.name}`}
                        label={item.credentialReady ? "READY" : "MISSING"}
                        variant={item.credentialReady ? "accent" : "outline"}
                        dot={!item.credentialReady}
                      />
                    </View>
                    <Text class="w-full truncate font-mono text-[10px] text-muted-foreground">
                      {`${item.name} · ${item.provider} · ${item.model || "(no default model)"}`}
                    </Text>
                    <Text class="w-full truncate font-mono text-[10px] text-muted-foreground">
                      {item.credential}
                    </Text>
                  </View>
                  <View class="flex w-full flex-row items-center gap-2 border-t border-border pt-1">
                    <Text class="min-w-0 flex-1 truncate font-mono text-[10px] text-muted-foreground">
                      {item.default
                        ? "DEFAULT FOR NEW SESSIONS"
                        : "NOT THE DEFAULT FOR NEW SESSIONS"}
                    </Text>
                    <If when={!item.default}>
                      <Button
                        label="SET DEFAULT"
                        variant="ghost"
                        size="xs"
                        accessibilityLabel={`Set ${item.label} as default connection`}
                        onPress={() => setDefault(item.name)}
                      />
                    </If>
                  </View>
                </View>
              ))}
            </View>
          </View>
        </Scroll>
        <DialogFooter>
          <Button
            label="CLOSE"
            variant="ghost"
            size="sm"
            accessibilityLabel="Close model settings"
            onPress={() => setOpen(false)}
          />
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function SessionInfoDialog(props: {
  open: () => boolean;
  onOpenChange: (open: boolean) => void;
  snapshot: () => Snapshot;
  client: WorkbenchClient;
}) {
  const viewingContext = linkedSignal(() => {
    props.open();
    return false;
  });
  const context = linkedSignal<ContextView>(() => {
    props.open();
    return emptyContextView();
  });

  const loadContextChunk = (offset: number, append: boolean) => {
    const sessionId = props.snapshot().activeId;
    if (!sessionId) {
      context.set({
        ...emptyContextView(),
        error: "Select a session to view its context file.",
      });
      return;
    }
    context.update((current) => ({ ...current, loading: true, error: null }));
    const chunk = parseOutputChunk(
      props.client.loadContext(sessionId, offset, CONTEXT_CHUNK_BYTES),
    );
    if (!chunk.ok) {
      context.update((current) => ({
        ...current,
        loading: false,
        error: chunk.error ?? "context file unavailable",
      }));
      return;
    }
    context.update((current) => ({
      ...current,
      loading: false,
      loaded: true,
      error: null,
      path: chunk.path ?? current.path,
      text: append ? current.text + (chunk.text ?? "") : (chunk.text ?? ""),
      nextOffset: chunk.nextOffset ?? current.nextOffset,
      eof: chunk.eof ?? true,
      size: chunk.size ?? current.size,
    }));
  };

  const openContext = () => {
    if (props.snapshot().activeId === null) {
      return;
    }
    viewingContext.set(true);
    context.set(emptyContextView());
    loadContextChunk(0, false);
  };

  const loadMoreContext = () => {
    const current = context();
    if (!current.loaded || current.eof || current.loading) {
      return;
    }
    loadContextChunk(current.nextOffset, true);
  };

  const close = () => {
    props.onOpenChange(false);
  };

  const back = () => {
    viewingContext.set(false);
    context.set(emptyContextView());
  };

  return (
    <Dialog
      open={props.open()}
      onOpenChange={({ open }) => {
        if (!open) {
          close();
        }
      }}
    >
      <DialogContent showCloseButton={false} class="max-w-[860px]">
        <DialogHeader>
          <DialogTitle text={viewingContext() ? "Context file" : "Session info"} />
          <DialogDescription
            text={
              viewingContext()
                ? "Read-only canonical context maintained by the model."
                : "Inspect this session and its model-maintained context file."
            }
          />
        </DialogHeader>
        <Scroll testID="session-info-panel" class="max-h-[500px] min-h-0 w-full">
          <View class="flex w-full min-w-0 flex-col gap-3 pr-1">
            <If when={!viewingContext()}>
              <View
                testID="session-info-card"
                class="flex w-full min-w-0 flex-col gap-1 border border-border bg-card p-3"
              >
                <Text class="font-mono text-xs font-bold text-foreground">
                  {props.snapshot().title}
                </Text>
                <Text testID="session-info-id" class="w-full truncate font-mono text-[10px] text-muted-foreground">
                  {`ID ${props.snapshot().activeId ?? "none"}`}
                </Text>
                <Text class="w-full font-mono text-[10px] text-muted-foreground">
                  {`STATUS ${props.snapshot().status.toUpperCase()} · MODEL ${
                    props.snapshot().connection || "none"
                  } · ${props.snapshot().model}`}
                </Text>
                <Text class="w-full truncate font-mono text-[10px] text-muted-foreground">
                  {`CWD ${props.snapshot().cwd || "none"}`}
                </Text>
                <Text class="w-full font-mono text-[10px] text-muted-foreground">
                  {`PROJECT ${props.snapshot().trusted ? "TRUSTED" : "UNTRUSTED"} · CTX ${formatTokens(
                    props.snapshot().contextTokens,
                  )} · COST ${formatCost(props.snapshot().costUsd)}`}
                </Text>
              </View>

              <View
                testID="session-context-entry"
                class="flex w-full min-w-0 flex-col gap-2 border border-border bg-card p-3"
              >
                <View class="flex w-full flex-row flex-wrap items-center gap-2">
                  <Text class="font-mono text-[10px] font-bold text-muted-foreground">
                    CONTEXT FILE
                  </Text>
                  <Badge label="MODEL-MAINTAINED" variant="outline" />
                  <Badge label="READ ONLY" variant="outline" />
                </View>
                <Text class="w-full font-mono text-[10px] text-foreground">
                  Each session has one canonical Responses-format context file. The model reads and
                  edits it directly; this viewer never writes.
                </Text>
                <Text class="w-full font-mono text-[10px] text-muted-foreground">
                  context.json
                </Text>
                <View class="flex w-full flex-row items-center gap-2">
                  <Button
                    label="VIEW CONTEXT"
                    variant="outline"
                    size="sm"
                    accessibilityLabel="View context file"
                    disabled={props.snapshot().activeId === null}
                    onPress={openContext}
                  />
                </View>
              </View>
            </If>

            <If when={viewingContext()}>
              <View
                testID="context-viewer"
                class="flex w-full min-w-0 flex-col gap-2 border border-border bg-card p-3"
              >
                <View class="flex w-full flex-row flex-wrap items-center gap-2">
                  <Badge label="MODEL-MAINTAINED" variant="outline" />
                  <Badge label="READ ONLY" variant="outline" />
                  <View class="flex-1" />
                  <Text
                    testID="context-size"
                    class="font-mono text-[10px] text-muted-foreground"
                  >
                    {context().loaded
                      ? `${context().eof ? "FULL" : "PREVIEW"} · ${context().nextOffset} / ${
                          context().size
                        } BYTES`
                      : "ON DEMAND"}
                  </Text>
                </View>
                <Text
                  testID="context-path"
                  class="w-full truncate font-mono text-[10px] text-muted-foreground"
                >
                  {context().path || "context.json"}
                </Text>
                <If when={context().loading && !context().loaded}>
                  <View class="flex w-full flex-row items-center gap-2 border border-border bg-background p-2">
                    <Spinner variant="matrix" size="sm" label="Loading context" />
                    <Text class="font-mono text-[10px] text-muted-foreground">
                      LOADING CONTEXT...
                    </Text>
                  </View>
                </If>
                <If when={context().error !== null}>
                  <Alert title="CONTEXT FILE UNAVAILABLE" tone="danger" class="w-full">
                    <Text
                      testID="context-error"
                      class="w-full font-mono text-[10px] text-foreground"
                    >
                      {context().error ?? ""}
                    </Text>
                  </Alert>
                </If>
                <If when={context().loaded}>
                  <Scroll
                    testID="context-scroll"
                    class="max-h-[340px] w-full border border-border bg-background p-3"
                  >
                    <Text
                      testID="context-text"
                      class="w-full font-mono text-[11px] leading-relaxed text-foreground"
                    >
                      {preserveIndent(context().text)}
                    </Text>
                  </Scroll>
                </If>
                <If when={context().loaded && !context().eof}>
                  <View class="flex w-full flex-row items-center gap-2">
                    <Text class="min-w-0 flex-1 font-mono text-[10px] text-muted-foreground">
                      {`${context().nextOffset} / ${context().size} BYTES`}
                    </Text>
                    <Button
                      label="LOAD MORE"
                      variant="outline"
                      size="xs"
                      accessibilityLabel="Load more context"
                      disabled={context().loading}
                      onPress={loadMoreContext}
                    />
                  </View>
                </If>
              </View>
            </If>
          </View>
        </Scroll>
        <DialogFooter>
          <If when={viewingContext()}>
            <Button
              label="BACK"
              variant="ghost"
              size="sm"
              accessibilityLabel="Back to session info"
              onPress={back}
            />
          </If>
          <Button
            label="CLOSE"
            variant="ghost"
            size="sm"
            accessibilityLabel="Close session info"
            onPress={close}
          />
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function ProjectDialog(props: {
  open: () => boolean;
  onOpenChange: (open: boolean) => void;
  snapshot: () => Snapshot;
  path: Signal<string>;
  info: Signal<DirInfo | null>;
  error: Signal<string | null>;
  onInspect: (raw: string) => void;
  onAdd: (target: string) => void;
  onChooseFolder: () => void;
}) {
  const terminal = platform.idiom === "terminal";
  const choosePath = (value: string) => {
    props.path.set(value);
    props.info.set(null);
    props.error.set(null);
  };

  const chooseRecent = (dir: string) => {
    props.path.set(dir);
    props.onInspect(dir);
  };

  const canAdd = () =>
    props.path().trim().length > 0 &&
    props.info()?.exists === true &&
    !props.snapshot().busy;

  return (
    <Dialog open={props.open()} onOpenChange={({ open }) => props.onOpenChange(open)}>
      <DialogContent showCloseButton={false} class="max-w-[720px]">
        <DialogHeader>
          <DialogTitle text="Add or switch project" />
          <DialogDescription text="Choose a directory to add to the project list and make current." />
        </DialogHeader>
        <Scroll testID="project-panel" class="max-h-[360px] min-h-0 w-full">
          <View class="flex w-full min-w-0 flex-col gap-3 pr-1">
            <View class="flex w-full min-w-0 flex-col gap-1">
              <Text class="font-mono text-[10px] font-bold text-muted-foreground">
                PROJECT DIRECTORY
              </Text>
              <View class="flex w-full flex-row items-center gap-2">
                <Input
                  testID="project-path"
                  value={props.path()}
                  placeholder="/path/to/project"
                  accessibilityLabel="Project directory"
                  autoCorrect={false}
                  autoCapitalize="none"
                  submitBehavior="submit"
                  class="min-w-0 flex-1"
                  onChange={(event) => choosePath(event.value)}
                  onSubmit={() => props.onInspect(props.path())}
                />
                <Button
                  label="CHECK"
                  variant="outline"
                  size="sm"
                  accessibilityLabel="Check directory"
                  disabled={props.path().trim().length === 0}
                  onPress={() => props.onInspect(props.path())}
                />
                <If when={!terminal}>
                  <Button
                    label="CHOOSE FOLDER"
                    variant="outline"
                    size="sm"
                    accessibilityLabel="Choose folder with system picker"
                    disabled={props.snapshot().busy}
                    onPress={props.onChooseFolder}
                  />
                </If>
              </View>
            </View>

            <If when={props.snapshot().recentDirs.length > 0}>
              <View class="flex w-full min-w-0 flex-col gap-1">
                <Text class="font-mono text-[10px] font-bold text-muted-foreground">
                  RECENT DIRECTORIES
                </Text>
                {props.snapshot().recentDirs.map((dir, index) => (
                  <View
                    testID={`recent-dir-${index}`}
                    role="button"
                    accessibilityLabel={`Use recent directory ${dir}`}
                    onPress={() => chooseRecent(dir)}
                    class="flex w-full min-w-0 cursor-pointer flex-row items-center gap-2 border border-border bg-card px-2 py-1.5"
                  >
                    <Text class="min-w-0 flex-1 truncate font-mono text-[10px] text-foreground">
                      {dir}
                    </Text>
                  </View>
                ))}
              </View>
            </If>

            <If when={props.info() !== null}>
              <View
                testID="project-info"
                class="flex w-full min-w-0 flex-col gap-2 border border-border bg-background p-3"
              >
                <Text testID="project-cwd" class="w-full font-mono text-[10px] text-foreground">
                  {`DIR ${props.info()?.cwd ?? ""}`}
                </Text>
                <If when={(props.info()?.root ?? "") !== (props.info()?.cwd ?? "")}>
                  <Text class="w-full font-mono text-[10px] text-muted-foreground">
                    {`ROOT ${props.info()?.root ?? ""}`}
                  </Text>
                </If>
                <If when={(props.info()?.branch ?? "").length > 0}>
                  <Text class="w-full font-mono text-[10px] text-muted-foreground">
                    {`BRANCH ${props.info()?.branch ?? ""}`}
                  </Text>
                </If>
                <If when={props.info()?.exists === false}>
                  <Alert title="DIRECTORY NOT FOUND" tone="danger" class="w-full">
                    <Text testID="project-missing" class="w-full font-mono text-[10px] text-foreground">
                      {`No directory exists at ${props.info()?.cwd ?? ""}.`}
                    </Text>
                  </Alert>
                </If>
                <If when={props.info()?.exists === true}>
                  <If when={props.info()?.trusted === true}>
                    <Badge testID="project-trusted" label="TRUSTED PROJECT" variant="accent" />
                  </If>
                  <If when={props.info()?.trusted === false}>
                    <Alert title="PROJECT NOT TRUSTED" tone="warning" class="w-full">
                      <Text class="w-full font-mono text-[10px] text-foreground">
                        Trust this project from its header after adding it; instructions and skills
                        stay disabled until then.
                      </Text>
                    </Alert>
                  </If>
                </If>
              </View>
            </If>

            <If when={props.error() !== null}>
              <Alert title="PROJECT ERROR" tone="danger" class="w-full">
                <Text testID="project-error" class="w-full font-mono text-[10px] text-foreground">
                  {props.error() ?? ""}
                </Text>
              </Alert>
            </If>
          </View>
        </Scroll>
        <DialogFooter>
          <Button
            label="CANCEL"
            variant="ghost"
            size="sm"
            accessibilityLabel="Cancel project dialog"
            onPress={() => props.onOpenChange(false)}
          />
          <Button
            label="ADD PROJECT"
            size="sm"
            accessibilityLabel="Add or switch to project"
            disabled={!canAdd()}
            onPress={() => props.onAdd(props.info()?.cwd ?? props.path().trim())}
          />
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function WorkspaceView(props: { client: WorkbenchClient }) {
  const state = signal<Snapshot>(parseSnapshot(props.client.refresh()));
  const activeId = signal<string | null>(state().activeId);
  let seen = state().revision;
  const draft = signal("");
  const query = signal(state().query);
  const renaming = signal<string | null>(null);
  const renameDraft = signal("");
  const pendingDelete = signal<string | null>(null);
  const modelOpen = signal(false);
  const sessionInfoOpen = signal(false);
  const projectOpen = signal(false);
  const projectPath = signal("");
  const projectInfo = signal<DirInfo | null>(null);
  const projectError = signal<string | null>(null);
  const outputs = signal<Record<string, ToolOutputView>>({});
  const diffs = signal<Record<string, ToolDiffView>>({});
  const searchRef = signal<InputRef | undefined>(undefined);
  const composerRef = signal<InputRef | undefined>(undefined);

  const focusComposer = (defer = false) => {
    if (!defer) {
      composerRef()?.focus();
      return;
    }
    setTimeout(() => composerRef()?.focus(), 0);
  };
  const focusSearch = () => {
    searchRef()?.focus();
  };

  const applySnapshot = (next: Snapshot) => {
    seen = next.revision;
    state.set(next);
    query.set(next.query);
    if (activeId() !== next.activeId) {
      activeId.set(next.activeId);
    }
  };

  const timer = setInterval(() => {
    const raw = props.client.poll(seen);
    if (raw !== null) {
      applySnapshot(parseSnapshot(raw));
    }
  }, 80);
  cleanup(() => {
    clearInterval(timer);
    props.client.shutdown();
  });

  const refresh = () => applySnapshot(parseSnapshot(props.client.refresh()));
  const select = (id: string) => {
    props.client.select(id);
  };
  const inspectProjectPath = (raw: string) => {
    const target = raw.trim();
    if (!target) {
      projectInfo.set(null);
      projectError.set("Project directory is required.");
      return;
    }
    const result = parseDirInfo(props.client.inspectDir(target));
    if (!result.ok) {
      projectInfo.set(null);
      projectError.set(result.error ?? "Could not inspect directory.");
      return;
    }
    projectError.set(null);
    projectInfo.set({
      cwd: result.cwd ?? target,
      root: result.root ?? result.cwd ?? target,
      branch: result.branch ?? "",
      trusted: result.trusted ?? false,
      exists: result.exists ?? true,
    });
  };
  const openProjectDialog = () => {
    if (state().busy) {
      return;
    }
    const initial = state().currentProject.cwd || state().cwd || "";
    projectPath.set(initial);
    projectInfo.set(null);
    projectError.set(null);
    if (initial) {
      inspectProjectPath(initial);
    }
    projectOpen.set(true);
  };
  const addProject = (target: string) => {
    if (!target || state().busy) {
      return;
    }
    const result = parseActionResult(props.client.addProject(target));
    if (!result.ok) {
      projectError.set(result.error ?? "Could not add project.");
      return;
    }
    projectError.set(null);
    projectOpen.set(false);
    draft.set("");
    refresh();
    focusComposer(true);
  };
  const switchProject = (cwd: string) => {
    const target = cwd.trim();
    if (!target) {
      return;
    }
    const result = parseActionResult(props.client.selectProject(target));
    if (result.ok) {
      refresh();
    }
  };
  const removeProject = (cwd: string) => {
    if (!cwd) {
      return;
    }
    const result = parseActionResult(props.client.forgetProject(cwd));
    if (result.ok) {
      refresh();
    }
  };
  const chooseProjectFolder = () => {
    const initial = projectPath().trim() || state().currentProject.cwd || state().cwd;
    Promise.resolve(props.client.chooseFolder(initial))
      .then((raw) => {
        if (!projectOpen()) {
          return;
        }
        const result = parseActionResult(raw);
        if (!result.ok) {
          projectError.set(result.error ?? "Could not open folder picker.");
          return;
        }
        if (result.cancelled || !result.cwd) {
          return;
        }
        projectPath.set(result.cwd);
        projectInfo.set(null);
        projectError.set(null);
        inspectProjectPath(result.cwd);
      })
      .catch((error) => {
        if (projectOpen()) {
          projectError.set(error instanceof Error ? error.message : String(error));
        }
      });
  };
  const newChat = (cwd: string) => {
    if (state().busy) {
      return;
    }
    if (props.client.newChat(cwd)) {
      draft.set("");
      refresh();
      focusComposer();
    }
  };
  const setAllSessions = (enabled: boolean) => {
    props.client.setAllSessions(enabled);
    refresh();
  };
  const setArchivedView = (enabled: boolean) => {
    props.client.setArchivedView(enabled);
    refresh();
  };
  const trustProject = (cwd: string) => {
    if (!cwd) {
      return;
    }
    if (parseActionResult(props.client.trustProject(cwd)).ok) {
      refresh();
    }
  };
  const openModelDialog = () => {
    const snapshot = state();
    const name =
      snapshot.connection ||
      snapshot.profiles.find((item) => item.default)?.name ||
      snapshot.profiles[0]?.name;
    if (name) {
      props.client.loadModels(name);
    }
    modelOpen.set(true);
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
  const retryRun = () => {
    if (!state().running && state().retryText !== null) {
      props.client.retry();
    }
  };
  const archiveActive = () => {
    const id = state().activeId;
    if (!id || state().busy) {
      return;
    }
    if (props.client.archiveSession(id)) {
      draft.set("");
      refresh();
    }
  };
  const restoreActive = () => {
    const id = state().activeId;
    if (!id || state().busy) {
      return;
    }
    if (props.client.restoreSession(id)) {
      refresh();
    }
  };
  const pruneSessionCaches = (id: string) => {
    outputs.update((current) => {
      const next: Record<string, ToolOutputView> = {};
      for (const [key, value] of Object.entries(current)) {
        if (!key.startsWith(`${id}:`)) {
          next[key] = value;
        }
      }
      return next;
    });
    diffs.update((current) => {
      const next: Record<string, ToolDiffView> = {};
      for (const [key, value] of Object.entries(current)) {
        if (!key.startsWith(`${id}:`)) {
          next[key] = value;
        }
      }
      return next;
    });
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
      focusComposer(true);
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
      pruneSessionCaches(id);
      pendingDelete.set(null);
      if (state().activeId === id) {
        draft.set("");
      }
      focusComposer(true);
    }
  };
  const pendingDeleteTitle = () => {
    const id = pendingDelete();
    return state().sessions.find((session) => session.id === id)?.title ?? state().title;
  };
  const modalOpen = computed(
    () =>
      renaming() !== null ||
      pendingDelete() !== null ||
      modelOpen() ||
      sessionInfoOpen() ||
      projectOpen(),
  );

  const closeModal = () => {
    if (projectOpen()) {
      projectOpen.set(false);
      return true;
    }
    if (sessionInfoOpen()) {
      sessionInfoOpen.set(false);
      return true;
    }
    if (modelOpen()) {
      modelOpen.set(false);
      return true;
    }
    if (renaming() !== null) {
      renaming.set(null);
      renameDraft.set("");
      return true;
    }
    if (pendingDelete() !== null) {
      pendingDelete.set(null);
      return true;
    }
    return false;
  };

  effect(() => {
    const cleanups: (() => void)[] = [];
    const guarded = () => !modalOpen();
    cleanups.push(
      keymap.bind(
        "mod+n",
        () => {
          if (!guarded()) {
            return;
          }
          const cwd = state().currentProject.cwd || state().cwd;
          if (cwd) {
            newChat(cwd);
          }
        },
        { when: "always" },
      ),
    );
    cleanups.push(
      keymap.bind(
        "mod+f",
        () => {
          if (guarded()) {
            focusSearch();
          }
        },
        { when: "always" },
      ),
    );
    cleanups.push(
      keymap.bind(
        "/",
        () => {
          if (guarded()) {
            focusSearch();
          }
        },
        { when: "notEditing" },
      ),
    );
    cleanups.push(
      keymap.bind(
        "mod+,",
        () => {
          if (guarded()) {
            openModelDialog();
          }
        },
        { when: "always" },
      ),
    );
    for (let index = 0; index < 9; index += 1) {
      cleanups.push(
        keymap.bind(
          `mod+${index + 1}`,
          () => {
            if (!guarded()) {
              return;
            }
            const project = state().projectCatalog[index];
            if (project && project.exists) {
              switchProject(project.cwd);
            }
          },
          { when: "always" },
        ),
      );
    }
    return () => {
      for (const cleanup of cleanups) {
        cleanup();
      }
    };
  });

  effect(() => {
    return keymap.bind(
      "escape",
      () => {
        if (closeModal()) {
          focusComposer(true);
          return;
        }
        if (state().running && !state().cancelling) {
          cancelRun();
          return;
        }
        focusComposer();
      },
      { when: "always" },
    );
  });

  return (
    <View
      testID={platform.idiom === "terminal" ? "terminal-shell" : "app-shell"}
      class="flex h-full min-h-0 w-full flex-1 flex-col bg-background text-foreground"
    >
      <StatusBar snapshot={state} onModelPress={openModelDialog} />
      <View class="flex min-h-0 flex-1 flex-row">
        <SessionRail
          snapshot={state}
          query={query}
          onQuery={changeQuery}
          onSelect={select}
          onNewChat={newChat}
          onAddProject={openProjectDialog}
          onSelectProject={switchProject}
          onRemoveProject={removeProject}
          onAllSessions={setAllSessions}
          onArchived={setArchivedView}
          onTrustProject={trustProject}
          onInfo={() => sessionInfoOpen.set(true)}
          onRename={startRename}
          onArchive={archiveActive}
          onRestore={restoreActive}
          onDelete={requestDelete}
          onSearchRef={(node) => searchRef.set(node)}
        />
        <View testID="conversation-pane" class="flex min-h-0 min-w-0 flex-1 flex-col">
          <Transcript
            snapshot={state}
            activeId={activeId}
            client={props.client}
            outputs={outputs}
            diffs={diffs}
            onRefresh={refresh}
          />
          <Composer
            snapshot={state}
            draft={draft}
            onDraft={(value) => draft.set(value)}
            onSend={send}
            onCancel={cancelRun}
            onRetry={retryRun}
            onInputRef={(node) => composerRef.set(node)}
          />
        </View>
      </View>

      <ModelDialog
        open={modelOpen}
        onOpenChange={(open) => {
          modelOpen.set(open);
          if (!open) {
            focusComposer(true);
          }
        }}
        snapshot={state}
        client={props.client}
      />

      <SessionInfoDialog
        open={sessionInfoOpen}
        onOpenChange={(open) => {
          sessionInfoOpen.set(open);
          if (!open) {
            focusComposer(true);
          }
        }}
        snapshot={state}
        client={props.client}
      />

      <ProjectDialog
        open={projectOpen}
        onOpenChange={(open) => {
          projectOpen.set(open);
          if (!open) {
            focusComposer(true);
          }
        }}
        snapshot={state}
        path={projectPath}
        info={projectInfo}
        error={projectError}
        onInspect={inspectProjectPath}
        onAdd={addProject}
        onChooseFolder={chooseProjectFolder}
      />

      <Dialog
        open={renaming() !== null}
        onOpenChange={({ open }) => {
          if (!open) {
            renaming.set(null);
            renameDraft.set("");
            focusComposer(true);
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
                focusComposer(true);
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
            focusComposer(true);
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
              onPress={() => {
                pendingDelete.set(null);
                focusComposer(true);
              }}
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

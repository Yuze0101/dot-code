import type { JSX, KeyEvent, ViewRef } from "nsh";
import { Dialog as ModalDialog } from "nsh/base";
import {
  appInfo,
  cleanup,
  Clipboard,
  colorScheme,
  effect,
  keymap,
  openUrl,
  Picker,
  platform,
  Scroll,
  signal,
  Storage,
  Text,
  View,
} from "nsh";
import {
  Badge,
  Button,
  Checkbox,
  Input,
  NativeSelect,
  PixelIcon,
  Spinner,
  Switch,
  Textarea,
  Theme,
  ThemeSwatches,
  ToggleGroup,
  ToggleGroupItem,
} from "nsh-glyph";
import type { AppModel, SettingsPageId } from "./app-model";
import { compactUi, tr } from "./i18n";
import { effortLabel } from "./reasoning";
import {
  baseName,
  EmptyState,
  IconButton,
  MenuHeading,
  NoticeBanner,
} from "./ui-kit";
import type {
  ContextDetailsRow,
  McpServerRow,
  McpToolRow,
  ProfileInfo,
  ProjectRow,
  SettingsInfoRow,
  SkillRow,
  TrashEntryRow,
  UsageHistoryItemRow,
  WorktreeInfoRow,
} from "./workspace-types";
import {
  formatTokens,
  parseActionResult,
  parseJson,
} from "./workspace-state";
import {
  normalizeThemeId,
  themeName,
  themeOptions,
  type ThemeId,
} from "./theme";
import {
  SHORTCUT_ACTIONS,
  isReservedShortcut,
  normalizeKeyCombo,
  prettyShortcut,
} from "./shortcuts";

interface TrashListResult {
  ok: boolean;
  items?: TrashEntryRow[];
  error?: string;
}

interface McpListResult {
  ok?: boolean;
  items?: McpServerRow[];
  error?: string;
}

interface McpCheckResult {
  ok?: boolean;
  tools?: McpToolRow[];
  message?: string;
  error?: string;
}

interface McpCheckState {
  status: "asking" | "ok" | "error";
  tools: McpToolRow[];
  error: string | null;
  message: string | null;
}

interface UsageHistoryResult {
  ok?: boolean;
  items?: UsageHistoryItemRow[];
  error?: string;
}

type UsagePeriod = "week" | "month" | "year";

interface UsageBucket {
  key: string;
  label: string;
  aria: string;
  cost: number;
  total: number;
}

interface ConnPreset {
  id: string;
  name: string;
  label: string;
  provider: string;
  apiBase: string;
  model: string;
  apiKeyEnv: string;
  oauth: boolean;
  hint: string;
}

interface ModelListDraft {
  profile: string;
  checked: Record<string, boolean>;
  added: string[];
}

interface NavEntry {
  id: SettingsPageId;
  label: string;
  group?: string;
}

const PAGES: NavEntry[] = [
  { id: "general", label: "General" },
  { id: "appearance", label: "Appearance" },
  { id: "shortcuts", label: "Shortcuts" },
  { id: "models", label: "Models" },
  { id: "context", label: "Context" },
  { id: "mcp", label: "MCP servers", group: "Tools" },
  { id: "skills", label: "Skills" },
  { id: "usage", label: "Usage", group: "Data" },
  { id: "workspaces", label: "Workspaces" },
  { id: "trash", label: "Trash" },
  { id: "about", label: "About", group: "Dot Code" },
];

const HEADS: Record<SettingsPageId, [string, string]> = {
  general: ["General", "How conversations behave, and when Dot Code asks for your attention."],
  appearance: ["Appearance", "Theme, text and language. Saved on this computer and applied everywhere."],
  shortcuts: ["Shortcuts", "Keys for what you do most."],
  models: ["Models", "The model new conversations use, and how Dot Code reaches it. Open conversations keep theirs."],
  context: ["Context", "What happens when a long conversation outgrows the model's context window."],
  mcp: ["MCP servers", "Tools from MCP servers. The model reaches them from bash."],
  skills: ["Skills", "Instructions you keep for particular kinds of tasks, read by the model when one matches."],
  usage: ["Usage", "What your conversations cost, estimated from the tokens they used."],
  workspaces: ["Workspaces", "Folders Dot Code can work in."],
  trash: ["Trash", "Deleted conversations, with their history, until you delete them for good."],
  about: ["About", "Version, data locations and health."],
};

const EDITORS = [
  { value: "code", title: "VS Code" },
  { value: "cursor", title: "Cursor" },
  { value: "windsurf", title: "Windsurf" },
  { value: "zed", title: "Zed" },
];

const PROVIDERS = [
  { value: "openai-responses", title: "OpenAI Responses" },
  { value: "openai-chat", title: "OpenAI Chat Completions" },
  { value: "anthropic", title: "Anthropic Messages" },
];

const FONT_SIZES = [12, 13, 14, 15, 16, 17, 18, 20, 22];

const MAX_SKILL_BYTES = 1_048_576;

const SHORTCUT_ERROR =
  "Choose a unique modified shortcut. Editing and system shortcuts are reserved.";

const EXTRA_PRESETS: ConnPreset[] = [
  {
    id: "ollama",
    name: "ollama",
    label: "Ollama",
    provider: "openai-chat",
    apiBase: "http://localhost:11434/v1",
    model: "llama3.2",
    apiKeyEnv: "OLLAMA_API_KEY",
    oauth: false,
    hint: "Runs on this computer",
  },
  {
    id: "lmstudio",
    name: "lmstudio",
    label: "LM Studio",
    provider: "openai-chat",
    apiBase: "http://localhost:1234/v1",
    model: "local-model",
    apiKeyEnv: "LMSTUDIO_API_KEY",
    oauth: false,
    hint: "Runs on this computer",
  },
  {
    id: "custom",
    name: "",
    label: "Custom",
    provider: "openai-chat",
    apiBase: "",
    model: "",
    apiKeyEnv: "OPENAI_API_KEY",
    oauth: false,
    hint: "Any compatible endpoint",
  },
];

function SettingRow(props: {
  label: string;
  detail?: string | null;
  children?: JSX.Element;
}) {
  const terminal = platform.idiom === "terminal";
  return (
    <View
      class={`flex w-full min-w-0 border-b border-border px-3 last:border-b-0 ${
        terminal ? "flex-col items-stretch gap-1.5" : "flex-row items-start justify-between gap-4"
      } ${compactUi() ? "py-1.5" : "py-2.5"}`}
    >
      <View class="flex min-w-0 flex-1 flex-col gap-0.5">
        <Text class="font-mono text-[13px] font-bold text-foreground">{tr(props.label)}</Text>
        <If when={(props.detail ?? "").length > 0}>
          <Text class="font-mono text-[11px] leading-relaxed text-muted-foreground">
            {props.detail ?? ""}
          </Text>
        </If>
      </View>
      <View
        class={`flex min-w-0 flex-row flex-wrap gap-2 gap-y-1.5 ${
          terminal ? "w-full items-center justify-start" : "shrink-0 items-center justify-end"
        }`}
      >
        {props.children}
      </View>
    </View>
  );
}

function FieldRow(props: {
  label: string;
  detail?: string | null;
  labelWidth?: string;
  children?: JSX.Element;
}) {
  const terminal = platform.idiom === "terminal";
  return (
    <View
      class={`flex w-full min-w-0 ${terminal ? "flex-col items-stretch gap-1" : "flex-row items-center gap-2"}`}
    >
      <View class={`flex shrink-0 flex-col gap-0.5 ${terminal ? "w-full" : props.labelWidth ?? "w-40"}`}>
        <Text class="font-mono text-[13px] font-bold text-foreground">{props.label}</Text>
        <If when={(props.detail ?? "").length > 0}>
          <Text class="font-mono text-[11px] text-muted-foreground">{props.detail ?? ""}</Text>
        </If>
      </View>
      <View class={terminal ? "flex w-full min-w-0 flex-row flex-wrap items-center gap-2" : "flex min-w-0 flex-1 flex-row items-center gap-2"}>
        {props.children}
      </View>
    </View>
  );
}

function Section(props: { title: string; detail?: string | null; children?: JSX.Element }) {
  return (
    <View class="flex w-full min-w-0 flex-col gap-1.5">
      <View class="flex w-full min-w-0 flex-row items-baseline justify-between gap-2">
        <MenuHeading text={tr(props.title).toUpperCase()} />
        <If when={(props.detail ?? "").length > 0}>
          <Text class="min-w-0 truncate font-mono text-[11px] text-muted-foreground">
            {props.detail ?? ""}
          </Text>
        </If>
      </View>
      <View class="flex w-full min-w-0 flex-col overflow-hidden border border-border bg-background">
        {props.children}
      </View>
    </View>
  );
}

function profileStateText(profile: ProfileInfo): string {
  if (profile.credentialKind === "local") {
    return profile.credentialReady ? "Detected" : "Not running";
  }
  if (profile.credentialReady) {
    return "Ready";
  }
  return profile.guidance ?? (profile.oauth ? "Needs sign-in" : "Needs an API key");
}

function profileConfig(profile: ProfileInfo): Record<string, unknown> {
  return {
    provider: profile.provider,
    apiBase: profile.apiBase,
    model: profile.model || profile.defaultModel || "",
    apiKeyEnv: profile.apiKeyEnv ?? null,
    reasoningEffort: profile.reasoningEffort ?? null,
    maxOutputTokens: profile.maxOutputTokens ?? null,
    requestTimeoutS: profile.requestTimeoutS ?? null,
    streamTimeoutS: profile.streamTimeoutS ?? null,
    streamIdleTimeoutMs: profile.streamIdleTimeoutMs ?? null,
    contextWindow: profile.contextWindow ?? null,
    requestMaxRetries: profile.requestMaxRetries ?? null,
    streamMaxRetries: profile.streamMaxRetries ?? null,
    headers: profile.headers ?? {},
    requestExtra: profile.requestExtra ?? null,
    models: profile.models ?? [],
  };
}

function connectionPresets(profiles: ProfileInfo[]): ConnPreset[] {
  const list: ConnPreset[] = profiles.map((profile) => ({
    id: profile.name,
    name: profile.name,
    label: profile.name === "chatgpt" ? "ChatGPT" : profile.label,
    provider: profile.provider,
    apiBase: profile.apiBase,
    model: profile.model || profile.defaultModel || "",
    apiKeyEnv: profile.apiKeyEnv ?? "",
    oauth: profile.oauth,
    hint: profile.oauth ? "ChatGPT sign-in, no key" : "API key",
  }));
  const seen: Record<string, true> = {};
  for (const item of list) {
    seen[item.id] = true;
  }
  for (const extra of EXTRA_PRESETS) {
    if (!seen[extra.id]) {
      list.push(extra);
    }
  }
  return list;
}

function usageMoney(value: number): string {
  if (value > 0 && value < 0.01) {
    return "<$0.01";
  }
  const whole = `$${value.toLocaleString(undefined, {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  })}`;
  return whole;
}

function periodStartMs(period: UsagePeriod, back: number, now: Date): number {
  const d = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  if (period === "year") {
    d.setFullYear(d.getFullYear() - back, 0, 1);
  } else if (period === "month") {
    d.setMonth(d.getMonth() - back, 1);
  } else {
    d.setDate(d.getDate() - 6 - 7 * back);
  }
  return d.getTime();
}

function itemTimeMs(item: UsageHistoryItemRow): number {
  const parsed = Date.parse(item.updatedAt);
  return Number.isFinite(parsed) ? parsed : 0;
}

function dayKey(value: Date): string {
  return `${value.getFullYear()}-${String(value.getMonth() + 1).padStart(2, "0")}-${String(
    value.getDate(),
  ).padStart(2, "0")}`;
}

function monthKey(value: Date): string {
  return `${value.getFullYear()}-${String(value.getMonth() + 1).padStart(2, "0")}`;
}

function buildUsageBuckets(found: UsageHistoryItemRow[], period: UsagePeriod): UsageBucket[] {
  const now = new Date();
  const buckets: UsageBucket[] = [];
  if (period === "year") {
    for (let month = 0; month < 12; month += 1) {
      const d = new Date(now.getFullYear(), month, 1);
      buckets.push({
        key: monthKey(d),
        label: d.toLocaleDateString(undefined, { month: "short" }),
        aria: monthKey(d),
        cost: 0,
        total: 0,
      });
    }
  } else if (period === "month") {
    const days = now.getDate();
    for (let i = 0; i < days; i += 1) {
      const d = new Date(now.getFullYear(), now.getMonth(), i + 1);
      buckets.push({
        key: dayKey(d),
        label: d.toLocaleDateString(undefined, { month: "short", day: "numeric" }),
        aria: dayKey(d),
        cost: 0,
        total: 0,
      });
    }
  } else {
    for (let i = 6; i >= 0; i -= 1) {
      const d = new Date(now);
      d.setDate(now.getDate() - i);
      buckets.push({
        key: dayKey(d),
        label: d.toLocaleDateString(undefined, { month: "short", day: "numeric" }),
        aria: dayKey(d),
        cost: 0,
        total: 0,
      });
    }
  }
  const byKey: Record<string, UsageBucket> = {};
  for (const bucket of buckets) {
    byKey[bucket.key] = bucket;
  }
  for (const item of found) {
    const ts = itemTimeMs(item);
    if (!ts) {
      continue;
    }
    const d = new Date(ts);
    const key = period === "year" ? monthKey(d) : dayKey(d);
    const bucket = byKey[key];
    if (bucket) {
      bucket.cost += typeof item.costUsd === "number" ? item.costUsd : 0;
    }
  }
  let running = 0;
  for (const bucket of buckets) {
    running += bucket.cost;
    bucket.total = running;
  }
  return buckets;
}

function inferSkillName(text: string, fileName: string, relativePath: string): string {
  const named = text.match(/^name:\s*["']?(.+?)["']?\s*$/m)?.[1]?.trim();
  if (named) {
    return named;
  }
  const withoutExtension = fileName.replace(/\.md$/i, "").trim();
  if (withoutExtension && !/^skill$/i.test(withoutExtension)) {
    return withoutExtension;
  }
  const parts = relativePath.split("/").filter((part) => part.length > 0);
  if (parts.length >= 2) {
    return parts[parts.length - 2];
  }
  return "skill";
}

function firstLine(value: string): string {
  return (value || "").split("\n")[0] ?? "";
}

function collectProjects(snapshot: ReturnType<AppModel["state"]>): Array<{
  cwd: string;
  name: string;
  branch: string;
  exists: boolean;
  sessions: number;
}> {
  const rows: Record<
    string,
    { cwd: string; name: string; branch: string; exists: boolean; sessions: number }
  > = {};
  const add = (project: ProjectRow) => {
    if (!project.cwd) {
      return;
    }
    const count = Math.max(
      project.sessions?.length ?? 0,
      snapshot.sessions.filter((session) => session.cwd === project.cwd).length,
    );
    const existing = rows[project.cwd];
    rows[project.cwd] = {
      cwd: project.cwd,
      name: project.name || baseName(project.cwd) || project.cwd,
      branch: project.branch || existing?.branch || "",
      exists: project.exists !== false,
      sessions: Math.max(existing?.sessions ?? 0, count),
    };
  };
  for (const project of snapshot.projects) {
    add(project);
  }
  for (const project of snapshot.projectCatalog) {
    add(project);
  }
  for (const dir of snapshot.recentDirs) {
    if (!dir || rows[dir]) {
      continue;
    }
    rows[dir] = {
      cwd: dir,
      name: baseName(dir) || dir,
      branch: "",
      exists: true,
      sessions: snapshot.sessions.filter((session) => session.cwd === dir).length,
    };
  }
  return Object.values(rows);
}

export function SettingsDialog(props: { model: AppModel }) {
  const model = props.model;
  const snapshot = () => model.state();
  const open = () => model.settingsOpen();
  const page = () => model.settingsPage();

  const info = signal<SettingsInfoRow | null>(null);
  const apiKey = signal("");
  const expandedProfile = signal<string | null>(null);
  const modelInput = signal("");
  const customModel = signal(false);
  const editor = signal("code");
  const maxCost = signal("");
  const localTick = signal(0);
  const themePreviewId = signal<string | null>(null);

  const progressScope = signal<"defaults" | "current">("defaults");
  const nextScope = signal<"defaults" | "current">("defaults");
  const notifyError = signal<string | null>(null);
  const showLimits = signal(false);
  const advBash = signal("");
  const advReqRetries = signal("4");
  const advStreamRetries = signal("5");
  const advIdle = signal("300000");
  const advBudget = signal("");
  const advUnbounded = signal(true);
  const advShellPolicy = signal("");
  const advError = signal<string | null>(null);

  const recordingId = signal<string | null>(null);
  const shortcutError = signal<string | null>(null);
  const recorderRef = signal<ViewRef | null>(null);

  const listDraft = signal<ModelListDraft | null>(null);
  const listFilter = signal("");
  const listAdd = signal("");
  const modelsAdvanced = signal<string | null>(null);
  const advProvider = signal("openai-responses");
  const advBase = signal("");
  const advKeyEnv = signal("");
  const advModel = signal("");
  const advReasoning = signal("");
  const advContext = signal("");
  const advMaxOut = signal("");
  const advReqTimeout = signal("");
  const advStreamTimeout = signal("");
  const advStreamIdle = signal("");
  const connReqRetries = signal("");
  const connStreamRetries = signal("");
  const advHeaders = signal("");
  const advRequestExtra = signal("");
  const advKey = signal("");
  const advRemoveKey = signal(false);
  const advMakeDefault = signal(false);
  const advConnError = signal<string | null>(null);

  const addingPick = signal(false);
  const addingPreset = signal<string | null>(null);
  const addName = signal("");
  const addProvider = signal("openai-chat");
  const addBase = signal("");
  const addModel = signal("");
  const addKeyEnv = signal("");
  const addKey = signal("");
  const addDefault = signal(true);
  const addError = signal<string | null>(null);

  const mcpItems = signal<McpServerRow[]>([]);
  const mcpLoading = signal(false);
  const mcpError = signal<string | null>(null);
  const mcpName = signal("");
  const mcpTarget = signal("");
  const mcpPairs = signal("");
  const mcpFormError = signal<string | null>(null);
  const mcpChecks = signal<Record<string, McpCheckState>>({});

  const usageItems = signal<UsageHistoryItemRow[]>([]);
  const usageLoading = signal(false);
  const usageError = signal<string | null>(null);
  const usageLoaded = signal(false);
  const usageService = signal("");
  const usagePeriod = signal<UsagePeriod>("week");
  const usageHover = signal<number | null>(null);

  const skillEditorOpen = signal(false);
  const skillEditingPath = signal<string | null>(null);
  const skillEditingName = signal<string | null>(null);
  const skillNameInput = signal("");
  const skillTextInput = signal("");
  const skillError = signal<string | null>(null);
  const skillImporting = signal(false);

  const trashItems = signal<TrashEntryRow[]>([]);
  const trashLoading = signal(false);
  const trashError = signal<string | null>(null);

  let editorLoaded = false;
  let settingsKey = "";
  let scopeSession: string | undefined;

  const setAdvancedFields = (row: SettingsInfoRow | null) => {
    advBash.set(row?.bashTimeoutS == null ? "" : String(row.bashTimeoutS));
    advReqRetries.set(row?.requestMaxRetries == null ? "4" : String(row.requestMaxRetries));
    advStreamRetries.set(row?.streamMaxRetries == null ? "5" : String(row.streamMaxRetries));
    advIdle.set(row?.streamIdleTimeoutMs == null ? "300000" : String(row.streamIdleTimeoutMs));
    advBudget.set(row?.retryBudgetS == null ? "" : String(row.retryBudgetS));
    advUnbounded.set(row?.unboundedConnectionRetries ?? true);
    if (row?.shellEnvironmentPolicy == null) {
      advShellPolicy.set("");
    } else {
      try {
        advShellPolicy.set(JSON.stringify(row.shellEnvironmentPolicy, null, 2));
      } catch {
        advShellPolicy.set("");
      }
    }
  };

  const reloadSettings = () => {
    if (!model.client.getSettings) {
      info.set(null);
      setAdvancedFields(null);
      return;
    }
    const raw = model.client.getSettings();
    const parsed = parseJson<SettingsInfoRow | null>(raw, null);
    info.set(parsed && parsed.ok ? parsed : null);
    if (parsed && parsed.ok) {
      maxCost.set(parsed.maxCostUsd === null ? "" : String(parsed.maxCostUsd));
      setAdvancedFields(parsed);
    } else {
      setAdvancedFields(null);
    }
  };

  const loadTrash = () => {
    if (!model.client.listTrash) {
      trashError.set("Trash management is not available in this host build.");
      return;
    }
    trashLoading.set(true);
    trashError.set(null);
    const raw = model.client.listTrash();
    const parsed = parseJson<TrashListResult | null>(raw, null);
    trashLoading.set(false);
    if (!parsed || !parsed.ok) {
      trashItems.set([]);
      trashError.set(parsed?.error ?? "Could not read the trash.");
      return;
    }
    trashItems.set(parsed.items ?? []);
  };

  const loadMcp = () => {
    if (!model.client.getMcpServers) {
      mcpItems.set([]);
      mcpError.set("MCP servers are not available in this host build.");
      mcpLoading.set(false);
      return;
    }
    mcpLoading.set(true);
    mcpError.set(null);
    const raw = model.client.getMcpServers();
    const parsed = parseJson<McpListResult | null>(raw, null);
    mcpLoading.set(false);
    if (!parsed || parsed.ok === false || !Array.isArray(parsed.items)) {
      mcpItems.set([]);
      mcpError.set(parsed?.error ?? "Could not read MCP servers.");
      return;
    }
    mcpItems.set(parsed.items);
  };

  const loadUsage = () => {
    if (!model.client.usageHistory) {
      usageItems.set([]);
      usageError.set("Usage history is not available in this host build.");
      usageLoading.set(false);
      usageLoaded.set(true);
      return;
    }
    usageLoading.set(true);
    usageError.set(null);
    const raw = model.client.usageHistory();
    const parsed = parseJson<UsageHistoryResult | null>(raw, null);
    usageLoading.set(false);
    usageLoaded.set(true);
    if (!parsed || parsed.ok === false || !Array.isArray(parsed.items)) {
      usageItems.set([]);
      usageError.set(parsed?.error ?? "Could not read usage history.");
      return;
    }
    usageItems.set(parsed.items);
  };

  effect(() => {
    if (!open()) {
      settingsKey = "";
      expandedProfile.set(null);
      apiKey.set("");
      modelInput.set("");
      modelsAdvanced.set(null);
      addingPick.set(false);
      addingPreset.set(null);
      recordingId.set(null);
      shortcutError.set(null);
      skillEditorOpen.set(false);
      skillEditingPath.set(null);
      skillEditingName.set(null);
      skillNameInput.set("");
      skillTextInput.set("");
      skillError.set(null);
      skillImporting.set(false);
      mcpFormError.set(null);
      if (themePreviewId() !== null) {
        Theme.selectTheme(normalizeThemeId(model.appearance().themeId));
        themePreviewId.set(null);
      }
      if (model.shortcutRecording()) {
        model.shortcutRecording.set(false);
      }
      return;
    }
    if (!editorLoaded) {
      editorLoaded = true;
      Promise.resolve(Storage.getItem("dotcode.editor"))
        .then((raw) => {
          if (raw) {
            editor.set(raw);
          }
        })
        .catch(() => {});
    }
    const key = `${String(page())}:${props.model.activeId() ?? ""}:${localTick()}`;
    if (key === settingsKey) {
      return;
    }
    settingsKey = key;
    reloadSettings();
    if (page() === "trash") {
      loadTrash();
    }
    if (page() === "usage") {
      loadUsage();
    }
    if (page() === "mcp") {
      loadMcp();
    }
    if (page() === "skills") {
      skillImporting.set(false);
    }
    if (page() === "models") {
      const current = snapshot();
      const conn =
        current.models.connection ||
        current.connection ||
        current.profiles.find((profile) => profile.default)?.name ||
        current.profiles[0]?.name;
      if (conn && !current.models.loading) {
        model.client.loadModels(conn);
      }
      if (expandedProfile() === null) {
        const target =
          current.profiles.find((profile) => profile.default && !profile.credentialReady) ??
          current.profiles.find((profile) => !profile.credentialReady) ??
          current.profiles.find((profile) => profile.default) ??
          current.profiles[0];
        if (target) {
          expandedProfile.set(target.name);
          apiKey.set("");
          customModel.set(false);
          modelInput.set(target.model || target.defaultModel || "");
        }
      }
    }
  });

  let lastRemoteSettings = "";
  effect(() => {
    const remote = model.settingsInfo();
    if (!remote?.ok) {
      return;
    }
    const raw = JSON.stringify(remote);
    if (raw === lastRemoteSettings) {
      return;
    }
    lastRemoteSettings = raw;
    info.set(remote);
    maxCost.set(remote.maxCostUsd === null ? "" : String(remote.maxCostUsd));
    setAdvancedFields(remote);
  });

  effect(() => {
    const isOpen = open();
    const sid = model.activeId();
    if (!isOpen) {
      scopeSession = undefined;
      return;
    }
    const scopeKey = sid ?? "";
    if (scopeSession === scopeKey) {
      return;
    }
    scopeSession = scopeKey;
    progressScope.set(sid ? "current" : "defaults");
    nextScope.set(sid ? "current" : "defaults");
  });

  effect(() => {
    const recording = model.shortcutRecording();
    if (!recording && recordingId() !== null) {
      recordingId.set(null);
    }
  });

  effect(() => {
    if (recordingId() === null) {
      return;
    }
    const node = recorderRef();
    if (!node) {
      return;
    }
    const timer = setTimeout(() => node.focus(), 0);
    return () => clearTimeout(timer);
  });

  const showResult = (raw: string, fallback: string, success?: string) => {
    const result = parseActionResult(raw);
    if (!result.ok) {
      model.toast(result.error ?? fallback, undefined, "danger");
      return false;
    }
    model.refresh();
    localTick.update((value) => value + 1);
    if (success) {
      model.toast(success);
    } else if (result.message) {
      model.toast(result.message);
    }
    return true;
  };

  const copy = (value: string, message: string) => {
    Promise.resolve(Clipboard.writeText(value))
      .then((result) => {
        if (result === "failed") {
          model.toast("Could not copy to the clipboard.", undefined, "danger");
        } else {
          model.toast(message);
        }
      })
      .catch(() => model.toast("Could not copy to the clipboard.", undefined, "danger"));
  };

  const setPage = (next: SettingsPageId) => {
    if (recordingId() !== null) {
      recordingId.set(null);
      model.shortcutRecording.set(false);
    }
    shortcutError.set(null);
    if (themePreviewId() !== null) {
      Theme.selectTheme(normalizeThemeId(model.appearance().themeId));
      themePreviewId.set(null);
    }
    model.settingsPage.set(next);
  };

  const close = () => {
    if (recordingId() !== null) {
      recordingId.set(null);
      model.shortcutRecording.set(false);
    }
    if (themePreviewId() !== null) {
      Theme.selectTheme(normalizeThemeId(model.appearance().themeId));
      themePreviewId.set(null);
    }
    model.settingsOpen.set(false);
  };

  const changeApprovalPolicy = (value: string) => {
    showResult(
      model.client.setApprovalPolicy(value),
      "Could not change the approval policy.",
    );
    reloadSettings();
  };

  const changeProgressUpdates = (checked: boolean) => {
    model.setProgressUpdatesScoped(checked, progressScope());
    if (!checked) {
      model.toast("Progress updates disabled.");
    }
    reloadSettings();
  };

  const changeNextQuestion = (checked: boolean) => {
    const scope = nextScope();
    if (!checked) {
      model.setNextQuestion(false, scope);
      return;
    }
    model.confirm({
      title: "Enable next-question suggestions?",
      body:
        "This may increase your costs. Each suggestion sends recent conversation text to this conversation's model in a separate request, not included in its cost counter. Cancelling cannot undo tokens already billed. Suggestions never send themselves.",
      confirmLabel: "Enable suggestions",
      onConfirm: () => model.setNextQuestion(true, scope),
    });
  };

  const changeNotify = (enabled: boolean) => {
    notifyError.set(null);
    model
      .setNotify(enabled)
      .then((ok) => {
        if (!ok) {
          notifyError.set(
            "Notifications are blocked or unavailable. Allow notifications and try again.",
          );
        }
      })
      .catch((error) => {
        notifyError.set(error instanceof Error ? error.message : "Notifications are unavailable.");
      });
  };

  const changeScope = (target: "progress" | "next", value: string) => {
    if (value !== "defaults" && value !== "current") {
      return;
    }
    if (target === "progress") {
      progressScope.set(value);
    } else {
      nextScope.set(value);
    }
  };

  const saveMaxCost = () => {
    const raw = maxCost().trim();
    let value: number | null = null;
    if (raw.length > 0) {
      const parsed = Number(raw);
      if (!Number.isFinite(parsed) || parsed < 0) {
        model.toast(
          "Enter a non-negative dollar amount, or leave empty for no limit.",
          undefined,
          "danger",
        );
        return;
      }
      value = parsed;
    }
    if (!model.client.setMaxCostUsd) {
      model.toast("This setting is not available in this host build.", undefined, "danger");
      return;
    }
    showResult(
      model.client.setMaxCostUsd(value),
      "Could not save the cost limit.",
      value === null ? "Cost limit cleared." : `Cost limit set to $${value.toFixed(2)}.`,
    );
    reloadSettings();
  };

  const selectEditor = (value: string) => {
    editor.set(value);
    Promise.resolve(Storage.setItem("dotcode.editor", value)).catch(() => {});
    model.toast(`Open files with ${value}`);
  };

  const changeAppearance = (patch: Partial<{
    themeId: ThemeId;
    scheme: "light" | "dark" | "system";
    font: "system" | "serif" | "mono";
    size: number;
    density: "comfortable" | "compact";
    language: "en" | "zh";
  }>) => {
    const next = { ...model.appearance(), ...patch };
    model.setAppearance({ ...next, themeId: normalizeThemeId(next.themeId) });
  };

  const saveAdvancedSettings = () => {
    const errors: string[] = [];
    const parseNumber = (
      raw: string,
      label: string,
      min: number,
      max: number,
    ): number | null => {
      const text = raw.trim();
      if (!text) {
        return null;
      }
      const value = Number(text);
      if (!Number.isFinite(value) || !Number.isInteger(value) || value < min || value > max) {
        errors.push(`${label} must be a whole number from ${min} to ${max}.`);
        return null;
      }
      return value;
    };
    const bashTimeoutS = parseNumber(advBash(), "Bash timeout", 1, 86_400);
    const requestMaxRetries = parseNumber(advReqRetries(), "Request max retries", 0, 100);
    const streamMaxRetries = parseNumber(advStreamRetries(), "Stream max retries", 0, 100);
    const streamIdleTimeoutMs = parseNumber(advIdle(), "Stream idle timeout ms", 1, 3_600_000);
    const retryBudgetS = parseNumber(advBudget(), "Retry budget", 0, 86_400);
    let shellEnvironmentPolicy: unknown = null;
    const policyText = advShellPolicy().trim();
    if (policyText.length > 0) {
      try {
        const parsed = JSON.parse(policyText) as unknown;
        if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
          errors.push("Shell environment policy must be a JSON object.");
        } else {
          shellEnvironmentPolicy = parsed;
        }
      } catch {
        errors.push("Shell environment policy must be valid JSON.");
      }
    }
    if (errors.length > 0) {
      advError.set(errors[0]);
      model.toast(errors[0], undefined, "danger");
      return;
    }
    advError.set(null);
    const payload = {
      bashTimeoutS,
      requestMaxRetries,
      streamMaxRetries,
      streamIdleTimeoutMs,
      retryBudgetS,
      unboundedConnectionRetries: advUnbounded(),
      shellEnvironmentPolicy,
    };
    model.confirm({
      title: "Save commands and network settings?",
      body: "New conversations use these settings. Running conversations keep the ones they started with.",
      confirmLabel: "Save",
      onConfirm: () => {
        if (!model.client.setAdvanced) {
          advError.set("Advanced settings are not available in this host build.");
          model.toast("Advanced settings are not available in this host build.", undefined, "danger");
          return;
        }
        const raw = model.client.setAdvanced(JSON.stringify(payload));
        const result = parseActionResult(raw);
        if (!result.ok) {
          advError.set(result.error ?? "Could not save commands and network settings.");
          model.toast(
            result.error ?? "Could not save commands and network settings.",
            undefined,
            "danger",
          );
          return;
        }
        model.toast(result.message ?? "Saved for new conversations.");
        model.refresh();
        reloadSettings();
      },
    });
  };

  const validateKeyCombo = (combo: string | null): string | null => {
    if (!combo) {
      return SHORTCUT_ERROR;
    }
    if (isReservedShortcut(combo)) {
      return SHORTCUT_ERROR;
    }
    const parts = combo.split("+");
    const modifiers = parts.slice(0, -1);
    if (!modifiers.some((mod) => mod === "mod" || mod === "alt" || mod === "ctrl")) {
      return SHORTCUT_ERROR;
    }
    return null;
  };

  const conflictsWithShortcut = (combo: string, actionId: string): boolean =>
    SHORTCUT_ACTIONS.some(
      (action) => action.id !== actionId && model.shortcut(action.id) === combo,
    );

  const startShortcutRecording = (actionId: string) => {
    shortcutError.set(null);
    model.shortcutRecording.set(true);
    recordingId.set(actionId);
  };

  const stopShortcutRecording = (clearError: boolean) => {
    recordingId.set(null);
    if (model.shortcutRecording()) {
      model.shortcutRecording.set(false);
    }
    if (clearError) {
      shortcutError.set(null);
    }
  };

  const handleShortcutKey = (actionId: string, event: KeyEvent) => {
    if (event.key === "Escape") {
      stopShortcutRecording(true);
      return;
    }
    if (event.repeat || event.isComposing) {
      return;
    }
    if (
      ["Meta", "Control", "Alt", "Shift", "MetaLeft", "MetaRight", "ControlLeft", "ControlRight", "AltLeft", "AltRight", "ShiftLeft", "ShiftRight"].includes(
        event.key,
      )
    ) {
      return;
    }
    const combo = normalizeKeyCombo(event.key, event.code, {
      mod: event.modifiers.platform || event.modifiers.control,
      alt: event.modifiers.alt,
      shift: event.modifiers.shift,
      ctrl: event.modifiers.control,
    });
    commitShortcutCombo(actionId, combo);
  };

  const commitShortcutCombo = (actionId: string, combo: string | null) => {
    const error = validateKeyCombo(combo);
    if (error || !combo || conflictsWithShortcut(combo, actionId)) {
      recordingId.set(null);
      model.shortcutRecording.set(false);
      shortcutError.set(error ?? SHORTCUT_ERROR);
      model.toast(error ?? SHORTCUT_ERROR, undefined, "danger");
      return;
    }
    model.setShortcut(actionId, combo);
    recordingId.set(null);
    model.shortcutRecording.set(false);
    shortcutError.set(null);
  };

  effect(() => {
    const actionId = recordingId();
    if (!actionId || !model.shortcutRecording()) {
      return;
    }
    const bindings: (() => void)[] = [];
    const bind = (combo: string, handler: () => void) => {
      if (combo.includes("mod+") && combo.split("+").filter((part) => part === "mod").length > 1) {
        return;
      }
      try {
        bindings.push(keymap.bind(combo, handler, { when: "always", overFocused: true }));
      } catch {
        // Reserved or unavailable platform shortcut.
      }
    };
    bind("escape", () => stopShortcutRecording(true));
    const prefixes = [
      "mod",
      "mod+shift",
      "mod+alt",
      "mod+alt+shift",
      "alt",
      "alt+shift",
      "ctrl",
      "ctrl+shift",
      "ctrl+alt",
      "ctrl+alt+shift",
    ];
    const keys = [
      ..."abcdefghijklmnopqrstuvwxyz0123456789".split(""),
      "comma",
      "period",
      "slash",
      "minus",
      "equal",
      "space",
      "home",
      "end",
      "pageup",
      "pagedown",
      ...Array.from({ length: 12 }, (_, index) => `f${index + 1}`),
    ];
    const seen: Record<string, true> = {};
    for (const prefix of prefixes) {
      for (const key of keys) {
        const combo = `${prefix}+${key}`;
        if (seen[combo] || isReservedShortcut(combo)) {
          continue;
        }
        seen[combo] = true;
        bind(combo, () => commitShortcutCombo(actionId, combo));
      }
    }
    cleanup(() => {
      for (const unbind of bindings) {
        unbind();
      }
    });
  });

  const resetShortcuts = () => {
    model.confirm({
      title: "Restore default shortcuts?",
      body: "Every shortcut returns to its default keys. Your recorded overrides are cleared.",
      confirmLabel: "Restore defaults",
      onConfirm: () => {
        model.resetShortcuts();
        model.toast("Default shortcuts restored.");
      },
    });
  };

  const saveKey = (profile: ProfileInfo) => {
    const key = apiKey().trim();
    if (!key) {
      model.toast("Paste an API key first.", undefined, "danger");
      return;
    }
    if (profile.oauth) {
      model.toast(
        "This connection uses OAuth; sign in instead of saving an API key.",
        undefined,
        "danger",
      );
      return;
    }
    if (
      showResult(
        model.client.saveApiKey(profile.name, key),
        "Could not save the API key.",
        `API key saved for ${profile.label}.`,
      )
    ) {
      apiKey.set("");
      model.client.loadModels(profile.name);
    }
  };

  const removeKey = (profile: ProfileInfo) => {
    if (!model.client.saveConnection) {
      model.toast("Removing a saved key is not available in this host build.", undefined, "danger");
      return;
    }
    const raw = model.client.saveConnection(
      profile.name,
      JSON.stringify(profileConfig(profile)),
      null,
      true,
      false,
    );
    if (showResult(raw, "Could not remove the saved API key.", "API key removed.")) {
      model.client.loadModels(profile.name);
    }
  };

  const signIn = (profile: ProfileInfo) => {
    if (!model.client.startOauth(false)) {
      model.toast(snapshot().oauth.error ?? "Could not start sign-in.", undefined, "danger");
      return;
    }
    model.refresh();
  };

  const signOut = (profile: ProfileInfo) => {
    showResult(
      model.client.signOut(profile.name),
      "Could not sign out.",
      `Signed out of ${profile.label}.`,
    );
  };

  const makeDefault = (profile: ProfileInfo) => {
    showResult(
      model.client.setDefaultConnection(profile.name),
      "Could not make this connection the default.",
      `${profile.label} is now the default connection.`,
    );
    reloadSettings();
  };

  const setDefaultModel = (profile: ProfileInfo, modelId: string) => {
    const id = modelId.trim();
    if (!id) {
      model.toast("Enter a model ID first.", undefined, "danger");
      return;
    }
    const ok = showResult(
      model.client.setDefaultModel(profile.name, id),
      "Could not set the default model.",
      `Default model set to ${id} for ${profile.label}.`,
    );
    if (ok && snapshot().activeId && snapshot().connection === profile.name) {
      showResult(
        model.client.selectModel(profile.name, id),
        "Could not change this conversation's model.",
        `This conversation now uses ${id}.`,
      );
    }
  };

  const useModelNow = (profile: ProfileInfo, modelId: string) => {
    showResult(
      model.client.selectModel(profile.name, modelId),
      "Could not change this conversation's model.",
      `This conversation now uses ${modelId}.`,
    );
  };

  const saveProfilePatch = (
    profile: ProfileInfo,
    patch: Record<string, unknown>,
    success: string,
  ) => {
    if (!model.client.saveConnection) {
      model.toast("Saving connections is not available in this host build.", undefined, "danger");
      return false;
    }
    const config = { ...profileConfig(profile), ...patch };
    const raw = model.client.saveConnection(
      profile.name,
      JSON.stringify(config),
      null,
      false,
      false,
    );
    return showResult(raw, "Could not save this connection.", success);
  };

  const checkConnection = (profile: ProfileInfo) => {
    model.client.loadModels(profile.name);
    model.refresh();
  };

  const deleteConnection = (profile: ProfileInfo) => {
    model.confirm({
      title: "Delete connection?",
      body: "Only this saved connection is removed. Existing conversations and saved keys are kept.",
      confirmLabel: "Delete connection",
      danger: true,
      onConfirm: () => {
        if (!model.client.deleteConnection) {
          model.toast("Deleting connections is not available in this host build.", undefined, "danger");
          return;
        }
        if (
          showResult(
            model.client.deleteConnection(profile.name, true),
            "Could not delete this connection.",
          )
        ) {
          if (expandedProfile() === profile.name) {
            expandedProfile.set(null);
          }
          if (modelsAdvanced() === profile.name) {
            modelsAdvanced.set(null);
          }
          reloadSettings();
        }
      },
    });
  };

  const modelListState = (profile: ProfileInfo): ModelListDraft => {
    const existing = listDraft();
    if (existing && existing.profile === profile.name) {
      return existing;
    }
    const checked: Record<string, boolean> = {};
    for (const name of profile.models ?? []) {
      checked[name] = true;
    }
    return { profile: profile.name, checked, added: [] };
  };

  const updateModelListState = (
    profile: ProfileInfo,
    update: (draft: ModelListDraft) => ModelListDraft,
  ) => {
    const current = modelListState(profile);
    const next = update({
      profile: current.profile,
      checked: { ...current.checked },
      added: [...current.added],
    });
    listDraft.set(next);
  };

  const modelListCandidates = (profile: ProfileInfo): string[] => {
    const draft = modelListState(profile);
    const names = [
      profile.model,
      ...(profile.models ?? []),
      ...(snapshot().models.connection === profile.name
        ? snapshot().models.models.map((entry) => entry.id)
        : []),
      ...draft.added,
    ].filter((name) => name.length > 0);
    return Array.from(new Set(names));
  };

  const modelListSelection = (profile: ProfileInfo): string[] => {
    const draft = modelListState(profile);
    return modelListCandidates(profile).filter(
      (name) => name === profile.model || draft.checked[name] === true,
    );
  };

  const modelListReason = (profile: ProfileInfo): string | null => {
    const names = modelListSelection(profile);
    if (names.length === 0) {
      return "Tick the models to offer — up to 1000.";
    }
    if (names.length > 1000) {
      return `At most 1000 models; ${names.length} are ticked.`;
    }
    if (names.some((name) => name.length > 1000)) {
      return "Each model ID is at most 1000 characters.";
    }
    if (JSON.stringify(names).length > 100000) {
      return "The list is too large to save.";
    }
    return null;
  };

  const saveModelList = (profile: ProfileInfo) => {
    if (!model.client.setConnectionModels) {
      model.toast("Saving a model list is not available in this host build.", undefined, "danger");
      return;
    }
    const names = modelListSelection(profile);
    if (
      showResult(
        model.client.setConnectionModels(profile.name, names),
        "Could not save the model list.",
        "Model list saved.",
      )
    ) {
      listDraft.set(null);
      listFilter.set("");
      listAdd.set("");
      reloadSettings();
    }
  };

  const useServiceList = (profile: ProfileInfo) => {
    if (!model.client.setConnectionModels) {
      model.toast("Saving a model list is not available in this host build.", undefined, "danger");
      return;
    }
    if (
      showResult(
        model.client.setConnectionModels(profile.name, []),
        "Could not clear the saved model list.",
        "Saved list removed; pickers ask the service again.",
      )
    ) {
      listDraft.set(null);
      listFilter.set("");
      listAdd.set("");
      reloadSettings();
    }
  };

  const addModelToList = (profile: ProfileInfo) => {
    const name = listAdd().trim();
    if (!name) {
      return;
    }
    updateModelListState(profile, (draft) => {
      if (!draft.added.includes(name)) {
        draft.added.push(name);
      }
      draft.checked[name] = true;
      return draft;
    });
    listAdd.set("");
  };

  const openModelList = (profile: ProfileInfo) => {
    listDraft.set(null);
    listFilter.set("");
    listAdd.set("");
  };

  const openAdvanced = (profile: ProfileInfo) => {
    advProvider.set(profile.provider || "openai-responses");
    advBase.set(profile.apiBase || "");
    advKeyEnv.set(profile.apiKeyEnv ?? "");
    advModel.set(profile.model || "");
    advReasoning.set(profile.reasoningEffort ?? "");
    advContext.set(profile.contextWindow == null ? "" : String(profile.contextWindow));
    advMaxOut.set(profile.maxOutputTokens == null ? "" : String(profile.maxOutputTokens));
    advReqTimeout.set(profile.requestTimeoutS == null ? "" : String(profile.requestTimeoutS));
    advStreamTimeout.set(profile.streamTimeoutS == null ? "" : String(profile.streamTimeoutS));
    advStreamIdle.set(
      profile.streamIdleTimeoutMs == null ? "" : String(profile.streamIdleTimeoutMs),
    );
    connReqRetries.set(
      profile.requestMaxRetries == null ? "" : String(profile.requestMaxRetries),
    );
    connStreamRetries.set(
      profile.streamMaxRetries == null ? "" : String(profile.streamMaxRetries),
    );
    let headersText = "";
    if (profile.headers && Object.keys(profile.headers).length > 0) {
      try {
        headersText = JSON.stringify(profile.headers, null, 2);
      } catch {
        headersText = "";
      }
    }
    advHeaders.set(headersText);
    let extraText = "";
    if (profile.requestExtra !== null && profile.requestExtra !== undefined) {
      try {
        extraText = JSON.stringify(profile.requestExtra, null, 2);
      } catch {
        extraText = "";
      }
    }
    advRequestExtra.set(extraText);
    advKey.set("");
    advRemoveKey.set(false);
    advMakeDefault.set(false);
    advConnError.set(null);
    modelsAdvanced.set(profile.name);
  };

  const saveAdvancedConnection = (profile: ProfileInfo) => {
    const errors: string[] = [];
    const parseOptional = (
      raw: string,
      label: string,
      min: number,
      max: number,
    ): number | null => {
      const text = raw.trim();
      if (!text) {
        return null;
      }
      const value = Number(text);
      if (!Number.isFinite(value) || !Number.isInteger(value) || value < min || value > max) {
        errors.push(`${label} must be a whole number from ${min} to ${max}.`);
        return null;
      }
      return value;
    };
    const base = advBase().trim();
    const modelId = advModel().trim();
    const env = advKeyEnv().trim();
    const key = advKey().trim();
    if (!base || !/^https?:\/\/\S+$/i.test(base)) {
      errors.push("Base URL must be a valid http:// or https:// URL.");
    }
    if (!modelId) {
      errors.push("A model ID is required.");
    }
    if (key && advRemoveKey()) {
      errors.push("Cannot save and remove an API key at the same time.");
    }
    if ((key || env) && env && !/^[A-Z_][A-Z0-9_]{0,100}$/.test(env)) {
      errors.push("Use an uppercase key variable, such as CUSTOM_API_KEY.");
    }
    let headers: Record<string, string> = {};
    const headersText = advHeaders().trim();
    if (headersText.length > 0) {
      try {
        const parsed = JSON.parse(headersText) as unknown;
        if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
          errors.push("Headers must be a JSON object of strings.");
        } else {
          for (const [header, value] of Object.entries(parsed as Record<string, unknown>)) {
            if (typeof value !== "string") {
              errors.push("Headers must be a JSON object of strings.");
              break;
            }
            headers[header] = value;
          }
        }
      } catch {
        errors.push("Headers must be valid JSON.");
      }
    }
    let requestExtra: unknown = null;
    const extraText = advRequestExtra().trim();
    if (extraText.length > 0) {
      try {
        const parsed = JSON.parse(extraText) as unknown;
        if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
          errors.push("Request extra must be a JSON object.");
        } else {
          requestExtra = parsed;
        }
      } catch {
        errors.push("Request extra must be valid JSON.");
      }
    }
    const config = {
      provider: advProvider(),
      apiBase: base,
      model: modelId,
      apiKeyEnv: env || null,
      reasoningEffort: advReasoning().trim() || null,
      maxOutputTokens: parseOptional(advMaxOut(), "Max output tokens", 0, 10_000_000),
      requestTimeoutS: parseOptional(advReqTimeout(), "Request timeout", 0, 86_400),
      streamTimeoutS: parseOptional(advStreamTimeout(), "Stream timeout", 0, 86_400),
      streamIdleTimeoutMs: parseOptional(advStreamIdle(), "Stream idle timeout", 0, 3_600_000),
      contextWindow: parseOptional(advContext(), "Context window", 0, 100_000_000),
      requestMaxRetries: parseOptional(connReqRetries(), "Request max retries", 0, 100),
      streamMaxRetries: parseOptional(connStreamRetries(), "Stream max retries", 0, 100),
      headers,
      requestExtra,
      models: profile.models ?? [],
    };
    if (errors.length > 0) {
      advConnError.set(errors[0]);
      model.toast(errors[0], undefined, "danger");
      return;
    }
    if (!model.client.saveConnection) {
      model.toast("Saving connections is not available in this host build.", undefined, "danger");
      return;
    }
    const raw = model.client.saveConnection(
      profile.name,
      JSON.stringify(config),
      key || null,
      advRemoveKey(),
      advMakeDefault(),
    );
    if (showResult(raw, "Could not save this connection.")) {
      advConnError.set(null);
      advKey.set("");
      advRemoveKey.set(false);
      reloadSettings();
      modelsAdvanced.set(null);
      expandedProfile.set(profile.name);
      if (key) {
        model.client.loadModels(profile.name);
      }
    } else {
      const result = parseActionResult(raw);
      if (!result.ok) {
        advConnError.set(result.error ?? "Could not save this connection.");
      }
    }
  };

  const tileHint = (preset: ConnPreset): string => {
    if (preset.id === "chatgpt") {
      return "ChatGPT sign-in, no key";
    }
    if (preset.id === "custom") {
      return "Any compatible endpoint";
    }
    if (preset.id === "ollama" || preset.id === "lmstudio") {
      return "Runs on this computer";
    }
    return preset.hint;
  };

  const beginAddConnection = (preset: ConnPreset) => {
    addingPick.set(false);
    addingPreset.set(preset.id);
    addName.set(preset.name);
    addProvider.set(preset.provider || "openai-chat");
    addBase.set(preset.apiBase);
    addModel.set(preset.model);
    addKeyEnv.set(preset.apiKeyEnv);
    addKey.set("");
    addDefault.set(true);
    addError.set(null);
  };

  const submitAddConnection = () => {
    const name = addName().trim();
    const base = addBase().trim();
    const modelId = addModel().trim();
    const env = addKeyEnv().trim();
    const key = addKey().trim();
    if (!name) {
      addError.set("Connection name is required.");
      model.toast("Connection name is required.", undefined, "danger");
      return;
    }
    if (!/^[A-Za-z0-9_-]+$/.test(name)) {
      addError.set("Connection name may contain only letters, digits, '-' and '_'.");
      model.toast("Connection name may contain only letters, digits, '-' and '_'.", undefined, "danger");
      return;
    }
    if (!base || !/^https?:\/\/\S+$/i.test(base)) {
      addError.set("Base URL must be a valid http:// or https:// URL.");
      model.toast("Base URL must be a valid http:// or https:// URL.", undefined, "danger");
      return;
    }
    if (!modelId) {
      addError.set("A model ID is required.");
      model.toast("A model ID is required.", undefined, "danger");
      return;
    }
    if (key && env && !/^[A-Z_][A-Z0-9_]{0,100}$/.test(env)) {
      addError.set("Use an uppercase key variable, such as CUSTOM_API_KEY.");
      model.toast("Use an uppercase key variable, such as CUSTOM_API_KEY.", undefined, "danger");
      return;
    }
    if (!model.client.saveConnection) {
      addError.set("Saving connections is not available in this host build.");
      model.toast("Saving connections is not available in this host build.", undefined, "danger");
      return;
    }
    const existing = snapshot().profiles.find((profile) => profile.name === name);
    const config = {
      ...(existing ? profileConfig(existing) : { models: [], headers: {}, requestExtra: null }),
      provider: addProvider(),
      apiBase: base,
      model: modelId,
      apiKeyEnv: env || null,
    };
    const raw = model.client.saveConnection(
      name,
      JSON.stringify(config),
      key || null,
      false,
      addDefault(),
    );
    if (showResult(raw, "Could not save this connection.", "Connection added.")) {
      addError.set(null);
      addingPreset.set(null);
      addingPick.set(false);
      expandedProfile.set(name);
      listDraft.set(null);
      listFilter.set("");
      listAdd.set("");
      reloadSettings();
      model.client.loadModels(name);
    } else {
      const result = parseActionResult(raw);
      if (!result.ok) {
        addError.set(result.error ?? "Could not save this connection.");
      }
    }
  };

  const restoreTrash = (item: TrashEntryRow) => {
    if (!model.client.restoreTrash) {
      model.toast("Restoring conversations is not available in this host build.", undefined, "danger");
      return;
    }
    if (
      showResult(
        model.client.restoreTrash(item.id),
        "Could not restore this conversation.",
        "Conversation restored.",
      )
    ) {
      loadTrash();
    }
  };

  const purgeTrash = (item: TrashEntryRow) => {
    model.confirm({
      title: "Delete this conversation permanently?",
      body: item.title || item.id,
      details: item.cwd || undefined,
      confirmLabel: "Delete permanently",
      danger: true,
      onConfirm: () => {
        if (!model.client.purgeTrash) {
          model.toast("Deleting from trash is not available in this host build.", undefined, "danger");
          return;
        }
        if (
          showResult(
            model.client.purgeTrash(item.id),
            "Could not delete this conversation.",
            "Deleted permanently.",
          )
        ) {
          loadTrash();
        }
      },
    });
  };

  const checkMcpServer = (server: McpServerRow) => {
    mcpChecks.set({
      ...mcpChecks(),
      [server.name]: { status: "asking", tools: [], error: null, message: null },
    });
    if (!model.client.checkMcpServer) {
      mcpChecks.set({
        ...mcpChecks(),
        [server.name]: {
          status: "error",
          tools: [],
          error: "Checking MCP servers is not available in this host build.",
          message: null,
        },
      });
      return;
    }
    const raw = model.client.checkMcpServer(server.name);
    const parsed = parseJson<McpCheckResult | null>(raw, null);
    if (!parsed || parsed.ok === false) {
      mcpChecks.set({
        ...mcpChecks(),
        [server.name]: {
          status: "error",
          tools: parsed?.tools ?? [],
          error: parsed?.error ?? "Could not reach this MCP server.",
          message: parsed?.message ?? null,
        },
      });
      return;
    }
    mcpChecks.set({
      ...mcpChecks(),
      [server.name]: {
        status: "ok",
        tools: parsed.tools ?? [],
        error: null,
        message: parsed.message ?? null,
      },
    });
  };

  const addMcpServer = (replace: boolean) => {
    const name = mcpName().trim();
    const target = mcpTarget().trim();
    const pairs = mcpPairs().trim();
    if (!name || !target) {
      mcpFormError.set("A server name and target are required.");
      model.toast("A server name and target are required.", undefined, "danger");
      return;
    }
    if (!model.client.addMcpServer) {
      mcpFormError.set("Adding MCP servers is not available in this host build.");
      model.toast("Adding MCP servers is not available in this host build.", undefined, "danger");
      return;
    }
    const raw = model.client.addMcpServer(name, target, pairs, replace);
    if (showResult(raw, "Could not add this MCP server.", `${name} added.`)) {
      mcpName.set("");
      mcpTarget.set("");
      mcpPairs.set("");
      mcpFormError.set(null);
      loadMcp();
    } else {
      const result = parseActionResult(raw);
      if (!result.ok) {
        mcpFormError.set(result.error ?? "Could not add this MCP server.");
      }
    }
  };

  const submitMcpServer = () => {
    const name = mcpName().trim();
    const target = mcpTarget().trim();
    if (!name || !target) {
      mcpFormError.set("A server name and target are required.");
      model.toast("A server name and target are required.", undefined, "danger");
      return;
    }
    const exists = mcpItems().some((server) => server.name === name);
    if (exists) {
      model.confirm({
        title: `Replace server ${name}?`,
        body: `There is a server named ${name} already. Replace it?`,
        confirmLabel: "Replace",
        danger: true,
        onConfirm: () => addMcpServer(true),
      });
      return;
    }
    addMcpServer(false);
  };

  const removeMcpServer = (server: McpServerRow) => {
    model.confirm({
      title: `Remove ${server.name}?`,
      body: `Remove MCP server ${server.name}? Its tools will no longer be offered.`,
      confirmLabel: "Remove",
      danger: true,
      onConfirm: () => {
        if (!model.client.removeMcpServer) {
          model.toast("Removing MCP servers is not available in this host build.", undefined, "danger");
          return;
        }
        if (
          showResult(
            model.client.removeMcpServer(server.name),
            "Could not remove this MCP server.",
            `${server.name} removed.`,
          )
        ) {
          const next = { ...mcpChecks() };
          delete next[server.name];
          mcpChecks.set(next);
          loadMcp();
        }
      },
    });
  };

  const openSkillEditor = (skill: SkillRow | null) => {
    skillEditorOpen.set(true);
    skillEditingPath.set(skill?.path ?? null);
    skillEditingName.set(skill?.name ?? null);
    skillNameInput.set(skill?.name ?? "");
    skillTextInput.set(skill?.content ?? "");
    skillError.set(null);
  };

  const closeSkillEditor = () => {
    skillEditorOpen.set(false);
    skillEditingPath.set(null);
    skillEditingName.set(null);
    skillNameInput.set("");
    skillTextInput.set("");
    skillError.set(null);
  };

  const validateSkillInput = (name: string, text: string): string | null => {
    if (!name) {
      return "A skill name is required.";
    }
    if (!/^[A-Za-z0-9-]+$/.test(name)) {
      return "Skill name may contain only letters, digits and dashes.";
    }
    if (text.length > MAX_SKILL_BYTES) {
      return "Skill files are limited to 1 MB.";
    }
    return null;
  };

  const saveSkillText = (name: string, text: string, replace: boolean, success: string) => {
    if (!model.client.saveSkill) {
      skillError.set("Saving skills is not available in this host build.");
      model.toast("Saving skills is not available in this host build.", undefined, "danger");
      return false;
    }
    const raw = model.client.saveSkill(name, text, replace);
    const result = parseActionResult(raw);
    if (!result.ok) {
      skillError.set(result.error ?? "Could not save this skill.");
      model.toast(result.error ?? "Could not save this skill.", undefined, "danger");
      return false;
    }
    model.refresh();
    localTick.update((value) => value + 1);
    reloadSettings();
    model.toast(success || result.message || "Skill saved.");
    return true;
  };

  const submitSkillEditor = () => {
    const name = skillNameInput().trim();
    const text = skillTextInput();
    const error = validateSkillInput(name, text);
    if (error) {
      skillError.set(error);
      model.toast(error, undefined, "danger");
      return;
    }
    const editing = skillEditingPath() !== null;
    const exists = snapshot().skills.some(
      (skill) => skill.scope !== "project" && skill.name === name,
    );
    if (exists && (!editing || skillEditingName() !== name)) {
      model.confirm({
        title: "Replace skill?",
        body: "New conversations can discover these instructions.",
        confirmLabel: "Replace",
        danger: true,
        onConfirm: () => {
          if (saveSkillText(name, text, true, "Skill saved.")) {
            closeSkillEditor();
          }
        },
      });
      return;
    }
    if (saveSkillText(name, text, editing || exists, "Skill saved.")) {
      closeSkillEditor();
    }
  };

  const removeSkill = (skill: SkillRow | null, fromEditor: boolean) => {
    const path = skill?.path ?? skillEditingPath();
    const name = skill?.name ?? skillEditingName() ?? skillNameInput().trim();
    if (!path) {
      skillError.set("Choose a saved skill to remove.");
      return;
    }
    model.confirm({
      title: "Remove skill?",
      body: name || path,
      confirmLabel: "Remove",
      danger: true,
      onConfirm: () => {
        if (!model.client.removeSkill) {
          skillError.set("Removing skills is not available in this host build.");
          model.toast("Removing skills is not available in this host build.", undefined, "danger");
          return;
        }
        const raw = model.client.removeSkill(path);
        const result = parseActionResult(raw);
        if (!result.ok) {
          skillError.set(result.error ?? "Could not remove this skill.");
          model.toast(result.error ?? "Could not remove this skill.", undefined, "danger");
          return;
        }
        model.refresh();
        localTick.update((value) => value + 1);
        reloadSettings();
        model.toast(result.message ?? "Skill removed.");
        if (fromEditor) {
          closeSkillEditor();
        }
      },
    });
  };

  const importSkill = () => {
    if (!model.client.saveSkill) {
      skillError.set("Saving skills is not available in this host build.");
      model.toast("Saving skills is not available in this host build.", undefined, "danger");
      return;
    }
    skillImporting.set(true);
    skillError.set(null);
    Promise.resolve(
      Picker.pickFiles({
        filters: [{ name: "Markdown", extensions: ["md"] }],
        maxSize: MAX_SKILL_BYTES,
      }),
    )
      .then(async (picked) => {
        const first = picked[0];
        if (!first) {
          return;
        }
        if (first.status === "tooLarge" || first.size > MAX_SKILL_BYTES) {
          skillError.set("Skill files are limited to 1 MB.");
          model.toast("Skill files are limited to 1 MB.", undefined, "danger");
          return;
        }
        if (!first.file) {
          skillError.set("Could not read that file.");
          model.toast("Could not read that file.", undefined, "danger");
          return;
        }
        const text = await first.file.text();
        if (text.length > MAX_SKILL_BYTES) {
          skillError.set("Skill files are limited to 1 MB.");
          model.toast("Skill files are limited to 1 MB.", undefined, "danger");
          return;
        }
        const name = inferSkillName(text, first.name, first.relativePath);
        const error = validateSkillInput(name, text);
        if (error) {
          skillError.set(error);
          model.toast(error, undefined, "danger");
          return;
        }
        const raw = model.client.saveSkill
          ? model.client.saveSkill(name, text, false)
          : "";
        const result = parseActionResult(raw);
        if (result.ok) {
          model.refresh();
          localTick.update((value) => value + 1);
          reloadSettings();
          model.toast("Skill imported.");
          return;
        }
        const message = result.error ?? "Could not import this skill.";
        if (/exists|already/i.test(message)) {
          model.confirm({
            title: "Replace skill?",
            body: "New conversations can discover these instructions.",
            confirmLabel: "Replace",
            danger: true,
            onConfirm: () => saveSkillText(name, text, true, "Skill saved."),
          });
        } else {
          skillError.set(message);
          model.toast(message, undefined, "danger");
        }
      })
      .catch((error) => {
        const message = error instanceof Error ? error.message : "Could not import this skill.";
        skillError.set(message);
        model.toast(message, undefined, "danger");
      })
      .finally(() => {
        skillImporting.set(false);
      });
  };

  const exportDiagnostics = () => {
    const result = parseActionResult(model.client.exportDiagnostics());
    if (result.ok) {
      model.toast(result.message ?? `Diagnostics exported${result.path ? ` to ${result.path}` : ""}.`);
    } else {
      model.toast(result.error ?? "Could not export diagnostics.", undefined, "danger");
    }
  };

  const copyDiagnostics = () => {
    const current = snapshot();
    copy(
      JSON.stringify(
        {
          version: appInfo().version,
          recovery: current.recovery,
          inbox: current.inbox,
          settings: info(),
        },
        null,
        2,
      ),
      "diagnostics copied",
    );
  };

  const openDataDir = () => {
    if (!model.client.openDataDir()) {
      model.toast("Could not open the data directory.", undefined, "danger");
    }
  };

  const openPath = (path: string) => {
    if (!path) {
      return;
    }
    void Promise.resolve(openUrl(`file://${path}`)).catch(() =>
      model.toast("Could not open that location.", undefined, "danger"),
    );
  };

  const recover = () => {
    model.confirm({
      title: "Recover from backup?",
      body: "Dot Code restores the configuration and last-good session contexts from its backup copies.",
      confirmLabel: "Recover",
      onConfirm: () => {
        showResult(
          model.client.recoverFromBackup(),
          "Could not recover from backup.",
          "Recovered from backup.",
        );
        reloadSettings();
      },
    });
  };

  const resetConfig = () => {
    if (!model.client.resetConfig) {
      model.toast("Resetting the configuration is not available in this host build.", undefined, "danger");
      return;
    }
    model.confirm({
      title: "Reset configuration?",
      body: "This resets Dot Code's configuration to defaults. Sessions and project files are kept.",
      confirmLabel: "Reset configuration",
      danger: true,
      onConfirm: () => {
        showResult(
          model.client.resetConfig(),
          "Could not reset the configuration.",
          "Configuration reset.",
        );
        reloadSettings();
      },
    });
  };

  const contextRows = (details: ContextDetailsRow | null) => {
    if (!details) {
      return [];
    }
    return [
      { label: "System", tokens: details.breakdown.systemTokens },
      { label: "Tool schemas", tokens: details.breakdown.toolSchemaTokens },
      { label: "Tool results", tokens: details.breakdown.toolResultTokens },
      { label: "Messages", tokens: details.breakdown.messageTokens },
    ];
  };

  const renderGeneral = () => {
    const current = info();
    const hasSession = Boolean(model.activeId());
    const scopeOptions = hasSession
      ? [
          { value: "current", title: "This conversation and new ones" },
          { value: "defaults", title: "New conversations" },
        ]
      : [{ value: "defaults", title: "New conversations" }];
    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <Section title="Conversation">
          <SettingRow
            label="Progress updates"
            detail="Brief updates before tools, at key findings and when work goes quiet. On by default."
          >
            <Switch
              checked={model.progressUpdates()}
              accessibilityLabel="Progress updates"
              onCheckedChange={(event) => changeProgressUpdates(event.checked)}
            />
          </SettingRow>
          <SettingRow label="Apply progress updates to">
            <NativeSelect
              options={scopeOptions}
              value={progressScope()}
              accessibilityLabel="Apply progress updates to"
              size="sm"
              onChange={(event) => changeScope("progress", event.value)}
            />
          </SettingRow>
          <SettingRow
            label="Next question"
            detail="A suggested next message after a reply. Tab or → accepts; nothing is sent automatically. Off by default."
          >
            <Switch
              checked={model.nextQuestion()}
              accessibilityLabel="Next question"
              onCheckedChange={(event) => changeNextQuestion(event.checked)}
            />
          </SettingRow>
          <SettingRow label="Apply next-question suggestions to">
            <NativeSelect
              options={scopeOptions}
              value={nextScope()}
              accessibilityLabel="Apply next-question suggestions to"
              size="sm"
              onChange={(event) => changeScope("next", event.value)}
            />
          </SettingRow>
          <SettingRow label="Open files in" detail="The editor that Open in editor uses.">
            <NativeSelect
              options={EDITORS}
              value={editor()}
              accessibilityLabel="Open files in"
              size="sm"
              onChange={(event) => selectEditor(event.value)}
            />
          </SettingRow>
          <SettingRow
            label="Approval policy"
            detail="Ask before Bash commands. Default: allow all."
          >
            <ToggleGroup
              type="single"
              variant="segmented"
              size="xs"
              value={[snapshot().approvalPolicy]}
              onValueChange={(event) => {
                if (event.value[0]) {
                  changeApprovalPolicy(event.value[0]);
                }
              }}
            >
              <ToggleGroupItem value="allow_all" label="Allow all" />
              <ToggleGroupItem value="dangerous" label="Dangerous only" />
              <ToggleGroupItem value="ask" label="Ask" />
            </ToggleGroup>
          </SettingRow>
          <SettingRow
            label="Max conversation cost"
            detail="End a turn with a visible note before making another model request once this session costs more than the limit. Leave empty for no limit."
          >
            <Input
              value={maxCost()}
              placeholder="No limit"
              accessibilityLabel="Max conversation cost in US dollars"
              autoCorrect={false}
              submitBehavior="submit"
              class="h-8 w-28 text-right"
              onChange={(event) => maxCost.set(event.value)}
              onSubmit={saveMaxCost}
            />
            <Button label="Save" variant="outline" size="xs" onPress={saveMaxCost} />
          </SettingRow>
        </Section>
        <Section title="Notifications">
          <SettingRow
            label="When a reply is ready"
            detail="A notification, while you are in another window or conversation."
          >
            <Switch
              checked={model.notifyEnabled()}
              accessibilityLabel="When a reply is ready"
              onCheckedChange={(event) => changeNotify(event.checked)}
            />
          </SettingRow>
        </Section>
        <If when={notifyError() !== null}>
          <Text class="font-mono text-[11px] text-destructive">{notifyError() ?? ""}</Text>
        </If>
        <Section title="Vision and images">
          <SettingRow
            label="Image input"
            detail="Attach images in the message box. Models that accept image input see them directly; text-only models receive a description instead."
          />
        </Section>
        <Section title="Commands and network">
          <View class="flex w-full min-w-0 flex-col border-b border-border px-3 py-2.5">
            <View
              role="button"
              focusable
              accessibilityLabel="Commands and network"
              accessibilityState={{ expanded: showLimits() }}
              onPress={() => showLimits.update((value) => !value)}
              onKeyDown={(event) => {
                if (event.key === "Enter" || event.key === " ") {
                  showLimits.update((value) => !value);
                }
              }}
              class="flex w-full cursor-pointer flex-row items-center gap-2"
            >
              <PixelIcon name={showLimits() ? "chevron-down" : "chevron-right"} size="xs" tone="muted" />
              <Text class="font-mono text-xs font-bold text-foreground">Commands and network</Text>
            </View>
            <Text class="mt-1 font-mono text-[11px] leading-relaxed text-muted-foreground">
              Timeouts, retries and what environment variables commands see. New conversations use these.
            </Text>
          </View>
          <If when={showLimits()}>
            <SettingRow label="Bash timeout" detail="Seconds a command may run before it is stopped.">
              <Input
                value={advBash()}
                placeholder="Auto"
                accessibilityLabel="Bash timeout"
                autoCorrect={false}
                class="h-8 w-24 text-right"
                onChange={(event) => advBash.set(event.value)}
              />
              <Text class="font-mono text-[11px] text-muted-foreground">s</Text>
            </SettingRow>
            <SettingRow label="Request max retries" detail="Retries for a failed model request.">
              <Input
                value={advReqRetries()}
                accessibilityLabel="Request max retries"
                autoCorrect={false}
                class="h-8 w-24 text-right"
                onChange={(event) => advReqRetries.set(event.value)}
              />
            </SettingRow>
            <SettingRow label="Stream max retries" detail="Reconnects when a reply stream drops.">
              <Input
                value={advStreamRetries()}
                accessibilityLabel="Stream max retries"
                autoCorrect={false}
                class="h-8 w-24 text-right"
                onChange={(event) => advStreamRetries.set(event.value)}
              />
            </SettingRow>
            <SettingRow
              label="Stream idle timeout ms"
              detail="Silence before reconnecting, in milliseconds."
            >
              <Input
                value={advIdle()}
                accessibilityLabel="Stream idle timeout ms"
                autoCorrect={false}
                class="h-8 w-32 text-right"
                onChange={(event) => advIdle.set(event.value)}
              />
              <Text class="font-mono text-[11px] text-muted-foreground">ms</Text>
            </SettingRow>
            <SettingRow label="Retry budget" detail="Total seconds to wait for the network before giving up.">
              <Input
                value={advBudget()}
                placeholder="Auto"
                accessibilityLabel="Retry budget"
                autoCorrect={false}
                class="h-8 w-24 text-right"
                onChange={(event) => advBudget.set(event.value)}
              />
              <Text class="font-mono text-[11px] text-muted-foreground">s</Text>
            </SettingRow>
            <SettingRow label="Wait for the network" detail="Keep retrying while the connection is down.">
              <Switch
                checked={advUnbounded()}
                accessibilityLabel="Unbounded connection retries"
                onCheckedChange={(event) => advUnbounded.set(event.checked)}
              />
            </SettingRow>
            <View class="flex w-full min-w-0 flex-col gap-1.5 border-b border-border px-3 py-2.5 last:border-b-0">
              <Text class="font-mono text-xs font-bold text-foreground">Shell environment policy</Text>
              <Text class="font-mono text-[11px] leading-relaxed text-muted-foreground">
                Which variables commands see (JSON). Leave empty for the default.
              </Text>
              <Textarea
                value={advShellPolicy()}
                placeholder='{ "inherit": "all" }'
                accessibilityLabel="Shell environment policy"
                autoCorrect={false}
                class="min-h-[120px] w-full"
                onChange={(event) => advShellPolicy.set(event.value)}
              />
            </View>
            <If when={advError() !== null}>
              <View class="w-full border-b border-border bg-background px-3 py-2">
                <Text class="font-mono text-[11px] text-destructive">{advError() ?? ""}</Text>
              </View>
            </If>
            <View class="flex w-full flex-row items-center justify-between gap-2 px-3 py-2.5">
              <Text class="font-mono text-[11px] text-muted-foreground">
                New conversations use these.
              </Text>
              <Button label="Save" variant="outline" size="xs" onPress={saveAdvancedSettings} />
            </View>
          </If>
        </Section>
        <If when={current !== null}>
          <Text class="font-mono text-[11px] text-muted-foreground">
            {`Configuration: ${current?.configPath ?? "unavailable"}`}
          </Text>
        </If>
      </View>
    );
  };

  const renderAppearance = () => {
    const current = model.appearance();
    const sizes = Array.from(new Set([...FONT_SIZES, current.size])).sort((left, right) => left - right);
    const resolvedScheme = () => (colorScheme() === "dark" ? "dark" : "light");
    const schemeText = () => {
      if (current.scheme === "system") {
        return `${tr("System")} · ${resolvedScheme() === "dark" ? tr("Dark") : tr("Light")}`;
      }
      return current.scheme === "dark" ? tr("Dark") : tr("Light");
    };
    const previewedTheme = (): ThemeId | null => {
      const id = themePreviewId();
      if (id === null) {
        return null;
      }
      const normalized = normalizeThemeId(id);
      return normalized === current.themeId ? null : normalized;
    };
    const restoreAppliedTheme = () => {
      const applied = normalizeThemeId(model.appearance().themeId);
      if (themePreviewId() !== null) {
        Theme.selectTheme(applied);
        themePreviewId.set(null);
      }
    };
    const previewTheme = (id: string | null) => {
      const applied = normalizeThemeId(model.appearance().themeId);
      if (id === null) {
        Theme.selectTheme(applied);
        themePreviewId.set(null);
        return;
      }
      const next = normalizeThemeId(id);
      themePreviewId.set(next);
      Theme.selectTheme(next === applied ? applied : next);
    };
    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <Section title="Theme">
          <SettingRow
            label="Color scheme"
            detail={tr("Follow the system, or force light or dark.")}
          >
            <ToggleGroup
              type="single"
              variant="segmented"
              size="xs"
              value={[current.scheme]}
              onValueChange={(event) => {
                const next = event.value[0];
                if (next === "light" || next === "dark" || next === "system") {
                  restoreAppliedTheme();
                  changeAppearance({ scheme: next });
                }
              }}
            >
              <ToggleGroupItem value="system" label={tr("System")} icon="monitor" />
              <ToggleGroupItem value="light" label={tr("Light")} icon="sun" />
              <ToggleGroupItem value="dark" label={tr("Dark")} icon="moon" />
            </ToggleGroup>
          </SettingRow>
          <View class="flex w-full min-w-0 flex-col gap-2 border-b border-border px-3 py-2.5">
            <View class="flex w-full min-w-0 flex-col gap-0.5">
              <Text class="font-mono text-xs font-bold text-foreground">
                {tr("Theme")}
              </Text>
              <Text class="font-mono text-[11px] leading-relaxed text-muted-foreground">
                {tr(
                  "Built-in palettes. Hover or focus to preview, select to apply immediately.",
                  "内置调色板。悬停或聚焦即可预览，选择后立即生效。",
                )}
              </Text>
            </View>
            <Text
              testID="appearance-theme-status"
              class="font-mono text-[11px] text-muted-foreground"
            >
              {previewedTheme()
                ? `${tr("Preview")}: ${themeName(previewedTheme()!)}`
                : `${tr("Active theme")}: ${themeName(current.themeId)}`}
              {` · ${tr("Color scheme")}: ${schemeText()}`}
            </Text>
            <View
              testID="appearance-theme-swatches"
              class="flex w-full min-w-0 flex-col gap-2"
            >
              <ThemeSwatches
                themes={themeOptions(resolvedScheme() === "dark")}
                value={current.themeId}
                labels={{
                  current: `[✓] ${tr("Current")}`,
                  auto: `[A] ${tr("Auto")}`,
                  unavailable: `[i] ${tr("Unavailable")}`,
                  group: tr("Theme"),
                  currentSpoken: tr("current theme"),
                  unavailableSpoken: tr("unavailable"),
                }}
                onPreview={(event) => {
                  previewTheme(event.id ? String(event.id) : null);
                }}
                onSelect={(event) => {
                  const next = normalizeThemeId(event.id);
                  const applied = normalizeThemeId(model.appearance().themeId);
                  if (next !== applied) {
                    changeAppearance({ themeId: next });
                  } else {
                    Theme.selectTheme(applied);
                  }
                  themePreviewId.set(null);
                }}
              />
            </View>
          </View>
        </Section>
        <Section title="Layout">
          <SettingRow
            label="Density"
            detail={tr("Room between lines of lists and messages.")}
          >
            <ToggleGroup
              type="single"
              variant="segmented"
              size="xs"
              value={[current.density]}
              onValueChange={(event) => {
                const next = event.value[0];
                if (next === "comfortable" || next === "compact") {
                  changeAppearance({ density: next });
                }
              }}
            >
              <ToggleGroupItem value="comfortable" label={tr("Comfortable")} />
              <ToggleGroupItem value="compact" label={tr("Compact")} />
            </ToggleGroup>
          </SettingRow>
        </Section>
        <Section title="Text">
          <SettingRow
            label="Font"
            detail={tr("Of conversations and the message box.")}
          >
            <NativeSelect
              options={[
                { value: "system", title: tr("System default") },
                { value: "serif", title: tr("Serif") },
                { value: "mono", title: tr("Mono") },
              ]}
              value={current.font}
              accessibilityLabel={tr("Font")}
              size="sm"
              onChange={(event) => {
                const next = event.value;
                if (next === "system" || next === "serif" || next === "mono") {
                  changeAppearance({ font: next });
                }
              }}
            />
          </SettingRow>
          <SettingRow
            label="Font size"
            detail={tr("Of conversations and the interface.")}
          >
            <NativeSelect
              options={sizes.map((size) => ({ value: String(size), title: `${size} px` }))}
              value={String(current.size)}
              accessibilityLabel={tr("Font size")}
              size="sm"
              onChange={(event) => {
                const next = Number(event.value);
                if (Number.isFinite(next) && next >= 12 && next <= 22) {
                  changeAppearance({ size: next });
                }
              }}
            />
          </SettingRow>
        </Section>
        <Section title="Language">
          <SettingRow
            label="Language"
            detail={tr("Of Dot Code's own words; the model answers in yours.")}
          >
            <NativeSelect
              options={[
                { value: "en", title: "English" },
                { value: "zh", title: "简体中文" },
              ]}
              value={current.language}
              accessibilityLabel={tr("Language")}
              size="sm"
              onChange={(event) => {
                const next = event.value;
                if (next === "en" || next === "zh") {
                  changeAppearance({ language: next });
                }
              }}
            />
          </SettingRow>
        </Section>
        <Text class="font-mono text-[11px] text-muted-foreground">
          {tr("Appearance is saved on this computer and applies to every window.")}
        </Text>
      </View>
    );
  };

  const renderShortcuts = () => (
    <View class="flex w-full min-w-0 flex-col gap-4">
      <Section title="Keyboard shortcuts">
        {SHORTCUT_ACTIONS.map((action) => {
          const combo = model.shortcut(action.id);
          const recording = recordingId() === action.id && model.shortcutRecording();
          return (
            <SettingRow label={action.label} detail={action.detail}>
              <Text class="font-mono text-[11px] text-foreground">
                {prettyShortcut(combo)}
              </Text>
              <If when={!recording}>
                <Button
                  label="Record"
                  variant="outline"
                  size="xs"
                  testID={`shortcut-record-${action.id}`}
                  accessibilityLabel={`Record ${action.label}`}
                  onPress={() => startShortcutRecording(action.id)}
                />
              </If>
              <If when={recording}>
                <View
                  testID="shortcut-recorder"
                  ref={(node) => {
                    recorderRef.set(node ?? null);
                    if (node) {
                      node.focus();
                    }
                  }}
                  focusable
                  captureKeys="all"
                  accessibilityLabel={`Recording shortcut for ${action.label}`}
                  accessibilityHint="Press the new keys. Escape cancels."
                  onPress={() => recorderRef()?.focus()}
                  onKeyDown={(event) => handleShortcutKey(action.id, event)}
                  class="flex min-h-8 min-w-[110px] cursor-pointer flex-row items-center justify-center border border-primary bg-secondary px-2 py-1"
                >
                  <Text class="font-mono text-[11px] font-bold text-foreground">Press keys…</Text>
                </View>
              </If>
            </SettingRow>
          );
        })}
      </Section>
      <If when={shortcutError() !== null}>
        <View class="w-full border border-destructive bg-background px-3 py-2">
          <Text class="font-mono text-[11px] text-destructive">{shortcutError() ?? ""}</Text>
        </View>
      </If>
      <View class="flex flex-row items-center justify-between gap-2">
        <Text class="font-mono text-[11px] text-muted-foreground">
          Choose, then press the new keys. Esc keeps this one.
        </Text>
        <Button
          label="Restore defaults"
          variant="outline"
          size="xs"
          onPress={resetShortcuts}
        />
      </View>
    </View>
  );

  const renderModels = () => {
    const current = snapshot();
    const profiles = current.profiles;
    const oauth = current.oauth;
    const advancedName = modelsAdvanced();

    if (advancedName !== null) {
      const profile = profiles.find((item) => item.name === advancedName) ?? null;
      if (!profile) {
        return (
          <View class="flex w-full min-w-0 flex-col gap-3">
            <Button
              label="Back to Models"
              variant="ghost"
              size="xs"
              icon="back"
              onPress={() => modelsAdvanced.set(null)}
            />
            <Text class="font-mono text-[11px] text-muted-foreground">
              That connection is no longer saved.
            </Text>
          </View>
        );
      }
      return (
        <View class="flex w-full min-w-0 flex-col gap-4">
          <View class="flex w-full flex-row items-center justify-between gap-2">
            <Button
              label="Back to Models"
              variant="ghost"
              size="xs"
              icon="back"
              onPress={() => modelsAdvanced.set(null)}
            />
            <Text class="font-mono text-xs font-bold text-foreground">{`Edit ${profile.label}`}</Text>
          </View>
          <Section title="Connection">
            <SettingRow label="Protocol" detail="How Dot Code talks to the service.">
              <NativeSelect
                options={PROVIDERS}
                value={advProvider()}
                accessibilityLabel="Protocol"
                size="sm"
                onChange={(event) => advProvider.set(event.value)}
              />
            </SettingRow>
            <SettingRow label="Endpoint" detail="Empty: the service's own. OpenAI APIs usually include /v1.">
              <Input
                value={advBase()}
                placeholder="https://…"
                accessibilityLabel="Endpoint"
                autoCorrect={false}
                class="h-8 w-72"
                onChange={(event) => advBase.set(event.value)}
              />
            </SettingRow>
            <SettingRow label="Key variable" detail="Environment first, then saved credentials.">
              <Input
                value={advKeyEnv()}
                placeholder="CUSTOM_API_KEY"
                accessibilityLabel="API key variable"
                autoCorrect={false}
                class="h-8 w-56"
                onChange={(event) => advKeyEnv.set(event.value)}
              />
            </SettingRow>
            <SettingRow label="Model" detail="Any model ID the service offers; empty uses its default.">
              <Input
                value={advModel()}
                placeholder={profile.defaultModel ?? "model-id"}
                accessibilityLabel="Model"
                autoCorrect={false}
                class="h-8 w-72"
                onChange={(event) => advModel.set(event.value)}
              />
            </SettingRow>
            <SettingRow label="Reasoning effort" detail="A level your model supports, such as low, medium or high.">
              <Input
                value={advReasoning()}
                placeholder="high"
                accessibilityLabel="Reasoning effort"
                autoCorrect={false}
                class="h-8 w-40"
                onChange={(event) => advReasoning.set(event.value)}
              />
            </SettingRow>
          </Section>
          <Section title="Limits and retries">
            <SettingRow label="Context window" detail="Tokens available for context.">
              <Input
                value={advContext()}
                placeholder="0"
                accessibilityLabel="Context window"
                autoCorrect={false}
                class="h-8 w-32 text-right"
                onChange={(event) => advContext.set(event.value)}
              />
              <Text class="font-mono text-[11px] text-muted-foreground">tokens</Text>
            </SettingRow>
            <SettingRow label="Max output tokens" detail="Maximum tokens per reply.">
              <Input
                value={advMaxOut()}
                placeholder="0"
                accessibilityLabel="Max output tokens"
                autoCorrect={false}
                class="h-8 w-32 text-right"
                onChange={(event) => advMaxOut.set(event.value)}
              />
              <Text class="font-mono text-[11px] text-muted-foreground">tokens</Text>
            </SettingRow>
            <SettingRow label="Request timeout" detail="Seconds to wait for a model response.">
              <Input
                value={advReqTimeout()}
                placeholder="0"
                accessibilityLabel="Request timeout"
                autoCorrect={false}
                class="h-8 w-24 text-right"
                onChange={(event) => advReqTimeout.set(event.value)}
              />
              <Text class="font-mono text-[11px] text-muted-foreground">s</Text>
            </SettingRow>
            <SettingRow label="Stream timeout" detail="Seconds to allow a completing reply stream.">
              <Input
                value={advStreamTimeout()}
                placeholder="0"
                accessibilityLabel="Stream timeout"
                autoCorrect={false}
                class="h-8 w-24 text-right"
                onChange={(event) => advStreamTimeout.set(event.value)}
              />
              <Text class="font-mono text-[11px] text-muted-foreground">s</Text>
            </SettingRow>
            <SettingRow label="Stream idle timeout" detail="Silence before reconnecting.">
              <Input
                value={advStreamIdle()}
                placeholder="0"
                accessibilityLabel="Stream idle timeout"
                autoCorrect={false}
                class="h-8 w-32 text-right"
                onChange={(event) => advStreamIdle.set(event.value)}
              />
              <Text class="font-mono text-[11px] text-muted-foreground">ms</Text>
            </SettingRow>
            <SettingRow label="Request max retries" detail="Retries for failed model requests.">
              <Input
                value={connReqRetries()}
                placeholder="0"
                accessibilityLabel="Request max retries"
                autoCorrect={false}
                class="h-8 w-24 text-right"
                onChange={(event) => connReqRetries.set(event.value)}
              />
            </SettingRow>
            <SettingRow label="Stream max retries" detail="Reconnects for dropped streams.">
              <Input
                value={connStreamRetries()}
                placeholder="0"
                accessibilityLabel="Stream max retries"
                autoCorrect={false}
                class="h-8 w-24 text-right"
                onChange={(event) => connStreamRetries.set(event.value)}
              />
            </SettingRow>
          </Section>
          <Section title="JSON">
            <View class="flex w-full min-w-0 flex-col gap-1.5 border-b border-border px-3 py-2.5">
              <Text class="font-mono text-xs font-bold text-foreground">Headers JSON</Text>
              <Text class="font-mono text-[11px] leading-relaxed text-muted-foreground">
                Extra HTTP headers sent with requests (JSON object of strings).
              </Text>
              <Textarea
                value={advHeaders()}
                placeholder='{ "X-Header": "value" }'
                accessibilityLabel="Headers JSON"
                autoCorrect={false}
                class="min-h-[100px] w-full"
                onChange={(event) => advHeaders.set(event.value)}
              />
            </View>
            <View class="flex w-full min-w-0 flex-col gap-1.5 border-b border-border px-3 py-2.5 last:border-b-0">
              <Text class="font-mono text-xs font-bold text-foreground">Request extra JSON</Text>
              <Text class="font-mono text-[11px] leading-relaxed text-muted-foreground">
                Extra request parameters (JSON object), such as {"{"}"temperature": 0.7{"}"}.
              </Text>
              <Textarea
                value={advRequestExtra()}
                placeholder='{ "temperature": 0.7 }'
                accessibilityLabel="Request extra JSON"
                autoCorrect={false}
                class="min-h-[100px] w-full"
                onChange={(event) => advRequestExtra.set(event.value)}
              />
            </View>
          </Section>
          <Section title="Credentials and default">
            <SettingRow
              label="API key"
              detail={
                profile.credentialReady
                  ? `${profile.credentialKind || "credential"} · ${profile.credential || "ready"}`
                  : profileStateText(profile)
              }
            >
              <Input
                value={advKey()}
                masked
                placeholder="Leave empty to keep the saved key"
                accessibilityLabel="API key"
                autoCorrect={false}
                class="h-8 w-56"
                onChange={(event) => advKey.set(event.value)}
                onSubmit={() => saveAdvancedConnection(profile)}
              />
            </SettingRow>
            <If when={profile.saved || profile.credentialReady}>
              <SettingRow
                label="Remove saved key"
                detail="Applied when saving. Environment variables stay unchanged."
              >
                <Switch
                  checked={advRemoveKey()}
                  accessibilityLabel="Remove saved key"
                  onCheckedChange={(event) => advRemoveKey.set(event.checked)}
                />
              </SettingRow>
            </If>
            <SettingRow label="Use for new conversations" detail="Make this the default connection.">
              <Switch
                checked={advMakeDefault() || profile.default}
                disabled={profile.default}
                accessibilityLabel="Use for new connections"
                onCheckedChange={(event) => advMakeDefault.set(event.checked)}
              />
            </SettingRow>
          </Section>
          <If when={advConnError() !== null}>
            <View class="w-full border border-destructive bg-background px-3 py-2">
              <Text class="font-mono text-[11px] text-destructive">{advConnError() ?? ""}</Text>
            </View>
          </If>
          <View class="flex w-full flex-row flex-wrap items-center justify-between gap-2">
            <If when={profile.saved && !profile.default}>
              <Button
                label="Delete connection"
                variant="destructive"
                size="xs"
                onPress={() => deleteConnection(profile)}
              />
            </If>
            <View class="flex flex-row items-center gap-2">
              <Button
                label="Cancel"
                variant="ghost"
                size="xs"
                onPress={() => modelsAdvanced.set(null)}
              />
              <Button
                label="Save"
                variant="default"
                size="sm"
                onPress={() => saveAdvancedConnection(profile)}
              />
            </View>
          </View>
        </View>
      );
    }

    const defaultProfile = profiles.find((profile) => profile.default) ?? null;
    const heroModel =
      (defaultProfile?.model ?? "").trim() ||
      (info()?.defaultModel ?? "").trim() ||
      "No default model";
    const presets = connectionPresets(profiles);
    const activePreset = addingPreset() !== null
      ? presets.find((preset) => preset.id === addingPreset()) ?? null
      : null;

    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <View class="flex w-full min-w-0 flex-col gap-1.5 border border-border bg-background p-3">
          <Text class="font-mono text-[11px] font-bold text-muted-foreground">
            NEW CONVERSATIONS USE
          </Text>
          <Text class="font-mono text-sm font-bold text-foreground">{heroModel}</Text>
          <Text class="font-mono text-[11px] text-muted-foreground">
            {defaultProfile
              ? `${defaultProfile.label} · ${profileStateText(defaultProfile)}`
              : info()?.defaultConnection
                ? `Default connection: ${info()?.defaultConnection}`
                : "No default connection yet."}
          </Text>
        </View>
        <If when={oauth.pending || oauth.error || oauth.message}>
          <NoticeBanner
            tone={oauth.error ? "danger" : "info"}
            title={oauth.pending ? "Signing in with ChatGPT" : oauth.error ? "Sign-in problem" : "Sign in"}
            body={oauth.error ?? oauth.message ?? ""}
            actions={
              oauth.url
                ? [
                    { id: "open", label: "Open in browser" },
                    { id: "copy", label: "Copy address" },
                  ]
                : []
            }
            onAction={(event) => {
              const url = oauth.url;
              if (!url) {
                return;
              }
              if (event.id === "open") {
                void Promise.resolve(openUrl(url)).catch(() =>
                  model.toast("Could not open the sign-in page.", undefined, "danger"),
                );
              } else if (event.id === "copy") {
                copy(url, "sign-in address copied");
              }
            }}
          />
        </If>

        <If when={addingPick() || addingPreset() !== null}>
          <View class="flex w-full min-w-0 flex-col gap-2 border border-border bg-background p-3">
            <View class="flex w-full flex-row items-center justify-between gap-2">
              <Text class="font-mono text-xs font-bold text-foreground">
                {addingPick() ? "Add a connection" : `Connect ${activePreset?.label ?? "a compatible service"}`}
              </Text>
              <View class="flex flex-row items-center gap-1.5">
                <If when={!addingPick()}>
                  <Button
                    label="Other services"
                    variant="ghost"
                    size="xs"
                    icon="back"
                    onPress={() => {
                      addingPreset.set(null);
                      addingPick.set(true);
                    }}
                  />
                </If>
                <If when={addingPick() && profiles.length > 0}>
                  <Button
                    label="Cancel"
                    variant="ghost"
                    size="xs"
                    onPress={() => addingPick.set(false)}
                  />
                </If>
                <If when={!addingPick() && profiles.length > 0}>
                  <Button
                    label="Cancel"
                    variant="ghost"
                    size="xs"
                    onPress={() => {
                      addingPreset.set(null);
                      addingPick.set(false);
                    }}
                  />
                </If>
              </View>
            </View>
            <If when={addingPick()}>
              <Text class="font-mono text-[11px] text-muted-foreground">
                Choose the service you have an account with.
              </Text>
              <View class="flex w-full flex-row flex-wrap gap-2">
                {presets.map((preset) => (
                  <View
                    role="button"
                    focusable
                    testID={`connection-preset-${preset.id}`}
                    accessibilityLabel={`${preset.label} connection`}
                    onPress={() => beginAddConnection(preset)}
                    class="flex min-w-[190px] flex-1 cursor-pointer flex-col gap-1 border border-border bg-card p-2 hover:bg-secondary"
                  >
                    <Text class="font-mono text-xs font-bold text-foreground">{preset.label}</Text>
                    <Text class="font-mono text-[11px] text-muted-foreground">{tileHint(preset)}</Text>
                  </View>
                ))}
              </View>
            </If>
            <If when={!addingPick() && activePreset !== null}>
              <View class="flex w-full min-w-0 flex-col gap-1.5">
                <FieldRow label="NAME" labelWidth="w-32">
                  <Input
                    value={addName()}
                    placeholder="e.g. Work gateway"
                    accessibilityLabel="Name"
                    autoCorrect={false}
                    class="h-8 min-w-0 flex-1"
                    onChange={(event) => addName.set(event.value)}
                  />
                </FieldRow>
                <FieldRow label="PROTOCOL" labelWidth="w-32">
                  <NativeSelect
                    options={PROVIDERS}
                    value={addProvider()}
                    accessibilityLabel="Protocol"
                    size="sm"
                    onChange={(event) => addProvider.set(event.value)}
                  />
                </FieldRow>
                <FieldRow label="ADDRESS" labelWidth="w-32">
                  <Input
                    value={addBase()}
                    placeholder="https://…/v1"
                    accessibilityLabel="Address"
                    autoCorrect={false}
                    class="h-8 min-w-0 flex-1"
                    onChange={(event) => addBase.set(event.value)}
                  />
                </FieldRow>
                <FieldRow label="MODEL" labelWidth="w-32">
                  <Input
                    value={addModel()}
                    placeholder="model-id"
                    accessibilityLabel="Model"
                    autoCorrect={false}
                    class="h-8 min-w-0 flex-1"
                    onChange={(event) => addModel.set(event.value)}
                  />
                </FieldRow>
                <FieldRow label="KEY VARIABLE" labelWidth="w-32">
                  <Input
                    value={addKeyEnv()}
                    placeholder="CUSTOM_API_KEY"
                    accessibilityLabel="API key variable"
                    autoCorrect={false}
                    class="h-8 min-w-0 flex-1"
                    onChange={(event) => addKeyEnv.set(event.value)}
                  />
                </FieldRow>
                <FieldRow label="API KEY" labelWidth="w-32">
                  <Input
                    value={addKey()}
                    masked
                    placeholder="Paste your API key"
                    accessibilityLabel="API key"
                    autoCorrect={false}
                    class="h-8 min-w-0 flex-1"
                    onChange={(event) => addKey.set(event.value)}
                  />
                </FieldRow>
                <View class="flex w-full flex-row items-center justify-between gap-2">
                  <Text class="font-mono text-xs font-bold text-foreground">
                    Use for new conversations
                  </Text>
                  <Switch
                    checked={addDefault()}
                    accessibilityLabel="Use for new conversations"
                    onCheckedChange={(event) => addDefault.set(event.checked)}
                  />
                </View>
                <If when={addError() !== null}>
                  <Text class="font-mono text-[11px] text-destructive">{addError() ?? ""}</Text>
                </If>
                <View class="flex flex-row items-center gap-2">
                  <Button
                    label="Add connection"
                    variant="default"
                    size="sm"
                    onPress={submitAddConnection}
                  />
                  <If when={activePreset?.oauth === true}>
                    <Button
                      label={oauth.pending ? "Signing in…" : "Sign in with ChatGPT"}
                      variant="outline"
                      size="sm"
                      loading={oauth.pending}
                      onPress={() => {
                        const profile = profiles.find((item) => item.name === activePreset?.id) ?? profiles[0];
                        if (profile) {
                          signIn(profile);
                        } else {
                          model.client.startOauth(false);
                          model.refresh();
                        }
                      }}
                    />
                  </If>
                </View>
              </View>
            </If>
          </View>
        </If>

        <If when={!addingPick() && addingPreset() === null}>
          <View class="flex w-full flex-row items-center justify-between gap-2">
            <MenuHeading text="YOUR CONNECTIONS" />
            <Button
              label="Add connection"
              variant="outline"
              size="xs"
              icon="plus"
              onPress={() => {
                addingPreset.set(null);
                addingPick.set(true);
              }}
            />
          </View>
          <View class="flex w-full min-w-0 flex-col border border-border bg-background">
            {profiles.map((profile) => {
              const isOpen = expandedProfile() === profile.name;
              const catalog = snapshot().models;
              const catalogMatches = catalog.connection === profile.name;
              const knownModels = Array.from(
                new Set([
                  profile.model,
                  ...(profile.models ?? []),
                  ...(catalogMatches ? catalog.models.map((entry) => entry.id) : []),
                ].filter((name) => name.length > 0)),
              );
              const pickerOptions = [
                {
                  value: "",
                  title: profile.defaultModel
                    ? `Service default (${profile.defaultModel})`
                    : "Service default",
                },
                ...knownModels.map((name) => ({ value: name, title: name })),
                { value: "\u0000other", title: "Other model…" },
              ];
              const pickerValue =
                profile.model.length === 0
                  ? ""
                  : knownModels.includes(profile.model)
                    ? profile.model
                    : "\u0000other";
              const profileModel = catalogMatches
                ? catalog.models.find(
                    (entry) => entry.id === (profile.model || profile.defaultModel || ""),
                  )
                : undefined;
              const availableEfforts =
                profileModel?.reasoning_efforts ?? ["low", "medium", "high"];
              const draft = modelListState(profile);
              const candidates = modelListCandidates(profile);
              const filterText = listFilter().trim().toLowerCase();
              const visibleCandidates = candidates.filter(
                (name) => !filterText || name.toLowerCase().includes(filterText),
              );
              const listReason = modelListReason(profile);
              return (
                <View class="flex w-full min-w-0 flex-col border-b border-border last:border-b-0">
                  <View class="flex w-full min-w-0 flex-row items-center gap-2 px-2.5 py-2">
                    <View
                      role="button"
                      focusable
                      accessibilityLabel={`${profile.label} connection`}
                      onPress={() => {
                        const next = isOpen ? null : profile.name;
                        expandedProfile.set(next);
                        apiKey.set("");
                        customModel.set(false);
                        modelInput.set(next ? profile.model || profile.defaultModel || "" : "");
                        shortcutError.set(null);
                        if (next) {
                          openModelList(profile);
                          model.client.loadModels(next);
                          model.refresh();
                        }
                      }}
                      class="flex min-w-0 flex-1 cursor-pointer flex-row items-center gap-2 hover:bg-secondary"
                    >
                      <PixelIcon
                        name={isOpen ? "chevron-down" : "chevron-right"}
                        size="xs"
                        tone="muted"
                      />
                      <View class="flex min-w-0 flex-1 flex-col">
                        <View class="flex flex-row items-center gap-1.5">
                          <Text class="min-w-0 truncate font-mono text-xs font-bold text-foreground">
                            {profile.label}
                          </Text>
                          <If when={profile.default}>
                            <Badge label="Default" variant="accent" />
                          </If>
                        </View>
                        <Text class="min-w-0 truncate font-mono text-[11px] text-muted-foreground">
                          {`${profile.model || profile.defaultModel || "no model"} · ${profileStateText(profile)}`}
                        </Text>
                      </View>
                    </View>
                    <If when={!profile.default}>
                      <Button
                        label="Make default"
                        variant="outline"
                        size="xs"
                        onPress={() => makeDefault(profile)}
                      />
                    </If>
                  </View>
                  <If when={isOpen}>
                    <View class="flex w-full min-w-0 flex-col gap-3 border-t border-border bg-card p-3">
                      <View class="flex w-full flex-col gap-1">
                        <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                          CREDENTIAL
                        </Text>
                        <Text class="font-mono text-[11px] text-muted-foreground">
                          {profile.credentialReady
                            ? `${profile.credentialKind || "credential"} · ${profile.credential || "ready"}`
                            : profileStateText(profile)}
                        </Text>
                        <If when={profile.credentialKind === "local"}>
                          <Text class="font-mono text-[11px] text-muted-foreground">
                            Detected from the local Magpie gateway. Choose a model below; no API key is needed.
                          </Text>
                        </If>
                        <If when={(profile.oauthAccount ?? "").length > 0}>
                          <Text class="font-mono text-[11px] text-muted-foreground">
                            {`Signed in as ${profile.oauthAccount ?? ""}`}
                          </Text>
                        </If>
                      </View>

                      <If when={profile.name === "openai" || profile.oauth}>
                        <View class="flex w-full flex-row flex-wrap items-center gap-2">
                          <Button
                            label={oauth.pending ? "Signing in…" : "Sign in with ChatGPT"}
                            variant="outline"
                            size="sm"
                            loading={oauth.pending}
                            onPress={() => signIn(profile)}
                          />
                          <If when={oauth.url}>
                            <Button
                              label="Copy sign-in address"
                              variant="ghost"
                              size="xs"
                              onPress={() => copy(oauth.url ?? "", "sign-in address copied")}
                            />
                          </If>
                        </View>
                      </If>

                      <If when={!profile.oauth && profile.credentialKind !== "local"}>
                        <View class="flex w-full flex-col gap-1">
                          <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                            API KEY
                          </Text>
                          <View class="flex w-full flex-row flex-wrap items-center gap-1.5">
                            <Input
                              value={apiKey()}
                              masked
                              placeholder={`Paste key${profile.apiKeyEnv ? ` (or set ${profile.apiKeyEnv})` : ""}`}
                              accessibilityLabel={`API key for ${profile.label}`}
                              autoCorrect={false}
                              class="h-8 min-w-0 flex-1"
                              onChange={(event) => apiKey.set(event.value)}
                              onSubmit={() => saveKey(profile)}
                            />
                            <Button
                              label="Save key"
                              variant="outline"
                              size="xs"
                              onPress={() => saveKey(profile)}
                            />
                            <If when={profile.credentialReady && profile.saved}>
                              <Button
                                label="Remove key"
                                variant="ghost"
                                size="xs"
                                onPress={() => removeKey(profile)}
                              />
                            </If>
                            <If when={profile.credentialReady || profile.saved}>
                              <Button
                                label="Sign out"
                                variant="ghost"
                                size="xs"
                                onPress={() => signOut(profile)}
                              />
                            </If>
                          </View>
                        </View>
                      </If>
                      <If when={profile.oauth}>
                        <View class="flex w-full flex-row items-center gap-2">
                          <Button
                            label="Sign out"
                            variant="ghost"
                            size="xs"
                            disabled={!profile.credentialReady && !profile.oauthAccount}
                            onPress={() => signOut(profile)}
                          />
                        </View>
                      </If>

                      <View class="flex w-full flex-col gap-1.5">
                        <View class="flex w-full flex-row items-center justify-between gap-2">
                          <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                            MODEL
                          </Text>
                          <Button
                            label={catalog.loading && catalogMatches ? "Checking…" : "Check connection"}
                            variant="outline"
                            size="xs"
                            loading={catalog.loading && catalogMatches}
                            onPress={() => checkConnection(profile)}
                          />
                        </View>
                        <Text class="font-mono text-[11px] text-muted-foreground">
                          {`Current: ${profile.model || profile.defaultModel || "no default model"}`}
                        </Text>
                        <NativeSelect
                          options={pickerOptions}
                          value={pickerValue}
                          accessibilityLabel="Model"
                          size="sm"
                          onChange={(event) => {
                            const next = event.value;
                            if (next === "\u0000other") {
                              customModel.set(true);
                              modelInput.set(profile.model || "");
                              return;
                            }
                            customModel.set(false);
                            const chosen = next || profile.defaultModel || "";
                            modelInput.set(chosen);
                            if (chosen && chosen !== profile.model) {
                              setDefaultModel(profile, chosen);
                            }
                          }}
                        />
                        <If when={catalogMatches && catalog.loading && catalog.models.length === 0}>
                          <View class="flex flex-row items-center gap-2">
                            <Spinner variant="matrix" size="sm" accessibilityLabel="Loading models" />
                            <Text class="font-mono text-[11px] text-muted-foreground">
                              Checking connection…
                            </Text>
                          </View>
                        </If>
                        <If when={catalogMatches && (catalog.error ?? "").length > 0}>
                          <Text class="font-mono text-[11px] text-destructive">
                            {catalog.error ?? ""}
                          </Text>
                        </If>
                        <If when={catalogMatches && catalog.models.length > 0}>
                          <Scroll class="max-h-[160px] w-full">
                            <View class="flex w-full flex-col border border-border bg-background">
                              {catalog.models.map((entry) => (
                                <View class="flex min-h-8 w-full flex-row items-center gap-2 border-b border-border px-2 py-1 last:border-b-0">
                                  <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-foreground">
                                    {entry.display_name || entry.id}
                                  </Text>
                                  <If when={entry.context_window}>
                                    <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                                      {formatTokens(entry.context_window ?? 0)}
                                    </Text>
                                  </If>
                                  <Button
                                    label="Set default"
                                    variant="ghost"
                                    size="xs"
                                    onPress={() => setDefaultModel(profile, entry.id)}
                                  />
                                  <If when={snapshot().activeId && snapshot().connection === profile.name}>
                                    <Button
                                      label="Use now"
                                      variant="outline"
                                      size="xs"
                                      onPress={() => useModelNow(profile, entry.id)}
                                    />
                                  </If>
                                </View>
                              ))}
                            </View>
                          </Scroll>
                        </If>
                        <If
                          when={
                            !(catalogMatches && catalog.models.length > 0) ||
                            customModel()
                          }
                        >
                          <View class="flex w-full flex-row flex-wrap items-center gap-1.5">
                            <Input
                              value={modelInput()}
                              placeholder="Custom model ID"
                              accessibilityLabel={`Model ID for ${profile.label}`}
                              autoCorrect={false}
                              class="h-8 min-w-0 flex-1"
                              onChange={(event) => modelInput.set(event.value)}
                              onSubmit={() => setDefaultModel(profile, modelInput())}
                            />
                            <Button
                              label="Set default model"
                              variant="outline"
                              size="xs"
                              onPress={() => setDefaultModel(profile, modelInput())}
                            />
                            <If when={snapshot().activeId && snapshot().connection === profile.name}>
                              <Button
                                label="Use now"
                                variant="outline"
                                size="xs"
                                disabled={!modelInput().trim()}
                                onPress={() => useModelNow(profile, modelInput())}
                              />
                            </If>
                          </View>
                        </If>
                      </View>

                      <View class="flex w-full flex-col gap-2 border-t border-border pt-3">
                        <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                          MODEL LIST
                        </Text>
                        <Text class="font-mono text-[11px] text-muted-foreground">
                          {(profile.models ?? []).length > 0
                            ? `Saved list: ${(profile.models ?? []).length} model${(profile.models ?? []).length === 1 ? "" : "s"} — pickers use it without asking the service.`
                            : "No saved list — pickers ask the service."}
                        </Text>
                        <View class="flex w-full flex-row flex-wrap items-center gap-1.5">
                          <Input
                            value={listFilter()}
                            placeholder="Filter models"
                            accessibilityLabel="Filter models"
                            autoCorrect={false}
                            class="h-8 min-w-[120px] flex-1"
                            onChange={(event) => listFilter.set(event.value)}
                          />
                          <Input
                            value={listAdd()}
                            placeholder="Add model ID"
                            accessibilityLabel="Add model ID"
                            autoCorrect={false}
                            class="h-8 min-w-[120px] flex-1"
                            onChange={(event) => listAdd.set(event.value)}
                            onSubmit={() => addModelToList(profile)}
                          />
                          <Button
                            label="Add"
                            variant="outline"
                            size="xs"
                            onPress={() => addModelToList(profile)}
                          />
                        </View>
                        <View class="flex max-h-[160px] w-full flex-col overflow-hidden border border-border bg-background">
                          <Scroll class="max-h-[160px] w-full">
                            {visibleCandidates.map((name) => {
                              const isCurrent = name === profile.model;
                              const isSaved = (profile.models ?? []).includes(name);
                              const isChecked = isCurrent || draft.checked[name] === true;
                              const listed = catalogMatches && catalog.models.length > 0;
                              const isListed = listed && catalog.models.some((entry) => entry.id === name);
                              const typed = draft.added.includes(name);
                              return (
                                <View class="flex min-h-8 w-full flex-row items-center gap-2 border-b border-border px-2 py-1 last:border-b-0">
                                  <Checkbox
                                    checked={isChecked}
                                    disabled={isCurrent}
                                    label={name}
                                    accessibilityLabel={name}
                                    onCheckedChange={(event) => {
                                      if (isCurrent) {
                                        return;
                                      }
                                      updateModelListState(profile, (state) => {
                                        state.checked[name] = event.checked;
                                        return state;
                                      });
                                    }}
                                  />
                                  <View class="flex min-w-0 flex-1 flex-row items-center gap-1.5">
                                    <If when={isSaved}>
                                      <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                                        saved
                                      </Text>
                                    </If>
                                    <If when={listed && !isListed && !typed}>
                                      <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                                        not listed by the service
                                      </Text>
                                    </If>
                                  </View>
                                </View>
                              );
                            })}
                          </Scroll>
                        </View>
                        <If when={listReason !== null}>
                          <Text class="font-mono text-[11px] text-muted-foreground">
                            {listReason ?? ""}
                          </Text>
                        </If>
                        <View class="flex w-full flex-row flex-wrap items-center gap-1.5">
                          <Button
                            label="Save list"
                            variant="outline"
                            size="xs"
                            disabled={listReason !== null}
                            onPress={() => saveModelList(profile)}
                          />
                          <Button
                            label="Use the service's list"
                            variant="ghost"
                            size="xs"
                            disabled={!(profile.models?.length)}
                            onPress={() => useServiceList(profile)}
                          />
                        </View>
                      </View>

                      <View class="flex w-full flex-col gap-1.5 border-t border-border pt-3">
                        <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                          REASONING EFFORT
                        </Text>
                        <Text class="font-mono text-[11px] text-muted-foreground">
                          {`Available: ${
                            availableEfforts.length > 0
                              ? availableEfforts.map((level) => effortLabel(level)).join(" / ")
                              : "none"
                          }`}
                        </Text>
                        <ToggleGroup
                          type="single"
                          variant="segmented"
                          size="xs"
                          value={[profile.reasoningEffort ?? ""]}
                          onValueChange={(event) => {
                            const next = event.value[0];
                            if (next === undefined) {
                              return;
                            }
                            saveProfilePatch(profile, { reasoningEffort: next || null }, "Saved");
                          }}
                        >
                          <ToggleGroupItem value="" label="AUTO" />
                          {availableEfforts.map((level) => (
                            <ToggleGroupItem
                              value={level}
                              label={effortLabel(level)}
                              accessibilityLabel={`Reasoning effort ${effortLabel(level)}`}
                            />
                          ))}
                          <If
                            when={
                              (profile.reasoningEffort ?? "").length > 0 &&
                              !availableEfforts.includes(profile.reasoningEffort ?? "")
                            }
                          >
                            <ToggleGroupItem
                              value={profile.reasoningEffort ?? ""}
                              label={effortLabel(profile.reasoningEffort)}
                              accessibilityLabel={`Reasoning effort ${effortLabel(profile.reasoningEffort)}`}
                            />
                          </If>
                        </ToggleGroup>
                      </View>

                      <View class="flex w-full flex-row flex-wrap items-center justify-between gap-2 border-t border-border pt-3">
                        <Button
                          label="Advanced settings"
                          variant="outline"
                          size="xs"
                          onPress={() => openAdvanced(profile)}
                        />
                        <If when={profile.saved && !profile.default}>
                          <Button
                            label="Delete connection"
                            variant="ghost"
                            size="xs"
                            onPress={() => deleteConnection(profile)}
                          />
                        </If>
                      </View>
                    </View>
                  </If>
                </View>
              );
            })}
            <If when={profiles.length === 0}>
              <View class="flex w-full flex-col gap-1 p-3">
                <Text class="font-mono text-xs text-muted-foreground">
                  No model is set up yet. Pick a service below to start.
                </Text>
              </View>
            </If>
          </View>
        </If>
      </View>
    );
  };

  const renderContext = () => {
    const details = snapshot().contextDetails;
    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <Section title="Automatic compaction">
          <SettingRow
            label="Overflow fallback"
            detail="When a conversation overflows the model's context window, Dot Code replaces history once with the original task, a summary and recent complete messages. If summarization fails, the original history is restored and the turn ends with an explicit context_full error."
          >
            <Badge label="Enabled" variant="accent" />
          </SettingRow>
          <SettingRow
            label="Manual compaction"
            detail="Not exposed by this host. The context meter in the composer stays read-only."
          >
            <Badge label="Unavailable" variant="outline" />
          </SettingRow>
        </Section>
        <If when={details !== null}>
          <Section title="Current conversation">
            <SettingRow label="Estimated context">
              <Text class="font-mono text-xs text-foreground">
                {`${formatTokens(details?.estimatedTokens ?? snapshot().contextTokens)} tokens`}
              </Text>
            </SettingRow>
            {contextRows(details).map((row) => (
              <SettingRow label={row.label}>
                <Text class="font-mono text-xs text-muted-foreground">
                  {formatTokens(row.tokens)}
                </Text>
              </SettingRow>
            ))}
          </Section>
        </If>
        <Button
          label="Open the model's context viewer"
          variant="outline"
          size="sm"
          disabled={!snapshot().activeId}
          onPress={() => {
            close();
            model.openDrawer("context");
          }}
        />
      </View>
    );
  };

  const renderMcp = () => (
    <View class="flex w-full min-w-0 flex-col gap-4">
      <Section title="Servers">
        <If when={mcpError() !== null}>
          <View class="flex w-full flex-col gap-1.5 px-3 py-2.5">
            <Text class="font-mono text-[11px] text-destructive">{mcpError() ?? ""}</Text>
            <Button label="Try again" variant="outline" size="xs" onPress={loadMcp} />
          </View>
        </If>
        <If when={mcpLoading()}>
          <View class="flex flex-row items-center gap-2 px-3 py-2.5">
            <Spinner variant="matrix" size="sm" accessibilityLabel="Loading MCP servers" />
            <Text class="font-mono text-[11px] text-muted-foreground">Loading MCP servers…</Text>
          </View>
        </If>
        <If when={!mcpLoading() && mcpError() === null && mcpItems().length === 0}>
          <View class="px-3 py-2.5">
            <Text class="font-mono text-xs text-muted-foreground">No MCP servers yet.</Text>
          </View>
        </If>
        {mcpItems().map((server) => {
          const check = mcpChecks()[server.name];
          return (
            <View class="flex w-full min-w-0 flex-col border-b border-border last:border-b-0">
              <View class="flex w-full min-w-0 flex-row items-center gap-2 px-3 py-2.5">
                <View class="flex min-w-0 flex-1 flex-col gap-0.5">
                  <Text class="min-w-0 truncate font-mono text-xs font-bold text-foreground">
                    {server.name}
                  </Text>
                  <Text class="min-w-0 truncate font-mono text-[11px] text-muted-foreground">
                    {server.target}
                  </Text>
                </View>
                <Button
                  label="Check"
                  variant="outline"
                  size="xs"
                  testID={`mcp-check-${server.name}`}
                  loading={check?.status === "asking"}
                  onPress={() => checkMcpServer(server)}
                />
                <Button
                  label="Remove…"
                  variant="destructive"
                  size="xs"
                  testID={`mcp-remove-${server.name}`}
                  onPress={() => removeMcpServer(server)}
                />
              </View>
              <If when={check !== undefined}>
                <View class="flex w-full min-w-0 flex-col gap-0.5 border-t border-border bg-card px-3 py-2">
                  <If when={check?.status === "asking"}>
                    <Text class="font-mono text-[11px] text-muted-foreground">Asking…</Text>
                  </If>
                  <If when={check?.status === "error"}>
                    <Text class="font-mono text-[11px] text-destructive">
                      {check?.error ?? "Could not reach this MCP server."}
                    </Text>
                  </If>
                  <If when={check?.status === "ok"}>
                    <If when={(check?.tools ?? []).length === 0}>
                      <Text class="font-mono text-[11px] text-muted-foreground">
                        It answers, and offers no tools.
                      </Text>
                    </If>
                    {(check?.tools ?? []).map((tool) => (
                      <Text class="font-mono text-[11px] text-foreground">
                        {`${tool.name}: ${firstLine(tool.description)}`}
                      </Text>
                    ))}
                  </If>
                </View>
              </If>
            </View>
          );
        })}
      </Section>
      <Section title="Add a server">
        <View class="flex w-full min-w-0 flex-col gap-2 p-3">
          <FieldRow label="Name" detail="How the model refers to it">
            <Input
              value={mcpName()}
              placeholder="files"
              accessibilityLabel="Name"
              autoCorrect={false}
              class="h-8 min-w-0 flex-1"
              onChange={(event) => mcpName.set(event.value)}
            />
          </FieldRow>
          <FieldRow label="Command or address" detail="What starts it, or its http(s) address">
            <Input
              value={mcpTarget()}
              placeholder="npx -y some-mcp-server ~/notes"
              accessibilityLabel="Command or address"
              autoCorrect={false}
              class="h-8 min-w-0 flex-1"
              onChange={(event) => mcpTarget.set(event.value)}
              onSubmit={submitMcpServer}
            />
          </FieldRow>
          <FieldRow label="Environment" detail="NAME=VALUE pairs (headers, for an address)">
            <Input
              value={mcpPairs()}
              placeholder="TOKEN=${MY_TOKEN}"
              accessibilityLabel="Environment"
              autoCorrect={false}
              class="h-8 min-w-0 flex-1"
              onChange={(event) => mcpPairs.set(event.value)}
              onSubmit={submitMcpServer}
            />
          </FieldRow>
          <If when={mcpFormError() !== null}>
            <Text class="font-mono text-[11px] text-destructive">{mcpFormError() ?? ""}</Text>
          </If>
          <View class="flex w-full flex-row items-center gap-2">
            <Button label="Add server" variant="default" size="sm" onPress={submitMcpServer} />
            <Text class="font-mono text-[11px] text-muted-foreground">
              Saving updates the configuration immediately.
            </Text>
          </View>
        </View>
      </Section>
    </View>
  );

  const renderSkills = () => {
    const projectSkills = snapshot().skills.filter((skill) => skill.scope === "project");
    const userSkills = snapshot().skills.filter((skill) => skill.scope !== "project");
    const agentsPath = info()?.home ? `${info()?.home}/AGENTS.md` : "AGENTS.md";
    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <View class="flex w-full flex-row items-center justify-between gap-2">
          <MenuHeading text="YOUR SKILLS" />
          <View class="flex flex-row items-center gap-1.5">
            <Button
              label="Import skill"
              variant="outline"
              size="xs"
              loading={skillImporting()}
              onPress={importSkill}
            />
            <Button
              label="New skill"
              variant="outline"
              size="xs"
              icon="plus"
              onPress={() => openSkillEditor(null)}
            />
          </View>
        </View>
        <View class="flex w-full min-w-0 flex-col overflow-hidden border border-border bg-background">
          <If when={userSkills.length === 0}>
            <SettingRow
              label="No user skills yet"
              detail="Write one, or import a SKILL.md."
            />
          </If>
          {userSkills.map((skill) => (
            <SettingRow label={skill.name} detail={skill.description || skill.path}>
              <Badge
                label={skill.modelInvocation ? "Model-invocable" : "Not invoked"}
                variant={skill.modelInvocation ? "secondary" : "outline"}
              />
              <Button
                label="Edit"
                variant="outline"
                size="xs"
                testID={`skill-edit-${skill.name}`}
                onPress={() => openSkillEditor(skill)}
              />
              <Button
                label="Copy path"
                variant="ghost"
                size="xs"
                onPress={() => copy(skill.path, "path copied")}
              />
              <Button
                label="Remove…"
                variant="destructive"
                size="xs"
                testID={`skill-remove-${skill.name}`}
                onPress={() => removeSkill(skill, false)}
              />
            </SettingRow>
          ))}
        </View>
        <If when={skillError() !== null && !skillEditorOpen()}>
          <View class="w-full border border-destructive bg-background px-3 py-2">
            <Text class="font-mono text-[11px] text-destructive">{skillError() ?? ""}</Text>
          </View>
        </If>
        <If when={skillEditorOpen()}>
          <View class="flex w-full min-w-0 flex-col gap-2 border border-border bg-card p-3">
            <Text class="font-mono text-xs font-bold text-foreground">
              {skillEditingPath() ? "Edit skill" : "Write a skill"}
            </Text>
            <FieldRow label="Name" detail="Letters, digits and dashes" labelWidth="w-32">
              <Input
                value={skillNameInput()}
                placeholder="release-notes"
                accessibilityLabel="Skill name"
                autoCorrect={false}
                class="h-8 min-w-0 flex-1"
                onChange={(event) => skillNameInput.set(event.value)}
              />
            </FieldRow>
            <Textarea
              value={skillTextInput()}
              placeholder={"---\nname: release-notes\ndescription: Write release notes from the git log\n---"}
              accessibilityLabel="SKILL.md"
              autoCorrect={false}
              class="min-h-[200px] w-full"
              onChange={(event) => skillTextInput.set(event.value)}
            />
            <If when={skillError() !== null}>
              <Text class="font-mono text-[11px] text-destructive">{skillError() ?? ""}</Text>
            </If>
            <View class="flex w-full flex-row flex-wrap items-center justify-between gap-2">
              <Text class="font-mono text-[11px] text-muted-foreground">
                Review a skill before you save it: conversations follow it.
              </Text>
              <View class="flex flex-row items-center gap-1.5">
                <If when={skillEditingPath() !== null}>
                  <Button
                    label="Delete"
                    variant="destructive"
                    size="xs"
                    onPress={() => removeSkill(null, true)}
                  />
                </If>
                <Button
                  label="Cancel"
                  variant="ghost"
                  size="xs"
                  onPress={closeSkillEditor}
                />
                <Button
                  label="Save skill"
                  variant="default"
                  size="sm"
                  onPress={submitSkillEditor}
                />
              </View>
            </View>
          </View>
        </If>
        <If when={projectSkills.length > 0}>
          <Section title="From this project">
            {projectSkills.map((skill) => (
              <SettingRow label={skill.name} detail={skill.description || skill.path}>
                <Badge
                  label={skill.modelInvocation ? "Model-invocable" : "Not invoked"}
                  variant={skill.modelInvocation ? "secondary" : "outline"}
                />
                <Button
                  label="Copy path"
                  variant="outline"
                  size="xs"
                  onPress={() => copy(skill.path, "path copied")}
                />
              </SettingRow>
            ))}
          </Section>
        </If>
        <Section title="Instructions for every conversation">
          <SettingRow
            label="AGENTS.md"
            detail={`${agentsPath}, given to the model at the start of every trusted conversation.`}
          >
            <Button
              label="Copy path"
              variant="outline"
              size="xs"
              onPress={() => copy(agentsPath, "path copied")}
            />
          </SettingRow>
        </Section>
      </View>
    );
  };

  const renderUsage = () => {
    const items = usageItems();
    const loading = usageLoading();
    const error = usageError();
    const loaded = usageLoaded();
    const period = usagePeriod();
    const service = usageService();
    const serviceNames = Array.from(
      new Set(
        items
          .map((item) => item.connection || item.provider || "")
          .filter((name) => name.length > 0),
      ),
    ).sort((left, right) => left.localeCompare(right));
    const serviceOf = (item: UsageHistoryItemRow) => item.connection || item.provider || "";
    const mine = (item: UsageHistoryItemRow) => service.length === 0 || serviceOf(item) === service;
    const now = new Date();
    const nowMs = now.getTime();
    const currentStart = periodStartMs(period, 0, now);
    const previousStart = periodStartMs(period, 1, now);
    const previousStop = period === "week" ? currentStart : previousStart + (nowMs - currentStart);
    const found = items.filter(
      (item) => mine(item) && itemTimeMs(item) >= currentStart && itemTimeMs(item) <= nowMs,
    );
    const earlier = items.filter(
      (item) =>
        mine(item) && itemTimeMs(item) >= previousStart && itemTimeMs(item) < previousStop,
    );
    const sumCost = (list: UsageHistoryItemRow[]) =>
      list.reduce(
        (sum, item) =>
          sum +
          (item.costKnown !== false && typeof item.costUsd === "number" ? item.costUsd : 0),
        0,
      );
    const currentCost = sumCost(found);
    const previousCost = sumCost(earlier);
    const inputTokens = found.reduce((sum, item) => sum + item.inputTokens, 0);
    const outputTokens = found.reduce((sum, item) => sum + item.outputTokens, 0);
    const turns = found.reduce((sum, item) => sum + item.userTurns, 0);
    const delta = previousCost > 0 ? currentCost / previousCost - 1 : null;
    const deltaLabel = {
      week: "the 7 days before",
      month: "the same days last month",
      year: "the same days last year",
    }[period];
    const periodCaption = {
      week: "Spent in the last 7 days",
      month: "Spent this month",
      year: "Spent this year",
    }[period];
    const buckets = buildUsageBuckets(found, period);
    const bucketMax = Math.max(0.01, ...buckets.map((bucket) => bucket.cost));
    const modelRows: Array<{
      model: string;
      cost: number;
      count: number;
      turns: number;
      unknown: boolean;
    }> = [];
    const modelIndex: Record<string, number> = {};
    for (const item of found) {
      const key = item.model || "Unknown model";
      if (modelIndex[key] === undefined) {
        modelIndex[key] = modelRows.length;
        modelRows.push({ model: key, cost: 0, count: 0, turns: 0, unknown: false });
      }
      const row = modelRows[modelIndex[key]];
      row.cost +=
        item.costKnown !== false && typeof item.costUsd === "number" ? item.costUsd : 0;
      row.count += 1;
      row.turns += item.userTurns;
      row.unknown = row.unknown || item.costKnown === false;
    }
    modelRows.sort((left, right) => right.cost - left.cost || right.count - left.count);
    const someUnknown = found.some((item) => item.costKnown === false);
    const limit = snapshot().usageLimit;
    const effectiveLimitUsd = limit.limitUsd ?? info()?.maxCostUsd ?? snapshot().usage.maxCostUsd ?? null;
    const limitCost = limit.costUsd ?? snapshot().usage.costUsd ?? null;
    let usagePercent = 0;
    if (effectiveLimitUsd !== null && effectiveLimitUsd > 0 && limitCost !== null) {
      usagePercent = Math.min(100, Math.max(0, (limitCost / effectiveLimitUsd) * 100));
    } else if (limit.remainingPercent !== null) {
      usagePercent = Math.min(100, Math.max(0, 100 - limit.remainingPercent));
    }
    const hovered = usageHover();
    const hoveredBucket = hovered !== null ? buckets[hovered] ?? null : null;
    const hasHover = hoveredBucket !== null;

    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <If when={loading}>
          <View class="flex w-full flex-row items-center gap-2">
            <Spinner variant="matrix" size="sm" accessibilityLabel="Loading usage" />
            <Text class="font-mono text-xs text-muted-foreground">Loading usage…</Text>
          </View>
        </If>
        <If when={error !== null}>
          <View class="flex w-full flex-col gap-1.5 border border-destructive bg-background p-3">
            <Text class="font-mono text-[11px] text-destructive">{error ?? ""}</Text>
            <Button label="Try again" variant="outline" size="xs" onPress={loadUsage} />
          </View>
        </If>
        <If when={loaded && !loading && error === null && items.length === 0}>
          <EmptyState
            icon="chart"
            title="No usage yet"
            description="Conversations appear here once they have been used."
          />
        </If>
        <If when={!loading && error === null && (items.length > 0 || effectiveLimitUsd !== null || limit.available)}>
          <Section title="Plan and limits">
            <View class="flex w-full min-w-0 flex-col gap-2 p-3">
              <View class="flex w-full flex-row items-center justify-between gap-2">
                <Text class="font-mono text-xs font-bold text-foreground">Cost limit</Text>
                <Button label="Check again" variant="outline" size="xs" onPress={() => {
                  model.refresh();
                  loadUsage();
                  reloadSettings();
                }} />
              </View>
              <If when={effectiveLimitUsd !== null}>
                <View class="flex w-full flex-col gap-1">
                  <View class="flex w-full flex-row items-center justify-between gap-2">
                    <Text class="font-mono text-[11px] text-muted-foreground">
                      {`${limitCost === null ? usageMoney(0) : usageMoney(limitCost)} of ${usageMoney(effectiveLimitUsd ?? 0)} · ${Math.round(usagePercent)}% used`}
                    </Text>
                    <Badge
                      label={limit.available ? limit.state.toUpperCase() : "UNKNOWN"}
                      variant={
                        limit.state === "exhausted"
                          ? "destructive"
                          : limit.state === "near"
                            ? "accent"
                            : "outline"
                      }
                    />
                  </View>
                  <View class="flex h-2 w-full overflow-hidden bg-secondary">
                    <View
                      testID="usage-limit-bar"
                      class="h-2 bg-primary"
                      style={{ width: `${Math.max(0, Math.min(100, usagePercent))}%` }}
                    />
                  </View>
                </View>
              </If>
              <If when={effectiveLimitUsd === null}>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  {limit.reason ?? "No cost limit set. Set one under General."}
                </Text>
              </If>
              <If when={(limit.message ?? limit.remainingLabel ?? "").length > 0}>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  {[limit.message, limit.remainingLabel].filter(Boolean).join(" · ")}
                </Text>
              </If>
            </View>
          </Section>
        </If>
        <If when={!loading && error === null && items.length > 0}>
          <Section title="Spending">
            <View class="flex w-full min-w-0 flex-col gap-3 p-3">
              <View
                class={`flex w-full min-w-0 ${
                  platform.idiom === "terminal"
                    ? "flex-col items-stretch gap-1.5"
                    : "flex-row flex-wrap items-center justify-between gap-2"
                }`}
              >
                <Text
                  class={`min-w-0 font-mono text-xs font-bold text-foreground ${
                    platform.idiom === "terminal" ? "" : "flex-1"
                  }`}
                >
                  {serviceNames.length > 0 ? "Service" : periodCaption}
                </Text>
                <If when={serviceNames.length > 0}>
                  <View class={platform.idiom === "terminal" ? "w-full" : ""}>
                    <NativeSelect
                      options={[
                        { value: "", title: "All services" },
                        ...serviceNames.map((name) => ({ value: name, title: name })),
                      ]}
                      value={service}
                      accessibilityLabel="Service"
                      size="sm"
                      onChange={(event) => usageService.set(event.value)}
                    />
                  </View>
                </If>
                <If when={platform.idiom !== "terminal"}>
                  <View role="group" accessibilityLabel="Period">
                    <ToggleGroup
                      type="single"
                      variant="segmented"
                      size="xs"
                      value={[period]}
                      onValueChange={(event) => {
                        const next = event.value[0];
                        if (next === "week" || next === "month" || next === "year") {
                          usagePeriod.set(next);
                          usageHover.set(null);
                        }
                      }}
                    >
                      <ToggleGroupItem value="week" label="7 days" />
                      <ToggleGroupItem value="month" label="This month" />
                      <ToggleGroupItem value="year" label="This year" />
                    </ToggleGroup>
                  </View>
                </If>
              </View>
              <If when={platform.idiom === "terminal"}>
                <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                  {(["week", "month", "year"] as const).map((value) => {
                    const label = value === "week" ? "7 days" : value === "month" ? "This month" : "This year";
                    const selected = period === value;
                    return (
                      <Button
                        label={selected ? `[${label}]` : label}
                        variant={selected ? "secondary" : "ghost"}
                        size="xs"
                        accessibilityLabel={label}
                        onPress={() => {
                          usagePeriod.set(value);
                          usageHover.set(null);
                        }}
                      />
                    );
                  })}
                </View>
              </If>
              <View class="flex w-full flex-row flex-wrap items-end justify-between gap-2">
                <View class="flex flex-col gap-0.5">
                  <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                    {periodCaption.toUpperCase()}
                  </Text>
                  <Text class="font-mono text-xl font-bold text-foreground">
                    {usageMoney(currentCost)}
                  </Text>
                </View>
                <If when={delta !== null}>
                  <Text class="font-mono text-[11px] text-muted-foreground">
                    {`${(delta ?? 0) >= 0 ? "↑" : "↓"} ${Math.abs(Math.round((delta ?? 0) * 100))}% on ${deltaLabel}`}
                  </Text>
                </If>
              </View>
              <If when={currentCost > 0}>
                <View class="flex w-full min-w-0 flex-col gap-1">
                  <View
                    role="image"
                    accessibilityLabel="Estimated cost over time"
                    class="flex h-28 w-full flex-row items-end gap-1 border-b border-border px-1"
                  >
                    {buckets.map((bucket, index) => {
                      const pct = bucket.cost > 0 ? Math.max(2, (bucket.cost / bucketMax) * 100) : 0;
                      return (
                        <View
                          testID={`usage-bar-${bucket.key}`}
                          accessibilityLabel={`${bucket.aria}: ${usageMoney(bucket.cost)}`}
                          onMouseEnter={() => usageHover.set(index)}
                          onMouseLeave={() => usageHover.set(null)}
                          class="flex min-w-0 flex-1 flex-col items-stretch justify-end self-stretch"
                        >
                          <View
                            class={bucket.cost > 0 ? "w-full bg-primary" : "w-full"}
                            style={{
                              height: `${pct}%`,
                              minHeight: bucket.cost > 0 ? 2 : 0,
                            }}
                          />
                        </View>
                      );
                    })}
                  </View>
                  <View class="flex w-full flex-row justify-between gap-1">
                    <Text class="font-mono text-[11px] text-muted-foreground">
                      {buckets[0]?.label ?? ""}
                    </Text>
                    <If when={buckets.length > 2}>
                      <Text class="font-mono text-[11px] text-muted-foreground">
                        {buckets[Math.floor((buckets.length - 1) / 2)]?.label ?? ""}
                      </Text>
                    </If>
                    <If when={buckets.length > 1}>
                      <Text class="font-mono text-[11px] text-muted-foreground">
                        {buckets[buckets.length - 1]?.label ?? ""}
                      </Text>
                    </If>
                  </View>
                  <If when={hasHover && hoveredBucket !== null}>
                    <Text class="font-mono text-[11px] text-foreground">
                      {`${hoveredBucket?.aria ?? ""} · ${usageMoney(hoveredBucket?.cost ?? 0)} · ${usageMoney(hoveredBucket?.total ?? 0)} to date`}
                    </Text>
                  </If>
                </View>
              </If>
              <If when={currentCost <= 0}>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  Nothing spent in this period.
                </Text>
              </If>
              <View class="flex w-full flex-row flex-wrap gap-2">
                {[
                  ["Conversations", found.length.toLocaleString()],
                  ["Turns", turns.toLocaleString()],
                  [platform.idiom === "terminal" ? "Per chat" : "Per conversation", found.length > 0 ? usageMoney(currentCost / found.length) : "—"],
                  ["Input tokens", formatTokens(inputTokens)],
                  ["Output tokens", formatTokens(outputTokens)],
                ].map(([label, value]) => (
                  <View class="flex min-w-[100px] flex-1 flex-col gap-0.5 border border-border bg-card px-2 py-1.5">
                    <Text class="font-mono text-[11px] text-muted-foreground">{label}</Text>
                    <Text class="font-mono text-xs font-bold text-foreground">{value}</Text>
                  </View>
                ))}
              </View>
            </View>
          </Section>
          <If when={modelRows.length > 0}>
            <Section title="By model">
              <View class="flex w-full min-w-0 flex-col">
                {modelRows.map((row) => {
                  const share =
                    currentCost > 0
                      ? (row.cost / currentCost) * 100
                      : found.length > 0
                        ? (row.count / found.length) * 100
                        : 0;
                  return (
                    <View class="flex w-full min-w-0 flex-col gap-1 border-b border-border px-3 py-2.5 last:border-b-0">
                      <View class="flex w-full flex-row items-center justify-between gap-2">
                        <Text class="min-w-0 flex-1 truncate font-mono text-xs font-bold text-foreground">
                          {row.model}
                        </Text>
                        <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                          {`${row.count} conversation${row.count === 1 ? "" : "s"} · ${Math.round(share)}%`}
                        </Text>
                        <Text class="shrink-0 font-mono text-xs text-foreground">
                          {row.cost > 0 ? usageMoney(row.cost) : row.unknown ? "No price" : usageMoney(0)}
                        </Text>
                      </View>
                      <View class="flex h-1.5 w-full overflow-hidden bg-secondary">
                        <View
                          class="h-1.5 bg-primary"
                          style={{ width: `${Math.max(0, Math.min(100, share))}%` }}
                        />
                      </View>
                    </View>
                  );
                })}
              </View>
            </Section>
          </If>
          <If when={someUnknown}>
            <Text class="font-mono text-[11px] text-muted-foreground">
              Some models have no known price, so the totals leave them out.
            </Text>
          </If>
        </If>
        <If when={snapshot().usage.available}>
          <Section title="This conversation">
            <SettingRow label="Model">
              <Text class="font-mono text-xs text-foreground">
                {snapshot().usage.model ?? "unknown"}
              </Text>
            </SettingRow>
            <SettingRow label="Turns">
              <Text class="font-mono text-xs text-foreground">
                {String(snapshot().usage.userTurns)}
              </Text>
            </SettingRow>
            <SettingRow label="Cost">
              <Text class="font-mono text-xs text-foreground">
                {snapshot().usage.costUsd === null
                  ? "$--"
                  : usageMoney(snapshot().usage.costUsd ?? 0)}
              </Text>
            </SettingRow>
          </Section>
        </If>
        <Text class="font-mono text-[11px] leading-relaxed text-muted-foreground">
          A conversation counts in the period it was last used in, whole; this is not an invoice. Costs are estimated from token usage. Not every service reports its quota, and none is made up here.
        </Text>
      </View>
    );
  };

  const renderWorkspaces = () => {
    const current = snapshot();
    const projects = collectProjects(current);
    const worktrees = current.worktrees;
    const list = worktrees.worktrees;
    const owner = worktrees.repositoryRoot || worktrees.mainPath || current.projectRoot || current.cwd;
    const removeWorktree = (worktree: WorktreeInfoRow) => {
      model.confirm({
        title: "Remove worktree?",
        body: `Remove ${worktree.path}? Only a clean worktree without active conversations can be removed; the branch and history are kept.`,
        confirmLabel: "Remove",
        danger: true,
        onConfirm: () => {
          if (!model.client.removeWorktree) {
            model.toast("Removing worktrees is not available in this host build.", undefined, "danger");
            return;
          }
          const cwd =
            snapshot().worktrees.repositoryRoot ||
            snapshot().projectRoot ||
            snapshot().currentProject.root ||
            snapshot().cwd;
          showResult(
            model.client.removeWorktree(cwd, worktree.path),
            "Could not remove this worktree.",
            `Removed worktree ${worktree.branch ?? worktree.path}.`,
          );
        },
      });
    };
    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <MenuHeading text="FOLDERS" />
        <If when={projects.length === 0}>
          <EmptyState
            icon="folder"
            title="No project folders yet"
            description="Add a project folder from the sidebar or the start page."
          />
        </If>
        <If when={projects.length > 0}>
          <View class="flex w-full min-w-0 flex-col border border-border bg-background">
            {projects.map((project) => (
              <View class="flex w-full min-w-0 flex-row items-center gap-2 border-b border-border px-3 py-2 last:border-b-0">
                <PixelIcon name="folder" size="sm" tone="muted" />
                <View class="flex min-w-0 flex-1 flex-col">
                  <View class="flex flex-row items-center gap-1.5">
                    <Text class="min-w-0 truncate font-mono text-xs font-bold text-foreground">
                      {project.name || project.cwd}
                    </Text>
                    <If when={!project.exists}>
                      <Badge label="Missing" variant="destructive" />
                    </If>
                  </View>
                  <Text class="min-w-0 truncate font-mono text-[11px] text-muted-foreground">
                    {`${project.cwd}${project.branch ? ` · ${project.branch}` : ""} · ${project.sessions} session${project.sessions === 1 ? "" : "s"}`}
                  </Text>
                </View>
                <Button
                  label="Open"
                  variant="outline"
                  size="xs"
                  icon="folder"
                  disabled={!project.exists}
                  onPress={() => {
                    close();
                    model.selectProject(project.cwd);
                  }}
                />
              </View>
            ))}
          </View>
        </If>
        <View class="flex w-full flex-col gap-1.5">
          <View class="flex w-full flex-row items-baseline justify-between gap-2">
            <MenuHeading text="WORKTREES" />
            <If when={owner.length > 0}>
              <Text class="min-w-0 truncate font-mono text-[11px] text-muted-foreground">
                {`Owner: ${owner}`}
              </Text>
            </If>
          </View>
          <If when={list.length === 0}>
            <EmptyState
              icon="git-merge"
              title="No worktrees"
              description={worktrees.reason ?? "No additional worktrees exist for this repository."}
            />
          </If>
          <View class="flex w-full min-w-0 flex-col border border-border bg-background">
            {list.map((worktree) => (
              <View class="flex w-full min-w-0 flex-col gap-1 border-b border-border px-3 py-2 last:border-b-0">
                <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-1.5">
                  <Text class="min-w-0 flex-1 truncate font-mono text-xs font-bold text-foreground">
                    {worktree.branch ?? "Detached HEAD"}
                  </Text>
                  <If when={worktree.isCurrent}>
                    <Badge label="Current" variant="accent" />
                  </If>
                  <If when={worktree.isMain}>
                    <Badge label="Main" variant="outline" />
                  </If>
                  <If when={worktree.locked}>
                    <Badge label="Locked" variant="secondary" />
                  </If>
                  <If when={worktree.dirty === true}>
                    <Badge label="Dirty" variant="destructive" />
                  </If>
                  <If when={worktree.dirty === false}>
                    <Badge label="Clean" variant="outline" />
                  </If>
                </View>
                <Text class="min-w-0 truncate font-mono text-[11px] text-muted-foreground">
                  {worktree.path}
                </Text>
                <Text class="min-w-0 font-mono text-[11px] text-muted-foreground">
                  {[
                    owner ? `Repository: ${owner}` : "",
                    worktree.head ? `Head: ${worktree.head.slice(0, 8)}` : "No commits",
                    worktree.dirty === true
                      ? "Uncommitted changes"
                      : worktree.dirty === false
                        ? "Clean"
                        : worktree.dirtyReason ?? "Unknown status",
                    `${worktree.runningSessions} active conversation${worktree.runningSessions === 1 ? "" : "s"}`,
                    worktree.locked ? `Locked${worktree.lockReason ? `: ${worktree.lockReason}` : ""}` : "",
                    worktree.prunable ? `Prunable${worktree.prunableReason ? `: ${worktree.prunableReason}` : ""}` : "",
                  ]
                    .filter((value) => value.length > 0)
                    .join(" · ")}
                </Text>
                <View class="flex w-full flex-row flex-wrap items-center gap-1.5">
                  <Button
                    label="Open"
                    variant="outline"
                    size="xs"
                    onPress={() => {
                      close();
                      model.selectProject(worktree.path);
                    }}
                  />
                  <Button
                    label="Remove…"
                    variant="destructive"
                    size="xs"
                    disabled={!worktree.canRemove || current.busy}
                    onPress={() => removeWorktree(worktree)}
                  />
                </View>
                <If when={!worktree.canRemove && (worktree.removeReason ?? "").length > 0}>
                  <Text class="font-mono text-[11px] text-muted-foreground">
                    {worktree.removeReason ?? ""}
                  </Text>
                </If>
              </View>
            ))}
          </View>
        </View>
        <Text class="font-mono text-[11px] text-muted-foreground">
          Project folders are yours. Cleaning up a workspace here never deletes project files.
        </Text>
      </View>
    );
  };

  const renderTrash = () => (
    <View class="flex w-full min-w-0 flex-col gap-3">
      <If when={trashError() !== null}>
        <View class="flex flex-col gap-1 border border-destructive bg-background p-2">
          <Text class="font-mono text-[11px] text-destructive">{trashError() ?? ""}</Text>
          <Button label="Try again" variant="outline" size="xs" onPress={loadTrash} />
        </View>
      </If>
      <If when={trashLoading()}>
        <View class="flex flex-row items-center gap-2">
          <Spinner variant="matrix" size="sm" accessibilityLabel="Loading trash" />
          <Text class="font-mono text-xs text-muted-foreground">Loading trash…</Text>
        </View>
      </If>
      <If when={!trashLoading() && trashItems().length === 0 && trashError() === null}>
        <EmptyState
          icon="trash"
          title="Trash is empty"
          description="Deleted conversations appear here until you delete them for good."
        />
      </If>
      <View class="flex w-full min-w-0 flex-col border border-border bg-background">
        {trashItems().map((item) => (
          <View class="flex w-full min-w-0 flex-row items-center gap-2 border-b border-border px-3 py-2 last:border-b-0">
            <PixelIcon name="archive" size="sm" tone="muted" />
            <View class="flex min-w-0 flex-1 flex-col">
              <Text class="min-w-0 truncate font-mono text-xs font-bold text-foreground">
                {item.title || item.id}
              </Text>
              <Text class="min-w-0 truncate font-mono text-[11px] text-muted-foreground">
                {[item.cwd || "No project", item.deletedAt].filter(Boolean).join(" · ")}
              </Text>
            </View>
            <Button label="Restore" variant="outline" size="xs" onPress={() => restoreTrash(item)} />
            <Button
              label="Delete…"
              variant="destructive"
              size="xs"
              onPress={() => purgeTrash(item)}
            />
          </View>
        ))}
      </View>
      <Text class="font-mono text-[11px] text-muted-foreground">
        Deleting from Trash is permanent. Files the conversation changed in a project are left untouched.
      </Text>
    </View>
  );

  const renderAbout = () => {
    const recovery = snapshot().recovery;
    const inbox = snapshot().inbox;
    const app = appInfo();
    const paths = info();
    const resetAvailable =
      recovery.needsRecovery && typeof model.client.resetConfig === "function";
    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <View class="flex w-full min-w-0 flex-row items-center gap-3 border border-border bg-background p-3">
          <Text class="font-[family-name:Doto,monospace] text-2xl font-bold text-foreground">
            DOT CODE
          </Text>
          <View class="flex min-w-0 flex-1 flex-col">
            <Text class="font-mono text-xs font-bold text-foreground">
              {`Dot Code ${app.version ?? "1.0.0"}`}
            </Text>
            <Text class="font-mono text-[11px] text-muted-foreground">
              One loop, one bash tool, and a transcript the model edits itself.
            </Text>
          </View>
        </View>
        <Section title="Where things are">
          <SettingRow label="Data directory" detail={paths?.dataDir ?? paths?.home ?? "Unavailable"}>
            <Button
              label="Open"
              variant="outline"
              size="xs"
              icon="folder"
              disabled={!paths?.dataDir && !paths?.home}
              onPress={openDataDir}
            />
            <Button
              label="Copy path"
              variant="outline"
              size="xs"
              disabled={!(paths?.dataDir || paths?.home)}
              onPress={() => copy(paths?.dataDir ?? paths?.home ?? "", "path copied")}
            />
          </SettingRow>
          <SettingRow label="Configuration" detail={paths?.configPath ?? "Unavailable"}>
            <Button
              label="Open"
              variant="outline"
              size="xs"
              disabled={!paths?.configPath}
              onPress={() => openPath(paths?.configPath ?? "")}
            />
            <Button
              label="Copy path"
              variant="outline"
              size="xs"
              disabled={!paths?.configPath}
              onPress={() => copy(paths?.configPath ?? "", "path copied")}
            />
          </SettingRow>
          <SettingRow label="Conversations" detail={paths?.sessionsPath ?? "Unavailable"}>
            <Button
              label="Open"
              variant="outline"
              size="xs"
              disabled={!paths?.sessionsPath}
              onPress={() => openPath(paths?.sessionsPath ?? "")}
            />
            <Button
              label="Copy path"
              variant="outline"
              size="xs"
              disabled={!paths?.sessionsPath}
              onPress={() => copy(paths?.sessionsPath ?? "", "path copied")}
            />
          </SettingRow>
          <SettingRow label="Trash" detail={paths?.trashPath ?? "Unavailable"}>
            <Button
              label="Open"
              variant="outline"
              size="xs"
              disabled={!paths?.trashPath}
              onPress={() => openPath(paths?.trashPath ?? "")}
            />
            <Button
              label="Copy path"
              variant="outline"
              size="xs"
              disabled={!paths?.trashPath}
              onPress={() => copy(paths?.trashPath ?? "", "path copied")}
            />
          </SettingRow>
        </Section>
        <Section title="Health">
          <SettingRow
            label="Recovery"
            detail={
              recovery.needsRecovery
                ? recovery.detail || recovery.title || "Recovery is needed."
                : recovery.reason ?? "Healthy"
            }
          >
            <Badge
              label={recovery.needsRecovery ? "Needs recovery" : "Healthy"}
              variant={recovery.needsRecovery ? "destructive" : "accent"}
            />
          </SettingRow>
          <If when={recovery.summary.length > 0 || recovery.issues.length > 0}>
            <View class="flex w-full min-w-0 flex-col gap-1 border-b border-border px-3 py-2">
              {recovery.summary.map((item) => (
                <Text class="font-mono text-[11px] text-muted-foreground">
                  {`${item.label}: ${item.value}`}
                </Text>
              ))}
              {recovery.issues.map((issue) => (
                <Text class="font-mono text-[11px] text-destructive">
                  {`${issue.summary}${issue.path ? ` (${issue.path})` : ""}`}
                </Text>
              ))}
            </View>
          </If>
          <SettingRow
            label="Inbox"
            detail={
              inbox.available
                ? `${inbox.unreadCount} unread · ${inbox.messages.length} message${inbox.messages.length === 1 ? "" : "s"}`
                : inbox.reason ?? "Inbox status is unavailable."
            }
          >
            <Badge
              label={inbox.available ? (inbox.unreadCount > 0 ? "Unread" : "Clear") : "Unavailable"}
              variant={inbox.available && inbox.unreadCount > 0 ? "accent" : "outline"}
            />
          </SettingRow>
          <If when={inbox.messages.length > 0}>
            <View class="flex w-full min-w-0 flex-col gap-1 border-b border-border px-3 py-2">
              {inbox.messages.slice(0, 5).map((message) => (
                <Text class="min-w-0 truncate font-mono text-[11px] text-muted-foreground">
                  {`${message.sender}: ${message.body}`}
                </Text>
              ))}
            </View>
          </If>
          <SettingRow
            label="Diagnostics"
            detail="Copy or export a redacted diagnostic report for a bug report, without your files or keys."
          >
            <Button label="Copy diagnostics" variant="outline" size="xs" onPress={copyDiagnostics} />
            <Button label="Export diagnostics" variant="outline" size="xs" onPress={exportDiagnostics} />
            <Button
              label="Open data directory"
              variant="outline"
              size="xs"
              icon="folder"
              onPress={openDataDir}
            />
          </SettingRow>
          <SettingRow
            label="Recovery from backup"
            detail="Restore configuration and last-good session contexts from backup copies."
          >
            <Button
              label="Recover from backup…"
              variant="outline"
              size="xs"
              disabled={
                !recovery.backupAvailable &&
                !recovery.configBackupAvailable &&
                !recovery.needsRecovery
              }
              onPress={recover}
            />
          </SettingRow>
          <If when={resetAvailable}>
            <SettingRow
              label="Reset configuration"
              detail="Restore default settings. Sessions and project files are kept."
            >
              <Button
                label="Reset configuration…"
                variant="destructive"
                size="xs"
                onPress={resetConfig}
              />
            </SettingRow>
          </If>
        </Section>
        <Text class="font-mono text-[11px] text-muted-foreground">
          The headless CLI shares the same conversations and configuration under the data directory.
        </Text>
      </View>
    );
  };

  const renderPage = () => {
    switch (page()) {
      case "general":
        return renderGeneral();
      case "appearance":
        return renderAppearance();
      case "shortcuts":
        return renderShortcuts();
      case "models":
        return renderModels();
      case "context":
        return renderContext();
      case "mcp":
        return renderMcp();
      case "skills":
        return renderSkills();
      case "usage":
        return renderUsage();
      case "workspaces":
        return renderWorkspaces();
      case "trash":
        return renderTrash();
      case "about":
        return renderAbout();
    }
  };

  return (
    <ModalDialog
      open={open()}
      animation="fade"
      role="dialog"
      accessibilityLabel="Settings"
      accessibilityDescription="Application settings pages"
      closeOnEscape={!model.shortcutRecording()}
      class={`pointer-events-none fixed inset-0 z-50 flex flex-col ${
        platform.idiom === "terminal"
          ? "items-stretch justify-start p-0"
          : "items-center justify-center p-4"
      }`}
      backdropClass="fixed inset-0 z-50 bg-muted-foreground/50"
      onOpenChange={(event) => {
        model.settingsOpen.set(event.open);
      }}
    >
      <View
        testID="settings-window"
        style={platform.idiom === "terminal" ? { width: "100%", height: "100%" } : undefined}
        class={`pointer-events-auto relative z-50 flex max-h-full min-w-0 flex-row overflow-hidden rounded-none border border-border bg-popover font-mono text-popover-foreground outline-none ${
          platform.idiom === "terminal"
            ? "h-full w-full flex-1 self-stretch"
            : "h-[560px] w-[900px] max-w-full"
        }`}
      >
        <View
          testID="settings-nav"
          class="flex w-[180px] shrink-0 flex-col gap-0.5 border-r border-border bg-card p-2"
        >
          <Text class="px-2 pb-1 pt-1 font-mono text-[11px] font-bold tracking-widest text-muted-foreground">
            {tr("SETTINGS", "设置")}
          </Text>
          <Scroll class="min-h-0 flex-1">
            <View class="flex w-full min-w-0 flex-col gap-0.5 pb-2">
              {PAGES.map((entry) => (
                <View class="flex w-full flex-col">
                  <If when={(entry.group ?? "").length > 0}>
                    <MenuHeading text={entry.group ?? ""} />
                  </If>
                  <View
                    role="button"
                    focusable
                    accessibilityLabel={`${tr(entry.label)} settings`}
                    accessibilityState={{ selected: page() === entry.id }}
                    onPress={() => setPage(entry.id)}
                    onKeyDown={(event) => {
                      if (event.key === "Enter" || event.key === " ") {
                        setPage(entry.id);
                      }
                    }}
                    class={`flex w-full cursor-pointer flex-row items-center gap-2 border-l-2 px-2 py-1.5 focus-visible:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary ${
                      compactUi() ? "min-h-7" : "min-h-8"
                    } ${
                      page() === entry.id
                        ? "border-l-primary bg-secondary font-bold text-foreground"
                        : "border-l-transparent text-muted-foreground hover:bg-secondary hover:text-foreground"
                    }`}
                  >
                    <Text class="font-mono text-xs">{tr(entry.label)}</Text>
                  </View>
                </View>
              ))}
            </View>
          </Scroll>
        </View>
        <View class="flex min-h-0 min-w-0 flex-1 justify-center">
          <View class="flex min-h-0 w-full min-w-0 max-w-[1120px] flex-col">
          <View class="flex w-full shrink-0 flex-row items-start gap-2 border-b border-border px-4 py-3">
            <View class="flex min-w-0 flex-1 flex-col gap-0.5">
              <Text testID="settings-page-title" class="font-mono text-sm font-bold text-foreground">
                {tr(HEADS[page()][0])}
              </Text>
              <Text class="font-mono text-[11px] leading-relaxed text-muted-foreground">
                {tr(HEADS[page()][1])}
              </Text>
            </View>
            <IconButton
              icon="close"
              label={tr("Close settings")}
              terminalGlyph={`[${tr("Close")}]`}
              tooltipPlacement="bottom"
              tooltipAlign="end"
              onPress={close}
            />
          </View>
          <Scroll class="min-h-0 flex-1">
            <View class="flex w-full min-w-0 flex-col p-4">{renderPage()}</View>
          </Scroll>
          </View>
        </View>
      </View>
    </ModalDialog>
  );
}

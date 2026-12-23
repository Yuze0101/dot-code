import type { JSX, KeyEvent, ViewRef } from "nsh";
import { Dialog as ModalDialog } from "nsh/base";
import { t, type TranslationKey } from "nsh/i18n";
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
  untracked,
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
  ThemeSwatches,
  ToggleGroup,
  ToggleGroupItem,
} from "nsh-glyph";
import type { AppModel, SettingsPageId } from "./app-model";
import {
  CUSTOM_FONT_PRESET_ID,
  FONT_PRESETS,
  fontPresetFamily,
  fontPresetId,
  renderScalePercent,
  RENDER_SCALE_PRESETS,
  validateFontFamily,
  type FontFamilyError,
} from "./appearance";
import { renderScaleSupported } from "./render-scale";
import {
  chooseLanguagePreference,
  compactUi,
  languageOptions,
  languagePreference,
} from "./i18n";
import { effortLabel } from "./reasoning";
import {
  localizeCredential,
  localizeGuidance,
  localizeHostMessage,
} from "./host-messages";
import {
  baseName,
  EmptyState,
  IconButton,
  MenuHeading,
  NoticeBanner,
} from "./ui-kit";
import { RecoveryCard, type RecoveryView } from "./components/RecoveryCard";
import type {
  ContextDetailsRow,
  McpServerRow,
  McpToolRow,
  ModelInfo,
  ModelProbe,
  ProfileInfo,
  ProjectRow,
  ServiceHealthRow,
  SettingsInfoRow,
  SkillRow,
  TrashEntryRow,
  UsageHistoryItemRow,
  WorktreeInfoRow,
  WorkspaceInventoryResult,
  WorkspaceOwnerRow,
  WorkspaceRow,
  WorkspaceTransferResult,
} from "./workspace-types";
import {
  formatBytes,
  formatTokens,
  parseActionResult,
  parseJson,
} from "./workspace-state";
import {
  normalizeThemeId,
  selectThemeWithFont,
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
  labelKey?: TranslationKey;
  provider: string;
  apiBase: string;
  model: string;
  apiKeyEnv: string;
  oauth: boolean;
  hintKey: TranslationKey;
}

interface ModelListDraft {
  profile: string;
  checked: Record<string, boolean>;
  added: string[];
}

interface DraftProbePlan {
  key: string;
  signature: string;
  draft: Record<string, unknown> | null;
  hint: string | null;
  hintTone: "error" | "info";
}

interface ProbeProfileCatalog {
  source: "probe" | "catalog" | "none";
  loading: boolean;
  models: ModelInfo[];
  error: string | null;
}

function draftSignature(draft: Record<string, unknown>): string {
  const text = JSON.stringify(draft);
  let hash = 2166136261;
  for (let index = 0; index < text.length; index += 1) {
    hash ^= text.charCodeAt(index);
    hash = Math.imul(hash, 16777619);
  }
  return `${(hash >>> 0).toString(16)}-${text.length}`;
}

function baseAuthority(value: string): string | null {
  const match = /^https?:\/\/([^/?#\s]+)(?:[/?#]|$)/i.exec(value.trim());
  if (!match) {
    return null;
  }
  const authority = match[1];
  if (!authority || authority.includes("@")) {
    return null;
  }
  return authority;
}

function validHttpBase(value: string): boolean {
  return baseAuthority(value) !== null;
}

function localHttpBase(value: string): boolean {
  const authority = baseAuthority(value);
  if (!authority) {
    return false;
  }
  const host = authority.startsWith("[")
    ? authority.slice(0, authority.indexOf("]") + 1)
    : authority.split(":")[0];
  const lower = host.toLowerCase();
  return lower === "localhost" || lower === "127.0.0.1" || lower === "[::1]" || lower === "::1";
}

interface NavEntry {
  id: SettingsPageId;
  labelKey: TranslationKey;
  icon: string;
  groupKey?: TranslationKey;
}

const PAGES: NavEntry[] = [
  { id: "general", labelKey: "settings.pages.general", icon: "settings-2" },
  { id: "appearance", labelKey: "settings.pages.appearance", icon: "sun" },
  { id: "shortcuts", labelKey: "settings.pages.shortcuts", icon: "grid-2x2-2" },
  { id: "models", labelKey: "settings.pages.models", icon: "box" },
  { id: "context", labelKey: "settings.pages.context", icon: "sliders" },
  { id: "mcp", labelKey: "settings.pages.mcp", icon: "link", groupKey: "settings.pages.tools" },
  { id: "skills", labelKey: "settings.pages.skills", icon: "sparkles" },
  { id: "usage", labelKey: "settings.pages.usage", icon: "chart", groupKey: "settings.pages.data" },
  { id: "workspaces", labelKey: "settings.pages.workspaces", icon: "folder" },
  { id: "trash", labelKey: "settings.pages.trash", icon: "trash" },
  { id: "about", labelKey: "settings.pages.about", icon: "info-box", groupKey: "settings.pages.dot_code" },
];

const HEADS: Record<SettingsPageId, [TranslationKey, TranslationKey]> = {
  general: ["settings.pages.general", "settings.heading.general.description"],
  appearance: ["settings.pages.appearance", "settings.heading.appearance.description"],
  shortcuts: ["settings.pages.shortcuts", "settings.heading.shortcuts.description"],
  models: ["settings.pages.models", "settings.heading.models.description"],
  context: ["settings.pages.context", "settings.heading.context.description"],
  mcp: ["settings.pages.mcp", "settings.heading.mcp.description"],
  skills: ["settings.pages.skills", "settings.heading.skills.description"],
  usage: ["settings.pages.usage", "settings.heading.usage.description"],
  workspaces: ["settings.pages.workspaces", "settings.heading.workspaces.description"],
  trash: ["settings.pages.trash", "settings.heading.trash.description"],
  about: ["settings.pages.about", "settings.heading.about.description"],
};

const EDITORS: Array<{ value: string; titleKey: TranslationKey }> = [
  { value: "code", titleKey: "settings.editors.code" },
  { value: "cursor", titleKey: "settings.editors.cursor" },
  { value: "windsurf", titleKey: "settings.editors.windsurf" },
  { value: "zed", titleKey: "settings.editors.zed" },
];

const PROVIDERS: Array<{ value: string; titleKey: TranslationKey }> = [
  { value: "openai-responses", titleKey: "settings.providers.openai_responses" },
  { value: "openai-chat", titleKey: "settings.providers.openai_chat" },
  { value: "anthropic", titleKey: "settings.providers.anthropic" },
];

const FONT_SIZES = [12, 13, 14, 15, 16, 17, 18, 20, 22];

const MAX_SKILL_BYTES = 1_048_576;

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
    hintKey: "settings.models.connection.hint_local",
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
    hintKey: "settings.models.connection.hint_local",
  },
  {
    id: "custom",
    name: "",
    label: "Custom",
    labelKey: "settings.models.connection.custom_label",
    provider: "openai-chat",
    apiBase: "",
    model: "",
    apiKeyEnv: "OPENAI_API_KEY",
    oauth: false,
    hintKey: "settings.models.connection.hint_custom",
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
        terminal ? "flex-col items-stretch gap-2" : "flex-row items-start justify-between gap-4"
      } ${compactUi() ? "py-2" : "py-3"}`}
    >
      <View class="flex min-w-0 flex-1 flex-col gap-1">
        <Text class="font-mono text-body font-bold text-foreground">{props.label}</Text>
        <If when={(props.detail ?? "").length > 0}>
          <Text class="font-mono text-body leading-relaxed text-muted-foreground">
            {props.detail ?? ""}
          </Text>
        </If>
      </View>
      <View
        class={`flex min-w-0 flex-row flex-wrap gap-2 gap-y-2 ${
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
      <View class={`flex shrink-0 flex-col gap-1 ${terminal ? "w-full" : props.labelWidth ?? "w-40"}`}>
        <Text class="font-mono text-body font-bold text-foreground">{props.label}</Text>
        <If when={(props.detail ?? "").length > 0}>
          <Text class="font-mono text-meta text-muted-foreground">{props.detail ?? ""}</Text>
        </If>
      </View>
      <View class={terminal ? "flex w-full min-w-0 flex-row flex-wrap items-center gap-2" : "flex min-w-0 flex-1 flex-row items-center gap-2"}>
        {props.children}
      </View>
    </View>
  );
}

function Section(props: {
  title: string;
  detail?: string | null;
  icon?: string;
  children?: JSX.Element;
}) {
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <View class="flex w-full min-w-0 flex-row items-center justify-between gap-2">
        <View class="flex min-w-0 flex-1 flex-row items-center gap-2 px-2 pb-1 pt-2">
          <If when={(props.icon ?? "").length > 0}>
            <PixelIcon name={props.icon ?? ""} size="sm" tone="muted" />
          </If>
          <Text class="min-w-0 flex-1 truncate font-mono text-meta font-bold text-muted-foreground">
            {props.title.toUpperCase()}
          </Text>
        </View>
        <If when={(props.detail ?? "").length > 0}>
          <Text class="min-w-0 truncate pr-2 font-mono text-meta text-muted-foreground">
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
    return profile.credentialReady
      ? t("settings.models.state.detected")
      : t("settings.models.state.not_running");
  }
  if (profile.credentialReady) {
    return t("settings.models.state.ready");
  }
  return (
    localizeGuidance(profile.guidance) ??
    (profile.oauth
      ? t("settings.models.state.needs_sign_in")
      : t("settings.models.state.needs_api_key"))
  );
}

function credentialSummary(profile: ProfileInfo): string {
  if (!profile.credentialReady) {
    return profileStateText(profile);
  }
  return `${profile.credentialKind || t("settings.models.credential.kind_fallback")} · ${localizeCredential(
    profile.credential || t("settings.models.credential.ready"),
  )}`;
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

function presetLabel(preset: ConnPreset): string {
  return preset.labelKey ? t(preset.labelKey) : preset.label;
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
    hintKey: profile.oauth
      ? "settings.models.connection.hint_oauth"
      : "settings.models.connection.hint_api_key",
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

function maskPaths(value: unknown, roots: string[]): unknown {
  const ordered = Array.from(new Set(roots.filter((root) => root.length > 0))).sort(
    (left, right) => right.length - left.length,
  );
  if (typeof value === "string") {
    let text = value;
    for (const root of ordered) {
      text = text.split(root).join("$DOT_CODE_HOME");
    }
    return text;
  }
  if (Array.isArray(value)) {
    return value.map((item) => maskPaths(item, ordered));
  }
  if (value !== null && typeof value === "object") {
    const result: Record<string, unknown> = {};
    for (const [key, item] of Object.entries(value as Record<string, unknown>)) {
      result[key] = maskPaths(item, ordered);
    }
    return result;
  }
  return value;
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

function DraftModelListPanel(props: {
  testID: string;
  plan: () => DraftProbePlan;
  probe: (plan: DraftProbePlan) => ModelProbe | null;
  onRefresh: (plan: DraftProbePlan) => void;
  onPick: (modelId: string) => void;
}) {
  const plan = props.plan();
  const probe = props.probe(plan);
  const hint = plan.hint;
  const loading = hint === null && (!probe || probe.loading);
  const error = hint === null && probe && !probe.loading ? probe.error : null;
  const models = hint === null && probe && !probe.loading ? probe.models : [];
  return (
    <View testID={props.testID} class="flex w-full min-w-0 flex-col gap-2 border-t border-border p-3">
      <View class="flex w-full flex-row flex-wrap items-center justify-between gap-2">
        <Text class="font-mono text-meta font-bold text-foreground">
          {t("settings.models.probe.heading")}
        </Text>
        <Button
          label={
            loading
              ? t("settings.models.probe.refreshing")
              : t("settings.models.probe.refresh")
          }
          variant="outline"
          size="xs"
          icon="refresh"
          loading={loading}
          accessibilityLabel={t("settings.models.probe.refresh")}
          onPress={() => props.onRefresh(plan)}
        />
      </View>
      <If when={hint !== null}>
        <Text
          class={`font-mono text-meta ${
            plan.hintTone === "error" ? "text-destructive" : "text-muted-foreground"
          }`}
        >
          {hint ?? ""}
        </Text>
      </If>
      <If when={hint === null && loading}>
        <View class="flex flex-row items-center gap-2">
          <Spinner
            variant="matrix"
            size="sm"
            accessibilityLabel={t("settings.models.probe.loading")}
          />
          <Text class="font-mono text-meta text-muted-foreground">
            {t("settings.models.probe.loading")}
          </Text>
        </View>
      </If>
      <If when={hint === null && !loading && (error ?? "").length > 0}>
        <Text class="font-mono text-meta text-destructive">
          {localizeHostMessage(error)}
        </Text>
      </If>
      <If when={hint === null && !loading && !error && models.length > 0}>
        <Text class="font-mono text-meta text-muted-foreground">
          {t("settings.models.probe.available", { count: models.length })}
        </Text>
        <Scroll class="max-h-40 w-full">
          <View class="flex w-full flex-col border border-border bg-background">
            {models.map((entry) => (
              <View class="flex min-h-8 w-full flex-row items-center gap-2 border-b border-border px-2 py-1 last:border-b-0">
                <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
                  {entry.display_name || entry.id}
                </Text>
                <If when={entry.context_window}>
                  <Text class="shrink-0 font-mono text-meta text-muted-foreground">
                    {formatTokens(entry.context_window ?? 0)}
                  </Text>
                </If>
                <Button
                  label={t("settings.models.probe.use")}
                  icon="check"
                  variant="outline"
                  size="xs"
                  accessibilityLabel={t("settings.models.probe.use_accessibility", {
                    model: entry.id,
                  })}
                  onPress={() => props.onPick(entry.id)}
                />
              </View>
            ))}
          </View>
        </Scroll>
      </If>
      <If when={hint === null && !loading && !error && models.length === 0}>
        <Text class="font-mono text-meta text-muted-foreground">
          {t("settings.models.probe.empty")}
        </Text>
      </If>
    </View>
  );
}

export function SettingsDialog(props: { model: AppModel }) {
  const model = props.model;
  const snapshot = () => model.state();
  const open = () => model.settingsOpen();
  const page = () => model.settingsPage();
  const pageIcon = () =>
    PAGES.find((entry) => entry.id === page())?.icon ?? "settings-2";

  const info = signal<SettingsInfoRow | null>(null);
  const apiKey = signal("");
  const expandedProfile = signal<string | null>(null);
  const modelInput = signal("");
  const customModel = signal(false);
  const editor = signal("code");
  const maxCost = signal("");
  const localTick = signal(0);
  const themePreviewId = signal<string | null>(null);
  const fontCustomMode = signal(false);
  const fontDraft = signal("");
  const fontError = signal<string | null>(null);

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
  const advCredentialReady = signal(false);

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
  const addProbeSeq = signal(0);
  const probeExpected = signal<Record<string, string>>({});
  const probeRequests = signal<Record<string, number>>({});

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

  const workspaceItems = signal<WorkspaceRow[]>([]);
  const workspaceTotalBytes = signal(0);
  const workspaceLoading = signal(false);
  const workspaceError = signal<string | null>(null);

  const health = signal<ServiceHealthRow | null>(null);
  const healthLoading = signal(false);
  const healthError = signal<string | null>(null);

  const recoveryCardState = signal<"recovering" | "recovered" | "failed" | null>(null);
  const recoveryCardError = signal<string | null>(null);
  const recoveryCardLabel = signal<string | null>(null);

  let editorLoaded = false;
  let settingsKey = "";
  let scopeSession: string | undefined;
  const probeTimers: Record<string, number> = {};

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
      trashError.set(t("settings.trash.unavailable"));
      return;
    }
    trashLoading.set(true);
    trashError.set(null);
    const raw = model.client.listTrash();
    const parsed = parseJson<TrashListResult | null>(raw, null);
    trashLoading.set(false);
    if (!parsed || !parsed.ok) {
      trashItems.set([]);
      trashError.set(localizeHostMessage(parsed?.error, t("settings.trash.read_error")));
      return;
    }
    trashItems.set(parsed.items ?? []);
  };

  const loadWorkspaces = () => {
    if (!model.client.workspaceInventory) {
      workspaceItems.set([]);
      workspaceTotalBytes.set(0);
      workspaceError.set(t("settings.workspaces.unavailable"));
      workspaceLoading.set(false);
      return;
    }
    workspaceLoading.set(true);
    workspaceError.set(null);
    const raw = model.client.workspaceInventory();
    const parsed = parseJson<WorkspaceInventoryResult | null>(raw, null);
    workspaceLoading.set(false);
    if (!parsed || parsed.ok === false || !Array.isArray(parsed.items)) {
      workspaceItems.set([]);
      workspaceTotalBytes.set(0);
      workspaceError.set(
        localizeHostMessage(parsed?.error, t("settings.workspaces.read_error")),
      );
      return;
    }
    workspaceItems.set(parsed.items);
    workspaceTotalBytes.set(parsed.totalBytes ?? 0);
  };

  const loadHealth = () => {
    if (!model.client.serviceHealth) {
      health.set(null);
      healthError.set(t("settings.about.health.unavailable"));
      healthLoading.set(false);
      return;
    }
    healthLoading.set(true);
    healthError.set(null);
    const raw = model.client.serviceHealth();
    const parsed = parseJson<ServiceHealthRow | null>(raw, null);
    healthLoading.set(false);
    if (!parsed || parsed.ok !== true) {
      health.set(null);
      healthError.set(
        localizeHostMessage(parsed?.error, t("settings.about.health.read_error")),
      );
      return;
    }
    health.set(parsed);
  };

  const loadMcp = () => {
    if (!model.client.getMcpServers) {
      mcpItems.set([]);
      mcpError.set(t("settings.mcp.unavailable"));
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
      mcpError.set(localizeHostMessage(parsed?.error, t("settings.mcp.read_error")));
      return;
    }
    mcpItems.set(parsed.items);
  };

  const loadUsage = () => {
    if (!model.client.usageHistory) {
      usageItems.set([]);
      usageError.set(t("settings.usage.unavailable"));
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
      usageError.set(localizeHostMessage(parsed?.error, t("settings.usage.read_error")));
      return;
    }
    usageItems.set(parsed.items);
  };

  const buildDraftProbePlan = (input: {
    key: string;
    provider: string;
    base: string;
    env: string;
    keyValue: string;
    savedReady: boolean;
    headersText?: string;
    extraText?: string;
    connection?: string;
  }): DraftProbePlan => {
    const base = input.base.trim();
    const provider = input.provider;
    const env = input.env.trim();
    const keyValue = input.keyValue.trim();
    const connection = input.connection?.trim() || null;
    let headers: Record<string, string> = {};
    let requestExtra: unknown = null;
    let hint: string | null = null;
    let hintTone: "error" | "info" = "info";
    if (!base) {
      hint = t("settings.models.probe.enter_url");
    } else if (!validHttpBase(base)) {
      hint = t("settings.models.connection.base_url_invalid");
      hintTone = "error";
    }
    if (hint === null && input.headersText !== undefined) {
      const text = input.headersText.trim();
      if (text.length > 0) {
        try {
          const parsed = JSON.parse(text) as unknown;
          if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
            hint = t("settings.models.connection.headers_object_error");
            hintTone = "error";
          } else {
            for (const [header, value] of Object.entries(parsed as Record<string, unknown>)) {
              if (typeof value !== "string") {
                hint = t("settings.models.connection.headers_object_error");
                hintTone = "error";
                break;
              }
              headers[header] = value;
            }
          }
        } catch {
          hint = t("settings.models.connection.headers_json_error");
          hintTone = "error";
        }
      }
    }
    if (hint === null && input.extraText !== undefined) {
      const text = input.extraText.trim();
      if (text.length > 0) {
        try {
          const parsed = JSON.parse(text) as unknown;
          if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
            hint = t("settings.models.connection.extra_object_error");
            hintTone = "error";
          } else {
            requestExtra = parsed;
          }
        } catch {
          hint = t("settings.models.connection.extra_json_error");
          hintTone = "error";
        }
      }
    }
    const credentialsReady =
      keyValue.length > 0 ||
      env.length > 0 ||
      input.savedReady ||
      (base.length > 0 && localHttpBase(base));
    if (hint === null && !credentialsReady) {
      hint = t("settings.models.probe.credentials_required");
    }
    const signature = draftSignature({
      connection,
      provider,
      apiBase: base,
      apiKeyEnv: env || null,
      apiKey: keyValue || null,
      headersText: input.headersText ?? "",
      extraText: input.extraText ?? "",
    });
    const draft =
      hint === null
        ? {
            ...(connection ? { connection } : {}),
            provider,
            apiBase: base,
            apiKeyEnv: env || null,
            apiKey: keyValue || null,
            headers,
            requestExtra,
          }
        : null;
    return { key: input.key, signature, draft, hint, hintTone };
  };

  const addProbePlan = () =>
    buildDraftProbePlan({
      key: `draft:add:${addProbeSeq()}`,
      provider: addProvider(),
      base: addBase(),
      env: addKeyEnv(),
      keyValue: addKey(),
      savedReady: false,
    });

  const advancedProbePlan = (profileName: string, savedReady = advCredentialReady()) =>
    buildDraftProbePlan({
      key: profileName,
      provider: advProvider(),
      base: advBase(),
      env: advKeyEnv(),
      keyValue: advKey(),
      savedReady,
      headersText: advHeaders(),
      extraText: advRequestExtra(),
      connection: profileName,
    });

  const cancelProbeTimer = (key: string) => {
    const timer = probeTimers[key];
    if (timer !== undefined) {
      clearTimeout(timer);
      delete probeTimers[key];
    }
  };

  const clearProbeTimers = () => {
    for (const key of Object.keys(probeTimers)) {
      clearTimeout(probeTimers[key]);
      delete probeTimers[key];
    }
  };

  const dispatchDraftProbe = (key: string, signature: string, draftJson: string) => {
    if (!model.client.probeModels) {
      model.toast(t("settings.models.probe.unavailable"), undefined, "danger");
      return false;
    }
    probeExpected.update((current) => ({ ...current, [key]: signature }));
    const raw = model.client.probeModels(key, draftJson);
    const request = Number.parseInt(String(raw).trim(), 10);
    if (!Number.isFinite(request) || request <= 0) {
      model.toast(t("settings.models.probe.request_error"), undefined, "danger");
      return false;
    }
    probeRequests.update((current) => ({ ...current, [key]: request }));
    model.refresh();
    return true;
  };

  const runDraftProbe = (plan: DraftProbePlan) => {
    cancelProbeTimer(plan.key);
    if (!plan.draft || plan.hint) {
      if (plan.hint) {
        model.toast(plan.hint, undefined, "danger");
      }
      return false;
    }
    return dispatchDraftProbe(plan.key, plan.signature, JSON.stringify(plan.draft));
  };

  const scheduleDraftProbe = (plan: DraftProbePlan, delay: number) => {
    cancelProbeTimer(plan.key);
    if (!plan.draft || plan.hint) {
      return;
    }
    const signature = plan.signature;
    const draftJson = JSON.stringify(plan.draft);
    probeTimers[plan.key] = setTimeout(() => {
      delete probeTimers[plan.key];
      dispatchDraftProbe(plan.key, signature, draftJson);
    }, delay);
  };

  const visibleDraftProbe = (plan: DraftProbePlan): ModelProbe | null => {
    if (!plan.draft || plan.hint) {
      return null;
    }
    if (probeExpected()[plan.key] !== plan.signature) {
      return { key: plan.key, request: 0, loading: true, models: [], error: null };
    }
    const request = probeRequests()[plan.key] ?? 0;
    const stored = snapshot().modelProbes?.[plan.key];
    if (request <= 0 || !stored || stored.request !== request) {
      return { key: plan.key, request: 0, loading: true, models: [], error: null };
    }
    return stored;
  };

  cleanup(clearProbeTimers);

  effect(() => {
    const isOpen = open();
    const activePage = page();
    const preset = addingPreset();
    const picking = addingPick();
    const key = `draft:add:${addProbeSeq()}`;
    if (!isOpen || activePage !== "models" || picking || preset === null) {
      cancelProbeTimer(key);
      return;
    }
    const plan = addProbePlan();
    untracked(() => scheduleDraftProbe(plan, 380));
    return () => cancelProbeTimer(plan.key);
  });

  effect(() => {
    const name = modelsAdvanced();
    if (!open() || page() !== "models" || !name) {
      return;
    }
    const plan = advancedProbePlan(name);
    untracked(() => scheduleDraftProbe(plan, 380));
    return () => cancelProbeTimer(plan.key);
  });

  effect(() => {
    if (!open()) {
      clearProbeTimers();
      probeExpected.set({});
      probeRequests.set({});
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
      recoveryCardState.set(null);
      recoveryCardError.set(null);
      recoveryCardLabel.set(null);
      if (themePreviewId() !== null) {
        selectThemeWithFont(
          normalizeThemeId(model.appearance().themeId),
          model.appearance().fontFamily,
        );
        themePreviewId.set(null);
      }
      fontCustomMode.set(false);
      fontDraft.set("");
      fontError.set(null);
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
    if (page() === "workspaces") {
      loadWorkspaces();
    }
    if (page() === "about") {
      loadHealth();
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
      model.toast(localizeHostMessage(result.error, fallback), undefined, "danger");
      return false;
    }
    model.refresh();
    localTick.update((value) => value + 1);
    if (success) {
      model.toast(success);
    } else if (result.message) {
      model.toast(localizeHostMessage(result.message));
    }
    return true;
  };

  const copy = (value: string, message: string) => {
    Promise.resolve(Clipboard.writeText(value))
      .then((result) => {
        if (result === "failed") {
          model.toast(t("settings.common.copy_failed"), undefined, "danger");
        } else {
          model.toast(message);
        }
      })
      .catch(() => model.toast(t("settings.common.copy_failed"), undefined, "danger"));
  };

  const setPage = (next: SettingsPageId) => {
    if (recordingId() !== null) {
      recordingId.set(null);
      model.shortcutRecording.set(false);
    }
    shortcutError.set(null);
    if (themePreviewId() !== null) {
      selectThemeWithFont(
        normalizeThemeId(model.appearance().themeId),
        model.appearance().fontFamily,
      );
      themePreviewId.set(null);
    }
    fontCustomMode.set(false);
    fontDraft.set("");
    fontError.set(null);
    model.settingsPage.set(next);
  };

  const close = () => {
    if (recordingId() !== null) {
      recordingId.set(null);
      model.shortcutRecording.set(false);
    }
    if (themePreviewId() !== null) {
      selectThemeWithFont(
        normalizeThemeId(model.appearance().themeId),
        model.appearance().fontFamily,
      );
      themePreviewId.set(null);
    }
    fontCustomMode.set(false);
    fontDraft.set("");
    fontError.set(null);
    model.settingsOpen.set(false);
  };

  const changeApprovalPolicy = (value: string) => {
    showResult(
      model.client.setApprovalPolicy(value),
      t("settings.general.approval_policy.save_error"),
    );
    reloadSettings();
  };

  const changeProgressUpdates = (checked: boolean) => {
    model.setProgressUpdatesScoped(checked, progressScope());
    if (!checked) {
      model.toast(t("settings.general.progress_updates.disabled_toast"));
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
      title: t("settings.general.next_question.confirm_title"),
      body: t("settings.general.next_question.confirm_body"),
      confirmLabel: t("settings.general.next_question.confirm_enable"),
      onConfirm: () => model.setNextQuestion(true, scope),
    });
  };

  const changeNotify = (enabled: boolean) => {
    notifyError.set(null);
    model
      .setNotify(enabled)
      .then((ok) => {
        if (!ok) {
          notifyError.set(t("settings.general.notifications.blocked"));
        }
      })
      .catch((error) => {
        notifyError.set(
          error instanceof Error
            ? localizeHostMessage(error.message, t("settings.general.notifications.unavailable"))
            : t("settings.general.notifications.unavailable"),
        );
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
        model.toast(t("settings.general.max_cost.invalid"), undefined, "danger");
        return;
      }
      value = parsed;
    }
    if (!model.client.setMaxCostUsd) {
      model.toast(t("settings.common.setting_unavailable"), undefined, "danger");
      return;
    }
    showResult(
      model.client.setMaxCostUsd(value),
      t("settings.general.max_cost.save_error"),
      value === null
        ? t("settings.general.max_cost.cleared")
        : t("settings.general.max_cost.set", { amount: value.toFixed(2) }),
    );
    reloadSettings();
  };

  const selectEditor = (value: string) => {
    editor.set(value);
    Promise.resolve(Storage.setItem("dotcode.editor", value)).catch(() => {});
    model.toast(t("settings.general.open_files.toast", { editor: value }));
  };

  const changeAppearance = (patch: Partial<{
    themeId: ThemeId;
    scheme: "light" | "dark" | "system";
    size: number;
    density: "comfortable" | "compact";
    fontFamily: string;
    renderScale: number;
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
        errors.push(t("settings.general.advanced.whole_number_error", { label, min, max }));
        return null;
      }
      return value;
    };
    const bashTimeoutS = parseNumber(
      advBash(),
      t("settings.general.bash_timeout.label"),
      1,
      86_400,
    );
    const requestMaxRetries = parseNumber(
      advReqRetries(),
      t("settings.general.request_max_retries.label"),
      0,
      100,
    );
    const streamMaxRetries = parseNumber(
      advStreamRetries(),
      t("settings.general.stream_max_retries.label"),
      0,
      100,
    );
    const streamIdleTimeoutMs = parseNumber(
      advIdle(),
      t("settings.general.stream_idle_timeout_ms.label"),
      1,
      3_600_000,
    );
    const retryBudgetS = parseNumber(
      advBudget(),
      t("settings.general.retry_budget.label"),
      0,
      86_400,
    );
    let shellEnvironmentPolicy: unknown = null;
    const policyText = advShellPolicy().trim();
    if (policyText.length > 0) {
      try {
        const parsed = JSON.parse(policyText) as unknown;
        if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
          errors.push(t("settings.general.advanced.policy_object_error"));
        } else {
          shellEnvironmentPolicy = parsed;
        }
      } catch {
        errors.push(t("settings.general.advanced.policy_json_error"));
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
      title: t("settings.general.advanced.confirm_title"),
      body: t("settings.general.advanced.confirm_body"),
      confirmLabel: t("settings.common.save"),
      onConfirm: () => {
        if (!model.client.setAdvanced) {
          advError.set(t("settings.general.advanced.unavailable"));
          model.toast(t("settings.general.advanced.unavailable"), undefined, "danger");
          return;
        }
        const raw = model.client.setAdvanced(JSON.stringify(payload));
        const result = parseActionResult(raw);
        if (!result.ok) {
          const message = localizeHostMessage(
            result.error,
            t("settings.general.advanced.save_error"),
          );
          advError.set(message);
          model.toast(message, undefined, "danger");
          return;
        }
        model.toast(localizeHostMessage(result.message, t("settings.general.advanced.saved")));
        model.refresh();
        reloadSettings();
      },
    });
  };

  const validateKeyCombo = (combo: string | null): string | null => {
    if (!combo) {
      return t("settings.shortcuts.error.reserved_or_conflict");
    }
    if (isReservedShortcut(combo)) {
      return t("settings.shortcuts.error.reserved_or_conflict");
    }
    const parts = combo.split("+");
    const modifiers = parts.slice(0, -1);
    if (!modifiers.some((mod) => mod === "mod" || mod === "alt" || mod === "ctrl")) {
      return t("settings.shortcuts.error.reserved_or_conflict");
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
      const message = error ?? t("settings.shortcuts.error.reserved_or_conflict");
      recordingId.set(null);
      model.shortcutRecording.set(false);
      shortcutError.set(message);
      model.toast(message, undefined, "danger");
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
      title: t("settings.shortcuts.confirm_reset_title"),
      body: t("settings.shortcuts.confirm_reset_body"),
      confirmLabel: t("settings.shortcuts.restore_defaults"),
      onConfirm: () => {
        model.resetShortcuts();
        model.toast(t("settings.shortcuts.restored_toast"));
      },
    });
  };

  const saveKey = (profile: ProfileInfo) => {
    const key = apiKey().trim();
    if (!key) {
      model.toast(t("settings.models.api_key.paste_first"), undefined, "danger");
      return;
    }
    if (profile.oauth) {
      model.toast(t("settings.models.api_key.oauth_rejected"), undefined, "danger");
      return;
    }
    if (
      showResult(
        model.client.saveApiKey(profile.name, key),
        t("settings.models.api_key.save_error"),
        t("settings.models.api_key.saved", { name: profile.label }),
      )
    ) {
      apiKey.set("");
      model.client.loadModels(profile.name);
      model.refresh();
    }
  };

  const removeKey = (profile: ProfileInfo) => {
    if (!model.client.saveConnection) {
      model.toast(t("settings.models.api_key.remove_unavailable"), undefined, "danger");
      return;
    }
    const raw = model.client.saveConnection(
      profile.name,
      JSON.stringify(profileConfig(profile)),
      null,
      true,
      false,
    );
    if (
      showResult(
        raw,
        t("settings.models.api_key.remove_error"),
        t("settings.models.api_key.removed"),
      )
    ) {
      model.client.loadModels(profile.name);
      model.refresh();
    }
  };

  const signIn = (profile: ProfileInfo) => {
    if (!model.client.startOauth(false)) {
      model.toast(
        localizeHostMessage(snapshot().oauth.error, t("settings.models.oauth.start_error")),
        undefined,
        "danger",
      );
      return;
    }
    model.refresh();
  };

  const signOut = (profile: ProfileInfo) => {
    showResult(
      model.client.signOut(profile.name),
      t("settings.models.oauth.sign_out_error"),
      t("settings.models.oauth.signed_out", { name: profile.label }),
    );
  };

  const makeDefault = (profile: ProfileInfo) => {
    showResult(
      model.client.setDefaultConnection(profile.name),
      t("settings.models.profile.make_default_error"),
      t("settings.models.profile.now_default", { name: profile.label }),
    );
    reloadSettings();
  };

  const setDefaultModel = (profile: ProfileInfo, modelId: string) => {
    const id = modelId.trim();
    if (!id) {
      model.toast(t("settings.models.default_model.enter_model"), undefined, "danger");
      return;
    }
    const ok = showResult(
      model.client.setDefaultModel(profile.name, id),
      t("settings.models.default_model.set_error"),
      t("settings.models.default_model.set_success", { model: id, name: profile.label }),
    );
    if (ok && snapshot().activeId && snapshot().connection === profile.name) {
      showResult(
        model.client.selectModel(profile.name, id),
        t("settings.models.default_model.switch_error"),
        t("settings.models.default_model.switched", { model: id }),
      );
    }
  };

  const useModelNow = (profile: ProfileInfo, modelId: string) => {
    showResult(
      model.client.selectModel(profile.name, modelId),
      t("settings.models.default_model.switch_error"),
      t("settings.models.default_model.switched", { model: modelId }),
    );
  };

  const saveProfilePatch = (
    profile: ProfileInfo,
    patch: Record<string, unknown>,
    success: string,
  ) => {
    if (!model.client.saveConnection) {
      model.toast(t("settings.models.connection.save_unavailable"), undefined, "danger");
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
    return showResult(raw, t("settings.models.connection.save_error"), success);
  };

  const refreshProfileModels = (profile: ProfileInfo) => {
    const started = model.client.loadModels(profile.name);
    model.refresh();
    if (!started) {
      model.toast(t("settings.models.probe.request_error"), undefined, "danger");
    }
  };

  const deleteConnection = (profile: ProfileInfo) => {
    model.confirm({
      title: t("settings.models.connection.delete_confirm_title"),
      body: t("settings.models.connection.delete_confirm_body"),
      confirmLabel: t("settings.models.connection.delete_label"),
      danger: true,
      onConfirm: () => {
        if (!model.client.deleteConnection) {
          model.toast(t("settings.models.connection.delete_unavailable"), undefined, "danger");
          return;
        }
        if (
          showResult(
            model.client.deleteConnection(profile.name, true),
            t("settings.models.connection.delete_error"),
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

  const profileCatalogState = (profile: ProfileInfo): ProbeProfileCatalog => {
    const current = snapshot();
    const key = profile.name;
    const stored = current.modelProbes?.[key];
    const request = probeRequests()[key] ?? 0;
    let probe: ModelProbe | null = null;
    if (stored && request > 0 && stored.request === request) {
      if (modelsAdvanced() === key) {
        const plan = advancedProbePlan(key, profile.credentialReady || profile.oauth);
        if (plan.hint === null && plan.draft !== null && probeExpected()[key] === plan.signature) {
          probe = stored;
        }
      } else {
        probe = stored;
      }
    }
    if (probe) {
      return {
        source: "probe",
        loading: probe.loading,
        models: probe.models,
        error: probe.error,
      };
    }
    const catalog = current.models;
    if (catalog.connection === key) {
      return {
        source: "catalog",
        loading: catalog.loading,
        models: catalog.models,
        error: catalog.error,
      };
    }
    return { source: "none", loading: false, models: [], error: null };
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
      ...profileCatalogState(profile).models.map((entry) => entry.id),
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
      return t("settings.models.list.reason_empty");
    }
    if (names.length > 1000) {
      return t("settings.models.list.reason_too_many", { count: names.length });
    }
    if (names.some((name) => name.length > 1000)) {
      return t("settings.models.list.reason_id_length");
    }
    if (JSON.stringify(names).length > 100000) {
      return t("settings.models.list.reason_too_large");
    }
    return null;
  };

  const saveModelList = (profile: ProfileInfo) => {
    if (!model.client.setConnectionModels) {
      model.toast(t("settings.models.list.save_unavailable"), undefined, "danger");
      return;
    }
    const names = modelListSelection(profile);
    if (
      showResult(
        model.client.setConnectionModels(profile.name, names),
        t("settings.models.list.save_error"),
        t("settings.models.list.saved"),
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
      model.toast(t("settings.models.list.save_unavailable"), undefined, "danger");
      return;
    }
    if (
      showResult(
        model.client.setConnectionModels(profile.name, []),
        t("settings.models.list.clear_error"),
        t("settings.models.list.cleared"),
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
    advCredentialReady.set(profile.credentialReady || profile.oauth);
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
        errors.push(t("settings.general.advanced.whole_number_error", { label, min, max }));
        return null;
      }
      return value;
    };
    const base = advBase().trim();
    const modelId = advModel().trim();
    const env = advKeyEnv().trim();
    const key = advKey().trim();
    if (!base || !/^https?:\/\/\S+$/i.test(base)) {
      errors.push(t("settings.models.connection.base_url_invalid"));
    }
    if (!modelId) {
      errors.push(t("settings.models.connection.model_required"));
    }
    if (key && advRemoveKey()) {
      errors.push(t("settings.models.connection.key_conflict"));
    }
    if ((key || env) && env && !/^[A-Z_][A-Z0-9_]{0,100}$/.test(env)) {
      errors.push(t("settings.models.connection.key_env_format"));
    }
    let headers: Record<string, string> = {};
    const headersText = advHeaders().trim();
    if (headersText.length > 0) {
      try {
        const parsed = JSON.parse(headersText) as unknown;
        if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
          errors.push(t("settings.models.connection.headers_object_error"));
        } else {
          for (const [header, value] of Object.entries(parsed as Record<string, unknown>)) {
            if (typeof value !== "string") {
              errors.push(t("settings.models.connection.headers_object_error"));
              break;
            }
            headers[header] = value;
          }
        }
      } catch {
        errors.push(t("settings.models.connection.headers_json_error"));
      }
    }
    let requestExtra: unknown = null;
    const extraText = advRequestExtra().trim();
    if (extraText.length > 0) {
      try {
        const parsed = JSON.parse(extraText) as unknown;
        if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
          errors.push(t("settings.models.connection.extra_object_error"));
        } else {
          requestExtra = parsed;
        }
      } catch {
        errors.push(t("settings.models.connection.extra_json_error"));
      }
    }
    const config = {
      provider: advProvider(),
      apiBase: base,
      model: modelId,
      apiKeyEnv: env || null,
      reasoningEffort: advReasoning().trim() || null,
      maxOutputTokens: parseOptional(
        advMaxOut(),
        t("settings.models.field.max_output_tokens_label"),
        0,
        10_000_000,
      ),
      requestTimeoutS: parseOptional(
        advReqTimeout(),
        t("settings.models.field.request_timeout_label"),
        0,
        86_400,
      ),
      streamTimeoutS: parseOptional(
        advStreamTimeout(),
        t("settings.models.field.stream_timeout_label"),
        0,
        86_400,
      ),
      streamIdleTimeoutMs: parseOptional(
        advStreamIdle(),
        t("settings.models.field.stream_idle_timeout_label"),
        0,
        3_600_000,
      ),
      contextWindow: parseOptional(
        advContext(),
        t("settings.models.field.context_window_label"),
        0,
        100_000_000,
      ),
      requestMaxRetries: parseOptional(
        connReqRetries(),
        t("settings.general.request_max_retries.label"),
        0,
        100,
      ),
      streamMaxRetries: parseOptional(
        connStreamRetries(),
        t("settings.general.stream_max_retries.label"),
        0,
        100,
      ),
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
      model.toast(t("settings.models.connection.save_unavailable"), undefined, "danger");
      return;
    }
    const raw = model.client.saveConnection(
      profile.name,
      JSON.stringify(config),
      key || null,
      advRemoveKey(),
      advMakeDefault(),
    );
    if (showResult(raw, t("settings.models.connection.save_error"))) {
      advConnError.set(null);
      advKey.set("");
      advRemoveKey.set(false);
      reloadSettings();
      modelsAdvanced.set(null);
      expandedProfile.set(profile.name);
      model.client.loadModels(profile.name);
      model.refresh();
    } else {
      const result = parseActionResult(raw);
      if (!result.ok) {
        advConnError.set(localizeHostMessage(result.error, t("settings.models.connection.save_error")));
      }
    }
  };

  const tileHint = (preset: ConnPreset): string => {
    if (preset.id === "chatgpt") {
      return t("settings.models.connection.hint_oauth");
    }
    if (preset.id === "custom") {
      return t("settings.models.connection.hint_custom");
    }
    if (preset.id === "ollama" || preset.id === "lmstudio") {
      return t("settings.models.connection.hint_local");
    }
    return t(preset.hintKey);
  };

  const beginAddConnection = (preset: ConnPreset) => {
    addingPick.set(false);
    addingPreset.set(preset.id);
    addProbeSeq.update((value) => value + 1);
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
      const message = t("settings.models.connection.name_required");
      addError.set(message);
      model.toast(message, undefined, "danger");
      return;
    }
    if (!/^[A-Za-z0-9_-]+$/.test(name)) {
      const message = t("settings.models.connection.name_chars");
      addError.set(message);
      model.toast(message, undefined, "danger");
      return;
    }
    if (!base || !/^https?:\/\/\S+$/i.test(base)) {
      const message = t("settings.models.connection.base_url_invalid");
      addError.set(message);
      model.toast(message, undefined, "danger");
      return;
    }
    if (!modelId) {
      const message = t("settings.models.connection.model_required");
      addError.set(message);
      model.toast(message, undefined, "danger");
      return;
    }
    if (key && env && !/^[A-Z_][A-Z0-9_]{0,100}$/.test(env)) {
      const message = t("settings.models.connection.key_env_format");
      addError.set(message);
      model.toast(message, undefined, "danger");
      return;
    }
    if (!model.client.saveConnection) {
      const message = t("settings.models.connection.save_unavailable");
      addError.set(message);
      model.toast(message, undefined, "danger");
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
    if (
      showResult(
        raw,
        t("settings.models.connection.save_error"),
        t("settings.models.connection.added"),
      )
    ) {
      addError.set(null);
      addingPreset.set(null);
      addingPick.set(false);
      expandedProfile.set(name);
      listDraft.set(null);
      listFilter.set("");
      listAdd.set("");
      reloadSettings();
      model.client.loadModels(name);
      model.refresh();
    } else {
      const result = parseActionResult(raw);
      if (!result.ok) {
        addError.set(
          localizeHostMessage(result.error, t("settings.models.connection.save_error")),
        );
      }
    }
  };

  const restoreTrash = (item: TrashEntryRow) => {
    if (!model.client.restoreTrash) {
      model.toast(t("settings.trash.restore_unavailable"), undefined, "danger");
      return;
    }
    const raw = model.client.restoreTrash(item.id);
    const result = parseActionResult(raw);
    if (!result.ok) {
      model.toast(
        localizeHostMessage(result.error, t("settings.trash.restore_error")),
        undefined,
        "danger",
      );
      return;
    }
    const parsed = parseJson<{ id?: string } | null>(raw, null);
    const restoredId = parsed?.id ?? item.id;
    loadTrash();
    model.refresh();
    localTick.update((value) => value + 1);
    model.toast(t("settings.trash.restored"));
    model.selectSession(restoredId);
  };

  const cleanupWorkspace = (item: WorkspaceRow) => {
    if (!item.removable) {
      return;
    }
    if (!model.client.removeWorkspace) {
      model.toast(t("settings.workspaces.unavailable"), undefined, "danger");
      return;
    }
    model.prompt({
      title: t("settings.workspaces.cleanup.title"),
      body: t("settings.workspaces.cleanup.body", { id: item.id }),
      placeholder: item.id,
      confirmLabel: t("settings.workspaces.cleanup.confirm_label"),
      onConfirm: (value) => {
        const typed = value.trim();
        if (typed !== item.id) {
          model.toast(t("settings.workspaces.cleanup.mismatch"), undefined, "danger");
          return;
        }
        const result = parseActionResult(model.client.removeWorkspace!(item.id, typed));
        if (!result.ok) {
          model.toast(
            localizeHostMessage(result.error, t("settings.workspaces.cleanup.error")),
            undefined,
            "danger",
          );
          return;
        }
        model.toast(result.message ?? t("settings.workspaces.cleanup.done"));
        loadWorkspaces();
      },
    });
  };

  const pickWorkspaceDestination = async (): Promise<string | null> => {
    try {
      const raw = await Promise.resolve(model.client.chooseFolder(""));
      const parsed = parseActionResult(raw);
      if (!parsed.ok) {
        model.toast(
          localizeHostMessage(parsed.error, t("settings.workspaces.transfer.choose_error")),
          undefined,
          "danger",
        );
        return null;
      }
      if (parsed.cancelled || !parsed.cwd) {
        return null;
      }
      return parsed.cwd;
    } catch (error) {
      model.toast(
        localizeHostMessage(
          error instanceof Error ? error.message : String(error),
          t("settings.workspaces.transfer.choose_error"),
        ),
        undefined,
        "danger",
      );
      return null;
    }
  };

  const transferWorkspace = (item: WorkspaceRow, mode: "copy" | "move") => {
    if (!model.client.transferWorkspace) {
      model.toast(t("settings.workspaces.unavailable"), undefined, "danger");
      return;
    }
    if (mode === "move" && !item.canMove) {
      return;
    }
    void pickWorkspaceDestination().then((destination) => {
      if (!destination) {
        return;
      }
      model.confirm({
        title: t(
          mode === "move"
            ? "settings.workspaces.transfer.move_title"
            : "settings.workspaces.transfer.copy_title",
        ),
        body: t(
          mode === "move"
            ? "settings.workspaces.transfer.move_body"
            : "settings.workspaces.transfer.copy_body",
          { path: item.path, destination },
        ),
        confirmLabel: t(
          mode === "move"
            ? "settings.workspaces.transfer.move_confirm"
            : "settings.workspaces.transfer.copy_confirm",
        ),
        danger: mode === "move",
        onConfirm: () => {
          const raw = model.client.transferWorkspace!(
            item.id,
            destination,
            mode,
            mode === "move",
          );
          const result = parseActionResult(raw);
          if (!result.ok) {
            model.toast(
              localizeHostMessage(result.error, t("settings.workspaces.transfer.error")),
              undefined,
              "danger",
            );
            return;
          }
          model.toast(
            t(
              mode === "move"
                ? "settings.workspaces.transfer.moved"
                : "settings.workspaces.transfer.copied",
              { destination },
            ),
          );
          loadWorkspaces();
          void model
            .addProject(destination)
            .then(() => model.newChat(destination))
            .catch(() => {});
        },
      });
    });
  };

  const openWorkspaceOwner = (owner: WorkspaceOwnerRow) => {
    if (owner.trashed) {
      setPage("trash");
      return;
    }
    close();
    model.selectSession(owner.id);
  };

  const purgeTrash = (item: TrashEntryRow) => {
    model.confirm({
      title: t("settings.trash.purge_confirm_title"),
      body: item.title || item.id,
      details: item.cwd || undefined,
      confirmLabel: t("settings.trash.purge_confirm_label"),
      danger: true,
      onConfirm: () => {
        if (!model.client.purgeTrash) {
          model.toast(t("settings.trash.purge_unavailable"), undefined, "danger");
          return;
        }
        if (
          showResult(
            model.client.purgeTrash(item.id),
            t("settings.trash.purge_error"),
            t("settings.trash.purged"),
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
          error: t("settings.mcp.check_unavailable"),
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
          error: localizeHostMessage(parsed?.error, t("settings.mcp.check_error")),
          message: parsed?.message ? localizeHostMessage(parsed.message) : null,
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
        message: parsed.message ? localizeHostMessage(parsed.message) : null,
      },
    });
  };

  const addMcpServer = (replace: boolean) => {
    const name = mcpName().trim();
    const target = mcpTarget().trim();
    const pairs = mcpPairs().trim();
    if (!name || !target) {
      const message = t("settings.mcp.form_required");
      mcpFormError.set(message);
      model.toast(message, undefined, "danger");
      return;
    }
    if (!model.client.addMcpServer) {
      const message = t("settings.mcp.add_unavailable");
      mcpFormError.set(message);
      model.toast(message, undefined, "danger");
      return;
    }
    const raw = model.client.addMcpServer(name, target, pairs, replace);
    if (
      showResult(
        raw,
        t("settings.mcp.add_error"),
        t("settings.mcp.added", { name }),
      )
    ) {
      mcpName.set("");
      mcpTarget.set("");
      mcpPairs.set("");
      mcpFormError.set(null);
      loadMcp();
    } else {
      const result = parseActionResult(raw);
      if (!result.ok) {
        mcpFormError.set(localizeHostMessage(result.error, t("settings.mcp.add_error")));
      }
    }
  };

  const submitMcpServer = () => {
    const name = mcpName().trim();
    const target = mcpTarget().trim();
    if (!name || !target) {
      const message = t("settings.mcp.form_required");
      mcpFormError.set(message);
      model.toast(message, undefined, "danger");
      return;
    }
    const exists = mcpItems().some((server) => server.name === name);
    if (exists) {
      model.confirm({
        title: t("settings.mcp.replace_confirm_title", { name }),
        body: t("settings.mcp.replace_confirm_body", { name }),
        confirmLabel: t("settings.common.replace"),
        danger: true,
        onConfirm: () => addMcpServer(true),
      });
      return;
    }
    addMcpServer(false);
  };

  const removeMcpServer = (server: McpServerRow) => {
    model.confirm({
      title: t("settings.mcp.remove_confirm_title", { name: server.name }),
      body: t("settings.mcp.remove_confirm_body", { name: server.name }),
      confirmLabel: t("settings.common.remove"),
      danger: true,
      onConfirm: () => {
        if (!model.client.removeMcpServer) {
          model.toast(t("settings.mcp.remove_unavailable"), undefined, "danger");
          return;
        }
        if (
          showResult(
            model.client.removeMcpServer(server.name),
            t("settings.mcp.remove_error"),
            t("settings.mcp.removed", { name: server.name }),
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
      return t("settings.skills.name_required");
    }
    if (!/^[A-Za-z0-9-]+$/.test(name)) {
      return t("settings.skills.name_chars");
    }
    if (text.length > MAX_SKILL_BYTES) {
      return t("settings.skills.file_too_large");
    }
    return null;
  };

  const saveSkillText = (name: string, text: string, replace: boolean, success: string) => {
    if (!model.client.saveSkill) {
      const message = t("settings.skills.save_unavailable");
      skillError.set(message);
      model.toast(message, undefined, "danger");
      return false;
    }
    const raw = model.client.saveSkill(name, text, replace);
    const result = parseActionResult(raw);
    if (!result.ok) {
      const message = localizeHostMessage(result.error, t("settings.skills.save_error"));
      skillError.set(message);
      model.toast(message, undefined, "danger");
      return false;
    }
    model.refresh();
    localTick.update((value) => value + 1);
    reloadSettings();
    model.toast(success || localizeHostMessage(result.message, t("settings.skills.saved")));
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
        title: t("settings.skills.replace_confirm_title"),
        body: t("settings.skills.replace_confirm_body"),
        confirmLabel: t("settings.common.replace"),
        danger: true,
        onConfirm: () => {
          if (saveSkillText(name, text, true, t("settings.skills.saved"))) {
            closeSkillEditor();
          }
        },
      });
      return;
    }
    if (saveSkillText(name, text, editing || exists, t("settings.skills.saved"))) {
      closeSkillEditor();
    }
  };

  const removeSkill = (skill: SkillRow | null, fromEditor: boolean) => {
    const path = skill?.path ?? skillEditingPath();
    const name = skill?.name ?? skillEditingName() ?? skillNameInput().trim();
    if (!path) {
      skillError.set(t("settings.skills.choose_to_remove"));
      return;
    }
    model.confirm({
      title: t("settings.skills.remove_confirm_title"),
      body: name || path,
      confirmLabel: t("settings.common.remove"),
      danger: true,
      onConfirm: () => {
        if (!model.client.removeSkill) {
          const message = t("settings.skills.remove_unavailable");
          skillError.set(message);
          model.toast(message, undefined, "danger");
          return;
        }
        const raw = model.client.removeSkill(path);
        const result = parseActionResult(raw);
        if (!result.ok) {
          const message = localizeHostMessage(result.error, t("settings.skills.remove_error"));
          skillError.set(message);
          model.toast(message, undefined, "danger");
          return;
        }
        model.refresh();
        localTick.update((value) => value + 1);
        reloadSettings();
        model.toast(localizeHostMessage(result.message, t("settings.skills.removed")));
        if (fromEditor) {
          closeSkillEditor();
        }
      },
    });
  };

  const importSkill = () => {
    if (!model.client.saveSkill) {
      const message = t("settings.skills.save_unavailable");
      skillError.set(message);
      model.toast(message, undefined, "danger");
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
          const message = t("settings.skills.file_too_large");
          skillError.set(message);
          model.toast(message, undefined, "danger");
          return;
        }
        if (!first.file) {
          const message = t("settings.skills.file_read_error");
          skillError.set(message);
          model.toast(message, undefined, "danger");
          return;
        }
        const text = await first.file.text();
        if (text.length > MAX_SKILL_BYTES) {
          const message = t("settings.skills.file_too_large");
          skillError.set(message);
          model.toast(message, undefined, "danger");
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
          model.toast(t("settings.skills.imported"));
          return;
        }
        const rawMessage = result.error ?? t("settings.skills.import_error");
        if (/exists|already/i.test(rawMessage)) {
          model.confirm({
            title: t("settings.skills.replace_confirm_title"),
            body: t("settings.skills.replace_confirm_body"),
            confirmLabel: t("settings.common.replace"),
            danger: true,
            onConfirm: () =>
              saveSkillText(name, text, true, t("settings.skills.saved")),
          });
        } else {
          const message = localizeHostMessage(rawMessage, t("settings.skills.import_error"));
          skillError.set(message);
          model.toast(message, undefined, "danger");
        }
      })
      .catch((error) => {
        const message =
          error instanceof Error
            ? localizeHostMessage(error.message, t("settings.skills.import_error"))
            : t("settings.skills.import_error");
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
      model.toast(
        result.message
          ? localizeHostMessage(result.message)
          : result.path
            ? t("settings.about.diagnostics.exported_to", { path: result.path })
            : t("settings.about.diagnostics.exported"),
      );
    } else {
      model.toast(
        localizeHostMessage(result.error, t("settings.about.diagnostics.export_error")),
        undefined,
        "danger",
      );
    }
  };

  const copyDiagnostics = () => {
    const current = snapshot();
    const paths = info();
    const healthRaw = model.client.serviceHealth
      ? parseJson<ServiceHealthRow | null>(model.client.serviceHealth(), null)
      : null;
    const roots = [paths?.home, paths?.dataDir].filter(
      (value): value is string => typeof value === "string" && value.length > 0,
    );
    const payload = maskPaths(
      {
        version: appInfo().version,
        recovery: current.recovery,
        inbox: current.inbox,
        health: healthRaw,
        settings: paths,
      },
      roots,
    );
    copy(JSON.stringify(payload, null, 2), t("settings.about.diagnostics.copied"));
  };

  const openDataDir = () => {
    if (!model.client.openDataDir()) {
      model.toast(t("settings.about.open_data_error"), undefined, "danger");
    }
  };

  const openPath = (path: string) => {
    if (!path) {
      return;
    }
    void Promise.resolve(openUrl(`file://${path}`)).catch(() =>
      model.toast(t("settings.about.open_location_error"), undefined, "danger"),
    );
  };

  const performRecover = () => {
    recoveryCardState.set("recovering");
    recoveryCardError.set(null);
    recoveryCardLabel.set(null);
    const raw = model.client.recoverFromBackup();
    const result = parseActionResult(raw);
    reloadSettings();
    model.refresh();
    localTick.update((value) => value + 1);
    if (!result.ok) {
      const message = localizeHostMessage(result.error, t("settings.about.backup.error"));
      recoveryCardState.set("failed");
      recoveryCardError.set(message);
      model.toast(message, undefined, "danger");
      return;
    }
    recoveryCardState.set("recovered");
    recoveryCardLabel.set(result.message ?? t("settings.about.backup.recovered"));
    model.toast(result.message ?? t("settings.about.backup.recovered"));
  };

  const recover = () => {
    model.confirm({
      title: t("settings.about.backup.confirm_title"),
      body: t("settings.about.backup.confirm_body"),
      confirmLabel: t("settings.about.backup.confirm_label"),
      onConfirm: performRecover,
    });
  };

  const applyResetConfig = () => {
    if (!model.client.resetConfig) {
      model.toast(t("settings.about.reset.unavailable"), undefined, "danger");
      return;
    }
    recoveryCardState.set("recovering");
    recoveryCardError.set(null);
    recoveryCardLabel.set(null);
    const raw = model.client.resetConfig();
    const result = parseActionResult(raw);
    reloadSettings();
    model.refresh();
    localTick.update((value) => value + 1);
    if (!result.ok) {
      const message = localizeHostMessage(result.error, t("settings.about.reset.error"));
      recoveryCardState.set("failed");
      recoveryCardError.set(message);
      model.toast(message, undefined, "danger");
      return;
    }
    recoveryCardState.set("recovered");
    recoveryCardLabel.set(result.message ?? t("settings.about.reset.done"));
    model.toast(result.message ?? t("settings.about.reset.done"));
  };

  const recoveryView = (): RecoveryView | null => {
    const current = snapshot().recovery;
    const state = recoveryCardState();
    if (!current.available) {
      return null;
    }
    if (!current.needsRecovery && state === null) {
      return null;
    }
    const tone =
      current.tone ?? (current.needsRecovery ? "warning" : undefined);
    return {
      state: state ?? "idle",
      tone,
      title:
        current.title ||
        (current.needsRecovery
          ? t("settings.about.recovery.needed")
          : t("settings.about.recovery.healthy")),
      detail: current.detail || current.reason || "",
      summary: current.summary.map((item) => ({
        label: localizeHostMessage(item.label),
        value: localizeHostMessage(item.value),
      })),
      backupAvailable: current.needsRecovery && current.backupAvailable,
      backupReason: current.backupReason,
      dataDirAvailable: current.dataDirAvailable,
      diagnosticsAvailable: current.diagnosticsAvailable,
      error: state === "failed" ? recoveryCardError() : null,
      recoveredLabel:
        state === "recovered"
          ? recoveryCardLabel() ?? t("settings.about.recovery.healthy")
          : null,
    };
  };

  const contextRows = (details: ContextDetailsRow | null) => {
    if (!details) {
      return [];
    }
    return [
      { label: t("settings.context.row.system"), tokens: details.breakdown.systemTokens },
      { label: t("settings.context.row.tool_schemas"), tokens: details.breakdown.toolSchemaTokens },
      { label: t("settings.context.row.tool_results"), tokens: details.breakdown.toolResultTokens },
      { label: t("settings.context.row.messages"), tokens: details.breakdown.messageTokens },
      { label: t("settings.context.row.images"), tokens: details.breakdown.imageTokens ?? 0 },
    ];
  };

  const renderGeneral = () => {
    const current = info();
    const hasSession = Boolean(model.activeId());
    const scopeOptions = hasSession
      ? [
          { value: "current", title: t("settings.general.scope.current_and_new") },
          { value: "defaults", title: t("settings.general.scope.new_only") },
        ]
      : [{ value: "defaults", title: t("settings.general.scope.new_only") }];
    const editorOptions = EDITORS.map((entry) => ({
      value: entry.value,
      title: t(entry.titleKey),
    }));
    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <Section title={t("settings.general.section.conversation")} icon="inbox">
          <SettingRow
            label={t("settings.general.progress_updates.label")}
            detail={t("settings.general.progress_updates.description")}
          >
            <Switch
              checked={model.progressUpdates()}
              accessibilityLabel={t("settings.general.progress_updates.label")}
              onCheckedChange={(event) => changeProgressUpdates(event.checked)}
            />
          </SettingRow>
          <SettingRow label={t("settings.general.progress_updates.scope_label")}>
            <NativeSelect
              options={scopeOptions}
              value={progressScope()}
              accessibilityLabel={t("settings.general.progress_updates.scope_label")}
              size="sm"
              onChange={(event) => changeScope("progress", event.value)}
            />
          </SettingRow>
          <SettingRow
            label={t("settings.general.next_question.label")}
            detail={t("settings.general.next_question.description")}
          >
            <Switch
              checked={model.nextQuestion()}
              accessibilityLabel={t("settings.general.next_question.label")}
              onCheckedChange={(event) => changeNextQuestion(event.checked)}
            />
          </SettingRow>
          <SettingRow label={t("settings.general.next_question.scope_label")}>
            <NativeSelect
              options={scopeOptions}
              value={nextScope()}
              accessibilityLabel={t("settings.general.next_question.scope_label")}
              size="sm"
              onChange={(event) => changeScope("next", event.value)}
            />
          </SettingRow>
          <SettingRow
            label={t("settings.general.open_files.label")}
            detail={t("settings.general.open_files.description")}
          >
            <NativeSelect
              options={editorOptions}
              value={editor()}
              accessibilityLabel={t("settings.general.open_files.label")}
              size="sm"
              onChange={(event) => selectEditor(event.value)}
            />
          </SettingRow>
          <SettingRow
            label={t("settings.general.approval_policy.label")}
            detail={t("settings.general.approval_policy.description")}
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
              <ToggleGroupItem
                value="allow_all"
                label={t("settings.tools.approval_policy.option_allow_all")}
              />
              <ToggleGroupItem
                value="dangerous"
                label={t("settings.general.approval_policy.option_dangerous")}
              />
              <ToggleGroupItem
                value="ask"
                label={t("settings.general.approval_policy.option_ask")}
              />
            </ToggleGroup>
          </SettingRow>
          <SettingRow
            label={t("settings.general.max_cost.label")}
            detail={t("settings.general.max_cost.description")}
          >
            <Input
              value={maxCost()}
              placeholder={t("settings.general.max_cost.placeholder")}
              accessibilityLabel={t("settings.general.max_cost.accessibility")}
              autoCorrect={false}
              submitBehavior="submit"
              class="h-8 w-28 text-right"
              onChange={(event) => maxCost.set(event.value)}
              onSubmit={saveMaxCost}
            />
            <Button
              label={t("settings.common.save")}
              icon="save"
              variant="outline"
              size="xs"
              onPress={saveMaxCost}
            />
          </SettingRow>
        </Section>
        <Section title={t("settings.general.section.notifications")} icon="bell">
          <SettingRow
            label={t("settings.general.notifications.ready_label")}
            detail={t("settings.general.notifications.ready_description")}
          >
            <Switch
              checked={model.notifyEnabled()}
              accessibilityLabel={t("settings.general.notifications.ready_label")}
              onCheckedChange={(event) => changeNotify(event.checked)}
            />
          </SettingRow>
        </Section>
        <If when={notifyError() !== null}>
          <Text class="font-mono text-meta text-destructive">{notifyError() ?? ""}</Text>
        </If>
        <Section title={t("settings.general.section.vision")} icon="eye">
          <SettingRow
            label={t("settings.general.image_input.label")}
            detail={t("settings.general.image_input.description")}
          />
        </Section>
        <Section title={t("settings.general.section.commands_network")} icon="terminal">
          <View class="flex w-full min-w-0 flex-col border-b border-border p-3">
            <View
              role="button"
              focusable
              accessibilityLabel={t("settings.general.section.commands_network")}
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
              <Text class="font-mono text-meta font-bold text-foreground">
                {t("settings.general.section.commands_network")}
              </Text>
            </View>
            <Text class="mt-1 font-mono text-body leading-relaxed text-muted-foreground">
              {t("settings.general.commands_network.description")}
            </Text>
          </View>
          <If when={showLimits()}>
            <SettingRow
              label={t("settings.general.bash_timeout.label")}
              detail={t("settings.general.bash_timeout.description")}
            >
              <Input
                value={advBash()}
                placeholder={t("settings.common.auto")}
                accessibilityLabel={t("settings.general.bash_timeout.label")}
                autoCorrect={false}
                class="h-8 w-24 text-right"
                onChange={(event) => advBash.set(event.value)}
              />
              <Text class="font-mono text-meta text-muted-foreground">s</Text>
            </SettingRow>
            <SettingRow
              label={t("settings.general.request_max_retries.label")}
              detail={t("settings.general.request_max_retries.description")}
            >
              <Input
                value={advReqRetries()}
                accessibilityLabel={t("settings.general.request_max_retries.label")}
                autoCorrect={false}
                class="h-8 w-24 text-right"
                onChange={(event) => advReqRetries.set(event.value)}
              />
            </SettingRow>
            <SettingRow
              label={t("settings.general.stream_max_retries.label")}
              detail={t("settings.general.stream_max_retries.description")}
            >
              <Input
                value={advStreamRetries()}
                accessibilityLabel={t("settings.general.stream_max_retries.label")}
                autoCorrect={false}
                class="h-8 w-24 text-right"
                onChange={(event) => advStreamRetries.set(event.value)}
              />
            </SettingRow>
            <SettingRow
              label={t("settings.general.stream_idle_timeout_ms.label")}
              detail={t("settings.general.stream_idle_timeout_ms.description")}
            >
              <Input
                value={advIdle()}
                accessibilityLabel={t("settings.general.stream_idle_timeout_ms.label")}
                autoCorrect={false}
                class="h-8 w-32 text-right"
                onChange={(event) => advIdle.set(event.value)}
              />
              <Text class="font-mono text-meta text-muted-foreground">ms</Text>
            </SettingRow>
            <SettingRow
              label={t("settings.general.retry_budget.label")}
              detail={t("settings.general.retry_budget.description")}
            >
              <Input
                value={advBudget()}
                placeholder={t("settings.common.auto")}
                accessibilityLabel={t("settings.general.retry_budget.label")}
                autoCorrect={false}
                class="h-8 w-24 text-right"
                onChange={(event) => advBudget.set(event.value)}
              />
              <Text class="font-mono text-meta text-muted-foreground">s</Text>
            </SettingRow>
            <SettingRow
              label={t("settings.general.wait_network.label")}
              detail={t("settings.general.wait_network.description")}
            >
              <Switch
                checked={advUnbounded()}
                accessibilityLabel={t("settings.general.wait_network.accessibility")}
                onCheckedChange={(event) => advUnbounded.set(event.checked)}
              />
            </SettingRow>
            <View class="flex w-full min-w-0 flex-col gap-2 border-b border-border p-3 last:border-b-0">
              <Text class="font-mono text-meta font-bold text-foreground">
                {t("settings.general.shell_policy.label")}
              </Text>
              <Text class="font-mono text-body leading-relaxed text-muted-foreground">
                {t("settings.general.shell_policy.description")}
              </Text>
              <Textarea
                value={advShellPolicy()}
                placeholder='{ "inherit": "all" }'
                accessibilityLabel={t("settings.general.shell_policy.label")}
                autoCorrect={false}
                class="min-h-30 w-full"
                onChange={(event) => advShellPolicy.set(event.value)}
              />
            </View>
            <If when={advError() !== null}>
              <View class="w-full border-b border-border bg-background px-3 py-2">
                <Text class="font-mono text-meta text-destructive">{advError() ?? ""}</Text>
              </View>
            </If>
            <View class="flex w-full flex-row items-center justify-between gap-2 p-3">
              <Text class="font-mono text-meta text-muted-foreground">
                {t("settings.general.commands_network.used_by_new")}
              </Text>
              <Button
                label={t("settings.common.save")}
                icon="save"
                variant="outline"
                size="xs"
                onPress={saveAdvancedSettings}
              />
            </View>
          </If>
        </Section>
        <If when={current !== null}>
          <Text class="font-mono text-meta text-muted-foreground">
            {t("settings.general.configuration.line", {
              path: current?.configPath ?? t("settings.general.configuration.unavailable"),
            })}
          </Text>
        </If>
      </View>
    );
  };

  const renderAppearance = () => {
    const current = model.appearance();
    const sizes = Array.from(new Set([...FONT_SIZES, current.size])).sort((left, right) => left - right);
    const terminal = platform.idiom === "terminal";
    const scaleAvailable = renderScaleSupported();
    const scaleEditable = !terminal && scaleAvailable;
    const scalePercent = renderScalePercent(current.renderScale);
    const scaleOptions = Array.from(
      new Set([...RENDER_SCALE_PRESETS.map((value) => Math.round(value * 100)), scalePercent]),
    )
      .sort((left, right) => left - right)
      .map((value) => ({ value: String(value), title: `${value}%` }));
    const fontPresetValue = () => {
      const id = fontPresetId(model.appearance().fontFamily);
      return fontCustomMode() || id === CUSTOM_FONT_PRESET_ID ? CUSTOM_FONT_PRESET_ID : id;
    };
    const customFontValue = () => {
      const family = model.appearance().fontFamily;
      if (fontCustomMode()) {
        return fontDraft();
      }
      return fontPresetId(family) === CUSTOM_FONT_PRESET_ID ? family : "";
    };
    const fontLabel = (family: string): string => {
      if (!family) {
        return t(FONT_PRESETS[0].labelKey);
      }
      const preset = FONT_PRESETS.find((option) => option.family === family);
      return preset ? t(preset.labelKey) : family;
    };
    const fontErrorMessage = (error: FontFamilyError): string => {
      if (error === "empty") {
        return t("settings.appearance.text.font_error_empty");
      }
      if (error === "too_long") {
        return t("settings.appearance.text.font_error_too_long");
      }
      return t("settings.appearance.text.font_error_invalid");
    };
    const selectFontPreset = (id: string) => {
      fontError.set(null);
      if (id === CUSTOM_FONT_PRESET_ID) {
        const family = model.appearance().fontFamily;
        fontCustomMode.set(true);
        fontDraft.set(fontPresetId(family) === CUSTOM_FONT_PRESET_ID ? family : "");
        return;
      }
      const family = fontPresetFamily(id);
      if (family === null) {
        return;
      }
      fontCustomMode.set(false);
      fontDraft.set("");
      changeAppearance({ fontFamily: family });
    };
    const applyCustomFont = () => {
      const value = customFontValue().trim();
      const error = validateFontFamily(value);
      if (error !== null) {
        fontError.set(fontErrorMessage(error));
        return;
      }
      fontError.set(null);
      fontCustomMode.set(false);
      fontDraft.set("");
      changeAppearance({ fontFamily: value });
    };
    const resetFont = () => {
      fontCustomMode.set(false);
      fontDraft.set("");
      fontError.set(null);
      changeAppearance({ fontFamily: "" });
    };
    const resolvedScheme = () => (colorScheme() === "dark" ? "dark" : "light");
    const schemeText = () => {
      if (current.scheme === "system") {
        return `${t("settings.themes.auto.badge")} · ${
          resolvedScheme() === "dark"
            ? t("settings.appearance.scheme.dark")
            : t("settings.appearance.scheme.light")
        }`;
      }
      return current.scheme === "dark"
        ? t("settings.appearance.scheme.dark")
        : t("settings.appearance.scheme.light");
    };
    const previewedTheme = (): ThemeId | null => {
      const id = themePreviewId();
      if (id === null) {
        return null;
      }
      const normalized = normalizeThemeId(id);
      return normalized === current.themeId ? null : normalized;
    };
    const appliedFontFamily = () => model.appearance().fontFamily;
    const restoreAppliedTheme = () => {
      const applied = normalizeThemeId(model.appearance().themeId);
      if (themePreviewId() !== null) {
        selectThemeWithFont(applied, appliedFontFamily());
        themePreviewId.set(null);
      }
    };
    const previewTheme = (id: string | null) => {
      const applied = normalizeThemeId(model.appearance().themeId);
      if (id === null) {
        selectThemeWithFont(applied, appliedFontFamily());
        themePreviewId.set(null);
        return;
      }
      const next = normalizeThemeId(id);
      themePreviewId.set(next);
      selectThemeWithFont(next === applied ? applied : next, appliedFontFamily());
    };
    const languageChange = (next: string) => {
      if (next !== "system" && next !== "en" && next !== "zh-CN") {
        return;
      }
      void Promise.resolve(chooseLanguagePreference(next)).catch((error) => {
        model.toast(
          error instanceof Error
            ? localizeHostMessage(error.message, t("settings.appearance.language.error"))
            : t("settings.appearance.language.error"),
          undefined,
          "danger",
        );
      });
    };
    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <Section title={t("settings.appearance.section.theme")} icon="sun">
          <SettingRow
            label={t("settings.appearance.color_scheme.label")}
            detail={t("settings.appearance.color_scheme.description")}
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
              <ToggleGroupItem
                value="system"
                label={t("settings.themes.auto.badge")}
                icon="monitor"
              />
              <ToggleGroupItem
                value="light"
                label={t("settings.appearance.scheme.light")}
                icon="sun"
              />
              <ToggleGroupItem
                value="dark"
                label={t("settings.appearance.scheme.dark")}
                icon="moon"
              />
            </ToggleGroup>
          </SettingRow>
          <View class="flex w-full min-w-0 flex-col gap-2 border-b border-border p-3">
            <View class="flex w-full min-w-0 flex-col gap-1">
              <Text class="font-mono text-meta font-bold text-foreground">
                {t("settings.appearance.section.theme")}
              </Text>
              <Text class="font-mono text-body leading-relaxed text-muted-foreground">
                {t("settings.appearance.theme_section.description")}
              </Text>
            </View>
            <Text
              testID="appearance-theme-status"
              class="font-mono text-meta text-muted-foreground"
            >
              {previewedTheme()
                ? `${t("settings.appearance.theme_status.preview")}: ${themeName(previewedTheme()!)}`
                : `${t("settings.appearance.theme_status.active")}: ${themeName(current.themeId)}`}
              {` · ${t("settings.appearance.color_scheme.label")}: ${schemeText()}`}
            </Text>
            <View
              testID="appearance-theme-swatches"
              class="flex w-full min-w-0 flex-col gap-2"
            >
              <ThemeSwatches
                themes={themeOptions(resolvedScheme() === "dark")}
                value={current.themeId}
                labels={{
                  current: `[✓] ${t("settings.appearance.theme_status.current")}`,
                  auto: `[A] ${t("settings.appearance.theme_status.auto")}`,
                  unavailable: `[i] ${t("settings.appearance.theme_status.unavailable")}`,
                  group: t("settings.appearance.section.theme"),
                  currentSpoken: t("settings.appearance.theme_status.current_spoken"),
                  unavailableSpoken: t("settings.appearance.theme_status.unavailable_spoken"),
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
                    selectThemeWithFont(applied, appliedFontFamily());
                  }
                  themePreviewId.set(null);
                }}
              />
            </View>
          </View>
        </Section>
        <Section title={t("settings.appearance.section.layout")} icon="layout">
          <SettingRow
            label={t("settings.appearance.layout.density")}
            detail={t("settings.appearance.layout.density_description")}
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
              <ToggleGroupItem
                value="comfortable"
                label={t("settings.appearance.density.comfortable")}
              />
              <ToggleGroupItem
                value="compact"
                label={t("settings.appearance.density.compact")}
              />
            </ToggleGroup>
          </SettingRow>
          <SettingRow
            label={t("settings.appearance.layout.render_scale")}
            detail={t("settings.appearance.layout.render_scale_description")}
          >
            <Text
              testID="appearance-render-scale-value"
              class="font-mono text-meta text-muted-foreground"
            >
              {t("settings.appearance.layout.render_scale_current", { percent: `${scalePercent}%` })}
            </Text>
            <NativeSelect
              testID="appearance-render-scale-select"
              options={scaleOptions}
              value={String(scalePercent)}
              disabled={!scaleEditable}
              accessibilityLabel={t("settings.appearance.layout.render_scale")}
              size="sm"
              onChange={(event) => {
                const next = Number(event.value);
                if (Number.isFinite(next)) {
                  changeAppearance({ renderScale: next / 100 });
                }
              }}
            />
          </SettingRow>
        </Section>
        <If when={terminal || !scaleAvailable}>
          <Text
            testID="appearance-render-scale-note"
            class="font-mono text-meta text-muted-foreground"
          >
            {terminal
              ? t("settings.appearance.layout.render_scale_terminal")
              : t("settings.appearance.layout.render_scale_unavailable")}
          </Text>
        </If>
        <Section title={t("settings.appearance.section.text")} icon="text-align-left">
          <SettingRow
            label={t("settings.appearance.text.font_label")}
            detail={t("settings.appearance.text.font_description")}
          >
            <NativeSelect
              testID="appearance-font-preset"
              options={[
                ...FONT_PRESETS.map((preset) => ({
                  value: preset.id,
                  title: t(preset.labelKey),
                })),
                {
                  value: CUSTOM_FONT_PRESET_ID,
                  title: t("settings.appearance.text.font_custom"),
                },
              ]}
              value={fontPresetValue()}
              accessibilityLabel={t("settings.appearance.text.font_label")}
              size="sm"
              onChange={(event) => selectFontPreset(event.value)}
            />
            <Button
              testID="appearance-font-reset"
              label={t("settings.appearance.text.font_reset")}
              icon="undo"
              variant="outline"
              size="xs"
              disabled={!fontCustomMode() && current.fontFamily === ""}
              onPress={resetFont}
            />
          </SettingRow>
          <View class="flex w-full min-w-0 flex-col gap-2 border-b border-border p-3">
            <Text
              testID="appearance-font-current"
              class="font-mono text-meta text-muted-foreground"
            >
              {t("settings.appearance.text.font_current", { font: fontLabel(current.fontFamily) })}
            </Text>
            <If when={fontPresetValue() === CUSTOM_FONT_PRESET_ID}>
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                <Input
                  testID="appearance-font-custom"
                  value={customFontValue()}
                  placeholder={t("settings.appearance.text.font_custom_placeholder")}
                  accessibilityLabel={t("settings.appearance.text.font_custom_label")}
                  autoCorrect={false}
                  submitBehavior="submit"
                  invalid={fontError() !== null}
                  class="h-8 min-w-0 flex-1"
                  onChange={(event) => {
                    fontCustomMode.set(true);
                    fontDraft.set(event.value);
                    if (fontError() !== null) {
                      fontError.set(null);
                    }
                  }}
                  onSubmit={applyCustomFont}
                />
                <Button
                  testID="appearance-font-apply"
                  label={t("settings.appearance.text.font_apply")}
                  icon="check"
                  variant="outline"
                  size="xs"
                  onPress={applyCustomFont}
                />
              </View>
            </If>
            <If when={fontError() !== null}>
              <Text testID="appearance-font-error" class="font-mono text-meta text-destructive">
                {fontError() ?? ""}
              </Text>
            </If>
          </View>
          <If when={terminal}>
            <Text
              testID="appearance-font-terminal-note"
              class="border-b border-border p-3 font-mono text-meta text-muted-foreground"
            >
              {t("settings.appearance.text.font_terminal")}
            </Text>
          </If>
          <SettingRow
            label={t("settings.appearance.text.font_size_label")}
            detail={t("settings.appearance.text.font_size_description")}
          >
            <NativeSelect
              options={sizes.map((size) => ({ value: String(size), title: `${size} px` }))}
              value={String(current.size)}
              accessibilityLabel={t("settings.appearance.text.font_size_label")}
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
        <Section title={t("settings.appearance.section.language")} icon="globe">
          <SettingRow
            label={t("settings.appearance.language.label")}
            detail={t("settings.appearance.language.description")}
          >
            <NativeSelect
              options={languageOptions().map((option) => ({
                value: option.value,
                title: option.label,
              }))}
              value={languagePreference()}
              accessibilityLabel={t("settings.appearance.language.label")}
              size="sm"
              onChange={(event) => languageChange(event.value)}
            />
          </SettingRow>
        </Section>
        <Text class="font-mono text-meta text-muted-foreground">
          {t("settings.appearance.saved_note")}
        </Text>
      </View>
    );
  };

  const renderShortcuts = () => (
    <View class="flex w-full min-w-0 flex-col gap-4">
      <Section title={t("settings.shortcuts.keyboard_section")} icon="grid-2x2-2">
        {SHORTCUT_ACTIONS.map((action) => {
          const combo = model.shortcut(action.id);
          const recording = recordingId() === action.id && model.shortcutRecording();
          return (
            <SettingRow label={action.label} detail={action.detail}>
              <Text class="font-mono text-meta text-foreground">
                {prettyShortcut(combo)}
              </Text>
              <If when={!recording}>
                <Button
                  label={t("settings.shortcuts.record")}
                  icon="pencil"
                  variant="outline"
                  size="xs"
                  testID={`shortcut-record-${action.id}`}
                  accessibilityLabel={t("settings.shortcuts.record_accessibility", {
                    action: action.label,
                  })}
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
                  accessibilityLabel={t("settings.shortcuts.recording_accessibility", {
                    action: action.label,
                  })}
                  accessibilityHint={t("settings.shortcuts.recording_hint")}
                  onPress={() => recorderRef()?.focus()}
                  onKeyDown={(event) => handleShortcutKey(action.id, event)}
                  class="flex min-h-8 min-w-28 cursor-pointer flex-row items-center justify-center border border-primary bg-secondary px-2 py-1"
                >
                  <Text class="font-mono text-meta font-bold text-foreground">
                    {t("settings.shortcuts.press_keys")}
                  </Text>
                </View>
              </If>
            </SettingRow>
          );
        })}
      </Section>
      <If when={shortcutError() !== null}>
        <View class="w-full border border-destructive bg-background px-3 py-2">
          <Text class="font-mono text-meta text-destructive">{shortcutError() ?? ""}</Text>
        </View>
      </If>
      <View class="flex flex-row items-center justify-between gap-2">
        <Text class="font-mono text-meta text-muted-foreground">
          {t("settings.shortcuts.footer_hint")}
        </Text>
        <Button
          label={t("settings.shortcuts.restore_defaults")}
          icon="refresh"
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
              label={t("settings.models.advanced.back")}
              variant="ghost"
              size="xs"
              icon="arrow-left-box"
              onPress={() => modelsAdvanced.set(null)}
            />
            <Text class="font-mono text-meta text-muted-foreground">
              {t("settings.models.advanced.gone")}
            </Text>
          </View>
        );
      }
      const providerOptions = PROVIDERS.map((entry) => ({
        value: entry.value,
        title: t(entry.titleKey),
      }));
      const advancedProfileName = profile.name;
      const advancedSavedReady = profile.credentialReady || profile.oauth;
      return (
        <View class="flex w-full min-w-0 flex-col gap-4">
          <View class="flex w-full flex-row items-center justify-between gap-2">
            <Button
              label={t("settings.models.advanced.back")}
              variant="ghost"
              size="xs"
              icon="arrow-left-box"
              onPress={() => modelsAdvanced.set(null)}
            />
            <Text class="font-mono text-meta font-bold text-foreground">
              {t("settings.models.advanced.edit_title", { name: profile.label })}
            </Text>
          </View>
          <Section title={t("settings.models.advanced.section_connection")} icon="link">
            <SettingRow
              label={t("settings.models.connection.label_protocol")}
              detail={t("settings.models.field.protocol_description")}
            >
              <NativeSelect
                options={providerOptions}
                value={advProvider()}
                accessibilityLabel={t("settings.models.connection.label_protocol")}
                size="sm"
                onChange={(event) => advProvider.set(event.value)}
              />
            </SettingRow>
            <SettingRow
              label={t("settings.models.field.endpoint_label")}
              detail={t("settings.models.field.endpoint_description")}
            >
              <Input
                value={advBase()}
                placeholder="https://…"
                accessibilityLabel={t("settings.models.field.endpoint_label")}
                autoCorrect={false}
                class="h-8 w-72"
                onChange={(event) => advBase.set(event.value)}
                onSubmit={() =>
                  runDraftProbe(advancedProbePlan(advancedProfileName, advancedSavedReady))
                }
              />
            </SettingRow>
            <SettingRow
              label={t("settings.models.field.key_variable_label")}
              detail={t("settings.models.field.key_variable_description")}
            >
              <Input
                value={advKeyEnv()}
                placeholder="CUSTOM_API_KEY"
                accessibilityLabel={t("settings.models.connection.label_key_variable")}
                autoCorrect={false}
                class="h-8 w-56"
                onChange={(event) => advKeyEnv.set(event.value)}
              />
            </SettingRow>
            <SettingRow
              label={t("settings.models.connection.label_model")}
              detail={t("settings.models.field.model_description")}
            >
              <Input
                value={advModel()}
                placeholder={profile.defaultModel ?? "model-id"}
                accessibilityLabel={t("settings.models.connection.label_model")}
                autoCorrect={false}
                class="h-8 w-72"
                onChange={(event) => advModel.set(event.value)}
              />
            </SettingRow>
            <DraftModelListPanel
              testID="advanced-model-list"
              plan={() => advancedProbePlan(advancedProfileName, advancedSavedReady)}
              probe={visibleDraftProbe}
              onRefresh={runDraftProbe}
              onPick={(modelId) => advModel.set(modelId)}
            />
            <SettingRow
              label={t("settings.models.reasoning.label")}
              detail={t("settings.models.field.reasoning_effort_description")}
            >
              <Input
                value={advReasoning()}
                placeholder="high"
                accessibilityLabel={t("settings.models.reasoning.label")}
                autoCorrect={false}
                class="h-8 w-40"
                onChange={(event) => advReasoning.set(event.value)}
              />
            </SettingRow>
          </Section>
          <Section title={t("settings.models.advanced.section_limits")} icon="sliders">
            <SettingRow
              label={t("settings.models.field.context_window_label")}
              detail={t("settings.models.field.context_window_description")}
            >
              <Input
                value={advContext()}
                placeholder="0"
                accessibilityLabel={t("settings.models.field.context_window_label")}
                autoCorrect={false}
                class="h-8 w-32 text-right"
                onChange={(event) => advContext.set(event.value)}
              />
              <Text class="font-mono text-meta text-muted-foreground">
                {t("settings.common.tokens")}
              </Text>
            </SettingRow>
            <SettingRow
              label={t("settings.models.field.max_output_tokens_label")}
              detail={t("settings.models.field.max_output_tokens_description")}
            >
              <Input
                value={advMaxOut()}
                placeholder="0"
                accessibilityLabel={t("settings.models.field.max_output_tokens_label")}
                autoCorrect={false}
                class="h-8 w-32 text-right"
                onChange={(event) => advMaxOut.set(event.value)}
              />
              <Text class="font-mono text-meta text-muted-foreground">
                {t("settings.common.tokens")}
              </Text>
            </SettingRow>
            <SettingRow
              label={t("settings.models.field.request_timeout_label")}
              detail={t("settings.models.field.request_timeout_description")}
            >
              <Input
                value={advReqTimeout()}
                placeholder="0"
                accessibilityLabel={t("settings.models.field.request_timeout_label")}
                autoCorrect={false}
                class="h-8 w-24 text-right"
                onChange={(event) => advReqTimeout.set(event.value)}
              />
              <Text class="font-mono text-meta text-muted-foreground">s</Text>
            </SettingRow>
            <SettingRow
              label={t("settings.models.field.stream_timeout_label")}
              detail={t("settings.models.field.stream_timeout_description")}
            >
              <Input
                value={advStreamTimeout()}
                placeholder="0"
                accessibilityLabel={t("settings.models.field.stream_timeout_label")}
                autoCorrect={false}
                class="h-8 w-24 text-right"
                onChange={(event) => advStreamTimeout.set(event.value)}
              />
              <Text class="font-mono text-meta text-muted-foreground">s</Text>
            </SettingRow>
            <SettingRow
              label={t("settings.models.field.stream_idle_timeout_label")}
              detail={t("settings.models.field.stream_idle_timeout_description")}
            >
              <Input
                value={advStreamIdle()}
                placeholder="0"
                accessibilityLabel={t("settings.models.field.stream_idle_timeout_label")}
                autoCorrect={false}
                class="h-8 w-32 text-right"
                onChange={(event) => advStreamIdle.set(event.value)}
              />
              <Text class="font-mono text-meta text-muted-foreground">ms</Text>
            </SettingRow>
            <SettingRow
              label={t("settings.general.request_max_retries.label")}
              detail={t("settings.models.field.request_max_retries_description")}
            >
              <Input
                value={connReqRetries()}
                placeholder="0"
                accessibilityLabel={t("settings.general.request_max_retries.label")}
                autoCorrect={false}
                class="h-8 w-24 text-right"
                onChange={(event) => connReqRetries.set(event.value)}
              />
            </SettingRow>
            <SettingRow
              label={t("settings.general.stream_max_retries.label")}
              detail={t("settings.models.field.stream_max_retries_description")}
            >
              <Input
                value={connStreamRetries()}
                placeholder="0"
                accessibilityLabel={t("settings.general.stream_max_retries.label")}
                autoCorrect={false}
                class="h-8 w-24 text-right"
                onChange={(event) => connStreamRetries.set(event.value)}
              />
            </SettingRow>
          </Section>
          <Section title={t("settings.models.advanced.section_json")} icon="code">
            <View class="flex w-full min-w-0 flex-col gap-2 border-b border-border p-3">
              <Text class="font-mono text-meta font-bold text-foreground">
                {t("settings.models.advanced.headers_title")}
              </Text>
              <Text class="font-mono text-body leading-relaxed text-muted-foreground">
                {t("settings.models.advanced.headers_description")}
              </Text>
              <Textarea
                value={advHeaders()}
                placeholder='{ "X-Header": "value" }'
                accessibilityLabel={t("settings.models.advanced.headers_title")}
                autoCorrect={false}
                class="min-h-25 w-full"
                onChange={(event) => advHeaders.set(event.value)}
              />
            </View>
            <View class="flex w-full min-w-0 flex-col gap-2 border-b border-border p-3 last:border-b-0">
              <Text class="font-mono text-meta font-bold text-foreground">
                {t("settings.models.advanced.request_extra_title")}
              </Text>
              <Text class="font-mono text-body leading-relaxed text-muted-foreground">
                {t("settings.models.advanced.request_extra_description")}
              </Text>
              <Textarea
                value={advRequestExtra()}
                placeholder='{ "temperature": 0.7 }'
                accessibilityLabel={t("settings.models.advanced.request_extra_title")}
                autoCorrect={false}
                class="min-h-25 w-full"
                onChange={(event) => advRequestExtra.set(event.value)}
              />
            </View>
          </Section>
          <Section title={t("settings.models.advanced.section_credentials")} icon="lock">
            <SettingRow
              label={t("settings.models.advanced.api_key_label")}
              detail={credentialSummary(profile)}
            >
              <Input
                value={advKey()}
                masked
                placeholder={t("settings.models.advanced.api_key_placeholder")}
                accessibilityLabel={t("settings.models.advanced.api_key_label")}
                autoCorrect={false}
                class="h-8 w-56"
                onChange={(event) => advKey.set(event.value)}
                onSubmit={() => saveAdvancedConnection(profile)}
              />
            </SettingRow>
            <If when={profile.saved || profile.credentialReady}>
              <SettingRow
                label={t("settings.models.advanced.remove_key_label")}
                detail={t("settings.models.advanced.remove_key_description")}
              >
                <Switch
                  checked={advRemoveKey()}
                  accessibilityLabel={t("settings.models.advanced.remove_key_label")}
                  onCheckedChange={(event) => advRemoveKey.set(event.checked)}
                />
              </SettingRow>
            </If>
            <SettingRow
              label={t("settings.models.connection.use_default_label")}
              detail={t("settings.models.advanced.use_default_description")}
            >
              <Switch
                checked={advMakeDefault() || profile.default}
                disabled={profile.default}
                accessibilityLabel={t("settings.models.advanced.use_default_accessibility")}
                onCheckedChange={(event) => advMakeDefault.set(event.checked)}
              />
            </SettingRow>
          </Section>
          <If when={advConnError() !== null}>
            <View class="w-full border border-destructive bg-background px-3 py-2">
              <Text class="font-mono text-meta text-destructive">{advConnError() ?? ""}</Text>
            </View>
          </If>
          <View class="flex w-full flex-row flex-wrap items-center justify-between gap-2">
            <If when={profile.saved && !profile.default}>
              <Button
                label={t("settings.models.connection.delete_label")}
                icon="trash"
                variant="destructive"
                size="xs"
                onPress={() => deleteConnection(profile)}
              />
            </If>
            <View class="flex flex-row items-center gap-2">
              <Button
                label={t("settings.common.cancel")}
                icon="close"
                variant="ghost"
                size="xs"
                onPress={() => modelsAdvanced.set(null)}
              />
              <Button
                label={t("settings.common.save")}
                icon="save"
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
      t("settings.models.hero.no_default_model");
    const presets = connectionPresets(profiles);
    const activePreset = addingPreset() !== null
      ? presets.find((preset) => preset.id === addingPreset()) ?? null
      : null;
    const providerOptions = PROVIDERS.map((entry) => ({
      value: entry.value,
      title: t(entry.titleKey),
    }));

    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <View class="flex w-full min-w-0 flex-col gap-2 border border-border bg-background p-3">
          <Text class="font-mono text-meta font-bold text-muted-foreground">
            {t("settings.models.hero.title")}
          </Text>
          <Text class="font-mono text-body font-bold text-foreground">{heroModel}</Text>
          <Text class="font-mono text-meta text-muted-foreground">
            {defaultProfile
              ? `${defaultProfile.label} · ${profileStateText(defaultProfile)}`
              : info()?.defaultConnection
                ? t("settings.models.hero.default_connection", {
                    name: info()?.defaultConnection ?? "",
                  })
                : t("settings.models.hero.no_default")}
          </Text>
        </View>
        <If when={oauth.pending || oauth.error || oauth.message}>
          <NoticeBanner
            tone={oauth.error ? "danger" : "info"}
            title={
              oauth.pending
                ? t("settings.models.oauth.signing_in_chatgpt")
                : oauth.error
                  ? t("settings.models.oauth.problem")
                  : t("settings.models.oauth.sign_in_title")
            }
            body={localizeHostMessage(oauth.error ?? oauth.message)}
            actions={
              oauth.url
                ? [
                    { id: "open", label: t("settings.models.oauth.open_browser") },
                    { id: "copy", label: t("settings.models.oauth.copy_address") },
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
                  model.toast(t("settings.models.oauth.open_page_error"), undefined, "danger"),
                );
              } else if (event.id === "copy") {
                copy(url, t("settings.models.oauth.address_copied"));
              }
            }}
          />
        </If>

        <If when={addingPick() || addingPreset() !== null}>
          <View class="flex w-full min-w-0 flex-col gap-2 border border-border bg-card p-3">
            <View class="flex w-full flex-row items-center justify-between gap-2">
              <Text class="font-mono text-meta font-bold text-foreground">
                {addingPick()
                  ? t("settings.models.connection.add_title")
                  : t("settings.models.connection.connect_title", {
                      service: activePreset
                        ? presetLabel(activePreset)
                        : t("settings.models.connection.compatible_service"),
                    })}
              </Text>
              <View class="flex flex-row items-center gap-2">
                <If when={!addingPick()}>
                  <Button
                    label={t("settings.models.connection.other_services")}
                    variant="ghost"
                    size="xs"
                    icon="arrow-left-box"
                    onPress={() => {
                      addingPreset.set(null);
                      addingPick.set(true);
                    }}
                  />
                </If>
                <If when={addingPick() && profiles.length > 0}>
                  <Button
                    label={t("settings.common.cancel")}
                    icon="close"
                    variant="ghost"
                    size="xs"
                    onPress={() => addingPick.set(false)}
                  />
                </If>
                <If when={!addingPick() && profiles.length > 0}>
                  <Button
                    label={t("settings.common.cancel")}
                    icon="close"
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
              <Text class="font-mono text-meta text-muted-foreground">
                {t("settings.models.connection.choose_service")}
              </Text>
              <View class="flex w-full flex-row flex-wrap gap-2">
                {presets.map((preset) => (
                  <View
                    role="button"
                    focusable
                    testID={`connection-preset-${preset.id}`}
                    accessibilityLabel={t("settings.models.connection.preset_accessibility", {
                      name: presetLabel(preset),
                    })}
                    onPress={() => beginAddConnection(preset)}
                    class="flex min-w-48 flex-1 cursor-pointer flex-col gap-1 border border-border bg-card p-2 hover:bg-secondary"
                  >
                    <Text class="font-mono text-meta font-bold text-foreground">
                      {presetLabel(preset)}
                    </Text>
                    <Text class="font-mono text-meta text-muted-foreground">{tileHint(preset)}</Text>
                  </View>
                ))}
              </View>
            </If>
            <If when={!addingPick() && activePreset !== null}>
              <View class="flex w-full min-w-0 flex-col gap-2">
                <FieldRow
                  label={t("settings.models.connection.field.name")}
                  labelWidth="w-32"
                >
                  <Input
                    value={addName()}
                    placeholder={t("settings.models.connection.name_placeholder")}
                    accessibilityLabel={t("settings.models.connection.label_name")}
                    autoCorrect={false}
                    class="h-8 min-w-0 flex-1"
                    onChange={(event) => addName.set(event.value)}
                  />
                </FieldRow>
                <FieldRow
                  label={t("settings.models.connection.field.protocol")}
                  labelWidth="w-32"
                >
                  <NativeSelect
                    options={providerOptions}
                    value={addProvider()}
                    accessibilityLabel={t("settings.models.connection.label_protocol")}
                    size="sm"
                    onChange={(event) => addProvider.set(event.value)}
                  />
                </FieldRow>
                <FieldRow
                  label={t("settings.models.connection.field.address")}
                  labelWidth="w-32"
                >
                  <Input
                    value={addBase()}
                    placeholder="https://…/v1"
                    accessibilityLabel={t("settings.models.connection.label_address")}
                    autoCorrect={false}
                    class="h-8 min-w-0 flex-1"
                    onChange={(event) => addBase.set(event.value)}
                    onSubmit={() => runDraftProbe(addProbePlan())}
                  />
                </FieldRow>
                <FieldRow
                  label={t("settings.models.connection.field.model")}
                  labelWidth="w-32"
                >
                  <Input
                    value={addModel()}
                    placeholder="model-id"
                    accessibilityLabel={t("settings.models.connection.label_model")}
                    autoCorrect={false}
                    class="h-8 min-w-0 flex-1"
                    onChange={(event) => addModel.set(event.value)}
                  />
                </FieldRow>
                <FieldRow
                  label={t("settings.models.connection.field.key_variable")}
                  labelWidth="w-32"
                >
                  <Input
                    value={addKeyEnv()}
                    placeholder="CUSTOM_API_KEY"
                    accessibilityLabel={t("settings.models.connection.label_key_variable")}
                    autoCorrect={false}
                    class="h-8 min-w-0 flex-1"
                    onChange={(event) => addKeyEnv.set(event.value)}
                  />
                </FieldRow>
                <FieldRow
                  label={t("settings.models.connection.field.api_key")}
                  labelWidth="w-32"
                >
                  <Input
                    value={addKey()}
                    masked
                    placeholder={t("settings.models.connection.api_key_placeholder")}
                    accessibilityLabel={t("settings.models.connection.label_api_key")}
                    autoCorrect={false}
                    class="h-8 min-w-0 flex-1"
                    onChange={(event) => addKey.set(event.value)}
                  />
                </FieldRow>
                <DraftModelListPanel
                  testID="add-model-list"
                  plan={addProbePlan}
                  probe={visibleDraftProbe}
                  onRefresh={runDraftProbe}
                  onPick={(modelId) => addModel.set(modelId)}
                />
                <View class="flex w-full flex-row items-center justify-between gap-2">
                  <Text class="font-mono text-meta font-bold text-foreground">
                    {t("settings.models.connection.use_default_label")}
                  </Text>
                  <Switch
                    checked={addDefault()}
                    accessibilityLabel={t("settings.models.connection.use_default_label")}
                    onCheckedChange={(event) => addDefault.set(event.checked)}
                  />
                </View>
                <If when={addError() !== null}>
                  <Text class="font-mono text-meta text-destructive">{addError() ?? ""}</Text>
                </If>
                <View class="flex flex-row items-center gap-2">
                  <Button
                    label={t("settings.models.connection.add_button")}
                    icon="plus"
                    variant="default"
                    size="sm"
                    onPress={submitAddConnection}
                  />
                  <If when={activePreset?.oauth === true}>
                    <Button
                      label={
                        oauth.pending
                          ? t("settings.models.oauth.signing_in_progress")
                          : t("settings.models.oauth.sign_in")
                      }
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
            <MenuHeading text={t("settings.models.connections.heading")} />
            <Button
              label={t("settings.models.connection.add_button")}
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
              const profileCatalog = profileCatalogState(profile);
              const catalogMatches = profileCatalog.source !== "none";
              const knownModels = Array.from(
                new Set([
                  profile.model,
                  ...(profile.models ?? []),
                  ...(catalogMatches ? profileCatalog.models.map((entry) => entry.id) : []),
                ].filter((name) => name.length > 0)),
              );
              const pickerOptions = [
                {
                  value: "",
                  title: profile.defaultModel
                    ? t("settings.models.model.service_default_with", {
                        model: profile.defaultModel,
                      })
                    : t("settings.models.model.service_default"),
                },
                ...knownModels.map((name) => ({ value: name, title: name })),
                { value: "\u0000other", title: t("settings.models.model.other_option") },
              ];
              const pickerValue =
                profile.model.length === 0
                  ? ""
                  : knownModels.includes(profile.model)
                    ? profile.model
                    : "\u0000other";
              const profileModel = catalogMatches
                ? profileCatalog.models.find(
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
                  <View class="flex w-full min-w-0 flex-row items-center gap-2 px-3 py-2">
                    <View
                      role="button"
                      focusable
                      accessibilityLabel={t("settings.models.connection.preset_accessibility", {
                        name: profile.label,
                      })}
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
                        <View class="flex flex-row items-center gap-2">
                          <Text class="min-w-0 truncate font-mono text-meta font-bold text-foreground">
                            {profile.label}
                          </Text>
                          <If when={profile.default}>
                            <Badge label={t("settings.models.profile.default_badge")} variant="accent" />
                          </If>
                        </View>
                        <Text class="min-w-0 truncate font-mono text-meta text-muted-foreground">
                          {`${profile.model || profile.defaultModel || t("settings.models.state.no_model")} · ${profileStateText(profile)}`}
                        </Text>
                      </View>
                    </View>
                    <If when={!profile.default}>
                      <Button
                        label={t("settings.models.profile.make_default_action")}
                        icon="star"
                        variant="outline"
                        size="xs"
                        onPress={() => makeDefault(profile)}
                      />
                    </If>
                  </View>
                  <If when={isOpen}>
                    <View class="flex w-full min-w-0 flex-col gap-3 border-t border-border bg-card p-3">
                      <View class="flex w-full flex-col gap-1">
                        <Text class="font-mono text-meta font-bold text-muted-foreground">
                          {t("settings.models.profile.credential_heading")}
                        </Text>
                        <Text class="font-mono text-meta text-muted-foreground">
                          {credentialSummary(profile)}
                        </Text>
                        <If when={profile.credentialKind === "local"}>
                          <Text class="font-mono text-meta text-muted-foreground">
                            {t("settings.models.profile.local_guidance")}
                          </Text>
                        </If>
                        <If when={(profile.oauthAccount ?? "").length > 0}>
                          <Text class="font-mono text-meta text-muted-foreground">
                            {t("settings.models.profile.signed_in_as", {
                              account: profile.oauthAccount ?? "",
                            })}
                          </Text>
                        </If>
                      </View>

                      <If when={profile.name === "openai" || profile.oauth}>
                        <View class="flex w-full flex-row flex-wrap items-center gap-2">
                          <Button
                            label={
                              oauth.pending
                                ? t("settings.models.oauth.signing_in_progress")
                                : t("settings.models.oauth.sign_in")
                            }
                            variant="outline"
                            size="sm"
                            loading={oauth.pending}
                            onPress={() => signIn(profile)}
                          />
                          <If when={oauth.url}>
                            <Button
                              label={t("settings.models.oauth.copy_sign_in_address")}
                              variant="ghost"
                              size="xs"
                              onPress={() =>
                                copy(oauth.url ?? "", t("settings.models.oauth.address_copied"))
                              }
                            />
                          </If>
                        </View>
                      </If>

                      <If when={!profile.oauth && profile.credentialKind !== "local"}>
                        <View class="flex w-full flex-col gap-1">
                          <Text class="font-mono text-meta font-bold text-muted-foreground">
                            {t("settings.models.connection.field.api_key")}
                          </Text>
                          <View class="flex w-full flex-row flex-wrap items-center gap-2">
                            <Input
                              value={apiKey()}
                              masked
                              placeholder={
                                profile.apiKeyEnv
                                  ? t("settings.models.api_key.paste_placeholder_with_env", {
                                      env: profile.apiKeyEnv,
                                    })
                                  : t("settings.models.api_key.paste_placeholder")
                              }
                              accessibilityLabel={t("settings.models.api_key.input_accessibility", {
                                name: profile.label,
                              })}
                              autoCorrect={false}
                              class="h-8 min-w-0 flex-1"
                              onChange={(event) => apiKey.set(event.value)}
                              onSubmit={() => saveKey(profile)}
                            />
                            <Button
                              label={t("settings.models.api_key.save_key")}
                              icon="save"
                              variant="outline"
                              size="xs"
                              onPress={() => saveKey(profile)}
                            />
                            <If when={profile.credentialReady && profile.saved}>
                              <Button
                                label={t("settings.models.api_key.remove_key")}
                                icon="trash"
                                variant="ghost"
                                size="xs"
                                onPress={() => removeKey(profile)}
                              />
                            </If>
                            <If when={profile.credentialReady || profile.saved}>
                              <Button
                                label={t("settings.models.oauth.sign_out")}
                                icon="arrow-left-box"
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
                            label={t("settings.models.oauth.sign_out")}
                            icon="arrow-left-box"
                            variant="ghost"
                            size="xs"
                            disabled={!profile.credentialReady && !profile.oauthAccount}
                            onPress={() => signOut(profile)}
                          />
                        </View>
                      </If>

                      <View class="flex w-full flex-col gap-2">
                        <View class="flex w-full flex-row items-center justify-between gap-2">
                          <Text class="font-mono text-meta font-bold text-muted-foreground">
                            {t("settings.models.connection.field.model")}
                          </Text>
                          <Button
                            label={
                              profileCatalog.loading && catalogMatches
                                ? t("settings.models.probe.refreshing")
                                : t("settings.models.probe.refresh")
                            }
                            variant="outline"
                            size="xs"
                            icon="refresh"
                            loading={profileCatalog.loading && catalogMatches}
                            accessibilityLabel={t("settings.models.probe.refresh")}
                            onPress={() => refreshProfileModels(profile)}
                          />
                        </View>
                        <Text class="font-mono text-meta text-muted-foreground">
                          {t("settings.models.model.current_template", {
                            model:
                              profile.model ||
                              profile.defaultModel ||
                              t("settings.models.state.no_default_model"),
                          })}
                        </Text>
                        <NativeSelect
                          options={pickerOptions}
                          value={pickerValue}
                          accessibilityLabel={t("settings.models.connection.label_model")}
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
                        <If when={catalogMatches && profileCatalog.loading && profileCatalog.models.length === 0}>
                          <View class="flex flex-row items-center gap-2">
                            <Spinner
                              variant="matrix"
                              size="sm"
                              accessibilityLabel={t("settings.models.model.loading_models")}
                            />
                            <Text class="font-mono text-meta text-muted-foreground">
                              {t("settings.models.model.loading_models")}
                            </Text>
                          </View>
                        </If>
                        <If when={catalogMatches && !profileCatalog.loading && (profileCatalog.error ?? "").length > 0}>
                          <Text class="font-mono text-meta text-destructive">
                            {localizeHostMessage(profileCatalog.error)}
                          </Text>
                        </If>
                        <If when={catalogMatches && !profileCatalog.loading && !profileCatalog.error && profileCatalog.models.length > 0}>
                          <Text class="font-mono text-meta text-muted-foreground">
                            {t("settings.models.probe.available", {
                              count: profileCatalog.models.length,
                            })}
                          </Text>
                        </If>
                        <If when={catalogMatches && profileCatalog.models.length > 0}>
                          <Scroll class="max-h-40 w-full">
                            <View class="flex w-full flex-col border border-border bg-background">
                              {profileCatalog.models.map((entry) => (
                                <View class="flex min-h-8 w-full flex-row items-center gap-2 border-b border-border px-2 py-1 last:border-b-0">
                                  <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
                                    {entry.display_name || entry.id}
                                  </Text>
                                  <If when={entry.context_window}>
                                    <Text class="shrink-0 font-mono text-meta text-muted-foreground">
                                      {formatTokens(entry.context_window ?? 0)}
                                    </Text>
                                  </If>
                                  <Button
                                    label={t("settings.models.model.set_default_button")}
                                    icon="star"
                                    accessibilityLabel={t(
                                      "settings.models.model.set_default_accessibility",
                                      { model: entry.id },
                                    )}
                                    variant="ghost"
                                    size="xs"
                                    onPress={() => setDefaultModel(profile, entry.id)}
                                  />
                                  <If when={snapshot().activeId && snapshot().connection === profile.name}>
                                    <Button
                                      label={t("settings.models.model.use_now")}
                                      icon="check"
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
                            !(catalogMatches && profileCatalog.models.length > 0) ||
                            customModel()
                          }
                        >
                          <View class="flex w-full flex-row flex-wrap items-center gap-2">
                            <Input
                              value={modelInput()}
                              placeholder={t("settings.models.model.custom_placeholder")}
                              accessibilityLabel={t("settings.models.model.input_accessibility", {
                                name: profile.label,
                              })}
                              autoCorrect={false}
                              class="h-8 min-w-0 flex-1"
                              onChange={(event) => modelInput.set(event.value)}
                              onSubmit={() => setDefaultModel(profile, modelInput())}
                            />
                            <Button
                              label={t("settings.models.model.set_default_model_button")}
                              icon="star"
                              variant="outline"
                              size="xs"
                              onPress={() => setDefaultModel(profile, modelInput())}
                            />
                            <If when={snapshot().activeId && snapshot().connection === profile.name}>
                              <Button
                                label={t("settings.models.model.use_now")}
                                icon="check"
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
                        <Text class="font-mono text-meta font-bold text-muted-foreground">
                          {t("settings.models.model_list.heading")}
                        </Text>
                        <Text class="font-mono text-meta text-muted-foreground">
                          {(profile.models ?? []).length > 0
                            ? t(
                                (profile.models ?? []).length === 1
                                  ? "settings.models.model_list.saved_one"
                                  : "settings.models.model_list.saved_many",
                                { count: (profile.models ?? []).length },
                              )
                            : t("settings.models.model_list.not_saved")}
                        </Text>
                        <View class="flex w-full flex-row flex-wrap items-center gap-2">
                          <Input
                            value={listFilter()}
                            placeholder={t("settings.models.model_list.filter_placeholder")}
                            accessibilityLabel={t("settings.models.model_list.filter_placeholder")}
                            autoCorrect={false}
                            class="h-8 min-w-30 flex-1"
                            onChange={(event) => listFilter.set(event.value)}
                          />
                          <Input
                            value={listAdd()}
                            placeholder={t("settings.models.model_list.add_placeholder")}
                            accessibilityLabel={t("settings.models.model_list.add_placeholder")}
                            autoCorrect={false}
                            class="h-8 min-w-30 flex-1"
                            onChange={(event) => listAdd.set(event.value)}
                            onSubmit={() => addModelToList(profile)}
                          />
                          <Button
                            label={t("settings.models.model_list.add_button")}
                            icon="plus"
                            variant="outline"
                            size="xs"
                            onPress={() => addModelToList(profile)}
                          />
                        </View>
                        <View class="flex max-h-40 w-full flex-col overflow-hidden border border-border bg-background">
                          <Scroll class="max-h-40 w-full">
                            {visibleCandidates.map((name) => {
                              const isCurrent = name === profile.model;
                              const isSaved = (profile.models ?? []).includes(name);
                              const isChecked = isCurrent || draft.checked[name] === true;
                              const listed = catalogMatches && profileCatalog.models.length > 0;
                              const isListed = listed && profileCatalog.models.some((entry) => entry.id === name);
                              const typed = draft.added.includes(name);
                              return (
                                <View class="flex min-h-8 w-full flex-row items-center gap-2 border-b border-border px-2 py-1 last:border-b-0">
                                  <Checkbox
                                    checked={isChecked}
                                    disabled={isCurrent}
                                    label={name}
                                    accessibilityLabel={t(
                                      "settings.models.model_list.check_accessibility",
                                      { name },
                                    )}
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
                                  <View class="flex min-w-0 flex-1 flex-row items-center gap-2">
                                    <If when={isSaved}>
                                      <Text class="shrink-0 font-mono text-meta text-muted-foreground">
                                        {t("settings.models.model_list.badge_saved")}
                                      </Text>
                                    </If>
                                    <If when={listed && !isListed && !typed}>
                                      <Text class="shrink-0 font-mono text-meta text-muted-foreground">
                                        {t("settings.models.model_list.badge_not_listed")}
                                      </Text>
                                    </If>
                                  </View>
                                </View>
                              );
                            })}
                          </Scroll>
                        </View>
                        <If when={listReason !== null}>
                          <Text class="font-mono text-meta text-muted-foreground">
                            {listReason ?? ""}
                          </Text>
                        </If>
                        <View class="flex w-full flex-row flex-wrap items-center gap-2">
                          <Button
                            label={t("settings.models.model_list.save_button")}
                            icon="save"
                            variant="outline"
                            size="xs"
                            disabled={listReason !== null}
                            onPress={() => saveModelList(profile)}
                          />
                          <Button
                            label={t("settings.models.model_list.use_service_button")}
                            icon="check"
                            variant="ghost"
                            size="xs"
                            disabled={!(profile.models?.length)}
                            onPress={() => useServiceList(profile)}
                          />
                        </View>
                      </View>

                      <View class="flex w-full flex-col gap-2 border-t border-border pt-3">
                        <Text class="font-mono text-meta font-bold text-muted-foreground">
                          {t("settings.models.reasoning.label").toUpperCase()}
                        </Text>
                        <Text class="font-mono text-meta text-muted-foreground">
                          {t("settings.models.reasoning.available", {
                            levels:
                              availableEfforts.length > 0
                                ? availableEfforts
                                    .map((level) => effortLabel(level))
                                    .join(" / ")
                                : t("settings.models.reasoning.none"),
                          })}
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
                            saveProfilePatch(
                              profile,
                              { reasoningEffort: next || null },
                              t("settings.common.saved"),
                            );
                          }}
                        >
                          <ToggleGroupItem
                            value=""
                            label={t("settings.models.reasoning.options.auto")}
                          />
                          {availableEfforts.map((level) => (
                            <ToggleGroupItem
                              value={level}
                              label={effortLabel(level)}
                              accessibilityLabel={t(
                                "settings.models.profile.reasoning_effort_accessibility",
                                { effort: effortLabel(level) },
                              )}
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
                              accessibilityLabel={t(
                                "settings.models.profile.reasoning_effort_accessibility",
                                { effort: effortLabel(profile.reasoningEffort) },
                              )}
                            />
                          </If>
                        </ToggleGroup>
                      </View>

                      <View class="flex w-full flex-row flex-wrap items-center justify-between gap-2 border-t border-border pt-3">
                        <Button
                          label={t("settings.models.advanced.open_button")}
                          icon="settings-2"
                          variant="outline"
                          size="xs"
                          onPress={() => openAdvanced(profile)}
                        />
                        <If when={profile.saved && !profile.default}>
                          <Button
                            label={t("settings.models.connection.delete_label")}
                            icon="trash"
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
                <Text class="font-mono text-meta text-muted-foreground">
                  {t("settings.models.empty_description")}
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
        <Section title={t("settings.context.section.automatic_compaction")} icon="archive">
          <SettingRow
            label={t("settings.context.fallback.label")}
            detail={t("settings.context.overflow_fallback.description")}
          >
            <Badge label={t("settings.context.badge.enabled")} variant="accent" />
          </SettingRow>
          <SettingRow
            label={t("settings.context.manual_compact.label")}
            detail={t("settings.context.manual_compaction.description")}
          >
            <Badge label={t("settings.common.unavailable")} variant="outline" />
          </SettingRow>
        </Section>
        <If when={details !== null}>
          <Section title={t("settings.context.section.current_conversation")} icon="inbox">
            <SettingRow label={t("settings.context.source.label")}>
              <Text class="font-mono text-meta text-foreground">
                {details?.tokensSource === "provider_usage"
                  ? t("settings.context.source.provider_usage")
                  : t("settings.context.source.estimated")}
              </Text>
            </SettingRow>
            <SettingRow label={t("settings.context.estimated.label")}>
              <Text class="font-mono text-meta text-foreground">
                {`${formatTokens(details?.estimatedTokens ?? snapshot().contextTokens)} ${t("settings.common.tokens")}`}
              </Text>
            </SettingRow>
            {contextRows(details).map((row) => (
              <SettingRow label={row.label}>
                <Text class="font-mono text-meta text-muted-foreground">
                  {formatTokens(row.tokens)}
                </Text>
              </SettingRow>
            ))}
          </Section>
        </If>
        <Button
          label={t("settings.context.open_viewer")}
          icon="eye"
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
      <NoticeBanner
        tone="warning"
        title={t("settings.mcp.unavailable_notice.title")}
        body={t("settings.mcp.unavailable_notice.body")}
      />
      <Section title={t("settings.mcp.section.servers")} icon="link">
        <If when={mcpError() !== null}>
          <View class="flex w-full flex-col gap-2 p-3">
            <Text class="font-mono text-meta text-destructive">{mcpError() ?? ""}</Text>
            <Button
              label={t("settings.common.try_again")}
              icon="refresh"
              variant="outline"
              size="xs"
              onPress={loadMcp}
            />
          </View>
        </If>
        <If when={mcpLoading()}>
          <View class="flex flex-row items-center gap-2 p-3">
            <Spinner
              variant="matrix"
              size="sm"
              accessibilityLabel={t("settings.mcp.loading_accessibility")}
            />
            <Text class="font-mono text-meta text-muted-foreground">
              {t("settings.mcp.loading")}
            </Text>
          </View>
        </If>
        <If when={!mcpLoading() && mcpError() === null && mcpItems().length === 0}>
          <View class="p-3">
            <Text class="font-mono text-meta text-muted-foreground">{t("settings.mcp.empty")}</Text>
          </View>
        </If>
        {mcpItems().map((server) => {
          const check = mcpChecks()[server.name];
          return (
            <View class="flex w-full min-w-0 flex-col border-b border-border last:border-b-0">
              <View class="flex w-full min-w-0 flex-row items-center gap-2 p-3">
                <View class="flex min-w-0 flex-1 flex-col gap-1">
                  <Text class="min-w-0 truncate font-mono text-meta font-bold text-foreground">
                    {server.name}
                  </Text>
                  <Text class="min-w-0 truncate font-mono text-meta text-muted-foreground">
                    {server.target}
                  </Text>
                </View>
                <Button
                  label={t("settings.mcp.check_button")}
                  icon="check"
                  variant="outline"
                  size="xs"
                  testID={`mcp-check-${server.name}`}
                  loading={check?.status === "asking"}
                  onPress={() => checkMcpServer(server)}
                />
                <Button
                  label={t("settings.common.remove_ellipsis")}
                  icon="trash"
                  variant="destructive"
                  size="xs"
                  testID={`mcp-remove-${server.name}`}
                  onPress={() => removeMcpServer(server)}
                />
              </View>
              <If when={check !== undefined}>
                <View class="flex w-full min-w-0 flex-col gap-1 border-t border-border bg-card px-3 py-2">
                  <If when={check?.status === "asking"}>
                    <Text class="font-mono text-meta text-muted-foreground">
                      {t("settings.mcp.asking")}
                    </Text>
                  </If>
                  <If when={check?.status === "error"}>
                    <Text class="font-mono text-meta text-destructive">
                      {check?.error ?? t("settings.mcp.check_error")}
                    </Text>
                  </If>
                  <If when={check?.status === "ok"}>
                    <If when={(check?.tools ?? []).length === 0}>
                      <Text class="font-mono text-meta text-muted-foreground">
                        {t("settings.mcp.no_tools")}
                      </Text>
                    </If>
                    {(check?.tools ?? []).map((tool) => (
                      <Text class="font-mono text-meta text-foreground">
                        {`${tool.name}: ${firstLine(tool.description)}`}
                      </Text>
                    ))}
                    <If when={(check?.tools ?? []).length > 0}>
                      <Text class="font-mono text-meta text-muted-foreground">
                        {t("settings.mcp.not_callable_note")}
                      </Text>
                    </If>
                  </If>
                </View>
              </If>
            </View>
          );
        })}
      </Section>
      <Section title={t("settings.mcp.section.add")} icon="plus">
        <View class="flex w-full min-w-0 flex-col gap-2 p-3">
          <FieldRow
            label={t("settings.mcp.field.name_label")}
            detail={t("settings.mcp.field.name_description")}
          >
            <Input
              value={mcpName()}
              placeholder="files"
              accessibilityLabel={t("settings.mcp.field.name_label")}
              autoCorrect={false}
              class="h-8 min-w-0 flex-1"
              onChange={(event) => mcpName.set(event.value)}
            />
          </FieldRow>
          <FieldRow
            label={t("settings.mcp.field.target_label")}
            detail={t("settings.mcp.field.target_description")}
          >
            <Input
              value={mcpTarget()}
              placeholder="npx -y some-mcp-server ~/notes"
              accessibilityLabel={t("settings.mcp.field.target_label")}
              autoCorrect={false}
              class="h-8 min-w-0 flex-1"
              onChange={(event) => mcpTarget.set(event.value)}
              onSubmit={submitMcpServer}
            />
          </FieldRow>
          <FieldRow
            label={t("settings.mcp.field.env_label")}
            detail={t("settings.mcp.field.env_description")}
          >
            <Input
              value={mcpPairs()}
              placeholder="TOKEN=${MY_TOKEN}"
              accessibilityLabel={t("settings.mcp.field.env_label")}
              autoCorrect={false}
              class="h-8 min-w-0 flex-1"
              onChange={(event) => mcpPairs.set(event.value)}
              onSubmit={submitMcpServer}
            />
          </FieldRow>
          <If when={mcpFormError() !== null}>
            <Text class="font-mono text-meta text-destructive">{mcpFormError() ?? ""}</Text>
          </If>
          <View class="flex w-full flex-row items-center gap-2">
            <Button
              label={t("settings.mcp.add_button")}
              icon="plus"
              variant="default"
              size="sm"
              onPress={submitMcpServer}
            />
            <Text class="font-mono text-meta text-muted-foreground">
              {t("settings.mcp.save_note")}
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
          <MenuHeading text={t("settings.skills.heading")} />
          <View class="flex flex-row items-center gap-2">
            <Button
              label={t("settings.skills.import_button")}
              icon="download"
              variant="outline"
              size="xs"
              loading={skillImporting()}
              onPress={importSkill}
            />
            <Button
              label={t("settings.skills.new_button")}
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
              label={t("settings.skills.empty.title")}
              detail={t("settings.skills.empty.description")}
            />
          </If>
          {userSkills.map((skill) => (
            <SettingRow label={skill.name} detail={skill.description || skill.path}>
              <Badge
                label={
                  skill.modelInvocation
                    ? t("settings.skills.badge.invocable")
                    : t("settings.skills.badge.not_invoked")
                }
                variant={skill.modelInvocation ? "secondary" : "outline"}
              />
              <Button
                label={t("settings.common.edit")}
                icon="pencil"
                variant="outline"
                size="xs"
                testID={`skill-edit-${skill.name}`}
                onPress={() => openSkillEditor(skill)}
              />
              <Button
                label={t("settings.common.copy_path")}
                icon="copy"
                variant="ghost"
                size="xs"
                onPress={() => copy(skill.path, t("settings.common.path_copied"))}
              />
              <Button
                label={t("settings.common.remove_ellipsis")}
                icon="trash"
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
            <Text class="font-mono text-meta text-destructive">{skillError() ?? ""}</Text>
          </View>
        </If>
        <If when={skillEditorOpen()}>
          <View class="flex w-full min-w-0 flex-col gap-2 border border-border bg-card p-3">
            <Text class="font-mono text-meta font-bold text-foreground">
              {skillEditingPath()
                ? t("settings.skills.editor.edit_title")
                : t("settings.skills.editor.write_title")}
            </Text>
            <FieldRow
              label={t("settings.skills.field.name_label")}
              detail={t("settings.skills.field.name_description")}
              labelWidth="w-32"
            >
              <Input
                value={skillNameInput()}
                placeholder="release-notes"
                accessibilityLabel={t("settings.skills.field.name_accessibility")}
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
              class="min-h-50 w-full"
              onChange={(event) => skillTextInput.set(event.value)}
            />
            <If when={skillError() !== null}>
              <Text class="font-mono text-meta text-destructive">{skillError() ?? ""}</Text>
            </If>
            <View class="flex w-full flex-row flex-wrap items-center justify-between gap-2">
              <Text class="font-mono text-meta text-muted-foreground">
                {t("settings.skills.editor.review_note")}
              </Text>
              <View class="flex flex-row items-center gap-2">
                <If when={skillEditingPath() !== null}>
                  <Button
                    label={t("settings.common.delete")}
                    icon="trash"
                    variant="destructive"
                    size="xs"
                    onPress={() => removeSkill(null, true)}
                  />
                </If>
                <Button
                  label={t("settings.common.cancel")}
                  icon="close"
                  variant="ghost"
                  size="xs"
                  onPress={closeSkillEditor}
                />
                <Button
                  label={t("settings.skills.save_button")}
                  icon="save"
                  variant="default"
                  size="sm"
                  onPress={submitSkillEditor}
                />
              </View>
            </View>
          </View>
        </If>
        <If when={projectSkills.length > 0}>
          <Section title={t("settings.skills.project_section")} icon="folder">
            {projectSkills.map((skill) => (
              <SettingRow label={skill.name} detail={skill.description || skill.path}>
                <Badge
                  label={
                    skill.modelInvocation
                      ? t("settings.skills.badge.invocable")
                      : t("settings.skills.badge.not_invoked")
                  }
                  variant={skill.modelInvocation ? "secondary" : "outline"}
                />
                <Button
                  label={t("settings.common.copy_path")}
                  icon="copy"
                  variant="outline"
                  size="xs"
                  onPress={() => copy(skill.path, t("settings.common.path_copied"))}
                />
              </SettingRow>
            ))}
          </Section>
        </If>
        <Section title={t("settings.skills.agents_section")} icon="sparkles">
          <SettingRow
            label="AGENTS.md"
            detail={t("settings.skills.agents_description", { path: agentsPath })}
          >
            <Button
              label={t("settings.common.copy_path")}
              icon="copy"
              variant="outline"
              size="xs"
              onPress={() => copy(agentsPath, t("settings.common.path_copied"))}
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
      week: t("settings.usage.delta.week_before"),
      month: t("settings.usage.delta.month_before"),
      year: t("settings.usage.delta.year_before"),
    }[period];
    const periodCaption = {
      week: t("settings.usage.period.week_caption"),
      month: t("settings.usage.period.month_caption"),
      year: t("settings.usage.period.year_caption"),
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
      const key = item.model || t("settings.usage.by_model.unknown_model");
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
            <Spinner
              variant="matrix"
              size="sm"
              accessibilityLabel={t("settings.usage.loading_accessibility")}
            />
            <Text class="font-mono text-meta text-muted-foreground">
              {t("settings.usage.loading")}
            </Text>
          </View>
        </If>
        <If when={error !== null}>
          <View class="flex w-full flex-col gap-2 border border-destructive bg-background p-3">
            <Text class="font-mono text-meta text-destructive">{error ?? ""}</Text>
            <Button
              label={t("settings.common.try_again")}
              icon="refresh"
              variant="outline"
              size="xs"
              onPress={loadUsage}
            />
          </View>
        </If>
        <If when={loaded && !loading && error === null && items.length === 0}>
          <EmptyState
            icon="chart"
            title={t("settings.usage.empty.title")}
            description={t("settings.usage.empty.description")}
          />
        </If>
        <If when={!loading && error === null && (items.length > 0 || effectiveLimitUsd !== null || limit.available)}>
          <Section title={t("settings.usage.section.plan")} icon="chart">
            <View class="flex w-full min-w-0 flex-col gap-2 p-3">
              <View class="flex w-full flex-row items-center justify-between gap-2">
                <Text class="font-mono text-meta font-bold text-foreground">
                  {t("settings.usage.cost_limit.label")}
                </Text>
                <Button label={t("settings.usage.cost_limit.check_again")} icon="refresh" variant="outline" size="xs" onPress={() => {
                  model.refresh();
                  loadUsage();
                  reloadSettings();
                }} />
              </View>
              <If when={effectiveLimitUsd !== null}>
                <View class="flex w-full flex-col gap-1">
                  <View class="flex w-full flex-row items-center justify-between gap-2">
                    <Text class="font-mono text-meta text-muted-foreground">
                      {t("settings.usage.cost_limit.used_of", {
                        spent: limitCost === null ? usageMoney(0) : usageMoney(limitCost),
                        limit: usageMoney(effectiveLimitUsd ?? 0),
                        percent: Math.round(usagePercent),
                      })}
                    </Text>
                    <Badge
                      label={
                        limit.available
                          ? limit.state.toUpperCase()
                          : t("settings.usage.cost_limit.unknown")
                      }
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
                <Text class="font-mono text-meta text-muted-foreground">
                  {localizeHostMessage(limit.reason, t("settings.usage.cost_limit.no_limit"))}
                </Text>
              </If>
              <If when={(limit.message ?? limit.remainingLabel ?? "").length > 0}>
                <Text class="font-mono text-meta text-muted-foreground">
                  {[limit.message, limit.remainingLabel]
                    .map((value) => (value ? localizeHostMessage(value) : ""))
                    .filter(Boolean)
                    .join(" · ")}
                </Text>
              </If>
            </View>
          </Section>
        </If>
        <If when={!loading && error === null && items.length > 0}>
          <Section title={t("settings.usage.section.spending")} icon="chart">
            <View class="flex w-full min-w-0 flex-col gap-3 p-3">
              <View
                class={`flex w-full min-w-0 ${
                  platform.idiom === "terminal"
                    ? "flex-col items-stretch gap-2"
                    : "flex-row flex-wrap items-center justify-between gap-2"
                }`}
              >
                <Text
                  class={`min-w-0 font-mono text-meta font-bold text-foreground ${
                    platform.idiom === "terminal" ? "" : "flex-1"
                  }`}
                >
                  {serviceNames.length > 0
                    ? t("settings.usage.spending.service")
                    : periodCaption}
                </Text>
                <If when={serviceNames.length > 0}>
                  <View class={platform.idiom === "terminal" ? "w-full" : ""}>
                    <NativeSelect
                      options={[
                        { value: "", title: t("settings.usage.spending.all_services") },
                        ...serviceNames.map((name) => ({ value: name, title: name })),
                      ]}
                      value={service}
                      accessibilityLabel={t("settings.usage.spending.service")}
                      size="sm"
                      onChange={(event) => usageService.set(event.value)}
                    />
                  </View>
                </If>
                <If when={platform.idiom !== "terminal"}>
                  <View role="group" accessibilityLabel={t("settings.usage.spending.period_accessibility")}>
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
                      <ToggleGroupItem
                        value="week"
                        label={t("settings.usage.period.week_label")}
                      />
                      <ToggleGroupItem
                        value="month"
                        label={t("settings.usage.period.month_label")}
                      />
                      <ToggleGroupItem
                        value="year"
                        label={t("settings.usage.period.year_label")}
                      />
                    </ToggleGroup>
                  </View>
                </If>
              </View>
              <If when={platform.idiom === "terminal"}>
                <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                  {(["week", "month", "year"] as const).map((value) => {
                    const label =
                      value === "week"
                        ? t("settings.usage.period.week_label")
                        : value === "month"
                          ? t("settings.usage.period.month_label")
                          : t("settings.usage.period.year_label");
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
                <View class="flex flex-col gap-1">
                  <Text class="font-mono text-meta font-bold text-muted-foreground">
                    {periodCaption.toUpperCase()}
                  </Text>
                  <Text class="font-mono text-heading font-bold text-foreground">
                    {usageMoney(currentCost)}
                  </Text>
                </View>
                <If when={delta !== null}>
                  <Text class="font-mono text-meta text-muted-foreground">
                    {t("settings.usage.delta.line", {
                      arrow: (delta ?? 0) >= 0 ? "↑" : "↓",
                      percent: Math.abs(Math.round((delta ?? 0) * 100)),
                      label: deltaLabel,
                    })}
                  </Text>
                </If>
              </View>
              <If when={currentCost > 0}>
                <View class="flex w-full min-w-0 flex-col gap-1">
                  <View
                    role="image"
                    accessibilityLabel={t("settings.usage.chart.accessibility")}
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
                    <Text class="font-mono text-meta text-muted-foreground">
                      {buckets[0]?.label ?? ""}
                    </Text>
                    <If when={buckets.length > 2}>
                      <Text class="font-mono text-meta text-muted-foreground">
                        {buckets[Math.floor((buckets.length - 1) / 2)]?.label ?? ""}
                      </Text>
                    </If>
                    <If when={buckets.length > 1}>
                      <Text class="font-mono text-meta text-muted-foreground">
                        {buckets[buckets.length - 1]?.label ?? ""}
                      </Text>
                    </If>
                  </View>
                  <If when={hasHover && hoveredBucket !== null}>
                    <Text class="font-mono text-meta text-foreground">
                      {t("settings.usage.chart.hover", {
                        date: hoveredBucket?.aria ?? "",
                        cost: usageMoney(hoveredBucket?.cost ?? 0),
                        total: usageMoney(hoveredBucket?.total ?? 0),
                      })}
                    </Text>
                  </If>
                </View>
              </If>
              <If when={currentCost <= 0}>
                <Text class="font-mono text-meta text-muted-foreground">
                  {t("settings.usage.spending.nothing_spent")}
                </Text>
              </If>
              <View class="flex w-full flex-row flex-wrap gap-2">
                {[
                  [t("settings.usage.stats.conversations"), found.length.toLocaleString()],
                  [t("settings.usage.stats.turns"), turns.toLocaleString()],
                  [
                    platform.idiom === "terminal"
                      ? t("settings.usage.stats.per_chat")
                      : t("settings.usage.stats.per_conversation"),
                    found.length > 0 ? usageMoney(currentCost / found.length) : "—",
                  ],
                  [t("settings.usage.stats.input_tokens"), formatTokens(inputTokens)],
                  [t("settings.usage.stats.output_tokens"), formatTokens(outputTokens)],
                ].map(([label, value]) => (
                  <View class="flex min-w-25 flex-1 flex-col gap-1 border border-border bg-card p-2">
                    <Text class="font-mono text-meta text-muted-foreground">{label}</Text>
                    <Text class="font-mono text-meta font-bold text-foreground">{value}</Text>
                  </View>
                ))}
              </View>
            </View>
          </Section>
          <If when={modelRows.length > 0}>
            <Section title={t("settings.usage.section.by_model")} icon="cpu">
              <View class="flex w-full min-w-0 flex-col">
                {modelRows.map((row) => {
                  const share =
                    currentCost > 0
                      ? (row.cost / currentCost) * 100
                      : found.length > 0
                        ? (row.count / found.length) * 100
                        : 0;
                  return (
                    <View class="flex w-full min-w-0 flex-col gap-1 border-b border-border p-3 last:border-b-0">
                      <View class="flex w-full flex-row items-center justify-between gap-2">
                        <Text class="min-w-0 flex-1 truncate font-mono text-meta font-bold text-foreground">
                          {row.model}
                        </Text>
                        <Text class="shrink-0 font-mono text-meta text-muted-foreground">
                          {t(
                            row.count === 1
                              ? "settings.usage.by_model.count_one"
                              : "settings.usage.by_model.count_many",
                            { count: row.count, share: Math.round(share) },
                          )}
                        </Text>
                        <Text class="shrink-0 font-mono text-meta text-foreground">
                          {row.cost > 0
                            ? usageMoney(row.cost)
                            : row.unknown
                              ? t("settings.usage.by_model.no_price")
                              : usageMoney(0)}
                        </Text>
                      </View>
                      <View class="flex h-2 w-full overflow-hidden bg-secondary">
                        <View
                          class="h-2 bg-primary"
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
            <Text class="font-mono text-meta text-muted-foreground">
              {t("settings.usage.by_model.unknown_note")}
            </Text>
          </If>
        </If>
        <If when={snapshot().usage.available}>
          <Section title={t("settings.usage.section.this_conversation")} icon="inbox">
            <SettingRow label={t("settings.usage.this_conversation.model")}>
              <Text class="font-mono text-meta text-foreground">
                {snapshot().usage.model ?? t("settings.usage.this_conversation.unknown_model")}
              </Text>
            </SettingRow>
            <SettingRow label={t("settings.usage.stats.turns")}>
              <Text class="font-mono text-meta text-foreground">
                {String(snapshot().usage.userTurns)}
              </Text>
            </SettingRow>
            <SettingRow label={t("settings.usage.this_conversation.cost")}>
              <Text class="font-mono text-meta text-foreground">
                {snapshot().usage.costUsd === null
                  ? "$--"
                  : usageMoney(snapshot().usage.costUsd ?? 0)}
              </Text>
            </SettingRow>
          </Section>
        </If>
        <Text class="font-mono text-body leading-relaxed text-muted-foreground">
          {t("settings.usage.footer")}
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
        title: t("settings.workspaces.remove_worktree.title"),
        body: t("settings.workspaces.remove_worktree.body", { path: worktree.path }),
        confirmLabel: t("settings.common.remove"),
        danger: true,
        onConfirm: () => {
          if (!model.client.removeWorktree) {
            model.toast(t("settings.workspaces.remove_worktree.unavailable"), undefined, "danger");
            return;
          }
          const cwd =
            snapshot().worktrees.repositoryRoot ||
            snapshot().projectRoot ||
            snapshot().currentProject.root ||
            snapshot().cwd;
          showResult(
            model.client.removeWorktree(cwd, worktree.path),
            t("settings.workspaces.remove_worktree.error"),
            t("settings.workspaces.remove_worktree.removed", {
              name: worktree.branch ?? worktree.path,
            }),
          );
        },
      });
    };
    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <View class="flex w-full min-w-0 flex-col gap-2">
          <View class="flex w-full flex-row items-baseline justify-between gap-2">
            <MenuHeading text={t("settings.workspaces.no_project_heading")} />
            <If when={workspaceItems().length > 0}>
              <Text class="min-w-0 truncate font-mono text-meta text-muted-foreground">
                {t("settings.workspaces.total_size", {
                  size: formatBytes(workspaceTotalBytes()),
                })}
              </Text>
            </If>
          </View>
          <If when={workspaceLoading()}>
            <View class="flex flex-row items-center gap-2">
              <Spinner
                variant="matrix"
                size="sm"
                accessibilityLabel={t("settings.workspaces.loading_accessibility")}
              />
              <Text class="font-mono text-meta text-muted-foreground">
                {t("settings.workspaces.loading")}
              </Text>
            </View>
          </If>
          <If when={workspaceError() !== null}>
            <View class="flex flex-col gap-1 border border-destructive bg-background p-2">
              <Text class="font-mono text-meta text-destructive">
                {workspaceError() ?? ""}
              </Text>
              <Button
                label={t("settings.common.try_again")}
                icon="refresh"
                variant="outline"
                size="xs"
                onPress={loadWorkspaces}
              />
            </View>
          </If>
          <If
            when={
              !workspaceLoading() &&
              workspaceError() === null &&
              workspaceItems().length === 0
            }
          >
            <EmptyState
              icon="folder"
              title={t("settings.workspaces.no_project_empty.title")}
              description={t("settings.workspaces.no_project_empty.description")}
            />
          </If>
          <If when={workspaceItems().length > 0}>
            <View class="flex w-full min-w-0 flex-col border border-border bg-background">
              {workspaceItems().map((item) => {
                const liveOwner =
                  item.owners.find((entry) => !entry.trashed) ?? null;
                const labels = item.owners.map((entry) => entry.title || entry.id);
                const hasTrash = item.owners.some((entry) => entry.trashed);
                const hasArchived = item.owners.some(
                  (entry) => entry.archived && !entry.trashed,
                );
                return (
                  <View
                    testID={`workspace-row-${item.id}`}
                    class="flex w-full min-w-0 flex-col gap-1 border-b border-border px-3 py-2 last:border-b-0"
                  >
                    <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                      <Text class="min-w-0 flex-1 truncate font-mono text-meta font-bold text-foreground">
                        {labels.length > 0
                          ? labels.join(", ")
                          : t("settings.workspaces.unused")}
                      </Text>
                      <If when={hasTrash}>
                        <Badge
                          label={t("settings.workspaces.badge.trash")}
                          variant="secondary"
                        />
                      </If>
                      <If when={hasArchived}>
                        <Badge
                          label={t("settings.workspaces.badge.archived")}
                          variant="outline"
                        />
                      </If>
                      <Text class="font-mono text-meta text-muted-foreground">
                        {formatBytes(item.bytes)}
                      </Text>
                    </View>
                    <Text class="min-w-0 truncate font-mono text-meta text-muted-foreground">
                      {`${item.path} · ${t(
                        item.files === 1
                          ? "settings.workspaces.file_count_one"
                          : "settings.workspaces.file_count_many",
                        { count: item.files },
                      )}${item.partial ? "+" : ""}`}
                    </Text>
                    <View class="flex w-full flex-row flex-wrap items-center gap-2">
                      <If when={liveOwner !== null}>
                        <Button
                          label={t("settings.common.open")}
                          icon="external-link"
                          variant="outline"
                          size="xs"
                          accessibilityLabel={t(
                            "settings.workspaces.open_accessibility",
                            { id: item.id },
                          )}
                          onPress={() => {
                            if (liveOwner) {
                              openWorkspaceOwner(liveOwner);
                            }
                          }}
                        />
                      </If>
                      <Button
                        label={t("settings.workspaces.transfer.copy_button")}
                        icon="copy"
                        variant="outline"
                        size="xs"
                        disabled={current.busy}
                        accessibilityLabel={t(
                          "settings.workspaces.transfer.copy_accessibility",
                          { id: item.id },
                        )}
                        onPress={() => transferWorkspace(item, "copy")}
                      />
                      <Button
                        label={t("settings.workspaces.transfer.move_button")}
                        icon="arrow-right"
                        variant="outline"
                        size="xs"
                        disabled={!item.canMove || current.busy}
                        accessibilityLabel={t(
                          "settings.workspaces.transfer.move_accessibility",
                          { id: item.id },
                        )}
                        onPress={() => transferWorkspace(item, "move")}
                      />
                      <Button
                        label={t("settings.workspaces.cleanup.button")}
                        icon="trash"
                        variant="destructive"
                        size="xs"
                        disabled={!item.removable}
                        accessibilityLabel={t(
                          "settings.workspaces.cleanup.accessibility",
                          { id: item.id },
                        )}
                        onPress={() => cleanupWorkspace(item)}
                      />
                    </View>
                    <If when={!item.canMove && (item.moveReason ?? "").length > 0}>
                      <Text class="font-mono text-meta text-muted-foreground">
                        {localizeHostMessage(item.moveReason)}
                      </Text>
                    </If>
                    <If when={!item.removable && item.owners.length > 0}>
                      <Text class="font-mono text-meta text-muted-foreground">
                        {t("settings.workspaces.cleanup.referenced", {
                          count: item.owners.length,
                        })}
                      </Text>
                    </If>
                  </View>
                );
              })}
            </View>
          </If>
        </View>
        <MenuHeading text={t("settings.workspaces.folders_heading")} />
        <If when={projects.length === 0}>
          <EmptyState
            icon="folder"
            title={t("settings.workspaces.empty.title")}
            description={t("settings.workspaces.empty.description")}
          />
        </If>
        <If when={projects.length > 0}>
          <View class="flex w-full min-w-0 flex-col border border-border bg-background">
            {projects.map((project) => (
              <View class="flex w-full min-w-0 flex-row items-center gap-2 border-b border-border px-3 py-2 last:border-b-0">
                <PixelIcon name="folder" size="sm" tone="muted" />
                <View class="flex min-w-0 flex-1 flex-col">
                  <View class="flex flex-row items-center gap-2">
                    <Text class="min-w-0 truncate font-mono text-meta font-bold text-foreground">
                      {project.name || project.cwd}
                    </Text>
                    <If when={!project.exists}>
                      <Badge
                        label={t("settings.workspaces.badge.missing")}
                        variant="destructive"
                      />
                    </If>
                  </View>
                  <Text class="min-w-0 truncate font-mono text-meta text-muted-foreground">
                    {`${project.cwd}${project.branch ? ` · ${project.branch}` : ""} · ${t(
                      project.sessions === 1
                        ? "settings.workspaces.session_count_one"
                        : "settings.workspaces.session_count_many",
                      { count: project.sessions },
                    )}`}
                  </Text>
                </View>
                <Button
                  label={t("settings.common.open")}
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
        <View class="flex w-full flex-col gap-2">
          <View class="flex w-full flex-row items-baseline justify-between gap-2">
            <MenuHeading text={t("settings.workspaces.worktrees_heading")} />
            <If when={owner.length > 0}>
              <Text class="min-w-0 truncate font-mono text-meta text-muted-foreground">
                {t("settings.workspaces.owner", { owner })}
              </Text>
            </If>
          </View>
          <If when={list.length === 0}>
            <EmptyState
              icon="git-merge"
              title={t("settings.workspaces.worktrees_empty.title")}
              description={localizeHostMessage(
                worktrees.reason,
                t("settings.workspaces.worktrees_empty.description"),
              )}
            />
          </If>
          <View class="flex w-full min-w-0 flex-col border border-border bg-background">
            {list.map((worktree) => (
              <View class="flex w-full min-w-0 flex-col gap-1 border-b border-border px-3 py-2 last:border-b-0">
                <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                  <Text class="min-w-0 flex-1 truncate font-mono text-meta font-bold text-foreground">
                    {worktree.branch ?? t("settings.workspaces.worktree.detached_head")}
                  </Text>
                  <If when={worktree.isCurrent}>
                    <Badge label={t("settings.workspaces.worktree.current")} variant="accent" />
                  </If>
                  <If when={worktree.isMain}>
                    <Badge label={t("settings.workspaces.worktree.main")} variant="outline" />
                  </If>
                  <If when={worktree.locked}>
                    <Badge label={t("settings.workspaces.worktree.locked")} variant="secondary" />
                  </If>
                  <If when={worktree.dirty === true}>
                    <Badge label={t("settings.workspaces.worktree.dirty")} variant="destructive" />
                  </If>
                  <If when={worktree.dirty === false}>
                    <Badge label={t("settings.workspaces.worktree.clean")} variant="outline" />
                  </If>
                </View>
                <Text class="min-w-0 truncate font-mono text-meta text-muted-foreground">
                  {worktree.path}
                </Text>
                <Text class="min-w-0 font-mono text-meta text-muted-foreground">
                  {[
                    owner ? t("settings.workspaces.worktree.repository", { owner }) : "",
                    worktree.head
                      ? t("settings.workspaces.worktree.head", { head: worktree.head.slice(0, 8) })
                      : t("settings.workspaces.worktree.no_commits"),
                    worktree.dirty === true
                      ? t("settings.workspaces.worktree.uncommitted")
                      : worktree.dirty === false
                        ? t("settings.workspaces.worktree.clean")
                        : localizeHostMessage(
                            worktree.dirtyReason,
                            t("settings.workspaces.worktree.unknown_status"),
                          ),
                    t(
                      worktree.runningSessions === 1
                        ? "settings.workspaces.worktree.active_conversations_one"
                        : "settings.workspaces.worktree.active_conversations_many",
                      { count: worktree.runningSessions },
                    ),
                    worktree.locked
                      ? worktree.lockReason
                        ? t("settings.workspaces.worktree.locked_with_reason", {
                            reason: localizeHostMessage(worktree.lockReason),
                          })
                        : t("settings.workspaces.worktree.locked")
                      : "",
                    worktree.prunable
                      ? worktree.prunableReason
                        ? t("settings.workspaces.worktree.prunable_with_reason", {
                            reason: localizeHostMessage(worktree.prunableReason),
                          })
                        : t("settings.workspaces.worktree.prunable_only")
                      : "",
                  ]
                    .filter((value) => value.length > 0)
                    .join(" · ")}
                </Text>
                <View class="flex w-full flex-row flex-wrap items-center gap-2">
                  <Button
                    label={t("settings.common.open")}
                    icon="external-link"
                    variant="outline"
                    size="xs"
                    onPress={() => {
                      close();
                      model.selectProject(worktree.path);
                    }}
                  />
                  <Button
                    label={t("settings.common.remove_ellipsis")}
                    icon="trash"
                    variant="destructive"
                    size="xs"
                    disabled={!worktree.canRemove || current.busy}
                    onPress={() => removeWorktree(worktree)}
                  />
                </View>
                <If when={!worktree.canRemove && (worktree.removeReason ?? "").length > 0}>
                  <Text class="font-mono text-meta text-muted-foreground">
                    {localizeHostMessage(worktree.removeReason)}
                  </Text>
                </If>
              </View>
            ))}
          </View>
        </View>
        <Text class="font-mono text-meta text-muted-foreground">
          {t("settings.workspaces.footer")}
        </Text>
      </View>
    );
  };

  const renderTrash = () => (
    <View class="flex w-full min-w-0 flex-col gap-3">
      <If when={trashError() !== null}>
        <View class="flex flex-col gap-1 border border-destructive bg-background p-2">
          <Text class="font-mono text-meta text-destructive">{trashError() ?? ""}</Text>
          <Button
            label={t("settings.common.try_again")}
            icon="refresh"
            variant="outline"
            size="xs"
            onPress={loadTrash}
          />
        </View>
      </If>
      <If when={trashLoading()}>
        <View class="flex flex-row items-center gap-2">
          <Spinner
            variant="matrix"
            size="sm"
            accessibilityLabel={t("settings.trash.loading_accessibility")}
          />
          <Text class="font-mono text-meta text-muted-foreground">
            {t("settings.trash.loading")}
          </Text>
        </View>
      </If>
      <If when={!trashLoading() && trashItems().length === 0 && trashError() === null}>
        <EmptyState
          icon="trash"
          title={t("settings.trash.empty.title")}
          description={t("settings.trash.empty.description")}
        />
      </If>
      <View class="flex w-full min-w-0 flex-col border border-border bg-background">
        {trashItems().map((item) => (
          <View class="flex w-full min-w-0 flex-row items-center gap-2 border-b border-border px-3 py-2 last:border-b-0">
            <PixelIcon name="archive" size="sm" tone="muted" />
            <View class="flex min-w-0 flex-1 flex-col">
              <Text class="min-w-0 truncate font-mono text-meta font-bold text-foreground">
                {item.title || item.id}
              </Text>
              <Text class="min-w-0 truncate font-mono text-meta text-muted-foreground">
                {[item.cwd || t("settings.trash.no_project"), item.deletedAt]
                  .filter(Boolean)
                  .join(" · ")}
              </Text>
            </View>
            <Button
              label={t("settings.trash.restore_button")}
              icon="undo"
              variant="outline"
              size="xs"
              onPress={() => restoreTrash(item)}
            />
            <Button
              label={t("settings.trash.delete_button")}
              icon="trash"
              variant="destructive"
              size="xs"
              onPress={() => purgeTrash(item)}
            />
          </View>
        ))}
      </View>
      <Text class="font-mono text-meta text-muted-foreground">
        {t("settings.trash.footer")}
      </Text>
    </View>
  );

  const renderAbout = () => {
    const recovery = snapshot().recovery;
    const inbox = snapshot().inbox;
    const app = appInfo();
    const paths = info();
    const service = health();
    const serviceBusy = service?.server?.busy === true;
    const serviceStatus = service
      ? `${t(serviceBusy ? "settings.about.health.busy" : "settings.about.health.idle")} · ${t(
          "settings.about.health.version",
          { version: service.server?.version ?? service.version ?? "" },
        )} · ${t("settings.about.health.clients", {
          clients: service.server?.clients ?? 0,
          terminals: service.terminals ?? 0,
        })}`
      : "";
    const serviceStorage = service
      ? `${formatBytes(service.storageBytes ?? 0)} · ${t("settings.about.health.files", {
          count: service.storageFiles ?? 0,
        })}${service.storagePartial ? ` · ${t("settings.about.health.partial")}` : ""}${
          service.diskFreeBytes != null
            ? ` · ${t("settings.about.health.disk_free", {
                size: formatBytes(service.diskFreeBytes),
              })}`
            : ""
        }`
      : "";
    const serviceSessions = service
      ? t("settings.about.health.sessions_detail", {
          sessions: service.sessionCount ?? 0,
          trash: service.trashedCount ?? 0,
          workspaces: service.workspaceCount ?? 0,
          workspaceSize: formatBytes(service.workspaceBytes ?? 0),
          workspaceFiles: service.workspaceFiles ?? 0,
        })
      : "";
    const serviceGit = service
      ? service.gitAvailable
        ? service.gitRepo
          ? `${service.gitRepo}${
              service.gitBranch ? ` · ${service.gitBranch}` : ""
            } · ${
              service.gitDirty
                ? t("settings.about.health.git_dirty")
                : t("settings.about.health.git_clean")
            }`
          : t("settings.about.health.git_available")
        : t("settings.about.health.git_missing")
      : "";
    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <View class="flex w-full min-w-0 flex-row items-center gap-3 border border-border bg-background p-3">
          <Text class="font-display text-display font-bold text-foreground">
            {t("settings.about.logo")}
          </Text>
          <View class="flex min-w-0 flex-1 flex-col">
            <Text class="font-mono text-meta font-bold text-foreground">
              {`Dot Code ${app.version ?? "1.0.0"}`}
            </Text>
            <Text class="font-mono text-meta text-muted-foreground">
              {t("settings.about.tagline")}
            </Text>
          </View>
        </View>
        <If
          when={
            recovery.available &&
            (recovery.needsRecovery || recoveryCardState() !== null)
          }
        >
          <RecoveryCard
            view={() => recoveryView()}
            onRecover={performRecover}
            onReset={applyResetConfig}
            onExport={exportDiagnostics}
            onOpenDataDir={openDataDir}
            onViewDiagnostics={copyDiagnostics}
          />
        </If>
        <Section title={t("settings.about.section.locations")} icon="folder">
          <SettingRow
            label={t("settings.about.data_dir.label")}
            detail={paths?.dataDir ?? paths?.home ?? t("settings.common.unavailable")}
          >
            <Button
              label={t("settings.common.open")}
              variant="outline"
              size="xs"
              icon="folder"
              disabled={!paths?.dataDir && !paths?.home}
              onPress={openDataDir}
            />
            <Button
              label={t("settings.common.copy_path")}
              icon="copy"
              variant="outline"
              size="xs"
              disabled={!(paths?.dataDir || paths?.home)}
              onPress={() =>
                copy(paths?.dataDir ?? paths?.home ?? "", t("settings.common.path_copied"))
              }
            />
          </SettingRow>
          <SettingRow
            label={t("settings.about.configuration.label")}
            detail={paths?.configPath ?? t("settings.common.unavailable")}
          >
            <Button
              label={t("settings.common.open")}
              icon="external-link"
              variant="outline"
              size="xs"
              disabled={!paths?.configPath}
              onPress={() => openPath(paths?.configPath ?? "")}
            />
            <Button
              label={t("settings.common.copy_path")}
              icon="copy"
              variant="outline"
              size="xs"
              disabled={!paths?.configPath}
              onPress={() => copy(paths?.configPath ?? "", t("settings.common.path_copied"))}
            />
          </SettingRow>
          <SettingRow
            label={t("settings.about.conversations.label")}
            detail={paths?.sessionsPath ?? t("settings.common.unavailable")}
          >
            <Button
              label={t("settings.common.open")}
              icon="external-link"
              variant="outline"
              size="xs"
              disabled={!paths?.sessionsPath}
              onPress={() => openPath(paths?.sessionsPath ?? "")}
            />
            <Button
              label={t("settings.common.copy_path")}
              icon="copy"
              variant="outline"
              size="xs"
              disabled={!paths?.sessionsPath}
              onPress={() => copy(paths?.sessionsPath ?? "", t("settings.common.path_copied"))}
            />
          </SettingRow>
          <SettingRow
            label={t("settings.pages.trash")}
            detail={paths?.trashPath ?? t("settings.common.unavailable")}
          >
            <Button
              label={t("settings.common.open")}
              icon="external-link"
              variant="outline"
              size="xs"
              disabled={!paths?.trashPath}
              onPress={() => openPath(paths?.trashPath ?? "")}
            />
            <Button
              label={t("settings.common.copy_path")}
              icon="copy"
              variant="outline"
              size="xs"
              disabled={!paths?.trashPath}
              onPress={() => copy(paths?.trashPath ?? "", t("settings.common.path_copied"))}
            />
          </SettingRow>
        </Section>
        <Section title={t("settings.about.section.health")} icon="check">
          <If when={!recovery.needsRecovery}>
            <SettingRow
              label={t("settings.about.recovery.label")}
              detail={localizeHostMessage(
                recovery.reason,
                t("settings.about.recovery.healthy"),
              )}
            >
              <Badge
                label={t("settings.about.recovery.healthy")}
                variant="accent"
              />
            </SettingRow>
          </If>
          <If when={recovery.issues.length > 0}>
            <View class="flex w-full min-w-0 flex-col gap-1 border-b border-border px-3 py-2">
              {recovery.issues.map((issue) => (
                <Text class="font-mono text-meta text-destructive">
                  {`${localizeHostMessage(issue.summary)}${issue.path ? ` (${issue.path})` : ""}`}
                </Text>
              ))}
            </View>
          </If>
          <SettingRow
            label={t("settings.about.inbox.label")}
            detail={
              inbox.available
                ? t(
                    inbox.messages.length === 1
                      ? "settings.about.inbox.status_one"
                      : "settings.about.inbox.status_many",
                    {
                      unread: inbox.unreadCount,
                      messages: inbox.messages.length,
                    },
                  )
                : localizeHostMessage(
                    inbox.reason,
                    t("settings.about.inbox.unavailable"),
                  )
            }
          >
            <Badge
              label={
                inbox.available
                  ? inbox.unreadCount > 0
                    ? t("settings.about.inbox.badge_unread")
                    : t("settings.about.inbox.badge_clear")
                  : t("settings.common.unavailable")
              }
              variant={inbox.available && inbox.unreadCount > 0 ? "accent" : "outline"}
            />
          </SettingRow>
          <If when={inbox.messages.length > 0}>
            <View class="flex w-full min-w-0 flex-col gap-1 border-b border-border px-3 py-2">
              {inbox.messages.slice(0, 5).map((message) => (
                <Text class="min-w-0 truncate font-mono text-meta text-muted-foreground">
                  {`${message.sender}: ${localizeHostMessage(message.body)}`}
                </Text>
              ))}
            </View>
          </If>
          <If when={healthLoading()}>
            <View class="flex flex-row items-center gap-2 px-3 py-2">
              <Spinner
                variant="matrix"
                size="sm"
                accessibilityLabel={t("settings.about.health.loading_accessibility")}
              />
              <Text class="font-mono text-meta text-muted-foreground">
                {t("settings.about.health.loading")}
              </Text>
            </View>
          </If>
          <If when={healthError() !== null}>
            <View class="flex w-full flex-col gap-1 border-b border-border px-3 py-2">
              <Text class="font-mono text-meta text-destructive">
                {healthError() ?? ""}
              </Text>
              <Button
                label={t("settings.common.try_again")}
                icon="refresh"
                variant="outline"
                size="xs"
                onPress={loadHealth}
              />
            </View>
          </If>
          <If when={service !== null}>
            <SettingRow
              label={t("settings.about.health.status_label")}
              detail={serviceStatus}
            >
              <Badge
                label={t(
                  serviceBusy
                    ? "settings.about.health.busy_badge"
                    : "settings.about.health.idle_badge",
                )}
                variant={serviceBusy ? "accent" : "outline"}
              />
              <Button
                label={t("settings.about.health.refresh_button")}
                icon="refresh"
                variant="outline"
                size="xs"
                onPress={loadHealth}
              />
            </SettingRow>
            <SettingRow
              label={t("settings.about.health.sessions_label")}
              detail={serviceSessions}
            />
            <SettingRow
              label={t("settings.about.health.storage_label")}
              detail={serviceStorage}
            />
            <SettingRow
              label={t("settings.about.health.git_label")}
              detail={serviceGit}
            />
            <SettingRow
              label={t("settings.about.health.mcp_label")}
              detail={t("settings.about.health.mcp_not_callable", {
                count: service?.mcpServerCount ?? 0,
              })}
            />
          </If>
          <SettingRow
            label={t("settings.about.diagnostics.label")}
            detail={t("settings.about.diagnostics.description")}
          >
            <Button
              label={t("settings.about.diagnostics.copy_button")}
              icon="copy"
              variant="outline"
              size="xs"
              onPress={copyDiagnostics}
            />
            <Button
              label={t("settings.about.diagnostics.export_button")}
              icon="download"
              variant="outline"
              size="xs"
              onPress={exportDiagnostics}
            />
            <Button
              label={t("settings.about.data_dir.open_button")}
              variant="outline"
              size="xs"
              icon="folder"
              onPress={openDataDir}
            />
          </SettingRow>
          <If when={!recovery.needsRecovery}>
            <SettingRow
              label={t("settings.about.backup.label")}
              detail={localizeHostMessage(
                recovery.backupReason,
                t("settings.about.backup.description"),
              )}
            >
              <Button
                label={t("settings.about.backup.button")}
                icon="save"
                variant="outline"
                size="xs"
                disabled={
                  !recovery.needsRecovery ||
                  !recovery.backupAvailable ||
                  typeof model.client.recoverFromBackup !== "function"
                }
                onPress={recover}
              />
            </SettingRow>
          </If>
        </Section>
        <Text class="font-mono text-meta text-muted-foreground">
          {t("settings.about.footer")}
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
      accessibilityLabel={t("settings.window.title")}
      accessibilityDescription={t("settings.window.pages_accessibility")}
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
        class={`pointer-events-auto relative z-50 flex max-h-full min-w-0 flex-row overflow-hidden border border-border bg-background font-mono text-foreground outline-none ${
          platform.idiom === "terminal"
            ? "h-full w-full flex-1 self-stretch"
            : "h-140 w-225 max-w-full"
        }`}
      >
        <View
          testID="settings-nav"
          class="flex w-45 shrink-0 flex-col gap-1 border-r border-border bg-card p-2"
        >
          <Text class="px-2 pb-1 pt-1 font-mono text-meta font-bold tracking-caps text-muted-foreground">
            {t("settings.nav.title")}
          </Text>
          <Scroll class="min-h-0 flex-1">
            <View class="flex w-full min-w-0 flex-col gap-1 pb-2">
              {PAGES.map((entry) => (
                <View class="flex w-full flex-col">
                  <If when={entry.groupKey !== undefined}>
                    <MenuHeading text={t(entry.groupKey ?? "settings.pages.dot_code")} />
                  </If>
                  <View
                    role="button"
                    focusable
                    accessibilityLabel={t("settings.nav.page_accessibility", {
                      page: t(entry.labelKey),
                    })}
                    accessibilityState={{ selected: page() === entry.id }}
                    onPress={() => setPage(entry.id)}
                    onKeyDown={(event) => {
                      if (event.key === "Enter" || event.key === " ") {
                        setPage(entry.id);
                      }
                    }}
                    class={`flex w-full cursor-pointer flex-row items-center gap-2 border-l-2 p-2 focus-visible:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring ${
                      compactUi() ? "min-h-7" : "min-h-8"
                    } ${
                      page() === entry.id
                        ? "border-l-primary bg-secondary font-bold text-foreground"
                        : "border-l-transparent text-muted-foreground hover:bg-secondary hover:text-foreground"
                    }`}
                  >
                    <PixelIcon
                      name={entry.icon}
                      size="sm"
                      tone={page() === entry.id ? "primary" : "muted"}
                    />
                    <Text class="min-w-0 flex-1 truncate font-mono text-meta">
                      {t(entry.labelKey)}
                    </Text>
                  </View>
                </View>
              ))}
            </View>
          </Scroll>
        </View>
        <View class="flex min-h-0 min-w-0 flex-1 justify-center">
          <View class="flex min-h-0 w-full min-w-0 max-w-settings flex-col">
          <View class="flex w-full shrink-0 flex-row items-start gap-2 border-b border-border px-4 py-3">
            <View class="flex min-w-0 flex-1 flex-col gap-1">
              <View class="flex flex-row items-center gap-2">
                <PixelIcon name={pageIcon()} size="md" tone="muted" />
                <Text testID="settings-page-title" class="font-mono text-body font-bold text-foreground">
                  {t(HEADS[page()][0])}
                </Text>
              </View>
              <Text class="font-mono text-body leading-relaxed text-muted-foreground">
                {t(HEADS[page()][1])}
              </Text>
            </View>
            <IconButton
              icon="close"
              label={t("settings.window.close_accessibility")}
              terminalGlyph={`[${t("settings.window.close")}]`}
              tooltipPlacement="bottom"
              tooltipAlign="end"
              onPress={close}
            />
          </View>
          <Scroll testID="settings-scroll" class="min-h-0 flex-1">
            <View class="flex w-full min-w-0 flex-col p-4">{renderPage()}</View>
          </Scroll>
          </View>
        </View>
      </View>
    </ModalDialog>
  );
}

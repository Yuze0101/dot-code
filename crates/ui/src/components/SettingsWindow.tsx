import { cleanup, signal, Scroll, Text, View } from "nsh";
import { Dialog as ModalDialog } from "nsh/base";
import {
  AsciiMeter,
  Badge,
  Button,
  Input,
  Kbd,
  KeyValueList,
  ListPicker,
  NoticeBanner,
  PixelIcon,
  SettingsList,
  Switch,
  ThemeSwatches,
  ToggleGroup,
  ToggleGroupItem,
  type SettingsGroup,
  type SettingsRow,
  type ThemeOption,
} from "nsh-glyph";
import type { ContextDetailsView } from "./ContextMeter";
import { effortLabel } from "../reasoning";
import {
  IntegrationList,
  type IntegrationItem,
  type IntegrationListProps,
} from "./IntegrationList";
import {
  ToolPermissionsTable,
  type PermissionEffect,
  type ToolPermissionRow,
} from "./ToolPermissionsTable";
import { formatTokens, read, type Readable } from "./shared";

export type SettingsPage =
  | "general"
  | "appearance"
  | "models"
  | "context"
  | "shortcuts"
  | "tools"
  | "data"
  | "about";

export type SettingsColorScheme = "light" | "dark" | "system";

export type SettingsApplyResult =
  | { ok?: boolean; error?: string | null }
  | string
  | null
  | void;

export type SettingsApplyHandler = (
  id: string,
  value: string,
) => SettingsApplyResult | Promise<SettingsApplyResult>;

export interface SettingsProfileView {
  name: string;
  label: string;
  provider?: string | null;
  apiBase?: string | null;
  model?: string | null;
  defaultModel?: string | null;
  credential?: string | null;
  credentialReady?: boolean;
  oauth?: boolean;
  oauthAccount?: string | null;
  default?: boolean;
}

export interface SettingsModelView {
  id: string;
  label?: string | null;
  description?: string | null;
  meta?: string | null;
  badge?: string | null;
  disabled?: boolean;
  disabledReason?: string | null;
  reasoning_efforts?: string[] | null;
}

export interface SettingsModelCatalog {
  connection: string;
  loading: boolean;
  models: SettingsModelView[];
  error: string | null;
}

export interface SettingsSnapshot {
  projectName?: string | null;
  projectPath?: string | null;
  branch?: string | null;
  sessionTitle?: string | null;
  sessionId?: string | null;
  activeSession?: boolean;
  connection: string;
  model: string;
  reasoningEffort?: string | null;
  defaultConnection?: string | null;
  defaultModel?: string | null;
  profiles: SettingsProfileView[];
  models: SettingsModelCatalog;
  oauthPending?: boolean;
  oauthAccount?: string | null;
  contextUsed?: number | null;
  contextWindow?: number | null;
  contextDetails?: ContextDetailsView | null;
  cacheHitPercent?: number | null;
  costUsd?: number | null;
  approvalPolicy: string;
  allSessions: boolean;
  archivedView: boolean;
  archived?: boolean;
  archivedAt?: string | null;
  totalSessions?: number;
  themeId: string;
  colorScheme: SettingsColorScheme;
  contextFilePath?: string | null;
  integrations?: IntegrationItem[];
}

export interface SettingsShortcut {
  id: string;
  label: string;
  keys: string;
  description?: string | null;
  group?: string | null;
}

export interface SettingsAbout {
  name: string;
  version: string;
  build: string;
  glyphVersion: string;
  runtime: string;
  license?: string | null;
}

export interface SettingsWindowProps {
  open: Readable<boolean>;
  snapshot: Readable<SettingsSnapshot>;
  shortcuts?: Readable<SettingsShortcut[]>;
  about?: Readable<SettingsAbout>;
  page?: Readable<SettingsPage> | null;
  initialPage?: SettingsPage;
  onOpenChange?: (open: boolean) => void;
  onPageChange?: (page: SettingsPage) => void;
  onApply?: SettingsApplyHandler;
  onThemeSelect?: (
    themeId: string,
  ) => SettingsApplyResult | Promise<SettingsApplyResult>;
  onColorSchemeChange?: (
    scheme: SettingsColorScheme,
  ) => SettingsApplyResult | Promise<SettingsApplyResult>;
  onApprovalPolicyChange?: (
    policy: string,
  ) => SettingsApplyResult | Promise<SettingsApplyResult>;
  onSelectConnection?: (connection: string) => void;
  onModelSelect?: (
    connection: string,
    model: string,
  ) => SettingsApplyResult | Promise<SettingsApplyResult>;
  onDefaultModel?: (
    connection: string,
    model: string,
  ) => SettingsApplyResult | Promise<SettingsApplyResult>;
  onDefaultConnection?: (
    connection: string,
  ) => SettingsApplyResult | Promise<SettingsApplyResult>;
  onSaveApiKey?: (
    connection: string,
    key: string,
  ) => SettingsApplyResult | Promise<SettingsApplyResult>;
  onOAuthSignIn?: () => SettingsApplyResult | Promise<SettingsApplyResult>;
  onSignOut?: (
    connection: string,
  ) => SettingsApplyResult | Promise<SettingsApplyResult>;
  onManualCompact?: () => SettingsApplyResult | Promise<SettingsApplyResult>;
  onAllSessionsChange?: (
    enabled: boolean,
  ) => SettingsApplyResult | Promise<SettingsApplyResult>;
  onArchivedViewChange?: (
    enabled: boolean,
  ) => SettingsApplyResult | Promise<SettingsApplyResult>;
  onArchiveSession?: () => SettingsApplyResult | Promise<SettingsApplyResult>;
  onRestoreSession?: () => SettingsApplyResult | Promise<SettingsApplyResult>;
  onNewChat?: () => void;
  onOpenProject?: () => void;
  onOpenConnections?: () => void;
  onIntegrationToggle?: IntegrationListProps["onToggle"];
  onIntegrationConnect?: (id: string) => void;
  onIntegrationRetry?: (id: string) => void;
  onIntegrationAdd?: () => void;
  toolPermissions?: Readable<ToolPermissionRow[]>;
  toolPermissionsReason?: Readable<string | null>;
  onToolPermissionChange?: (
    tool: string,
    effect: PermissionEffect,
  ) => void;
  onCopy?: (text: string) => SettingsApplyResult | Promise<SettingsApplyResult>;
}

const PAGES: { id: SettingsPage; label: string; icon: string }[] = [
  { id: "general", label: "通用", icon: "settings-cog" },
  { id: "appearance", label: "外观", icon: "sun" },
  { id: "models", label: "模型", icon: "box" },
  { id: "context", label: "上下文", icon: "sliders-horizontal" },
  { id: "shortcuts", label: "快捷键", icon: "keyboard" },
  { id: "tools", label: "工具", icon: "settings-2" },
  { id: "data", label: "数据", icon: "database" },
  { id: "about", label: "关于", icon: "info-box" },
];

const PAGE_COPY: Record<SettingsPage, { title: string; purpose: string }> = {
  general: {
    title: "通用",
    purpose: "启动、项目与会话的默认行为。",
  },
  appearance: {
    title: "外观",
    purpose: "选择主题、明暗模式与界面表现；切换立即生效。",
  },
  models: {
    title: "模型",
    purpose: "选择当前会话模型、默认模型与连接凭据。",
  },
  context: {
    title: "上下文",
    purpose: "查看上下文占用、缓存与当前宿主支持的压缩能力。",
  },
  shortcuts: {
    title: "快捷键",
    purpose: "查看当前真实键盘绑定；在顶部输入即可实时筛选。",
  },
  tools: {
    title: "工具",
    purpose: "Bash 审批策略、MCP 与技能的接入状态。",
  },
  data: {
    title: "数据",
    purpose: "会话存储、归档视图与本地数据边界。",
  },
  about: {
    title: "关于",
    purpose: "应用版本、界面库与运行时信息。",
  },
};

const THEME_OPTIONS: ThemeOption[] = [
  {
    id: "auto",
    name: "跟随系统",
    description: "使用明暗模式设置并跟随系统外观。",
    palette: "auto",
    badge: "系统",
  },
  {
    id: "ascii-light",
    name: "ASCII 浅色",
    description: "纸张底色与信号橙，默认浅色外观。",
    palette: "asciiLight",
    badge: "默认",
  },
  {
    id: "ascii-dark",
    name: "ASCII 深色",
    description: "碳黑底色与信号橙，适合低光环境。",
    palette: "asciiDark",
  },
  {
    id: "monochrome-light",
    name: "Mono 浅色",
    description: "仅黑、白与灰度，不依赖颜色传达状态。",
    palette: "monochromeLight",
  },
  {
    id: "monochrome-dark",
    name: "Mono 深色",
    description: "黑底灰阶，终端与打印友好。",
    palette: "monochromeDark",
  },
  {
    id: "amber-light",
    name: "Amber 浅色",
    description: "琥珀单色信号的浅色终端主题。",
    palette: "amberLight",
  },
  {
    id: "amber-dark",
    name: "Amber 深色",
    description: "琥珀单色信号的深色终端主题。",
    palette: "amberDark",
  },
];

const THEME_GROUPS: ThemeOption[][] = [
  THEME_OPTIONS.filter(
    (theme) => theme.id === "auto" || theme.id.startsWith("ascii-"),
  ),
  THEME_OPTIONS.filter((theme) => theme.id.startsWith("monochrome-")),
  THEME_OPTIONS.filter((theme) => theme.id.startsWith("amber-")),
];

const DEFAULT_ABOUT: SettingsAbout = {
  name: "Dot Code",
  version: "1.0.0",
  build: "1",
  glyphVersion: "0.4.0",
  runtime: "nsh 0.10.1",
  license: null,
};

function errorFromResult(result: SettingsApplyResult): string | null {
  if (typeof result === "string") {
    return result.length > 0 ? result : null;
  }
  if (result && typeof result === "object") {
    if (result.ok === false) {
      return result.error ?? "保存失败";
    }
    return (result.error ?? "").length > 0 ? result.error ?? null : null;
  }
  return null;
}

export function SettingsWindow(props: SettingsWindowProps) {
  const open = () => read(props.open);
  const snapshot = () => read(props.snapshot);
  const about = () => read(props.about ?? DEFAULT_ABOUT);
  const localPage = signal<SettingsPage>(props.initialPage ?? "general");
  const activePage = () =>
    props.page === null || props.page === undefined ? localPage() : read(props.page);
  const search = signal("");
  const rowSaving = signal<Record<string, boolean>>({});
  const rowErrors = signal<Record<string, string>>({});
  const previewThemeId = signal<string | null>(null);
  const apiKey = signal("");
  const copied = signal(false);
  let copiedTimer: number | null = null;
  cleanup(() => {
    if (copiedTimer !== null) {
      clearTimeout(copiedTimer);
    }
  });

  function apiKeyErrorClear() {
    const next = { ...rowErrors() };
    delete next["models.api_key"];
    rowErrors.set(next);
  }

  const finishApply = (
    id: string,
    result: SettingsApplyResult,
    onSuccess?: () => void,
  ) => {
    const saving = { ...rowSaving() };
    delete saving[id];
    rowSaving.set(saving);
    const error = errorFromResult(result);
    const errors = { ...rowErrors() };
    if (error) {
      errors[id] = error;
    } else {
      delete errors[id];
      onSuccess?.();
    }
    rowErrors.set(errors);
  };

  const runApply = (
    id: string,
    handler: () => SettingsApplyResult | Promise<SettingsApplyResult>,
    onSuccess?: () => void,
  ) => {
    const result = handler();
    if (result === undefined) {
      return;
    }
    rowSaving.set({ ...rowSaving(), [id]: true });
    if (result instanceof Promise) {
      Promise.resolve(result)
        .then((value) => finishApply(id, value, onSuccess))
        .catch((error: unknown) =>
          finishApply(
            id,
            { ok: false, error: error instanceof Error ? error.message : String(error) },
          ),
        );
      return;
    }
    finishApply(id, result, onSuccess);
  };

  const row = (value: SettingsRow): SettingsRow => ({
    ...value,
    saving: value.saving === true || rowSaving()[value.id] === true,
    error: rowErrors()[value.id] ?? value.error ?? null,
  });

  const selectPage = (next: SettingsPage) => {
    if (props.page === null || props.page === undefined) {
      localPage.set(next);
    }
    search.set("");
    previewThemeId.set(null);
    props.onPageChange?.(next);
  };

  const selectedProfile = () => {
    const current = snapshot();
    const target = current.models.connection || current.connection;
    return (
      current.profiles.find((profile) => profile.name === target) ??
      current.profiles[0] ??
      null
    );
  };
  const versionText = () =>
    `${about().name} ${about().version} (${about().build}) · nsh-glyph ${about().glyphVersion}`;
  const showCopied = () => {
    copied.set(true);
    if (copiedTimer !== null) {
      clearTimeout(copiedTimer);
    }
    copiedTimer = setTimeout(() => copied.set(false), 1600);
  };
  const handleOpenChange = (next: boolean) => {
    if (!next) {
      previewThemeId.set(null);
      apiKey.set("");
      rowSaving.set({});
      rowErrors.set({});
    }
    props.onOpenChange?.(next);
  };

  const contextPercent = () => {
    const current = snapshot();
    const used = current.contextUsed ?? 0;
    const window = current.contextWindow ?? 0;
    if (window <= 0) {
      return 0;
    }
    return Math.min(100, Math.max(0, (used / window) * 100));
  };

  const handlePageChange = (event: { id: string; value: string }) => {
    const id = event.id;
    const value = event.value;
    if (id === "general.new_chat") {
      props.onNewChat?.();
      return;
    }
    if (id === "general.open_project") {
      props.onOpenProject?.();
      return;
    }
    if (id === "appearance.density" || id === "appearance.motion") {
      return;
    }
    if (id === "models.default_model") {
      const current = snapshot();
      const connection = current.models.connection || current.connection;
      if (connection.length > 0 && current.model.length > 0 && props.onDefaultModel) {
        runApply(id, () => props.onDefaultModel!(connection, current.model));
      }
      return;
    }
    if (id.startsWith("models.profile.")) {
      const connection = id.slice("models.profile.".length);
      if (props.onDefaultConnection) {
        runApply(id, () => props.onDefaultConnection!(connection));
      }
      return;
    }
    if (id === "models.reasoning_effort" || id === "models.none") {
      return;
    }
    if (id === "models.reasoning" || id === "models.current" || id === "models.open_connections") {
      if (id === "models.open_connections") {
        props.onOpenConnections?.();
      }
      return;
    }
    if (id === "context.manual_compact") {
      if (props.onManualCompact) {
        runApply(id, () => props.onManualCompact!());
      }
      return;
    }
    if (id === "context.clear_output" || id === "context.fallback") {
      return;
    }
    if (id === "tools.approval_policy") {
      if (props.onApprovalPolicyChange) {
        runApply(id, () => props.onApprovalPolicyChange!(value));
      }
      return;
    }
    if (id === "tools.auto_approve" || id === "tools.integrations" || id === "tools.terminal") {
      return;
    }
    if (id === "data.archive") {
      if (props.onArchiveSession) {
        runApply(id, () => props.onArchiveSession!());
      }
      return;
    }
    if (id === "data.restore") {
      if (props.onRestoreSession) {
        runApply(id, () => props.onRestoreSession!());
      }
      return;
    }
    if (id === "data.clear" || id === "data.export") {
      return;
    }
    if (id === "about.copy") {
      if (props.onCopy) {
        runApply(id, () => props.onCopy!(versionText()), showCopied);
      }
      return;
    }
    if (id === "about.update") {
      return;
    }
    if (props.onApply) {
      runApply(id, () => props.onApply!(id, value));
    }
  };

  const renderPageHeader = () => {
    const copy = PAGE_COPY[activePage()];
    return (
      <View class="flex w-full min-w-0 flex-col gap-1">
        <Text
          testID="settings-page-title"
          class="font-mono text-[20px] font-bold leading-tight text-foreground"
        >
          {copy.title}
        </Text>
        <Text class="font-mono text-[13px] leading-relaxed text-muted-foreground">
          {copy.purpose}
        </Text>
      </View>
    );
  };

  const renderGeneral = () => {
    const current = snapshot();
    const groups: SettingsGroup[] = [
      {
        title: "项目与会话",
        rows: [
          row({
            id: "general.project",
            label: "当前项目",
            description: current.projectPath ?? "尚未选择项目。",
            keywords: ["project", "workspace", "folder"],
            control: {
              kind: "value",
              value: current.projectName
                ? `${current.projectName}${current.branch ? ` · ${current.branch}` : ""}`
                : "未选择项目",
            },
          }),
          row({
            id: "general.session",
            label: "当前会话",
            description: current.sessionTitle ?? "没有活动会话。",
            keywords: ["session", "chat"],
            control: {
              kind: "value",
              value: current.activeSession ? "活动会话" : "无会话",
            },
          }),
          row({
            id: "general.new_chat",
            label: "新建对话",
            description: "使用当前项目创建一个新会话。",
            keywords: ["new", "chat", "conversation"],
            control: { kind: "button", label: "新建对话" },
            disabled: props.onNewChat === undefined || !current.projectPath,
            disabledReason:
              !current.projectPath
                ? "尚未选择项目，无法新建对话。"
                : props.onNewChat === undefined
                  ? "宿主未提供新建对话回调。"
                  : null,
          }),
          row({
            id: "general.open_project",
            label: "切换项目",
            description: "打开或切换到另一个项目目录。",
            keywords: ["open", "project", "folder"],
            control: { kind: "link", label: "打开项目" },
            disabled: props.onOpenProject === undefined,
            disabledReason:
              props.onOpenProject === undefined
                ? "宿主未提供打开项目回调。"
                : null,
          }),
        ],
      },
      {
        title: "启动与语言",
        rows: [
          row({
            id: "general.restore_workspace",
            label: "启动时恢复上次工作区",
            description: "记住上次打开的项目与面板布局。",
            keywords: ["restore", "startup", "workspace"],
            control: { kind: "switch", checked: false },
            disabled: true,
            disabledReason: "宿主尚未持久化工作区布局。",
          }),
          row({
            id: "general.locale",
            label: "界面语言",
            description: "界面与模型回复使用的语言。",
            keywords: ["language", "locale", "中文"],
            control: { kind: "value", value: "简体中文" },
            disabled: true,
            disabledReason: "宿主未提供本地化设置。",
          }),
        ],
      },
    ];
    return (
      <SettingsList
        title={null}
        purpose={null}
        groups={groups}
        search={search()}
        onSearchChange={(event) => search.set(event.query)}
        onChange={handlePageChange}
      />
    );
  };

  const renderAppearance = () => {
    const current = snapshot();
    const groups: SettingsGroup[] = [
      {
        title: "界面细节",
        rows: [
          row({
            id: "appearance.density",
            label: "界面密度",
            description: "紧凑或舒适的行高。",
            keywords: ["density", "compact", "rows"],
            control: {
              kind: "segmented",
              value: "comfortable",
              options: [
                { value: "compact", label: "紧凑" },
                { value: "comfortable", label: "舒适" },
              ],
            },
            disabled: true,
            disabledReason: "宿主未提供密度设置，保持默认行高。",
          }),
          row({
            id: "appearance.motion",
            label: "减少动效",
            description: "停用点阵与脉动循环，保留静态状态。",
            keywords: ["motion", "animation", "reduce"],
            control: { kind: "switch", checked: false },
            disabled: true,
            disabledReason: "宿主未提供动效开关；遵循系统与 nsh-glyph 设置。",
          }),
        ],
      },
    ];
    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <View class="flex w-full min-w-0 flex-col gap-2">
          <Text class="font-mono text-[11px] font-bold text-muted-foreground">
            :: 主题
          </Text>
          <View
            testID="settings-theme-swatches"
            class="flex w-full min-w-0 flex-col gap-3"
          >
            {THEME_GROUPS.map((themes) => (
              <ThemeSwatches
                themes={themes}
                value={current.themeId}
                labels={{
                  current: "[✓] 当前",
                  auto: "[A] 自动",
                  unavailable: "[i] 不可用",
                  group: "主题",
                  currentSpoken: "当前主题",
                  unavailableSpoken: "不可用",
                }}
                onPreview={(event) => previewThemeId.set(event.id)}
                onSelect={(event) => {
                  if (props.onThemeSelect) {
                    runApply("appearance.theme", () =>
                      props.onThemeSelect!(event.id),
                    );
                  }
                }}
              />
            ))}
          </View>
          <Text class="font-mono text-[11px] text-muted-foreground">
            {`当前主题 ${current.themeId} · 预览 ${previewThemeId() ?? "无"} · 选择后立即生效`}
          </Text>
          <If when={props.onThemeSelect === undefined}>
            <Text class="font-mono text-[11px] text-destructive">
              [ERR] 主题选择不可用：宿主未提供主题回调。
            </Text>
          </If>
          <If when={rowErrors()["appearance.theme"] !== undefined}>
            <Text class="font-mono text-[11px] font-bold text-destructive">
              {`[ERR] ${rowErrors()["appearance.theme"] ?? ""} · 已保留 ${current.themeId}`}
            </Text>
          </If>
        </View>
        <View class="flex w-full min-w-0 flex-col gap-1 border-t border-border pt-3">
          <Text class="font-mono text-[11px] font-bold text-muted-foreground">
            :: 明暗模式
          </Text>
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
            <ToggleGroup
              type="single"
              variant="segmented"
              size="xs"
              value={[current.colorScheme]}
              disabled={props.onColorSchemeChange === undefined}
              onValueChange={(event) => {
                const next = event.value[0];
                if (next && props.onColorSchemeChange) {
                  runApply("appearance.scheme", () =>
                    props.onColorSchemeChange!(next as SettingsColorScheme),
                  );
                }
              }}
            >
              <ToggleGroupItem value="light" label="浅色" icon="sun" />
              <ToggleGroupItem value="dark" label="深色" icon="moon" />
              <ToggleGroupItem value="system" label="跟随系统" icon="monitor" />
            </ToggleGroup>
            <If when={props.onColorSchemeChange === undefined}>
              <Text class="font-mono text-[11px] text-muted-foreground">
                明暗模式不可用：宿主未提供配色回调。
              </Text>
            </If>
            <If when={rowErrors()["appearance.scheme"] !== undefined}>
              <Text class="font-mono text-[11px] font-bold text-destructive">
                {`[ERR] ${rowErrors()["appearance.scheme"] ?? ""} · 已回滚`}
              </Text>
            </If>
          </View>
        </View>
        <SettingsList
          title={null}
          purpose={null}
          groups={groups}
          search={search()}
          onSearchChange={(event) => search.set(event.query)}
          onChange={handlePageChange}
        />
      </View>
    );
  };

  const renderModels = () => {
    const current = snapshot();
    const profile = selectedProfile();
    const connection = current.models.connection || current.connection;
    if (current.profiles.length === 0) {
      return (
        <View class="flex w-full min-w-0 flex-col gap-3">
          <NoticeBanner
            tone="warning"
            title="未连接供应商"
            body="还没有可用的模型连接。请先添加连接与凭据；未连接时模型与推理强度保持不可用。"
          />
          <SettingsList
            title={null}
            purpose={null}
            rows={[
              row({
                id: "models.current",
                label: "当前会话模型",
                description: "未连接供应商。",
                control: { kind: "value", value: "—" },
                disabled: true,
                disabledReason: "未连接供应商，无法选择模型。",
              }),
              row({
                id: "models.reasoning",
                label: "推理强度",
                description: "由模型与连接报告。",
                control: { kind: "value", value: "—" },
                disabled: true,
                disabledReason: "未连接供应商。",
              }),
              row({
                id: "models.open_connections",
                label: "模型与连接",
                description: "添加或编辑连接凭据。",
                control: { kind: "button", label: "打开" },
                disabled: props.onOpenConnections === undefined,
                disabledReason:
                  props.onOpenConnections === undefined
                    ? "宿主未提供模型与连接入口。"
                    : null,
              }),
            ]}
            search={search()}
            onSearchChange={(event) => search.set(event.query)}
            onChange={handlePageChange}
          />
        </View>
      );
    }
    const profileRows: SettingsRow[] = current.profiles.map((entry) => {
      const isDefault = entry.default === true;
      return row({
        id: `models.profile.${entry.name}`,
        label: entry.label || entry.name,
        description: `${entry.provider ?? "unknown"} · ${
          entry.apiBase ?? "本地"
        } · ${entry.credential ?? "未声明凭据"}`,
        keywords: ["connection", "provider", entry.name],
        control: isDefault
          ? { kind: "value", value: "默认连接" }
          : { kind: "button", label: "设为默认" },
        disabled: isDefault || props.onDefaultConnection === undefined,
        disabledReason: isDefault
          ? "已是默认连接。"
          : props.onDefaultConnection === undefined
            ? "宿主未提供设置默认连接的回调。"
            : null,
      });
    });
    const groups: SettingsGroup[] = [
      {
        title: "当前会话",
        rows: [
          row({
            id: "models.current",
            label: "当前会话模型",
            description: `连接 ${connection || "未选择"}`,
            keywords: ["model", "session"],
            control: {
              kind: "value",
              value: `${current.model || "无模型"}${
                current.reasoningEffort
                  ? ` · ${current.reasoningEffort}`
                  : ""
              }`,
            },
          }),
          row({
            id: "models.reasoning",
            label: "推理强度",
            description: `可用档位：${
              (current.models.models.find((entry) => entry.id === current.model)
                ?.reasoning_efforts ?? [])
                .map((level) => effortLabel(level))
                .join(" / ") || "未报告"
            }`,
            keywords: ["effort", "reasoning"],
            control: {
              kind: "value",
              value: effortLabel(current.reasoningEffort),
            },
            disabled: true,
            disabledReason:
              props.onApply === undefined
                ? "当前宿主未暴露修改推理强度的接口。"
                : "修改推理强度请在会话模型 chip 中通过 ModelEffortPicker 操作。",
          }),
          row({
            id: "models.default_model",
            label: "默认模型",
            description: `${
              (current.defaultConnection ?? connection) || "未设置"
            } · 新会话使用`,
            keywords: ["default", "model"],
            control: { kind: "button", label: "设为默认" },
            disabled:
              props.onDefaultModel === undefined ||
              !current.activeSession ||
              current.model.length === 0 ||
              current.model === current.defaultModel,
            disabledReason:
              !current.activeSession
                ? "没有活动会话，无法设置默认模型。"
                : current.model === current.defaultModel
                  ? "当前模型已是默认模型。"
                  : props.onDefaultModel === undefined
                    ? "宿主未提供设置默认模型的回调。"
                    : null,
          }),
        ],
      },
      {
        title: "连接",
        rows: profileRows.concat(
          props.onOpenConnections !== undefined
            ? [
                row({
                  id: "models.open_connections",
                  label: "管理连接与 OAuth",
                  description: "打开完整模型与连接对话框。",
                  control: { kind: "button", label: "打开" },
                }),
              ]
            : [],
        ),
      },
    ];
    const selectedItems = current.models.models.map((model) => ({
      id: model.id,
      label: model.label ?? model.id,
      description: model.description ?? undefined,
      meta: model.meta ?? undefined,
      badge: model.badge ?? undefined,
      disabled: model.disabled === true,
      disabledReason: model.disabledReason ?? undefined,
    }));
    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <SettingsList
          title={null}
          purpose={null}
          groups={groups}
          search={search()}
          onSearchChange={(event) => search.set(event.query)}
          onChange={handlePageChange}
        />
        <View class="flex w-full min-w-0 flex-col gap-2 border-t border-border pt-3">
          <Text class="font-mono text-[11px] font-bold text-muted-foreground">
            :: 连接
          </Text>
          <ListPicker
            items={current.profiles.map((entry) => ({
              id: entry.name,
              label: entry.label || entry.name,
              description: entry.apiBase ?? "本地",
              badge: entry.default === true ? "默认" : undefined,
              meta: entry.credentialReady === true ? "[OK] 凭据就绪" : undefined,
            }))}
            value={connection || null}
            loading={current.models.loading}
            disabled={props.onSelectConnection === undefined}
            filterable
            favoritesEnabled={false}
            placeholder="搜索连接..."
            accessibilityLabel="连接列表"
            onSelect={(event) => props.onSelectConnection?.(event.id)}
          />
          <If when={props.onSelectConnection === undefined}>
            <Text class="font-mono text-[11px] text-muted-foreground">
              切换连接不可用：宿主未提供连接选择回调；下方模型列表仍按当前连接显示。
            </Text>
          </If>
        </View>
        <View class="flex w-full min-w-0 flex-col gap-2">
          <Text class="font-mono text-[11px] font-bold text-muted-foreground">
            {`:: 模型 · ${connection || "未选择连接"}`}
          </Text>
          <ListPicker
            items={selectedItems}
            value={current.model || null}
            loading={current.models.loading}
            disabled={
              !current.activeSession ||
              connection.length === 0 ||
              props.onModelSelect === undefined
            }
            filterable
            favoritesEnabled={false}
            placeholder="搜索模型..."
            emptyLabel="该连接未报告模型"
            noResultsLabel="没有匹配“{query}”的模型"
            accessibilityLabel="当前连接模型"
            onSelect={(event) => {
              if (props.onModelSelect) {
                runApply("models.model", () =>
                  props.onModelSelect!(connection, event.id),
                );
              }
            }}
          />
          <If when={current.models.error !== null}>
            <NoticeBanner
              tone="danger"
              title="模型列表加载失败"
              body={current.models.error ?? ""}
            />
          </If>
          <If when={!current.activeSession}>
            <Text class="font-mono text-[11px] text-muted-foreground">
              没有活动会话：新建或选择会话后才能切换当前模型。
            </Text>
          </If>
          <If when={props.onModelSelect === undefined}>
            <Text class="font-mono text-[11px] text-muted-foreground">
              模型切换不可用：宿主未提供模型选择回调。
            </Text>
          </If>
          <If when={current.models.models.length === 0 && !current.models.loading}>
            <Text class="font-mono text-[11px] text-muted-foreground">
              该连接没有报告可用模型；请检查凭据或连接配置。
            </Text>
          </If>
        </View>
        <If when={profile !== null}>
          <View class="flex w-full min-w-0 flex-col gap-2 border-t border-border pt-3">
            <Text class="font-mono text-[11px] font-bold text-muted-foreground">
              {`:: 凭据 · ${profile?.label || profile?.name || ""}`}
            </Text>
            <If when={profile?.oauth === true}>
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                <If when={(current.oauthAccount ?? profile?.oauthAccount ?? "").length > 0}>
                  <Badge
                    label={`[OK] ${current.oauthAccount ?? profile?.oauthAccount ?? ""}`}
                    variant="accent"
                  />
                </If>
                <Button
                  label={current.oauthPending ? "登录中..." : "登录 ChatGPT"}
                  variant="outline"
                  size="xs"
                  icon="link"
                  disabled={
                    current.oauthPending === true ||
                    props.onOAuthSignIn === undefined
                  }
                  accessibilityLabel="登录 ChatGPT"
                  onPress={() => {
                    if (props.onOAuthSignIn) {
                      runApply("models.oauth", () => props.onOAuthSignIn!());
                    }
                  }}
                />
                <Button
                  label="退出登录"
                  variant="ghost"
                  size="xs"
                  disabled={
                    props.onSignOut === undefined ||
                    (profile?.oauthAccount ?? current.oauthAccount ?? "").length === 0
                  }
                  accessibilityLabel="退出 ChatGPT 登录"
                  onPress={() => {
                    if (props.onSignOut) {
                      runApply("models.signout", () =>
                        props.onSignOut!(profile?.name ?? "chatgpt"),
                      );
                    }
                  }}
                />
                <If when={props.onOAuthSignIn === undefined}>
                  <Text class="font-mono text-[11px] text-muted-foreground">
                    登录不可用：宿主未提供 OAuth 回调。
                  </Text>
                </If>
              </View>
            </If>
            <If when={profile?.oauth !== true}>
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                <Input
                  value={apiKey()}
                  masked
                  placeholder="输入 API Key"
                  accessibilityLabel="API Key"
                  autoCorrect={false}
                  disabled={props.onSaveApiKey === undefined}
                  class="min-w-[220px] flex-1"
                  onChange={(event) => {
                    apiKey.set(event.value);
                    apiKeyErrorClear();
                  }}
                  onSubmit={() => {
                    const key = apiKey().trim();
                    if (key.length > 0 && props.onSaveApiKey && profile) {
                      runApply(
                        "models.api_key",
                        () => props.onSaveApiKey!(profile.name, key),
                        () => apiKey.set(""),
                      );
                    }
                  }}
                />
                <Button
                  label="保存 API Key"
                  variant="outline"
                  size="sm"
                  disabled={
                    props.onSaveApiKey === undefined ||
                    apiKey().trim().length === 0 ||
                    rowSaving()["models.api_key"] === true
                  }
                  loading={rowSaving()["models.api_key"] === true}
                  accessibilityLabel="保存 API Key"
                  onPress={() => {
                    const key = apiKey().trim();
                    if (key.length > 0 && props.onSaveApiKey && profile) {
                      runApply(
                        "models.api_key",
                        () => props.onSaveApiKey!(profile.name, key),
                        () => apiKey.set(""),
                      );
                    }
                  }}
                />
                <If when={profile?.credentialReady === true}>
                  <Badge label="[OK] 凭据已就绪" variant="accent" />
                </If>
              </View>
              <If when={props.onSaveApiKey === undefined}>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  保存凭据不可用：宿主未提供保存 API Key 回调。
                </Text>
              </If>
              <If when={rowErrors()["models.api_key"] !== undefined}>
                <Text class="font-mono text-[11px] font-bold text-destructive">
                  {`[ERR] ${rowErrors()["models.api_key"] ?? ""}`}
                </Text>
              </If>
            </If>
            <If when={rowErrors()["models.oauth"] !== undefined}>
              <Text class="font-mono text-[11px] font-bold text-destructive">
                {`[ERR] ${rowErrors()["models.oauth"] ?? ""}`}
              </Text>
            </If>
          </View>
        </If>
      </View>
    );
  };

  const renderContext = () => {
    const current = snapshot();
    const details = current.contextDetails ?? null;
    const manualAvailable = details?.manualCompactionAvailable === true;
    const window = current.contextWindow ?? null;
    const used = current.contextUsed ?? 0;
    const percent = contextPercent();
    const contextText =
      window !== null && window > 0
        ? `${formatTokens(used)} / ${formatTokens(window)} · ${Math.round(percent)}%`
        : formatTokens(used);
    const groups: SettingsGroup[] = [
      {
        title: "用量",
        rows: [
          row({
            id: "context.used",
            label: "上下文",
            description: `估计 ${formatTokens(
              details?.estimatedTokens ?? used,
            )} tokens · 缓存读取 ${formatTokens(details?.cacheReadTokens)}`,
            keywords: ["context", "tokens", "window"],
            control: { kind: "value", value: contextText },
          }),
          row({
            id: "context.cache",
            label: "缓存命中",
            description: "来自最近一次模型调用。",
            keywords: ["cache", "cached"],
            control: {
              kind: "value",
              value:
                current.cacheHitPercent !== null &&
                current.cacheHitPercent !== undefined
                  ? `${Math.round(current.cacheHitPercent)}%`
                  : "—",
            },
          }),
          row({
            id: "context.cost",
            label: "会话费用",
            description: "按当前模型价格估算。",
            keywords: ["cost", "price", "usd"],
            control: {
              kind: "value",
              value:
                current.costUsd !== null && current.costUsd !== undefined
                  ? `$${current.costUsd.toFixed(2)}`
                  : "—",
            },
          }),
          row({
            id: "context.threshold",
            label: "压缩阈值",
            description: "上下文达到此值时由宿主触发压缩。",
            keywords: ["threshold", "compact"],
            control: {
              kind: "value",
              value: formatTokens(details?.compactionThresholdTokens),
            },
          }),
        ],
      },
      {
        title: "压缩与回退",
        rows: [
          row({
            id: "context.manual_compact",
            label: "手动压缩",
            description: "立即把较早的上下文整理成摘要。",
            keywords: ["compact", "manual"],
            control: { kind: "button", label: "立即压缩" },
            disabled: !manualAvailable || props.onManualCompact === undefined,
            disabledReason: !manualAvailable
              ? "manual_compaction_available=false · 当前宿主不提供手动压缩；溢出时仍会自动回退。"
              : "宿主未提供手动压缩回调。",
          }),
          row({
            id: "context.clear_output",
            label: "清除旧工具输出",
            description: "删除早期工具输出以腾出上下文空间。",
            keywords: ["tools", "output", "clear"],
            control: { kind: "button", label: "清除" },
            disabled: true,
            disabledReason: "当前宿主未暴露清理旧工具输出的接口。",
          }),
          row({
            id: "context.fallback",
            label: "溢出回退",
            description: "超过窗口时由宿主压缩或拒绝下一次调用。",
            keywords: ["overflow", "fallback"],
            control: { kind: "value", value: "由宿主管理" },
          }),
        ],
      },
    ];
    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <View class="flex w-full min-w-0 flex-col gap-1 bg-card px-3 py-2">
          <View class="flex w-full min-w-0 flex-row flex-wrap items-baseline justify-between gap-2">
            <Text class="font-mono text-[11px] font-bold text-muted-foreground">
              :: 当前上下文
            </Text>
            <Text class="font-mono text-[13px] font-bold tabular-nums text-foreground">
              {contextText}
            </Text>
          </View>
          <AsciiMeter
            value={percent}
            width={28}
            style="blocks"
            accessibilityLabel={`上下文占用 ${Math.round(percent)}%`}
          />
        </View>
        <SettingsList
          title={null}
          purpose={null}
          groups={groups}
          search={search()}
          onSearchChange={(event) => search.set(event.query)}
          onChange={handlePageChange}
        />
      </View>
    );
  };

  const renderShortcuts = () => {
    const all = read(props.shortcuts ?? []);
    const needle = search().trim().toLowerCase();
    const filtered = all.filter((entry) => {
      if (needle.length === 0) {
        return true;
      }
      return (
        entry.label.toLowerCase().includes(needle) ||
        (entry.description ?? "").toLowerCase().includes(needle) ||
        entry.keys.toLowerCase().includes(needle) ||
        (entry.group ?? "").toLowerCase().includes(needle)
      );
    });
    const groups: { name: string; items: SettingsShortcut[] }[] = [];
    for (const entry of filtered) {
      const name = entry.group ?? "全局";
      let group = groups.find((item) => item.name === name);
      if (!group) {
        group = { name, items: [] };
        groups.push(group);
      }
      group.items.push(entry);
    }
    return (
      <View class="flex w-full min-w-0 flex-col gap-3">
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
          <Input
            testID="settings-shortcuts-search"
            value={search()}
            placeholder="筛选快捷键、说明或按键..."
            accessibilityLabel="筛选快捷键"
            autoCorrect={false}
            class="min-w-[220px] flex-1"
            onChange={(event) => search.set(event.value)}
          />
          <Button
            label="清除"
            variant="ghost"
            size="xs"
            disabled={search().length === 0}
            accessibilityLabel="清除快捷键筛选"
            onPress={() => search.set("")}
          />
          <Text class="font-mono text-[11px] tabular-nums text-muted-foreground">
            {`显示 ${filtered.length} / ${all.length}`}
          </Text>
        </View>
        <If when={all.length === 0}>
          <NoticeBanner
            tone="info"
            title="没有快捷键清单"
            body="宿主未提供快捷键清单；不显示未绑定的假快捷键。"
          />
        </If>
        <If when={all.length > 0 && filtered.length === 0}>
          <NoticeBanner
            tone="info"
            title="没有匹配的快捷键"
            body={`没有匹配“${search().trim()}”的快捷键。`}
          />
        </If>
        <View class="flex w-full min-w-0 flex-col gap-3">
          {groups.map((group) => (
            <View class="flex w-full min-w-0 flex-col">
              <Text class="pb-1 font-mono text-[11px] font-bold tracking-[0.12em] text-muted-foreground">
                {`:: ${group.name}`}
              </Text>
              {group.items.map((entry) => (
                <View
                  testID={`settings-shortcut-${entry.id}`}
                  class="flex min-h-9 w-full min-w-0 flex-row flex-wrap items-center gap-2 border-b border-border py-2 last:border-b-0"
                >
                  <View class="flex min-w-0 flex-1 flex-col gap-0.5">
                    <Text class="font-mono text-[13px] text-foreground">
                      {entry.label}
                    </Text>
                    <If when={(entry.description ?? "").length > 0}>
                      <Text class="font-mono text-[11px] text-muted-foreground">
                        {entry.description ?? ""}
                      </Text>
                    </If>
                  </View>
                  <Kbd label={entry.keys} />
                </View>
              ))}
            </View>
          ))}
        </View>
      </View>
    );
  };

  const renderTools = () => {
    const current = snapshot();
    const integrations = current.integrations ?? [];
    const toolPermissions = () => read(props.toolPermissions ?? []);
    const toolPermissionsReason = () =>
      read(props.toolPermissionsReason ?? null);
    const groups: SettingsGroup[] = [
      {
        title: "审批",
        rows: [
          row({
            id: "tools.approval_policy",
            label: "Bash 审批策略",
            description:
              "allow_all 默认不询问；dangerous 仅高危命令询问；ask 每条命令都询问。",
            keywords: ["approval", "bash", "policy", "permission"],
            control: {
              kind: "segmented",
              value: current.approvalPolicy,
              options: [
                { value: "allow_all", label: "Allow all" },
                { value: "dangerous", label: "Dangerous" },
                { value: "ask", label: "Ask all" },
              ],
            },
            disabled: props.onApprovalPolicyChange === undefined,
            disabledReason:
              props.onApprovalPolicyChange === undefined
                ? "宿主未提供审批策略回调。"
                : null,
          }),
          row({
            id: "tools.auto_approve",
            label: "按类别自动批准",
            description: "读取文件、编辑写入、只读命令、任意命令、访问网络。",
            keywords: ["auto", "approve", "network"],
            control: { kind: "button", label: "配置" },
            disabled: true,
            disabledReason:
              "宿主当前只提供全局审批策略，未暴露按类别的自动批准。",
          }),
        ],
      },
      {
        title: "接入",
        rows: [
          row({
            id: "tools.integrations",
            label: "MCP 与技能",
            description:
              integrations.length === 0
                ? "未发现技能；MCP 不可用：宿主未提供 MCP 命令。"
                : `已发现 ${integrations.length} 个只读技能；MCP 不可用。`,
            keywords: ["mcp", "skill", "integration"],
            control: { kind: "value", value: `${integrations.length} 个技能` },
            disabled: integrations.length === 0,
            disabledReason:
              integrations.length === 0
                ? "未发现技能；MCP 接入不可用：宿主未提供 MCP 命令。"
                : null,
          }),
          row({
            id: "tools.terminal",
            label: "内置终端",
            description: "独立 PTY 与标签；输出永不自动写入模型上下文。",
            keywords: ["terminal", "pty", "shell"],
            control: { kind: "button", label: "打开" },
            disabled: true,
            disabledReason: "当前宿主未提供 PTY 终端会话。",
          }),
        ],
      },
    ];
    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <If when={props.toolPermissions !== undefined}>
          <View class="flex w-full min-w-0 flex-col gap-1">
            <Text class="font-mono text-[11px] font-bold text-muted-foreground">
              :: 工具权限
            </Text>
            <If when={toolPermissionsReason() !== null}>
              <Text class="font-mono text-[11px] text-muted-foreground">
                {`不可用 · ${toolPermissionsReason() ?? ""}`}
              </Text>
            </If>
            <ToolPermissionsTable
              rows={toolPermissions}
              onChange={props.onToolPermissionChange}
            />
          </View>
        </If>
        <SettingsList
          title={null}
          purpose={null}
          groups={groups}
          search={search()}
          onSearchChange={(event) => search.set(event.query)}
          onChange={handlePageChange}
        />
        <View class="flex w-full min-w-0 flex-col gap-1 border-t border-border pt-3">
          <Text class="font-mono text-[11px] font-bold text-muted-foreground">
            :: MCP 与技能
          </Text>
          <Text
            testID="integration-readonly-reason"
            class="font-mono text-[11px] text-muted-foreground"
          >
            MCP 不可用：宿主未提供 MCP 命令。技能列表只读；添加、开关与认证不可用。
          </Text>
          <IntegrationList
            items={integrations}
            canEdit={props.onIntegrationToggle !== undefined}
            canAdd={props.onIntegrationAdd !== undefined}
            addReason="MCP 不可用：宿主未提供 MCP 命令；技能列表只读，不能添加或认证。"
            onToggle={props.onIntegrationToggle}
            onConnect={props.onIntegrationConnect}
            onRetry={props.onIntegrationRetry}
            onAdd={props.onIntegrationAdd}
          />
        </View>
      </View>
    );
  };

  const renderData = () => {
    const current = snapshot();
    const storageRows = [
      {
        label: "项目目录",
        value: current.projectPath ?? "未选择",
      },
      {
        label: "工作目录",
        value: current.projectPath ?? "—",
      },
      {
        label: "会话总数",
        value: String(current.totalSessions ?? 0),
      },
    ];
    if ((current.contextFilePath ?? "").length > 0) {
      storageRows.push({
        label: "上下文文件",
        value: current.contextFilePath ?? "",
      });
    }
    const groups: SettingsGroup[] = [
      {
        title: "会话",
        rows: [
          row({
            id: current.archived === true ? "data.restore" : "data.archive",
            label:
              current.archived === true ? "恢复当前会话" : "归档当前会话",
            description:
              current.archived === true
                ? `归档于 ${current.archivedAt ?? "未知时间"}；恢复后回到会话列表。`
                : "归档只影响会话列表，不修改项目文件。",
            keywords: ["archive", "restore", "session"],
            control: {
              kind: "button",
              label: current.archived === true ? "恢复" : "归档",
            },
            disabled:
              current.activeSession !== true ||
              (current.archived === true
                ? props.onRestoreSession === undefined
                : props.onArchiveSession === undefined),
            disabledReason:
              current.activeSession !== true
                ? "没有活动会话。"
                : current.archived === true
                  ? props.onRestoreSession === undefined
                    ? "宿主未提供恢复会话回调。"
                    : null
                  : props.onArchiveSession === undefined
                    ? "宿主未提供归档会话回调。"
                    : null,
          }),
          row({
            id: "data.clear",
            label: "清除本地数据",
            description: "删除本机会话存储与缓存（不会修改项目文件）。",
            keywords: ["clear", "delete", "storage"],
            control: { kind: "button", label: "清除" },
            disabled: true,
            disabledReason: "宿主未提供清除本地数据接口。",
          }),
          row({
            id: "data.export",
            label: "导出会话",
            description: "导出当前会话与事件记录。",
            keywords: ["export", "backup"],
            control: { kind: "button", label: "导出" },
            disabled: true,
            disabledReason: "宿主未提供会话导出接口。",
          }),
        ],
      },
    ];
    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <KeyValueList groups={[{ title: "存储", rows: storageRows }]} dense />
        <View class="flex w-full min-w-0 flex-col border-t border-border">
          <View class="flex min-h-9 w-full min-w-0 flex-row flex-wrap items-center gap-3 border-b border-border py-2">
            <View class="flex min-w-0 flex-1 flex-col gap-0.5">
              <Text class="font-mono text-[13px] text-foreground">
                显示全部会话
              </Text>
              <Text class="font-mono text-[13px] leading-snug text-muted-foreground">
                关闭时只显示当前项目的会话。
              </Text>
              <If when={props.onAllSessionsChange === undefined}>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  不可用：宿主未提供全部会话开关回调。
                </Text>
              </If>
              <If when={rowErrors()["data.all_sessions"] !== undefined}>
                <Text class="font-mono text-[11px] font-bold text-destructive">
                  {`[ERR] ${rowErrors()["data.all_sessions"] ?? ""} · 已回滚`}
                </Text>
              </If>
            </View>
            <Switch
              checked={current.allSessions}
              label={null}
              accessibilityLabel="显示全部会话"
              disabled={props.onAllSessionsChange === undefined}
              onCheckedChange={(event) => {
                if (props.onAllSessionsChange) {
                  runApply("data.all_sessions", () =>
                    props.onAllSessionsChange!(event.checked),
                  );
                }
              }}
            />
          </View>
          <View class="flex min-h-9 w-full min-w-0 flex-row flex-wrap items-center gap-3 border-b border-border py-2">
            <View class="flex min-w-0 flex-1 flex-col gap-0.5">
              <Text class="font-mono text-[13px] text-foreground">
                归档视图
              </Text>
              <Text class="font-mono text-[13px] leading-snug text-muted-foreground">
                只查看已归档会话。
              </Text>
              <If when={props.onArchivedViewChange === undefined}>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  不可用：宿主未提供归档视图开关回调。
                </Text>
              </If>
              <If when={rowErrors()["data.archived_view"] !== undefined}>
                <Text class="font-mono text-[11px] font-bold text-destructive">
                  {`[ERR] ${rowErrors()["data.archived_view"] ?? ""} · 已回滚`}
                </Text>
              </If>
            </View>
            <Switch
              checked={current.archivedView}
              label={null}
              accessibilityLabel="归档视图"
              disabled={props.onArchivedViewChange === undefined}
              onCheckedChange={(event) => {
                if (props.onArchivedViewChange) {
                  runApply("data.archived_view", () =>
                    props.onArchivedViewChange!(event.checked),
                  );
                }
              }}
            />
          </View>
        </View>
        <SettingsList
          title={null}
          purpose={null}
          groups={groups}
          search={search()}
          onSearchChange={(event) => search.set(event.query)}
          onChange={handlePageChange}
        />
        <Text class="font-mono text-[11px] leading-relaxed text-muted-foreground">
          :: 会话存储与项目文件分离；归档或删除会话不会改动项目文件。
        </Text>
      </View>
    );
  };

  const renderAbout = () => {
    const current = about();
    const rows: SettingsRow[] = [
      row({
        id: "about.copy",
        label: "复制版本信息",
        description: versionText(),
        keywords: ["copy", "version"],
        control: { kind: "button", label: copied() ? "已复制" : "复制" },
        disabled: props.onCopy === undefined,
        disabledReason:
          props.onCopy === undefined
            ? "宿主未提供剪贴板能力。"
            : null,
      }),
      row({
        id: "about.update",
        label: "检查更新",
        description: "检查是否有新的 Dot Code 版本。",
        keywords: ["update", "version"],
        control: { kind: "button", label: "检查" },
        disabled: true,
        disabledReason: "宿主未提供更新检查接口。",
      }),
    ];
    const infoRows = [
      { label: "应用", value: current.name },
      { label: "版本", value: `${current.version} (${current.build})` },
      { label: "界面库", value: `nsh-glyph ${current.glyphVersion}` },
      { label: "运行时", value: current.runtime },
    ];
    if ((current.license ?? "").length > 0) {
      infoRows.push({ label: "许可", value: current.license ?? "" });
    }
    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <KeyValueList groups={[{ title: "版本", rows: infoRows }]} dense />
        <SettingsList
          title={null}
          purpose={null}
          rows={rows}
          search={search()}
          onSearchChange={(event) => search.set(event.query)}
          onChange={handlePageChange}
        />
        <If when={copied()}>
          <Badge label="[OK] 已复制版本信息" variant="accent" />
        </If>
      </View>
    );
  };

  const renderPage = () => {
    switch (activePage()) {
      case "general":
        return renderGeneral();
      case "appearance":
        return renderAppearance();
      case "models":
        return renderModels();
      case "context":
        return renderContext();
      case "shortcuts":
        return renderShortcuts();
      case "tools":
        return renderTools();
      case "data":
        return renderData();
      case "about":
        return renderAbout();
    }
  };

  const navKey = (event: { key: string; isComposing: boolean }) => {
    if (event.isComposing) {
      return;
    }
    const index = PAGES.findIndex((entry) => entry.id === activePage());
    if (event.key === "ArrowDown") {
      selectPage(PAGES[(index + 1) % PAGES.length].id);
    } else if (event.key === "ArrowUp") {
      selectPage(PAGES[(index + PAGES.length - 1) % PAGES.length].id);
    } else if (event.key === "Home") {
      selectPage(PAGES[0].id);
    } else if (event.key === "End") {
      selectPage(PAGES[PAGES.length - 1].id);
    }
  };

  return (
    <ModalDialog
      open={open()}
      animation="fade"
      role="dialog"
      accessibilityLabel="设置"
      accessibilityDescription="左侧选择页面；所有可用更改立即生效，不可用项置灰并写明原因。"
      class="pointer-events-none fixed inset-0 z-50 flex items-center justify-center p-4"
      backdropClass="fixed inset-0 z-50 bg-muted-foreground/50"
      onOpenChange={(event) => handleOpenChange(event.open)}
    >
      <View
        testID="settings-window"
        class="pointer-events-auto relative z-50 flex h-[680px] max-h-full w-full min-w-0 flex-col gap-4 overflow-hidden rounded-none border border-border bg-popover p-6 font-mono text-popover-foreground outline-none md:w-[1000px] md:max-w-full"
      >
        <View class="flex shrink-0 flex-col gap-1">
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
            <Text class="font-[family-name:Doto,monospace] text-lg font-bold tracking-tight text-foreground">
              设置
            </Text>
            <Badge label="即时生效 · 无保存按钮" variant="outline" />
            <View class="flex-1" />
            <View class="flex flex-row items-center gap-1.5">
              <Kbd label="Ctrl+," />
              <Text class="font-mono text-[11px] text-muted-foreground">
                或命令面板「设置」
              </Text>
            </View>
            <Button
              label="关闭"
              variant="ghost"
              size="xs"
              icon="close"
              accessibilityLabel="关闭设置"
              onPress={() => handleOpenChange(false)}
            />
          </View>
          <Text class="text-sm leading-relaxed text-muted-foreground">
            左侧选择页面；所有可用更改立即生效，不可用项置灰并写明原因。
          </Text>
        </View>

        <View
          testID="settings-window-body"
          class="flex min-h-0 w-full min-w-0 flex-1 flex-col gap-0 md:flex-row"
        >
          <View
            testID="settings-nav"
            class="flex w-full min-w-0 shrink-0 flex-row flex-wrap items-center gap-1 border-b border-border pb-2 md:w-[168px] md:flex-col md:flex-nowrap md:items-stretch md:border-b-0 md:border-r md:pb-0 md:pr-2"
            captureKeys="all"
            onKeyDown={navKey}
          >
            {PAGES.map((entry) => {
              const selected = entry.id === activePage();
              return (
                <View
                  testID={`settings-page-${entry.id}`}
                  role="button"
                  focusable
                  accessibilityLabel={`设置页面：${entry.label}`}
                  accessibilityState={{ selected }}
                  captureKeys="all"
                  onPress={() => selectPage(entry.id)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" || event.key === " ") {
                      selectPage(entry.id);
                    }
                  }}
                  class={`flex min-h-8 min-w-0 cursor-pointer flex-row items-center gap-2 px-2 py-1.5 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring md:w-full ${
                    selected
                      ? "bg-secondary text-primary"
                      : "text-foreground hover:bg-secondary"
                  }`}
                >
                  <Text class="w-3 shrink-0 font-mono text-[11px] font-bold text-primary">
                    {selected ? "▸" : " "}
                  </Text>
                  <PixelIcon
                    name={entry.icon}
                    size="xs"
                    tone={selected ? "primary" : "muted"}
                  />
                  <Text
                    class={`min-w-0 flex-1 truncate font-mono text-[13px] ${
                      selected
                        ? "font-bold text-primary"
                        : "text-foreground"
                    }`}
                  >
                    {entry.label}
                  </Text>
                </View>
              );
            })}
            <View class="hidden md:flex md:flex-1" />
            <Text class="hidden font-mono text-[11px] text-muted-foreground md:block">
              :: ESC 返回原栏目
            </Text>
          </View>

          <View class="flex min-h-0 min-w-0 flex-1 flex-col md:pl-4">
            <Scroll class="min-h-0 flex-1">
              <View class="flex w-full min-w-0 flex-col gap-4 pb-4 pr-1">
                {renderPageHeader()}
                {renderPage()}
              </View>
            </Scroll>
          </View>
        </View>

        <View class="flex shrink-0 flex-row flex-wrap items-center justify-end gap-2 pt-2">
          <Text class="font-mono text-[11px] text-muted-foreground">
            Tab / ↑↓ 移动 · Space/Enter 切换 · Esc 关闭并回到原栏目
          </Text>
          <View class="flex-1" />
          <Button
            label="关闭"
            variant="outline"
            size="sm"
            accessibilityLabel="关闭设置窗口"
            onPress={() => handleOpenChange(false)}
          />
        </View>
      </View>
    </ModalDialog>
  );
}

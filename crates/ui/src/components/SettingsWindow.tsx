import { cleanup, signal, Scroll, Text, View } from "nsh";
import { Dialog as ModalDialog } from "nsh/base";
import { t, type TranslationKey } from "nsh/i18n";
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
import { localizeCredential, localizeHostMessage } from "../host-messages";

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

const PAGES: { id: SettingsPage; labelKey: TranslationKey; icon: string }[] = [
  { id: "general", labelKey: "settings.pages.general", icon: "settings-2" },
  { id: "appearance", labelKey: "settings.pages.appearance", icon: "sun" },
  { id: "models", labelKey: "settings.pages.models", icon: "box" },
  { id: "context", labelKey: "settings.pages.context", icon: "sliders" },
  { id: "shortcuts", labelKey: "settings.pages.shortcuts", icon: "grid-2x2-2" },
  { id: "tools", labelKey: "settings.pages.tools", icon: "terminal" },
  { id: "data", labelKey: "settings.pages.data", icon: "archive" },
  { id: "about", labelKey: "settings.pages.about", icon: "info-box" },
];

const PAGE_COPY: Record<
  SettingsPage,
  { titleKey: TranslationKey; purposeKey: TranslationKey }
> = {
  general: {
    titleKey: "settings.pages.general",
    purposeKey: "settings.purposes.general",
  },
  appearance: {
    titleKey: "settings.pages.appearance",
    purposeKey: "settings.purposes.appearance",
  },
  models: {
    titleKey: "settings.pages.models",
    purposeKey: "settings.purposes.models",
  },
  context: {
    titleKey: "settings.pages.context",
    purposeKey: "settings.purposes.context",
  },
  shortcuts: {
    titleKey: "settings.pages.shortcuts",
    purposeKey: "settings.purposes.shortcuts",
  },
  tools: {
    titleKey: "settings.pages.tools",
    purposeKey: "settings.purposes.tools",
  },
  data: {
    titleKey: "settings.pages.data",
    purposeKey: "settings.purposes.data",
  },
  about: {
    titleKey: "settings.pages.about",
    purposeKey: "settings.purposes.about",
  },
};

type ThemeOptionCopy = {
  id: string;
  nameKey: TranslationKey;
  descriptionKey: TranslationKey;
  palette: ThemeOption["palette"];
  badgeKey?: TranslationKey;
};

const THEME_OPTIONS: ThemeOptionCopy[] = [
  {
    id: "auto",
    nameKey: "settings.themes.auto.name",
    descriptionKey: "settings.themes.auto.description",
    palette: "auto",
    badgeKey: "settings.themes.auto.badge",
  },
  {
    id: "ascii-light",
    nameKey: "settings.themes.ascii_light.name",
    descriptionKey: "settings.themes.ascii_light.description",
    palette: "asciiLight",
    badgeKey: "settings.themes.ascii_light.badge",
  },
  {
    id: "ascii-dark",
    nameKey: "settings.themes.ascii_dark.name",
    descriptionKey: "settings.themes.ascii_dark.description",
    palette: "asciiDark",
  },
  {
    id: "monochrome-light",
    nameKey: "settings.themes.monochrome_light.name",
    descriptionKey: "settings.themes.monochrome_light.description",
    palette: "monochromeLight",
  },
  {
    id: "monochrome-dark",
    nameKey: "settings.themes.monochrome_dark.name",
    descriptionKey: "settings.themes.monochrome_dark.description",
    palette: "monochromeDark",
  },
  {
    id: "amber-light",
    nameKey: "settings.themes.amber_light.name",
    descriptionKey: "settings.themes.amber_light.description",
    palette: "amberLight",
  },
  {
    id: "amber-dark",
    nameKey: "settings.themes.amber_dark.name",
    descriptionKey: "settings.themes.amber_dark.description",
    palette: "amberDark",
  },
];

const THEME_GROUPS: ThemeOptionCopy[][] = [
  THEME_OPTIONS.filter(
    (theme) => theme.id === "auto" || theme.id.startsWith("ascii-"),
  ),
  THEME_OPTIONS.filter((theme) => theme.id.startsWith("monochrome-")),
  THEME_OPTIONS.filter((theme) => theme.id.startsWith("amber-")),
];

function localizeThemes(themes: ThemeOptionCopy[]): ThemeOption[] {
  return themes.map((theme) => ({
    id: theme.id,
    name: t(theme.nameKey),
    description: t(theme.descriptionKey),
    palette: theme.palette,
    badge: theme.badgeKey === undefined ? undefined : t(theme.badgeKey),
  }));
}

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
      return result.error ?? t("settings.errors.save_failed");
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

  const pageIcon = () =>
    PAGES.find((entry) => entry.id === activePage())?.icon ?? "settings-2";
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
      return null;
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
        <View class="flex flex-row items-center gap-2">
          <PixelIcon name={pageIcon()} size="md" tone="muted" />
          <Text
            testID="settings-page-title"
            class="font-mono text-heading font-bold leading-tight text-foreground"
          >
            {t(copy.titleKey)}
          </Text>
        </View>
        <Text class="font-mono text-body leading-relaxed text-muted-foreground">
          {t(copy.purposeKey)}
        </Text>
      </View>
    );
  };

  const renderGeneral = () => {
    const current = snapshot();
    const groups: SettingsGroup[] = [
      {
        title: t("settings.general.groups.projects"),
        rows: [
          row({
            id: "general.project",
            label: t("settings.general.project.label"),
            description:
              current.projectPath ?? t("settings.general.project.empty_description"),
            keywords: ["project", "workspace", "folder"],
            control: {
              kind: "value",
              value: current.projectName
                ? `${current.projectName}${current.branch ? ` · ${current.branch}` : ""}`
                : t("settings.general.project.empty_value"),
            },
          }),
          row({
            id: "general.session",
            label: t("settings.general.session.label"),
            description:
              current.sessionTitle ?? t("settings.general.session.empty_description"),
            keywords: ["session", "chat"],
            control: {
              kind: "value",
              value: current.activeSession
                ? t("settings.general.session.active_value")
                : t("settings.general.session.inactive_value"),
            },
          }),
          row({
            id: "general.new_chat",
            label: t("settings.general.new_chat.label"),
            description: t("settings.general.new_chat.description"),
            keywords: ["new", "chat", "conversation"],
            control: {
              kind: "button",
              label: t("settings.general.new_chat.label"),
            },
            disabled: props.onNewChat === undefined,
            disabledReason:
              props.onNewChat === undefined
                ? t("settings.general.new_chat.unavailable_reason")
                : null,
          }),
          row({
            id: "general.open_project",
            label: t("settings.general.open_project.label"),
            description: t("settings.general.open_project.description"),
            keywords: ["open", "project", "folder"],
            control: {
              kind: "link",
              label: t("settings.general.open_project.action"),
            },
            disabled: props.onOpenProject === undefined,
            disabledReason:
              props.onOpenProject === undefined
                ? t("settings.general.open_project.unavailable_reason")
                : null,
          }),
        ],
      },
      {
        title: t("settings.general.groups.language"),
        rows: [
          row({
            id: "general.restore_workspace",
            label: t("settings.general.restore_workspace.label"),
            description: t("settings.general.restore_workspace.description"),
            keywords: ["restore", "startup", "workspace"],
            control: { kind: "switch", checked: false },
            disabled: true,
            disabledReason: t(
              "settings.general.restore_workspace.unavailable_reason",
            ),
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
        title: t("settings.appearance.details.title"),
        rows: [
          row({
            id: "appearance.density",
            label: t("settings.appearance.density.label"),
            description: t("settings.appearance.density.description"),
            keywords: ["density", "compact", "rows"],
            control: {
              kind: "segmented",
              value: "comfortable",
              options: [
                {
                  value: "compact",
                  label: t("settings.appearance.density.compact"),
                },
                {
                  value: "comfortable",
                  label: t("settings.appearance.density.comfortable"),
                },
              ],
            },
            disabled: true,
            disabledReason: t("settings.appearance.density.unavailable_reason"),
          }),
          row({
            id: "appearance.motion",
            label: t("settings.appearance.motion.label"),
            description: t("settings.appearance.motion.description"),
            keywords: ["motion", "animation", "reduce"],
            control: { kind: "switch", checked: false },
            disabled: true,
            disabledReason: t("settings.appearance.motion.unavailable_reason"),
          }),
        ],
      },
    ];
    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <View class="flex w-full min-w-0 flex-col gap-2">
          <Text class="font-mono text-meta font-bold text-muted-foreground">
            {t("settings.appearance.theme.section")}
          </Text>
          <View
            testID="settings-theme-swatches"
            class="flex w-full min-w-0 flex-col gap-3"
          >
            {THEME_GROUPS.map((themes) => (
              <ThemeSwatches
                themes={localizeThemes(themes)}
                value={current.themeId}
                labels={{
                  current: t("settings.appearance.theme_swatch.current"),
                  auto: t("settings.appearance.theme_swatch.auto"),
                  unavailable: t("settings.appearance.theme_swatch.unavailable"),
                  group: t("settings.appearance.theme_swatch.group"),
                  currentSpoken: t("settings.appearance.theme_swatch.current_spoken"),
                  unavailableSpoken: t("settings.appearance.theme_swatch.unavailable_spoken"),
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
          <Text class="font-mono text-meta text-muted-foreground">
            {t("settings.appearance.theme.status", {
              theme: current.themeId,
              preview:
                previewThemeId() ?? t("settings.appearance.theme.preview_none"),
            })}
          </Text>
          <If when={props.onThemeSelect === undefined}>
            <Text class="font-mono text-meta text-destructive">
              {t("settings.appearance.theme.unavailable")}
            </Text>
          </If>
          <If when={rowErrors()["appearance.theme"] !== undefined}>
            <Text class="font-mono text-meta font-bold text-destructive">
              {t("settings.appearance.theme.error_kept", {
                error: rowErrors()["appearance.theme"] ?? "",
                theme: current.themeId,
              })}
            </Text>
          </If>
        </View>
        <View class="flex w-full min-w-0 flex-col gap-1 border-t border-border pt-3">
          <Text class="font-mono text-meta font-bold text-muted-foreground">
            {t("settings.appearance.scheme.section")}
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
              <ToggleGroupItem
                value="system"
                label={t("settings.appearance.scheme.system")}
                icon="monitor"
              />
            </ToggleGroup>
            <If when={props.onColorSchemeChange === undefined}>
              <Text class="font-mono text-meta text-muted-foreground">
                {t("settings.appearance.scheme.unavailable")}
              </Text>
            </If>
            <If when={rowErrors()["appearance.scheme"] !== undefined}>
              <Text class="font-mono text-meta font-bold text-destructive">
                {t("settings.common.error_rolled_back", {
                  error: rowErrors()["appearance.scheme"] ?? "",
                })}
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
            title={t("settings.models.not_connected.title")}
            body={t("settings.models.not_connected.body")}
          />
          <SettingsList
            title={null}
            purpose={null}
            rows={[
              row({
                id: "models.current",
                label: t("settings.models.current.label"),
                description: t(
                  "settings.models.current.disconnected_description",
                ),
                control: { kind: "value", value: "—" },
                disabled: true,
                disabledReason: t(
                  "settings.models.current.disabled_reason",
                ),
              }),
              row({
                id: "models.reasoning",
                label: t("settings.models.reasoning.label"),
                description: t(
                  "settings.models.reasoning.description_disconnected",
                ),
                control: { kind: "value", value: "—" },
                disabled: true,
                disabledReason: t("settings.models.reasoning.disabled_reason"),
              }),
              row({
                id: "models.open_connections",
                label: t("settings.models.open_connections.label"),
                description: t("settings.models.open_connections.description"),
                control: {
                  kind: "button",
                  label: t("settings.models.open_connections.action"),
                },
                disabled: props.onOpenConnections === undefined,
                disabledReason:
                  props.onOpenConnections === undefined
                    ? t("settings.models.open_connections.unavailable_reason")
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
        description: t("settings.models.profile.description", {
          provider:
            entry.provider ?? t("settings.models.profile.unknown_provider"),
          api_base: entry.apiBase ?? t("settings.models.profile.local"),
          credential:
            entry.credential !== null && entry.credential !== undefined
              ? localizeCredential(entry.credential)
              : t("settings.models.profile.no_credential"),
        }),
        keywords: ["connection", "provider", entry.name],
        control: isDefault
          ? {
              kind: "value",
              value: t("settings.models.profile.default_connection"),
            }
          : {
              kind: "button",
              label: t("settings.models.profile.set_default"),
            },
        disabled: isDefault || props.onDefaultConnection === undefined,
        disabledReason: isDefault
          ? t("settings.models.profile.already_default")
          : props.onDefaultConnection === undefined
            ? t("settings.models.profile.unavailable_reason")
            : null,
      });
    });
    const groups: SettingsGroup[] = [
      {
        title: t("settings.models.groups.session"),
        rows: [
          row({
            id: "models.current",
            label: t("settings.models.current.label"),
            description: t("settings.models.current.connection_description", {
              connection:
                connection || t("settings.models.current.no_connection"),
            }),
            keywords: ["model", "session"],
            control: {
              kind: "value",
              value: current.reasoningEffort
                ? t("settings.models.current.value_with_effort", {
                    model:
                      current.model || t("settings.models.current.no_model"),
                    effort: current.reasoningEffort,
                  })
                : current.model || t("settings.models.current.no_model"),
            },
          }),
          row({
            id: "models.reasoning",
            label: t("settings.models.reasoning.label"),
            description: t("settings.models.reasoning.available_levels", {
              levels:
                (current.models.models.find((entry) => entry.id === current.model)
                  ?.reasoning_efforts ?? [])
                  .map((level) => effortLabel(level))
                  .join(" / ") || t("settings.models.reasoning.none"),
            }),
            keywords: ["effort", "reasoning"],
            control: {
              kind: "value",
              value: effortLabel(current.reasoningEffort),
            },
            disabled: true,
            disabledReason:
              props.onApply === undefined
                ? t("settings.models.reasoning.unavailable_apply")
                : t("settings.models.reasoning.use_picker"),
          }),
          row({
            id: "models.default_model",
            label: t("settings.models.default_model.label"),
            description: t("settings.models.default_model.description", {
              connection:
                (current.defaultConnection ?? connection) ||
                t("settings.models.default_model.no_connection"),
            }),
            keywords: ["default", "model"],
            control: {
              kind: "button",
              label: t("settings.models.profile.set_default"),
            },
            disabled:
              props.onDefaultModel === undefined ||
              !current.activeSession ||
              current.model.length === 0 ||
              current.model === current.defaultModel,
            disabledReason:
              !current.activeSession
                ? t("settings.models.default_model.no_active_session")
                : current.model === current.defaultModel
                  ? t("settings.models.default_model.already_default")
                  : props.onDefaultModel === undefined
                    ? t("settings.models.default_model.unavailable_reason")
                    : null,
          }),
        ],
      },
      {
        title: t("settings.models.groups.connections"),
        rows: profileRows.concat(
          props.onOpenConnections !== undefined
            ? [
                row({
                  id: "models.open_connections",
                  label: t("settings.models.open_connections.manage_label"),
                  description: t(
                    "settings.models.open_connections.manage_description",
                  ),
                  control: {
                    kind: "button",
                    label: t("settings.models.open_connections.action"),
                  },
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
          <Text class="font-mono text-meta font-bold text-muted-foreground">
            {t("settings.models.connections.section")}
          </Text>
          <ListPicker
            items={current.profiles.map((entry) => ({
              id: entry.name,
              label: entry.label || entry.name,
              description:
                entry.apiBase ?? t("settings.models.profile.local"),
              badge:
                entry.default === true
                  ? t("settings.models.profile.default_badge")
                  : undefined,
              meta:
                entry.credentialReady === true
                  ? t("settings.models.profile.credential_ready")
                  : undefined,
            }))}
            value={connection || null}
            loading={current.models.loading}
            disabled={props.onSelectConnection === undefined}
            filterable
            favoritesEnabled={false}
            placeholder={t("settings.models.connections.search_placeholder")}
            accessibilityLabel={t(
              "settings.models.connections.list_accessibility",
            )}
            onSelect={(event) => props.onSelectConnection?.(event.id)}
          />
          <If when={props.onSelectConnection === undefined}>
            <Text class="font-mono text-meta text-muted-foreground">
              {t("settings.models.connections.unavailable")}
            </Text>
          </If>
        </View>
        <View class="flex w-full min-w-0 flex-col gap-2">
          <Text class="font-mono text-meta font-bold text-muted-foreground">
            {t("settings.models.list.section", {
              connection:
                connection || t("settings.models.list.no_connection"),
            })}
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
            placeholder={t("settings.models.list.search_placeholder")}
            emptyLabel={t("settings.models.list.empty")}
            noResultsLabel={t("settings.models.list.no_results", {
              query: "{query}",
            })}
            accessibilityLabel={t("settings.models.list.accessibility")}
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
              title={t("settings.models.list.error_title")}
              body={localizeHostMessage(current.models.error)}
            />
          </If>
          <If when={!current.activeSession}>
            <Text class="font-mono text-meta text-muted-foreground">
              {t("settings.models.list.no_active_session")}
            </Text>
          </If>
          <If when={props.onModelSelect === undefined}>
            <Text class="font-mono text-meta text-muted-foreground">
              {t("settings.models.list.unavailable")}
            </Text>
          </If>
          <If when={current.models.models.length === 0 && !current.models.loading}>
            <Text class="font-mono text-meta text-muted-foreground">
              {t("settings.models.list.empty_hint")}
            </Text>
          </If>
        </View>
        <If when={profile !== null}>
          <View class="flex w-full min-w-0 flex-col gap-2 border-t border-border pt-3">
            <Text class="font-mono text-meta font-bold text-muted-foreground">
              {t("settings.models.credentials.section", {
                profile: profile?.label || profile?.name || "",
              })}
            </Text>
            <If when={profile?.oauth === true}>
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                <If when={(current.oauthAccount ?? profile?.oauthAccount ?? "").length > 0}>
                  <Badge
                    label={t("settings.models.credentials.oauth_badge", {
                      account: current.oauthAccount ?? profile?.oauthAccount ?? "",
                    })}
                    variant="accent"
                  />
                </If>
                <Button
                  label={
                    current.oauthPending
                      ? t("settings.models.oauth.signing_in")
                      : t("settings.models.oauth.sign_in")
                  }
                  variant="outline"
                  size="xs"
                  icon="link"
                  disabled={
                    current.oauthPending === true ||
                    props.onOAuthSignIn === undefined
                  }
                  accessibilityLabel={t("settings.models.oauth.sign_in")}
                  onPress={() => {
                    if (props.onOAuthSignIn) {
                      runApply("models.oauth", () => props.onOAuthSignIn!());
                    }
                  }}
                />
                <Button
                  label={t("settings.models.oauth.sign_out")}
                  icon="arrow-left-box"
                  variant="ghost"
                  size="xs"
                  disabled={
                    props.onSignOut === undefined ||
                    (profile?.oauthAccount ?? current.oauthAccount ?? "").length === 0
                  }
                  accessibilityLabel={t(
                    "settings.models.oauth.sign_out_accessibility",
                  )}
                  onPress={() => {
                    if (props.onSignOut) {
                      runApply("models.signout", () =>
                        props.onSignOut!(profile?.name ?? "chatgpt"),
                      );
                    }
                  }}
                />
                <If when={props.onOAuthSignIn === undefined}>
                  <Text class="font-mono text-meta text-muted-foreground">
                    {t("settings.models.oauth.unavailable")}
                  </Text>
                </If>
              </View>
            </If>
            <If when={profile?.oauth !== true}>
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                <Input
                  value={apiKey()}
                  masked
                  placeholder={t("settings.models.api_key.placeholder")}
                  accessibilityLabel={t("settings.models.api_key.accessibility")}
                  autoCorrect={false}
                  disabled={props.onSaveApiKey === undefined}
                  class="min-w-menu flex-1"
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
                  label={t("settings.models.api_key.save")}
                  icon="save"
                  variant="outline"
                  size="sm"
                  disabled={
                    props.onSaveApiKey === undefined ||
                    apiKey().trim().length === 0 ||
                    rowSaving()["models.api_key"] === true
                  }
                  loading={rowSaving()["models.api_key"] === true}
                  accessibilityLabel={t("settings.models.api_key.save")}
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
                  <Badge
                    label={t("settings.models.api_key.credential_ready")}
                    variant="accent"
                  />
                </If>
              </View>
              <If when={props.onSaveApiKey === undefined}>
                <Text class="font-mono text-meta text-muted-foreground">
                  {t("settings.models.api_key.unavailable")}
                </Text>
              </If>
              <If when={rowErrors()["models.api_key"] !== undefined}>
                <Text class="font-mono text-meta font-bold text-destructive">
                  {t("settings.common.error", {
                    error: rowErrors()["models.api_key"] ?? "",
                  })}
                </Text>
              </If>
            </If>
            <If when={rowErrors()["models.oauth"] !== undefined}>
              <Text class="font-mono text-meta font-bold text-destructive">
                {t("settings.common.error", {
                  error: rowErrors()["models.oauth"] ?? "",
                })}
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
      window !== null && window > 0 && percent !== null
        ? `${formatTokens(used)} / ${formatTokens(window)} · ${Math.round(percent)}%`
        : formatTokens(used);
    const groups: SettingsGroup[] = [
      {
        title: t("settings.context.groups.usage"),
        rows: [
          row({
            id: "context.used",
            label: t("settings.context.used.label"),
            description:
              details?.tokensSource === "provider_usage"
                ? t("settings.context.used.description_provider_usage", {
                    cache_read: formatTokens(details?.cacheReadTokens),
                  })
                : t("settings.context.used.description_estimated", {
                    estimated: formatTokens(details?.estimatedTokens ?? used),
                    cache_read: formatTokens(details?.cacheReadTokens),
                  }),
            keywords: ["context", "tokens", "window"],
            control: { kind: "value", value: contextText },
          }),
          row({
            id: "context.cache",
            label: t("settings.context.cache.label"),
            description: t("settings.context.cache.description"),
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
            label: t("settings.context.cost.label"),
            description: t("settings.context.cost.description"),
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
            label: t("settings.context.threshold.label"),
            description: t("settings.context.threshold.description"),
            keywords: ["threshold", "compact"],
            control: {
              kind: "value",
              value: formatTokens(details?.compactionThresholdTokens),
            },
          }),
        ],
      },
      {
        title: t("settings.context.groups.compaction"),
        rows: [
          row({
            id: "context.manual_compact",
            label: t("settings.context.manual_compact.label"),
            description: t("settings.context.manual_compact.description"),
            keywords: ["compact", "manual"],
            control: {
              kind: "button",
              label: t("settings.context.manual_compact.action"),
            },
            disabled: !manualAvailable || props.onManualCompact === undefined,
            disabledReason: !manualAvailable
              ? t("settings.context.manual_compact.unavailable_host")
              : t("settings.context.manual_compact.unavailable_callback"),
          }),
          row({
            id: "context.clear_output",
            label: t("settings.context.clear_output.label"),
            description: t("settings.context.clear_output.description"),
            keywords: ["tools", "output", "clear"],
            control: {
              kind: "button",
              label: t("settings.context.clear_output.action"),
            },
            disabled: true,
            disabledReason: t("settings.context.clear_output.unavailable"),
          }),
          row({
            id: "context.fallback",
            label: t("settings.context.fallback.label"),
            description: t("settings.context.fallback.description"),
            keywords: ["overflow", "fallback"],
            control: {
              kind: "value",
              value: t("settings.context.fallback.value"),
            },
          }),
        ],
      },
    ];
    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <View class="flex w-full min-w-0 flex-col gap-1 bg-card px-3 py-2">
          <View class="flex w-full min-w-0 flex-row flex-wrap items-baseline justify-between gap-2">
            <Text class="font-mono text-meta font-bold text-muted-foreground">
              {t("settings.context.header")}
            </Text>
            <Text class="font-mono text-body font-bold tabular-nums text-foreground">
              {contextText}
            </Text>
          </View>
          <If when={percent !== null}>
            <AsciiMeter
              value={percent ?? 0}
              width={28}
              style="blocks"
              accessibilityLabel={t("settings.context.meter_accessibility", {
                percent: Math.round(percent ?? 0),
              })}
            />
          </If>
          <If when={percent === null}>
            <Text class="font-mono text-meta text-muted-foreground">
              {t("settings.context.window_unknown")}
            </Text>
          </If>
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
      const name = entry.group ?? t("settings.shortcuts.default_group");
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
            placeholder={t("settings.shortcuts.search.placeholder")}
            accessibilityLabel={t("settings.shortcuts.search.accessibility")}
            autoCorrect={false}
            class="min-w-menu flex-1"
            onChange={(event) => search.set(event.value)}
          />
          <Button
            label={t("settings.shortcuts.clear")}
            icon="trash"
            variant="ghost"
            size="xs"
            disabled={search().length === 0}
            accessibilityLabel={t("settings.shortcuts.clear_accessibility")}
            onPress={() => search.set("")}
          />
          <Text class="font-mono text-meta tabular-nums text-muted-foreground">
            {t("settings.shortcuts.count", {
              shown: filtered.length,
              total: all.length,
            })}
          </Text>
        </View>
        <If when={all.length === 0}>
          <NoticeBanner
            tone="info"
            title={t("settings.shortcuts.empty.title")}
            body={t("settings.shortcuts.empty.body")}
          />
        </If>
        <If when={all.length > 0 && filtered.length === 0}>
          <NoticeBanner
            tone="info"
            title={t("settings.shortcuts.no_results.title")}
            body={t("settings.shortcuts.no_results.body", {
              query: search().trim(),
            })}
          />
        </If>
        <View class="flex w-full min-w-0 flex-col gap-3">
          {groups.map((group) => (
            <View class="flex w-full min-w-0 flex-col">
              <Text class="pb-1 font-mono text-meta font-bold tracking-label text-muted-foreground">
                {`:: ${group.name}`}
              </Text>
              {group.items.map((entry) => (
                <View
                  testID={`settings-shortcut-${entry.id}`}
                  class="flex min-h-9 w-full min-w-0 flex-row flex-wrap items-center gap-2 border-b border-border py-2 last:border-b-0"
                >
                  <View class="flex min-w-0 flex-1 flex-col gap-1">
                    <Text class="font-mono text-body text-foreground">
                      {entry.label}
                    </Text>
                    <If when={(entry.description ?? "").length > 0}>
                      <Text class="font-mono text-meta text-muted-foreground">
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
        title: t("settings.tools.groups.approval"),
        rows: [
          row({
            id: "tools.approval_policy",
            label: t("settings.tools.approval_policy.label"),
            description: t("settings.tools.approval_policy.description"),
            keywords: ["approval", "bash", "policy", "permission"],
            control: {
              kind: "segmented",
              value: current.approvalPolicy,
              options: [
                {
                  value: "allow_all",
                  label: t("settings.tools.approval_policy.option_allow_all"),
                },
                {
                  value: "dangerous",
                  label: t("settings.tools.approval_policy.option_dangerous"),
                },
                {
                  value: "ask",
                  label: t("settings.tools.approval_policy.option_ask_all"),
                },
              ],
            },
            disabled: props.onApprovalPolicyChange === undefined,
            disabledReason:
              props.onApprovalPolicyChange === undefined
                ? t("settings.tools.approval_policy.unavailable")
                : null,
          }),
          row({
            id: "tools.auto_approve",
            label: t("settings.tools.auto_approve.label"),
            description: t("settings.tools.auto_approve.description"),
            keywords: ["auto", "approve", "network"],
            control: {
              kind: "button",
              label: t("settings.tools.auto_approve.action"),
            },
            disabled: true,
            disabledReason: t("settings.tools.auto_approve.unavailable"),
          }),
        ],
      },
      {
        title: t("settings.tools.groups.integration"),
        rows: [
          row({
            id: "tools.integrations",
            label: t("settings.tools.integrations.label"),
            description:
              integrations.length === 0
                ? t("settings.tools.integrations.empty_description")
                : t("settings.tools.integrations.count_description", {
                    count: integrations.length,
                  }),
            keywords: ["mcp", "skill", "integration"],
            control: {
              kind: "value",
              value: t("settings.tools.integrations.count_value", {
                count: integrations.length,
              }),
            },
            disabled: integrations.length === 0,
            disabledReason:
              integrations.length === 0
                ? t("settings.tools.integrations.empty_unavailable")
                : null,
          }),
          row({
            id: "tools.terminal",
            label: t("settings.tools.terminal.label"),
            description: t("settings.tools.terminal.description"),
            keywords: ["terminal", "pty", "shell"],
            control: {
              kind: "button",
              label: t("settings.tools.terminal.action"),
            },
            disabled: true,
            disabledReason: t("settings.tools.terminal.unavailable"),
          }),
        ],
      },
    ];
    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <If when={props.toolPermissions !== undefined}>
          <View class="flex w-full min-w-0 flex-col gap-1">
            <Text class="font-mono text-meta font-bold text-muted-foreground">
              {t("settings.tools.permissions.section")}
            </Text>
            <If when={toolPermissionsReason() !== null}>
              <Text class="font-mono text-meta text-muted-foreground">
                {t("settings.tools.permissions.unavailable", {
                  reason: toolPermissionsReason() ?? "",
                })}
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
          <Text class="font-mono text-meta font-bold text-muted-foreground">
            {t("settings.tools.integrations.section")}
          </Text>
          <Text
            testID="integration-readonly-reason"
            class="font-mono text-meta text-muted-foreground"
          >
            {t("settings.tools.integrations.readonly_reason")}
          </Text>
          <IntegrationList
            items={integrations}
            canEdit={props.onIntegrationToggle !== undefined}
            canAdd={props.onIntegrationAdd !== undefined}
            addReason={t("settings.tools.integrations.add_unavailable")}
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
        label: t("settings.data.storage.project_dir"),
        value: current.projectPath ?? t("settings.data.storage.not_selected"),
      },
      {
        label: t("settings.data.storage.work_dir"),
        value: current.projectPath ?? "—",
      },
      {
        label: t("settings.data.storage.total_sessions"),
        value: String(current.totalSessions ?? 0),
      },
    ];
    if ((current.contextFilePath ?? "").length > 0) {
      storageRows.push({
        label: t("settings.data.storage.context_file"),
        value: current.contextFilePath ?? "",
      });
    }
    const groups: SettingsGroup[] = [
      {
        title: t("settings.data.groups.session"),
        rows: [
          row({
            id: current.archived === true ? "data.restore" : "data.archive",
            label:
              current.archived === true
                ? t("settings.data.session.restore_label")
                : t("settings.data.session.archive_label"),
            description:
              current.archived === true
                ? t("settings.data.session.archived_description", {
                    time:
                      current.archivedAt ??
                      t("settings.data.session.unknown_time"),
                  })
                : t("settings.data.session.archive_description"),
            keywords: ["archive", "restore", "session"],
            control: {
              kind: "button",
              label:
                current.archived === true
                  ? t("settings.data.session.restore_action")
                  : t("settings.data.session.archive_action"),
            },
            disabled:
              current.activeSession !== true ||
              (current.archived === true
                ? props.onRestoreSession === undefined
                : props.onArchiveSession === undefined),
            disabledReason:
              current.activeSession !== true
                ? t("settings.data.session.no_active_session")
                : current.archived === true
                  ? props.onRestoreSession === undefined
                    ? t("settings.data.session.restore_unavailable")
                    : null
                  : props.onArchiveSession === undefined
                    ? t("settings.data.session.archive_unavailable")
                    : null,
          }),
          row({
            id: "data.clear",
            label: t("settings.data.clear.label"),
            description: t("settings.data.clear.description"),
            keywords: ["clear", "delete", "storage"],
            control: {
              kind: "button",
              label: t("settings.data.clear.action"),
            },
            disabled: true,
            disabledReason: t("settings.data.clear.unavailable"),
          }),
          row({
            id: "data.export",
            label: t("settings.data.export.label"),
            description: t("settings.data.export.description"),
            keywords: ["export", "backup"],
            control: {
              kind: "button",
              label: t("settings.data.export.action"),
            },
            disabled: true,
            disabledReason: t("settings.data.export.unavailable"),
          }),
        ],
      },
    ];
    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <KeyValueList
          groups={[
            { title: t("settings.data.storage.title"), rows: storageRows },
          ]}
          dense
        />
        <View class="flex w-full min-w-0 flex-col border-t border-border">
          <View class="flex min-h-9 w-full min-w-0 flex-row flex-wrap items-center gap-3 border-b border-border py-2">
            <View class="flex min-w-0 flex-1 flex-col gap-1">
              <Text class="font-mono text-body text-foreground">
                {t("settings.data.all_sessions.label")}
              </Text>
              <Text class="font-mono text-body leading-snug text-muted-foreground">
                {t("settings.data.all_sessions.description")}
              </Text>
              <If when={props.onAllSessionsChange === undefined}>
                <Text class="font-mono text-meta text-muted-foreground">
                  {t("settings.data.all_sessions.unavailable")}
                </Text>
              </If>
              <If when={rowErrors()["data.all_sessions"] !== undefined}>
                <Text class="font-mono text-meta font-bold text-destructive">
                  {t("settings.common.error_rolled_back", {
                    error: rowErrors()["data.all_sessions"] ?? "",
                  })}
                </Text>
              </If>
            </View>
            <Switch
              checked={current.allSessions}
              label={null}
              accessibilityLabel={t("settings.data.all_sessions.label")}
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
            <View class="flex min-w-0 flex-1 flex-col gap-1">
              <Text class="font-mono text-body text-foreground">
                {t("settings.data.archived_view.label")}
              </Text>
              <Text class="font-mono text-body leading-snug text-muted-foreground">
                {t("settings.data.archived_view.description")}
              </Text>
              <If when={props.onArchivedViewChange === undefined}>
                <Text class="font-mono text-meta text-muted-foreground">
                  {t("settings.data.archived_view.unavailable")}
                </Text>
              </If>
              <If when={rowErrors()["data.archived_view"] !== undefined}>
                <Text class="font-mono text-meta font-bold text-destructive">
                  {t("settings.common.error_rolled_back", {
                    error: rowErrors()["data.archived_view"] ?? "",
                  })}
                </Text>
              </If>
            </View>
            <Switch
              checked={current.archivedView}
              label={null}
              accessibilityLabel={t("settings.data.archived_view.label")}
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
        <Text class="font-mono text-body leading-relaxed text-muted-foreground">
          {t("settings.data.footer")}
        </Text>
      </View>
    );
  };

  const renderAbout = () => {
    const current = about();
    const rows: SettingsRow[] = [
      row({
        id: "about.copy",
        label: t("settings.about.copy.label"),
        description: versionText(),
        keywords: ["copy", "version"],
        control: {
          kind: "button",
          label: copied()
            ? t("settings.about.copy.copied")
            : t("settings.about.copy.action"),
        },
        disabled: props.onCopy === undefined,
        disabledReason:
          props.onCopy === undefined
            ? t("settings.about.copy.unavailable")
            : null,
      }),
      row({
        id: "about.update",
        label: t("settings.about.update.label"),
        description: t("settings.about.update.description"),
        keywords: ["update", "version"],
        control: {
          kind: "button",
          label: t("settings.about.update.action"),
        },
        disabled: true,
        disabledReason: t("settings.about.update.unavailable"),
      }),
    ];
    const infoRows = [
      { label: t("settings.about.info.app"), value: current.name },
      {
        label: t("settings.about.info.version"),
        value: `${current.version} (${current.build})`,
      },
      {
        label: t("settings.about.info.ui_library"),
        value: `nsh-glyph ${current.glyphVersion}`,
      },
      { label: t("settings.about.info.runtime"), value: current.runtime },
    ];
    if ((current.license ?? "").length > 0) {
      infoRows.push({
        label: t("settings.about.info.license"),
        value: current.license ?? "",
      });
    }
    return (
      <View class="flex w-full min-w-0 flex-col gap-4">
        <KeyValueList
          groups={[
            { title: t("settings.about.info.title"), rows: infoRows },
          ]}
          dense
        />
        <SettingsList
          title={null}
          purpose={null}
          rows={rows}
          search={search()}
          onSearchChange={(event) => search.set(event.query)}
          onChange={handlePageChange}
        />
        <If when={copied()}>
          <Badge
            label={t("settings.about.copied_badge")}
            variant="accent"
          />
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
      accessibilityLabel={t("settings.window.title")}
      accessibilityDescription={t("settings.window.description")}
      class="pointer-events-none fixed inset-0 z-50 flex items-center justify-center p-4"
      backdropClass="fixed inset-0 z-50 bg-muted-foreground/50"
      onOpenChange={(event) => handleOpenChange(event.open)}
    >
      <View
        testID="settings-window"
        class="pointer-events-auto relative z-50 flex h-170 max-h-full w-full min-w-0 flex-col gap-4 overflow-hidden border border-border bg-background p-6 font-mono text-foreground outline-none md:w-250 md:max-w-full"
      >
        <View class="flex shrink-0 flex-col gap-1">
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
            <Text class="font-display text-heading font-bold tracking-tight text-foreground">
              {t("settings.window.title")}
            </Text>
            <Badge label={t("settings.window.badge")} variant="outline" />
            <View class="flex-1" />
            <View class="flex flex-row items-center gap-2">
              <Kbd label="Ctrl+," />
              <Text class="font-mono text-meta text-muted-foreground">
                {t("settings.window.command_palette_hint")}
              </Text>
            </View>
            <Button
              label={t("settings.window.close")}
              variant="ghost"
              size="xs"
              icon="close"
              accessibilityLabel={t("settings.window.close_accessibility")}
              onPress={() => handleOpenChange(false)}
            />
          </View>
          <Text class="font-mono text-body leading-relaxed text-muted-foreground">
            {t("settings.window.description")}
          </Text>
        </View>

        <View
          testID="settings-window-body"
          class="flex min-h-0 w-full min-w-0 flex-1 flex-col gap-0 md:flex-row"
        >
          <View
            testID="settings-nav"
            class="flex w-full min-w-0 shrink-0 flex-row flex-wrap items-center gap-1 border-b border-border pb-2 md:w-42 md:flex-col md:flex-nowrap md:items-stretch md:border-b-0 md:border-r md:pb-0 md:pr-2"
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
                  accessibilityLabel={t("settings.pages.accessibility", {
                    page: t(entry.labelKey),
                  })}
                  accessibilityState={{ selected }}
                  captureKeys="all"
                  onPress={() => selectPage(entry.id)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" || event.key === " ") {
                      selectPage(entry.id);
                    }
                  }}
                  class={`flex min-h-8 min-w-0 cursor-pointer flex-row items-center gap-2 p-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring md:w-full ${
                    selected
                      ? "bg-secondary text-accent-foreground"
                      : "text-foreground hover:bg-secondary"
                  }`}
                >
                  <Text class="w-3 shrink-0 font-mono text-meta font-bold text-accent-foreground">
                    {selected ? "▸" : " "}
                  </Text>
                  <PixelIcon
                    name={entry.icon}
                    size="xs"
                    tone={selected ? "primary" : "muted"}
                  />
                  <Text
                    class={`min-w-0 flex-1 truncate font-mono text-body ${
                      selected
                        ? "font-bold text-accent-foreground"
                        : "text-foreground"
                    }`}
                  >
                    {t(entry.labelKey)}
                  </Text>
                </View>
              );
            })}
            <View class="hidden md:flex md:flex-1" />
            <Text class="hidden font-mono text-meta text-muted-foreground md:block">
              {t("settings.nav.escape_hint")}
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
          <Text class="font-mono text-meta text-muted-foreground">
            {t("settings.window.footer_hint")}
          </Text>
          <View class="flex-1" />
          <Button
            label={t("settings.window.close")}
            icon="close"
            variant="outline"
            size="sm"
            accessibilityLabel={t(
              "settings.window.close_window_accessibility",
            )}
            onPress={() => handleOpenChange(false)}
          />
        </View>
      </View>
    </ModalDialog>
  );
}

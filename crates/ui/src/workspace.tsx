import {
  cleanup,
  colorScheme,
  computed,
  effect,
  keymap,
  platform,
  setColorScheme,
  signal,
  Text,
  View,
  type ViewRef,
} from "nsh";
import { t } from "nsh/i18n";
import { localizeHostMessage } from "./host-messages";
import {
  Alert,
  AlertDialog,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  Button,
  Command,
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Input,
  Theme,
  type ComposerRef,
} from "nsh-glyph";
import {
  CheckpointActions,
  PlanCard,
  SettingsWindow,
  UndoPreviewDialog,
  type CheckpointActionState,
  type SettingsApplyResult,
  type SettingsColorScheme,
  type SettingsPage,
  type SettingsShortcut,
  type SettingsSnapshot,
  type UndoPreviewView,
} from "./components";
import {
  formatTokens,
  parseActionResult,
  parseDirInfo,
  parseSnapshot,
} from "./workspace-state";
import type {
  DirInfo,
  EventRow,
  PreparedImage,
  Snapshot,
  ToolDiffView,
  ToolOutputView,
  WorkbenchClient,
} from "./workspace-types";
import {
  AttachDialog,
  ModelDialog,
  ProjectDialog,
  SessionInfoDialog,
} from "./workspace-dialogs";
import {
  ComposerPane,
  InteractionGate,
  SessionRail,
  StatusBar,
  Transcript,
} from "./workspace-parts";

export type * from "./workspace-types";
export { parseActionResult, parseSnapshot } from "./workspace-state";

Theme.selectTheme("ascii");

export function WorkspaceView(props: { client: WorkbenchClient }) {
  const state = signal<Snapshot>(parseSnapshot(props.client.refresh()));
  const activeId = signal<string | null>(state().activeId);
  let seen = state().revision;
  const draft = signal("");
  const pendingImages = signal<PreparedImage[]>([]);
  const attachOpen = signal(false);
  const attachPath = signal("");
  const attachError = signal<string | null>(null);
  const query = signal(state().query);
  const renaming = signal<string | null>(null);
  const renameDraft = signal("");
  const renameError = signal<string | null>(null);
  const pendingDelete = signal<string | null>(null);
  const deleteError = signal<string | null>(null);
  const modelOpen = signal(false);
  const settingsOpen = signal(false);
  const settingsPage = signal<SettingsPage>("general");
  const paletteOpen = signal(false);
  const paletteQuery = signal("");
  const baseTheme = signal(
    Theme.currentThemeId() === "monochrome"
      ? "monochrome"
      : Theme.currentThemeId() === "amber"
        ? "amber"
        : "ascii",
  );
  const schemeChoice = signal<SettingsColorScheme>("light");
  const sessionInfoOpen = signal(false);
  const projectOpen = signal(false);
  const projectPath = signal("");
  const projectInfo = signal<DirInfo | null>(null);
  const projectError = signal<string | null>(null);
  const outputs = signal<Record<string, ToolOutputView>>({});
  const diffs = signal<Record<string, ToolDiffView>>({});
  const searchRef = signal<ViewRef | undefined>(undefined);
  const composerRef = signal<ComposerRef | undefined>(undefined);
  const followTick = signal(0);
  const actionError = signal<string | null>(null);
  const checkpointResolution = signal<{
    id: string;
    state: CheckpointActionState;
  } | null>(null);
  const undoOpen = signal(false);
  const undoPreview = signal<UndoPreviewView | null>(null);
  const undoError = signal<string | null>(null);
  const undoStep = signal<number | null>(null);
  const undoConfirming = signal(false);

  const pendingApprovals = () =>
    state().approvals.filter((approval) => approval.resolution === null);
  const pendingQuestions = () =>
    state().questions.filter((question) => question.response === null);
  const waiting = () =>
    pendingApprovals().length + pendingQuestions().length > 0;
  const latestPlan = () => {
    const list = state().plans;
    return list.length > 0 ? list[list.length - 1] : null;
  };
  const latestCheckpoint = () => {
    const list = state().checkpoints;
    return list.length > 0 ? list[list.length - 1] : null;
  };
  const checkpointActionState = (): CheckpointActionState => {
    const checkpoint = latestCheckpoint();
    if (!checkpoint) {
      return "pending";
    }
    const resolution = checkpointResolution();
    return resolution && resolution.id === checkpoint.id
      ? resolution.state
      : "pending";
  };
  const reconnect = () => state().reconnect;
  const reconnectTitle = () => {
    const current = reconnect();
    if (!current) {
      return "";
    }
    switch (current.phase) {
      case "disconnected":
        return t("workspace.coordinator.reconnect.title.disconnected");
      case "reconnecting":
        return t("workspace.coordinator.reconnect.title.reconnecting", {
          attempt: Math.max(1, current.attempt),
          max: Math.max(1, current.maxAttempts),
        });
      case "recovered":
        return t("workspace.coordinator.reconnect.title.recovered");
      case "failed":
        return t("workspace.coordinator.reconnect.title.failed");
      case "cancelled":
        return t("workspace.coordinator.reconnect.title.cancelled");
    }
  };
  const reconnectMessage = () => {
    const current = reconnect();
    if (!current) {
      return "";
    }
    const parts = [localizeHostMessage(current.message)];
    if (current.resumesTurn) {
      parts.push(t("workspace.coordinator.reconnect.turn_continues"));
    } else if (current.phase === "failed" || current.phase === "cancelled") {
      parts.push(t("workspace.coordinator.reconnect.turn_paused"));
    }
    if (!current.canRetryNow) {
      parts.push(t("workspace.coordinator.reconnect.manual_retry_unavailable"));
    }
    return parts.filter((part) => part.trim().length > 0).join(" ");
  };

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
  const openUndoPreview = (step: number) => {
    const sessionId = state().activeId;
    if (!sessionId || step <= 0) {
      actionError.set(t("workspace.coordinator.error.no_undo_step"));
      return;
    }
    undoStep.set(step);
    undoPreview.set(null);
    undoError.set(null);
    undoConfirming.set(false);
    undoOpen.set(true);
    const raw = props.client.previewRevert(sessionId, step);
    try {
      const parsed = JSON.parse(raw) as {
        ok?: boolean;
        preview?: UndoPreviewView;
        error?: string;
      };
      if (!parsed.ok || !parsed.preview) {
        undoError.set(
          localizeHostMessage(
            parsed.error,
            t("workspace.coordinator.error.undo_preview_failed"),
          ),
        );
        return;
      }
      undoPreview.set(parsed.preview);
    } catch {
      undoError.set(t("workspace.coordinator.error.invalid_revert_preview"));
    }
  };
  const confirmUndo = () => {
    const sessionId = state().activeId;
    const step = undoStep();
    if (!sessionId || step === null || undoConfirming()) {
      return;
    }
    undoConfirming.set(true);
    const result = parseActionResult(props.client.revertStep(sessionId, step));
    undoConfirming.set(false);
    if (!result.ok) {
      undoError.set(result.error ?? t("workspace.coordinator.error.revert_failed"));
      return;
    }
    const checkpoint = latestCheckpoint();
    if (checkpoint) {
      checkpointResolution.set({ id: checkpoint.id, state: "discarded" });
    }
    undoOpen.set(false);
    undoPreview.set(null);
    undoError.set(null);
    actionError.set(null);
    refresh();
    focusComposer(true);
  };
  const keepCheckpoint = () => {
    const checkpoint = latestCheckpoint();
    if (checkpoint) {
      checkpointResolution.set({ id: checkpoint.id, state: "kept" });
    }
  };
  const discardCheckpoint = () => {
    const checkpoint = latestCheckpoint();
    const step = checkpoint?.steps[checkpoint.steps.length - 1]?.step ?? 0;
    if (!checkpoint || step <= 0) {
      actionError.set(t("workspace.coordinator.error.no_checkpoint_undo_step"));
      return;
    }
    openUndoPreview(step);
  };
  const reviseCheckpoint = (note: string) => {
    const checkpoint = latestCheckpoint();
    if (checkpoint) {
      checkpointResolution.set({ id: checkpoint.id, state: "kept" });
    }
    const text = note.trim();
    if (text) {
      const current = draft().trimEnd();
      draft.set(current.length > 0 ? `${current}\n${text}` : text);
    }
    focusComposer(true);
  };
  const select = (id: string) => {
    if (props.client.select(id)) {
      actionError.set(null);
    }
  };
  const inspectProjectPath = (raw: string) => {
    const target = raw.trim();
    if (!target) {
      projectInfo.set(null);
      projectError.set(t("workspace.coordinator.error.project_directory_required"));
      return;
    }
    const result = parseDirInfo(props.client.inspectDir(target));
    if (!result.ok) {
      projectInfo.set(null);
      projectError.set(result.error ?? t("workspace.coordinator.error.inspect_directory_failed"));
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
      projectError.set(result.error ?? t("workspace.coordinator.error.add_project_failed"));
      return;
    }
    projectError.set(null);
    projectOpen.set(false);
    draft.set("");
    pendingImages.set([]);
    refresh();
    focusComposer(true);
  };
  const switchProject = (cwd: string) => {
    const target = cwd.trim();
    if (!target) {
      return;
    }
    const result = parseActionResult(props.client.selectProject(target));
    if (!result.ok) {
      actionError.set(
        result.error ?? t("workspace.coordinator.error.switch_project_failed", { target }),
      );
      return;
    }
    actionError.set(null);
    refresh();
  };
  const removeProject = (cwd: string) => {
    if (!cwd) {
      return;
    }
    const result = parseActionResult(props.client.forgetProject(cwd));
    if (!result.ok) {
      actionError.set(
        result.error ?? t("workspace.coordinator.error.remove_project_failed", { cwd }),
      );
      return;
    }
    actionError.set(null);
    refresh();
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
          projectError.set(
            result.error ?? t("workspace.coordinator.error.open_folder_picker_failed"),
          );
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
      actionError.set(null);
      draft.set("");
      pendingImages.set([]);
      refresh();
      focusComposer();
    } else {
      actionError.set(t("workspace.coordinator.error.new_chat_failed", { cwd }));
    }
  };
  const setAllSessions = (enabled: boolean) => {
    if (props.client.setAllSessions(enabled)) {
      actionError.set(null);
    }
    refresh();
  };
  const setArchivedView = (enabled: boolean) => {
    if (props.client.setArchivedView(enabled)) {
      actionError.set(null);
    }
    refresh();
  };
  const trustProject = (cwd: string) => {
    if (!cwd) {
      return;
    }
    const result = parseActionResult(props.client.trustProject(cwd));
    if (!result.ok) {
      actionError.set(result.error ?? t("workspace.coordinator.error.trust_project_failed", { cwd }));
      return;
    }
    actionError.set(null);
    refresh();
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
  const effectiveScheme = (): SettingsColorScheme =>
    schemeChoice() === "system"
      ? "system"
      : colorScheme() === "dark"
        ? "dark"
        : "light";
  const settingsThemeKey = () =>
    schemeChoice() === "system"
      ? "auto"
      : `${baseTheme()}-${effectiveScheme()}`;
  const applySettingsTheme = (id: string): SettingsApplyResult => {
    switch (id) {
      case "auto":
        setColorScheme("system");
        schemeChoice.set("system");
        return { ok: true };
      case "ascii-light":
        Theme.selectTheme("ascii");
        baseTheme.set("ascii");
        setColorScheme("light");
        schemeChoice.set("light");
        return { ok: true };
      case "ascii-dark":
        Theme.selectTheme("ascii");
        baseTheme.set("ascii");
        setColorScheme("dark");
        schemeChoice.set("dark");
        return { ok: true };
      case "monochrome-light":
        Theme.selectTheme("monochrome");
        baseTheme.set("monochrome");
        setColorScheme("light");
        schemeChoice.set("light");
        return { ok: true };
      case "monochrome-dark":
        Theme.selectTheme("monochrome");
        baseTheme.set("monochrome");
        setColorScheme("dark");
        schemeChoice.set("dark");
        return { ok: true };
      case "amber-light":
        Theme.selectTheme("amber");
        baseTheme.set("amber");
        setColorScheme("light");
        schemeChoice.set("light");
        return { ok: true };
      case "amber-dark":
        Theme.selectTheme("amber");
        baseTheme.set("amber");
        setColorScheme("dark");
        schemeChoice.set("dark");
        return { ok: true };
      default:
        return { ok: false, error: t("workspace.coordinator.error.unknown_theme", { id }) };
    }
  };
  const applySettingsScheme = (
    scheme: SettingsColorScheme,
  ): SettingsApplyResult => {
    setColorScheme(scheme);
    schemeChoice.set(scheme);
    return { ok: true };
  };
  const openSettings = (page: SettingsPage = "general") => {
    settingsPage.set(page);
    settingsOpen.set(true);
    if (page === "models") {
      const current = state();
      const name =
        current.models.connection ||
        current.connection ||
        current.profiles.find((item) => item.default)?.name ||
        current.profiles[0]?.name;
      if (name && current.profiles.length > 0 && !current.models.loading) {
        props.client.loadModels(name);
      }
    }
  };
  const openSessionInfo = () => {
    if (state().activeId) {
      sessionInfoOpen.set(true);
    }
  };
  const selectSettingsConnection = (connection: string) => {
    props.client.loadModels(connection);
    refresh();
  };
  const saveSettingsApiKey = (
    connection: string,
    key: string,
  ): SettingsApplyResult => {
    const result = parseActionResult(props.client.saveApiKey(connection, key));
    if (result.ok) {
      refresh();
      props.client.loadModels(connection);
    }
    return { ok: result.ok, error: result.error ?? null };
  };
  const setSettingsDefaultConnection = (
    connection: string,
  ): SettingsApplyResult => {
    const result = parseActionResult(props.client.setDefaultConnection(connection));
    if (result.ok) {
      refresh();
    }
    return { ok: result.ok, error: result.error ?? null };
  };
  const selectSettingsModel = (
    connection: string,
    model: string,
  ): SettingsApplyResult => {
    const result = parseActionResult(props.client.selectModel(connection, model));
    if (result.ok) {
      refresh();
    }
    return { ok: result.ok, error: result.error ?? null };
  };
  const setSettingsDefaultModel = (
    connection: string,
    model: string,
  ): SettingsApplyResult => {
    const result = parseActionResult(props.client.setDefaultModel(connection, model));
    if (result.ok) {
      refresh();
    }
    return { ok: result.ok, error: result.error ?? null };
  };
  const settingsOAuthSignIn = (): SettingsApplyResult => {
    const started = props.client.startOauth(platform.idiom === "terminal");
    if (!started && !state().oauth.pending) {
      return {
        ok: false,
        error: localizeHostMessage(
          state().oauth.error,
          t("workspace.coordinator.error.oauth_sign_in_failed"),
        ),
      };
    }
    return { ok: true };
  };
  const settingsSignOut = (connection: string): SettingsApplyResult => {
    const result = parseActionResult(props.client.signOut(connection));
    if (result.ok) {
      refresh();
    }
    return { ok: result.ok, error: result.error ?? null };
  };
  const settingsApprovalPolicy = (policy: string): SettingsApplyResult => {
    const result = parseActionResult(props.client.setApprovalPolicy(policy));
    if (result.ok) {
      refresh();
    }
    return { ok: result.ok, error: result.error ?? null };
  };
  const settingsAllSessions = (enabled: boolean): SettingsApplyResult => {
    if (!props.client.setAllSessions(enabled)) {
      return { ok: false, error: t("workspace.coordinator.error.all_sessions_toggle_failed") };
    }
    refresh();
    return { ok: true };
  };
  const settingsArchivedView = (enabled: boolean): SettingsApplyResult => {
    if (!props.client.setArchivedView(enabled)) {
      return { ok: false, error: t("workspace.coordinator.error.archived_view_toggle_failed") };
    }
    refresh();
    return { ok: true };
  };
  const settingsArchiveSession = (): SettingsApplyResult => {
    const id = state().activeId;
    if (!id || state().busy) {
      return { ok: false, error: t("workspace.coordinator.error.no_active_session_to_archive") };
    }
    if (!props.client.archiveSession(id)) {
      return { ok: false, error: t("workspace.coordinator.error.archive_session_failed") };
    }
    draft.set("");
    refresh();
    return { ok: true };
  };
  const settingsRestoreSession = (): SettingsApplyResult => {
    const id = state().activeId;
    if (!id || state().busy) {
      return { ok: false, error: t("workspace.coordinator.error.no_archived_session_to_restore") };
    }
    if (!props.client.restoreSession(id)) {
      return { ok: false, error: t("workspace.coordinator.error.restore_session_failed") };
    }
    refresh();
    return { ok: true };
  };
  const settingsSnapshot = computed<SettingsSnapshot>(() => {
    const current = state();
    const profile =
      current.profiles.find(
        (item) => item.name === (current.models.connection || current.connection),
      ) ??
      current.profiles.find((item) => item.default) ??
      current.profiles[0] ??
      null;
    const cacheHitPercent =
      current.contextDetails && current.contextTokens > 0
        ? Math.min(
            100,
            Math.max(
              0,
              Math.round(
                (current.contextDetails.cacheReadTokens / current.contextTokens) *
                  100,
              ),
            ),
          )
        : null;
    const activeSession = current.activeId
      ? current.sessions.find((session) => session.id === current.activeId) ?? null
      : null;
    return {
      projectName: current.currentProject.name || null,
      projectPath: current.currentProject.cwd || current.cwd || null,
      branch: current.currentProject.branch || null,
      sessionTitle: current.activeId ? current.title : null,
      sessionId: current.activeId,
      activeSession: current.activeId !== null,
      connection: current.connection,
      model: current.model,
      reasoningEffort: current.reasoningEffort,
      defaultConnection:
        current.profiles.find((item) => item.default)?.name ?? null,
      defaultModel: profile?.defaultModel ?? null,
      profiles: current.profiles.map((item) => ({
        name: item.name,
        label: item.label,
        provider: item.provider,
        apiBase: item.apiBase,
        model: item.model,
        defaultModel: item.defaultModel,
        credential: item.credential,
        credentialReady: item.credentialReady,
        oauth: item.oauth,
        oauthAccount: item.oauthAccount,
        default: item.default,
      })),
      models: {
        connection: current.models.connection || current.connection,
        loading: current.models.loading,
        models: current.models.models.map((model) => ({
          id: model.id,
          label: model.display_name ?? model.id,
          description:
            model.context_window !== null &&
            model.context_window !== undefined &&
            model.context_window > 0
              ? t("workspace.coordinator.settings.model_context", {
                  tokens: formatTokens(model.context_window),
                })
              : null,
          meta: model.id === current.model
            ? t("workspace.coordinator.settings.model_current")
            : null,
        })),
        error: current.models.error,
      },
      oauthPending: current.oauth.pending,
      oauthAccount:
        current.profiles.find((item) => item.oauth)?.oauthAccount ?? null,
      contextUsed: current.contextTokens,
      contextWindow: current.contextWindow ?? null,
      contextDetails: current.contextDetails,
      cacheHitPercent,
      costUsd: current.costUsd,
      approvalPolicy: current.approvalPolicy,
      allSessions: current.allSessions,
      archivedView: current.archivedView,
      archived: current.activeArchived,
      archivedAt: activeSession?.updatedAt ?? null,
      totalSessions: current.totalSessions,
      themeId: settingsThemeKey(),
      colorScheme: effectiveScheme(),
      integrations: [],
    };
  });
  const settingsShortcuts = computed<SettingsShortcut[]>(() => [
    {
      id: "new_chat",
      label: t("workspace.coordinator.shortcut.new_chat.label"),
      keys: keymap.label("mod+n"),
      description: t("workspace.coordinator.shortcut.new_chat.description"),
      group: t("workspace.coordinator.group.sessions"),
    },
    {
      id: "search",
      label: t("workspace.coordinator.shortcut.search.label"),
      keys: `${keymap.label("mod+f")} / /`,
      description: t("workspace.coordinator.shortcut.search.description"),
      group: t("workspace.coordinator.group.navigation"),
    },
    {
      id: "switch_project",
      label: t("workspace.coordinator.shortcut.switch_project.label"),
      keys: keymap.label("mod+1").replace(/1$/, "1–9"),
      description: t("workspace.coordinator.shortcut.switch_project.description"),
      group: t("workspace.coordinator.group.navigation"),
    },
    {
      id: "commands",
      label: t("workspace.coordinator.shortcut.commands.label"),
      keys: keymap.label("mod+k"),
      description: t("workspace.coordinator.shortcut.commands.description"),
      group: t("workspace.coordinator.group.global"),
    },
    {
      id: "settings",
      label: t("workspace.coordinator.shortcut.settings.label"),
      keys: keymap.label("mod+,"),
      description: t("workspace.coordinator.shortcut.settings.description"),
      group: t("workspace.coordinator.group.global"),
    },
    {
      id: "session_info",
      label: t("workspace.coordinator.shortcut.session_info.label"),
      keys: keymap.label("mod+i"),
      description: t("workspace.coordinator.shortcut.session_info.description"),
      group: t("workspace.coordinator.group.global"),
    },
    {
      id: "escape",
      label: t("workspace.coordinator.shortcut.escape.label"),
      keys: keymap.label("escape"),
      description: t("workspace.coordinator.shortcut.escape.description"),
      group: t("workspace.coordinator.group.global"),
    },
    {
      id: "send",
      label: t("workspace.coordinator.shortcut.send.label"),
      keys: keymap.label("enter"),
      description: t("workspace.coordinator.shortcut.send.description"),
      group: t("workspace.coordinator.group.editing"),
    },
    {
      id: "newline",
      label: t("workspace.coordinator.shortcut.newline.label"),
      keys: keymap.label("shift+enter"),
      description: t("workspace.coordinator.shortcut.newline.description"),
      group: t("workspace.coordinator.group.editing"),
    },
  ]);
  const settingsAbout = computed(() => ({
    name: "Dot Code",
    version: "1.0.0",
    build: "1",
    glyphVersion: "0.4.0",
    runtime: "nsh 0.10.1",
    license: null as string | null,
  }));
  const paletteItems = computed(() => [
    {
      id: "settings",
      label: t("workspace.coordinator.palette.label.settings"),
      keywords: ["settings", "preferences", "配置"],
      group: t("workspace.coordinator.group.app"),
      shortcut: "mod+,",
    },
    {
      id: "models",
      label: t("workspace.coordinator.palette.label.models"),
      keywords: ["model", "connection", "oauth", "api"],
      group: t("workspace.coordinator.group.app"),
    },
    {
      id: "appearance",
      label: t("workspace.coordinator.palette.label.appearance"),
      keywords: ["theme", "appearance", "主题", "明暗"],
      group: t("workspace.coordinator.group.app"),
    },
    {
      id: "shortcuts",
      label: t("workspace.coordinator.palette.label.shortcuts"),
      keywords: ["keyboard", "shortcut"],
      group: t("workspace.coordinator.group.app"),
    },
    {
      id: "new_chat",
      label: t("workspace.coordinator.palette.label.new_chat"),
      keywords: ["new", "chat", "conversation"],
      group: t("workspace.coordinator.group.sessions"),
      shortcut: "mod+n",
    },
    {
      id: "session_info",
      label: t("workspace.coordinator.palette.label.session_info"),
      keywords: ["info", "session", "context"],
      group: t("workspace.coordinator.group.sessions"),
      shortcut: "mod+i",
    },
    {
      id: "search",
      label: t("workspace.coordinator.palette.label.search"),
      keywords: ["search", "find"],
      group: t("workspace.coordinator.group.navigation"),
      shortcut: "mod+f",
    },
    {
      id: "open_project",
      label: t("workspace.coordinator.palette.label.open_project"),
      keywords: ["project", "folder", "workspace"],
      group: t("workspace.coordinator.group.project"),
    },
  ]);
  const runPaletteCommand = (id: string) => {
    paletteOpen.set(false);
    paletteQuery.set("");
    switch (id) {
      case "settings":
        openSettings("general");
        break;
      case "models":
        openSettings("models");
        break;
      case "appearance":
        openSettings("appearance");
        break;
      case "shortcuts":
        openSettings("shortcuts");
        break;
      case "new_chat": {
        const cwd = state().currentProject.cwd || state().cwd;
        if (cwd) {
          newChat(cwd);
        }
        break;
      }
      case "session_info":
        openSessionInfo();
        break;
      case "search":
        focusSearch();
        break;
      case "open_project":
        openProjectDialog();
        break;
    }
  };
  const changeQuery = (value: string) => {
    query.set(value);
    props.client.setQuery(value);
  };
  const openAttachDialog = () => {
    if (pendingImages().length >= 8) {
      actionError.set(t("workspace.coordinator.error.too_many_images"));
      return;
    }
    attachPath.set("");
    attachError.set(null);
    attachOpen.set(true);
  };
  const addImagePath = (raw: string) => {
    const target = raw.trim();
    if (!target) {
      attachError.set(t("workspace.coordinator.error.image_path_required"));
      return;
    }
    if (pendingImages().length >= 8) {
      attachError.set(t("workspace.coordinator.error.too_many_images"));
      return;
    }
    const result = parseActionResult(props.client.inspectImage(target));
    const image = result.image;
    if (!result.ok || !image) {
      attachError.set(result.error ?? t("workspace.coordinator.error.attach_image_failed"));
      return;
    }
    if (pendingImages().some((existing) => existing.path === image.path)) {
      attachError.set(t("workspace.coordinator.error.image_already_attached"));
      return;
    }
    if (pendingImages().length >= 8) {
      attachError.set(t("workspace.coordinator.error.too_many_images"));
      return;
    }
    pendingImages.update((current) => [...current, image]);
    attachError.set(null);
    attachPath.set("");
  };
  const removePendingImage = (path: string) => {
    pendingImages.update((current) => current.filter((image) => image.path !== path));
  };
  const chooseImages = () => {
    const initial = state().cwd || state().currentProject.cwd || "";
    Promise.resolve(props.client.chooseImages(initial))
      .then((raw) => {
        if (!attachOpen()) {
          return;
        }
        const result = parseActionResult(raw);
        if (!result.ok) {
          attachError.set(
            result.error ?? t("workspace.coordinator.error.image_picker_failed"),
          );
          return;
        }
        if (result.cancelled || !result.paths) {
          return;
        }
        for (const path of result.paths) {
          addImagePath(path);
          if (attachError() !== null) {
            break;
          }
        }
      })
      .catch((error) => {
        if (attachOpen()) {
          attachError.set(error instanceof Error ? error.message : String(error));
        }
      });
  };
  const send = () => {
    if (waiting()) {
      return;
    }
    const text = draft().trim();
    const images = pendingImages();
    if (!text && images.length === 0) {
      return;
    }
    if (props.client.send(text, images.map((image) => image.path))) {
      actionError.set(null);
      draft.set("");
      pendingImages.set([]);
      followTick.update((tick) => tick + 1);
    }
  };
  const cancelRun = () => {
    if (state().running && !state().cancelling) {
      props.client.cancel();
    }
  };
  const retryRun = () => {
    if (!state().running && state().retryText !== null) {
      if (props.client.retry()) {
        actionError.set(null);
        followTick.update((tick) => tick + 1);
      }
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
    renameError.set(null);
    renaming.set(id);
  };
  const finishRename = () => {
    const id = renaming();
    const title = renameDraft().trim();
    if (!id) {
      return;
    }
    if (!title) {
      renameError.set(t("workspace.coordinator.error.session_title_required"));
      return;
    }
    if (props.client.renameSession(id, title)) {
      renameError.set(null);
      renaming.set(null);
      renameDraft.set("");
      focusComposer(true);
    } else {
      renameError.set(t("workspace.coordinator.error.rename_session_failed"));
    }
  };
  const requestDelete = () => {
    if (state().activeId) {
      deleteError.set(null);
      pendingDelete.set(state().activeId);
    }
  };
  const confirmDelete = () => {
    const id = pendingDelete();
    if (!id) {
      return;
    }
    if (props.client.deleteSession(id)) {
      deleteError.set(null);
      pruneSessionCaches(id);
      pendingDelete.set(null);
      if (state().activeId === id) {
        draft.set("");
      }
      focusComposer(true);
    } else {
      deleteError.set(t("workspace.coordinator.error.delete_session_failed"));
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
      settingsOpen() ||
      paletteOpen() ||
      sessionInfoOpen() ||
      projectOpen() ||
      attachOpen() ||
      undoOpen(),
  );

  const closeModal = () => {
    if (paletteOpen()) {
      paletteOpen.set(false);
      paletteQuery.set("");
      return true;
    }
    if (settingsOpen()) {
      settingsOpen.set(false);
      return true;
    }
    if (undoOpen()) {
      undoOpen.set(false);
      undoPreview.set(null);
      undoError.set(null);
      return true;
    }
    if (attachOpen()) {
      attachOpen.set(false);
      attachError.set(null);
      return true;
    }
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
      renameError.set(null);
      return true;
    }
    if (pendingDelete() !== null) {
      pendingDelete.set(null);
      deleteError.set(null);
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
        "mod+k",
        () => {
          if (guarded()) {
            paletteQuery.set("");
            paletteOpen.set(true);
          }
        },
        { when: "always" },
      ),
    );
    cleanups.push(
      keymap.bind(
        "mod+,",
        () => {
          if (guarded()) {
            openSettings("general");
          }
        },
        { when: "always" },
      ),
    );
    cleanups.push(
      keymap.bind(
        "mod+i",
        () => {
          if (guarded()) {
            openSessionInfo();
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
        if (query().trim().length > 0) {
          query.set("");
          props.client.setQuery("");
          actionError.set(null);
          focusComposer(true);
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
          onInfo={openSessionInfo}
          onRename={startRename}
          onArchive={archiveActive}
          onRestore={restoreActive}
          onDelete={requestDelete}
          onSearchRef={(node) => searchRef.set(node)}
        />
        <View testID="conversation-pane" class="flex min-h-0 min-w-0 flex-1 flex-col">
          <If when={reconnect() !== null}>
            <View
              testID="reconnect-banner"
              class="flex w-full min-w-0 shrink-0 flex-col gap-1 px-3 pt-2"
            >
              <Alert
                tone={
                  reconnect()?.phase === "recovered"
                    ? "success"
                    : reconnect()?.phase === "failed" ||
                        reconnect()?.phase === "cancelled"
                      ? "danger"
                      : "warning"
                }
                title={reconnectTitle()}
                class="w-full"
              >
                <Text
                  testID="reconnect-message"
                  class="w-full font-mono text-[11px] text-foreground"
                >
                  {reconnectMessage()}
                </Text>
              </Alert>
            </View>
          </If>
          <If when={latestPlan() !== null}>
            <View
              testID="plan-strip"
              class="flex w-full min-w-0 shrink-0 flex-col border-b border-border"
            >
              <PlanCard plan={() => latestPlan()!} />
            </View>
          </If>
          <Transcript
            snapshot={state}
            activeId={activeId}
            followTick={followTick}
            actionError={actionError}
            onDismissActionError={() => actionError.set(null)}
            client={props.client}
            outputs={outputs}
            diffs={diffs}
            onRefresh={refresh}
          />
          <If
            when={
              latestCheckpoint() !== null &&
              (latestCheckpoint()?.fileCount ?? 0) > 0
            }
          >
            <View
              testID="checkpoint-strip"
              class="flex w-full min-w-0 shrink-0 flex-col border-t border-border bg-background px-4 py-2"
            >
              <CheckpointActions
                checkpoint={() => {
                  const checkpoint = latestCheckpoint()!;
                  return {
                    id: checkpoint.id,
                    turn: checkpoint.turn,
                    fileCount: checkpoint.fileCount,
                    createdAt: checkpoint.createdAt,
                    files: checkpoint.files.map((file) => ({
                      path: file.path,
                      added: file.added,
                      removed: file.removed,
                    })),
                  };
                }}
                state={checkpointActionState}
                onKeep={keepCheckpoint}
                onDiscard={discardCheckpoint}
                onRevise={reviseCheckpoint}
              />
            </View>
          </If>
          <If when={waiting()}>
            <InteractionGate
              snapshot={state}
              client={props.client}
              onRefresh={refresh}
              onError={(message) => actionError.set(message)}
            />
          </If>
          <ComposerPane
            snapshot={state}
            draft={draft}
            images={() => pendingImages()}
            waiting={waiting}
            onDraft={(value) => draft.set(value)}
            onAttach={openAttachDialog}
            onRemoveImage={removePendingImage}
            onSend={send}
            onCancel={cancelRun}
            onRetry={retryRun}
            onComposerRef={(node) => composerRef.set(node)}
          />
        </View>
      </View>

      <SettingsWindow
        open={settingsOpen}
        onOpenChange={(open) => {
          settingsOpen.set(open);
          if (!open) {
            focusComposer(true);
          }
        }}
        snapshot={settingsSnapshot}
        shortcuts={settingsShortcuts}
        about={settingsAbout}
        page={settingsPage}
        onPageChange={(page) => settingsPage.set(page)}
        onThemeSelect={applySettingsTheme}
        onColorSchemeChange={applySettingsScheme}
        onApprovalPolicyChange={settingsApprovalPolicy}
        onSelectConnection={selectSettingsConnection}
        onModelSelect={selectSettingsModel}
        onDefaultModel={setSettingsDefaultModel}
        onDefaultConnection={setSettingsDefaultConnection}
        onSaveApiKey={saveSettingsApiKey}
        onOAuthSignIn={settingsOAuthSignIn}
        onSignOut={settingsSignOut}
        onAllSessionsChange={settingsAllSessions}
        onArchivedViewChange={settingsArchivedView}
        onArchiveSession={settingsArchiveSession}
        onRestoreSession={settingsRestoreSession}
        onNewChat={() => {
          const cwd = state().currentProject.cwd || state().cwd;
          if (cwd) {
            newChat(cwd);
          }
        }}
        onOpenProject={openProjectDialog}
        onOpenConnections={() => {
          settingsOpen.set(false);
          openModelDialog();
        }}
      />

      <Dialog
        open={paletteOpen()}
        onOpenChange={(event) => {
          paletteOpen.set(event.open);
          if (!event.open) {
            paletteQuery.set("");
          }
        }}
      >
        <DialogContent showCloseButton={false} class="max-w-[560px]">
          <DialogHeader>
            <DialogTitle text={t("workspace.coordinator.palette.title")} />
            <DialogDescription text={t("workspace.coordinator.palette.description")} />
          </DialogHeader>
          <DialogBody
            testID="command-palette"
            size="md"
            gutter={false}
            accessibilityLabel={t("workspace.coordinator.palette.title")}
          >
            <Command
              items={paletteItems()}
              query={paletteQuery()}
              onQueryChange={(event) => paletteQuery.set(event.query)}
              onSelect={(event) => runPaletteCommand(event.id)}
              onCancel={() => {
                paletteOpen.set(false);
                paletteQuery.set("");
              }}
              placeholder={t("workspace.coordinator.palette.placeholder")}
              empty={t("workspace.coordinator.palette.empty")}
              autoFocus
              accessibilityLabel={t("workspace.coordinator.palette.title")}
            />
          </DialogBody>
          <DialogFooter>
            <Text class="font-mono text-[11px] text-muted-foreground">
              {t("workspace.coordinator.palette.hint")}
            </Text>
            <View class="flex-1" />
            <Button
              label={t("workspace.coordinator.palette.close")}
              variant="ghost"
              size="sm"
              accessibilityLabel={t("workspace.coordinator.palette.close_accessibility")}
              onPress={() => {
                paletteOpen.set(false);
                paletteQuery.set("");
              }}
            />
          </DialogFooter>
        </DialogContent>
      </Dialog>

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
        onRefresh={refresh}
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

      <AttachDialog
        open={attachOpen}
        onOpenChange={(open) => {
          attachOpen.set(open);
          if (!open) {
            attachError.set(null);
            focusComposer(true);
          }
        }}
        path={attachPath}
        onPath={(value) => {
          attachPath.set(value);
          attachError.set(null);
        }}
        error={attachError}
        images={() => pendingImages()}
        onAdd={addImagePath}
        onChoose={chooseImages}
      />

      <UndoPreviewDialog
        open={undoOpen}
        preview={undoPreview}
        error={undoError}
        confirming={undoConfirming}
        onOpenChange={(open) => {
          undoOpen.set(open);
          if (!open) {
            undoPreview.set(null);
            undoError.set(null);
            undoConfirming.set(false);
            focusComposer(true);
          }
        }}
        onConfirm={() => confirmUndo()}
      />

      <Dialog
        open={renaming() !== null}
        onOpenChange={({ open }) => {
          if (!open) {
            renaming.set(null);
            renameDraft.set("");
            renameError.set(null);
            focusComposer(true);
          }
        }}
      >
        <DialogContent showCloseButton={false}>
          <DialogHeader>
            <DialogTitle text={t("workspace.coordinator.rename.title")} />
          </DialogHeader>
          <DialogBody
            testID="rename-panel"
            size="sm"
            gutter={false}
            accessibilityLabel={t("workspace.coordinator.rename.session_title")}
          >
            <Input
              testID="rename-input"
              value={renameDraft()}
              placeholder={t("workspace.coordinator.rename.session_title")}
              accessibilityLabel={t("workspace.coordinator.rename.session_title")}
              autoFocus
              autoCorrect={false}
              submitBehavior="submit"
              class="w-full"
              onChange={(event) => renameDraft.set(event.value)}
              onSubmit={() => finishRename()}
            />
            <If when={renameError() !== null}>
              <Alert title={t("workspace.coordinator.rename.failed_title")} tone="danger" class="w-full">
                <Text testID="rename-error" class="w-full font-mono text-[11px] text-foreground">
                  {renameError() ?? ""}
                </Text>
              </Alert>
            </If>
          </DialogBody>
          <DialogFooter>
            <Button
              label={t("workspace.coordinator.action.cancel")}
              variant="ghost"
              size="sm"
              accessibilityLabel={t("workspace.coordinator.rename.cancel_accessibility")}
              onPress={() => {
                renaming.set(null);
                renameDraft.set("");
                renameError.set(null);
                focusComposer(true);
              }}
            />
            <Button
              label={t("workspace.coordinator.action.save")}
              size="sm"
              accessibilityLabel={t("workspace.coordinator.rename.save_accessibility")}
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
            deleteError.set(null);
            focusComposer(true);
          }
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle text={t("workspace.coordinator.delete.title")} />
            <AlertDialogDescription
              text={t("workspace.coordinator.delete.description", {
                title: pendingDeleteTitle(),
              })}
            />
          </AlertDialogHeader>
          <DialogBody
            testID="delete-panel"
            size="sm"
            gutter={false}
            accessibilityLabel={t("workspace.coordinator.delete.dialog_accessibility")}
          >
            <Text class="w-full font-mono text-[11px] text-muted-foreground">
              {t("workspace.coordinator.delete.hint")}
            </Text>
            <If when={deleteError() !== null}>
              <Alert title={t("workspace.coordinator.delete.failed_title")} tone="danger" class="w-full">
                <Text testID="delete-error" class="w-full font-mono text-[11px] text-foreground">
                  {deleteError() ?? ""}
                </Text>
              </Alert>
            </If>
          </DialogBody>
          <AlertDialogFooter>
            <AlertDialogCancel
              label={t("workspace.coordinator.action.cancel")}
              accessibilityLabel={t("workspace.coordinator.delete.cancel_accessibility")}
              onPress={() => {
                pendingDelete.set(null);
                deleteError.set(null);
                focusComposer(true);
              }}
            />
            <Button
              label={t("workspace.coordinator.action.delete")}
              variant="destructive"
              accessibilityLabel={t("workspace.coordinator.delete.confirm_button_accessibility")}
              onPress={confirmDelete}
            />
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </View>
  );
}

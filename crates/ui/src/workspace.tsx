import {
  cleanup,
  Clipboard,
  effect,
  keymap,
  LayoutAnimation,
  lifecycle,
  Notifications,
  platform,
  reduceMotion,
  setColorScheme,
  setFontScale,
  signal,
  Storage,
  untracked,
  View,
  windowSize,
} from "nsh";
import { t } from "nsh/i18n";
import { Window } from "nsh/desktop";
import { ResizablePanel } from "nsh/base";
import { showToast } from "nsh-glyph";
import { WorkspaceResizableGroup } from "./resizable-group";
import type {
  AppModel,
  AppearancePrefs,
  AttachmentDraft,
  ComposerPanelRequest,
  ConfirmRequest,
  DrawerKind,
  FilePreviewTarget,
  ImageLightboxItem,
  LightboxState,
  PromptRequest,
  QueuedMessage,
  RewindRequest,
  RewindState,
  SettingsPageId,
  TerminalCommandRequest,
} from "./app-model";
import { ComposerDock } from "./composer";
import {
  discardStagedAttachment,
  isStagedAttachmentPath,
  normalizeAttachmentPath,
  stageAttachmentBytes,
} from "./attachment-staging";
import { GlobalDialogs, GlobalHelp, ImageLightbox } from "./dialogs";
import { SideDrawer } from "./drawer";
import { exportSessionFile, FindBar, MainHeader } from "./header";
import { QuickSwitcher } from "./palette";
import { localizeHostMessage } from "./host-messages";
import {
  applyServerLanguagePreference,
  onLanguagePreferenceChange,
  setUiDensity,
} from "./i18n";
import {
  allModelFavorites,
  applyServerModelFavorites,
  onModelFavoritesChange,
} from "./model-favorites";
import { SettingsDialog } from "./settings";
import { SidebarView } from "./sidebar";
import {
  DEFAULT_SHORTCUTS,
  SESSION_PREFS_KEY,
  SHORTCUTS_KEY,
  effectiveShortcuts,
} from "./shortcuts";
import { TerminalDock } from "./terminal";
import {
  clampRenderScale,
  migrateLegacyFont,
  normalizeFontFamilyValue,
} from "./appearance";
import { applyRenderScale } from "./render-scale";
import { DEFAULT_THEME_ID, normalizeThemeId, selectThemeWithFont } from "./theme";
import { Toasts } from "./toasts";
import { TranscriptView } from "./transcript";
import type {
  AttachmentInspectRow,
  ContextView,
  EventRow,
  RewindPreviewRow,
  SettingsInfoRow,
  Snapshot,
  SuggestionRow,
  ToolDiffView,
  ToolOutputView,
  WorkbenchClient,
} from "./workspace-types";
import { isRunningSession } from "./seen";
import {
  openNotificationSession,
  parseActionResult,
  parseJson,
  parseSnapshot,
} from "./workspace-state";

export type * from "./workspace-types";
export { parseActionResult, parseSnapshot } from "./workspace-state";

selectThemeWithFont(DEFAULT_THEME_ID, "");

const APPEARANCE_KEY = "dotcode.appearance";
const NEXT_QUESTION_KEY = "dotcode.next_question";
const NOTIFY_KEY = "dotcode.notify";
const DRAFT_LIMIT = 40;
const SIDEBAR_WIDTH_KEY = "dotcode.sidebar.width";
const DRAWER_WIDTH_KEY = "dotcode.drawer.width";
const SIDEBAR_DEFAULT = 264;
const SIDEBAR_MIN = 200;
const SIDEBAR_MAX = 420;
const DRAWER_DEFAULT_DESKTOP = 420;
const DRAWER_DEFAULT_TERMINAL = 320;
const DRAWER_MIN_DESKTOP = 300;
const DRAWER_MAX_DESKTOP = 720;
const DRAWER_MIN_TERMINAL = 240;
const DRAWER_MAX_TERMINAL = 520;

function clampPanelWidth(value: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, Math.round(value)));
}

const DEFAULT_APPEARANCE: AppearancePrefs = {
  themeId: DEFAULT_THEME_ID,
  scheme: "system",
  size: 14,
  density: "comfortable",
  fontFamily: "",
  renderScale: 1,
};

interface SessionPrefs {
  progressUpdates?: boolean | null;
  nextQuestion?: boolean | null;
}

function attachmentImagePaths(attachments: AttachmentDraft[]): string[] {
  return attachments
    .filter((attachment) => attachment.kind === "image")
    .map((attachment) => attachment.path);
}

function composeOutgoing(text: string, attachments: AttachmentDraft[]): string {
  let body = text;
  for (const attachment of attachments) {
    if (attachment.kind === "text" && attachment.text !== null && attachment.text !== undefined) {
      const content = attachment.text.endsWith("\n") ? attachment.text : `${attachment.text}\n`;
      body += `\n\n\`\`\`${attachment.name}\n${content}\`\`\``;
    } else if (attachment.kind === "file") {
      body += `\n\n${attachment.path}`;
    }
  }
  return body.trim();
}

function draftKeyFor(activeId: string | null, cwd: string): string {
  return activeId ?? `new:${cwd}`;
}

interface StoredAttachment {
  key?: string;
  kind?: string;
  name?: string;
  path?: string;
  mime?: string;
  size?: number;
  bytes?: number;
  originalBytes?: number;
  resized?: boolean;
  text?: string | null;
  truncated?: boolean;
}

interface StoredDraft {
  seq?: number;
  text?: string;
  attachments?: StoredAttachment[];
}

interface ServerPush {
  type?: string;
  revision?: number;
  snapshot?: unknown;
  settings?: SettingsInfoRow;
  preferences?: Record<string, string | null>;
  drafts?: Record<string, StoredDraft>;
}

function parseAppearance(raw: string): AppearancePrefs | null {
  const parsed = parseJson<Record<string, unknown> | null>(raw, null);
  if (!parsed || typeof parsed.themeId !== "string") {
    return null;
  }
  const fontFamily =
    typeof parsed.fontFamily === "string"
      ? normalizeFontFamilyValue(parsed.fontFamily)
      : migrateLegacyFont(parsed.font);
  return {
    themeId: normalizeThemeId(parsed.themeId),
    scheme:
      parsed.scheme === "light" || parsed.scheme === "dark" ? parsed.scheme : "system",
    size:
      typeof parsed.size === "number" && parsed.size >= 12 && parsed.size <= 22
        ? parsed.size
        : 14,
    density: parsed.density === "compact" ? "compact" : "comfortable",
    fontFamily,
    renderScale: clampRenderScale(parsed.renderScale),
  };
}

function modelReady(snapshot: Snapshot): boolean {
  if (snapshot.model === "NO MODEL") {
    return false;
  }
  return snapshot.profiles.some((profile) => profile.credentialReady) || snapshot.model !== "";
}

const FAILED_TURN_STATUSES = ["error", "failed", "interrupted", "cancelled", "stopped"];

function failedTurn(status: string | null | undefined): boolean {
  return FAILED_TURN_STATUSES.includes((status ?? "").trim());
}

function activeShellRunning(snapshot: Snapshot): boolean {
  return snapshot.shellRunning?.sessionId === snapshot.activeId;
}

function allSnapshotSessions(snapshot: Snapshot): Snapshot["sessions"] {
  const seen = new Set<string>();
  const rows: Snapshot["sessions"] = [];
  const add = (session: Snapshot["sessions"][number]) => {
    if (!seen.has(session.id)) {
      seen.add(session.id);
      rows.push(session);
    }
  };
  for (const project of snapshot.projects) {
    for (const session of project.sessions) {
      add(session);
    }
  }
  for (const session of snapshot.conversations) {
    add(session);
  }
  for (const session of snapshot.sessions) {
    add(session);
  }
  for (const session of snapshot.attentionSessions ?? []) {
    add(session);
  }
  return rows;
}

function appIsForeground(): boolean {
  if (lifecycle() !== "active") {
    return false;
  }
  try {
    const state = Window.get("main")?.state();
    if (state && !state.focused) {
      return false;
    }
  } catch {
    // Window access is unavailable in web and terminal builds.
  }
  return true;
}

export function WorkspaceView(props: { client: WorkbenchClient }) {
  let initial = parseSnapshot(props.client.refresh());
  if (!initial.allSessions) {
    props.client.setAllSessions(true);
    initial = parseSnapshot(props.client.refresh());
  }

  const state = signal<Snapshot>(initial);
  const activeId = signal<string | null>(initial.activeId);

  const sidebarHidden = signal(false);
  const sidebarWidth = signal(SIDEBAR_DEFAULT);
  const drawerWidth = signal(
    platform.idiom === "terminal" ? DRAWER_DEFAULT_TERMINAL : DRAWER_DEFAULT_DESKTOP,
  );
  const sidebarLiveWidth = signal(sidebarWidth());
  const drawerLiveWidth = signal(drawerWidth());
  const sidebarFilterOpen = signal(false);
  const sidebarFilter = signal("");
  const drawer = signal<DrawerKind | null>(null);
  const filePreview = signal<FilePreviewTarget | null>(null);
  const fileTabs = signal<FilePreviewTarget[]>([]);
  const settingsOpen = signal(false);
  const settingsPage = signal<SettingsPageId>("general");
  const paletteOpen = signal(false);
  const findOpen = signal(false);
  const findQuery = signal("");
  const findIndex = signal(0);
  const terminalOpen = signal(false);
  const terminalCommand = signal<TerminalCommandRequest | null>(null);
  const composerPanel = signal<ComposerPanelRequest | null>(null);
  const notice = signal<string | null>(null);
  const confirmRequest = signal<ConfirmRequest | null>(null);
  const promptRequest = signal<PromptRequest | null>(null);
  const rewindState = signal<RewindState | null>(null);
  const appearance = signal<AppearancePrefs>(DEFAULT_APPEARANCE);
  const shortcuts = signal<Record<string, string>>({});
  const settingsInfo = signal<SettingsInfoRow | null>(null);
  const lightbox = signal<LightboxState | null>(null);
  const helpOpen = signal(false);
  const notifyEnabled = signal(false);
  const shortcutRecording = signal(false);
  const nextQuestionDefaults = signal(false);
  const sessionPrefs = signal<Record<string, SessionPrefs>>({});

  const draft = signal("");
  const attachments = signal<AttachmentDraft[]>([]);
  const queued = signal<QueuedMessage[]>([]);
  const composerFocus = signal(0);

  const outputs = signal<Record<string, ToolOutputView>>({});
  const diffs = signal<Record<string, ToolDiffView>>({});
  const contextViews = signal<Record<string, ContextView>>({});

  const draftStore = new Map<string, string>();
  const attachmentStore = new Map<string, AttachmentDraft[]>();
  const ownedTempKinds = new Map<string, AttachmentDraft["kind"]>();
  let attachmentSeq = 0;
  let queueSeq = 0;
  let terminalSeq = 0;
  let composerPanelSeq = 0;

  const attachmentDraftKey = () =>
    draftKeyFor(state().activeId, state().cwd);

  const storedDraftSeqs = new Map<string, number>();
  const draftSendSeq = new Map<string, number>();
  const savedDraftSnapshots = new Map<string, string>();
  const draftSaveTimers = new Map<string, ReturnType<typeof setTimeout>>();

  const storedAttachmentRefs = (list: AttachmentDraft[]) =>
    list.map((attachment) => ({
      key: attachment.key,
      kind: attachment.kind,
      name: attachment.name,
      path: attachment.path,
      mime: attachment.mime,
      size: attachment.size,
      bytes: attachment.bytes,
      originalBytes: attachment.originalBytes,
      resized: attachment.resized,
      text: attachment.text ?? null,
      truncated: attachment.truncated,
    }));

  const draftSnapshotKey = (text: string, list: AttachmentDraft[]) =>
    JSON.stringify({ text, attachments: storedAttachmentRefs(list) });

  const hydrateStoredAttachments = (stored: StoredAttachment[]): AttachmentDraft[] => {
    const result: AttachmentDraft[] = [];
    for (const item of stored) {
      const kind = item.kind;
      const path = typeof item.path === "string" ? item.path : "";
      if (kind === "image") {
        if (!path) {
          continue;
        }
        const inspected = parseActionResult(props.client.inspectImage(path));
        if (!inspected.ok || !inspected.image) {
          continue;
        }
        const image = inspected.image;
        if (path.includes("/attachments/")) {
          ownedTempKinds.set(normalizeAttachmentPath(path), "image");
        }
        result.push({
          key: typeof item.key === "string" && item.key ? item.key : `image:${path}:${++attachmentSeq}`,
          kind: "image",
          name: item.name ?? image.name,
          path: image.path || path,
          mime: image.mime || item.mime || "image/png",
          size: image.bytes ?? item.size ?? 0,
          bytes: image.bytes,
          originalBytes: image.originalBytes,
          resized: image.resized,
          image,
        });
        continue;
      }
      if (kind === "text") {
        let text = typeof item.text === "string" ? item.text : null;
        let truncated = item.truncated === true;
        let mime = item.mime ?? "text/plain";
        let size = item.size ?? text?.length ?? 0;
        if (text === null) {
          const inspected = parseJson<{
            ok?: boolean;
            attachment?: {
              name?: string;
              path?: string;
              mime?: string;
              kind?: string;
              size?: number;
              text?: string | null;
              truncated?: boolean;
            };
          } | null>(props.client.inspectAttachment?.(path) ?? "", null);
          const attachment = inspected?.ok ? inspected.attachment : null;
          if (!attachment || typeof attachment.text !== "string") {
            continue;
          }
          text = attachment.text;
          truncated = attachment.truncated === true;
          mime = attachment.mime ?? mime;
          size = attachment.size ?? size;
        }
        if (!path && text === null) {
          continue;
        }
        result.push({
          key: typeof item.key === "string" && item.key ? item.key : `text:${path}:${++attachmentSeq}`,
          kind: "text",
          name: item.name ?? path.split("/").pop() ?? "file",
          path,
          mime,
          size,
          text,
          truncated,
        });
        continue;
      }
      if (kind === "file" && path) {
        result.push({
          key: typeof item.key === "string" && item.key ? item.key : `file:${path}:${++attachmentSeq}`,
          kind: "file",
          name: item.name ?? path.split("/").pop() ?? "file",
          path,
          mime: item.mime ?? "",
          size: item.size ?? 0,
          truncated: item.truncated,
        });
      }
    }
    return result;
  };

  const initialDrafts = (() => {
    try {
      const raw = props.client.getDrafts?.();
      if (!raw) {
        return null;
      }
      return parseJson<Record<string, StoredDraft> | null>(raw, null);
    } catch {
      return null;
    }
  })();
  if (initialDrafts && typeof initialDrafts === "object") {
    for (const [key, entry] of Object.entries(initialDrafts)) {
      if (!entry || typeof entry.text !== "string") {
        continue;
      }
      const seq = typeof entry.seq === "number" ? entry.seq : 0;
      const hydrated = hydrateStoredAttachments(
        Array.isArray(entry.attachments) ? entry.attachments : [],
      );
      storedDraftSeqs.set(key, seq);
      draftSendSeq.set(key, seq);
      draftStore.set(key, entry.text);
      attachmentStore.set(key, hydrated);
      savedDraftSnapshots.set(key, draftSnapshotKey(entry.text, hydrated));
    }
    const initialKey = draftKeyFor(initial.activeId, initial.cwd);
    if (draftStore.has(initialKey)) {
      draft.set(draftStore.get(initialKey) ?? "");
      attachments.set(attachmentStore.get(initialKey) ?? []);
    }
  }

  const pushPreference = (key: string, value: string | null): void => {
    try {
      const raw = props.client.setUiPreference?.(key, value);
      if (raw) {
        const result = parseJson<{ ok?: boolean; error?: string }>(raw, { ok: true });
        if (result.ok === false && result.error) {
          notice.set(localizeHostMessage(result.error));
        }
      }
    } catch (error) {
      notice.set(
        localizeHostMessage(error instanceof Error ? error.message : String(error)),
      );
    }
  };

  const rememberTempPath = (path: string, kind: AttachmentDraft["kind"]) => {
    if (!path || !isStagedAttachmentPath(path)) {
      return;
    }
    ownedTempKinds.set(normalizeAttachmentPath(path), kind);
  };

  const syncAttachmentStore = () => {
    attachmentStore.set(attachmentDraftKey(), attachments());
  };

  const attachmentsInUse = () => {
    const paths = new Set<string>();
    const addList = (list: AttachmentDraft[]) => {
      for (const item of list) {
        paths.add(normalizeAttachmentPath(item.path));
        if (item.image?.path) {
          paths.add(normalizeAttachmentPath(item.image.path));
        }
      }
    };
    addList(attachments());
    for (const list of attachmentStore.values()) {
      addList(list);
    }
    for (const entry of queued()) {
      addList(entry.attachments);
    }
    return paths;
  };

  const pruneOwnedTempFiles = (keepFiles: boolean) => {
    if (ownedTempKinds.size === 0) {
      return;
    }
    const inUse = attachmentsInUse();
    for (const [path, kind] of [...ownedTempKinds]) {
      if (keepFiles && kind === "file") {
        continue;
      }
      if (inUse.has(path)) {
        continue;
      }
      ownedTempKinds.delete(path);
      discardStagedAttachment(props.client, path);
    }
  };

  const saveDraftNow = (key: string, text: string, list: AttachmentDraft[]): boolean => {
    if (!key || !props.client.setDraft) {
      return false;
    }
    const snap = draftSnapshotKey(text, list);
    if (savedDraftSnapshots.get(key) === snap) {
      return true;
    }
    if (text.length === 0 && list.length === 0 && !savedDraftSnapshots.has(key)) {
      return false;
    }
    const next =
      Math.max(draftSendSeq.get(key) ?? 0, storedDraftSeqs.get(key) ?? 0) + 1;
    draftSendSeq.set(key, next);
    let raw = "";
    try {
      raw = props.client.setDraft(key, text, JSON.stringify(storedAttachmentRefs(list)), next);
    } catch (error) {
      notice.set(
        localizeHostMessage(
          error instanceof Error ? error.message : String(error),
          t("workspace.drafts.save_failed"),
        ),
      );
      return false;
    }
    const result = parseJson<{
      ok?: boolean;
      stale?: boolean;
      error?: string;
      seq?: number;
    }>(raw, { ok: false, error: t("workspace.drafts.save_failed") });
    if (!result.ok) {
      notice.set(
        localizeHostMessage(result.error ?? t("workspace.drafts.save_failed")),
      );
      return false;
    }
    if (result.stale) {
      return false;
    }
    savedDraftSnapshots.set(key, snap);
    storedDraftSeqs.set(key, Math.max(storedDraftSeqs.get(key) ?? 0, result.seq ?? next));
    return true;
  };

  const flushDraftSave = (key: string, text?: string, list?: AttachmentDraft[]) => {
    const timer = draftSaveTimers.get(key);
    if (timer !== undefined) {
      clearTimeout(timer);
      draftSaveTimers.delete(key);
    }
    if (text === undefined || list === undefined) {
      if (key !== attachmentDraftKey()) {
        return;
      }
      saveDraftNow(key, draft(), attachments());
      return;
    }
    saveDraftNow(key, text, list);
  };

  const applyRemoteDrafts = (drafts?: Record<string, StoredDraft>) => {
    if (!drafts || typeof drafts !== "object") {
      return;
    }
    let activeText: string | null = null;
    let activeAttachments: AttachmentDraft[] | null = null;
    const activeKey = attachmentDraftKey();
    for (const [key, entry] of Object.entries(drafts)) {
      if (!entry || typeof entry.text !== "string") {
        continue;
      }
      const seq = typeof entry.seq === "number" ? entry.seq : 0;
      if (seq <= (storedDraftSeqs.get(key) ?? 0)) {
        continue;
      }
      const hydrated = hydrateStoredAttachments(
        Array.isArray(entry.attachments) ? entry.attachments : [],
      );
      const incomingSnap = draftSnapshotKey(entry.text, hydrated);
      if (key === activeKey) {
        const currentLocal = draftSnapshotKey(draft(), attachments());
        const baseline =
          savedDraftSnapshots.get(key) ?? draftSnapshotKey("", []);
        if (currentLocal !== baseline && currentLocal !== incomingSnap) {
          continue;
        }
      }
      storedDraftSeqs.set(key, seq);
      savedDraftSnapshots.set(key, incomingSnap);
      draftStore.set(key, entry.text);
      attachmentStore.set(key, hydrated);
      if (key === activeKey) {
        activeText = entry.text;
        activeAttachments = hydrated;
      }
    }
    if (activeText !== null) {
      draft.set(activeText);
      attachments.set(activeAttachments ?? []);
      syncAttachmentStore();
    }
  };

  const applyAppearance = (prefs: AppearancePrefs) => {
    const next: AppearancePrefs = {
      ...prefs,
      themeId: normalizeThemeId(prefs.themeId),
      fontFamily: normalizeFontFamilyValue(prefs.fontFamily),
      renderScale: clampRenderScale(prefs.renderScale),
    };
    selectThemeWithFont(next.themeId, next.fontFamily);
    setColorScheme(next.scheme);
    const scale = Math.max(0.75, Math.min(1.5, next.size / 14));
    setFontScale(scale);
    setUiDensity(next.density);
    applyRenderScale(next.renderScale);
    appearance.set(next);
    return next;
  };

  const drawerMinWidth = () =>
    platform.idiom === "terminal" ? DRAWER_MIN_TERMINAL : DRAWER_MIN_DESKTOP;
  const drawerMaxWidth = () =>
    platform.idiom === "terminal" ? DRAWER_MAX_TERMINAL : DRAWER_MAX_DESKTOP;

  const sidebarMaxEffective = () =>
    Math.max(
      SIDEBAR_MIN,
      Math.min(SIDEBAR_MAX, windowSize().width - dividerWidth() - 280),
    );

  const drawerMaxEffective = () =>
    Math.max(
      drawerMinWidth(),
      Math.min(
        drawerMaxWidth(),
        windowSize().width -
          (showSidebar() ? sidebarWidth() : 0) -
          dividerWidth() * 2 -
          280,
      ),
    );

  const setSidebarWidth = (size: number) => {
    const next = clampPanelWidth(size, SIDEBAR_MIN, SIDEBAR_MAX);
    sidebarWidth.set(next);
    sidebarLiveWidth.set(next);
    Promise.resolve(Storage.setItem(SIDEBAR_WIDTH_KEY, String(next))).catch(() => {});
    pushPreference("sidebarWidth", String(next));
  };

  const setDrawerWidth = (size: number) => {
    const next = clampPanelWidth(size, drawerMinWidth(), drawerMaxWidth());
    drawerWidth.set(next);
    drawerLiveWidth.set(next);
    Promise.resolve(Storage.setItem(DRAWER_WIDTH_KEY, String(next))).catch(() => {});
    pushPreference("drawerWidth", String(next));
  };
  let appearanceFromServer = false;
  let shortcutsFromServer = false;
  let lastEditorPushed: string | null = null;
  let lastEditorStored: string | null = null;
  const seenPreferenceValues = new Map<string, string>();
  const markPreferenceChanged = (key: string, value: string): boolean => {
    if (seenPreferenceValues.get(key) === value) {
      return false;
    }
    seenPreferenceValues.set(key, value);
    return true;
  };

  Promise.resolve(Storage.getItem(APPEARANCE_KEY))
    .then((raw) => {
      if (!raw || appearanceFromServer) {
        return;
      }
      const parsed = parseAppearance(raw);
      if (parsed) {
        applyAppearance(parsed);
      }
    })
    .catch(() => {});

  Promise.resolve(Storage.getItem(SIDEBAR_WIDTH_KEY))
    .then((raw) => {
      if (!raw) {
        return;
      }
      const value = Number(raw);
      if (Number.isFinite(value) && value > 0) {
        sidebarWidth.set(clampPanelWidth(value, SIDEBAR_MIN, SIDEBAR_MAX));
      }
    })
    .catch(() => {});

  Promise.resolve(Storage.getItem(DRAWER_WIDTH_KEY))
    .then((raw) => {
      if (!raw) {
        return;
      }
      const value = Number(raw);
      if (Number.isFinite(value) && value > 0) {
        drawerWidth.set(clampPanelWidth(value, drawerMinWidth(), drawerMaxWidth()));
      }
    })
    .catch(() => {});

  Promise.resolve(Storage.getItem(SHORTCUTS_KEY))
    .then((raw) => {
      if (!raw || shortcutsFromServer) return;
      const parsed = parseJson<Record<string, string> | null>(raw, null);
      if (parsed && typeof parsed === "object") {
        shortcuts.set(parsed);
      }
    })
    .catch(() => {});

  Promise.resolve(Storage.getItem(NEXT_QUESTION_KEY))
    .then((raw) => {
      if (raw === "true" || raw === "false") {
        nextQuestionDefaults.set(raw === "true");
      }
    })
    .catch(() => {});

  Promise.resolve(Storage.getItem(NOTIFY_KEY))
    .then((raw) => {
      if (raw === "true") {
        notifyEnabled.set(true);
      }
    })
    .catch(() => {});

  Promise.resolve(Storage.getItem(SESSION_PREFS_KEY))
    .then((raw) => {
      if (!raw) return;
      const parsed = parseJson<Record<string, SessionPrefs> | null>(raw, null);
      if (parsed && typeof parsed === "object") {
        sessionPrefs.set(parsed);
      }
    })
    .catch(() => {});

  const persistSessionPrefs = (next: Record<string, SessionPrefs>) => {
    sessionPrefs.set(next);
    Promise.resolve(Storage.setItem(SESSION_PREFS_KEY, JSON.stringify(next))).catch(() => {});
    pushPreference("sessionPrefs", JSON.stringify(next));
  };

  const setAppearance = (prefs: AppearancePrefs) => {
    const next = applyAppearance(prefs);
    const raw = JSON.stringify(next);
    Promise.resolve(Storage.setItem(APPEARANCE_KEY, raw)).catch(() => {});
    props.client.setUiPreference?.("appearance", raw);
  };

  const focusComposer = () => {
    composerFocus.update((value) => value + 1);
  };

  let lastSettingsOpen = false;
  effect(() => {
    const open = settingsOpen();
    if (lastSettingsOpen && !open) {
      setTimeout(() => focusComposer(), 0);
      void Promise.resolve(Storage.getItem("dotcode.editor"))
        .then((raw) => {
          if (typeof raw === "string" && raw.length > 0 && raw !== lastEditorPushed) {
            lastEditorPushed = raw;
            lastEditorStored = raw;
            pushPreference("editor", raw);
          }
        })
        .catch(() => {});
    }
    lastSettingsOpen = open;
  });

  const toast = (
    message: string,
    action?: { label: string; run: () => void },
    tone?: "default" | "danger",
  ) => {
    showToast(message, null, tone ?? "default", action ? 8000 : 4200, action?.label ?? null, action?.run ?? null);
  };

  const confirm = (request: ConfirmRequest) => {
    confirmRequest.set(request);
  };

  const prompt = (request: PromptRequest) => {
    promptRequest.set(request);
  };

  const setNotice = (text: string | null) => {
    notice.set(text);
  };

  const shortcut = (id: string) => effectiveShortcuts(shortcuts())[id] ?? "";

  const setShortcut = (id: string, combo: string | null) => {
    const next = { ...shortcuts() };
    if (combo === null || combo === DEFAULT_SHORTCUTS[id]) {
      delete next[id];
    } else {
      next[id] = combo;
    }
    shortcuts.set(next);
    const raw = JSON.stringify(next);
    Promise.resolve(Storage.setItem(SHORTCUTS_KEY, raw)).catch(() => {});
    props.client.setUiPreference?.("shortcuts", raw);
  };

  const resetShortcuts = () => {
    shortcuts.set({});
    Promise.resolve(Storage.setItem(SHORTCUTS_KEY, "{}")).catch(() => {});
    props.client.setUiPreference?.("shortcuts", "{}");
  };

  const refreshSettings = () => {
    if (!props.client.getSettings) {
      return;
    }
    const parsed = parseJson<SettingsInfoRow | null>(props.client.getSettings(), null);
    if (parsed?.ok) {
      settingsInfo.set(parsed);
    }
  };
  refreshSettings();

  const nextQuestion = () => {
    const sid = activeId();
    if (sid && sessionPrefs()[sid]?.nextQuestion !== null && sessionPrefs()[sid]?.nextQuestion !== undefined) {
      return sessionPrefs()[sid]!.nextQuestion === true;
    }
    return nextQuestionDefaults();
  };

  const setNextQuestion = (enabled: boolean, scope: "defaults" | "current") => {
    if (scope === "current" && activeId()) {
      const sid = activeId()!;
      const next = {
        ...sessionPrefs(),
        [sid]: { ...sessionPrefs()[sid], nextQuestion: enabled },
      };
      persistSessionPrefs(next);
      nextQuestionDefaults.set(enabled);
      Promise.resolve(Storage.setItem(NEXT_QUESTION_KEY, enabled ? "true" : "false")).catch(() => {});
      pushPreference("nextQuestion", enabled ? "true" : "false");
    } else {
      nextQuestionDefaults.set(enabled);
      Promise.resolve(Storage.setItem(NEXT_QUESTION_KEY, enabled ? "true" : "false")).catch(() => {});
      pushPreference("nextQuestion", enabled ? "true" : "false");
    }
    toast(
      enabled
        ? t("workspace.next_question.saved")
        : t("workspace.next_question.off"),
    );
  };

  const progressUpdates = () => {
    const sid = activeId();
    if (sid && sessionPrefs()[sid]?.progressUpdates !== null && sessionPrefs()[sid]?.progressUpdates !== undefined) {
      return sessionPrefs()[sid]!.progressUpdates === true;
    }
    return settingsInfo()?.progressUpdates ?? true;
  };

  const applyProgressUpdate = (enabled: boolean) => {
    if (!props.client.setProgressUpdates) {
      return false;
    }
    const parsed = parseActionResult(props.client.setProgressUpdates(enabled));
    if (!parsed.ok) {
      toast(
        parsed.error ?? t("workspace.progress_updates.save_failed"),
        undefined,
        "danger",
      );
      return false;
    }
    refreshSettings();
    return true;
  };

  const setProgressUpdatesScoped = (enabled: boolean, scope: "defaults" | "current") => {
    if (!applyProgressUpdate(enabled)) {
      return;
    }
    if (scope === "current" && activeId()) {
      const sid = activeId()!;
      props.client.setSessionProgressUpdates?.(sid, enabled);
      const next = {
        ...sessionPrefs(),
        [sid]: { ...sessionPrefs()[sid], progressUpdates: enabled },
      };
      persistSessionPrefs(next);
      toast(t("workspace.progress_updates.saved_scoped"));
    } else {
      toast(t("workspace.progress_updates.saved"));
    }
  };

  const setNotify = async (enabled: boolean): Promise<boolean> => {
    if (!enabled) {
      notifyEnabled.set(false);
      Promise.resolve(Storage.setItem(NOTIFY_KEY, "false")).catch(() => {});
      pushPreference("notify", "false");
      return true;
    }
    try {
      let permission = await Notifications.permission();
      if (permission === "default") {
        permission = await Notifications.requestPermission();
      }
      if (permission !== "granted") {
        toast(
          permission === "unavailable"
            ? t("workspace.notifications.unavailable_build")
            : t("workspace.notifications.blocked"),
          undefined,
          "danger",
        );
        return false;
      }
      notifyEnabled.set(true);
      Promise.resolve(Storage.setItem(NOTIFY_KEY, "true")).catch(() => {});
      pushPreference("notify", "true");
      return true;
    } catch (error) {
      toast(
        error instanceof Error
          ? error.message
          : t("workspace.notifications.unavailable"),
        undefined,
        "danger",
      );
      return false;
    }
  };

  const openLightbox = (items: ImageLightboxItem[], index: number) => {
    if (items.length === 0) {
      return;
    }
    const safeIndex = Math.max(0, Math.min(items.length - 1, index));
    lightbox.set({ items, index: safeIndex, zoom: 1, fit: true });
  };

  const closeLightbox = () => {
    lightbox.set(null);
  };

  const updateLightbox = (patch: Partial<LightboxState>) => {
    const current = lightbox();
    if (!current) return;
    lightbox.set({ ...current, ...patch });
  };

  const openHelp = () => {
    helpOpen.set(true);
  };

  const closeHelp = () => {
    helpOpen.set(false);
  };

  const pruneSessionCaches = (id: string) => {
    const prefix = `${id}:`;
    outputs.update((current) => {
      const next: Record<string, ToolOutputView> = {};
      for (const [key, value] of Object.entries(current)) {
        if (!key.startsWith(prefix)) {
          next[key] = value;
        }
      }
      return next;
    });
    diffs.update((current) => {
      const next: Record<string, ToolDiffView> = {};
      for (const [key, value] of Object.entries(current)) {
        if (!key.startsWith(prefix)) {
          next[key] = value;
        }
      }
      return next;
    });
    contextViews.update((current) => {
      const next: Record<string, ContextView> = {};
      for (const [key, value] of Object.entries(current)) {
        if (!key.startsWith(prefix)) {
          next[key] = value;
        }
      }
      return next;
    });
  };

  const waiting = () =>
    state().approvals.some((approval) => approval.resolution === null) ||
    state().questions.some((question) => question.response === null);

  let queueFlushTimer = 0;
  let lastQueueFlushKey = "";
  let stopArmedAt = 0;

  const flushQueue = () => {
    const current = state();
    const sid = current.activeId;
    if (!sid || current.running || waiting()) {
      return;
    }
    const entry = queued().find((item) => item.sessionId === sid);
    if (!entry) {
      return;
    }
    if (entry.kind === "shell") {
      if (props.client.runShell?.(sid, entry.text, entry.share ?? true)) {
        queued.update((items) => items.filter((item) => item.id !== entry.id));
        notice.set(null);
      }
      return;
    }
    const outgoing = composeOutgoing(entry.text, entry.attachments);
    if (outgoing.trim().length === 0 && attachmentImagePaths(entry.attachments).length === 0) {
      queued.update((items) => items.filter((item) => item.id !== entry.id));
      pruneOwnedTempFiles(true);
      return;
    }
    if (
      props.client.send(outgoing, attachmentImagePaths(entry.attachments))
    ) {
      queued.update((items) => items.filter((item) => item.id !== entry.id));
      notice.set(null);
      pruneOwnedTempFiles(true);
    }
  };

  const scheduleQueueFlush = () => {
    const current = state();
    const sid = current.activeId;
    if (!sid || current.running || activeShellRunning(current) || waiting()) {
      return;
    }
    const entry = queued().find((item) => item.sessionId === sid);
    if (!entry) {
      return;
    }
    const key = `${sid}:${entry.id}`;
    if (key === lastQueueFlushKey) {
      return;
    }
    lastQueueFlushKey = key;
    clearTimeout(queueFlushTimer);
    queueFlushTimer = setTimeout(() => {
      const latest = state();
      if (!latest.running && !activeShellRunning(latest)) {
        flushQueue();
      }
    }, 40);
  };

  const notifySessionDone = (sessionId: string, title: string, failed: boolean) => {
    if (!notifyEnabled()) {
      return;
    }
    if (appIsForeground() && state().activeId === sessionId) {
      return;
    }
    try {
      Promise.resolve(
        Notifications.show({
          id: `dot-code:${sessionId}`,
          title: failed
            ? t("workspace.notifications.title.attention")
            : t("workspace.notifications.title.ready"),
          body: title || "Dot Code",
          silent: false,
        }),
      ).catch(() => {});
    } catch {
      // Notifications unavailable in this build.
    }
  };

  const restoreQueuedForSession = (sessionId: string, title: string) => {
    const entries = queued().filter((item) => item.sessionId === sessionId);
    if (entries.length === 0) {
      return;
    }
    queued.update((items) => items.filter((item) => item.sessionId !== sessionId));
    const combined = entries
      .map((entry) =>
        entry.kind === "shell"
          ? `${entry.share === false ? "!!" : "!"}${entry.text}`
          : entry.text,
      )
      .filter((text) => text.trim().length > 0)
      .join("\n");
    const returned = entries.flatMap((entry) => entry.attachments);
    const mergeAttachments = (existing: AttachmentDraft[]) => {
      if (returned.length === 0) {
        return existing;
      }
      const known = new Set(existing.map((item) => item.key));
      return [...returned.filter((item) => !known.has(item.key)), ...existing];
    };
    const prependText = (current: string) => {
      if (!combined) {
        return current;
      }
      return current.trim().length > 0 ? `${combined}\n${current}` : combined;
    };
    if (state().activeId === sessionId) {
      const nextText = prependText(draft());
      draft.set(nextText);
      attachments.update(mergeAttachments);
      draftStore.set(attachmentDraftKey(), nextText);
      syncAttachmentStore();
      focusComposer();
    } else {
      const current = draftStore.get(sessionId) ?? "";
      draftStore.set(sessionId, prependText(current));
      attachmentStore.set(sessionId, mergeAttachments(attachmentStore.get(sessionId) ?? []));
    }
    toast(
      state().activeId === sessionId
        ? t("workspace.toast.queued_returned", { count: entries.length })
        : t("workspace.toast.queued_returned_other", {
            count: entries.length,
            title: title || t("workspace.untitled_session"),
          }),
    );
  };

  let appliedSnapshotRevision = typeof initial.revision === "number" ? initial.revision : 0;
  let pendingPushRaw: string | null = null;
  let pushFlushTimer: ReturnType<typeof setTimeout> | null = null;
  let lastPushAppliedAt = 0;
  let lastSettingsEncoded = "";
  const PUSH_COALESCE_MS = 33;
  const clearPendingPush = () => {
    pendingPushRaw = null;
    if (pushFlushTimer !== null) {
      clearTimeout(pushFlushTimer);
      pushFlushTimer = null;
    }
  };

  const applySnapshot = (next: Snapshot) => {
    const nextRevision = typeof next.revision === "number" ? next.revision : appliedSnapshotRevision;
    if (nextRevision < appliedSnapshotRevision) {
      return;
    }
    if (nextRevision > appliedSnapshotRevision) {
      appliedSnapshotRevision = nextRevision;
    }
    const previous = state();
    const previousKey = draftKeyFor(previous.activeId, previous.cwd);
    const nextKey = draftKeyFor(next.activeId, next.cwd);
    if (previousKey !== nextKey) {
      flushDraftSave(previousKey, draft(), attachments());
      draftStore.set(previousKey, draft());
      attachmentStore.set(previousKey, attachments());
      draft.set(draftStore.get(nextKey) ?? "");
      attachments.set(attachmentStore.get(nextKey) ?? []);
    }
    if (previous.activeId !== next.activeId) {
      fileTabs.set([]);
      filePreview.set(null);
      lastQueueFlushKey = "";
    }
    if ((previous.shellRunning !== null) !== (next.shellRunning !== null)) {
      lastQueueFlushKey = "";
    }
    const previousRows = allSnapshotSessions(previous);
    const previousRunning = new Set(
      previousRows
        .filter(isRunningSession)
        .map((session) => session.id),
    );
    const nextRunning = new Set(
      allSnapshotSessions(next)
        .filter(isRunningSession)
        .map((session) => session.id),
    );
    const finished = [...previousRunning].filter((id) => !nextRunning.has(id));
    const started = [...nextRunning].filter((id) => !previousRunning.has(id));
    if (next.activeId && started.includes(next.activeId)) {
      stopArmedAt = Date.now() + 700;
    } else if (!next.running) {
      stopArmedAt = 0;
    }
    state.set(next);
    activeId.set(next.activeId);
    if (!next.running && notice() === t("workspace.toast.stop_arming")) {
      notice.set(null);
    }
    if (
      previous.running &&
      previous.activeId !== null &&
      !nextRunning.has(previous.activeId) &&
      !finished.includes(previous.activeId)
    ) {
      finished.push(previous.activeId);
    }
    const rows = allSnapshotSessions(next);
    for (const id of finished) {
      const row =
        rows.find((session) => session.id === id) ??
        previousRows.find((session) => session.id === id);
      const status = id === next.activeId ? next.status || row?.status || "" : row?.status ?? "";
      const failed = failedTurn(status);
      const title = row?.title || (id === next.activeId ? next.title : "") || "Dot Code";
      notifySessionDone(id, title, failed);
      if (failed) {
        restoreQueuedForSession(id, title);
      }
    }
    if (finished.length > 0) {
      lastQueueFlushKey = "";
    }
    scheduleQueueFlush();
  };

  const refresh = () => {
    clearPendingPush();
    applySnapshot(parseSnapshot(props.client.refresh()));
    lastPushAppliedAt = Date.now();
  };

  const applyRemotePreferences = (prefs: ServerPush["preferences"]) => {
    if (!prefs) {
      return;
    }
    const value = (key: string): string | null =>
      typeof prefs[key] === "string" ? (prefs[key] as string) : null;
    const appearanceValue = value("appearance");
    if (appearanceValue !== null) {
      appearanceFromServer = true;
      if (markPreferenceChanged("appearance", appearanceValue)) {
        const parsed = parseAppearance(appearanceValue);
        if (parsed && JSON.stringify(parsed) !== JSON.stringify(appearance())) {
          applyAppearance(parsed);
          Promise.resolve(Storage.setItem(APPEARANCE_KEY, JSON.stringify(parsed))).catch(() => {});
        }
      }
    }
    const shortcutsValue = value("shortcuts");
    if (shortcutsValue !== null) {
      shortcutsFromServer = true;
      if (markPreferenceChanged("shortcuts", shortcutsValue)) {
        const parsed = parseJson<Record<string, string> | null>(shortcutsValue, null);
        if (parsed && typeof parsed === "object" && JSON.stringify(parsed) !== JSON.stringify(shortcuts())) {
          shortcuts.set(parsed);
        }
      }
    }
    const notify = value("notify");
    if (notify === "true" || notify === "false") {
      if (markPreferenceChanged("notify", notify)) {
        const enabled = notify === "true";
        if (notifyEnabled() !== enabled) {
          notifyEnabled.set(enabled);
          Promise.resolve(Storage.setItem(NOTIFY_KEY, notify)).catch(() => {});
        }
      }
    }
    const editor = value("editor");
    if (editor !== null) {
      lastEditorPushed = editor;
      if (markPreferenceChanged("editor", editor) && editor !== lastEditorStored) {
        lastEditorStored = editor;
        Promise.resolve(Storage.setItem("dotcode.editor", editor)).catch(() => {});
      }
    }
    const sidebarWidthValue = value("sidebarWidth");
    if (sidebarWidthValue !== null && markPreferenceChanged("sidebarWidth", sidebarWidthValue)) {
      const width = Number(sidebarWidthValue);
      if (Number.isFinite(width) && width > 0) {
        const clamped = clampPanelWidth(width, SIDEBAR_MIN, SIDEBAR_MAX);
        if (clamped !== sidebarWidth()) {
          sidebarWidth.set(clamped);
          Promise.resolve(Storage.setItem(SIDEBAR_WIDTH_KEY, String(clamped))).catch(() => {});
        }
      }
    }
    const drawerWidthValue = value("drawerWidth");
    if (drawerWidthValue !== null && markPreferenceChanged("drawerWidth", drawerWidthValue)) {
      const width = Number(drawerWidthValue);
      if (Number.isFinite(width) && width > 0) {
        const clamped = clampPanelWidth(width, drawerMinWidth(), drawerMaxWidth());
        if (clamped !== drawerWidth()) {
          drawerWidth.set(clamped);
          Promise.resolve(Storage.setItem(DRAWER_WIDTH_KEY, String(clamped))).catch(() => {});
        }
      }
    }
    const hidden = value("sidebarHidden");
    if (hidden === "true" || hidden === "false") {
      if (markPreferenceChanged("sidebarHidden", hidden)) {
        const collapsed = hidden === "true";
        if (sidebarHidden() !== collapsed) {
          sidebarHidden.set(collapsed);
        }
      }
    }
    const nextQuestion = value("nextQuestion");
    if (nextQuestion === "true" || nextQuestion === "false") {
      if (markPreferenceChanged("nextQuestion", nextQuestion)) {
        const enabled = nextQuestion === "true";
        if (nextQuestionDefaults() !== enabled) {
          nextQuestionDefaults.set(enabled);
          Promise.resolve(Storage.setItem(NEXT_QUESTION_KEY, nextQuestion)).catch(() => {});
        }
      }
    }
    const prefsValue = value("sessionPrefs");
    if (prefsValue !== null && markPreferenceChanged("sessionPrefs", prefsValue)) {
      const parsed = parseJson<Record<string, SessionPrefs> | null>(prefsValue, null);
      if (parsed && typeof parsed === "object" && JSON.stringify(parsed) !== JSON.stringify(sessionPrefs())) {
        sessionPrefs.set(parsed);
        Promise.resolve(Storage.setItem(SESSION_PREFS_KEY, prefsValue)).catch(() => {});
      }
    }
    const favorites = value("favorites") ?? value("modelFavorites");
    if (favorites !== null && markPreferenceChanged("favorites", favorites)) {
      applyServerModelFavorites(favorites);
    }
    const language = value("language");
    if (language !== null && markPreferenceChanged("language", language)) {
      applyServerLanguagePreference(language);
    }
  };

  const applyPush = (raw: string) => {
    const payload = parseJson<ServerPush | null>(raw, null);
    if (!payload) {
      return;
    }
    const snapshotRevision =
      typeof payload.revision === "number"
        ? payload.revision
        : payload.snapshot &&
            typeof (payload.snapshot as { revision?: unknown }).revision === "number"
          ? ((payload.snapshot as { revision: number }).revision)
          : null;
    if (snapshotRevision !== null && snapshotRevision < appliedSnapshotRevision) {
      return;
    }
    if (payload.settings?.ok) {
      const encoded = JSON.stringify(payload.settings);
      if (encoded !== lastSettingsEncoded) {
        lastSettingsEncoded = encoded;
        settingsInfo.set(payload.settings);
      }
    }
    applyRemotePreferences(payload.preferences);
    applyRemoteDrafts(payload.drafts);
    if (payload.snapshot) {
      applySnapshot(parseSnapshot(payload.snapshot));
    }
  };

  const flushPendingPush = () => {
    pushFlushTimer = null;
    const raw = pendingPushRaw;
    pendingPushRaw = null;
    if (raw === null) {
      return;
    }
    applyPush(raw);
    lastPushAppliedAt = Date.now();
  };

  const queuePush = (raw: string, immediate: boolean) => {
    pendingPushRaw = raw;
    if (pushFlushTimer !== null) {
      return;
    }
    const elapsed = Date.now() - lastPushAppliedAt;
    if (!immediate && elapsed >= PUSH_COALESCE_MS) {
      const pending = pendingPushRaw;
      pendingPushRaw = null;
      if (pending !== null) {
        applyPush(pending);
        lastPushAppliedAt = Date.now();
      }
      return;
    }
    const delay = immediate ? 0 : Math.max(0, PUSH_COALESCE_MS - elapsed);
    pushFlushTimer = setTimeout(flushPendingPush, delay);
  };

  effect(() => {
    let active = true;
    let subscribing = true;
    const listener = (raw: string) => {
      if (!active) {
        return;
      }
      queuePush(raw, subscribing);
    };
    const subscribed = untracked(() =>
      props.client.subscribe ? props.client.subscribe(listener) : false,
    );
    if (!subscribed) {
      if (props.client.getUiPreferences) {
        const prefs = parseJson<Record<string, string | null> | null>(
          props.client.getUiPreferences(),
          null,
        );
        if (prefs) {
          applyRemotePreferences(prefs);
        }
      }
    }
    subscribing = false;
    return () => {
      active = false;
      clearPendingPush();
      if (subscribed) {
        props.client.unsubscribe?.();
      }
    };
  });
  effect(() => {
    const key = attachmentDraftKey();
    const text = draft();
    const list = attachments();
    if (!props.client.setDraft) {
      return;
    }
    const snap = draftSnapshotKey(text, list);
    if (savedDraftSnapshots.get(key) === snap) {
      return;
    }
    if (text.length === 0 && list.length === 0 && !savedDraftSnapshots.has(key)) {
      return;
    }
    const existing = draftSaveTimers.get(key);
    if (existing !== undefined) {
      clearTimeout(existing);
    }
    const timer = setTimeout(() => {
      draftSaveTimers.delete(key);
      saveDraftNow(key, text, list);
    }, 250);
    draftSaveTimers.set(key, timer);
    cleanup(() => {
      const active = draftSaveTimers.get(key);
      if (active === timer) {
        clearTimeout(timer);
        draftSaveTimers.delete(key);
      }
    });
  });

  const offFavorites = onModelFavoritesChange((map) => {
    pushPreference("favorites", JSON.stringify(map));
  });
  cleanup(offFavorites);
  const offLanguage = onLanguagePreferenceChange((preference) => {
    pushPreference("language", preference);
  });
  cleanup(offLanguage);

  cleanup(() => {
    clearPendingPush();
    clearTimeout(queueFlushTimer);
    for (const timer of draftSaveTimers.values()) {
      clearTimeout(timer);
    }
    draftSaveTimers.clear();
    const currentKey = attachmentDraftKey();
    draftStore.set(currentKey, draft());
    attachmentStore.set(currentKey, attachments());
    for (const [key, text] of draftStore) {
      saveDraftNow(key, text, attachmentStore.get(key) ?? []);
    }
    props.client.shutdown();
  });

  const openSettings = (page?: SettingsPageId) => {
    const target = page ?? (modelReady(state()) ? "general" : "models");
    settingsPage.set(target);
    settingsOpen.set(true);
    if (target === "models") {
      const current = state();
      const name =
        current.models.connection ||
        current.connection ||
        current.profiles.find((profile) => profile.default)?.name ||
        current.profiles[0]?.name;
      if (name && current.profiles.length > 0 && !current.models.loading) {
        props.client.loadModels(name);
      }
    }
  };

  const animateChrome = (change: () => void) => {
    if (!reduceMotion() && platform.idiom !== "terminal") {
      LayoutAnimation.configureNext({
        duration: 220,
        update: { type: "bezier", bezier: [0.2, 0, 0, 1], duration: 220 },
        create: {
          type: "bezier",
          bezier: [0.2, 0, 0, 1],
          duration: 160,
          property: "opacity",
        },
        delete: {
          type: "bezier",
          bezier: [0.2, 0, 0, 1],
          duration: 160,
          property: "opacity",
        },
      });
    }
    change();
  };

  const setSidebarHidden = (hidden: boolean) => {
    if (sidebarHidden() === hidden) {
      return;
    }
    animateChrome(() => sidebarHidden.set(hidden));
    pushPreference("sidebarHidden", hidden ? "true" : "false");
  };

  const toggleSidebar = () => setSidebarHidden(!sidebarHidden());

  const setDrawerKind = (kind: DrawerKind | null) => {
    if ((drawer() !== null) !== (kind !== null)) {
      animateChrome(() => drawer.set(kind));
      return;
    }
    drawer.set(kind);
  };

  const sameFile = (left: FilePreviewTarget, right: FilePreviewTarget) =>
    left.root === right.root && left.path === right.path;

  const openDrawer = (kind: DrawerKind, file?: FilePreviewTarget | null) => {
    if (kind === "files" && file) {
      fileTabs.update((tabs) =>
        tabs.some((tab) => sameFile(tab, file))
          ? tabs
          : [...tabs, file].slice(-12),
      );
      filePreview.set(file);
    } else if (file === null || kind !== "files") {
      filePreview.set(null);
    }
    setDrawerKind(kind);
  };

  const closeDrawer = () => {
    setDrawerKind(null);
    filePreview.set(null);
  };

  const selectFileTab = (target: FilePreviewTarget) => {
    filePreview.set(target);
    drawer.set("files");
  };

  const closeFileTab = (target: FilePreviewTarget) => {
    const tabs = fileTabs();
    const index = tabs.findIndex((tab) => sameFile(tab, target));
    if (index < 0) {
      return;
    }
    const next = tabs.filter((_, position) => position !== index);
    fileTabs.set(next);
    const active = filePreview();
    if (active && sameFile(active, target)) {
      const replacement = next[index] ?? next[index - 1] ?? null;
      filePreview.set(replacement);
      if (!replacement) {
        drawer.set("files");
      }
    }
  };

  const runInTerminal = (command: string, name?: string) => {
    terminalOpen.set(true);
    terminalCommand.set({
      command,
      name,
      seq: ++terminalSeq,
    });
  };

  const openComposerPanel = (target: "model" | "effort") => {
    composerPanel.set({ target, seq: ++composerPanelSeq });
  };

  const toggleDrawer = (kind?: DrawerKind) => {
    if (drawer() !== null && (kind === undefined || drawer() === kind)) {
      closeDrawer();
      return;
    }
    const current = state();
    const fallback =
      kind ??
      (current.activeId
        ? current.checkpoints.some((checkpoint) => checkpoint.current)
          ? "changes"
          : "files"
        : "files");
    openDrawer(fallback);
  };

  const selectSession = (id: string) => {
    if (!id) {
      return;
    }
    if (props.client.select(id)) {
      notice.set(null);
      refresh();
    } else {
      notice.set(t("workspace.notice.open_session_failed"));
    }
  };

  const newChat = (cwd = "") => {
    const target = cwd.trim();
    if (props.client.newChat(target)) {
      notice.set(null);
      refresh();
      focusComposer();
    } else {
      notice.set(
        target
          ? t("workspace.notice.new_chat_failed_in", { cwd: target })
          : t("workspace.notice.new_chat_failed"),
      );
    }
  };

  const selectProject = (cwd: string) => {
    newChat(cwd);
  };

  const addProject = async (path?: string) => {
    let target = (path ?? "").trim();
    if (!target) {
      const initial = state().currentProject.cwd || state().cwd || "";
      try {
        const raw = await Promise.resolve(props.client.chooseFolder(initial));
        const result = parseActionResult(raw);
        if (!result.ok) {
          notice.set(
            result.error ?? t("workspace.notice.open_folder_picker_failed"),
          );
          return;
        }
        if (result.cancelled || !result.cwd) {
          return;
        }
        target = result.cwd;
      } catch (error) {
        notice.set(
          localizeHostMessage(
            error instanceof Error ? error.message : String(error),
          ),
        );
        return;
      }
    }
    const result = parseActionResult(props.client.addProject(target));
    if (!result.ok) {
      notice.set(
        result.error ?? t("workspace.notice.add_project_failed", { target }),
      );
      return;
    }
    const cwd = result.cwd ?? target;
    notice.set(null);
    if (!props.client.newChat(cwd)) {
      refresh();
    } else {
      refresh();
    }
  };

  const removeProject = (cwd: string) => {
    if (!cwd) {
      return;
    }
    const result = parseActionResult(props.client.forgetProject(cwd));
    if (!result.ok) {
      notice.set(
        result.error ??
          t("workspace.coordinator.error.remove_project_failed", { cwd }),
      );
      return;
    }
    notice.set(null);
    refresh();
    toast(t("workspace.toast.project_removed"));
  };

  const trustProject = (path: string) => {
    if (!path) {
      return;
    }
    const result = parseActionResult(props.client.trustProject(path));
    if (!result.ok) {
      notice.set(
        result.error ??
          t("workspace.coordinator.error.trust_project_failed", { cwd: path }),
      );
      return;
    }
    notice.set(null);
    refresh();
  };

  const renameSession = (id: string, title: string) => {
    const trimmed = title.trim();
    if (!id || !trimmed) {
      return false;
    }
    if (props.client.renameSession(id, trimmed)) {
      refresh();
      return true;
    }
    notice.set(t("workspace.coordinator.error.rename_session_failed"));
    return false;
  };

  const deleteSession = (id: string) => {
    const session = state().sessions.find((item) => item.id === id);
    const title = session?.title || state().title;
    confirm({
      title: t("workspace.confirm.delete_session.title"),
      body: t("workspace.confirm.delete_session.body", { title }),
      confirmLabel: t("workspace.confirm.delete_session.confirm"),
      danger: true,
      onConfirm: () => {
        if (props.client.deleteSession(id)) {
          pruneSessionCaches(id);
          refresh();
          toast(t("workspace.toast.moved_to_trash"));
        } else {
          toast(
            t("workspace.coordinator.error.delete_session_failed"),
            undefined,
            "danger",
          );
        }
      },
    });
  };

  const archiveSession = (id: string, archived: boolean) => {
    const ok = archived
      ? props.client.archiveSession(id)
      : props.client.restoreSession(id);
    if (ok) {
      refresh();
      toast(
        archived
          ? t("workspace.toast.archived")
          : t("workspace.toast.restored"),
      );
    } else {
      toast(
        archived
          ? t("workspace.toast.archive_failed")
          : t("workspace.toast.restore_failed"),
        undefined,
        "danger",
      );
    }
  };

  const pinSession = (id: string, pinned: boolean) => {
    if (!props.client.setSessionPinned) {
      toast(t("workspace.toast.pin_unavailable"), undefined, "danger");
      return;
    }
    if (props.client.setSessionPinned(id, pinned)) {
      refresh();
      toast(pinned ? t("workspace.toast.pinned") : t("workspace.toast.unpinned"));
    } else {
      toast(t("workspace.toast.pin_failed"), undefined, "danger");
    }
  };

  const inspectImageAttachment = (path: string): AttachmentDraft | null => {
    const result = parseActionResult(props.client.inspectImage(path));
    if (!result.ok || !result.image) {
      notice.set(
        result.error ?? t("workspace.coordinator.error.attach_image_failed"),
      );
      return null;
    }
    const image = result.image;
    rememberTempPath(image.path, "image");
    return {
      key: `image:${image.path}:${++attachmentSeq}`,
      kind: "image",
      name: image.name,
      path: image.path,
      mime: image.mime,
      size: image.bytes,
      bytes: image.bytes,
      originalBytes: image.originalBytes,
      resized: image.resized,
      image,
    };
  };

  const attachmentFromDataUrl = (
    image: Snapshot["events"][number]["images"][number],
  ): AttachmentDraft | null => {
    const dataUrl = image.dataUrl ?? "";
    const marker = ";base64,";
    const index = dataUrl.indexOf(marker);
    if (!dataUrl.startsWith("data:image/") || index < 0) {
      return null;
    }
    let bytes: Uint8Array;
    try {
      bytes = new Uint8Array(
        Buffer.from(dataUrl.slice(index + marker.length), "base64"),
      );
    } catch {
      return null;
    }
    const staged = stageAttachmentBytes(
      props.client,
      image.name,
      bytes,
      image.mime,
      image.name,
    );
    if (!staged.ok || !staged.path) {
      return null;
    }
    return inspectImageAttachment(staged.path);
  };

  const attachImagePath = (path: string) => {
    const target = path.trim();
    if (!target) {
      return;
    }
    if (attachments().filter((item) => item.kind === "image").length >= 8) {
      notice.set(t("workspace.coordinator.error.too_many_images"));
      return;
    }
    const attachment = inspectImageAttachment(target);
    if (!attachment) {
      return;
    }
    if (attachments().some((item) => item.path === attachment.path)) {
      notice.set(t("workspace.coordinator.error.image_already_attached"));
      return;
    }
    attachments.update((items) => [...items, attachment]);
    syncAttachmentStore();
    notice.set(null);
  };

  const attachImages = async (paths?: string[]) => {
    let targets = (paths ?? []).map((path) => path.trim()).filter((path) => path.length > 0);
    if (paths === undefined) {
      try {
        const initial = state().cwd || state().currentProject.cwd || "";
        const raw = await Promise.resolve(props.client.chooseImages(initial));
        const result = parseActionResult(raw);
        if (!result.ok) {
          notice.set(
            result.error ?? t("workspace.coordinator.error.image_picker_failed"),
          );
          return;
        }
        if (result.cancelled || !result.paths) {
          return;
        }
        targets = result.paths;
      } catch (error) {
        notice.set(
          localizeHostMessage(
            error instanceof Error ? error.message : String(error),
          ),
        );
        return;
      }
    }
    for (const target of targets) {
      attachImagePath(target);
    }
  };

  const addAttachment = (attachment: AttachmentDraft) => {
    attachments.update((items) =>
      items.some((item) => item.key === attachment.key)
        ? items
        : [...items, attachment],
    );
  };

  const attachPaths = async (paths: string[]) => {
    for (const rawPath of paths) {
      const target = rawPath.trim();
      if (!target) {
        continue;
      }
      const stagedTarget = isStagedAttachmentPath(target) ? target : "";
      const inspected = parseJson<AttachmentInspectRow | null>(
        props.client.inspectAttachment?.(target) ?? "",
        null,
      );
      if (inspected?.ok && inspected.attachment) {
        const info = inspected.attachment;
        if (info.kind === "image") {
          attachImagePath(info.path || target);
          if (
            stagedTarget &&
            !attachmentsInUse().has(normalizeAttachmentPath(stagedTarget))
          ) {
            discardStagedAttachment(props.client, stagedTarget);
          }
          continue;
        }
        if (attachments().some((item) => item.path === info.path)) {
          notice.set(
            t("workspace.notice.file_already_attached", { name: info.name }),
          );
          continue;
        }
        rememberTempPath(info.path, info.kind);
        if (stagedTarget) {
          rememberTempPath(stagedTarget, info.kind);
        }
        addAttachment({
          key: `${info.kind}:${info.path}:${++attachmentSeq}`,
          kind: info.kind,
          name: info.name,
          path: info.path,
          mime: info.mime,
          size: info.size,
          text: info.text ?? null,
          truncated: info.truncated,
        });
        syncAttachmentStore();
        notice.set(null);
        continue;
      }
      const image = inspectImageAttachment(target);
      if (image) {
        if (attachments().some((item) => item.path === image.path)) {
          notice.set(t("workspace.coordinator.error.image_already_attached"));
        } else {
          attachments.update((items) => [...items, image]);
          syncAttachmentStore();
          notice.set(null);
        }
      } else if (inspected?.error) {
        notice.set(localizeHostMessage(inspected.error));
        if (stagedTarget) {
          discardStagedAttachment(props.client, stagedTarget);
        }
      } else {
        notice.set(t("workspace.notice.attach_file_failed"));
        if (stagedTarget) {
          discardStagedAttachment(props.client, stagedTarget);
        }
      }
      if (
        stagedTarget &&
        !attachmentsInUse().has(normalizeAttachmentPath(stagedTarget))
      ) {
        discardStagedAttachment(props.client, stagedTarget);
      }
    }
    pruneOwnedTempFiles(true);
  };

  const removeAttachment = (key: string) => {
    attachments.update((items) => items.filter((item) => item.key !== key));
    syncAttachmentStore();
    pruneOwnedTempFiles(false);
  };

  const clearComposer = () => {
    draft.set("");
    attachments.set([]);
    const key = draftKeyFor(state().activeId, state().cwd);
    draftStore.set(key, "");
    attachmentStore.set(key, []);
    flushDraftSave(key, "", []);
    notice.set(null);
    pruneOwnedTempFiles(true);
  };

  const appendDraft = (text: string) => {
    const current = draft();
    draft.set(current.trim().length > 0 ? `${text}\n\n${current}` : text);
    const key = draftKeyFor(state().activeId, state().cwd);
    draftStore.set(key, draft());
    focusComposer();
  };

  const steerCurrent = (): boolean => {
    if (!state().running) {
      return false;
    }
    const text = draft().trim();
    const currentAttachments = attachments();
    if (!text && currentAttachments.length === 0) {
      return false;
    }
    const outgoing = composeOutgoing(text, currentAttachments);
    const imagePaths = attachmentImagePaths(currentAttachments);
    if (props.client.steer) {
      if (props.client.steer(outgoing, imagePaths)) {
        clearComposer();
        notice.set(null);
        return true;
      }
      if (imagePaths.length > 0) {
        notice.set(t("workspace.notice.steer_failed"));
        return false;
      }
    }
    return queueCurrent();
  };

  const sendMode = (mode: "steer" | "queue"): boolean => {
    if (waiting()) {
      notice.set(t("workspace.notice.answer_pending"));
      return false;
    }
    if (!state().running) {
      return send();
    }
    if (mode === "queue") {
      return queueCurrent();
    }
    return steerCurrent();
  };

  const send = (): boolean => {
    if (waiting()) {
      notice.set(t("workspace.notice.answer_pending"));
      return false;
    }
    if (state().running) {
      return steerCurrent();
    }
    const text = draft().trim();
    const currentAttachments = attachments();
    if (!text && currentAttachments.length === 0) {
      return false;
    }
    const outgoing = composeOutgoing(text, currentAttachments);
    if (
      props.client.send(outgoing, attachmentImagePaths(currentAttachments))
    ) {
      clearComposer();
      return true;
    }
    notice.set(t("workspace.notice.send_failed"));
    return false;
  };

  const queueCurrent = (): boolean => {
    if (!state().running) {
      return send();
    }
    const text = draft().trim();
    const currentAttachments = attachments();
    if (!text && currentAttachments.length === 0) {
      return false;
    }
    const entry: QueuedMessage = {
      id: ++queueSeq,
      sessionId: state().activeId,
      text,
      attachments: currentAttachments,
      kind: "message",
    };
    queued.update((items) => [...items, entry]);
    clearComposer();
    return true;
  };

  const runShell = (command: string, share: boolean): boolean => {
    const trimmed = command.trim();
    if (!trimmed) {
      notice.set(t("workspace.notice.shell_usage"));
      return false;
    }
    if (!props.client.runShell) {
      notice.set(t("workspace.notice.shell_unavailable"));
      return false;
    }
    if (state().running || state().shellRunning) {
      const entry: QueuedMessage = {
        id: ++queueSeq,
        sessionId: state().activeId,
        text: trimmed,
        attachments: [],
        kind: "shell",
        share,
      };
      queued.update((items) => [...items, entry]);
      toast(
        share
          ? t("workspace.toast.shell_queued_after_turn")
          : t("workspace.toast.shell_queued"),
      );
      return true;
    }
    let sid = state().activeId;
    if (!sid) {
      const raw = props.client.createSession?.(state().cwd || state().currentProject.cwd || "");
      const parsed = raw ? parseJson<{ ok?: boolean; id?: string; error?: string }>(raw, {}) : {};
      if (!parsed.ok || !parsed.id) {
        notice.set(
          localizeHostMessage(
            parsed.error,
            t("workspace.notice.open_conversation_for_shell"),
          ),
        );
        return false;
      }
      sid = parsed.id;
      refresh();
      props.client.select(sid);
      refresh();
    }
    if (props.client.runShell(sid, trimmed, share)) {
      notice.set(null);
      return true;
    }
    notice.set(t("workspace.notice.shell_failed"));
    return false;
  };

  const takeBackQueued = (id: number) => {
    const entry = queued().find((item) => item.id === id);
    if (!entry) {
      return;
    }
    queued.update((items) => items.filter((item) => item.id !== id));
    if (entry.sessionId === state().activeId) {
      const restored =
        entry.kind === "shell"
          ? `${entry.share === false ? "!!" : "!"}${entry.text}`
          : entry.text;
      const current = draft();
      draft.set(current.trim().length > 0 ? `${restored}\n${current}` : restored);
      if (entry.attachments.length > 0) {
        attachments.update((items) => {
          const known = new Set(items.map((item) => item.key));
          return [...entry.attachments.filter((item) => !known.has(item.key)), ...items];
        });
      }
      draftStore.set(attachmentDraftKey(), draft());
      syncAttachmentStore();
      focusComposer();
    } else {
      toast(t("workspace.toast.queued_removed_other_session"));
    }
  };

  const copyText = (text: string, message: string) => {
    notice.set(message);
    Promise.resolve(Clipboard.writeText(text))
      .then((result) => {
        if (result === "failed") {
          notice.set(t("workspace.toast.copy_failed"));
        }
      })
      .catch(() => notice.set(t("workspace.toast.copy_failed")));
  };

  const copyLastReply = (index = 1, codeOnly = false) => {
    const replies = state()
      .events.filter((event) => event.kind === "assistant" && event.text.trim().length > 0)
      .map((event) => event.text);
    if (replies.length === 0) {
      notice.set(t("workspace.toast.no_reply_to_copy"));
      return;
    }
    if (!Number.isInteger(index) || index < 1 || index > replies.length) {
      notice.set(t("workspace.toast.copy_reply_range", { count: replies.length }));
      return;
    }
    const reply = replies[replies.length - index];
    if (!codeOnly) {
      copyText(reply, t("workspace.toast.reply_copied"));
      return;
    }
    const blocks: string[] = [];
    const parts = reply.split("```");
    for (let index = 1; index + 1 < parts.length; index += 2) {
      const raw = parts[index];
      const newline = raw.indexOf("\n");
      const body = newline >= 0 ? raw.slice(newline + 1) : raw;
      blocks.push(body.replace(/\n$/, ""));
    }
    if (blocks.length === 0) {
      notice.set(t("workspace.toast.no_code_block"));
      return;
    }
    if (blocks.length === 1) {
      copyText(blocks[0], t("workspace.toast.code_block_copied"));
      return;
    }
    prompt({
      title: t("workspace.toast.choose_code_block_title"),
      body: t("workspace.toast.choose_code_block_body", { count: blocks.length }),
      placeholder: "1",
      confirmLabel: t("workspace.toast.choose_code_block_confirm"),
      onConfirm: (value) => {
        const pick = Number(value.trim());
        if (!Number.isInteger(pick) || pick < 1 || pick > blocks.length) {
          toast(t("workspace.toast.copy_reply_range", { count: blocks.length }));
          return;
        }
        copyText(blocks[pick - 1], t("workspace.toast.code_block_copied"));
      },
    });
  };

  const exportActive = (format: "md" | "html" = "html", destination?: string) => {
    const id = state().activeId;
    if (!id) {
      toast(t("workspace.toast.open_conversation_to_export"), undefined, "danger");
      return;
    }
    if (!destination) {
      void exportSessionFile(model, format, id);
      return;
    }
    const target = destination.trim();
    if (!target) {
      return;
    }
    const absolute =
      target.startsWith("/") || /^[A-Za-z]:[\\/]/.test(target)
        ? target
        : state().cwd
          ? `${state().cwd.replace(/[\\/]+$/, "")}/${target}`
          : target;
    const raw = props.client.exportSession?.(id, format, absolute);
    if (!raw) {
      toast(t("header.export_unavailable"), undefined, "danger");
      return;
    }
    const result = parseJson<{ ok: boolean; path?: string; error?: string }>(raw, {
      ok: false,
    });
    if (result.ok) {
      notice.set(t("header.exported_to", { path: result.path ?? absolute }));
    } else {
      toast(result.error ?? t("header.export_failed"), undefined, "danger");
    }
  };

  const cancelRun = (sessionId?: string) => {
    const current = state();
    if (sessionId) {
      const activeTarget =
        sessionId === current.activeId &&
        (current.running || activeShellRunning(current));
      if (!activeTarget) {
        const ok = props.client.cancelSession
          ? props.client.cancelSession(sessionId)
          : props.client.cancel();
        if (ok) {
          toast(t("drawer.activity.toast.stopping"));
        } else {
          toast(t("drawer.activity.toast.stop_failed"), undefined, "danger");
        }
        refresh();
        return;
      }
    }
    if (current.running && !current.cancelling && Date.now() < stopArmedAt) {
      notice.set(t("workspace.toast.stop_arming"));
      return;
    }
    if ((current.running && !current.cancelling) || activeShellRunning(current)) {
      const ok =
        current.activeId && props.client.cancelSession
          ? props.client.cancelSession(current.activeId)
          : props.client.cancel();
      if (ok) {
        notice.set(null);
        refresh();
      } else {
        toast(t("drawer.activity.toast.stop_failed"), undefined, "danger");
      }
    }
  };

  const retryRun = () => {
    if (!state().running && state().retryText !== null) {
      if (props.client.retry()) {
        notice.set(null);
        refresh();
      } else {
        notice.set(t("workspace.notice.retry_failed"));
      }
    }
  };

  const openRewind = (request: RewindRequest) => {
    if (state().running) {
      notice.set(t("workspace.notice.stop_before_rewind"));
      return;
    }
    rewindState.set({
      request,
      preview: null,
      loading: true,
      error: null,
      confirming: false,
      overwriteConfirmed: false,
      revertFiles: true,
    });
    const parsed = parseJson<{ ok: boolean; preview?: RewindPreviewRow; error?: string }>(
      props.client.previewRewindToCheckpoint(
        request.sessionId,
        request.checkpointId,
      ),
      { ok: false, error: t("workspace.error.invalid_rewind_preview") },
    );
    rewindState.update((current) => {
      if (!current || current.request.checkpointId !== request.checkpointId) {
        return current;
      }
      return {
        ...current,
        loading: false,
        preview: parsed.ok ? parsed.preview ?? null : null,
        error: parsed.ok
          ? null
          : localizeHostMessage(
              parsed.error,
              t("workspace.error.preview_rewind_failed"),
            ),
      };
    });
  };

  const requestRewind = (event: EventRow) => {
    const current = state();
    const sid = current.activeId;
    if (!sid) {
      notice.set(t("workspace.notice.open_conversation_for_rewind"));
      return;
    }
    if (state().running) {
      notice.set(t("workspace.notice.stop_before_rewind"));
      return;
    }
    if (event.turn === null || event.turn === undefined) {
      notice.set(t("workspace.notice.no_matching_checkpoint"));
      return;
    }
    const checkpoint =
      current.checkpoints.find((item) => item.turn === event.turn) ?? null;
    if (!checkpoint) {
      notice.set(t("workspace.notice.no_checkpoint_for_message"));
      return;
    }
    if (checkpoint.reverted) {
      notice.set(t("workspace.notice.already_rewound"));
      return;
    }
    openRewind({
      sessionId: sid,
      checkpointId: checkpoint.id,
      turn: checkpoint.turn,
      messageText: event.text,
      images: event.images,
      title: checkpoint.title || event.text.split("\n")[0].slice(0, 80),
    });
  };

  const requestLatestRewind = () => {
    const current = state();
    const sid = current.activeId;
    if (!sid) {
      notice.set(t("workspace.notice.open_conversation_for_rewind"));
      return;
    }
    const checkpoint =
      current.checkpoints.find((item) => item.current) ??
      [...current.checkpoints].reverse().find((item) => !item.reverted) ??
      null;
    if (!checkpoint) {
      notice.set(t("workspace.notice.no_checkpoint_for_conversation"));
      return;
    }
    const userEvent = [...current.events]
      .reverse()
      .find((event) => event.kind === "user" && event.turn === checkpoint.turn);
    openRewind({
      sessionId: sid,
      checkpointId: checkpoint.id,
      turn: checkpoint.turn,
      messageText: userEvent?.text ?? "",
      images: userEvent?.images ?? [],
      title: checkpoint.title || t("workspace.rewind.default_title"),
    });
  };

  const refreshRewindPreview = () => {
    const current = rewindState();
    if (current) {
      openRewind(current.request);
    }
  };

  const confirmRewind = (overwriteConfirmed: boolean, revertFiles = true) => {
    const current = rewindState();
    if (!current) {
      return;
    }
    rewindState.set({
      ...current,
      confirming: true,
      error: null,
      overwriteConfirmed,
      revertFiles,
    });
    const raw = props.client.rewindToCheckpointMode
      ? props.client.rewindToCheckpointMode(
          current.request.sessionId,
          current.request.checkpointId,
          overwriteConfirmed,
          revertFiles,
        )
      : revertFiles
        ? props.client.rewindToCheckpoint(
            current.request.sessionId,
            current.request.checkpointId,
            overwriteConfirmed,
          )
        : JSON.stringify({
            ok: false,
            error: t("workspace.error.conversation_rewind_unavailable"),
          });
    const parsed = parseJson<{ ok: boolean; error?: string; code?: string }>(raw, {
      ok: false,
      error: t("workspace.error.invalid_rewind_response"),
    });
    if (parsed.ok) {
      rewindState.set(null);
      const messageText = current.request.messageText;
      const existingDraft = draft();
      if (messageText.trim().length > 0) {
        draft.set(
          existingDraft.trim().length > 0
            ? `${messageText}\n\n${existingDraft}`
            : messageText,
        );
      }
      const restored: AttachmentDraft[] = [];
      for (const image of current.request.images ?? []) {
        const attachment = attachmentFromDataUrl(image);
        if (
          attachment &&
          !attachments().some((item) => item.path === attachment.path) &&
          !restored.some((item) => item.path === attachment.path)
        ) {
          restored.push(attachment);
        }
      }
      if (restored.length > 0) {
        attachments.update((items) => [...restored, ...items]);
      }
      draftStore.set(draftKeyFor(state().activeId, state().cwd), draft());
      syncAttachmentStore();
      pruneOwnedTempFiles(true);
      refresh();
      const conflicts = current.preview?.overwriteCount ?? 0;
      if (revertFiles && conflicts > 0) {
        toast(
          conflicts === 1
            ? t("workspace.toast.rewound_replaced_one", { count: conflicts })
            : t("workspace.toast.rewound_replaced_many", { count: conflicts }),
          {
            label: t("workspace.toast.rewound_replaced_action"),
            run: () => putBackRewind(),
          },
        );
      } else {
        toast(
          revertFiles
            ? t("workspace.toast.rewound_message_back")
            : t("workspace.toast.rewound_files_kept"),
        );
      }
      focusComposer();
      return;
    }
    rewindState.set({
      ...current,
      confirming: false,
      error: localizeHostMessage(
        parsed.error,
        parsed.code === "conflict"
          ? t("workspace.error.rewind_conflict")
          : t("workspace.error.rewind_failed"),
      ),
      overwriteConfirmed: parsed.code === "conflict" ? true : overwriteConfirmed,
    });
  };

  const putBackRewind = () => {
    const sid = state().activeId;
    if (!sid || !props.client.putBackRewind) {
      toast(t("workspace.toast.put_back_unavailable"), undefined, "danger");
      return;
    }
    const parsed = parseJson<{ ok?: boolean; restored?: string[]; message?: string; error?: string }>(
      props.client.putBackRewind(sid),
      { ok: false },
    );
    if (parsed.ok) {
      refresh();
      const count = parsed.restored?.length ?? 0;
      toast(
        count === 1
          ? t("workspace.toast.put_back_one", { count })
          : t("workspace.toast.put_back_many", { count }),
      );
    } else {
      toast(
        localizeHostMessage(
          parsed.error,
          t("workspace.toast.put_back_failed"),
        ),
        undefined,
        "danger",
      );
    }
  };

  const revertFiles = (paths: string[]) => {
    const sid = state().activeId;
    if (!sid || paths.length === 0) {
      return;
    }
    if (state().running) {
      toast(t("workspace.toast.revert_wait_model"), undefined, "danger");
      return;
    }
    const target = paths.slice();
    confirm({
      title:
        target.length === 1
          ? t("workspace.confirm.revert_one_title", { file: target[0] })
          : t("workspace.confirm.revert_many_title", { count: target.length }),
      body: t("workspace.confirm.revert_body"),
      details: target.join("\n"),
      confirmLabel: t("workspace.confirm.revert_confirm"),
      danger: true,
      onConfirm: () => {
        if (!props.client.revertFiles) {
          toast(t("workspace.toast.revert_unavailable"), undefined, "danger");
          return;
        }
        const parsed = parseJson<{ ok?: boolean; reverted?: string[]; error?: string }>(
          props.client.revertFiles(sid, target),
          { ok: false },
        );
        if (parsed.ok) {
          refresh();
          const count = parsed.reverted?.length ?? target.length;
          toast(
            count > 0
              ? count === 1
                ? t("workspace.toast.reverted_one", { count })
                : t("workspace.toast.reverted_many", { count })
              : t("workspace.toast.nothing_to_revert"),
          );
        } else {
          toast(
            localizeHostMessage(
              parsed.error,
              t("workspace.toast.revert_failed"),
            ),
            undefined,
            "danger",
          );
        }
      },
    });
  };

  const undoAllChanges = () => {
    const current = state();
    if (current.running) {
      toast(t("workspace.toast.revert_wait_model"), undefined, "danger");
      return;
    }
    const checkpoint =
      current.checkpoints.find((item) => item.current) ??
      [...current.checkpoints].reverse().find((item) => !item.reverted) ??
      null;
    const paths = checkpoint?.files.map((file) => file.path) ?? [];
    if (paths.length === 0) {
      toast(t("workspace.toast.no_changed_files"));
      return;
    }
    revertFiles(paths);
  };

  const branchAtTurn = (turn: number) => {
    const sid = state().activeId;
    if (!sid) {
      return;
    }
    if (state().running) {
      toast(t("workspace.toast.revert_wait_model"));
      return;
    }
    if (!props.client.branchSession) {
      toast(t("workspace.toast.branch_unavailable"), undefined, "danger");
      return;
    }
    const parsed = parseJson<{ ok?: boolean; id?: string; message?: string; error?: string }>(
      props.client.branchSession(sid, turn, null),
      { ok: false },
    );
    if (parsed.ok && parsed.id) {
      if (props.client.select(parsed.id)) {
        refresh();
      }
      toast(t("workspace.toast.branched"));
    } else {
      toast(
        localizeHostMessage(
          parsed.error,
          t("workspace.toast.branch_failed"),
        ),
        undefined,
        "danger",
      );
    }
  };

  const requestSuggestion = (turn: number) => {
    const sid = state().activeId;
    if (!sid || !props.client.requestSuggestion) {
      return;
    }
    props.client.requestSuggestion(sid, turn);
  };

  const cancelSuggestion = (turn: number, sessionId?: string | null) => {
    const sid = sessionId ?? state().activeId;
    if (!sid || !props.client.cancelSuggestion) {
      return;
    }
    props.client.cancelSuggestion(sid, turn);
  };

  const suggestion = (): SuggestionRow | null => state().suggestion ?? null;

  effect(() => {
    let dispose: (() => void) | null = null;
    try {
      dispose = Notifications.on("press", (press) => {
        const opened = openNotificationSession(press.id, (sessionId) =>
          props.client.select(sessionId),
        );
        if (opened) {
          notice.set(null);
          refresh();
          focusComposer();
        }
      });
    } catch {
      dispose = null;
    }
    cleanup(() => {
      try {
        dispose?.();
      } catch {
        // Notifications unavailable in this build.
      }
    });
  });

  const model: AppModel = {
    client: props.client,
    state,
    refresh,
    activeId,
    sidebarHidden,
    setSidebarHidden,
    toggleSidebar,
    sidebarFilterOpen,
    sidebarFilter,
    drawer,
    filePreview,
    fileTabs,
    settingsOpen,
    settingsPage,
    paletteOpen,
    findOpen,
    findQuery,
    findIndex,
    terminalOpen,
    terminalCommand,
    composerPanel,
    notice,
    confirmRequest,
    promptRequest,
    rewindState,
    appearance,
    shortcuts,
    settingsInfo,
    lightbox,
    helpOpen,
    notifyEnabled,
    shortcutRecording,
    draft,
    attachments,
    queued,
    composerFocus,
    focusComposer,
    outputs,
    diffs,
    contextViews,
    toast,
    confirm,
    prompt,
    setNotice,
    setAppearance,
    shortcut,
    setShortcut,
    resetShortcuts,
    refreshSettings,
    nextQuestion,
    setNextQuestion,
    progressUpdates,
    setProgressUpdatesScoped,
    setNotify,
    openLightbox,
    closeLightbox,
    updateLightbox,
    openHelp,
    closeHelp,
    selectFileTab,
    closeFileTab,
    runInTerminal,
    openComposerPanel,
    openSettings,
    openDrawer,
    closeDrawer,
    toggleDrawer,
    selectSession,
    newChat,
    selectProject,
    addProject,
    removeProject,
    trustProject,
    renameSession,
    deleteSession,
    archiveSession,
    pinSession,
    send,
    sendMode,
    steerCurrent,
    queueCurrent,
    runShell,
    takeBackQueued,
    cancelRun,
    retryRun,
    appendDraft,
    copyLastReply,
    exportActive,
    attachImages,
    attachPaths,
    removeAttachment,
    clearDraft: clearComposer,
    requestRewind,
    requestLatestRewind,
    cancelRewind: () => rewindState.set(null),
    refreshRewindPreview,
    confirmRewind,
    putBackRewind,
    revertFiles,
    undoAllChanges,
    branchAtTurn,
    suggestion,
    requestSuggestion,
    cancelSuggestion,
  };

  const modalOpen = () =>
    settingsOpen() ||
    paletteOpen() ||
    confirmRequest() !== null ||
    promptRequest() !== null ||
    rewindState() !== null ||
    helpOpen() ||
    lightbox() !== null;

  let lastEscAt = 0;
  effect(() => {
    const bindings: (() => void)[] = [];
    const action = (id: string) => {
      switch (id) {
        case "new":
          newChat();
          break;
        case "switcher":
          paletteOpen.set(true);
          break;
        case "settings":
          openSettings();
          break;
        case "sidebar":
          toggleSidebar();
          break;
        case "terminal":
          terminalOpen.update((open) => !open);
          break;
        case "panel":
          toggleDrawer();
          break;
        case "files":
          openDrawer("files");
          break;
        case "git":
          openDrawer("git");
          break;
        case "tasks":
          openDrawer("activity");
          break;
        case "health":
          openSettings("about");
          break;
        default:
          break;
      }
    };
    bindings.push(
      keymap.bind(
        "escape",
        () => {
          if (shortcutRecording()) {
            shortcutRecording.set(false);
            return;
          }
          if (lightbox() !== null) {
            closeLightbox();
            return;
          }
          if (helpOpen()) {
            helpOpen.set(false);
            return;
          }
          if (paletteOpen()) {
            paletteOpen.set(false);
            return;
          }
          if (settingsOpen()) {
            settingsOpen.set(false);
            return;
          }
          if (confirmRequest() !== null) {
            confirmRequest.set(null);
            return;
          }
          if (promptRequest() !== null) {
            promptRequest.set(null);
            return;
          }
          if (rewindState() !== null) {
            rewindState.set(null);
            return;
          }
          if (findOpen()) {
            findOpen.set(false);
            findQuery.set("");
            return;
          }
          if (drawer() !== null) {
            closeDrawer();
            return;
          }
          if ((state().running && !state().cancelling) || activeShellRunning(state())) {
            lastEscAt = 0;
            cancelRun();
            return;
          }
          const suggestion = state().suggestion;
          if (
            suggestion &&
            suggestion.sessionId === state().activeId &&
            (suggestion.status === "ready" || suggestion.status === "pending") &&
            model.draft().trim().length === 0 &&
            model.attachments().length === 0 &&
            model.nextQuestion()
          ) {
            model.cancelSuggestion(suggestion.turn, suggestion.sessionId);
            lastEscAt = 0;
            focusComposer();
            return;
          }
          const now = Date.now();
          if (now - lastEscAt < 1000) {
            lastEscAt = 0;
            if (model.draft().trim().length > 0 || model.attachments().length > 0) {
              clearComposer();
            } else if (state().activeId && state().events.some((event) => event.kind === "user")) {
              requestLatestRewind();
            }
            focusComposer();
            return;
          }
          lastEscAt = now;
          focusComposer();
        },
        { when: "always" },
      ),
    );
    if (!modalOpen() && !shortcutRecording()) {
      const combos = effectiveShortcuts(shortcuts());
      const seenCombos: Record<string, true> = {};
      for (const [id, combo] of Object.entries(combos)) {
        if (!combo || seenCombos[combo]) {
          continue;
        }
        if (platform.idiom === "terminal" && id === "terminal" && combo === "mod+j") {
          continue;
        }
        seenCombos[combo] = true;
        bindings.push(
          keymap.bind(combo, () => action(id), { when: "always" }),
        );
      }
      bindings.push(
        keymap.bind(
          "mod+f",
          () => {
            findOpen.set(true);
          },
          { when: "always" },
        ),
      );
      bindings.push(
        keymap.bind(
          "mod+/",
          () => {
            openHelp();
          },
          { when: "always" },
        ),
      );
    }
    cleanup(() => {
      for (const unbind of bindings) {
        unbind();
      }
    });
  });

  const dividerWidth = () => (platform.idiom === "terminal" ? 8 : 1);
  const showSidebar = () =>
    !model.sidebarHidden() &&
    !(platform.idiom === "terminal" && windowSize().width < 960);

  return (
    <View
      testID={platform.idiom === "terminal" ? "terminal-shell" : "app-shell"}
      class="flex h-full min-h-0 w-full flex-1 flex-col bg-background text-foreground"
    >
      <WorkspaceResizableGroup
        label={t("workspace.resize.sidebar")}
        step={20}
        width={() => sidebarLiveWidth()}
        enabled={() => showSidebar()}
        onStep={(delta) =>
          setSidebarWidth(
            clampPanelWidth(
              sidebarWidth() + delta,
              SIDEBAR_MIN,
              sidebarMaxEffective(),
            ),
          )
        }
        onEdge={(start) => setSidebarWidth(start ? SIDEBAR_MIN : sidebarMaxEffective())}
        class="min-h-0 min-w-0 w-full flex-1"
      >
        <ResizablePanel
          class="min-h-0 min-w-0 overflow-hidden"
          visible={showSidebar()}
          size={sidebarWidth()}
          minSize={SIDEBAR_MIN}
          maxSize={SIDEBAR_MAX}
          onResize={({ size }) => setSidebarWidth(size)}
        >
          <View
            class="flex h-full min-h-0 min-w-0 w-full"
            onLayout={(event) => {
              const width = event.bounds.size.width;
              if (width > 0 && width !== sidebarLiveWidth()) {
                sidebarLiveWidth.set(width);
              }
            }}
          >
            <SidebarView model={model} />
          </View>
        </ResizablePanel>
        <ResizablePanel
          class="min-h-0 min-w-0 overflow-hidden"
          minSize={280}
          size={Math.max(
            280,
            windowSize().width - (showSidebar() ? sidebarWidth() : 0) - dividerWidth(),
          )}
        >
          <View class="flex h-full min-h-0 min-w-0 w-full flex-col">
            <MainHeader model={model} />
            <If when={model.findOpen()}>
              <FindBar model={model} />
            </If>
            <WorkspaceResizableGroup
              label={t("workspace.resize.side_panel")}
              step={20}
              width={() => drawerLiveWidth()}
              enabled={() => model.drawer() !== null}
              onStep={(delta) =>
                setDrawerWidth(
                  clampPanelWidth(
                    drawerWidth() - delta,
                    drawerMinWidth(),
                    drawerMaxEffective(),
                  ),
                )
              }
              onEdge={(start) =>
                setDrawerWidth(start ? drawerMaxEffective() : drawerMinWidth())
              }
              class="min-h-0 min-w-0 w-full flex-1"
            >
              <ResizablePanel
                class="min-h-0 min-w-0 overflow-hidden"
                minSize={280}
                size={Math.max(
                  280,
                  windowSize().width -
                    (showSidebar() ? sidebarWidth() : 0) -
                    (drawer() !== null ? drawerWidth() + dividerWidth() : 0) -
                    dividerWidth(),
                )}
              >
                <View class="flex h-full min-h-0 min-w-0 w-full flex-col">
                  <TranscriptView model={model} />
                  <ComposerDock model={model} />
                  <TerminalDock model={model} />
                </View>
              </ResizablePanel>
              <ResizablePanel
                class="min-h-0 min-w-0 overflow-hidden"
                visible={model.drawer() !== null}
                size={drawerWidth()}
                minSize={drawerMinWidth()}
                maxSize={drawerMaxWidth()}
                onResize={({ size }) => setDrawerWidth(size)}
              >
                <View
                  class="flex h-full min-h-0 min-w-0 w-full"
                  onLayout={(event) => {
                    const width = event.bounds.size.width;
                    if (width > 0 && width !== drawerLiveWidth()) {
                      drawerLiveWidth.set(width);
                    }
                  }}
                >
                  <SideDrawer model={model} />
                </View>
              </ResizablePanel>
            </WorkspaceResizableGroup>
          </View>
        </ResizablePanel>
      </WorkspaceResizableGroup>
      <SettingsDialog model={model} />
      <QuickSwitcher model={model} />
      <GlobalDialogs model={model} />
      <GlobalHelp model={model} />
      <ImageLightbox model={model} />
      <Toasts model={model} />
    </View>
  );
}

import type { Signal } from "nsh";
import type { ThemeId } from "./theme";
import type {
  AttachmentKindRow,
  ContextView,
  EventRow,
  ImageAttachmentRow,
  PreparedImage,
  RewindPreviewRow,
  SettingsInfoRow,
  Snapshot,
  SuggestionRow,
  ToolDiffView,
  ToolOutputView,
  WorkbenchClient,
} from "./workspace-types";

export type DrawerKind =
  | "changes"
  | "files"
  | "git"
  | "preview"
  | "activity"
  | "context";

export type SettingsPageId =
  | "general"
  | "appearance"
  | "shortcuts"
  | "models"
  | "context"
  | "mcp"
  | "skills"
  | "usage"
  | "workspaces"
  | "trash"
  | "about";

export interface AttachmentDraft {
  key: string;
  kind: AttachmentKindRow;
  name: string;
  path: string;
  mime: string;
  size: number;
  bytes?: number;
  originalBytes?: number;
  resized?: boolean;
  text?: string | null;
  truncated?: boolean;
  image?: PreparedImage | null;
}

export interface QueuedMessage {
  id: number;
  sessionId: string | null;
  text: string;
  attachments: AttachmentDraft[];
  kind?: "message" | "shell";
  share?: boolean;
}

export interface ConfirmRequest {
  title: string;
  body: string;
  details?: string;
  confirmLabel?: string;
  danger?: boolean;
  onConfirm: () => void;
}

export interface PromptRequest {
  title: string;
  body?: string;
  value?: string;
  placeholder?: string;
  confirmLabel?: string;
  multiline?: boolean;
  onConfirm: (value: string) => void;
}

export interface RewindRequest {
  sessionId: string;
  checkpointId: string;
  turn: number;
  messageText: string;
  images: ImageAttachmentRow[];
  title: string;
}

export interface FilePreviewTarget {
  root: "work" | "session";
  path: string;
  name: string;
}

export interface AppearancePrefs {
  themeId: ThemeId;
  scheme: "light" | "dark" | "system";
  size: number;
  density: "comfortable" | "compact";
  fontFamily: string;
  renderScale: number;
}

export interface ImageLightboxItem {
  src: string;
  title: string;
  path?: string | null;
}

export interface LightboxState {
  items: ImageLightboxItem[];
  index: number;
  zoom: number;
  fit: boolean;
}

export interface ComposerPanelRequest {
  target: "model" | "effort";
  seq: number;
}

export interface TerminalCommandRequest {
  command: string;
  name?: string;
  sessionId?: string | null;
  followUps?: { command: string; name?: string }[];
  seq: number;
}

export interface RewindState {
  request: RewindRequest;
  preview: RewindPreviewRow | null;
  loading: boolean;
  error: string | null;
  confirming: boolean;
  overwriteConfirmed: boolean;
  revertFiles: boolean;
}

export interface AppModel {
  client: WorkbenchClient;
  state: () => Snapshot;
  refresh: () => void;
  activeId: () => string | null;

  sidebarHidden: Signal<boolean>;
  setSidebarHidden: (hidden: boolean) => void;
  toggleSidebar: () => void;
  sidebarFilterOpen: Signal<boolean>;
  sidebarFilter: Signal<string>;
  drawer: Signal<DrawerKind | null>;
  filePreview: Signal<FilePreviewTarget | null>;
  settingsOpen: Signal<boolean>;
  settingsPage: Signal<SettingsPageId>;
  paletteOpen: Signal<boolean>;
  findOpen: Signal<boolean>;
  findQuery: Signal<string>;
  findIndex: Signal<number>;
  terminalOpen: Signal<boolean>;
  notice: Signal<string | null>;
  confirmRequest: Signal<ConfirmRequest | null>;
  promptRequest: Signal<PromptRequest | null>;
  rewindState: Signal<RewindState | null>;
  appearance: Signal<AppearancePrefs>;
  shortcuts: Signal<Record<string, string>>;
  settingsInfo: Signal<SettingsInfoRow | null>;
  lightbox: Signal<LightboxState | null>;
  helpOpen: Signal<boolean>;
  fileTabs: Signal<FilePreviewTarget[]>;
  terminalCommand: Signal<TerminalCommandRequest | null>;
  composerPanel: Signal<ComposerPanelRequest | null>;
  notifyEnabled: Signal<boolean>;
  shortcutRecording: Signal<boolean>;

  draft: Signal<string>;
  attachments: Signal<AttachmentDraft[]>;
  queued: Signal<QueuedMessage[]>;
  composerFocus: Signal<number>;
  focusComposer: () => void;

  outputs: Signal<Record<string, ToolOutputView>>;
  diffs: Signal<Record<string, ToolDiffView>>;
  contextViews: Signal<Record<string, ContextView>>;

  toast: (
    message: string,
    action?: { label: string; run: () => void },
    tone?: "default" | "danger",
  ) => void;
  confirm: (request: ConfirmRequest) => void;
  prompt: (request: PromptRequest) => void;
  setNotice: (text: string | null) => void;
  setAppearance: (prefs: AppearancePrefs) => void;
  shortcut: (id: string) => string;
  setShortcut: (id: string, combo: string | null) => void;
  resetShortcuts: () => void;
  refreshSettings: () => void;
  nextQuestion: () => boolean;
  setNextQuestion: (enabled: boolean, scope: "defaults" | "current") => void;
  progressUpdates: () => boolean;
  setProgressUpdatesScoped: (enabled: boolean, scope: "defaults" | "current") => void;
  setNotify: (enabled: boolean) => Promise<boolean>;
  openLightbox: (items: ImageLightboxItem[], index: number) => void;
  closeLightbox: () => void;
  updateLightbox: (patch: Partial<LightboxState>) => void;
  openHelp: () => void;
  closeHelp: () => void;
  selectFileTab: (target: FilePreviewTarget) => void;
  closeFileTab: (target: FilePreviewTarget) => void;
  runInTerminal: (command: string, name?: string) => void;
  openComposerPanel: (target: "model" | "effort") => void;

  openSettings: (page?: SettingsPageId) => void;
  openDrawer: (kind: DrawerKind, file?: FilePreviewTarget | null) => void;
  closeDrawer: () => void;
  toggleDrawer: (kind?: DrawerKind) => void;

  selectSession: (id: string) => void;
  newChat: (cwd?: string) => void;
  selectProject: (cwd: string) => void;
  addProject: (path?: string) => Promise<void>;
  removeProject: (cwd: string) => void;
  trustProject: (path: string) => void;
  renameSession: (id: string, title: string) => boolean;
  deleteSession: (id: string) => void;
  archiveSession: (id: string, archived: boolean) => void;
  pinSession: (id: string, pinned: boolean) => void;

  send: () => boolean;
  sendMode: (mode: "steer" | "queue") => boolean;
  steerCurrent: () => boolean;
  queueCurrent: () => boolean;
  runShell: (command: string, share: boolean) => boolean;
  takeBackQueued: (id: number) => void;
  cancelRun: (sessionId?: string) => void;
  retryRun: () => void;
  appendDraft: (text: string) => void;
  copyLastReply: (index?: number, codeOnly?: boolean) => void;
  exportActive: (format?: "md" | "html", destination?: string) => void;
  attachImages: (paths?: string[]) => Promise<void>;
  attachPaths: (paths: string[]) => Promise<void>;
  removeAttachment: (key: string) => void;
  clearDraft: () => void;

  requestRewind: (event: EventRow) => void;
  requestLatestRewind: () => void;
  cancelRewind: () => void;
  refreshRewindPreview: () => void;
  confirmRewind: (overwriteConfirmed: boolean, revertFiles?: boolean) => void;
  putBackRewind: () => void;
  revertFiles: (paths: string[]) => void;
  undoAllChanges: () => void;
  branchAtTurn: (turn: number) => void;
  suggestion: () => SuggestionRow | null;
  requestSuggestion: (turn: number) => void;
  cancelSuggestion: (turn: number, sessionId?: string | null) => void;
}

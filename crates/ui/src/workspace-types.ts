export interface FileChangeRow {
  path: string;
  status: "added" | "modified" | "deleted";
  added: number;
  removed: number;
  binary: boolean;
}

export interface ImageAttachmentRow {
  name: string;
  mime: string;
  bytes: number;
  originalBytes: number;
  resized: boolean;
  dataUrl?: string | null;
}

export interface PreparedImage {
  name: string;
  path: string;
  mime: string;
  bytes: number;
  originalBytes: number;
  width: number;
  height: number;
  resized: boolean;
  dataUrl?: string | null;
}

export interface EventRow {
  kind: "user" | "assistant" | "thinking" | "tool" | "note" | "cancelled";
  turn?: number | null;
  text: string;
  images: ImageAttachmentRow[];
  streaming: boolean;
  callId: string;
  command: string;
  description: string;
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
  cancelling?: boolean;
  cwd: string;
  branch: string;
  archived: boolean;
  pinned?: boolean;
  noProject?: boolean;
}

export interface ProjectRow {
  cwd: string;
  name: string;
  root: string;
  branch: string;
  trusted: boolean;
  exists: boolean;
  sessions: SessionRow[];
  archivedCount?: number;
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
  models?: string[];
  reasoningEffort?: string | null;
  contextWindow?: number | null;
  maxOutputTokens?: number | null;
  requestTimeoutS?: number | null;
  streamTimeoutS?: number | null;
  streamIdleTimeoutMs?: number | null;
  requestMaxRetries?: number | null;
  streamMaxRetries?: number | null;
  headers?: Record<string, string>;
  requestExtra?: unknown;
}

export interface SkillRow {
  name: string;
  description: string;
  path: string;
  scope: string;
  modelInvocation: boolean;
  content?: string;
}

export interface ModelInfo {
  id: string;
  display_name?: string | null;
  context_window?: number | null;
  reasoning_efforts?: string[] | null;
}

export interface ModelCatalog {
  connection: string;
  loading: boolean;
  models: ModelInfo[];
  error: string | null;
}

export interface PendingModelRow {
  connection: string;
  model: string;
  reasoningEffort: string | null;
}

export interface ModelProbe {
  key: string;
  request: number;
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

export interface ApprovalOptionRow {
  id: string;
  label: string;
  action: "allow_once" | "allow_session" | "allow_always" | "deny";
  disabled: boolean;
  reason: string | null;
}

export interface ApprovalNoteRow {
  label: string;
  placeholder: string | null;
  required: boolean;
}

export interface ApprovalRequestRow {
  id: string;
  kind: "command" | "file_write" | "external_read" | "network" | "mcp" | "other";
  title: string;
  body: string;
  tool: string;
  command: string | null;
  paths: string[];
  preview: string;
  risk: "low" | "medium" | "high" | "critical";
  riskLabel: string | null;
  defaultOptionId: string | null;
  options: ApprovalOptionRow[];
  note: ApprovalNoteRow | null;
  expiresAt: string | null;
}

export interface ApprovalResolutionRow {
  outcome: "allowed_once" | "allowed_session" | "allowed_always" | "denied" | "expired" | "cancelled";
  optionId: string | null;
  note: string | null;
}

export interface ApprovalRow {
  request: ApprovalRequestRow;
  resolution: ApprovalResolutionRow | null;
}

export type QuestionKindRow = "single_select" | "multi_select" | "boolean" | "text";

export interface QuestionOptionRow {
  id: string;
  label: string;
  description: string | null;
  disabled: boolean;
  disabledReason: string | null;
}

export interface QuestionPromptRow {
  id: string;
  kind: QuestionKindRow;
  prompt: string;
  description: string | null;
  required: boolean;
  options: QuestionOptionRow[];
  allowOther: boolean;
  otherLabel: string | null;
  minSelections: number | null;
  maxSelections: number | null;
  placeholder: string | null;
}

export interface QuestionRequestRow {
  id: string;
  title: string;
  description: string | null;
  questions: QuestionPromptRow[];
  allowSkip: boolean;
  submitLabel: string | null;
  expiresAt: string | null;
}

export interface QuestionAnswerRow {
  questionId: string;
  selected: string[];
  text: string | null;
  boolean: boolean | null;
  other: string | null;
  skipped: boolean;
}

export interface QuestionResponseRow {
  outcome: "answered" | "skipped" | "cancelled";
  answers: QuestionAnswerRow[];
}

export interface QuestionRow {
  request: QuestionRequestRow;
  response: QuestionResponseRow | null;
}

export interface TaskItemRow {
  id: string;
  title: string;
  detail: string | null;
  status: "pending" | "in_progress" | "completed" | "blocked";
  blockedReason: string | null;
  callId: string | null;
  outputPath: string | null;
}

export interface TaskListRow {
  id: string;
  title: string;
  items: TaskItemRow[];
}

export interface PlanFileRow {
  path: string;
  action: "create" | "modify" | "delete";
  added: number;
  removed: number;
  binary: boolean;
}

export interface PlanRevisionRow {
  number: number;
  addedItemIds: string[];
  changedItemIds: string[];
  removedItemIds: string[];
}

export interface PlanRow {
  id: string;
  goal: string;
  summary: string | null;
  status: "draft" | "awaiting_confirmation" | "confirmed" | "executing" | "completed" | "cancelled";
  tasks: TaskListRow;
  files: PlanFileRow[];
  revision: PlanRevisionRow;
}

export interface ContextBreakdownRow {
  systemTokens: number;
  toolSchemaTokens: number;
  toolResultTokens: number;
  messageTokens: number;
  imageTokens?: number;
}

export interface ContextDetailsRow {
  estimatedTokens: number;
  breakdown: ContextBreakdownRow;
  freeTokens: number | null;
  cacheReadTokens: number;
  compactionThresholdTokens: number | null;
  manualCompactionAvailable: boolean;
  tokensSource?: "provider_usage" | "estimated";
}

export interface CheckpointStepRow {
  step: number;
  callId: string;
  patchPath: string;
}

export interface CheckpointFileRow {
  step: number;
  path: string;
  status: "added" | "modified" | "deleted";
  added: number;
  removed: number;
  binary: boolean;
}

export interface CheckpointRow {
  id: string;
  turn: number;
  title: string;
  createdAt: string;
  turnStatus: string;
  steps: CheckpointStepRow[];
  files: CheckpointFileRow[];
  fileCount: number;
  contextAvailable?: boolean;
  reverted: boolean;
  current: boolean;
}

export interface ReconnectRow {
  phase: "disconnected" | "reconnecting" | "recovered" | "failed" | "cancelled";
  stage: "request" | "stream";
  attempt: number;
  maxAttempts: number;
  delayMs: number;
  message: string;
  resumesTurn: boolean;
  canRetryNow: boolean;
  canCancel: boolean;
}

export type GitActionRow = "fetch" | "pull" | "push" | "stash" | "stash-pop";

export interface GitStatusRow {
  available: boolean;
  reason: string | null;
  isRepo: boolean;
  root: string | null;
  branch: string | null;
  detached: boolean;
  head: string | null;
  ahead: number;
  behind: number;
  dirty: boolean;
  stagedCount: number;
  unstagedCount: number;
  untrackedCount: number;
  conflictCount: number;
  hasRemote: boolean;
  remote: string | null;
  remoteUrl: string | null;
  upstream: string | null;
  canFastForwardPull: boolean | null;
  pullReason: string | null;
  stashCount: number;
}

export interface CommitInfoRow {
  hash: string;
  shortHash: string;
  subject: string;
  author: string;
  timestamp: string | null;
}

export interface CommitSummaryRow {
  available: boolean;
  reason: string | null;
  isRepo: boolean;
  stagedCount: number;
  unstagedCount: number;
  untrackedCount: number;
  additions: number;
  deletions: number;
  binaryCount: number;
  conflict: boolean;
  canCommit: boolean;
  commitReason: string | null;
  canUndo: boolean;
  undoExpired: boolean;
  undoReason: string | null;
  lastCommit: CommitInfoRow | null;
}

export interface WorktreeInfoRow {
  path: string;
  shortPath: string | null;
  head: string | null;
  branch: string | null;
  bare: boolean;
  detached: boolean;
  locked: boolean;
  lockReason: string | null;
  prunable: boolean;
  prunableReason: string | null;
  isMain: boolean;
  isCurrent: boolean;
  dirty: boolean | null;
  dirtyReason: string | null;
  runningSessions: number;
  canMerge: boolean;
  mergeReason: string | null;
  canRemove: boolean;
  removeReason: string | null;
}

export interface WorktreeListRow {
  available: boolean;
  reason: string | null;
  repositoryRoot: string | null;
  mainPath: string | null;
  currentPath: string | null;
  worktrees: WorktreeInfoRow[];
}

export type ReviewMergeableRow = "mergeable" | "conflict" | "checking" | "unknown";
export type ReviewChecksStateRow = "passed" | "failed" | "running" | "none";

export interface ReviewChecksRow {
  state: ReviewChecksStateRow;
  passed: number;
  total: number;
  failedName: string | null;
}

export interface ReviewInfoRow {
  number: number;
  title: string;
  author: string;
  headBranch: string;
  baseBranch: string;
  additions: number;
  deletions: number;
  mergeable: ReviewMergeableRow;
  mergeStateStatus: string | null;
  checks: ReviewChecksRow;
  url: string | null;
  state: string;
  draft: boolean;
  reviewDecision: string | null;
  reviewers: string[];
}

export interface ReviewStatusRow {
  available: boolean;
  reason: string | null;
  noPrReason: string | null;
  repository: string | null;
  pr: ReviewInfoRow | null;
}

export interface ReviewStateRow {
  loading: boolean;
  cwd: string;
  status: ReviewStatusRow;
  error: string | null;
}

export type PermissionEffectRow = "allow" | "ask" | "deny";

export interface ToolPermissionRow {
  tool: string;
  label: string;
  dangerous: boolean;
  effect: PermissionEffectRow;
  locked: boolean;
  lockedReason: string | null;
}

export interface PermissionMatrixRow {
  available: boolean;
  reason: string | null;
  rows: ToolPermissionRow[];
}

export interface RecoverySummaryItemRow {
  label: string;
  value: string;
}

export interface RecoveryIssueRow {
  kind: string;
  sessionId: string | null;
  path: string;
  summary: string;
  backupAvailable: boolean;
  backupReason: string | null;
}

export interface RecoveryStatusRow {
  available: boolean;
  reason: string | null;
  needsRecovery: boolean;
  state: "idle" | "recovering" | "recovered" | "failed" | "exporting";
  tone: "warning" | "danger" | null;
  title: string;
  detail: string;
  summary: RecoverySummaryItemRow[];
  backupAvailable: boolean;
  backupReason: string | null;
  backupPath: string | null;
  configBackupAvailable: boolean;
  configBackupPath: string | null;
  dataDirAvailable: boolean;
  diagnosticsAvailable: boolean;
  recoveredLabel: string | null;
  error: string | null;
  issues: RecoveryIssueRow[];
}

export interface HighlightReleaseRow {
  id: string | null;
  version: string;
  title: string;
  body: string;
  icon: string | null;
  imageSrc: string | null;
}

export interface HighlightsStatusRow {
  available: boolean;
  reason: string | null;
  currentVersion: string;
  source: string | null;
  releases: HighlightReleaseRow[];
  hiddenVersions: string[];
  hideCurrent: boolean;
}

export interface InboxMessageRow {
  id: string;
  sessionId: string;
  sender: string;
  body: string;
  time: string;
  unread: boolean;
  kind: "assistant" | "needs_input" | "error";
  eventSeq: number;
}

export interface InboxStatusRow {
  available: boolean;
  reason: string | null;
  unreadCount: number;
  messages: InboxMessageRow[];
}

export interface UsageSummaryRow {
  available: boolean;
  reason: string | null;
  sessionId: string | null;
  model: string | null;
  userTurns: number;
  inputTokens: number;
  outputTokens: number;
  cachedTokens: number;
  cacheHitPercent: number | null;
  costUsd: number | null;
  contextTokens: number;
  contextWindow: number | null;
  lastElapsedMs: number;
  maxCostUsd: number | null;
}

export type UsageLimitStateRow =
  | "available"
  | "near"
  | "exhausted"
  | "waiting"
  | "resumed"
  | "unsupported";

export interface UsageLimitRow {
  available: boolean;
  reason: string | null;
  state: UsageLimitStateRow;
  source: string | null;
  modelLabel: string | null;
  costUsd: number | null;
  limitUsd: number | null;
  remainingUsd: number | null;
  remainingLabel: string | null;
  remainingPercent: number | null;
  resetAt: string | null;
  remainingSeconds: number | null;
  autoResumeSupported: boolean;
  autoResumeReason: string | null;
  canSwitchModel: boolean;
  switchModelReason: string | null;
  extraTimeSupported: boolean;
  message: string | null;
}

export interface TurnStatsRow {
  available: boolean;
  reason: string | null;
  state: "running" | "done" | "cancelled" | "failed";
  elapsedMs: number | null;
  steps: number | null;
  failedSteps: number | null;
  inputTokens: number | null;
  outputTokens: number | null;
  cacheHitPercent: number | null;
  costUsd: number | null;
  testsPassed: number | null;
  testsFailed: number | null;
  toolCalls: number | null;
  hasData: boolean;
}

export interface RecapStatusRow {
  available: boolean;
  reason: string | null;
  eligible: boolean;
  state: "generating" | "ready" | "read" | "unavailable";
  agoLabel: string;
  summary: string;
  detail: string | null;
  notificationWake: boolean;
  regenerating: boolean;
  userTurns: number;
  requiredTurns: number;
}

export interface Snapshot {
  revision: number;
  loading: boolean;
  error: string | null;
  busy: boolean;
  running: boolean;
  cancelling: boolean;
  sessions: SessionRow[];
  conversations: SessionRow[];
  attentionSessions?: SessionRow[];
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
  skills: SkillRow[];
  models: ModelCatalog;
  modelCatalogs: Record<string, ModelCatalog>;
  pending: PendingModelRow | null;
  modelProbes: Record<string, ModelProbe>;
  oauth: OAuthState;
  retryText: string | null;
  title: string;
  model: string;
  status: string;
  contextTokens: number;
  contextWindow?: number | null;
  costUsd: number | null;
  approvalPolicy: string;
  reasoningEffort: string | null;
  reasoningEfforts: string[];
  approvals: ApprovalRow[];
  questions: QuestionRow[];
  tasks: TaskListRow | null;
  plans: PlanRow[];
  contextDetails: ContextDetailsRow | null;
  checkpoints: CheckpointRow[];
  reconnect: ReconnectRow | null;
  events: EventRow[];
  git: GitStatusRow;
  commit: CommitSummaryRow;
  worktrees: WorktreeListRow;
  review: ReviewStateRow;
  toolPermissions: PermissionMatrixRow;
  recovery: RecoveryStatusRow;
  highlights: HighlightsStatusRow;
  inbox: InboxStatusRow;
  usage: UsageSummaryRow;
  usageLimit: UsageLimitRow;
  turnStats: TurnStatsRow;
  recap: RecapStatusRow;
  suggestion?: SuggestionRow | null;
  shellRunning?: ShellRunningRow | null;
}

export interface SuggestionRow {
  sessionId: string;
  turn: number;
  status: "idle" | "pending" | "ready" | "failed" | "cancelled";
  text: string;
  error?: string | null;
}

export interface ShellRunningRow {
  sessionId: string;
  command: string;
  share: boolean;
}

export interface UsageHistoryItemRow {
  id: string;
  title: string;
  updatedAt: string;
  connection: string;
  provider: string;
  model: string;
  inputTokens: number;
  outputTokens: number;
  cachedTokens: number;
  costUsd: number | null;
  costKnown: boolean;
  userTurns: number;
}

export interface UsageHistoryRow {
  ok: boolean;
  items: UsageHistoryItemRow[];
  error?: string;
}

export interface McpServerRow {
  name: string;
  target: string;
}

export interface McpToolRow {
  name: string;
  description: string;
}

export interface ProjectScriptRow {
  name: string;
  command: string;
  setup: boolean;
}

export interface UserCommandRow {
  name: string;
  description: string;
  body: string;
  kind: string;
}

export interface ConnectionConfigRow {
  provider: string;
  apiBase: string;
  model: string;
  apiKeyEnv?: string | null;
  reasoningEffort?: string | null;
  maxOutputTokens?: number | null;
  requestTimeoutS?: number | null;
  streamTimeoutS?: number | null;
  streamIdleTimeoutMs?: number | null;
  contextWindow?: number | null;
  requestMaxRetries?: number | null;
  streamMaxRetries?: number | null;
  headers?: Record<string, string>;
  requestExtra?: unknown;
  models?: string[];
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

export interface RewindFileRow {
  path: string;
  status: "restore" | "delete" | "preserve" | "overwrite";
  added: number;
  removed: number;
  binary: boolean;
  detail: string;
}

export interface RewindPreviewRow {
  sessionId: string;
  checkpointId: string;
  turn: number;
  checkpointIds: string[];
  stepIds: number[];
  files: RewindFileRow[];
  canRewind: boolean;
  overwriteCount: number;
  reason: string | null;
  contextAvailable: boolean;
}

export interface RewindResultRow {
  sessionId: string;
  checkpointId: string;
  turn: number;
  revertedCheckpointIds: string[];
  restoredContext: boolean;
  overwriteApplied: boolean;
}

export interface ActionResult {
  ok: boolean;
  id?: string;
  title?: string;
  cancelled?: boolean;
  error?: string;
  code?: string;
  details?: { paths?: string[] } | null;
  message?: string;
  cwd?: string;
  root?: string;
  trusted?: boolean;
  exists?: boolean;
  branch?: string | null;
  paths?: string[];
  image?: PreparedImage;
  path?: string;
  filename?: string;
}

export interface DirInfo {
  cwd: string;
  root: string;
  branch: string;
  trusted: boolean;
  exists: boolean;
}

export interface SearchHitRow {
  id: string;
  title: string;
  cwd: string;
  project: string;
  archived: boolean;
  updatedAt: string;
  line: string;
}

export interface SearchProjectRow {
  cwd: string;
  name: string;
  exists: boolean;
  count: number;
}

export interface SearchResultsRow {
  ok: boolean;
  query: string;
  hits: SearchHitRow[];
  projects: SearchProjectRow[];
  error?: string;
}

export interface FileEntryRow {
  name: string;
  path: string;
  relative: string;
  directory: boolean;
  size: number;
  modified: string | null;
}

export interface FileBrowseRow {
  ok: boolean;
  root: "work" | "session";
  rootPath: string;
  folder: string;
  relative: string;
  items: FileEntryRow[];
  cut?: boolean;
  error?: string;
}

export interface FileContentRow {
  ok: boolean;
  root: "work" | "session";
  path: string;
  absPath: string;
  name: string;
  kind: "text" | "markdown" | "image" | "html" | "pdf" | "binary" | "csv";
  size: number;
  mime: string;
  content?: string | null;
  dataUrl?: string | null;
  rows?: string[][];
  cut?: boolean;
  truncated?: boolean;
  error?: string;
}

export type AttachmentKindRow = "image" | "text" | "file";

export interface AttachmentInspectRow {
  ok: boolean;
  attachment?: {
    name: string;
    path: string;
    mime: string;
    kind: AttachmentKindRow;
    size: number;
    text?: string | null;
    truncated?: boolean;
    chars?: number;
  };
  error?: string;
}

export interface TrashEntryRow {
  id: string;
  title: string;
  cwd: string;
  deletedAt: string | null;
}

export interface WorkspaceOwnerRow {
  id: string;
  title: string;
  trashed: boolean;
  archived: boolean;
  noProject: boolean;
}

export interface WorkspaceRow {
  id: string;
  path: string;
  bytes: number;
  files: number;
  partial: boolean;
  owners: WorkspaceOwnerRow[];
  removable: boolean;
  removeReason: string | null;
  canMove: boolean;
  moveReason: string | null;
}

export interface WorkspaceInventoryResult {
  ok?: boolean;
  items?: WorkspaceRow[];
  totalBytes?: number;
  error?: string;
}

export interface WorkspaceTransferResult {
  ok: boolean;
  id?: string;
  path?: string;
  originalKept?: boolean;
  moved?: boolean;
  message?: string;
  error?: string;
}

export interface ServiceHealthRow {
  ok: boolean;
  version?: string;
  dataDir?: string;
  configPath?: string;
  configValid?: boolean;
  configError?: string | null;
  sessionCount?: number;
  trashedCount?: number;
  workspaceCount?: number;
  workspaceBytes?: number;
  workspaceFiles?: number;
  storageBytes?: number;
  storageFiles?: number;
  storagePartial?: boolean;
  diskFreeBytes?: number | null;
  diskTotalBytes?: number | null;
  gitAvailable?: boolean;
  gitRepo?: string | null;
  gitBranch?: string | null;
  gitDirty?: boolean | null;
  mcpServerCount?: number;
  recoveryNeeded?: boolean;
  terminals?: number;
  server?: {
    version?: string;
    started?: number;
    status?: string;
    busy?: boolean;
    runningSession?: string | null;
    shellRunning?: boolean;
    connections?: number;
    subscribers?: number;
    clients?: number;
  };
  error?: string;
}

export interface SettingsInfoRow {
  ok: boolean;
  approvalPolicy: string;
  progressUpdates: boolean;
  maxCostUsd: number | null;
  defaultConnection: string | null;
  defaultModel: string | null;
  dataDir: string;
  configPath: string;
  sessionsPath: string;
  trashPath: string;
  home: string;
  bashTimeoutS?: number | null;
  requestMaxRetries?: number | null;
  streamMaxRetries?: number | null;
  streamIdleTimeoutMs?: number | null;
  retryBudgetS?: number | null;
  unboundedConnectionRetries?: boolean | null;
  shellEnvironmentPolicy?: unknown;
  error?: string;
}

export interface GitFileRow {
  path: string;
  index: string;
  worktree: string;
  staged: boolean;
  unstaged: boolean;
  untracked: boolean;
  added: number;
  removed: number;
  binary: boolean;
}

export interface GitLogEntryRow {
  hash: string;
  shortHash: string;
  subject: string;
  author: string;
  date: string;
}

export interface GitCommitFileRow {
  path: string;
  added: number;
  removed: number;
  binary: boolean;
}

export interface GitCommitDetailRow {
  ok?: boolean;
  error?: string;
  hash: string;
  shortHash: string;
  subject: string;
  author: string;
  date: string;
  files: GitCommitFileRow[];
  patch: string;
  nextOffset: number;
  eof: boolean;
  size: number;
}

export interface PullRequestResultRow {
  ok?: boolean;
  error?: string;
  url: string | null;
  created: boolean;
  output: string;
}

export interface GitBranchRow {
  name: string;
  current: boolean;
  merged: boolean;
}

export interface TerminalExitRow {
  code: number | null;
  signal: number | null;
}

export interface TerminalInfoRow {
  id: string;
  sessionId: string;
  name: string;
  cwd: string;
  cols: number;
  rows: number;
  started: number;
  running: boolean;
  exit: TerminalExitRow | null;
}

export interface TerminalReadRow extends TerminalInfoRow {
  output: string;
  cursor: number;
  reset: boolean;
}

export interface WorkbenchClient {
  refresh(): string;
  subscribe?(listener: (message: string) => void): boolean;
  unsubscribe?(): boolean;
  setUiPreference?(key: string, value: string | null): string;
  getUiPreferences?(): string;
  getDrafts?(): string;
  setDraft?(key: string, text: string, attachmentsJson: string, seq: number): string;
  select(id: string): boolean;
  newChat(cwd: string): boolean;
  createSession?(cwd: string): string;
  addProject(path: string): string;
  selectProject(cwd: string): string;
  forgetProject(cwd: string): string;
  chooseFolder(initial: string): string | Promise<string>;
  setAllSessions(enabled: boolean): boolean;
  setArchivedView(enabled: boolean): boolean;
  inspectDir(path: string): string;
  trustProject(path: string): string;
  send(text: string, images: string[]): boolean;
  inspectImage(path: string): string;
  chooseImages(initial: string): string | Promise<string>;
  chooseSavePath?(
    fileName: string,
    title: string,
    buttonLabel: string,
    initial: string,
  ): string | Promise<string>;
  retry(): boolean;
  cancel(): boolean;
  cancelSession?(sessionId: string): boolean;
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
  loadConnectionModels?(connection: string): boolean;
  probeModels(key: string, draftJson: string): string;
  saveApiKey(service: string, key: string): string;
  setDefaultConnection(connection: string): string;
  saveCustomConnection(name: string, apiBase: string, apiKeyEnv: string): string;
  signOut(service: string): string;
  selectModel(connection: string, model: string): string;
  applyModelEffort(
    connection: string,
    model: string,
    effort: string | null,
    clampPrevious: boolean,
  ): string;
  setDefaultModel(connection: string, model: string): string;
  startOauth(noBrowser: boolean): boolean;
  resolveApproval(
    sessionId: string,
    requestId: string,
    optionId: string,
    note: string | null,
  ): string;
  resolveQuestion(sessionId: string, responseJson: string): string;
  previewRevert(sessionId: string, step: number): string;
  revertStep(sessionId: string, step: number): string;
  previewRewindToCheckpoint(sessionId: string, checkpointId: string): string;
  rewindToCheckpoint(
    sessionId: string,
    checkpointId: string,
    overwriteConfirmed: boolean,
  ): string;
  rewindToTurn(sessionId: string, turn: number, overwriteConfirmed: boolean): string;
  rewindToCheckpointMode?(
    sessionId: string,
    checkpointId: string,
    overwriteConfirmed: boolean,
    revertFiles: boolean,
  ): string;
  rewindToTurnMode?(
    sessionId: string,
    turn: number,
    overwriteConfirmed: boolean,
    revertFiles: boolean,
  ): string;
  putBackRewind?(sessionId: string): string;
  revertFiles?(sessionId: string, paths: string[]): string;
  branchSession?(sessionId: string, turn: number, name: string | null): string;
  searchFiles?(cwd: string, query: string): string;
  runShell?(sessionId: string, command: string, share: boolean): boolean;
  steer?(text: string, images: string[]): boolean;
  requestSuggestion?(sessionId: string, turn: number): boolean;
  cancelSuggestion?(sessionId: string, turn: number): boolean;
  saveSkill?(name: string, text: string, replace: boolean): string;
  removeSkill?(path: string): string;
  usageHistory?(): string;
  saveConnection?(
    name: string,
    configJson: string,
    apiKey: string | null,
    removeKey: boolean,
    makeDefault: boolean,
  ): string;
  deleteConnection?(name: string, confirm: boolean): string;
  setConnectionModels?(name: string, models: string[]): string;
  setAdvanced?(valuesJson: string): string;
  setSessionProgressUpdates?(sessionId: string, enabled: boolean | null): string;
  getMcpServers?(): string;
  addMcpServer?(name: string, target: string, pairs: string, replace: boolean): string;
  removeMcpServer?(name: string): string;
  checkMcpServer?(name: string): string;
  getProjectScripts?(cwd: string): string;
  saveProjectScripts?(cwd: string, itemsJson: string): string;
  getCommands?(cwd: string): string;
  setApprovalPolicy(policy: string): string;
  gitAction(cwd: string, action: GitActionRow): string;
  commit(cwd: string, message: string): string;
  unstage(cwd: string, paths: string[]): string;
  undoCommit(cwd: string): string;
  createWorktree(cwd: string, branch: string, path: string | null): string;
  mergeWorktree(cwd: string, worktreePath: string): string;
  removeWorktree(cwd: string, worktreePath: string): string;
  loadReview(cwd: string): boolean;
  setToolPermission(tool: string, effect: PermissionEffectRow): string;
  markMessageRead(sessionId: string): string;
  recoverFromBackup(): string;
  resetConfig(): string;
  exportDiagnostics(): string;
  openDataDir(): boolean;
  setHighlightsHidden(version: string, hidden: boolean): string;
  setSessionPinned?(id: string, pinned: boolean): boolean;
  searchSessions?(query: string): string;
  exportSession?(id: string, format: string, destination: string | null): string;
  browseFiles?(root: "work" | "session", path: string): string;
  readFile?(root: "work" | "session", path: string): string;
  inspectAttachment?(path: string): string;
  stageAttachment?(name: string, dataBase64: string): string;
  discardAttachment?(path: string): string;
  fileAction?(root: "work" | "session", path: string, action: string, editor: string | null, line?: number | null): string;
  saveFileAs?(root: "work" | "session", path: string, destination: string): string;
  promoteWorkspace?(sessionId: string, destination: string, moveFiles: boolean): string;
  listTrash?(): string;
  restoreTrash?(id: string): string;
  purgeTrash?(id: string): string;
  workspaceInventory?(): string;
  removeWorkspace?(id: string, confirm: string): string;
  transferWorkspace?(
    id: string,
    destination: string,
    mode: "copy" | "move",
    confirmMove: boolean,
  ): string;
  serviceHealth?(): string;
  getSettings?(): string;
  setProgressUpdates?(enabled: boolean): string;
  setMaxCostUsd?(value: number | null): string;
  setReasoningEffort?(effort: string | null): string;
  gitFiles?(cwd: string): string;
  gitDiff?(cwd: string, path: string, staged: boolean): string;
  stagePaths?(cwd: string, paths: string[]): string;
  discardPaths?(cwd: string, paths: string[], confirmed: boolean): string;
  gitLog?(cwd: string, limit: number): string;
  gitCommit?(cwd: string, revision: string, offset: number, limit: number): string;
  createPr?(cwd: string, title: string, body: string): string;
  gitBranches?(cwd: string): string;
  gitBranchAction?(cwd: string, action: string, branch: string): string;
  gitRemotes?(cwd: string): string;
  gitRemoteAction?(cwd: string, action: string, name: string, url: string | null): string;
  terminalList?(sessionId: string): string;
  terminalStart?(
    sessionId: string,
    cols: number,
    rows: number,
    command?: string | null,
    name?: string | null,
  ): string;
  terminalRead?(sessionId: string, id: string, after: number): string;
  terminalWrite?(sessionId: string, id: string, data: string): string;
  terminalResize?(sessionId: string, id: string, cols: number, rows: number): boolean;
  terminalClose?(sessionId: string, id: string): boolean;
  terminalCloseSession?(sessionId: string): boolean;
}

export interface ToolOutputView {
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

export interface ToolDiffView {
  expanded: boolean;
  loaded: boolean;
  loading: boolean;
  text: string;
  eof: boolean;
  size: number;
  tall: boolean;
  loadError: string | null;
  parseError: string | null;
  openState: "idle" | "opened" | "failed";
}

export interface ContextView {
  loading: boolean;
  loaded: boolean;
  path: string;
  text: string;
  nextOffset: number;
  eof: boolean;
  size: number;
  error: string | null;
}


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

export interface SkillRow {
  name: string;
  description: string;
  path: string;
  scope: string;
  modelInvocation: boolean;
}

export interface ModelInfo {
  id: string;
  display_name?: string | null;
  context_window?: number | null;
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
}

export interface ContextDetailsRow {
  estimatedTokens: number;
  breakdown: ContextBreakdownRow;
  freeTokens: number | null;
  cacheReadTokens: number;
  compactionThresholdTokens: number | null;
  manualCompactionAvailable: boolean;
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

export type GitActionRow = "fetch" | "pull" | "push" | "stash";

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
  send(text: string, images: string[]): boolean;
  inspectImage(path: string): string;
  chooseImages(initial: string): string | Promise<string>;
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


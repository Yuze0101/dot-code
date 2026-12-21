import {
  Clipboard,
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
  BranchSelector,
  CheckpointActions,
  CheckpointTimeline,
  HighlightsDialog,
  PlanCard,
  ProviderNotice,
  RecoveryCard,
  SettingsWindow,
  TurnDoneToast,
  TurnStatsRow,
  UndoPreviewDialog,
  UsageLimitBanner,
  type CheckpointActionState,
  type CheckpointTimelineItem,
  type ProviderNoticeView,
  type RecoveryState,
  type RecoveryView,
  type SettingsApplyResult,
  type SettingsColorScheme,
  type SettingsPage,
  type SettingsShortcut,
  type SettingsSnapshot,
  type TurnDoneNotice,
  type UndoPreviewView,
  type UsageLimitView,
} from "./components";
import {
  DIFF_FULL_CHUNK_BYTES,
  formatTokens,
  parseActionResult,
  parseDirInfo,
  parseOutputChunk,
  parseSnapshot,
} from "./workspace-state";
import type {
  ActionResult,
  CheckpointRow,
  DirInfo,
  EventRow,
  PermissionEffectRow,
  PreparedImage,
  RewindPreviewRow,
  RewindResultRow,
  Snapshot,
  ToolDiffView,
  ToolOutputView,
  WorkbenchClient,
} from "./workspace-types";
import {
  AttachDialog,
  InboxDialog,
  ModelDialog,
  ProjectGitDialog,
  ProjectDialog,
  SessionInfoHost,
} from "./workspace-dialogs";
import {
  ComposerPane,
  InteractionGate,
  SessionRail,
  StatusBar,
  Transcript,
  type TranscriptRewindContext,
} from "./workspace-parts";

export type * from "./workspace-types";
export { parseActionResult, parseSnapshot } from "./workspace-state";

Theme.selectTheme("ascii");

const TURN_STATS_REFRESH_MS = 500;

type TurnPhase =
  | "idle"
  | "running"
  | "waiting"
  | "cancelling"
  | "completed"
  | "failed"
  | "cancelled";

interface TurnObservation {
  phase: TurnPhase;
  signature: string;
}

interface MessageRewindRequest {
  sessionId: string;
  checkpointId: string;
  preview: RewindPreviewRow | null;
  loading: boolean;
  error: string | null;
  confirming: boolean;
}

interface CheckpointPatchState {
  sessionId: string;
  checkpointId: string;
  text: string;
}

interface RewindExecutionResult {
  ok: boolean;
  error?: string;
}

type WorkspaceSnapshot = Snapshot & {
  providerNotice?: ProviderNoticeView | null;
  provider_notice?: ProviderNoticeView | null;
};

function normalizeTurnStatus(status: string): TurnPhase {
  switch (status.trim().toLowerCase()) {
    case "running":
      return "running";
    case "waiting":
      return "waiting";
    case "cancelling":
      return "cancelling";
    case "completed":
    case "ok":
    case "changed":
      return "completed";
    case "error":
    case "failed":
      return "failed";
    case "cancelled":
    case "stopped":
    case "interrupted":
      return "cancelled";
    default:
      return "idle";
  }
}

function firstLine(text: string): string {
  return (
    text
      .split(/\r?\n/)
      .map((line) => line.trim())
      .find((line) => line.length > 0)
      ?.slice(0, 120) ?? ""
  );
}

function formatCheckpointTime(value: string): string {
  if (!value) {
    return "";
  }
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) {
    return value;
  }
  const pad = (part: number) => String(part).padStart(2, "0");
  return `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(
    date.getSeconds(),
  )}`;
}

function checkpointTimelineFiles(
  checkpoint: CheckpointRow,
): { path: string; added: number; removed: number }[] {
  const byPath = new Map<string, { path: string; added: number; removed: number }>();
  for (const file of checkpoint.files) {
    const existing = byPath.get(file.path);
    if (existing) {
      existing.added += file.added;
      existing.removed += file.removed;
    } else {
      byPath.set(file.path, {
        path: file.path,
        added: file.added,
        removed: file.removed,
      });
    }
  }
  return Array.from(byPath.values());
}

function defaultCheckpointId(snapshot: Snapshot): string | null {
  const list = snapshot.checkpoints;
  return (
    list.find((checkpoint) => checkpoint.current)?.id ??
    list[list.length - 1]?.id ??
    null
  );
}

function formatActionError(result: ActionResult): string {
  const message = result.error?.trim() || "Host rejected the request.";
  const paths = Array.isArray(result.details?.paths) ? result.details.paths : [];
  const pathSuffix = paths.length > 0 ? ` (${paths.join(", ")})` : "";
  const codeSuffix = result.code ? ` [${result.code}]` : "";
  return `${message}${pathSuffix}${codeSuffix}`;
}

function rewindTargetKey(sessionId: string, checkpointId: string): string {
  return `${sessionId}\u0000${checkpointId}`;
}

function mapRewindPreview(
  preview: RewindPreviewRow | null,
): UndoPreviewView | null {
  if (!preview) {
    return null;
  }
  return {
    sessionId: preview.sessionId,
    step: preview.turn,
    title: `Rewind to turn ${preview.turn}?`,
    targetLabel: preview.checkpointId,
    files: preview.files.map((file) => ({ ...file })),
    canRevert: preview.canRewind,
    overwriteCount: preview.overwriteCount,
    reason: preview.reason,
  };
}

function highlightsReady(snapshot: Snapshot): boolean {
  const highlights = snapshot.highlights;
  return (
    highlights.available ||
    (highlights.reason !== null &&
      highlights.reason !== "Release highlights have not been loaded.")
  );
}

function shouldPromptHighlights(snapshot: Snapshot): boolean {
  const highlights = snapshot.highlights;
  return (
    highlights.available &&
    highlights.releases.length > 0 &&
    !highlights.hideCurrent
  );
}

export function WorkspaceView(props: { client: WorkbenchClient }) {
  const initialSnapshot = parseSnapshot(props.client.refresh());
  const state = signal<Snapshot>(initialSnapshot);
  const activeId = signal<string | null>(state().activeId);
  let seen = state().revision;
  let lastTurnRefresh = 0;
  const draft = signal("");
  const pendingImages = signal<PreparedImage[]>([]);
  const attachOpen = signal(false);
  const attachPath = signal("");
  const attachError = signal<string | null>(null);
  const worktreeOpen = signal(false);
  const worktreeBranch = signal("");
  const worktreeError = signal<string | null>(null);
  const worktreeSubmitting = signal(false);
  const worktreeNotice = signal<string | null>(null);
  const query = signal(state().query);
  const renaming = signal<string | null>(null);
  const renameDraft = signal("");
  const renameError = signal<string | null>(null);
  const pendingDelete = signal<string | null>(null);
  const deleteError = signal<string | null>(null);
  const modelOpen = signal(false);
  const settingsOpen = signal(false);
  const settingsPage = signal<SettingsPage>("general");
  const gitOpen = signal(false);
  const inboxOpen = signal(false);
  let highlightsChecked = highlightsReady(initialSnapshot);
  const highlightsOpen = signal(
    highlightsChecked && shouldPromptHighlights(initialSnapshot),
  );
  const recoveryOpState = signal<RecoveryState>("idle");
  const recoveryOpError = signal<string | null>(null);
  const recoveryNotice = signal<string | null>(null);
  const toolPermissionSaving = signal<string | null>(null);
  const toolPermissionErrors = signal<Record<string, string>>({});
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
  const turnStartedAt = signal<number | null>(
    initialSnapshot.running ? Date.now() : null,
  );
  const turnClock = signal(Date.now());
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
  const selectedCheckpointId = signal<string | null>(
    defaultCheckpointId(initialSnapshot),
  );
  const rewindPreview = signal<RewindPreviewRow | null>(null);
  const rewindLoading = signal(false);
  const rewindError = signal<string | null>(null);
  const rewindPreviewError = signal<string | null>(null);
  const rewindConfirmingId = signal<string | null>(null);
  const rewindConfirming = signal(false);
  const rewindDialogOpen = signal(false);
  const rewindDialogTargetId = signal<string | null>(null);
  const messageRewind = signal<MessageRewindRequest | null>(null);
  const checkpointPatch = signal<CheckpointPatchState | null>(null);
  const checkpointPatchLoading = signal(false);
  const checkpointPatchError = signal<string | null>(null);
  let returnToComposerKey: string | null = null;
  const turnNotices = signal<TurnDoneNotice[]>([]);
  const turnObservations = new Map<string, TurnObservation>();
  let turnNoticeSeq = 0;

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
    const current = list.find((checkpoint) => checkpoint.current);
    if (current) {
      return current;
    }
    for (let index = list.length - 1; index >= 0; index -= 1) {
      if (!list[index].reverted) {
        return list[index];
      }
    }
    return null;
  };
  const providerNotice = computed<ProviderNoticeView | null>(() => {
    const current = state() as WorkspaceSnapshot;
    const notice = current.providerNotice ?? current.provider_notice ?? null;
    if (!notice) {
      return null;
    }
    if (notice.canSwitchBack === false || current.connection.length > 0) {
      return notice;
    }
    return {
      ...notice,
      canSwitchBack: false,
      switchBackReason:
        notice.switchBackReason ??
        "当前会话没有可用的模型连接，无法切回主模型。",
    };
  });
  const usageLimit = computed<UsageLimitView | null>(() => {
    const limit = state().usageLimit;
    if (limit.available === false && limit.state === "unsupported") {
      return null;
    }
    return {
      state: limit.state,
      resetAt: limit.resetAt,
      remainingLabel: limit.remainingLabel,
      remainingSeconds: limit.remainingSeconds,
      remainingPercent: limit.remainingPercent,
      canSwitchModel: limit.canSwitchModel,
      switchModelReason: limit.switchModelReason,
      modelLabel: limit.modelLabel,
      message: limit.message,
      autoResumeSupported: false,
      autoResumeReason:
        limit.autoResumeReason ??
        (limit.autoResumeSupported === true
          ? "宿主未提供等待重置回调，当前构建不能等待后自动续跑。"
          : undefined),
      extraTimeSupported: false,
    };
  });
  const turnStats = computed(() => {
    const current = state();
    const stats = current.turnStats;
    const startedAt = turnStartedAt();
    if (
      !current.running ||
      stats.state !== "running" ||
      stats.elapsedMs !== null ||
      startedAt === null
    ) {
      return stats;
    }
    return {
      ...stats,
      elapsedMs: Math.max(0, turnClock() - startedAt),
    };
  });
  const statusEmptyHints = computed(() => {
    const current = state();
    const hints: string[] = [];
    if (current.model === "NO MODEL") {
      hints.push("未配置模型：点击 NO MODEL 或「模型设置」选择连接与模型。");
    }
    if (current.costUsd === null) {
      hints.push("$-- 暂无费用数据");
    }
    if (current.contextDetails === null && current.contextTokens === 0) {
      hints.push("CTX 0 尚无上下文数据");
    }
    return hints;
  });
  const recoveryView = computed<RecoveryView | null>(() => {
    const recovery = state().recovery;
    if (!recovery.needsRecovery) {
      return null;
    }
    const summary = [...recovery.summary];
    if (
      !summary.some((item) => item.label.toLowerCase().includes("backup"))
    ) {
      summary.push({
        label: "Config backup",
        value: recovery.configBackupAvailable
          ? (recovery.configBackupPath ?? "Available")
          : (recovery.backupReason ??
            recovery.reason ??
            "No valid config.json backup is available."),
      });
    }
    const opState = recoveryOpState();
    return {
      state: opState === "idle" ? recovery.state : opState,
      tone: recovery.tone ?? undefined,
      title:
        recovery.title || (opState === "failed" ? "恢复失败" : "需要恢复"),
      detail: recovery.detail || recovery.reason || "",
      summary,
      backupAvailable: recovery.backupAvailable,
      backupReason: recovery.backupReason ?? recovery.reason,
      dataDirAvailable: recovery.dataDirAvailable,
      dataDirReason: recovery.reason,
      diagnosticsAvailable: recovery.diagnosticsAvailable,
      diagnosticsReason: recovery.reason,
      error: recoveryOpError() ?? recovery.error,
      recoveredLabel: recovery.recoveredLabel,
    };
  });
  const toolPermissionRows = () =>
    state().toolPermissions.rows.map((row) => ({
      ...row,
      saving: toolPermissionSaving() === row.tool,
      error: toolPermissionErrors()[row.tool] ?? null,
    }));
  const toolPermissionsReason = () =>
    state().toolPermissions.available
      ? null
      : (state().toolPermissions.reason ?? "宿主未提供工具权限清单。");
  const turnSessionTitle = (snapshot: Snapshot, sessionId: string) => {
    const session = snapshot.sessions.find((item) => item.id === sessionId);
    const title =
      session?.title ??
      (snapshot.activeId === sessionId ? snapshot.title : "") ??
      "";
    return title.trim().length > 0 ? title : "会话";
  };
  const turnPhase = (snapshot: Snapshot, sessionId: string): TurnPhase => {
    if (sessionId === snapshot.activeId) {
      if (snapshot.cancelling) {
        return "cancelling";
      }
      if (
        snapshot.approvals.some((approval) => approval.resolution === null) ||
        snapshot.questions.some((question) => question.response === null)
      ) {
        return "waiting";
      }
      if (snapshot.running) {
        return "running";
      }
      return normalizeTurnStatus(snapshot.status);
    }
    const session = snapshot.sessions.find((item) => item.id === sessionId);
    if (!session) {
      return "idle";
    }
    return session.running ? "running" : normalizeTurnStatus(session.status);
  };
  const turnSignature = (snapshot: Snapshot, sessionId: string) => {
    if (snapshot.activeId !== sessionId) {
      return "";
    }
    const last = snapshot.events[snapshot.events.length - 1];
    return `${snapshot.events.length}:${last?.kind ?? ""}:${
      last?.text.length ?? 0
    }:${last?.streaming === true ? 1 : 0}`;
  };
  const removeTurnNotice = (id: string) => {
    turnNotices.update((list) => list.filter((notice) => notice.id !== id));
  };
  const pushTurnNotice = (
    snapshot: Snapshot,
    sessionId: string,
    phase: TurnPhase,
  ) => {
    const session = snapshot.sessions.find((item) => item.id === sessionId);
    const events = snapshot.activeId === sessionId ? snapshot.events : [];
    const lastUser = firstLine(
      [...events].reverse().find((event) => event.kind === "user")?.text ?? "",
    );
    const lastAssistant = firstLine(
      [...events].reverse().find((event) => event.kind === "assistant")?.text ?? "",
    );
    const approvalTitle = firstLine(
      snapshot.approvals.find((approval) => approval.resolution === null)?.request
        .title ?? "",
    );
    const questionTitle = firstLine(
      snapshot.questions.find((question) => question.response === null)?.request
        .title ?? "",
    );
    const waitingText =
      approvalTitle.length > 0
        ? `等待审批：${approvalTitle}`
        : questionTitle.length > 0
          ? `等待回答：${questionTitle}`
          : "等待你处理审批或问题";
    const failureText =
      sessionId === snapshot.activeId ? firstLine(snapshot.error ?? "") : "";
    const summary =
      phase === "waiting"
        ? waitingText
        : phase === "failed"
          ? failureText ||
            (sessionId === snapshot.activeId ? snapshot.status.toUpperCase() : "运行失败")
          : lastUser || lastAssistant || "轮次结束";
    const result =
      phase === "waiting"
        ? "需处理"
        : phase === "failed"
          ? "失败"
          : lastAssistant.length > 0 && lastAssistant !== summary
            ? lastAssistant
            : "完成";
    const notice: TurnDoneNotice = {
      id: `turn-${sessionId}-${snapshot.revision}-${turnNoticeSeq + 1}`,
      sessionId,
      sessionName: session?.title || turnSessionTitle(snapshot, sessionId),
      kind:
        phase === "waiting"
          ? "needs_you"
          : phase === "failed"
            ? "failed"
            : "completed",
      summary,
      result,
      at: Date.now(),
    };
    turnNoticeSeq += 1;
    turnNotices.update((list) => [
      ...list.filter((item) => item.sessionId !== sessionId),
      notice,
    ]);
  };
  const observeTurns = (previous: Snapshot, next: Snapshot) => {
    const activeChanged = previous.activeId !== next.activeId;
    const ids = new Set(next.sessions.map((session) => session.id));
    if (next.activeId !== null) {
      ids.add(next.activeId);
    }
    for (const sessionId of ids) {
      const phase = turnPhase(next, sessionId);
      const signature = turnSignature(next, sessionId);
      const prior = turnObservations.get(sessionId);
      if (!prior) {
        turnObservations.set(sessionId, { phase, signature });
        if (
          activeChanged &&
          next.activeId === sessionId &&
          next.events.length > 0 &&
          (phase === "completed" || phase === "failed")
        ) {
          pushTurnNotice(next, sessionId, phase);
        }
        continue;
      }
      const activePhase =
        prior.phase === "running" ||
        prior.phase === "waiting" ||
        prior.phase === "cancelling";
      const selectedNow = activeChanged && next.activeId === sessionId;
      const eventChanged = signature.length > 0 && signature !== prior.signature;
      const enteredWaiting =
        phase === "waiting" &&
        prior.phase !== "waiting" &&
        !selectedNow &&
        (activePhase || eventChanged);
      const finished =
        (phase === "completed" || phase === "failed") &&
        !selectedNow &&
        (activePhase || eventChanged);
      if (enteredWaiting || finished) {
        pushTurnNotice(next, sessionId, phase);
      }
      turnObservations.set(sessionId, { phase, signature });
    }
  };
  const seedTurns = (snapshot: Snapshot) => {
    const ids = new Set(snapshot.sessions.map((session) => session.id));
    if (snapshot.activeId !== null) {
      ids.add(snapshot.activeId);
    }
    for (const sessionId of ids) {
      turnObservations.set(sessionId, {
        phase: turnPhase(snapshot, sessionId),
        signature: turnSignature(snapshot, sessionId),
      });
    }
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
  const clearMessageRewindState = () => {
    messageRewind.set(null);
    returnToComposerKey = null;
  };
  const clearCheckpointPatch = () => {
    checkpointPatch.set(null);
    checkpointPatchLoading.set(false);
    checkpointPatchError.set(null);
  };
  const resetRewindState = () => {
    rewindPreview.set(null);
    rewindLoading.set(false);
    rewindError.set(null);
    rewindPreviewError.set(null);
    rewindConfirmingId.set(null);
    rewindConfirming.set(false);
    rewindDialogOpen.set(false);
    rewindDialogTargetId.set(null);
    clearMessageRewindState();
  };
  const checkpointPreviewAvailable = () =>
    typeof props.client.previewRewindToCheckpoint === "function";
  const fetchRewindPreview = (
    sessionId: string,
    checkpoint: CheckpointRow,
  ): { preview: RewindPreviewRow | null; error: string | null } => {
    if (checkpoint.reverted) {
      return {
        preview: null,
        error: "该检查点已撤销，不能再次回滚。",
      };
    }
    if (!checkpointPreviewAvailable()) {
      return {
        preview: null,
        error: "宿主未提供检查点回滚预览，无法确认文件状态。",
      };
    }
    try {
      const parsed = parseActionResult(
        props.client.previewRewindToCheckpoint(sessionId, checkpoint.id),
      ) as ActionResult & { preview?: RewindPreviewRow };
      if (!parsed.ok) {
        return { preview: null, error: formatActionError(parsed) };
      }
      if (!parsed.preview) {
        return { preview: null, error: "Invalid rewind preview response." };
      }
      return { preview: parsed.preview, error: null };
    } catch (error) {
      return {
        preview: null,
        error: error instanceof Error ? error.message : String(error),
      };
    }
  };
  const loadCheckpointPatch = (id: string, snapshot = state()) => {
    clearCheckpointPatch();
    const sessionId = snapshot.activeId;
    const checkpoint = snapshot.checkpoints.find((item) => item.id === id);
    if (!sessionId || !checkpoint) {
      return;
    }
    checkpointPatchLoading.set(true);
    let text = "";
    let error: string | null = null;
    for (const step of checkpoint.steps) {
      let offset = 0;
      while (error === null) {
        let chunk;
        try {
          chunk = parseOutputChunk(
            props.client.loadPatch(
              sessionId,
              step.step,
              offset,
              DIFF_FULL_CHUNK_BYTES,
            ),
          );
        } catch (failure) {
          error =
            failure instanceof Error ? failure.message : String(failure);
          break;
        }
        if (!chunk.ok) {
          error = chunk.error ?? `step ${step.step} diff unavailable`;
          break;
        }
        text += chunk.text ?? "";
        const nextOffset = chunk.nextOffset ?? offset;
        const done = chunk.eof === true || chunk.nextOffset == null;
        if (done) {
          break;
        }
        if (nextOffset <= offset) {
          error = "diff load made no progress";
          break;
        }
        offset = nextOffset;
      }
      if (error !== null) {
        break;
      }
    }
    checkpointPatchLoading.set(false);
    if (error !== null) {
      checkpointPatchError.set(error);
      return;
    }
    if (state().activeId === sessionId) {
      checkpointPatch.set({
        sessionId,
        checkpointId: checkpoint.id,
        text,
      });
    }
  };
  const timelineItems = (): CheckpointTimelineItem[] => {
    const snapshot = state();
    const selected = selectedCheckpointId();
    const patch = checkpointPatch();
    return snapshot.checkpoints.map((checkpoint) => ({
      id: checkpoint.id,
      turn: checkpoint.turn,
      title: checkpoint.title.trim() || "未命名轮次",
      time: formatCheckpointTime(checkpoint.createdAt),
      fileCount: checkpoint.fileCount,
      files: checkpointTimelineFiles(checkpoint),
      current: checkpoint.current,
      reverted: checkpoint.reverted,
      patch:
        checkpoint.id === selected &&
        patch?.sessionId === snapshot.activeId &&
        patch.checkpointId === checkpoint.id
          ? patch.text
          : null,
    }));
  };
  const rewindDialogPreview = (): UndoPreviewView | null =>
    mapRewindPreview(rewindPreview());
  const requestCheckpointPreview = (
    id: string,
    snapshot = state(),
  ): RewindPreviewRow | null => {
    const sessionId = snapshot.activeId;
    const checkpoint = snapshot.checkpoints.find((item) => item.id === id);
    if (!sessionId || !checkpoint) {
      rewindPreview.set(null);
      rewindLoading.set(false);
      rewindPreviewError.set(null);
      return null;
    }
    rewindConfirmingId.set(null);
    rewindError.set(null);
    rewindPreview.set(null);
    rewindPreviewError.set(null);
    rewindLoading.set(true);
    const result = fetchRewindPreview(sessionId, checkpoint);
    rewindLoading.set(false);
    if (!result.preview) {
      rewindPreviewError.set(
        result.error ?? "无法预览该检查点，不能回滚。",
      );
      return null;
    }
    rewindPreview.set(result.preview);
    if (!result.preview.canRewind) {
      rewindPreviewError.set(
        result.preview.reason ?? "无法回滚到该检查点。",
      );
    }
    return result.preview;
  };
  const selectCheckpoint = (id: string) => {
    const snapshot = state();
    selectedCheckpointId.set(id);
    rewindLoading.set(false);
    rewindError.set(null);
    rewindPreviewError.set(null);
    rewindConfirmingId.set(null);
    rewindDialogOpen.set(false);
    rewindDialogTargetId.set(null);
    requestCheckpointPreview(id, snapshot);
    loadCheckpointPatch(id, snapshot);
  };
  const requestRewindCheckpoint = (id: string) => {
    const checkpoint = state().checkpoints.find((item) => item.id === id);
    if (!checkpoint) {
      rewindPreviewError.set("该检查点已不存在。");
      return;
    }
    if (checkpoint.reverted) {
      rewindPreviewError.set("该检查点已撤销，不能再次回滚。");
      return;
    }
    selectedCheckpointId.set(id);
    rewindError.set(null);
    rewindConfirmingId.set(null);
    rewindDialogOpen.set(false);
    rewindDialogTargetId.set(null);
    const cached = rewindPreview();
    const preview =
      cached && cached.checkpointId === id
        ? cached
        : requestCheckpointPreview(id);
    if (!preview) {
      rewindPreviewError.set(
        rewindPreviewError() ?? "无法预览该检查点，不能回滚。",
      );
      return;
    }
    if (!preview.canRewind) {
      rewindPreviewError.set(preview.reason ?? "无法回滚到该检查点。");
      return;
    }
    rewindPreviewError.set(null);
    if (preview.overwriteCount > 0) {
      rewindDialogTargetId.set(id);
      rewindDialogOpen.set(true);
      return;
    }
    rewindConfirmingId.set(id);
  };
  const cancelRewindCheckpoint = () => {
    rewindConfirmingId.set(null);
    rewindError.set(null);
    if (rewindPreview()?.canRewind) {
      rewindPreviewError.set(null);
    }
    rewindDialogOpen.set(false);
    rewindDialogTargetId.set(null);
  };
  const performRewind = (
    sessionId: string,
    checkpointId: string,
    overwriteConfirmed: boolean,
  ): RewindExecutionResult => {
    const snapshot = state();
    if (snapshot.activeId !== sessionId) {
      return {
        ok: false,
        error: "会话已切换，请重新打开回退预览。",
      };
    }
    const checkpoint = snapshot.checkpoints.find(
      (item) => item.id === checkpointId,
    );
    if (!checkpoint || checkpoint.reverted) {
      return {
        ok: false,
        error: "该检查点已撤销，不能再次回滚。",
      };
    }
    let parsed: ActionResult & { result?: RewindResultRow };
    try {
      parsed = parseActionResult(
        props.client.rewindToCheckpoint(
          sessionId,
          checkpointId,
          overwriteConfirmed,
        ),
      ) as ActionResult & { result?: RewindResultRow };
    } catch (error) {
      return {
        ok: false,
        error: error instanceof Error ? error.message : String(error),
      };
    }
    if (!parsed.ok) {
      return { ok: false, error: formatActionError(parsed) };
    }
    if (!parsed.result) {
      return { ok: false, error: "Invalid rewind response." };
    }
    return { ok: true };
  };
  const finishRewindSuccess = () => {
    resetRewindState();
    actionError.set(null);
    refresh();
    focusComposer(true);
  };
  const eventRewindStatus = (event: EventRow, snapshot = state()) => {
    const session =
      snapshot.sessions.find((item) => item.id === snapshot.activeId) ??
      snapshot.currentProject.sessions.find(
        (item) => item.id === snapshot.activeId,
      );
    const readonly =
      snapshot.activeArchived || session?.archived === true;
    const matches =
      event.turn === null || event.turn === undefined
        ? []
        : snapshot.checkpoints.filter(
            (checkpoint) => checkpoint.turn === event.turn,
          );
    let checkpoint: CheckpointRow | null = null;
    let reason: string | null = null;
    if (event.turn === null || event.turn === undefined) {
      reason = "缺少轮次信息，无法回退（旧日志）";
    } else if (matches.length > 1) {
      reason = `同轮次存在 ${matches.length} 个检查点，无法确定回退目标（ambiguous_turn）`;
    } else if (matches.length === 0) {
      reason = snapshot.git.isRepo
        ? "该轮没有已保存的检查点"
        : "无检查点（非 Git 会话）";
    } else {
      checkpoint = matches[0];
      if (checkpoint.reverted) {
        reason = "已撤销";
      } else if (snapshot.running || session?.running === true) {
        reason = "运行中不可回退";
      } else if (readonly) {
        reason = "归档只读";
      } else if (checkpoint.contextAvailable === false) {
        reason = "缺少 context 快照（context_unavailable）";
      }
    }
    return {
      checkpoint,
      readonly,
      canRewind: checkpoint !== null && reason === null,
      reason,
    };
  };
  const eventRewindView = (event: EventRow) => {
    const snapshot = state();
    const status = eventRewindStatus(event, snapshot);
    const request = messageRewind();
    const key =
      snapshot.activeId && status.checkpoint
        ? rewindTargetKey(snapshot.activeId, status.checkpoint.id)
        : null;
    const active =
      request &&
      key === rewindTargetKey(request.sessionId, request.checkpointId)
        ? request
        : null;
    return {
      canRewind: status.canRewind,
      reason: status.reason,
      readonly: status.readonly,
      previewAvailable: checkpointPreviewAvailable(),
      open: active !== null,
      preview: mapRewindPreview(active?.preview ?? null),
      loading: active?.loading ?? false,
      error: active?.error ?? null,
      confirming: active?.confirming ?? false,
    };
  };
  const openMessageRewind = (event: EventRow) => {
    const snapshot = state();
    const status = eventRewindStatus(event, snapshot);
    const sessionId = snapshot.activeId;
    if (!sessionId || !status.checkpoint || !status.canRewind) {
      return;
    }
    const checkpoint = status.checkpoint;
    const base = {
      sessionId,
      checkpointId: checkpoint.id,
      preview: null,
      loading: false,
      error: null,
      confirming: false,
    };
    if (!checkpointPreviewAvailable()) {
      messageRewind.set(base);
      return;
    }
    messageRewind.set({ ...base, loading: true });
    const result = fetchRewindPreview(sessionId, checkpoint);
    const current = messageRewind();
    if (
      !current ||
      rewindTargetKey(current.sessionId, current.checkpointId) !==
        rewindTargetKey(sessionId, checkpoint.id)
    ) {
      return;
    }
    messageRewind.set({
      ...current,
      loading: false,
      preview: result.preview,
      error: result.error,
    });
  };
  const changeMessageRewindOpen = (event: EventRow, open: boolean) => {
    if (open) {
      openMessageRewind(event);
    } else {
      messageRewind.set(null);
    }
  };
  const confirmMessageRewind = (
    event: EventRow,
    _preview: UndoPreviewView | null,
    overwriteConfirmed: boolean,
  ) => {
    returnToComposerKey = null;
    const snapshot = state();
    const status = eventRewindStatus(event, snapshot);
    const sessionId = snapshot.activeId;
    const checkpoint = status.checkpoint;
    if (!sessionId || !checkpoint || !status.canRewind) {
      actionError.set(status.reason ?? "当前不可回退。");
      return;
    }
    if (rewindConfirming()) {
      return;
    }
    const key = rewindTargetKey(sessionId, checkpoint.id);
    messageRewind.update((current) =>
      current &&
      rewindTargetKey(current.sessionId, current.checkpointId) === key
        ? { ...current, confirming: true, error: null }
        : current,
    );
    rewindConfirming.set(true);
    const outcome = performRewind(
      sessionId,
      checkpoint.id,
      overwriteConfirmed,
    );
    if (!outcome.ok) {
      const message = outcome.error ?? "无法回退到该检查点。";
      rewindConfirming.set(false);
      messageRewind.update((current) =>
        current &&
        rewindTargetKey(current.sessionId, current.checkpointId) === key
          ? { ...current, confirming: false, error: message }
          : current,
      );
      actionError.set(message);
      return;
    }
    finishRewindSuccess();
    returnToComposerKey = key;
  };
  const returnMessageToComposer = (event: EventRow, text: string) => {
    const allowed = returnToComposerKey;
    returnToComposerKey = null;
    if (!allowed) {
      return;
    }
    const snapshot = state();
    const status = eventRewindStatus(event, snapshot);
    const sessionId = snapshot.activeId;
    if (
      !sessionId ||
      !status.checkpoint ||
      rewindTargetKey(sessionId, status.checkpoint.id) !== allowed
    ) {
      return;
    }
    draft.set(text);
    focusComposer(true);
  };
  const confirmRewindCheckpoint = (
    id: string,
    overwriteConfirmed: boolean,
  ) => {
    const sessionId = state().activeId;
    if (!sessionId || rewindConfirming()) {
      return;
    }
    const checkpoint = state().checkpoints.find((item) => item.id === id);
    if (!checkpoint || checkpoint.reverted) {
      rewindPreviewError.set("该检查点已撤销，不能再次回滚。");
      return;
    }
    rewindConfirming.set(true);
    rewindConfirmingId.set(id);
    rewindError.set(null);
    const outcome = performRewind(sessionId, id, overwriteConfirmed);
    if (!outcome.ok) {
      const message = outcome.error ?? "无法回退到该检查点。";
      rewindConfirming.set(false);
      rewindError.set(message);
      rewindPreviewError.set(message);
      actionError.set(message);
      return;
    }
    finishRewindSuccess();
  };
  const transcriptRewind: TranscriptRewindContext = {
    view: (event) => eventRewindView(event),
    onOpenPreview: (event) => openMessageRewind(event),
    onOpenChange: (event, open) => changeMessageRewindOpen(event, open),
    onConfirmRestore: (event, preview, overwriteConfirmed) =>
      confirmMessageRewind(event, preview, overwriteConfirmed),
    onReturnToComposer: (event, text) =>
      returnMessageToComposer(event, text),
  };
  const reconnect = () => state().reconnect;
  const reconnectTitle = () => {
    const current = reconnect();
    if (!current) {
      return "";
    }
    switch (current.phase) {
      case "disconnected":
        return "CONNECTION LOST";
      case "reconnecting":
        return `RECONNECTING ${Math.max(1, current.attempt)}/${Math.max(1, current.maxAttempts)}`;
      case "recovered":
        return "CONNECTION RECOVERED";
      case "failed":
        return "RECONNECT FAILED";
      case "cancelled":
        return "RECONNECT CANCELLED";
    }
  };
  const reconnectMessage = () => {
    const current = reconnect();
    if (!current) {
      return "";
    }
    const parts = [current.message];
    if (current.resumesTurn) {
      parts.push("The current turn continues after recovery.");
    } else if (current.phase === "failed" || current.phase === "cancelled") {
      parts.push("The turn is paused; send again after reconnecting.");
    }
    if (!current.canRetryNow) {
      parts.push(
        "Manual retry is unavailable in this host build; reconnection follows the host retry budget.",
      );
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
    const previous = state();
    const now = Date.now();
    const activeChanged = previous.activeId !== next.activeId;
    const wasRunning =
      previous.activeId === next.activeId && previous.running;
    const isRunning = next.running;
    if (!isRunning) {
      turnStartedAt.set(null);
    } else if (!wasRunning || turnStartedAt() === null) {
      turnStartedAt.set(now);
    }
    turnClock.set(now);
    seen = next.revision;
    state.set(next);
    query.set(next.query);
    if (activeId() !== next.activeId) {
      activeId.set(next.activeId);
      turnNotices.update((list) =>
        list.filter((notice) => notice.sessionId !== next.activeId),
      );
    }
    const selected = selectedCheckpointId();
    if (
      activeChanged ||
      selected === null ||
      !next.checkpoints.some((checkpoint) => checkpoint.id === selected)
    ) {
      const nextSelected = defaultCheckpointId(next);
      selectedCheckpointId.set(nextSelected);
      if (activeChanged) {
        clearCheckpointPatch();
      }
      resetRewindState();
      if (nextSelected) {
        requestCheckpointPreview(nextSelected, next);
        loadCheckpointPatch(nextSelected, next);
      }
    }
    if (!highlightsChecked && highlightsReady(next)) {
      highlightsChecked = true;
      if (shouldPromptHighlights(next)) {
        highlightsOpen.set(true);
      }
    }
    observeTurns(previous, next);
  };
  seedTurns(initialSnapshot);
  const refresh = () => applySnapshot(parseSnapshot(props.client.refresh()));
  let initialCheckpointPreviewed = false;

  const timer = setInterval(() => {
    const raw = props.client.poll(seen);
    if (raw !== null) {
      applySnapshot(parseSnapshot(raw));
    }
    if (!initialCheckpointPreviewed) {
      const checkpointId = selectedCheckpointId();
      if (checkpointId) {
        initialCheckpointPreviewed = true;
        requestCheckpointPreview(checkpointId);
        loadCheckpointPatch(checkpointId);
      }
    }
    const current = state();
    if (!current.running) {
      lastTurnRefresh = 0;
      return;
    }
    const now = Date.now();
    turnClock.set(now);
    if (now - lastTurnRefresh >= TURN_STATS_REFRESH_MS) {
      lastTurnRefresh = now;
      refresh();
    }
  }, 80);
  cleanup(() => {
    clearInterval(timer);
    props.client.shutdown();
  });

  const createWorktreeReason = () => {
    const current = state();
    if (current.busy) {
      return "新建工作树不可用：会话运行中，请先停止当前会话。";
    }
    if (!current.worktrees.available) {
      return `新建工作树不可用：${
        current.worktrees.reason ?? "宿主未返回工作树能力。"
      }`;
    }
    return null;
  };
  const openCreateWorktree = () => {
    if (createWorktreeReason() !== null) {
      return;
    }
    worktreeBranch.set("");
    worktreeError.set(null);
    worktreeNotice.set(null);
    worktreeOpen.set(true);
  };
  const createWorktree = () => {
    if (worktreeSubmitting() || createWorktreeReason() !== null) {
      return;
    }
    const branch = worktreeBranch().trim();
    if (!branch) {
      worktreeError.set("请输入新分支名。");
      return;
    }
    const cwd =
      state().git.root ||
      state().currentProject.root ||
      state().currentProject.cwd ||
      state().cwd;
    if (!cwd) {
      worktreeError.set("没有可用的 Git 仓库目录。");
      return;
    }
    worktreeSubmitting.set(true);
    const result = parseActionResult(
      props.client.createWorktree(cwd, branch, null),
    );
    worktreeSubmitting.set(false);
    if (!result.ok) {
      worktreeError.set(result.error ?? "无法创建工作树。");
      return;
    }
    worktreeOpen.set(false);
    worktreeBranch.set("");
    worktreeError.set(null);
    worktreeNotice.set(
      result.message ?? `已创建工作树：${branch}`,
    );
    refresh();
  };
  const openUndoPreview = (step: number) => {
    const sessionId = state().activeId;
    if (!sessionId || step <= 0) {
      actionError.set("There is no recorded step to undo.");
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
        undoError.set(parsed.error ?? "Could not preview this undo.");
        return;
      }
      undoPreview.set(parsed.preview);
    } catch {
      undoError.set("Invalid revert preview response.");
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
      undoError.set(result.error ?? "Could not revert this step.");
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
      actionError.set("This checkpoint has no recorded step to undo.");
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
      turnNotices.update((list) =>
        list.filter((notice) => notice.sessionId !== id),
      );
    }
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
    pendingImages.set([]);
    refresh();
    focusComposer(true);
  };
  const switchProject = (cwd: string) => {
    const target = cwd.trim();
    if (!target) {
      return false;
    }
    if (state().busy) {
      actionError.set("Host is busy; finish or cancel the running turn first.");
      return false;
    }
    const result = parseActionResult(props.client.selectProject(target));
    if (!result.ok) {
      actionError.set(result.error ?? `Could not switch to ${target}.`);
      return false;
    }
    actionError.set(null);
    refresh();
    return true;
  };
  const removeProject = (cwd: string) => {
    if (!cwd) {
      return;
    }
    const result = parseActionResult(props.client.forgetProject(cwd));
    if (!result.ok) {
      actionError.set(result.error ?? `Could not remove ${cwd}.`);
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
      actionError.set(null);
      draft.set("");
      pendingImages.set([]);
      refresh();
      focusComposer();
    } else {
      actionError.set(`Could not start a new chat in ${cwd}.`);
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
  const trustProject = (cwd: string): string | null => {
    if (!cwd) {
      return "Project directory is required.";
    }
    if (state().busy) {
      const message = "Host is busy; finish or cancel the running turn first.";
      actionError.set(message);
      return message;
    }
    const result = parseActionResult(props.client.trustProject(cwd));
    if (!result.ok) {
      const message = result.error ?? `Could not trust ${cwd}.`;
      actionError.set(message);
      return message;
    }
    actionError.set(null);
    refresh();
    return null;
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
        return { ok: false, error: `Unknown theme ${id}` };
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
  const switchToPrimaryModel = () => {
    const notice = providerNotice();
    const connection = state().connection;
    if (!notice || !connection || notice.canSwitchBack === false) {
      return;
    }
    const result = parseActionResult(
      props.client.selectModel(connection, notice.primaryModel),
    );
    if (!result.ok) {
      actionError.set(
        result.error ?? `Could not switch back to ${notice.primaryModel}.`,
      );
      return;
    }
    actionError.set(null);
    refresh();
  };
  const copyContextPath = () => {
    const sessionId = state().activeId;
    if (!sessionId) {
      actionError.set("Select a session before copying its context path.");
      return;
    }
    const chunk = parseOutputChunk(props.client.loadContext(sessionId, 0, 1));
    if (!chunk.ok || !chunk.path) {
      actionError.set(chunk.error ?? "Context file path is unavailable.");
      return;
    }
    Promise.resolve(Clipboard.writeText(chunk.path))
      .then((result) => {
        if (result === "failed") {
          actionError.set("Could not copy the context path.");
        } else {
          actionError.set(null);
        }
      })
      .catch((error) => {
        actionError.set(error instanceof Error ? error.message : String(error));
      });
  };
  const hideHighlightsVersion = (version: string) => {
    const result = parseActionResult(
      props.client.setHighlightsHidden(version, true),
    );
    if (!result.ok) {
      actionError.set(result.error ?? "无法保存版本亮点设置。");
      return;
    }
    actionError.set(null);
    refresh();
  };
  const runRecovery = (kind: "recover" | "reset" | "export") => {
    recoveryOpError.set(null);
    recoveryNotice.set(null);
    if (kind === "export") {
      recoveryOpState.set("exporting");
      const result = parseActionResult(props.client.exportDiagnostics());
      recoveryOpState.set("idle");
      if (!result.ok) {
        recoveryOpState.set("failed");
        recoveryOpError.set(result.error ?? "导出诊断失败。");
        return;
      }
      recoveryNotice.set(result.message ?? "诊断已导出。");
      return;
    }
    recoveryOpState.set("recovering");
    const result = parseActionResult(
      kind === "recover"
        ? props.client.recoverFromBackup()
        : props.client.resetConfig(),
    );
    if (!result.ok) {
      recoveryOpState.set("failed");
      recoveryOpError.set(
        result.error ??
          (kind === "recover" ? "从备份恢复失败。" : "重置配置失败。"),
      );
      return;
    }
    recoveryOpState.set("idle");
    recoveryNotice.set(
      result.message ??
        (kind === "recover" ? "已从备份恢复。" : "已重置配置。"),
    );
    refresh();
  };
  const openRecoveryDataDir = () => {
    if (props.client.openDataDir()) {
      recoveryOpState.set("idle");
      recoveryOpError.set(null);
      return;
    }
    recoveryOpState.set("failed");
    recoveryOpError.set("无法打开数据目录。");
  };
  const openGitDialog = () => {
    const current = state();
    if (
      (current.currentProject.cwd || current.cwd).length === 0 ||
      !current.git.available ||
      !current.git.isRepo
    ) {
      return;
    }
    gitOpen.set(true);
  };
  const openInboxDialog = () => {
    inboxOpen.set(true);
  };
  const changeToolPermission = (
    tool: string,
    effect: PermissionEffectRow,
  ) => {
    toolPermissionSaving.set(tool);
    toolPermissionErrors.update((current) => {
      const next = { ...current };
      delete next[tool];
      return next;
    });
    const result = parseActionResult(
      props.client.setToolPermission(tool, effect),
    );
    toolPermissionSaving.set(null);
    if (!result.ok) {
      toolPermissionErrors.update((current) => ({
        ...current,
        [tool]: result.error ?? "保存工具权限失败。",
      }));
      return;
    }
    refresh();
  };
  const exportDiagnostics = () => {
    runRecovery("export");
  };
  const openDataDirectory = () => {
    if (!props.client.openDataDir()) {
      actionError.set("Could not open the data directory.");
      return;
    }
    actionError.set(null);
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
        error: state().oauth.error ?? "无法启动 ChatGPT 登录。",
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
      return { ok: false, error: "无法切换全部会话视图。" };
    }
    refresh();
    return { ok: true };
  };
  const settingsArchivedView = (enabled: boolean): SettingsApplyResult => {
    if (!props.client.setArchivedView(enabled)) {
      return { ok: false, error: "无法切换归档视图。" };
    }
    refresh();
    return { ok: true };
  };
  const settingsArchiveSession = (): SettingsApplyResult => {
    const id = state().activeId;
    if (!id || state().busy) {
      return { ok: false, error: "没有可归档的活动会话。" };
    }
    if (!props.client.archiveSession(id)) {
      return { ok: false, error: "无法归档当前会话。" };
    }
    draft.set("");
    refresh();
    return { ok: true };
  };
  const settingsRestoreSession = (): SettingsApplyResult => {
    const id = state().activeId;
    if (!id || state().busy) {
      return { ok: false, error: "没有可恢复的历史会话。" };
    }
    if (!props.client.restoreSession(id)) {
      return { ok: false, error: "无法恢复当前会话。" };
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
              ? `${formatTokens(model.context_window)} context`
              : null,
          meta: model.id === current.model ? "当前" : null,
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
      integrations: current.skills.map((skill) => ({
        id: `skill:${skill.scope}:${skill.name}`,
        name: skill.name,
        kind: "skill" as const,
        enabled: skill.modelInvocation,
        status: skill.modelInvocation
          ? ("enabled" as const)
          : ("disabled" as const),
        source:
          skill.scope === "project"
            ? "项目技能"
            : skill.scope === "user"
              ? "用户技能"
              : skill.scope,
      })),
    };
  });
  const settingsShortcuts = computed<SettingsShortcut[]>(() => [
    {
      id: "new_chat",
      label: "新建对话",
      keys: keymap.label("mod+n"),
      description: "在当前项目新建会话",
      group: "会话",
    },
    {
      id: "search",
      label: "搜索会话",
      keys: `${keymap.label("mod+f")} / /`,
      description: "聚焦左侧会话搜索或过滤",
      group: "导航",
    },
    {
      id: "switch_project",
      label: "切换项目",
      keys: keymap.label("mod+1").replace(/1$/, "1–9"),
      description: "按项目顺序切换",
      group: "导航",
    },
    {
      id: "commands",
      label: "命令面板",
      keys: keymap.label("mod+k"),
      description: "搜索并执行命令，包括「设置」",
      group: "全局",
    },
    {
      id: "settings",
      label: "打开设置",
      keys: keymap.label("mod+,"),
      description: "打开全局设置窗口",
      group: "全局",
    },
    {
      id: "session_info",
      label: "会话信息",
      keys: keymap.label("mod+i"),
      description: "打开当前会话信息",
      group: "全局",
    },
    {
      id: "escape",
      label: "取消 / 返回",
      keys: keymap.label("escape"),
      description: "关闭弹层、取消运行或回到输入框",
      group: "全局",
    },
    {
      id: "send",
      label: "发送消息",
      keys: keymap.label("enter"),
      description: "发送当前输入",
      group: "编辑",
    },
    {
      id: "newline",
      label: "换行",
      keys: keymap.label("shift+enter"),
      description: "在输入框中插入换行",
      group: "编辑",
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
  const paletteItem = (
    item: {
      id: string;
      label: string;
      keywords?: string[];
      group?: string;
      shortcut?: string;
    },
    unavailableReason: string | null = null,
  ) => ({
    ...item,
    label:
      unavailableReason === null
        ? item.label
        : `${item.label}（${unavailableReason}）`,
    keywords: [
      ...(item.keywords ?? []),
      ...(unavailableReason === null ? [] : [unavailableReason]),
    ],
    disabled: unavailableReason !== null,
  });
  const paletteItems = computed(() => {
    const current = state();
    const projectCwd = current.currentProject.cwd || current.cwd;
    const noSession = current.activeId === null ? "没有活动会话" : null;
    const busy = current.busy ? "当前有轮次在运行" : null;
    const newChatReason =
      current.busy
        ? "当前有轮次在运行"
        : projectCwd.length === 0
          ? "没有当前项目"
          : null;
    const attachReason =
      current.currentProject.cwd === ""
        ? "没有当前项目"
        : waiting()
          ? "正在等待你的处理"
          : current.running
            ? "当前轮次运行中"
            : pendingImages().length >= 8
              ? "最多 8 张图片"
              : null;
    const sessionActionReason = noSession ?? busy;
    const stopReason =
      !current.running
        ? "当前没有运行中的轮次"
        : current.cancelling
          ? "正在停止"
          : null;
    const inboxReason = current.inbox.available
      ? current.inbox.messages.length === 0
        ? "没有跨会话消息"
        : null
      : (current.inbox.reason ?? "宿主未提供跨会话消息");
    const highlightsReason = current.highlights.available
      ? current.highlights.releases.length === 0
        ? (current.highlights.reason ?? "当前版本没有亮点内容")
        : null
      : (current.highlights.reason ?? "宿主未提供版本亮点");
    const gitReason =
      projectCwd.length === 0
        ? "没有当前项目"
        : !current.git.available
          ? (current.git.reason ?? "Git 状态不可用")
          : !current.git.isRepo
            ? (current.git.reason ?? "当前目录不是 Git 仓库")
            : null;
    const retryReason =
      current.running
        ? "当前轮次仍在运行"
        : current.retryText === null
          ? "没有可重试的已取消轮次"
          : null;
    const projectItems = current.projectCatalog.map((project) => {
      const isCurrent = project.cwd === projectCwd;
      const reason = isCurrent
        ? "已是当前项目"
        : current.busy
          ? "当前有轮次在运行"
          : !project.exists
            ? "项目目录不存在"
            : null;
      return paletteItem(
        {
          id: `project:${project.cwd}`,
          label: isCurrent
            ? `当前项目 ${project.name || project.cwd}`
            : `切换到项目 ${project.name || project.cwd}`,
          keywords: [
            "project",
            "switch",
            "切换项目",
            project.name,
            project.cwd,
          ],
          group: "导航",
        },
        reason,
      );
    });
    return [
      paletteItem(
        {
          id: "new_chat",
          label: "新建对话",
          keywords: ["new", "chat", "conversation"],
          group: "会话",
          shortcut: "mod+n",
        },
        newChatReason,
      ),
      paletteItem(
        {
          id: "session_info",
          label: "会话信息",
          keywords: ["info", "session", "context"],
          group: "会话",
          shortcut: "mod+i",
        },
        noSession,
      ),
      paletteItem(
        {
          id: "attach_image",
          label: "附加图片",
          keywords: ["attach", "image", "attachment", "图片", "附件"],
          group: "会话",
        },
        attachReason,
      ),
      paletteItem(
        {
          id: "git",
          label: "Git 与工作树",
          keywords: ["git", "pr", "commit", "worktree", "提交", "工作树"],
          group: "工作区",
        },
        gitReason,
      ),
      paletteItem(
        {
          id: "inbox",
          label: "跨会话消息",
          keywords: ["inbox", "messages", "unread", "未读", "消息"],
          group: "工作区",
        },
        inboxReason,
      ),
      paletteItem(
        {
          id: "highlights",
          label: "新版本亮点",
          keywords: ["highlights", "whats new", "更新", "亮点"],
          group: "帮助",
        },
        highlightsReason,
      ),
      paletteItem(
        {
          id: "fork_session",
          label: "分叉会话",
          keywords: ["fork", "branch", "分叉"],
          group: "会话",
        },
        "当前 native 宿主未暴露 session fork 命令",
      ),
      paletteItem(
        {
          id: "rename_session",
          label: "重命名会话",
          keywords: ["rename", "title", "名称"],
          group: "会话",
        },
        sessionActionReason,
      ),
      paletteItem(
        {
          id: current.activeArchived ? "restore_session" : "archive_session",
          label: current.activeArchived ? "恢复会话" : "归档会话",
          keywords: ["archive", "restore", "归档", "恢复"],
          group: "会话",
        },
        sessionActionReason,
      ),
      paletteItem(
        {
          id: "stop_run",
          label: "停止当前轮次",
          keywords: ["stop", "cancel", "停止", "取消"],
          group: "运行",
        },
        stopReason,
      ),
      paletteItem(
        {
          id: "retry_run",
          label: "重试已取消的轮次",
          keywords: ["retry", "again", "重试"],
          group: "运行",
        },
        retryReason,
      ),
      {
        id: "search",
        label: "搜索会话",
        keywords: ["search", "find", "过滤"],
        group: "导航",
        shortcut: "mod+f",
      },
      paletteItem(
        {
          id: "switch_project",
          label: "切换项目",
          keywords: ["project", "folder", "workspace", "打开项目"],
          group: "导航",
        },
        busy,
      ),
      ...projectItems,
      {
        id: "all_sessions",
        label: current.allSessions ? "只看当前项目" : "查看全部会话",
        keywords: ["sessions", "projects", "全部会话"],
        group: "导航",
      },
      {
        id: "archived_view",
        label: current.archivedView ? "返回活动会话" : "查看归档会话",
        keywords: ["archived", "archive", "归档"],
        group: "导航",
      },
      paletteItem(
        {
          id: "copy_context_path",
          label: "复制上下文路径",
          keywords: ["copy", "context", "path", "上下文", "路径"],
          group: "上下文",
        },
        noSession,
      ),
      {
        id: "settings",
        label: "打开设置",
        keywords: ["settings", "preferences", "配置", "通用"],
        group: "设置",
        shortcut: "mod+,",
      },
      {
        id: "models",
        label: "模型设置",
        keywords: ["model", "connection", "oauth", "api"],
        group: "设置",
      },
      {
        id: "appearance",
        label: "外观设置",
        keywords: ["theme", "appearance", "主题", "明暗"],
        group: "设置",
      },
      {
        id: "context_settings",
        label: "上下文设置",
        keywords: ["context", "usage", "上下文"],
        group: "设置",
      },
      {
        id: "shortcuts",
        label: "快捷键设置",
        keywords: ["keyboard", "shortcut", "快捷键"],
        group: "设置",
      },
      {
        id: "tools_settings",
        label: "工具设置",
        keywords: ["tools", "approval", "工具", "权限"],
        group: "设置",
      },
      {
        id: "data_settings",
        label: "数据设置",
        keywords: ["data", "sessions", "archive", "数据"],
        group: "设置",
      },
      {
        id: "about_settings",
        label: "关于 Dot Code",
        keywords: ["about", "version", "关于", "版本"],
        group: "设置",
      },
      paletteItem(
        {
          id: "diagnostics",
          label: "导出诊断报告",
          keywords: ["diagnostics", "debug", "诊断", "调试"],
          group: "诊断",
        },
        current.recovery.diagnosticsAvailable
          ? null
          : (current.recovery.reason ?? "当前宿主不提供诊断导出"),
      ),
      paletteItem(
        {
          id: "open_data_dir",
          label: "打开数据目录",
          keywords: ["data", "directory", "diagnostics", "数据", "目录"],
          group: "诊断",
        },
        current.recovery.dataDirAvailable
          ? null
          : (current.recovery.reason ?? "当前宿主不提供数据目录"),
      ),
    ];
  });
  const runPaletteCommand = (id: string) => {
    paletteOpen.set(false);
    paletteQuery.set("");
    if (id.startsWith("project:")) {
      switchProject(id.slice("project:".length));
      return;
    }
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
      case "context_settings":
        openSettings("context");
        break;
      case "shortcuts":
        openSettings("shortcuts");
        break;
      case "tools_settings":
        openSettings("tools");
        break;
      case "data_settings":
        openSettings("data");
        break;
      case "about_settings":
        openSettings("about");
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
      case "switch_project":
      case "open_project":
        openProjectDialog();
        break;
      case "attach_image":
        openAttachDialog();
        break;
      case "git":
        openGitDialog();
        break;
      case "inbox":
        openInboxDialog();
        break;
      case "highlights":
        highlightsOpen.set(true);
        break;
      case "rename_session":
        startRename();
        break;
      case "archive_session":
        archiveActive();
        break;
      case "restore_session":
        restoreActive();
        break;
      case "stop_run":
        cancelRun();
        break;
      case "retry_run":
        retryRun();
        break;
      case "copy_context_path":
        copyContextPath();
        break;
      case "all_sessions":
        setAllSessions(!state().allSessions);
        break;
      case "archived_view":
        setArchivedView(!state().archivedView);
        break;
      case "diagnostics":
        exportDiagnostics();
        break;
      case "open_data_dir":
        openDataDirectory();
        break;
    }
  };
  const changeQuery = (value: string) => {
    query.set(value);
    props.client.setQuery(value);
  };
  const openAttachDialog = () => {
    if (pendingImages().length >= 8) {
      actionError.set("Eight images at most.");
      return;
    }
    attachPath.set("");
    attachError.set(null);
    attachOpen.set(true);
  };
  const addImagePath = (raw: string) => {
    const target = raw.trim();
    if (!target) {
      attachError.set("Image path is required.");
      return;
    }
    if (pendingImages().length >= 8) {
      attachError.set("Eight images at most.");
      return;
    }
    const result = parseActionResult(props.client.inspectImage(target));
    const image = result.image;
    if (!result.ok || !image) {
      attachError.set(result.error ?? "Could not attach this image.");
      return;
    }
    if (pendingImages().some((existing) => existing.path === image.path)) {
      attachError.set("This image is already attached.");
      return;
    }
    if (pendingImages().length >= 8) {
      attachError.set("Eight images at most.");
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
          attachError.set(result.error ?? "Could not open the image picker.");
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
      renameError.set("Session title is required.");
      return;
    }
    if (props.client.renameSession(id, title)) {
      renameError.set(null);
      renaming.set(null);
      renameDraft.set("");
      focusComposer(true);
    } else {
      renameError.set("Could not rename this session.");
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
      deleteError.set("Could not delete this session.");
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
      highlightsOpen() ||
      gitOpen() ||
      inboxOpen() ||
      sessionInfoOpen() ||
      projectOpen() ||
      attachOpen() ||
      worktreeOpen() ||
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
    if (highlightsOpen()) {
      highlightsOpen.set(false);
      return true;
    }
    if (gitOpen()) {
      gitOpen.set(false);
      return true;
    }
    if (inboxOpen()) {
      inboxOpen.set(false);
      return true;
    }
    if (undoOpen()) {
      undoOpen.set(false);
      undoPreview.set(null);
      undoError.set(null);
      return true;
    }
    if (worktreeOpen()) {
      worktreeOpen.set(false);
      worktreeBranch.set("");
      worktreeError.set(null);
      worktreeSubmitting.set(false);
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
      <StatusBar
        snapshot={state}
        onModelPress={() => {
          if (state().model === "NO MODEL") {
            openSettings("models");
          } else {
            openModelDialog();
          }
        }}
      />
      <If when={state().git.isRepo && (state().git.branch ?? "").length > 0}>
        <View
          testID="workspace-branch-bar"
          class="flex w-full shrink-0 flex-row flex-wrap items-center gap-2 border-b border-border bg-card px-3 py-1.5"
        >
          <BranchSelector
            branch={() => state().git.branch}
            dirty={() => state().git.dirty}
            ahead={() => state().git.ahead}
            behind={() => state().git.behind}
            canCreateWorktree={() =>
              state().worktrees.available && !state().busy
            }
            branchListReason={() =>
              "分支列表与切换不可用：宿主未提供分支列表或切换命令。"
            }
            newBranchReason={() =>
              "新建分支不可用：宿主未提供分支创建命令。"
            }
            newWorktreeReason={createWorktreeReason}
            onCreateWorktree={openCreateWorktree}
          />
          <If when={worktreeNotice() !== null}>
            <Text
              testID="worktree-notice"
              class="min-w-0 flex-1 truncate font-mono text-[11px] text-primary"
            >
              {`[OK] ${worktreeNotice() ?? ""}`}
            </Text>
          </If>
        </View>
      </If>
      <If when={statusEmptyHints().length > 0}>
        <View
          testID="status-empty-hints"
          class="flex w-full shrink-0 flex-row items-center gap-2 border-b border-border bg-background px-3 py-1.5"
        >
          <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">
            {statusEmptyHints().join(" · ")}
          </Text>
          <If when={state().model === "NO MODEL"}>
            <Button
              label="模型设置"
              variant="ghost"
              size="xs"
              accessibilityLabel="打开模型设置"
              onPress={() => openSettings("models")}
            />
          </If>
        </View>
      </If>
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
          onGit={openGitDialog}
          onInbox={openInboxDialog}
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
          <If when={recoveryNotice() !== null}>
            <View
              testID="recovery-notice"
              class="flex w-full min-w-0 shrink-0 flex-row items-center gap-2 px-3 pt-2"
            >
              <Text class="min-w-0 flex-1 font-mono text-[11px] font-bold text-primary">
                {`[OK] ${recoveryNotice() ?? ""}`}
              </Text>
              <Button
                label="DISMISS"
                variant="ghost"
                size="xs"
                accessibilityLabel="Dismiss recovery notice"
                onPress={() => recoveryNotice.set(null)}
              />
            </View>
          </If>
          <If when={recoveryView() !== null}>
            <View
              testID="recovery-strip"
              class="flex w-full min-w-0 shrink-0 flex-col px-3 pt-2"
            >
              <RecoveryCard
                view={recoveryView}
                onRecover={() => runRecovery("recover")}
                onReset={() => runRecovery("reset")}
                onExport={() => runRecovery("export")}
                onOpenDataDir={openRecoveryDataDir}
              />
            </View>
          </If>
          <If when={providerNotice() !== null}>
            <View
              testID="provider-notice-strip"
              class="flex w-full min-w-0 shrink-0 flex-col gap-2 px-3 pt-2"
            >
              <ProviderNotice
                notice={() => providerNotice()!}
                onSwitchBack={switchToPrimaryModel}
              />
            </View>
          </If>
          <If when={usageLimit() !== null}>
            <View
              testID="usage-limit-strip"
              class="flex w-full min-w-0 shrink-0 flex-col gap-2 px-3 pt-2"
            >
              <UsageLimitBanner
                limit={() => usageLimit()!}
                onSwitchModel={openModelDialog}
              />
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
            draft={draft}
            actionError={actionError}
            onDismissActionError={() => actionError.set(null)}
            onSampleFill={(sample) => {
              draft.set(sample.label);
              focusComposer(true);
            }}
            onOpenFolder={openProjectDialog}
            onNewChat={newChat}
            onSelectProject={switchProject}
            client={props.client}
            outputs={outputs}
            diffs={diffs}
            onRefresh={refresh}
            rewind={transcriptRewind}
          />
          <If when={state().turnStats.hasData}>
            <View class="flex w-full min-w-0 shrink-0 flex-col border-t border-border bg-background px-3">
              <TurnStatsRow stats={turnStats} />
            </View>
          </If>
          <If when={state().checkpoints.length > 0}>
            <View
              testID="checkpoint-timeline-strip"
              class="flex w-full min-w-0 shrink-0 flex-col border-t border-border bg-background px-4 py-2"
            >
              <CheckpointTimeline
                checkpoints={timelineItems}
                selectedId={selectedCheckpointId}
                onSelect={selectCheckpoint}
                previewRevertAvailable={checkpointPreviewAvailable}
                previewLoading={() =>
                  rewindLoading() || checkpointPatchLoading()
                }
                previewError={() =>
                  rewindPreviewError() ?? checkpointPatchError()
                }
                confirmingId={rewindConfirmingId}
                onRequestRevert={requestRewindCheckpoint}
                onRevert={(id) => confirmRewindCheckpoint(id, false)}
                onCancelRevert={cancelRewindCheckpoint}
                hideWhenEmpty
              />
            </View>
          </If>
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

      <TurnDoneToast
        notices={turnNotices}
        activeSessionId={() => state().activeId}
        foreground={() => false}
        onOpen={(notice) => {
          removeTurnNotice(notice.id);
          select(notice.sessionId);
        }}
        onMarkRead={(notice) => removeTurnNotice(notice.id)}
        onGoApprove={(notice) => {
          removeTurnNotice(notice.id);
          select(notice.sessionId);
        }}
        onDismiss={(notice) => removeTurnNotice(notice.id)}
      />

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
        toolPermissions={toolPermissionRows}
        toolPermissionsReason={toolPermissionsReason}
        onToolPermissionChange={changeToolPermission}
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

      <HighlightsDialog
        open={highlightsOpen}
        releases={() =>
          state().highlights.releases.map((release) => ({
            ...release,
            id: release.id ?? undefined,
          }))
        }
        hideVersion={() => state().highlights.hideCurrent}
        onOpenChange={(open) => {
          if (!open) {
            highlightsOpen.set(false);
          }
        }}
        onHideVersion={hideHighlightsVersion}
        onDismiss={() => highlightsOpen.set(false)}
      />

      <ProjectGitDialog
        open={gitOpen}
        onOpenChange={(open) => {
          gitOpen.set(open);
          if (!open) {
            focusComposer(true);
          }
        }}
        snapshot={state}
        client={props.client}
        onRefresh={refresh}
      />

      <InboxDialog
        open={inboxOpen}
        onOpenChange={(open) => {
          inboxOpen.set(open);
          if (!open) {
            focusComposer(true);
          }
        }}
        snapshot={state}
        client={props.client}
        onRefresh={refresh}
        onSelectSession={select}
        onError={(message) => actionError.set(message)}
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
            <DialogTitle text="命令面板" />
            <DialogDescription text="搜索并执行命令；不可用命令会显示原因，选择「打开设置」进入设置窗口。" />
          </DialogHeader>
          <DialogBody
            testID="command-palette"
            size="md"
            gutter={false}
            accessibilityLabel="命令面板"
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
              placeholder="搜索命令，例如「设置」..."
              empty="没有匹配的命令"
              autoFocus
              accessibilityLabel="命令面板"
            />
          </DialogBody>
          <DialogFooter>
            <Text class="font-mono text-[11px] text-muted-foreground">
              ↑↓ 选择 · Enter 执行 · Esc 关闭
            </Text>
            <View class="flex-1" />
            <Button
              label="关闭"
              variant="ghost"
              size="sm"
              accessibilityLabel="关闭命令面板"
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

      <SessionInfoHost
        open={sessionInfoOpen}
        onOpenChange={(open) => {
          sessionInfoOpen.set(open);
          if (!open) {
            focusComposer(true);
          }
        }}
        snapshot={state}
        client={props.client}
        onArchive={archiveActive}
        onRestore={restoreActive}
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
        onSelect={switchProject}
        onTrust={trustProject}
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

      <UndoPreviewDialog
        open={rewindDialogOpen}
        preview={rewindDialogPreview}
        error={rewindError}
        confirming={rewindConfirming}
        onOpenChange={(open) => {
          rewindDialogOpen.set(open);
          if (!open) {
            rewindDialogTargetId.set(null);
            rewindConfirmingId.set(null);
            rewindError.set(null);
            if (rewindPreview()?.canRewind) {
              rewindPreviewError.set(null);
            }
            rewindConfirming.set(false);
            focusComposer(true);
          }
        }}
        onConfirm={(_preview, overwriteConfirmed) => {
          const targetId = rewindDialogTargetId();
          if (targetId) {
            confirmRewindCheckpoint(targetId, overwriteConfirmed);
          }
        }}
      />

      <Dialog
        open={worktreeOpen()}
        onOpenChange={({ open }) => {
          worktreeOpen.set(open);
          if (!open) {
            worktreeBranch.set("");
            worktreeError.set(null);
            worktreeSubmitting.set(false);
            focusComposer(true);
          }
        }}
      >
        <DialogContent showCloseButton={false}>
          <DialogHeader>
            <DialogTitle text="新建工作树" />
            <DialogDescription text="输入新分支名；宿主会在当前仓库旁创建隔离工作树，并自动生成路径。" />
          </DialogHeader>
          <DialogBody
            testID="worktree-panel"
            size="sm"
            gutter={false}
            accessibilityLabel="新建工作树"
          >
            <Input
              testID="worktree-branch-input"
              value={worktreeBranch()}
              placeholder="feat/isolated-change"
              accessibilityLabel="新工作树分支名"
              autoFocus
              autoCorrect={false}
              submitBehavior="submit"
              disabled={worktreeSubmitting()}
              class="w-full"
              onChange={(event) => {
                worktreeBranch.set(event.value);
                worktreeError.set(null);
              }}
              onSubmit={() => createWorktree()}
            />
            <If when={createWorktreeReason() !== null}>
              <Text
                testID="worktree-reason"
                class="font-mono text-[11px] text-muted-foreground"
              >
                {createWorktreeReason() ?? ""}
              </Text>
            </If>
            <If when={worktreeError() !== null}>
              <Alert title="工作树创建失败" tone="danger" class="w-full">
                <Text
                  testID="worktree-error"
                  class="w-full font-mono text-[11px] text-foreground"
                >
                  {worktreeError() ?? ""}
                </Text>
              </Alert>
            </If>
          </DialogBody>
          <DialogFooter>
            <Button
              label="取消"
              variant="ghost"
              size="sm"
              accessibilityLabel="取消新建工作树"
              disabled={worktreeSubmitting()}
              onPress={() => {
                worktreeOpen.set(false);
                worktreeBranch.set("");
                worktreeError.set(null);
                worktreeSubmitting.set(false);
                focusComposer(true);
              }}
            />
            <Button
              label={worktreeSubmitting() ? "[~] 创建中…" : "创建工作树"}
              size="sm"
              accessibilityLabel="创建工作树"
              disabled={
                worktreeSubmitting() ||
                worktreeBranch().trim().length === 0 ||
                createWorktreeReason() !== null
              }
              onPress={createWorktree}
            />
          </DialogFooter>
        </DialogContent>
      </Dialog>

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
            <DialogTitle text="Rename session" />
          </DialogHeader>
          <DialogBody
            testID="rename-panel"
            size="sm"
            gutter={false}
            accessibilityLabel="Session title"
          >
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
            <If when={renameError() !== null}>
              <Alert title="RENAME FAILED" tone="danger" class="w-full">
                <Text testID="rename-error" class="w-full font-mono text-[11px] text-foreground">
                  {renameError() ?? ""}
                </Text>
              </Alert>
            </If>
          </DialogBody>
          <DialogFooter>
            <Button
              label="CANCEL"
              variant="ghost"
              size="sm"
              accessibilityLabel="Cancel rename"
              onPress={() => {
                renaming.set(null);
                renameDraft.set("");
                renameError.set(null);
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
            deleteError.set(null);
            focusComposer(true);
          }
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle text="Delete session?" />
            <AlertDialogDescription text={`Move "${pendingDeleteTitle()}" to trash?`} />
          </AlertDialogHeader>
          <DialogBody
            testID="delete-panel"
            size="sm"
            gutter={false}
            accessibilityLabel="Delete confirmation"
          >
            <Text class="w-full font-mono text-[11px] text-muted-foreground">
              Moves the session directory to host trash. Project files stay untouched.
            </Text>
            <If when={deleteError() !== null}>
              <Alert title="DELETE FAILED" tone="danger" class="w-full">
                <Text testID="delete-error" class="w-full font-mono text-[11px] text-foreground">
                  {deleteError() ?? ""}
                </Text>
              </Alert>
            </If>
          </DialogBody>
          <AlertDialogFooter>
            <AlertDialogCancel
              label="CANCEL"
              accessibilityLabel="Cancel delete"
              onPress={() => {
                pendingDelete.set(null);
                deleteError.set(null);
                focusComposer(true);
              }}
            />
            <Button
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

import { Scroll, setColorScheme, signal, Text, View } from "nsh";
import {
  Badge,
  Button,
  NoticeBanner,
  ReconnectBar,
  Theme,
  ToggleGroup,
  ToggleGroupItem,
} from "nsh-glyph";
import {
  ActivityInbox,
  ApprovalCard,
  CheckpointActions,
  ContextMeter,
  ModelEffortPicker,
  OAuthDeviceFlow,
  PlanCard,
  PlanHandoff,
  ProjectPicker,
  ProviderCard,
  QuestionCard,
  ThinkingBlock,
  TrustPrompt,
  UndoPreviewDialog,
  type ActivityItem,
  type ApprovalCardView,
  type CheckpointActionState,
  type ContextDetailsView,
  type ModelPickerChoice,
  type OAuthFlowState,
  type PlanCardStatus,
  type PlanCardView,
  type PlanHandoffState,
  type ProjectInspection,
  type ProjectPickerProject,
  type ProviderView,
  type QuestionCardRequest,
  type QuestionCardResponse,
  type QuestionCardView,
  type TrustPromptState,
  type UndoPreviewView,
} from "./components";
import { effortLabel } from "./reasoning";
import { ShowcaseP1 } from "./showcase-p1";
import { ShowcaseP2 } from "./showcase-p2";

Theme.selectTheme("ascii");
setColorScheme("light");

type Node = ReturnType<typeof View>;

function Section(props: {
  id: string;
  title: string;
  note?: string;
  children?: Node;
}) {
  return (
    <View
      testID={`showcase-${props.id}`}
      class="flex w-full min-w-0 flex-col gap-3 border-t border-border pt-4"
    >
      <View class="flex w-full min-w-0 flex-row flex-wrap items-baseline gap-2">
        <Text class="font-mono text-[13px] font-bold text-foreground">
          {props.title}
        </Text>
        <Text class="min-w-0 flex-1 font-mono text-[11px] text-muted-foreground">
          {props.note ?? ""}
        </Text>
      </View>
      {props.children}
    </View>
  );
}

function Case(props: {
  label: string;
  note?: string;
  children?: Node;
}) {
  return (
    <View class="flex min-w-[280px] flex-1 flex-col gap-3 bg-card p-3">
      <View class="flex w-full min-w-0 flex-col gap-0.5">
        <Text class="font-mono text-[11px] font-bold text-foreground">
          {props.label}
        </Text>
        <Text class="min-w-0 font-mono text-[11px] text-muted-foreground">
          {props.note ?? ""}
        </Text>
      </View>
      <View class="flex w-full min-w-0 flex-col gap-2">{props.children}</View>
    </View>
  );
}

function Grid(props: { children?: Node }) {
  return (
    <View class="flex w-full min-w-0 flex-row flex-wrap items-start gap-3">
      {props.children}
    </View>
  );
}

function ProjectPickerDemo() {
  const query = signal("/work/dot-code");
  const inspection = signal<ProjectInspection | null>({
    cwd: "/work/dot-code",
    root: "/work/dot-code",
    exists: true,
    branch: "main",
    trusted: false,
    isGit: true,
  });
  const inspecting = signal(false);
  const error = signal<string | null>(null);
  const selected = signal("/work/dot-code");
  const log = signal("SELECT /work/dot-code");
  const projects: ProjectPickerProject[] = [
    {
      cwd: "/work/dot-code",
      name: "dot-code",
      root: "/work/dot-code",
      branch: "main",
      trusted: true,
      exists: true,
      recent: true,
    },
    {
      cwd: "/work/notes",
      name: "notes",
      root: "/work/notes",
      branch: "release",
      trusted: false,
      exists: true,
      recent: true,
    },
    {
      cwd: "/work/archive",
      name: "archive",
      trusted: false,
      exists: false,
    },
  ];
  const inspect = (value: string) => {
    const path = value.trim();
    query.set(path);
    inspecting.set(true);
    if (path.length === 0) {
      inspection.set(null);
      error.set("Enter a directory to inspect.");
      inspecting.set(false);
      return;
    }
    error.set(null);
    if (path.includes("missing")) {
      inspection.set({
        cwd: path,
        root: path,
        exists: false,
        branch: "",
        trusted: false,
        isGit: false,
      });
    } else if (path.includes("notes")) {
      inspection.set({
        cwd: path,
        root: path,
        exists: true,
        branch: "",
        trusted: false,
        isGit: false,
      });
    } else {
      inspection.set({
        cwd: path,
        root: path,
        exists: true,
        branch: "main",
        trusted: path !== "/work/dot-code",
        isGit: true,
      });
    }
    inspecting.set(false);
  };
  return (
    <Grid>
      <Case
        label="Interactive picker"
        note="Debounced inspect; selection switches immediately; trust lives on the status row"
      >
        <ProjectPicker
          projects={projects}
          recentDirs={["/work/dot-code", "/work/notes"]}
          currentCwd={selected}
          query={query}
          inspecting={inspecting}
          inspection={inspection}
          error={error}
          onQueryChange={(value) => {
            query.set(value);
            inspecting.set(true);
          }}
          onInspect={inspect}
          onChooseFolder={() => log.set("CHOOSE FOLDER pressed")}
          onSelect={(project) => {
            selected.set(project.cwd);
            log.set(`SELECT ${project.cwd}`);
          }}
          onTrust={(project) => log.set(`TRUST ${project.cwd}`)}
          onAdd={(path) => {
            inspect(path);
            log.set(`ADD ${path}`);
          }}
        />
        <View class="flex flex-row flex-wrap gap-2">
          <Button
            label="VALID GIT"
            variant="ghost"
            size="xs"
            onPress={() => inspect("/work/dot-code")}
          />
          <Button
            label="NOT GIT"
            variant="ghost"
            size="xs"
            onPress={() => inspect("/work/notes")}
          />
          <Button
            label="MISSING"
            variant="ghost"
            size="xs"
            onPress={() => inspect("/work/missing")}
          />
        </View>
        <Text
          testID="project-picker-log"
          class="font-mono text-[11px] text-muted-foreground"
        >
          {log()}
        </Text>
      </Case>
      <Case
        label="Untrusted directory"
        note="Inspection succeeds; trust stays off until the user asks"
      >
        <ProjectPicker
          projects={projects}
          recentDirs={[]}
          currentCwd={() => "/work/notes"}
          query={() => "/work/notes"}
          inspection={() => ({
            cwd: "/work/notes",
            root: "/work/notes",
            exists: true,
            branch: "release",
            trusted: false,
            isGit: true,
          })}
          onTrust={(project) => log.set(`TRUST ${project.cwd} from status row`)}
        />
      </Case>
    </Grid>
  );
}

function TrustPromptDemo() {
  const state = signal<TrustPromptState>("pending");
  const log = signal("No trust decision yet");
  return (
    <Grid>
      <Case
        label="Pending → trusted"
        note="Trust enables project instructions and skills; it never restricts Bash"
      >
        <TrustPrompt
          projectPath={() => "~/Code/dot-code"}
          projectName={() => "dot-code"}
          state={state}
          onTrust={() => {
            state.set("submitting");
            setTimeout(() => {
              state.set("trusted");
              log.set("TRUSTED · AGENTS.md, skills and project commands enabled");
            }, 350);
          }}
          onDecline={() => {
            state.set("revoked");
            log.set("DECLINED · instructions stay off");
          }}
          onCancel={() => log.set("CANCELLED · no trust decision")}
          onRevoke={() => {
            state.set("revoked");
            log.set("REVOKED");
          }}
          onTrustAgain={() => {
            state.set("trusted");
            log.set("TRUSTED AGAIN");
          }}
        />
        <Text
          testID="trust-prompt-log"
          class="font-mono text-[11px] text-muted-foreground"
        >
          {log()}
        </Text>
      </Case>
      <Case label="Trusted" note="Collapsed row; revoke stays available">
        <TrustPrompt
          projectPath={() => "~/Code/dot-code"}
          state={() => "trusted"}
          onRevoke={() => log.set("REVOKE pressed")}
        />
      </Case>
      <Case label="Revoked" note="Instructions off; trust again is explicit">
        <TrustPrompt
          projectPath={() => "~/Code/dot-code"}
          state={() => "revoked"}
          onTrustAgain={() => log.set("TRUST AGAIN pressed")}
        />
      </Case>
    </Grid>
  );
}

function ModelEffortPickerDemo() {
  const model = signal("claude-sonnet-4-5");
  const effort = signal<string | null>("medium");
  const offline = signal(false);
  const switching = signal(false);
  const loading = signal(false);
  const log = signal("MODEL / claude-sonnet-4-5 · MEDIUM");
  const levelsFor = (id: string): string[] => {
    if (id === "gpt-5-codex") {
      return ["low", "medium", "high", "xhigh"];
    }
    if (id === "local-qwen") {
      return [];
    }
    return ["low", "medium", "high"];
  };
  const models: ModelPickerChoice[] = [
    {
      id: "claude-sonnet-4-5",
      label: "Claude Sonnet 4.5",
      description: "Balanced coding model",
      meta: "200k",
      badge: "default",
      favorite: true,
    },
    {
      id: "gpt-5-codex",
      label: "GPT-5 Codex",
      description: "Long-running refactors",
      meta: "256k",
      favorite: true,
    },
    {
      id: "gemini-2.5-pro",
      label: "Gemini 2.5 Pro",
      description: "Multimodal review",
      meta: "1M",
    },
    {
      id: "local-qwen",
      label: "Local Qwen",
      description: "Requires the local gateway",
      meta: "32k",
      disabled: true,
      disabledReason: "gateway offline",
    },
  ];
  return (
    <Grid>
      <Case
        label="Interactive"
        note="Choosing a model affects this session; SET DEFAULT stays explicit"
      >
        <ModelEffortPicker
          models={models}
          model={model}
          connection={() => "showcase"}
          effort={effort}
          efforts={() => levelsFor(model())}
          loading={loading}
          offline={offline}
          switching={switching}
          defaultModel={() => "gpt-5-codex"}
          onModelChange={(next) => {
            const supported = levelsFor(next);
            const clamped =
              effort() !== null && supported.includes(effort()!)
                ? effort()
                : supported.includes("medium")
                  ? "medium"
                  : null;
            model.set(next);
            effort.set(clamped);
            log.set(`MODEL / ${next} · ${effortLabel(clamped)}`);
          }}
          onEffortChange={(next) => {
            effort.set(next);
            log.set(`EFFORT / ${effortLabel(next)}`);
          }}
          onSetDefault={(next) => log.set(`DEFAULT / ${next}`)}
        />
        <View class="flex flex-row flex-wrap gap-2">
          <Button
            label="TOGGLE OFFLINE"
            variant="ghost"
            size="xs"
            onPress={() => offline.update((value) => !value)}
          />
          <Button
            label="TOGGLE SWITCHING"
            variant="ghost"
            size="xs"
            onPress={() => switching.update((value) => !value)}
          />
          <Button
            label="TOGGLE LOADING"
            variant="ghost"
            size="xs"
            onPress={() => loading.update((value) => !value)}
          />
        </View>
        <Text
          testID="model-effort-log"
          class="font-mono text-[11px] text-muted-foreground"
        >
          {log()}
        </Text>
      </Case>
      <Case label="Offline" note="Model and effort changes are disabled with a reason">
        <ModelEffortPicker
          testID="model-effort-picker-offline"
          models={models.slice(0, 2)}
          model={() => "claude-sonnet-4-5"}
          connection={() => "showcase"}
          effort={() => "high"}
          efforts={["low", "medium", "high"]}
          offline={true}
          defaultModel={() => "claude-sonnet-4-5"}
          onModelChange={() => {}}
          onEffortChange={() => {}}
        />
      </Case>
    </Grid>
  );
}

function makePlan(
  status: PlanCardStatus,
  revision: PlanCardView["revision"],
  progress: "pending" | "running" | "done",
): PlanCardView {
  return {
    id: "plan-word-count",
    goal: "Add word_count and cover it with tests",
    summary: "Keep the public surface to one function and one CLI flag.",
    status,
    tasks: {
      title: "Implementation",
      items: [
        {
          id: "task-1",
          title: "Add word_count to src/lib.rs",
          status:
            progress === "done"
              ? "completed"
              : progress === "running"
                ? "completed"
                : "pending",
        },
        {
          id: "task-2",
          title: "Cover empty, unicode and punctuation",
          status:
            progress === "done"
              ? "completed"
              : progress === "running"
                ? "in_progress"
                : "pending",
        },
        {
          id: "task-3",
          title: "Wire the CLI flag",
          status: progress === "done" ? "completed" : "pending",
          detail: "estimate 10 lines",
        },
      ],
    },
    files: [
      { path: "src/lib.rs", action: "modify", added: 24, removed: 2, binary: false },
      {
        path: "tests/word_count.rs",
        action: "create",
        added: 42,
        removed: 0,
        binary: false,
      },
    ],
    revision,
  };
}

function PlanCardDemo() {
  const log = signal("PLAN / awaiting confirmation");
  const awaiting = makePlan(
    "awaiting_confirmation",
    {
      number: 2,
      addedItemIds: ["task-3"],
      changedItemIds: ["task-2"],
      removedItemIds: ["task-old"],
    },
    "pending",
  );
  return (
    <Grid>
      <Case
        label="Awaiting confirmation · rev 2"
        note="Revision marks [new] / [rev], file estimate, confirm and revise"
      >
        <PlanCard
          plan={() => awaiting}
          onConfirm={() => log.set("CONFIRM PLAN")}
          onRevise={() => log.set("REVISE PLAN")}
        />
        <Text class="font-mono text-[11px] text-muted-foreground">{log()}</Text>
      </Case>
      <Case label="Executing" note="Steps follow the same task items">
        <PlanCard
          plan={() =>
            makePlan(
              "executing",
              {
                number: 3,
                addedItemIds: [],
                changedItemIds: [],
                removedItemIds: [],
              },
              "running",
            )
          }
        />
      </Case>
      <Case label="Completed" note="Collapsed by default into one summary row">
        <PlanCard
          plan={() =>
            makePlan(
              "completed",
              {
                number: 4,
                addedItemIds: [],
                changedItemIds: [],
                removedItemIds: [],
              },
              "done",
            )
          }
        />
      </Case>
      <Case label="Draft" note="Still streaming; no confirm action is promised">
        <PlanCard
          plan={() =>
            makePlan(
              "draft",
              {
                number: 1,
                addedItemIds: [],
                changedItemIds: [],
                removedItemIds: [],
              },
              "pending",
            )
          }
        />
      </Case>
    </Grid>
  );
}

function PlanHandoffDemo() {
  const state = signal<PlanHandoffState>("awaiting");
  const log = signal("Awaiting the start decision");
  return (
    <Grid>
      <Case
        label="Interactive handoff"
        note="Replaces the composer; Modify opens an inline note; no modal"
      >
        <PlanHandoff
          state={state}
          prompt={() => "Ready to start coding?"}
          startedAt={() => new Date().toISOString()}
          planTitle={() => "Add word_count"}
          onStart={() => {
            state.set("started");
            log.set("START CODING · switched to Act");
          }}
          onEdit={(note) => log.set(`MODIFY PLAN / ${note}`)}
          onThinkAgain={() => {
            state.set("cancelled");
            log.set("THINK AGAIN · draft preserved");
          }}
          onCancelEdit={() => log.set("EDIT CANCELLED")}
        />
        <View class="flex flex-row flex-wrap gap-2">
          <Button
            label="AWAITING"
            variant="ghost"
            size="xs"
            onPress={() => state.set("awaiting")}
          />
          <Button
            label="STARTED"
            variant="ghost"
            size="xs"
            onPress={() => state.set("started")}
          />
          <Button
            label="CANCELLED"
            variant="ghost"
            size="xs"
            onPress={() => state.set("cancelled")}
          />
        </View>
        <Text class="font-mono text-[11px] text-muted-foreground">{log()}</Text>
      </Case>
      <Case label="Cancelled" note="Plan mode kept; draft preserved">
        <PlanHandoff state={() => "cancelled"} />
      </Case>
    </Grid>
  );
}

const approvalOptions = [
  {
    id: "once",
    label: "Allow once",
    action: "allow_once" as const,
    disabled: false,
    reason: null,
  },
  {
    id: "session",
    label: "Allow for session",
    action: "allow_session" as const,
    disabled: false,
    reason: null,
  },
  {
    id: "always",
    label: "Always allow",
    action: "allow_always" as const,
    disabled: false,
    reason: null,
  },
  {
    id: "deny",
    label: "Deny",
    action: "deny" as const,
    disabled: false,
    reason: null,
  },
];

function ApprovalCardDemo() {
  const pending: ApprovalCardView = {
    request: {
      id: "approval-1",
      kind: "command",
      title: "Allow this command?",
      body: "The command removes the build directory.",
      tool: "bash",
      command: "rm -rf build",
      paths: ["build"],
      preview: "$ rm -rf build",
      risk: "medium",
      riskLabel: "deletes build output",
      defaultOptionId: "deny",
      options: approvalOptions,
      note: {
        label: "Reason or note",
        placeholder: "Optional note for the agent",
        required: false,
      },
      expiresAt: null,
    },
    resolution: null,
  };
  const live = signal<ApprovalCardView>(pending);
  const log = signal("PENDING / default focus rests on Deny");
  const decide = (optionId: string, outcome: "allowed_once" | "allowed_session" | "allowed_always" | "denied", note: string | null) => {
    live.set({ ...pending, resolution: { outcome, optionId, note } });
    log.set(`DECIDED / ${outcome}${note ? ` · ${note}` : ""}`);
  };
  const highRisk: ApprovalCardView = {
    request: {
      id: "approval-2",
      kind: "file_write",
      title: "Write these files?",
      body: "The patch rewrites three tracked files.",
      tool: "bash",
      command: "cargo fmt",
      paths: ["src/lib.rs", "src/main.rs", "tests/word_count.rs"],
      preview: "3 files · +66 −4",
      risk: "high",
      riskLabel: "overwrites 3 files",
      defaultOptionId: "deny",
      options: approvalOptions.filter((option) => option.action !== "allow_always"),
      note: null,
      expiresAt: null,
    },
    resolution: null,
  };
  const critical: ApprovalCardView = {
    request: {
      id: "approval-3",
      kind: "command",
      title: "Allow this destructive command?",
      body: "The command targets a path outside the project and cannot be undone.",
      tool: "bash",
      command: "rm -rf ../shared-data",
      paths: ["../shared-data"],
      preview: "$ rm -rf ../shared-data",
      risk: "critical",
      riskLabel: "deletes files outside the project",
      defaultOptionId: "deny",
      options: approvalOptions.filter(
        (option) =>
          option.action === "allow_once" || option.action === "deny",
      ),
      note: null,
      expiresAt: null,
    },
    resolution: null,
  };
  const resolved: ApprovalCardView = {
    ...pending,
    resolution: {
      outcome: "denied",
      optionId: "deny",
      note: "Keep the build directory for the profiling run.",
    },
  };
  const allowed: ApprovalCardView = {
    ...highRisk,
    resolution: { outcome: "allowed_once", optionId: "once", note: null },
  };
  return (
    <Grid>
      <Case
        label="Command · pending"
        note="DecisionCard options with safe default; Allow always is dropped for high risk"
      >
        <ApprovalCard
          approval={live}
          onDecide={(decision) =>
            decide(decision.optionId, decision.outcome, decision.note)
          }
          onCancel={() => log.set("CANCEL pressed")}
        />
        <Text
          testID="approval-log"
          class="font-mono text-[11px] text-muted-foreground"
        >
          {log()}
        </Text>
      </Case>
      <Case
        label="High risk · persistent options removed"
        note="Only once and deny remain; danger uses both symbol and words"
      >
        <ApprovalCard approval={() => highRisk} />
      </Case>
      <Case
        label="Critical · no session or always"
        note="Even a disabled persistent choice is never offered"
      >
        <ApprovalCard approval={() => critical} />
      </Case>
      <Case label="Resolved · denied with note" note="Folds into one transcript line">
        <ApprovalCard approval={() => resolved} />
      </Case>
      <Case label="Resolved · allowed once" note="The decision is frozen">
        <ApprovalCard approval={() => allowed} />
      </Case>
    </Grid>
  );
}

function ThinkingBlockDemo() {
  const longText = Array.from(
    { length: 12 },
    (_, index) =>
      `reasoning line ${index + 1}: trace the call chain and verify the failing branch`,
  ).join("\n");
  return (
    <Grid>
      <Case label="Running · collapsed" note="Braille marker plus elapsed time">
        <ThinkingBlock
          text={() => "Inspecting the failing test first..."}
          running={true}
          elapsedMs={() => 4200}
        />
      </Case>
      <Case
        label="Expanded · tail window 6 lines"
        note="Earlier lines are summarized; recent lines stay readable"
      >
        <ThinkingBlock
          text={() => longText}
          defaultCollapsed={false}
          maxLines={6}
          elapsedMs={() => 12_400}
        />
      </Case>
      <Case label="Interrupted" note="Stopped marker; no live motion">
        <ThinkingBlock
          text={() => "The previous run was stopped before the plan completed."}
          defaultCollapsed={false}
          interrupted={true}
        />
      </Case>
    </Grid>
  );
}

function contextDetails(
  estimated: number,
  free: number | null,
  manual = false,
): ContextDetailsView {
  const toolResult = Math.round(estimated * 0.55);
  return {
    estimatedTokens: estimated,
    breakdown: {
      systemTokens: 3100,
      toolSchemaTokens: 420,
      toolResultTokens: toolResult,
      messageTokens: Math.max(0, estimated - 3520 - toolResult),
    },
    freeTokens: free,
    cacheReadTokens: Math.round(estimated * 0.4),
    compactionThresholdTokens: 128000,
    manualCompactionAvailable: manual,
  };
}

function ContextMeterDemo() {
  return (
    <Grid>
      <Case
        label="Normal · 25%"
        note="Open the pill for breakdown, cache hit, free tokens, threshold, and disabled compaction"
      >
        <View class="flex flex-row items-center">
          <ContextMeter
            usedTokens={() => 32400}
            contextWindow={() => 128000}
            details={() => contextDetails(31120, 95600)}
          />
        </View>
      </Case>
      <Case label="Near full · 87%" note="Signal orange at 80% and above">
        <View class="flex flex-row items-center">
          <ContextMeter
            usedTokens={() => 111400}
            contextWindow={() => 128000}
            details={() => contextDetails(111000, 16600)}
          />
        </View>
      </Case>
      <Case label="Overflow" note="Destructive tone and an explicit overflow notice">
        <View class="flex flex-row items-center">
          <ContextMeter
            usedTokens={() => 139000}
            contextWindow={() => 128000}
            details={() => contextDetails(138000, 0)}
          />
        </View>
      </Case>
      <Case label="Window unknown" note="Shows the used total and does not guess a limit">
        <View class="flex flex-row items-center">
          <ContextMeter usedTokens={() => 12000} contextWindow={() => null} />
        </View>
      </Case>
      <Case label="Compacting" note="Shimmer replaces the numeric label">
        <View class="flex flex-row items-center">
          <ContextMeter
            usedTokens={() => 50000}
            contextWindow={() => 128000}
            details={() => contextDetails(49000, 78000)}
            compacting={() => true}
          />
        </View>
      </Case>
    </Grid>
  );
}

function CheckpointActionsDemo() {
  const state = signal<CheckpointActionState>("pending");
  const log = signal("PENDING / decision needed");
  const checkpoint = {
    id: "cp-3",
    turn: 3,
    fileCount: 2,
    createdAt: new Date().toISOString(),
    files: [
      { path: "src/lib.rs", added: 14, removed: 2 },
      { path: "tests/word_count.rs", added: 42, removed: 0 },
    ],
  };
  return (
    <Grid>
      <Case
        label="Interactive · pending"
        note="Keep, Discard, or Revise inline; nothing opens a modal"
      >
        <CheckpointActions
          checkpoint={checkpoint}
          state={state}
          onKeep={() => {
            state.set("kept");
            log.set("KEPT / changes stay on disk");
          }}
          onDiscard={() => {
            state.set("discarded");
            log.set("DISCARDED / undo preview opens in the workspace");
          }}
          onRevise={(note) => {
            state.set("kept");
            log.set(`REVISE / note added to the composer: ${note}`);
          }}
          onCancel={() => {
            state.set("pending");
            log.set("CANCELLED");
          }}
        />
        <View class="flex flex-row flex-wrap gap-2">
          <Button
            label="PENDING"
            variant="ghost"
            size="xs"
            onPress={() => state.set("pending")}
          />
          <Button
            label="EDITING"
            variant="ghost"
            size="xs"
            onPress={() => state.set("editing")}
          />
          <Button
            label="KEPT"
            variant="ghost"
            size="xs"
            onPress={() => state.set("kept")}
          />
          <Button
            label="DISCARDED"
            variant="ghost"
            size="xs"
            onPress={() => state.set("discarded")}
          />
          <Button
            label="EXPIRED"
            variant="ghost"
            size="xs"
            onPress={() => state.set("expired")}
          />
        </View>
        <Text class="font-mono text-[11px] text-muted-foreground">{log()}</Text>
      </Case>
      <Case label="Editing" note="Inline note entry; checkpoint stays intact until answered">
        <CheckpointActions
          checkpoint={checkpoint}
          state={() => "editing"}
          onRevise={(note) => log.set(`REVISE / ${note}`)}
        />
      </Case>
      <Case label="Kept" note="Collapsed receipt">
        <CheckpointActions checkpoint={checkpoint} state={() => "kept"} />
      </Case>
      <Case
        label="Expired · still pending"
        note="Window closed, but the checkpoint remains until answered"
      >
        <CheckpointActions checkpoint={checkpoint} state={() => "expired"} />
      </Case>
    </Grid>
  );
}

function UndoPreviewDemo() {
  const open = signal(false);
  const preview = signal<UndoPreviewView | null>(null);
  const error = signal<string | null>(null);
  const log = signal("Dry run only until you confirm.");
  const openWith = (mode: "clean" | "risk" | "blocked" | "error") => {
    error.set(null);
    preview.set(null);
    if (mode === "error") {
      error.set("step 2 has no recorded patch");
      open.set(true);
      return;
    }
    if (mode === "blocked") {
      preview.set({
        sessionId: "demo",
        step: 2,
        canRevert: false,
        overwriteCount: 0,
        reason:
          "Every file in this step changed again after it was recorded.",
        files: [
          {
            path: "src/lib.rs",
            status: "preserve",
            added: 14,
            removed: 2,
            detail: "newer edits kept",
          },
        ],
      });
    } else if (mode === "risk") {
      preview.set({
        sessionId: "demo",
        step: 3,
        canRevert: true,
        overwriteCount: 1,
        reason: null,
        files: [
          {
            path: "src/lib.rs",
            status: "restore",
            added: 14,
            removed: 2,
            detail: "patch applies backwards cleanly",
          },
          {
            path: "notes.txt",
            status: "preserve",
            added: 2,
            removed: 0,
            detail: "edited after this step",
          },
          {
            path: "scratch.txt",
            status: "delete",
            added: 9,
            removed: 0,
            detail: "created by this step",
          },
          {
            path: "config.json",
            status: "overwrite",
            added: 3,
            removed: 1,
            detail: "newer edits overlap this step",
          },
        ],
      });
    } else {
      preview.set({
        sessionId: "demo",
        step: 1,
        canRevert: true,
        overwriteCount: 0,
        reason: null,
        files: [
          {
            path: "src/lib.rs",
            status: "restore",
            added: 24,
            removed: 2,
          },
          {
            path: "tests/word_count.rs",
            status: "delete",
            added: 42,
            removed: 0,
          },
        ],
      });
    }
    open.set(true);
  };
  return (
    <Case
      label="Dry-run dialog"
      note="Preview never writes to disk; overwrite risk needs a second confirmation; revert stays whole-step"
    >
      <View class="flex flex-row flex-wrap gap-2">
        <Button label="CLEAN PREVIEW" size="sm" onPress={() => openWith("clean")} />
        <Button
          label="OVERWRITE RISK"
          variant="destructive"
          size="sm"
          onPress={() => openWith("risk")}
        />
        <Button
          label="NO SAFE FILE"
          variant="outline"
          size="sm"
          onPress={() => openWith("blocked")}
        />
        <Button
          label="PREVIEW ERROR"
          variant="ghost"
          size="sm"
          onPress={() => openWith("error")}
        />
      </View>
      <Text class="font-mono text-[11px] text-muted-foreground">{log()}</Text>
      <UndoPreviewDialog
        open={open}
        preview={preview}
        error={error}
        onOpenChange={(next) => open.set(next)}
        onConfirm={(value, overwriteConfirmed) => {
          log.set(
            `CONFIRMED / step ${value.step} / overwrite=${
              overwriteConfirmed ? "yes" : "no"
            } / demo only`,
          );
          open.set(false);
        }}
      />
    </Case>
  );
}

function ActivityInboxDemo() {
  const items = signal<ActivityItem[]>([
    {
      id: "s1",
      title: "Fix login flow",
      project: "dot-code",
      kind: "running",
      meta: "01:12",
      canStop: true,
    },
    {
      id: "s2",
      title: "Audit storage",
      project: "dot-code",
      kind: "unread",
      meta: "2m ago",
      read: false,
      body: "The storage audit found two orphaned session locks.\nReview the recovery report before clearing them.",
    },
    {
      id: "s3",
      title: "Migrate billing",
      project: "billing",
      kind: "failed",
      meta: "4m ago",
      reason: "exit 1 · stream closed",
    },
    {
      id: "s4",
      title: "Update docs",
      project: "notes",
      kind: "idle",
      meta: "1h ago",
      read: true,
    },
  ]);
  const log = signal("Select a filter or an action");
  return (
    <Grid>
      <Case
        label="Interactive inbox"
        note="Running, unread and failed groups; the open session is never unread"
      >
        <ActivityInbox
          items={items}
          onOpen={(item) => {
            items.update((list) =>
              list.map((entry) =>
                entry.id === item.id
                  ? { ...entry, kind: "idle", read: true }
                  : entry,
              ),
            );
            log.set(`OPEN ${item.title} · marked read`);
          }}
          onStop={(item) => {
            items.update((list) =>
              list.map((entry) =>
                entry.id === item.id
                  ? { ...entry, kind: "idle", read: true, meta: "stopped" }
                  : entry,
              ),
            );
            log.set(`STOP ${item.title}`);
          }}
          onMarkRead={(item) => {
            items.update((list) =>
              list.map((entry) =>
                entry.id === item.id
                  ? { ...entry, kind: "idle", read: true }
                  : entry,
              ),
            );
            log.set(`READ ${item.title}`);
          }}
          onOpenError={(item) =>
            log.set(`ERROR OUTPUT ${item.title} / ${item.reason ?? ""}`)
          }
        />
        <Text
          testID="activity-log"
          class="font-mono text-[11px] text-muted-foreground"
        >
          {log()}
        </Text>
      </Case>
      <Case label="Read-only host" note="canAct=false disables every action with a reason">
        <ActivityInbox
          items={items}
          canAct={false}
          onOpen={() => {}}
          onStop={() => {}}
        />
      </Case>
      <Case label="Empty" note="No badge or count at zero">
        <ActivityInbox items={() => []} />
      </Case>
    </Grid>
  );
}

function ProviderCardDemo() {
  const log = signal("Connections list state, protocol and default marker");
  const providers: ProviderView[] = [
    {
      name: "chatgpt",
      label: "ChatGPT",
      protocol: "oauth",
      apiBase: "https://chatgpt.com/backend-api",
      modelCount: 6,
      state: "signedIn",
      default: true,
      credential: "oauth account ready",
    },
    {
      name: "anthropic",
      label: "Anthropic",
      protocol: "api_key",
      apiBase: "https://api.anthropic.com",
      modelCount: 4,
      state: "signedOut",
      credential: "missing ANTHROPIC_API_KEY",
    },
    {
      name: "gateway",
      label: "Local gateway",
      protocol: "local",
      apiBase: "http://127.0.0.1:8080/v1",
      modelCount: 0,
      state: "error",
      error: "ECONNREFUSED · gateway unreachable",
    },
    {
      name: "vertex",
      label: "Vertex",
      protocol: "api_key",
      modelCount: 0,
      state: "unconfigured",
    },
    {
      name: "test",
      label: "Testing connection",
      protocol: "api_key",
      apiBase: "https://api.example.com/v1",
      modelCount: 2,
      state: "testing",
    },
  ];
  return (
    <Grid>
      <Case
        label="Provider list"
        note="Keys stay hidden; the failure reason sits on the row; default is explicit"
      >
        <ProviderCard
          providers={providers}
          canAdd={true}
          onConnect={(provider) => log.set(`CONNECT ${provider.label}`)}
          onTest={(provider) => log.set(`TEST ${provider.label}`)}
          onRetry={(provider) => log.set(`RETRY ${provider.label}`)}
          onSetDefault={(provider) => log.set(`DEFAULT ${provider.label}`)}
          onAdd={() => log.set("ADD PROVIDER")}
        />
        <Text
          testID="provider-log"
          class="font-mono text-[11px] text-muted-foreground"
        >
          {log()}
        </Text>
      </Case>
      <Case label="Add unavailable" note="Disabled with an explicit reason">
        <ProviderCard
          providers={providers.slice(0, 2)}
          canAdd={false}
          addReason="Connection editing is unavailable while the host is read-only."
          onAdd={() => {}}
          onConnect={() => {}}
        />
      </Case>
    </Grid>
  );
}

function OAuthDeviceFlowDemo() {
  const state = signal<OAuthFlowState>("waiting");
  const expiresAt = signal<number | null>(Date.now() + 120_000);
  const url = signal<string | null>(
    "https://auth.example.dev/device?user_code=ABCD-EFGH",
  );
  const code = signal<string | null>("ABCD-EFGH");
  const log = signal("WAITING / waiting for authorization");
  const dialogOpen = signal(false);
  const dialogState = signal<OAuthFlowState>("ready");
  return (
    <Grid>
      <Case
        label="Interactive embedded flow"
        note="Browser opens only on an explicit press; expiresAt is in milliseconds"
      >
        <OAuthDeviceFlow
          embedded={true}
          providerName={() => "ChatGPT"}
          state={state}
          verificationUrl={url}
          userCode={code}
          account={() => "dev@example.com"}
          expiresAt={expiresAt}
          onOpenBrowser={() => log.set("OPEN BROWSER requested")}
          onCopyCode={() => log.set("COPY CODE requested")}
          onCancel={() => {
            state.set("denied");
            log.set("CANCELLED");
          }}
          onRestart={() => {
            state.set("waiting");
            expiresAt.set(Date.now() + 120_000);
            log.set("NEW CODE");
          }}
          onDone={() => log.set("DONE")}
        />
        <View class="flex flex-row flex-wrap gap-2">
          <Button
            label="READY"
            variant="ghost"
            size="xs"
            onPress={() => state.set("ready")}
          />
          <Button
            label="WAITING"
            variant="ghost"
            size="xs"
            onPress={() => {
              state.set("waiting");
              expiresAt.set(Date.now() + 120_000);
            }}
          />
          <Button
            label="SUCCESS"
            variant="ghost"
            size="xs"
            onPress={() => state.set("success")}
          />
          <Button
            label="EXPIRED"
            variant="ghost"
            size="xs"
            onPress={() => {
              state.set("expired");
              expiresAt.set(Date.now() - 5000);
            }}
          />
          <Button
            label="DENIED"
            variant="ghost"
            size="xs"
            onPress={() => state.set("denied")}
          />
          <Button
            label="NO BROWSER"
            variant="ghost"
            size="xs"
            onPress={() => state.set("browserUnavailable")}
          />
          <Button
            label="OPEN DIALOG"
            variant="outline"
            size="xs"
            onPress={() => {
              dialogState.set("waiting");
              expiresAt.set(Date.now() + 120_000);
              dialogOpen.set(true);
            }}
          />
        </View>
        <Text
          testID="oauth-log"
          class="font-mono text-[11px] text-muted-foreground"
        >
          {log()}
        </Text>
      </Case>
      <Case
        label="Browser unavailable"
        note="URL and code stay visible for manual entry; Open Browser is disabled with a reason"
      >
        <OAuthDeviceFlow
          embedded={true}
          providerName={() => "ChatGPT"}
          state={() => "browserUnavailable"}
          verificationUrl={url}
          userCode={code}
          onOpenBrowser={() => {}}
          onRestart={() => log.set("NEW CODE")}
        />
      </Case>
      <Case label="Success" note="Account shown; polling stops">
        <OAuthDeviceFlow
          embedded={true}
          providerName={() => "ChatGPT"}
          state={() => "success"}
          account={() => "dev@example.com"}
          expiresAt={() => Date.now() + 3_600_000}
          onDone={() => log.set("DONE")}
        />
      </Case>
      <Case label="Denied" note="Provider refused the authorization">
        <OAuthDeviceFlow
          embedded={true}
          providerName={() => "ChatGPT"}
          state={() => "denied"}
          onRestart={() => log.set("NEW CODE")}
        />
      </Case>
      <OAuthDeviceFlow
        embedded={false}
        open={dialogOpen}
        providerName={() => "ChatGPT"}
        state={dialogState}
        verificationUrl={url}
        userCode={code}
        expiresAt={expiresAt}
        onOpenChange={(next) => dialogOpen.set(next)}
        onOpenBrowser={() => log.set("OPEN BROWSER requested")}
        onCopyCode={() => log.set("COPY CODE requested")}
        onCancel={() => {
          dialogOpen.set(false);
          log.set("CANCELLED");
        }}
        onRestart={() => {
          dialogState.set("waiting");
          log.set("NEW CODE");
        }}
        onDone={() => dialogOpen.set(false)}
      />
    </Grid>
  );
}

const questionRequest: QuestionCardRequest = {
  id: "q-clarify",
  title: "Clarify the implementation",
  description: "Answer the prompts in order; nothing is sent until the final submit.",
  questions: [
    {
      id: "scope",
      kind: "single_select",
      prompt: "Which target should change?",
      description: "Pick one; Other lets you type a different target.",
      required: true,
      options: [
        { id: "api", label: "API", description: "Public interface" },
        { id: "cli", label: "CLI", description: "Command entry point" },
        {
          id: "legacy",
          label: "Legacy module",
          description: "Not editable here",
          disabled: true,
          disabledReason: "frozen for this release",
        },
      ],
      allowOther: true,
      otherLabel: "Other target",
    },
    {
      id: "checks",
      kind: "multi_select",
      prompt: "Which checks should block the merge?",
      required: true,
      options: [
        { id: "unit", label: "Unit tests" },
        { id: "lint", label: "Clippy" },
        { id: "acceptance", label: "Acceptance fixture" },
      ],
      minSelections: 1,
      maxSelections: 2,
    },
    {
      id: "notes",
      kind: "boolean",
      prompt: "Should the change be documented?",
      required: true,
    },
    {
      id: "extra",
      kind: "text",
      prompt: "Anything else the agent should know?",
      required: false,
      placeholder: "Optional context",
    },
  ],
  allowSkip: true,
  submitLabel: "Apply",
};

function QuestionCardDemo() {
  const generation = signal(0);
  const view = signal<QuestionCardView>({
    request: questionRequest,
    response: null,
  });
  const invalid = signal<string | null>(null);
  const log = signal("WAITING / answer each required question");
  const reset = () => {
    generation.update((value) => value + 1);
    view.set({
      request: { ...questionRequest, id: `q-clarify-${generation()}` },
      response: null,
    });
    invalid.set(null);
    log.set("WAITING / reset");
  };
  const finish = (response: QuestionCardResponse) => {
    view.set({ ...view(), response });
    log.set(`${response.outcome.toUpperCase()} / ${response.answers.length} answers`);
  };
  return (
    <Grid>
      <Case
        label="Interactive · four kinds + Other"
        note="Single, multi with bounds, yes/no and text; keyboard 1–9, Enter, Esc"
      >
        <QuestionCard
          question={view}
          invalidReason={invalid}
          onSubmit={finish}
          onSkip={finish}
          onCancel={finish}
        />
        <View class="flex flex-row flex-wrap gap-2">
          <Button label="RESET" variant="ghost" size="xs" onPress={reset} />
          <Button
            label="SHOW VALIDATION"
            variant="ghost"
            size="xs"
            onPress={() => invalid.set("Answer the required scope question first.")}
          />
        </View>
        <Text
          testID="question-log"
          class="font-mono text-[11px] text-muted-foreground"
        >
          {log()}
        </Text>
      </Case>
      <Case label="Validation" note="Invalid reason appears under the active prompt">
        <QuestionCard
          question={() => ({
            request: {
              ...questionRequest,
              id: "q-validation",
              questions: [questionRequest.questions[0]],
            },
            response: null,
          })}
          invalidReason={() => "Choose one option to continue."}
        />
      </Case>
      <Case label="Answered · read-only" note="Resolved summary from the response event">
        <QuestionCard
          question={() => ({
            request: questionRequest,
            response: {
              outcome: "answered",
              answers: [
                {
                  questionId: "scope",
                  selected: ["api"],
                  text: null,
                  boolean: null,
                  other: null,
                  skipped: false,
                },
                {
                  questionId: "checks",
                  selected: ["unit", "lint"],
                  text: null,
                  boolean: null,
                  other: null,
                  skipped: false,
                },
              ],
            },
          })}
        />
      </Case>
      <Case label="Skipped" note="Explicit skip outcome; no answers are sent">
        <QuestionCard
          question={() => ({
            request: questionRequest,
            response: { outcome: "skipped", answers: [] },
          })}
        />
      </Case>
    </Grid>
  );
}

function ReconnectDemo() {
  const state = signal<
    "disconnected" | "reconnecting" | "recovered" | "abandoned"
  >("reconnecting");
  const attempt = signal(2);
  const log = signal("RECONNECTING 2/5");
  return (
    <Grid>
      <Case
        label="ReconnectBar (library)"
        note="Interactive simulation; here the retry handler really changes state"
      >
        <ReconnectBar
          state={state()}
          attempt={attempt()}
          maxAttempts={5}
          message="The current turn is still open and resumes when the connection returns."
          animated={false}
          onRetry={() => {
            state.set("reconnecting");
            attempt.update((value) => value + 1);
            log.set(`RETRY / attempt ${attempt()}`);
          }}
          onCancel={() => {
            state.set("abandoned");
            log.set("CANCELLED / reconnection stopped");
          }}
        />
        <View class="flex flex-row flex-wrap gap-2">
          <Button
            label="DISCONNECTED"
            variant="ghost"
            size="xs"
            onPress={() => {
              state.set("disconnected");
              attempt.set(0);
            }}
          />
          <Button
            label="RECONNECTING"
            variant="ghost"
            size="xs"
            onPress={() => {
              state.set("reconnecting");
              attempt.set(1);
            }}
          />
          <Button
            label="RECOVERED"
            variant="ghost"
            size="xs"
            onPress={() => state.set("recovered")}
          />
          <Button
            label="ABANDONED"
            variant="ghost"
            size="xs"
            onPress={() => state.set("abandoned")}
          />
        </View>
        <Text class="font-mono text-[11px] text-muted-foreground">{log()}</Text>
      </Case>
      <Case
        label="Host degradation"
        note="The host reports can_retry_now=false until a wake-up control exists"
      >
        <NoticeBanner
          tone="warning"
          title="RECONNECTING · MANUAL RETRY UNAVAILABLE"
          body="The workspace shows the retry budget and asks the user to wait or cancel. It does not render a retry button that cannot wake the host."
        />
        <Text class="font-mono text-[11px] text-muted-foreground">
          can_retry_now=false · can_cancel=true
        </Text>
      </Case>
    </Grid>
  );
}

export function Showcase() {
  const theme = signal("ascii");
  const scheme = signal<"light" | "dark" | "system">("light");
  const pickTheme = (id: string) => {
    Theme.selectTheme(id);
    theme.set(id);
  };
  const pickScheme = (value: string) => {
    const next = value as "light" | "dark" | "system";
    setColorScheme(next);
    scheme.set(next);
  };
  return (
    <View
      testID="showcase"
      class="flex h-full min-h-0 w-full flex-1 flex-col bg-background text-foreground"
    >
      <View class="flex w-full shrink-0 flex-row flex-wrap items-center gap-2 border-b border-border bg-card px-4 py-3">
        <Text class="font-mono text-sm font-bold text-foreground">
          DOT CODE · P0 + P1 + P2 SHOWCASE
        </Text>
        <Badge label="44 PROJECT COMPONENTS + SETTINGSWINDOW" variant="accent" />
        <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">
          State matrices · theme tokens only · desktop and TUI share one tree
        </Text>
        <ToggleGroup
          type="single"
          variant="segmented"
          size="xs"
          value={[theme()]}
          onValueChange={(event) => {
            const next = event.value[0];
            if (next) {
              pickTheme(next);
            }
          }}
        >
          <ToggleGroupItem value="ascii" label="ASCII" />
          <ToggleGroupItem value="amber" label="AMBER" />
          <ToggleGroupItem value="monochrome" label="MONO" />
        </ToggleGroup>
        <ToggleGroup
          type="single"
          variant="segmented"
          size="xs"
          value={[scheme()]}
          onValueChange={(event) => {
            const next = event.value[0];
            if (next) {
              pickScheme(next);
            }
          }}
        >
          <ToggleGroupItem value="light" label="LIGHT" />
          <ToggleGroupItem value="dark" label="DARK" />
          <ToggleGroupItem value="system" label="SYSTEM" />
        </ToggleGroup>
      </View>
      <Scroll class="min-h-0 flex-1">
        <View class="flex w-full min-w-0 flex-col gap-6 px-6 py-5">
          <View class="flex w-full min-w-0 flex-col gap-2 bg-card p-3">
            <Text class="font-mono text-[11px] font-bold text-muted-foreground">
              :: SCOPE
            </Text>
            <Text class="font-mono text-[13px] leading-relaxed text-foreground">
              Four prerequisites are visible here: approvals and questions rest on the
              broker-backed run loop, the native bridge exposes every new snapshot
              field, undo preview is a host dry run with whole-step revert, and
              unavailable capabilities stay disabled with a reason.
            </Text>
            <Text class="font-mono text-[11px] leading-relaxed text-muted-foreground">
              Approval policy defaults to Allow all. WAITING appears only when a real
              request is pending; manual compaction stays disabled because
              manual_compaction_available=false; manual reconnect retry stays disabled
              because can_retry_now=false.
            </Text>
          </View>

          <Section
            id="project-picker"
            title="ProjectPicker"
            note="Recent projects, path inspection, missing-directory and untrusted states"
          >
            <ProjectPickerDemo />
          </Section>
          <Section
            id="trust-prompt"
            title="TrustPrompt"
            note="Pending, submitting, trusted, revoked; trust never claims to sandbox Bash"
          >
            <TrustPromptDemo />
          </Section>
          <Section
            id="model-effort-picker"
            title="ModelEffortPicker"
            note="Model list, disabled choices, offline, loading, switching and reasoning effort"
          >
            <ModelEffortPickerDemo />
          </Section>
          <Section
            id="plan-card"
            title="PlanCard"
            note="Draft, awaiting confirmation, executing, completed; revision marks and collapse"
          >
            <PlanCardDemo />
          </Section>
          <Section
            id="plan-handoff"
            title="PlanHandoff"
            note="Awaiting, inline editing, started and cancelled; no modal"
          >
            <PlanHandoffDemo />
          </Section>
          <Section
            id="approval-card"
            title="ApprovalCard"
            note="DecisionCard mapping: command, file write, critical, resolved states"
          >
            <ApprovalCardDemo />
          </Section>
          <Section
            id="thinking-block"
            title="ThinkingBlock"
            note="Collapsed running, expanded tail window, interrupted"
          >
            <ThinkingBlockDemo />
          </Section>
          <Section
            id="context-meter"
            title="ContextMeter"
            note="Meter, breakdown, cache hit, free, threshold and explicit disabled compaction"
          >
            <ContextMeterDemo />
          </Section>
          <Section
            id="checkpoint-actions"
            title="CheckpointActions"
            note="Pending, editing, kept, discarded and expired handoff states"
          >
            <CheckpointActionsDemo />
          </Section>
          <Section
            id="undo-preview"
            title="UndoPreviewDialog"
            note="Dry-run preview; clean, overwrite risk, no safe file and preview error"
          >
            <UndoPreviewDemo />
          </Section>
          <Section
            id="activity-inbox"
            title="ActivityInbox"
            note="Running, unread, failed and idle sessions; read-only and empty states"
          >
            <ActivityInboxDemo />
          </Section>
          <Section
            id="provider-card"
            title="ProviderCard"
            note="Unconfigured, signed out, signing in, signed in, error and testing connections"
          >
            <ProviderCardDemo />
          </Section>
          <Section
            id="oauth-device-flow"
            title="OAuthDeviceFlow"
            note="Ready, waiting, browser unavailable, success, expired and denied"
          >
            <OAuthDeviceFlowDemo />
          </Section>
          <Section
            id="question-card"
            title="QuestionCard"
            note="QuestionForm wrapper: single, multi + bounds, yes/no, text, Other, validation and resolved states"
          >
            <QuestionCardDemo />
          </Section>
          <Section
            id="reconnect"
            title="ReconnectBar"
            note="Library bar plus the host degradation rule when retry cannot wake the host"
          >
            <ReconnectDemo />
          </Section>
          <ShowcaseP1 />
          <ShowcaseP2 />
        </View>
      </Scroll>
    </View>
  );
}

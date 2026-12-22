import { Scroll, setColorScheme, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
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
  const log = signal(
    t("showcase.main.log.select", { path: "/work/dot-code" }),
  );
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
      error.set(t("showcase.main.project_picker.error.enter_directory"));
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
        label={t("showcase.main.project_picker.case.interactive.label")}
        note={t("showcase.main.project_picker.case.interactive.note")}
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
          onChooseFolder={() =>
            log.set(t("showcase.main.log.choose_folder_pressed"))
          }
          onSelect={(project) => {
            selected.set(project.cwd);
            log.set(t("showcase.main.log.select", { path: project.cwd }));
          }}
          onTrust={(project) =>
            log.set(t("showcase.main.log.trust", { path: project.cwd }))
          }
          onAdd={(path) => {
            inspect(path);
            log.set(t("showcase.main.log.add", { path }));
          }}
        />
        <View class="flex flex-row flex-wrap gap-2">
          <Button
            label={t("showcase.main.project_picker.button.valid_git")}
            variant="ghost"
            size="xs"
            onPress={() => inspect("/work/dot-code")}
          />
          <Button
            label={t("showcase.main.project_picker.button.not_git")}
            variant="ghost"
            size="xs"
            onPress={() => inspect("/work/notes")}
          />
          <Button
            label={t("showcase.main.project_picker.button.missing")}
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
        label={t("showcase.main.project_picker.case.untrusted.label")}
        note={t("showcase.main.project_picker.case.untrusted.note")}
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
          onTrust={(project) =>
            log.set(
              t("showcase.main.log.trust_from_status", {
                path: project.cwd,
              }),
            )
          }
        />
      </Case>
    </Grid>
  );
}

function TrustPromptDemo() {
  const state = signal<TrustPromptState>("pending");
  const log = signal(t("showcase.main.trust_prompt.log.initial"));
  return (
    <Grid>
      <Case
        label={t("showcase.main.trust_prompt.case.pending.label")}
        note={t("showcase.main.trust_prompt.case.pending.note")}
      >
        <TrustPrompt
          projectPath={() => "~/Code/dot-code"}
          projectName={() => "dot-code"}
          state={state}
          onTrust={() => {
            state.set("submitting");
            setTimeout(() => {
              state.set("trusted");
              log.set(t("showcase.main.log.trusted_enabled"));
            }, 350);
          }}
          onDecline={() => {
            state.set("revoked");
            log.set(t("showcase.main.log.declined"));
          }}
          onCancel={() => log.set(t("showcase.main.log.cancelled_no_decision"))}
          onRevoke={() => {
            state.set("revoked");
            log.set(t("showcase.main.log.revoked"));
          }}
          onTrustAgain={() => {
            state.set("trusted");
            log.set(t("showcase.main.log.trusted_again"));
          }}
        />
        <Text
          testID="trust-prompt-log"
          class="font-mono text-[11px] text-muted-foreground"
        >
          {log()}
        </Text>
      </Case>
      <Case
        label={t("showcase.main.trust_prompt.case.trusted.label")}
        note={t("showcase.main.trust_prompt.case.trusted.note")}
      >
        <TrustPrompt
          projectPath={() => "~/Code/dot-code"}
          state={() => "trusted"}
          onRevoke={() => log.set(t("showcase.main.log.revoke_pressed"))}
        />
      </Case>
      <Case
        label={t("showcase.main.trust_prompt.case.revoked.label")}
        note={t("showcase.main.trust_prompt.case.revoked.note")}
      >
        <TrustPrompt
          projectPath={() => "~/Code/dot-code"}
          state={() => "revoked"}
          onTrustAgain={() => log.set(t("showcase.main.log.trust_again_pressed"))}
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
  const log = signal(
    t("showcase.main.log.model_effort", {
      model: "claude-sonnet-4-5",
      effort: effortLabel("medium"),
    }),
  );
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
        label={t("showcase.main.model_effort.case.interactive.label")}
        note={t("showcase.main.model_effort.case.interactive.note")}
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
            log.set(
              t("showcase.main.log.model_effort", {
                model: next,
                effort: effortLabel(clamped),
              }),
            );
          }}
          onEffortChange={(next) => {
            effort.set(next);
            log.set(
              t("showcase.main.log.effort", { effort: effortLabel(next) }),
            );
          }}
          onSetDefault={(next) =>
            log.set(t("showcase.main.log.default", { model: next }))
          }
        />
        <View class="flex flex-row flex-wrap gap-2">
          <Button
            label={t("showcase.main.model_effort.button.toggle_offline")}
            variant="ghost"
            size="xs"
            onPress={() => offline.update((value) => !value)}
          />
          <Button
            label={t("showcase.main.model_effort.button.toggle_switching")}
            variant="ghost"
            size="xs"
            onPress={() => switching.update((value) => !value)}
          />
          <Button
            label={t("showcase.main.model_effort.button.toggle_loading")}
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
      <Case
        label={t("showcase.main.model_effort.case.offline.label")}
        note={t("showcase.main.model_effort.case.offline.note")}
      >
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
  const log = signal(t("showcase.main.plan_card.log.initial"));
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
        label={t("showcase.main.plan_card.case.awaiting.label")}
        note={t("showcase.main.plan_card.case.awaiting.note")}
      >
        <PlanCard
          plan={() => awaiting}
          onConfirm={() => log.set(t("showcase.main.log.confirm_plan"))}
          onRevise={() => log.set(t("showcase.main.log.revise_plan"))}
        />
        <Text class="font-mono text-[11px] text-muted-foreground">{log()}</Text>
      </Case>
      <Case
        label={t("showcase.main.plan_card.case.executing.label")}
        note={t("showcase.main.plan_card.case.executing.note")}
      >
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
      <Case
        label={t("showcase.main.plan_card.case.completed.label")}
        note={t("showcase.main.plan_card.case.completed.note")}
      >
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
      <Case
        label={t("showcase.main.plan_card.case.draft.label")}
        note={t("showcase.main.plan_card.case.draft.note")}
      >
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
  const log = signal(t("showcase.main.plan_handoff.log.initial"));
  return (
    <Grid>
      <Case
        label={t("showcase.main.plan_handoff.case.interactive.label")}
        note={t("showcase.main.plan_handoff.case.interactive.note")}
      >
        <PlanHandoff
          state={state}
          prompt={() => "Ready to start coding?"}
          startedAt={() => new Date().toISOString()}
          planTitle={() => "Add word_count"}
          onStart={() => {
            state.set("started");
            log.set(t("showcase.main.log.start_coding"));
          }}
          onEdit={(note) =>
            log.set(t("showcase.main.log.modify_plan", { note }))
          }
          onThinkAgain={() => {
            state.set("cancelled");
            log.set(t("showcase.main.log.think_again"));
          }}
          onCancelEdit={() => log.set(t("showcase.main.log.edit_cancelled"))}
        />
        <View class="flex flex-row flex-wrap gap-2">
          <Button
            label={t("showcase.main.plan_handoff.button.awaiting")}
            variant="ghost"
            size="xs"
            onPress={() => state.set("awaiting")}
          />
          <Button
            label={t("showcase.main.plan_handoff.button.started")}
            variant="ghost"
            size="xs"
            onPress={() => state.set("started")}
          />
          <Button
            label={t("showcase.main.plan_handoff.button.cancelled")}
            variant="ghost"
            size="xs"
            onPress={() => state.set("cancelled")}
          />
        </View>
        <Text class="font-mono text-[11px] text-muted-foreground">{log()}</Text>
      </Case>
      <Case
        label={t("showcase.main.plan_handoff.case.cancelled.label")}
        note={t("showcase.main.plan_handoff.case.cancelled.note")}
      >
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
  const log = signal(t("showcase.main.approval_card.log.initial"));
  const decide = (optionId: string, outcome: "allowed_once" | "allowed_session" | "allowed_always" | "denied", note: string | null) => {
    live.set({ ...pending, resolution: { outcome, optionId, note } });
    log.set(
      note
        ? t("showcase.main.log.decided_with_note", { outcome, note })
        : t("showcase.main.log.decided", { outcome }),
    );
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
        label={t("showcase.main.approval_card.case.command_pending.label")}
        note={t("showcase.main.approval_card.case.command_pending.note")}
      >
        <ApprovalCard
          approval={live}
          onDecide={(decision) =>
            decide(decision.optionId, decision.outcome, decision.note)
          }
          onCancel={() => log.set(t("showcase.main.log.cancel_pressed"))}
        />
        <Text
          testID="approval-log"
          class="font-mono text-[11px] text-muted-foreground"
        >
          {log()}
        </Text>
      </Case>
      <Case
        label={t("showcase.main.approval_card.case.high_risk.label")}
        note={t("showcase.main.approval_card.case.high_risk.note")}
      >
        <ApprovalCard approval={() => highRisk} />
      </Case>
      <Case
        label={t("showcase.main.approval_card.case.critical.label")}
        note={t("showcase.main.approval_card.case.critical.note")}
      >
        <ApprovalCard approval={() => critical} />
      </Case>
      <Case
        label={t("showcase.main.approval_card.case.resolved_denied.label")}
        note={t("showcase.main.approval_card.case.resolved_denied.note")}
      >
        <ApprovalCard approval={() => resolved} />
      </Case>
      <Case
        label={t("showcase.main.approval_card.case.resolved_allowed.label")}
        note={t("showcase.main.approval_card.case.resolved_allowed.note")}
      >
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
      <Case
        label={t("showcase.main.thinking_block.case.running.label")}
        note={t("showcase.main.thinking_block.case.running.note")}
      >
        <ThinkingBlock
          text={() => "Inspecting the failing test first..."}
          running={true}
          elapsedMs={() => 4200}
        />
      </Case>
      <Case
        label={t("showcase.main.thinking_block.case.expanded.label")}
        note={t("showcase.main.thinking_block.case.expanded.note")}
      >
        <ThinkingBlock
          text={() => longText}
          defaultCollapsed={false}
          maxLines={6}
          elapsedMs={() => 12_400}
        />
      </Case>
      <Case
        label={t("showcase.main.thinking_block.case.interrupted.label")}
        note={t("showcase.main.thinking_block.case.interrupted.note")}
      >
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
        label={t("showcase.main.context_meter.case.normal.label")}
        note={t("showcase.main.context_meter.case.normal.note")}
      >
        <View class="flex flex-row items-center">
          <ContextMeter
            usedTokens={() => 32400}
            contextWindow={() => 128000}
            details={() => contextDetails(31120, 95600)}
          />
        </View>
      </Case>
      <Case
        label={t("showcase.main.context_meter.case.near_full.label")}
        note={t("showcase.main.context_meter.case.near_full.note")}
      >
        <View class="flex flex-row items-center">
          <ContextMeter
            usedTokens={() => 111400}
            contextWindow={() => 128000}
            details={() => contextDetails(111000, 16600)}
          />
        </View>
      </Case>
      <Case
        label={t("showcase.main.context_meter.case.overflow.label")}
        note={t("showcase.main.context_meter.case.overflow.note")}
      >
        <View class="flex flex-row items-center">
          <ContextMeter
            usedTokens={() => 139000}
            contextWindow={() => 128000}
            details={() => contextDetails(138000, 0)}
          />
        </View>
      </Case>
      <Case
        label={t("showcase.main.context_meter.case.window_unknown.label")}
        note={t("showcase.main.context_meter.case.window_unknown.note")}
      >
        <View class="flex flex-row items-center">
          <ContextMeter usedTokens={() => 12000} contextWindow={() => null} />
        </View>
      </Case>
      <Case
        label={t("showcase.main.context_meter.case.compacting.label")}
        note={t("showcase.main.context_meter.case.compacting.note")}
      >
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
  const log = signal(t("showcase.main.checkpoint_actions.log.initial"));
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
        label={t("showcase.main.checkpoint_actions.case.interactive.label")}
        note={t("showcase.main.checkpoint_actions.case.interactive.note")}
      >
        <CheckpointActions
          checkpoint={checkpoint}
          state={state}
          onKeep={() => {
            state.set("kept");
            log.set(t("showcase.main.log.kept"));
          }}
          onDiscard={() => {
            state.set("discarded");
            log.set(t("showcase.main.log.discarded"));
          }}
          onRevise={(note) => {
            state.set("kept");
            log.set(t("showcase.main.log.revised_with_note", { note }));
          }}
          onCancel={() => {
            state.set("pending");
            log.set(t("showcase.main.log.cancelled"));
          }}
        />
        <View class="flex flex-row flex-wrap gap-2">
          <Button
            label={t("showcase.main.checkpoint_actions.button.pending")}
            variant="ghost"
            size="xs"
            onPress={() => state.set("pending")}
          />
          <Button
            label={t("showcase.main.checkpoint_actions.button.editing")}
            variant="ghost"
            size="xs"
            onPress={() => state.set("editing")}
          />
          <Button
            label={t("showcase.main.checkpoint_actions.button.kept")}
            variant="ghost"
            size="xs"
            onPress={() => state.set("kept")}
          />
          <Button
            label={t("showcase.main.checkpoint_actions.button.discarded")}
            variant="ghost"
            size="xs"
            onPress={() => state.set("discarded")}
          />
          <Button
            label={t("showcase.main.checkpoint_actions.button.expired")}
            variant="ghost"
            size="xs"
            onPress={() => state.set("expired")}
          />
        </View>
        <Text class="font-mono text-[11px] text-muted-foreground">{log()}</Text>
      </Case>
      <Case
        label={t("showcase.main.checkpoint_actions.case.editing.label")}
        note={t("showcase.main.checkpoint_actions.case.editing.note")}
      >
        <CheckpointActions
          checkpoint={checkpoint}
          state={() => "editing"}
          onRevise={(note) =>
            log.set(t("showcase.main.log.revise", { note }))
          }
        />
      </Case>
      <Case
        label={t("showcase.main.checkpoint_actions.case.kept.label")}
        note={t("showcase.main.checkpoint_actions.case.kept.note")}
      >
        <CheckpointActions checkpoint={checkpoint} state={() => "kept"} />
      </Case>
      <Case
        label={t("showcase.main.checkpoint_actions.case.expired.label")}
        note={t("showcase.main.checkpoint_actions.case.expired.note")}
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
  const log = signal(t("showcase.main.undo_preview.log.initial"));
  const openWith = (mode: "clean" | "risk" | "blocked" | "error") => {
    error.set(null);
    preview.set(null);
    if (mode === "error") {
      error.set(t("showcase.main.undo_preview.error.step_no_patch"));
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
      label={t("showcase.main.undo_preview.case.dry_run.label")}
      note={t("showcase.main.undo_preview.case.dry_run.note")}
    >
      <View class="flex flex-row flex-wrap gap-2">
        <Button
          label={t("showcase.main.undo_preview.button.clean_preview")}
          size="sm"
          onPress={() => openWith("clean")}
        />
        <Button
          label={t("showcase.main.undo_preview.button.overwrite_risk")}
          variant="destructive"
          size="sm"
          onPress={() => openWith("risk")}
        />
        <Button
          label={t("showcase.main.undo_preview.button.no_safe_file")}
          variant="outline"
          size="sm"
          onPress={() => openWith("blocked")}
        />
        <Button
          label={t("showcase.main.undo_preview.button.preview_error")}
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
            t("showcase.main.log.confirmed", {
              step: value.step,
              overwrite: overwriteConfirmed
                ? t("showcase.main.common.yes")
                : t("showcase.main.common.no"),
            }),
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
  const log = signal(t("showcase.main.activity_inbox.log.initial"));
  return (
    <Grid>
      <Case
        label={t("showcase.main.activity_inbox.case.interactive.label")}
        note={t("showcase.main.activity_inbox.case.interactive.note")}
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
            log.set(t("showcase.main.log.open", { title: item.title }));
          }}
          onStop={(item) => {
            items.update((list) =>
              list.map((entry) =>
                entry.id === item.id
                  ? { ...entry, kind: "idle", read: true, meta: "stopped" }
                  : entry,
              ),
            );
            log.set(t("showcase.main.log.stop", { title: item.title }));
          }}
          onMarkRead={(item) => {
            items.update((list) =>
              list.map((entry) =>
                entry.id === item.id
                  ? { ...entry, kind: "idle", read: true }
                  : entry,
              ),
            );
            log.set(t("showcase.main.log.read", { title: item.title }));
          }}
          onOpenError={(item) =>
            log.set(
              t("showcase.main.log.error_output", {
                title: item.title,
                reason: item.reason ?? "",
              }),
            )
          }
        />
        <Text
          testID="activity-log"
          class="font-mono text-[11px] text-muted-foreground"
        >
          {log()}
        </Text>
      </Case>
      <Case
        label={t("showcase.main.activity_inbox.case.read_only.label")}
        note={t("showcase.main.activity_inbox.case.read_only.note")}
      >
        <ActivityInbox
          items={items}
          canAct={false}
          onOpen={() => {}}
          onStop={() => {}}
        />
      </Case>
      <Case
        label={t("showcase.main.activity_inbox.case.empty.label")}
        note={t("showcase.main.activity_inbox.case.empty.note")}
      >
        <ActivityInbox items={() => []} />
      </Case>
    </Grid>
  );
}

function ProviderCardDemo() {
  const log = signal(t("showcase.main.provider_card.log.initial"));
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
        label={t("showcase.main.provider_card.case.provider_list.label")}
        note={t("showcase.main.provider_card.case.provider_list.note")}
      >
        <ProviderCard
          providers={providers}
          canAdd={true}
          onConnect={(provider) =>
            log.set(
              t("showcase.main.log.connect", { provider: provider.label }),
            )
          }
          onTest={(provider) =>
            log.set(t("showcase.main.log.test", { provider: provider.label }))
          }
          onRetry={(provider) =>
            log.set(t("showcase.main.log.retry", { provider: provider.label }))
          }
          onSetDefault={(provider) =>
            log.set(
              t("showcase.main.log.default_provider", {
                provider: provider.label,
              }),
            )
          }
          onAdd={() => log.set(t("showcase.main.log.add_provider"))}
        />
        <Text
          testID="provider-log"
          class="font-mono text-[11px] text-muted-foreground"
        >
          {log()}
        </Text>
      </Case>
      <Case
        label={t("showcase.main.provider_card.case.add_unavailable.label")}
        note={t("showcase.main.provider_card.case.add_unavailable.note")}
      >
        <ProviderCard
          providers={providers.slice(0, 2)}
          canAdd={false}
          addReason={t("showcase.main.provider_card.add_unavailable.reason")}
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
  const log = signal(t("showcase.main.oauth.log.initial"));
  const dialogOpen = signal(false);
  const dialogState = signal<OAuthFlowState>("ready");
  return (
    <Grid>
      <Case
        label={t("showcase.main.oauth.case.interactive.label")}
        note={t("showcase.main.oauth.case.interactive.note")}
      >
        <OAuthDeviceFlow
          embedded={true}
          providerName={() => "ChatGPT"}
          state={state}
          verificationUrl={url}
          userCode={code}
          account={() => "dev@example.com"}
          expiresAt={expiresAt}
          onOpenBrowser={() =>
            log.set(t("showcase.main.log.open_browser_requested"))
          }
          onCopyCode={() =>
            log.set(t("showcase.main.log.copy_code_requested"))
          }
          onCancel={() => {
            state.set("denied");
            log.set(t("showcase.main.log.cancelled"));
          }}
          onRestart={() => {
            state.set("waiting");
            expiresAt.set(Date.now() + 120_000);
            log.set(t("showcase.main.log.new_code"));
          }}
          onDone={() => log.set(t("showcase.main.log.done"))}
        />
        <View class="flex flex-row flex-wrap gap-2">
          <Button
            label={t("showcase.main.oauth.button.ready")}
            variant="ghost"
            size="xs"
            onPress={() => state.set("ready")}
          />
          <Button
            label={t("showcase.main.oauth.button.waiting")}
            variant="ghost"
            size="xs"
            onPress={() => {
              state.set("waiting");
              expiresAt.set(Date.now() + 120_000);
            }}
          />
          <Button
            label={t("showcase.main.oauth.button.success")}
            variant="ghost"
            size="xs"
            onPress={() => state.set("success")}
          />
          <Button
            label={t("showcase.main.oauth.button.expired")}
            variant="ghost"
            size="xs"
            onPress={() => {
              state.set("expired");
              expiresAt.set(Date.now() - 5000);
            }}
          />
          <Button
            label={t("showcase.main.oauth.button.denied")}
            variant="ghost"
            size="xs"
            onPress={() => state.set("denied")}
          />
          <Button
            label={t("showcase.main.oauth.button.no_browser")}
            variant="ghost"
            size="xs"
            onPress={() => state.set("browserUnavailable")}
          />
          <Button
            label={t("showcase.main.oauth.button.open_dialog")}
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
        label={t("showcase.main.oauth.case.browser_unavailable.label")}
        note={t("showcase.main.oauth.case.browser_unavailable.note")}
      >
        <OAuthDeviceFlow
          embedded={true}
          providerName={() => "ChatGPT"}
          state={() => "browserUnavailable"}
          verificationUrl={url}
          userCode={code}
          onOpenBrowser={() => {}}
          onRestart={() => log.set(t("showcase.main.log.new_code"))}
        />
      </Case>
      <Case
        label={t("showcase.main.oauth.case.success.label")}
        note={t("showcase.main.oauth.case.success.note")}
      >
        <OAuthDeviceFlow
          embedded={true}
          providerName={() => "ChatGPT"}
          state={() => "success"}
          account={() => "dev@example.com"}
          expiresAt={() => Date.now() + 3_600_000}
          onDone={() => log.set(t("showcase.main.log.done"))}
        />
      </Case>
      <Case
        label={t("showcase.main.oauth.case.denied.label")}
        note={t("showcase.main.oauth.case.denied.note")}
      >
        <OAuthDeviceFlow
          embedded={true}
          providerName={() => "ChatGPT"}
          state={() => "denied"}
          onRestart={() => log.set(t("showcase.main.log.new_code"))}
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
        onOpenBrowser={() =>
          log.set(t("showcase.main.log.open_browser_requested"))
        }
        onCopyCode={() => log.set(t("showcase.main.log.copy_code_requested"))}
        onCancel={() => {
          dialogOpen.set(false);
          log.set(t("showcase.main.log.cancelled"));
        }}
        onRestart={() => {
          dialogState.set("waiting");
          log.set(t("showcase.main.log.new_code"));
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
  const log = signal(t("showcase.main.question_card.log.initial"));
  const reset = () => {
    generation.update((value) => value + 1);
    view.set({
      request: { ...questionRequest, id: `q-clarify-${generation()}` },
      response: null,
    });
    invalid.set(null);
    log.set(t("showcase.main.question_card.log.reset"));
  };
  const finish = (response: QuestionCardResponse) => {
    view.set({ ...view(), response });
    log.set(
      t("showcase.main.question_card.log.outcome", {
        outcome: response.outcome.toUpperCase(),
        count: response.answers.length,
      }),
    );
  };
  return (
    <Grid>
      <Case
        label={t("showcase.main.question_card.case.interactive.label")}
        note={t("showcase.main.question_card.case.interactive.note")}
      >
        <QuestionCard
          question={view}
          invalidReason={invalid}
          onSubmit={finish}
          onSkip={finish}
          onCancel={finish}
        />
        <View class="flex flex-row flex-wrap gap-2">
          <Button
            label={t("showcase.main.question_card.button.reset")}
            variant="ghost"
            size="xs"
            onPress={reset}
          />
          <Button
            label={t("showcase.main.question_card.button.show_validation")}
            variant="ghost"
            size="xs"
            onPress={() => invalid.set(t("showcase.main.question_card.validation.required_scope"))}
          />
        </View>
        <Text
          testID="question-log"
          class="font-mono text-[11px] text-muted-foreground"
        >
          {log()}
        </Text>
      </Case>
      <Case
        label={t("showcase.main.question_card.case.validation.label")}
        note={t("showcase.main.question_card.case.validation.note")}
      >
        <QuestionCard
          question={() => ({
            request: {
              ...questionRequest,
              id: "q-validation",
              questions: [questionRequest.questions[0]],
            },
            response: null,
          })}
          invalidReason={() => t("showcase.main.question_card.validation.invalid_reason")}
        />
      </Case>
      <Case
        label={t("showcase.main.question_card.case.answered.label")}
        note={t("showcase.main.question_card.case.answered.note")}
      >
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
      <Case
        label={t("showcase.main.question_card.case.skipped.label")}
        note={t("showcase.main.question_card.case.skipped.note")}
      >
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
  const log = signal(
    t("showcase.main.reconnect.log.initial", { attempt: 2, max: 5 }),
  );
  return (
    <Grid>
      <Case
        label={t("showcase.main.reconnect.case.reconnect_bar.label")}
        note={t("showcase.main.reconnect.case.reconnect_bar.note")}
      >
        <ReconnectBar
          state={state()}
          attempt={attempt()}
          maxAttempts={5}
          message={t("showcase.main.reconnect.message")}
          animated={false}
          onRetry={() => {
            state.set("reconnecting");
            attempt.update((value) => value + 1);
            log.set(
              t("showcase.main.log.retry_attempt", {
                attempt: attempt(),
              }),
            );
          }}
          onCancel={() => {
            state.set("abandoned");
            log.set(t("showcase.main.log.cancelled_reconnection"));
          }}
        />
        <View class="flex flex-row flex-wrap gap-2">
          <Button
            label={t("showcase.main.reconnect.button.disconnected")}
            variant="ghost"
            size="xs"
            onPress={() => {
              state.set("disconnected");
              attempt.set(0);
            }}
          />
          <Button
            label={t("showcase.main.reconnect.button.reconnecting")}
            variant="ghost"
            size="xs"
            onPress={() => {
              state.set("reconnecting");
              attempt.set(1);
            }}
          />
          <Button
            label={t("showcase.main.reconnect.button.recovered")}
            variant="ghost"
            size="xs"
            onPress={() => state.set("recovered")}
          />
          <Button
            label={t("showcase.main.reconnect.button.abandoned")}
            variant="ghost"
            size="xs"
            onPress={() => state.set("abandoned")}
          />
        </View>
        <Text class="font-mono text-[11px] text-muted-foreground">{log()}</Text>
      </Case>
      <Case
        label={t("showcase.main.reconnect.case.host_degradation.label")}
        note={t("showcase.main.reconnect.case.host_degradation.note")}
      >
        <NoticeBanner
          tone="warning"
          title={t("showcase.main.reconnect.notice.title")}
          body={t("showcase.main.reconnect.notice.body")}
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
          {t("showcase.main.header.title")}
        </Text>
        <Badge label={t("showcase.main.header.badge")} variant="accent" />
        <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">
          {t("showcase.main.header.note")}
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
          <ToggleGroupItem
            value="ascii"
            label={t("showcase.main.theme.ascii")}
          />
          <ToggleGroupItem
            value="amber"
            label={t("showcase.main.theme.amber")}
          />
          <ToggleGroupItem
            value="monochrome"
            label={t("showcase.main.theme.mono")}
          />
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
          <ToggleGroupItem
            value="light"
            label={t("showcase.main.scheme.light")}
          />
          <ToggleGroupItem value="dark" label={t("showcase.main.scheme.dark")} />
          <ToggleGroupItem
            value="system"
            label={t("showcase.main.scheme.system")}
          />
        </ToggleGroup>
      </View>
      <Scroll class="min-h-0 flex-1">
        <View class="flex w-full min-w-0 flex-col gap-6 px-6 py-5">
          <View class="flex w-full min-w-0 flex-col gap-2 bg-card p-3">
            <Text class="font-mono text-[11px] font-bold text-muted-foreground">
              {t("showcase.main.scope.title")}
            </Text>
            <Text class="font-mono text-[13px] leading-relaxed text-foreground">
              {t("showcase.main.scope.prerequisites")}
            </Text>
            <Text class="font-mono text-[11px] leading-relaxed text-muted-foreground">
              {t("showcase.main.scope.defaults")}
            </Text>
          </View>

          <Section
            id="project-picker"
            title={t("showcase.main.section.project_picker.title")}
            note={t("showcase.main.section.project_picker.note")}
          >
            <ProjectPickerDemo />
          </Section>
          <Section
            id="trust-prompt"
            title={t("showcase.main.section.trust_prompt.title")}
            note={t("showcase.main.section.trust_prompt.note")}
          >
            <TrustPromptDemo />
          </Section>
          <Section
            id="model-effort-picker"
            title={t("showcase.main.section.model_effort_picker.title")}
            note={t("showcase.main.section.model_effort_picker.note")}
          >
            <ModelEffortPickerDemo />
          </Section>
          <Section
            id="plan-card"
            title={t("showcase.main.section.plan_card.title")}
            note={t("showcase.main.section.plan_card.note")}
          >
            <PlanCardDemo />
          </Section>
          <Section
            id="plan-handoff"
            title={t("showcase.main.section.plan_handoff.title")}
            note={t("showcase.main.section.plan_handoff.note")}
          >
            <PlanHandoffDemo />
          </Section>
          <Section
            id="approval-card"
            title={t("showcase.main.section.approval_card.title")}
            note={t("showcase.main.section.approval_card.note")}
          >
            <ApprovalCardDemo />
          </Section>
          <Section
            id="thinking-block"
            title={t("showcase.main.section.thinking_block.title")}
            note={t("showcase.main.section.thinking_block.note")}
          >
            <ThinkingBlockDemo />
          </Section>
          <Section
            id="context-meter"
            title={t("showcase.main.section.context_meter.title")}
            note={t("showcase.main.section.context_meter.note")}
          >
            <ContextMeterDemo />
          </Section>
          <Section
            id="checkpoint-actions"
            title={t("showcase.main.section.checkpoint_actions.title")}
            note={t("showcase.main.section.checkpoint_actions.note")}
          >
            <CheckpointActionsDemo />
          </Section>
          <Section
            id="undo-preview"
            title={t("showcase.main.section.undo_preview.title")}
            note={t("showcase.main.section.undo_preview.note")}
          >
            <UndoPreviewDemo />
          </Section>
          <Section
            id="activity-inbox"
            title={t("showcase.main.section.activity_inbox.title")}
            note={t("showcase.main.section.activity_inbox.note")}
          >
            <ActivityInboxDemo />
          </Section>
          <Section
            id="provider-card"
            title={t("showcase.main.section.provider_card.title")}
            note={t("showcase.main.section.provider_card.note")}
          >
            <ProviderCardDemo />
          </Section>
          <Section
            id="oauth-device-flow"
            title={t("showcase.main.section.oauth_device_flow.title")}
            note={t("showcase.main.section.oauth_device_flow.note")}
          >
            <OAuthDeviceFlowDemo />
          </Section>
          <Section
            id="question-card"
            title={t("showcase.main.section.question_card.title")}
            note={t("showcase.main.section.question_card.note")}
          >
            <QuestionCardDemo />
          </Section>
          <Section
            id="reconnect"
            title={t("showcase.main.section.reconnect.title")}
            note={t("showcase.main.section.reconnect.note")}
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

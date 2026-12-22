import type { JSX } from "nsh";
import { t } from "nsh/i18n";
import {
  colorScheme,
  effect,
  keymap,
  setColorScheme,
  signal,
  Text,
  View,
} from "nsh";
import {
  Badge,
  Button,
  PixelIcon,
  Theme,
  ToggleGroup,
  ToggleGroupItem,
} from "nsh-glyph";
import {
  ApprovalQueue,
  AutoApproveRow,
  BranchSelector,
  CheckpointTimeline,
  CompactionDivider,
  FilePreviewPane,
  HomeStart,
  IntegrationList,
  JobRow,
  PermissionRuleList,
  ProviderNotice,
  RewindButton,
  SessionInfoPanel,
  SessionRecapCard,
  SettingsWindow,
  SideQuestionSheet,
  SubagentBar,
  SubagentChip,
  TerminalTabs,
  TurnDoneToast,
  TurnStatsRow,
  UsageLimitBanner,
  type ApprovalCardView,
  type AutoApproveItem,
  type BranchInfo,
  type CheckpointTimelineItem,
  type CompactionSummaryView,
  type FilePreviewView,
  type HomeProject,
  type HomeSample,
  type IntegrationItem,
  type JobView,
  type PermissionRule,
  type ProviderNoticeView,
  type SessionInfoView,
  type SessionRecapView,
  type SettingsAbout,
  type SettingsColorScheme,
  type SettingsPage,
  type SettingsProfileView,
  type SettingsShortcut,
  type SettingsSnapshot,
  type SideQuestionState,
  type SubagentTab,
  type TerminalTabView,
  type TurnDoneNotice,
  type TurnStatsView,
  type UndoPreviewView,
  type UsageLimitView,
} from "./components";

function Section(props: {
  id: string;
  title: string;
  note?: string;
  children?: JSX.Element;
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
  children?: JSX.Element;
}) {
  return (
    <View class="flex min-w-[280px] flex-1 flex-col gap-2 bg-card p-3">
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

function Grid(props: { children?: JSX.Element }) {
  return (
    <View class="flex w-full min-w-0 flex-row flex-wrap items-start gap-3">
      {props.children}
    </View>
  );
}

function Bar(props: { children?: JSX.Element }) {
  return (
    <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
      {props.children}
    </View>
  );
}

function Log(props: { children: string }) {
  return (
    <Text class="font-mono text-[11px] text-muted-foreground">
      {props.children}
    </Text>
  );
}

function HomeStartDemo() {
  const project = signal<HomeProject | null>({
    cwd: "/work/dot-code",
    name: "dot-code",
    branch: "main",
    trusted: true,
  });
  const sample = signal<string | null>(null);
  const log = signal(t("showcase.p1.home_start.log.idle"));
  const samples: HomeSample[] = [
    { id: "tests", label: "为 word_count 补测试并运行 cargo test", hint: "推荐" },
    { id: "review", label: "检查当前 diff 的边界情况" },
    { id: "docs", label: "更新 README 的组件说明" },
    { id: "stale", label: "过时示例不应显示", stale: true },
  ];
  const projects: HomeProject[] = [
    project()!,
    {
      cwd: "/work/notes",
      name: "notes",
      branch: "release",
      trusted: false,
    },
  ];
  return (
    <Grid>
      <Case
        label={t("showcase.p1.home_start.case.selected.label")}
        note={t("showcase.p1.home_start.case.selected.note")}
      >
        <HomeStart
          project={project}
          projects={() => projects}
          samples={() => samples}
          activeSample={sample}
          onSampleFill={(entry) => {
            sample.set(entry.id);
            log.set(
              t("showcase.p1.home_start.log.filled", { label: entry.label }),
            );
          }}
          onNewChat={() => log.set(t("showcase.p1.home_start.log.new_chat_dot_code"))}
          onSelectProject={(entry) => {
            project.set(entry);
            log.set(
              t("showcase.p1.home_start.log.project", {
                name: entry.name,
                branch: entry.branch ?? t("showcase.p1.home_start.no_branch"),
              }),
            );
          }}
        />
        <Log>{log()}</Log>
      </Case>
      <Case
        label={t("showcase.p1.home_start.case.no_project.label")}
        note={t("showcase.p1.home_start.case.no_project.note")}
      >
        <HomeStart
          project={null}
          samples={() => samples}
          onOpenFolder={() => log.set(t("showcase.p1.home_start.log.open_folder"))}
        />
      </Case>
      <Case
        label={t("showcase.p1.home_start.case.untrusted.label")}
        note={t("showcase.p1.home_start.case.untrusted.note")}
      >
        <HomeStart
          project={{
            cwd: "/work/notes",
            name: "notes",
            branch: "release",
            trusted: false,
          }}
          samples={() => [samples[1]]}
          onSampleFill={(entry) =>
            log.set(t("showcase.p1.home_start.log.filled_short", { label: entry.label }))
          }
          onNewChat={() => log.set(t("showcase.p1.home_start.log.new_chat_notes"))}
        />
      </Case>
    </Grid>
  );
}

function SideQuestionSheetDemo() {
  const open = signal(false);
  const state = signal<SideQuestionState>("asking");
  const question = signal("为什么这个 diff 改了 session 排序？");
  const answer = signal(
    "因为排序键改成了 updatedAt 降序，归档会话仍排在末尾；主轮次不会受影响。",
  );
  const error = signal<string | null>(null);
  const log = signal(t("showcase.p1.side_question.log.idle"));
  const openWith = (next: SideQuestionState) => {
    state.set(next);
    error.set(
      next === "failed" ? t("showcase.p1.side_question.error.timeout") : null,
    );
    open.set(true);
    log.set(t("showcase.p1.side_question.log.open", { state: next }));
  };
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label={t("showcase.p1.side_question.button.open_asking")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.side_question.accessibility.open_asking")}
          onPress={() => openWith("asking")}
        />
        <Button
          label={t("showcase.p1.side_question.button.open_answered")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.side_question.accessibility.open_answered")}
          onPress={() => openWith("answered")}
        />
        <Button
          label={t("showcase.p1.side_question.button.open_failed")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.side_question.accessibility.open_failed")}
          onPress={() => openWith("failed")}
        />
        <Badge
          label={t("showcase.p1.side_question.badge.data_plane")}
          variant="outline"
        />
        <Badge
          label={t("showcase.p1.side_question.badge.esc_note")}
          variant="outline"
        />
      </Bar>
      <Log>{log()}</Log>
      <SideQuestionSheet
        open={open}
        question={question}
        answer={answer}
        state={state}
        error={error}
        onOpenChange={(next) => {
          open.set(next);
          log.set(
            next
              ? t("showcase.p1.side_question.log.opened")
              : t("showcase.p1.side_question.log.closed"),
          );
        }}
        onAsk={(text) => {
          question.set(text);
          state.set("answered");
          log.set(t("showcase.p1.side_question.log.asked", { text }));
        }}
        onRetry={() => {
          state.set("asking");
          error.set(null);
          log.set(t("showcase.p1.side_question.log.retry"));
        }}
        onCopy={(text) =>
          log.set(
            t("showcase.p1.side_question.log.copied", { count: text.length }),
          )
        }
      />
    </View>
  );
}

function approvalView(
  id: string,
  title: string,
  kind: ApprovalCardView["request"]["kind"],
  expired = false,
): ApprovalCardView {
  return {
    request: {
      id,
      kind,
      title,
      body: "需要你的确认后才能继续执行。",
      tool: kind === "file_write" ? "write_file" : "bash",
      command: kind === "command" ? "cargo test --workspace" : null,
      paths: kind === "file_write" ? ["tests/test_word_count.py"] : [],
      preview:
        kind === "file_write"
          ? "tests/test_word_count.py +24 −0"
          : "$ cargo test --workspace",
      risk: kind === "command" ? "high" : "medium",
      riskLabel: kind === "command" ? "HIGH" : "MEDIUM",
      defaultOptionId: "deny",
      options: [
        { id: "allow_once", label: "Allow once", action: "allow_once" },
        { id: "allow_session", label: "Allow for session", action: "allow_session" },
        { id: "deny", label: "Deny", action: "deny" },
      ],
      note: null,
      expiresAt: expired ? "2020-01-01T00:00:00Z" : null,
    },
    resolution: null,
  };
}

function ApprovalQueueDemo() {
  const approvals = signal<ApprovalCardView[]>([
    approvalView("q1", "运行 cargo test --workspace", "command"),
    approvalView("q2", "写 tests/test_word_count.py", "file_write"),
  ]);
  const log = signal(t("showcase.p1.approval_queue.log.initial"));
  const reset = () => {
    approvals.set([
      approvalView("q1", "运行 cargo test --workspace", "command"),
      approvalView("q2", "写 tests/test_word_count.py", "file_write"),
    ]);
    log.set(t("showcase.p1.approval_queue.log.reset"));
  };
  return (
    <View class="flex w-full min-w-0 flex-col gap-3">
      <Bar>
        <Button
          label={t("showcase.p1.approval_queue.button.reset_pair")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.approval_queue.accessibility.reset_pair")}
          onPress={reset}
        />
        <Button
          label={t("showcase.p1.approval_queue.button.single")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.approval_queue.accessibility.single")}
          onPress={() => {
            approvals.set([
              approvalView("s1", "写 tests/test_word_count.py", "file_write"),
            ]);
            log.set(t("showcase.p1.approval_queue.log.single"));
          }}
        />
        <Button
          label={t("showcase.p1.approval_queue.button.expired")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.approval_queue.accessibility.expired")}
          onPress={() => {
            approvals.set([
              approvalView("q1", "运行 cargo test --workspace", "command"),
              approvalView("e1", "读取项目外文件", "external_read", true),
            ]);
            log.set(t("showcase.p1.approval_queue.log.expired"));
          }}
        />
        <Button
          label={t("showcase.p1.common.clear")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.approval_queue.accessibility.clear")}
          onPress={() => approvals.set([])}
        />
      </Bar>
      <Grid>
        <Case
          label={t("showcase.p1.approval_queue.case.stacked.label")}
          note={t("showcase.p1.approval_queue.case.stacked.note")}
        >
          <ApprovalQueue
            approvals={approvals}
            onDecide={(decision) => {
              approvals.set(
                approvals().map((entry) =>
                  entry.request.id === decision.requestId
                    ? {
                        ...entry,
                        resolution: {
                          outcome: decision.outcome,
                          optionId: decision.optionId,
                          note: decision.note,
                        },
                      }
                    : entry,
                ),
              );
              log.set(
                t("showcase.p1.approval_queue.log.decided", {
                  requestId: decision.requestId,
                  outcome: decision.outcome,
                }),
              );
            }}
          />
          <Log>{log()}</Log>
        </Case>
        <Case
          label={t("showcase.p1.approval_queue.case.done.label")}
          note={t("showcase.p1.approval_queue.case.done.note")}
        >
          <ApprovalQueue
            approvals={() => [
              {
                ...approvalView("d1", "运行 cargo test", "command"),
                resolution: {
                  outcome: "allowed_once",
                  optionId: "allow_once",
                  note: null,
                },
              },
              {
                ...approvalView("d2", "写 tests/test_word_count.py", "file_write"),
                resolution: {
                  outcome: "denied",
                  optionId: "deny",
                  note: null,
                },
              },
            ]}
          />
        </Case>
      </Grid>
    </View>
  );
}

function PermissionRuleRowDemo() {
  const initial: PermissionRule[] = [
    {
      id: "r1",
      action: "shell",
      pattern: "cargo *",
      effect: "allow",
      description: "允许 cargo 子命令，但可能被更靠后的 deny 覆盖。",
    },
    {
      id: "r2",
      action: "shell",
      pattern: "rm -rf *",
      effect: "deny",
      description: "危险删除永不放行。",
    },
    {
      id: "r3",
      action: "write",
      pattern: "crates/ui/**",
      effect: "ask",
      disabled: true,
    },
  ];
  const rules = signal<PermissionRule[]>(initial);
  const listError = signal<string | null>(null);
  const log = signal(t("showcase.p1.permission_rules.log.initial"));
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label={t("showcase.p1.common.reset")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.permission_rules.accessibility.reset")}
          onPress={() => {
            rules.set(initial);
            listError.set(null);
            log.set(t("showcase.p1.permission_rules.log.reset"));
          }}
        />
        <Button
          label={t("showcase.p1.common.add")}
          variant="ghost"
          size="xs"
          icon="plus"
          accessibilityLabel={t("showcase.p1.permission_rules.accessibility.add")}
          onPress={() => {
            const next = `r${rules().length + 1}`;
            rules.set([
              ...rules(),
              {
                id: next,
                action: "shell",
                pattern: "git status",
                effect: "ask",
              },
            ]);
            log.set(t("showcase.p1.permission_rules.log.add", { id: next }));
          }}
        />
        <Button
          label={t("showcase.p1.common.simulate_save_failure")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.permission_rules.accessibility.simulate_save_failure")}
          onPress={() => {
            listError.set(t("showcase.p1.permission_rules.error.save_failed"));
            log.set(t("showcase.p1.permission_rules.log.save_failed"));
          }}
        />
        <Button
          label={t("showcase.p1.permission_rules.button.simulate_invalid")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.permission_rules.accessibility.simulate_invalid")}
          onPress={() => {
            rules.set([
              ...rules(),
              {
                id: `bad-${rules().length}`,
                action: "shell",
                pattern: "",
                effect: "deny",
                invalidReason: t("components.permission_rule_row.validation.pattern_required"),
              },
            ]);
            log.set(t("showcase.p1.permission_rules.log.invalid"));
          }}
        />
        <Button
          label={t("showcase.p1.permission_rules.button.empty")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.permission_rules.accessibility.empty")}
          onPress={() => {
            rules.set([]);
            log.set(t("showcase.p1.permission_rules.log.empty"));
          }}
        />
      </Bar>
      <PermissionRuleList
        rules={rules}
        defaultPolicy="ask"
        error={listError}
        onChange={(next) => {
          rules.set(next);
          log.set(
            t("showcase.p1.permission_rules.log.changed", { count: next.length }),
          );
        }}
        onSaveRules={(next) => {
          const invalid = next.find(
            (rule) => rule.pattern.trim().length === 0 && rule.invalidReason,
          );
          if (invalid) {
            return invalid.invalidReason ?? t("showcase.p1.permission_rules.error.invalid_rule");
          }
          return null;
        }}
        onAdd={() => {
          rules.set([
            ...rules(),
            {
              id: `r${rules().length + 1}`,
              action: "read",
              pattern: "docs/**",
              effect: "allow",
            },
          ]);
        }}
      />
      <Text class="font-mono text-[11px] text-muted-foreground">
        {t("showcase.p1.permission_rules.footnote")}
      </Text>
      <Log>{log()}</Log>
    </View>
  );
}

function AutoApproveRowDemo() {
  const items = signal<AutoApproveItem[]>([
    {
      id: "read",
      label: "读取文件",
      description: "读取项目内任意文件。",
      enabled: true,
    },
    {
      id: "write",
      label: "编辑写入",
      description: "写入或修改项目内文件。",
      enabled: false,
    },
    {
      id: "readonly_commands",
      label: "只读命令",
      description: "ls、cat、rg 等不改变状态的命令。",
      enabled: false,
    },
    {
      id: "any_command",
      label: "执行任意命令",
      description: "包含删除、改写与网络操作，永不受自动批准影响。",
      enabled: false,
      dangerous: true,
    },
    {
      id: "network",
      label: "访问网络",
      description: "允许 curl、git fetch 等联网请求（不等同于危险操作）。",
      enabled: false,
    },
  ]);
  const log = signal(t("showcase.p1.auto_approve.log.initial"));
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label={t("showcase.p1.common.simulate_save_failure")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.auto_approve.accessibility.simulate_save_failure")}
          onPress={() => {
            items.set(
              items().map((item) =>
                item.id === "write"
                  ? { ...item, saving: false, error: t("showcase.p1.auto_approve.error.write_failed") }
                  : item,
              ),
            );
            log.set(t("showcase.p1.auto_approve.log.rollback"));
          }}
        />
        <Button
          label={t("showcase.p1.common.reset")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.auto_approve.accessibility.reset")}
          onPress={() => {
            items.set(
              items().map((item) => ({
                ...item,
                enabled: item.id === "read",
                saving: false,
                error: null,
                conflict: null,
              })),
            );
            log.set(t("showcase.p1.auto_approve.log.reset"));
          }}
        />
      </Bar>
      <AutoApproveRow
        items={items}
        onToggle={(id, enabled) => {
          items.set(
            items().map((item) =>
              item.id === id
                ? { ...item, enabled, saving: true, error: null }
                : item,
            ),
          );
          setTimeout(() => {
            items.set(
              items().map((item) =>
                item.id === id ? { ...item, saving: false } : item,
              ),
            );
          }, 350);
          log.set(
            t("showcase.p1.auto_approve.log.toggle", {
              id,
              enabled: enabled ? "true" : "false",
            }),
          );
        }}
        onRejectDangerous={(id, reason) => {
          log.set(t("showcase.p1.auto_approve.log.rejected", { id, reason }));
        }}
      />
      <Log>{log()}</Log>
    </View>
  );
}

function CompactionDividerDemo() {
  const summary: CompactionSummaryView = {
    body: "把 P0 组件与 0.4.0 库件对齐，保留最近 2 轮原文；剩余待办是把 SettingsWindow 接入 Ctrl+,。",
    goal: "完成 dot-code P1 项目侧组件与设置窗。",
    done: ["21 个项目件落盘", "示例页状态矩阵", "无裸 hex / is_terminal"],
    todo: ["设置窗真实回调", "PR 与验收说明"],
    charCount: 1840,
  };
  const expanded = signal(false);
  return (
    <View class="flex w-full min-w-0 flex-col gap-3">
      <Grid>
        <Case
          label={t("showcase.p1.compaction.case.compacting.label")}
          note={t("showcase.p1.compaction.case.compacting.note")}
        >
          <CompactionDivider
            beforeTokens={112000}
            afterTokens={null}
            state="compacting"
            trigger="auto"
            manualCompactionAvailable={false}
          />
        </Case>
        <Case
          label={t("showcase.p1.compaction.case.collapsed.label")}
          note={t("showcase.p1.compaction.case.collapsed.note")}
        >
          <CompactionDivider
            beforeTokens={112000}
            afterTokens={38000}
            state="done"
            trigger="auto"
            summary={summary}
            expanded={expanded}
            onToggle={(next) => expanded.set(next)}
            manualCompactionAvailable={false}
          />
        </Case>
      </Grid>
      <Grid>
        <Case
          label={t("showcase.p1.compaction.case.expanded.label")}
          note={t("showcase.p1.compaction.case.expanded.note")}
        >
          <CompactionDivider
            beforeTokens={112000}
            afterTokens={38000}
            state="done"
            trigger="manual"
            summary={summary}
            expanded={true}
            manualCompactionAvailable={false}
          />
        </Case>
        <Case
          label={t("showcase.p1.compaction.case.deleted.label")}
          note={t("showcase.p1.compaction.case.deleted.note")}
        >
          <CompactionDivider
            beforeTokens={90000}
            afterTokens={31000}
            state="done"
            trigger="auto"
            summary={null}
            summaryDeleted={true}
          />
        </Case>
      </Grid>
    </View>
  );
}

function SubagentBarDemo() {
  const tabs = signal<SubagentTab[]>([
    { id: "main", label: "主会话", kind: "main", status: "completed" },
    {
      id: "review",
      label: "review docs",
      kind: "subagent",
      status: "running",
      detail: "read AGENTS.md",
    },
    {
      id: "tests",
      label: "tests",
      kind: "subagent",
      status: "failed",
      reason: "fixture missing",
    },
    {
      id: "dev",
      label: "dev server :5173",
      kind: "job",
      status: "running",
      detail: "uv run dev",
    },
  ]);
  const active = signal("main");
  const scrolls = signal<Record<string, number>>({
    main: 420,
    review: 128,
    tests: 64,
    dev: 18,
  });
  const log = signal(t("showcase.p1.subagent_bar.log.initial"));
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label={t("showcase.p1.common.reset")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.subagent_bar.accessibility.reset")}
          onPress={() => {
            active.set("main");
            log.set(t("showcase.p1.subagent_bar.log.reset"));
          }}
        />
        <Button
          label={t("showcase.p1.subagent_bar.button.stop_review")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.subagent_bar.accessibility.stop_review")}
          onPress={() =>
            tabs.set(
              tabs().map((tab) =>
                tab.id === "review"
                  ? { ...tab, status: "stopped" as const }
                  : tab,
              ),
            )
          }
        />
        <Button
          label={t("showcase.p1.subagent_bar.button.complete_review")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.subagent_bar.accessibility.complete_review")}
          onPress={() =>
            tabs.set(
              tabs().map((tab) =>
                tab.id === "review"
                  ? { ...tab, status: "completed" as const }
                  : tab,
              ),
            )
          }
        />
        <Button
          label={t("showcase.p1.subagent_bar.button.no_subagents")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.subagent_bar.accessibility.no_subagents")}
          onPress={() => {
            tabs.set([
              { id: "main", label: "主会话", kind: "main", status: "completed" },
            ]);
            active.set("main");
            log.set(t("showcase.p1.subagent_bar.log.hidden"));
          }}
        />
      </Bar>
      <SubagentBar
        tabs={tabs}
        activeId={active}
        onSelect={(id) => {
          active.set(id);
          log.set(
            t("showcase.p1.subagent_bar.log.select", {
              id,
              scroll: scrolls()[id] ?? 0,
            }),
          );
        }}
        onBack={() => {
          active.set("main");
          log.set(
            t("showcase.p1.subagent_bar.log.back", {
              scroll: scrolls().main,
            }),
          );
        }}
      />
      <Log>{log()}</Log>
      <Text class="font-mono text-[11px] text-muted-foreground">
        {t("showcase.p1.subagent_bar.footnote")}
      </Text>
    </View>
  );
}

function SubagentChipDemo() {
  const log = signal(t("showcase.p1.subagent_chip.log.idle"));
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <SubagentChip
          name="review"
          status="running"
          onOpen={() => log.set(t("showcase.p1.subagent_chip.log.open_running"))}
        />
        <SubagentChip
          name="review"
          status="completed"
          onOpen={() => log.set(t("showcase.p1.subagent_chip.log.open_completed"))}
        />
        <SubagentChip
          name="tests"
          status="failed"
          reason="fixture missing"
          onOpen={() => log.set(t("showcase.p1.subagent_chip.log.open_failed"))}
        />
        <SubagentChip
          name="lint"
          status="stopped"
          onOpen={() => log.set(t("showcase.p1.subagent_chip.log.open_stopped"))}
        />
        <SubagentChip name="review" status="completed" collapsed />
        <SubagentChip name="review" status="completed" readonly />
      </Bar>
      <Log>{log()}</Log>
      <Text class="font-mono text-[11px] text-muted-foreground">
        {t("showcase.p1.subagent_chip.footnote")}
      </Text>
    </View>
  );
}

function jobView(
  id: string,
  status: JobView["status"],
  overrides?: Partial<JobView>,
): JobView {
  return {
    id,
    command: "uv run dev --port 5173",
    description: "本地开发服务器",
    cwd: "~/code/dot-code",
    port: "5173",
    duration: "2m 18s",
    status,
    exitCode:
      status === "completed" ? 0 : status === "failed" ? 101 : null,
    outputTail:
      status === "failed"
        ? [
            "thread 'main' panicked at src/server.rs:42",
            "address already in use: 0.0.0.0:5173",
            "stack backtrace:",
            "   0: rust_begin_unwind",
            "   1: core::panicking::panic_fmt",
          ]
        : null,
    timeoutHint:
      status === "timed_out" ? "已超时 · 可移入后台并继续" : null,
    ...overrides,
  };
}

function JobRowDemo() {
  const job = signal<JobView>(jobView("demo", "running"));
  const log = signal(t("showcase.p1.job_row.log.running"));
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label={t("showcase.p1.job_row.button.running")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.job_row.accessibility.running")}
          onPress={() => {
            job.set(jobView("demo", "running"));
            log.set(t("showcase.p1.job_row.log.running"));
          }}
        />
        <Button
          label={t("showcase.p1.job_row.button.background")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.job_row.accessibility.background")}
          onPress={() => {
            job.set(jobView("demo", "backgrounded"));
            log.set(t("showcase.p1.job_row.log.backgrounded"));
          }}
        />
        <Button
          label={t("showcase.p1.job_row.button.completed")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.job_row.accessibility.completed")}
          onPress={() => {
            job.set(jobView("demo", "completed", { duration: "4m 02s" }));
            log.set(t("showcase.p1.job_row.log.completed"));
          }}
        />
        <Button
          label={t("showcase.p1.job_row.button.failed")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.job_row.accessibility.failed")}
          onPress={() => {
            job.set(
              jobView("demo", "failed", {
                duration: "12s",
                outputTail: [
                  "thread 'main' panicked at src/server.rs:42",
                  "address already in use: 0.0.0.0:5173",
                  "stack backtrace:",
                  "   0: rust_begin_unwind",
                  "   1: core::panicking::panic_fmt",
                ],
              }),
            );
            log.set(t("showcase.p1.job_row.log.failed"));
          }}
        />
        <Button
          label={t("showcase.p1.job_row.button.timed_out")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.job_row.accessibility.timed_out")}
          onPress={() => {
            job.set(jobView("demo", "timed_out"));
            log.set(t("showcase.p1.job_row.log.timed_out"));
          }}
        />
      </Bar>
      <JobRow
        job={job}
        onBackground={() => {
          job.set(jobView("demo", "backgrounded"));
          log.set(t("showcase.p1.job_row.log.backgrounded_action"));
        }}
        onKill={() => {
          job.set(jobView("demo", "cancelled", { duration: "2m 31s" }));
          log.set(t("showcase.p1.job_row.log.kill"));
        }}
        onViewOutput={() =>
          log.set(
            t("showcase.p1.job_row.log.output", {
              path: job().outputPath ?? t("showcase.p1.job_row.local_output_view"),
            }),
          )
        }
      />
      <Log>{log()}</Log>
    </View>
  );
}

function UsageLimitBannerDemo() {
  const limit = signal<UsageLimitView>({
    state: "exhausted",
    resetAt: "14:20",
    remainingLabel: "还剩 51m",
    remainingPercent: 64,
    autoResumeSupported: true,
    canSwitchModel: true,
    modelLabel: "gpt-6.2-sol",
  });
  const log = signal(t("showcase.p1.usage_limit.log.exhausted_reset"));
  const reset = () => {
    limit.set({
      state: "exhausted",
      resetAt: "14:20",
      remainingLabel: "还剩 51m",
      remainingPercent: 64,
      autoResumeSupported: true,
      canSwitchModel: true,
      modelLabel: "gpt-6.2-sol",
    });
    log.set(t("showcase.p1.usage_limit.log.exhausted"));
  };
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label={t("showcase.p1.usage_limit.button.near")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.usage_limit.accessibility.near")}
          onPress={() => {
            limit.set({
              state: "near",
              resetAt: "14:20",
              remainingLabel: "还剩 51m",
              autoResumeSupported: true,
              canSwitchModel: true,
              modelLabel: "gpt-6.2-sol",
            });
            log.set(t("showcase.p1.usage_limit.log.near"));
          }}
        />
        <Button
          label={t("showcase.p1.usage_limit.button.exhausted")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.usage_limit.accessibility.exhausted")}
          onPress={reset}
        />
        <Button
          label={t("showcase.p1.usage_limit.button.no_auto_resume")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.usage_limit.accessibility.no_auto_resume")}
          onPress={() => {
            limit.set({
              state: "exhausted",
              resetAt: "14:20",
              remainingLabel: "还剩 51m",
              autoResumeSupported: false,
              autoResumeReason: "当前宿主没有自动续跑的调度器",
              canSwitchModel: true,
              modelLabel: "gpt-6.2-sol",
            });
            log.set(t("showcase.p1.usage_limit.log.unsupported"));
          }}
        />
        <Button
          label={t("showcase.p1.usage_limit.button.available_hidden")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.usage_limit.accessibility.available_hidden")}
          onPress={() => {
            limit.set({ state: "available" });
            log.set(t("showcase.p1.usage_limit.log.available"));
          }}
        />
      </Bar>
      <UsageLimitBanner
        limit={limit}
        onWaitForReset={() => {
          limit.set({
            state: "waiting",
            resetAt: "14:20",
            remainingLabel: "还剩 51m",
            remainingSeconds: 133,
            remainingPercent: 62,
            autoResumeSupported: true,
            canSwitchModel: true,
            modelLabel: "gpt-6.2-sol",
          });
          log.set(t("showcase.p1.usage_limit.log.wait"));
        }}
        onCancelWait={() => {
          reset();
          log.set(t("showcase.p1.usage_limit.log.cancel_wait"));
        }}
        onSwitchModel={() => log.set(t("showcase.p1.usage_limit.log.switch_model"))}
      />
      <Grid>
        <Case
          label={t("showcase.p1.usage_limit.case.waiting.label")}
          note={t("showcase.p1.usage_limit.case.waiting.note")}
        >
          <UsageLimitBanner
            limit={{
              state: "waiting",
              resetAt: "14:20",
              remainingLabel: "还剩 51m",
              remainingSeconds: 133,
              remainingPercent: 62,
              autoResumeSupported: true,
              modelLabel: "gpt-6.2-sol",
            }}
            onCancelWait={() => log.set(t("showcase.p1.usage_limit.log.cancel_wait_static"))}
          />
        </Case>
        <Case
          label={t("showcase.p1.usage_limit.case.resumed.label")}
          note={t("showcase.p1.usage_limit.case.resumed.note")}
        >
          <UsageLimitBanner
            limit={{
              state: "resumed",
              message: "14:20 已到重置时间，继续当前会话。",
              modelLabel: "gpt-6.2-sol",
            }}
          />
        </Case>
        <Case
          label={t("showcase.p1.usage_limit.case.unsupported.label")}
          note={t("showcase.p1.usage_limit.case.unsupported.note")}
        >
          <UsageLimitBanner
            limit={{
              state: "unsupported",
              message: "当前宿主不支持自动续跑，也不会显示「等它重置」按钮。",
              canSwitchModel: false,
              switchModelReason: "换模型不可用：宿主未提供模型选择回调。",
            }}
          />
        </Case>
      </Grid>
      <Log>{log()}</Log>
    </View>
  );
}

function SessionRecapCardDemo() {
  const recap = signal<SessionRecapView>({
    eligible: true,
    state: "ready",
    agoLabel: "3 分钟前",
    summary:
      "你不在时完成了 21 个项目件的初版落盘，并停在全量 nsh check；没有改动默认模型。",
    detail:
      "下一步是接入 SettingsWindow 的真实回调、冻结 showcase 状态矩阵并开 PR。",
  });
  const log = signal(t("showcase.p1.recap_card.log.initial"));
  return (
    <View class="flex w-full min-w-0 flex-col gap-3">
      <Bar>
        <Button
          label={t("showcase.p1.recap_card.button.expandable")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.recap_card.accessibility.expandable")}
          onPress={() => {
            recap.set({
              eligible: true,
              state: "ready",
              agoLabel: "3 分钟前",
              summary:
                "你不在时完成了 21 个项目件的初版落盘，并停在全量 nsh check；没有改动默认模型。",
              detail:
                "下一步是接入 SettingsWindow 的真实回调、冻结 showcase 状态矩阵并开 PR。",
            });
            log.set(t("showcase.p1.recap_card.log.ready"));
          }}
        />
        <Button
          label={t("showcase.p1.recap_card.button.generating")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.recap_card.accessibility.generating")}
          onPress={() => {
            recap.set({
              eligible: true,
              state: "generating",
              agoLabel: "刚刚",
              summary: "",
            });
            log.set(t("showcase.p1.recap_card.log.generating"));
          }}
        />
        <Button
          label={t("showcase.p1.recap_card.button.read")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.recap_card.accessibility.read")}
          onPress={() => {
            recap.set({
              eligible: true,
              state: "read",
              agoLabel: "3 分钟前",
              summary:
                "你不在时完成了 21 个项目件的初版落盘，并停在全量 nsh check；没有改动默认模型。",
            });
            log.set(t("showcase.p1.recap_card.log.read"));
          }}
        />
        <Button
          label={t("showcase.p1.recap_card.button.notification_wake")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.recap_card.accessibility.notification_wake")}
          onPress={() => {
            recap.set({
              eligible: true,
              state: "ready",
              agoLabel: "1 分钟前",
              notificationWake: true,
              summary: "后台轮次已完成，点开即可查看摘要。",
            });
            log.set(t("showcase.p1.recap_card.log.notification_wake"));
          }}
        />
        <Button
          label={t("showcase.p1.recap_card.button.ineligible")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.recap_card.accessibility.ineligible")}
          onPress={() => {
            recap.set({
              eligible: false,
              state: "ready",
              agoLabel: "刚刚",
              summary: "",
            });
            log.set(t("showcase.p1.recap_card.log.ineligible"));
          }}
        />
      </Bar>
      <SessionRecapCard
        recap={recap}
        onRegenerate={() => {
          recap.set({
            ...recap(),
            eligible: true,
            state: "generating",
            regenerating: true,
          });
          log.set(t("showcase.p1.recap_card.log.regenerate"));
          setTimeout(() => {
            recap.set({
              ...recap(),
              state: "ready",
              regenerating: false,
              summary: "已重新生成回顾：代码已通过检查，设置窗仍需接入。",
            });
          }, 500);
        }}
        onMarkRead={() => {
          recap.set({ ...recap(), state: "read" });
          log.set(t("showcase.p1.recap_card.log.mark_read"));
        }}
      />
      <Grid>
        <Case
          label={t("showcase.p1.recap_card.case.read.label")}
          note={t("showcase.p1.recap_card.case.read.note")}
        >
          <SessionRecapCard
            recap={{
              eligible: true,
              state: "read",
              agoLabel: "5 分钟前",
              summary: "已完成上一轮验证。",
            }}
          />
        </Case>
        <Case
          label={t("showcase.p1.recap_card.case.wake.label")}
          note={t("showcase.p1.recap_card.case.wake.note")}
        >
          <SessionRecapCard
            recap={{
              eligible: true,
              state: "ready",
              agoLabel: "1 分钟前",
              notificationWake: true,
              summary: "后台轮次完成，点开查看详情。",
              detail: "展开后仍显示完整摘要。",
            }}
          />
        </Case>
      </Grid>
      <Log>{log()}</Log>
    </View>
  );
}

function TurnStatsRowDemo() {
  const stats = signal<TurnStatsView>({
    state: "done",
    elapsedMs: 42000,
    steps: 4,
    failedSteps: 1,
    inputTokens: 12400,
    outputTokens: 1800,
    cacheHitPercent: 72,
    costUsd: 0.21,
    testsPassed: 12,
    testsFailed: 0,
    toolCalls: 6,
  });
  const log = signal(t("showcase.p1.turn_stats.log.initial"));
  return (
    <View class="flex w-full min-w-0 flex-col gap-3">
      <Bar>
        <Button
          label={t("showcase.p1.common.done")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.turn_stats.accessibility.done")}
          onPress={() => {
            stats.set({
              state: "done",
              elapsedMs: 42000,
              steps: 4,
              failedSteps: 1,
              inputTokens: 12400,
              outputTokens: 1800,
              cacheHitPercent: 72,
              costUsd: 0.21,
              testsPassed: 12,
              testsFailed: 0,
              toolCalls: 6,
            });
            log.set(t("showcase.p1.turn_stats.log.done"));
          }}
        />
        <Button
          label={t("showcase.p1.turn_stats.button.running_no_elapsed")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.turn_stats.accessibility.running_no_elapsed")}
          onPress={() => {
            stats.set({ state: "running", steps: 2 });
            log.set(t("showcase.p1.turn_stats.log.running_no_elapsed"));
          }}
        />
        <Button
          label={t("showcase.p1.turn_stats.button.running_elapsed")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.turn_stats.accessibility.running_elapsed")}
          onPress={() => {
            stats.set({ state: "running", elapsedMs: 7400, steps: 2 });
            log.set(t("showcase.p1.turn_stats.log.running_elapsed"));
          }}
        />
        <Button
          label={t("showcase.p1.common.cancel")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.turn_stats.accessibility.cancel")}
          onPress={() => {
            stats.set({
              state: "cancelled",
              elapsedMs: 12500,
              steps: 2,
              inputTokens: 3200,
              outputTokens: 400,
              costUsd: 0.04,
            });
            log.set(t("showcase.p1.turn_stats.log.cancelled"));
          }}
        />
        <Button
          label={t("showcase.p1.common.failed")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.turn_stats.accessibility.failed")}
          onPress={() => {
            stats.set({
              state: "failed",
              elapsedMs: 8100,
              steps: 3,
              failedSteps: 2,
              inputTokens: 4100,
              outputTokens: 260,
              costUsd: 0.03,
              testsPassed: 7,
              testsFailed: 2,
              toolCalls: 3,
            });
            log.set(t("showcase.p1.turn_stats.log.failed"));
          }}
        />
        <Button
          label={t("showcase.p1.turn_stats.button.hidden")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.turn_stats.accessibility.hidden")}
          onPress={() => {
            stats.set({ state: "done", hasData: false });
            log.set(t("showcase.p1.turn_stats.log.hidden"));
          }}
        />
      </Bar>
      <TurnStatsRow stats={stats} />
      <Text class="font-mono text-[11px] text-muted-foreground">
        {t("showcase.p1.turn_stats.footnote")}
      </Text>
      <Log>{log()}</Log>
    </View>
  );
}

function CheckpointTimelineDemo() {
  const patch = [
    "diff --git a/crates/ui/src/workspace.tsx b/crates/ui/src/workspace.tsx",
    "--- a/crates/ui/src/workspace.tsx",
    "+++ b/crates/ui/src/workspace.tsx",
    "@@ -1,4 +1,5 @@",
    " export function WorkspaceView() {",
    "+  const settingsOpen = signal(false);",
    "   return <View />;",
    " }",
    "",
  ].join("\n");
  const initial: CheckpointTimelineItem[] = [
    {
      id: "c1",
      turn: 1,
      title: "接入 SettingsWindow 骨架",
      time: "12:41:08",
      fileCount: 2,
      patch,
    },
    {
      id: "c2",
      turn: 2,
      title: "补齐 8 页真实回调",
      time: "12:44:22",
      fileCount: 3,
      current: true,
      patch,
    },
    {
      id: "c3",
      turn: 3,
      title: "展示页状态矩阵",
      time: "12:49:10",
      fileCount: 1,
      patch,
    },
  ];
  const checkpoints = signal<CheckpointTimelineItem[]>(initial);
  const previewAvailable = signal(true);
  const previewError = signal<string | null>(null);
  const log = signal(t("showcase.p1.checkpoints.log.initial"));
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label={t("showcase.p1.common.reset")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.checkpoints.accessibility.reset")}
          onPress={() => {
            checkpoints.set(initial);
            previewAvailable.set(true);
            previewError.set(null);
            log.set(t("showcase.p1.checkpoints.log.reset"));
          }}
        />
        <Button
          label={t("showcase.p1.checkpoints.button.no_preview")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.checkpoints.accessibility.no_preview")}
          onPress={() => {
            previewAvailable.set(!previewAvailable());
            log.set(
              previewAvailable()
                ? t("showcase.p1.checkpoints.log.preview_available")
                : t("showcase.p1.checkpoints.log.preview_unavailable"),
            );
          }}
        />
        <Button
          label={t("showcase.p1.checkpoints.button.preview_failed")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.checkpoints.accessibility.preview_failed")}
          onPress={() => {
            previewError.set(t("showcase.p1.checkpoints.error.patch_missing"));
            log.set(t("showcase.p1.checkpoints.log.preview_error"));
          }}
        />
        <Button
          label={t("showcase.p1.checkpoints.button.empty")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.checkpoints.accessibility.empty")}
          onPress={() => {
            checkpoints.set([]);
            log.set(t("showcase.p1.checkpoints.log.empty"));
          }}
        />
      </Bar>
      <CheckpointTimeline
        checkpoints={checkpoints}
        previewRevertAvailable={previewAvailable}
        previewError={previewError}
        onSelect={(id) => log.set(t("showcase.p1.checkpoints.log.select", { id }))}
        onRevert={(id) => {
          const index = checkpoints().findIndex((item) => item.id === id);
          if (index < 0) {
            return;
          }
          checkpoints.set(
            checkpoints().map((item, position) =>
              position >= index ? { ...item, reverted: true, current: false } : item,
            ),
          );
          log.set(t("showcase.p1.checkpoints.log.reverted", { id }));
        }}
      />
      <Text class="font-mono text-[11px] text-muted-foreground">
        {t("showcase.p1.checkpoints.footnote")}
      </Text>
      <Log>{log()}</Log>
    </View>
  );
}

function UndoPreviewDemoView(): UndoPreviewView {
  return {
    sessionId: "demo",
    step: 2,
    canRevert: true,
    overwriteCount: 0,
    reason: null,
    files: [
      {
        path: "crates/ui/src/workspace.tsx",
        status: "restore",
        added: 42,
        removed: 6,
        detail: "patch applies backwards cleanly",
      },
      {
        path: "crates/ui/src/components/SettingsWindow.tsx",
        status: "delete",
        added: 0,
        removed: 180,
        detail: "created by this turn",
      },
      {
        path: "notes.txt",
        status: "preserve",
        added: 2,
        removed: 0,
        detail: "edited after this turn",
      },
    ],
  };
}

function RewindButtonDemo() {
  const previewAvailable = signal(true);
  const canRewind = signal(true);
  const readonly = signal(false);
  const log = signal(t("showcase.p1.rewind.log.ready"));
  return (
    <View class="flex w-full min-w-0 flex-col gap-3">
      <Bar>
        <Button
          label={t("showcase.p1.rewind.button.can_rewind")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.rewind.accessibility.can_rewind")}
          onPress={() => {
            canRewind.set(true);
            readonly.set(false);
            log.set(t("showcase.p1.rewind.log.can_rewind"));
          }}
        />
        <Button
          label={t("showcase.p1.rewind.button.cannot_rewind")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.rewind.accessibility.cannot_rewind")}
          onPress={() => {
            canRewind.set(false);
            log.set(t("showcase.p1.rewind.log.cannot_rewind"));
          }}
        />
        <Button
          label={t("showcase.p1.rewind.button.readonly")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.rewind.accessibility.readonly")}
          onPress={() => {
            readonly.set(true);
            log.set(t("showcase.p1.rewind.log.readonly"));
          }}
        />
        <Button
          label={t("showcase.p1.rewind.button.no_preview")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.rewind.accessibility.no_preview")}
          onPress={() => {
            previewAvailable.set(!previewAvailable());
            log.set(
              previewAvailable()
                ? t("showcase.p1.rewind.log.preview_available")
                : t("showcase.p1.rewind.log.preview_unavailable"),
            );
          }}
        />
      </Bar>
      <View class="flex w-full min-w-0 flex-col gap-2 bg-card p-3">
        <RewindButton
          messageText="为 word_count 补测试并运行 cargo test"
          canRewind={canRewind}
          readonly={readonly}
          previewAvailable={previewAvailable}
          preview={() => UndoPreviewDemoView()}
          onConfirmRestore={(_preview, overwrite) =>
            log.set(
              t("showcase.p1.rewind.log.confirmed", {
                overwrite: overwrite ? "true" : "false",
              }),
            )
          }
          onCancelTurn={() => log.set(t("showcase.p1.rewind.log.cancel_turn"))}
          onReturnToComposer={(text) =>
            log.set(t("showcase.p1.rewind.log.composer", { text }))
          }
        />
        <Log>{log()}</Log>
      </View>
      <Text class="font-mono text-[11px] text-muted-foreground">
        {t("showcase.p1.rewind.footnote")}
      </Text>
    </View>
  );
}

function SessionInfoPanelDemo() {
  const open = signal(false);
  const mode = signal<"normal" | "archived" | "no_context" | "readonly">("normal");
  const log = signal(t("showcase.p1.session_info.log.initial"));
  const view = (): SessionInfoView => ({
    sessionId: "7c2a91",
    title: "完善 P1 组件与设置窗",
    model: "gpt-6.2-sol",
    effort: "medium",
    connection: "openai",
    directory:
      "/home/nevermore/orca/workspaces/dot-code/p1-project/crates/ui/src/workspace.tsx",
    branch: "Yuze0101/p1-project",
    contextUsed: 32400,
    contextWindow: 128000,
    cacheHitPercent: 72,
    costUsd: 0.41,
    createdAt: "2026-12-20 12:10",
    updatedAt: "2026-12-20 13:02",
    contextFilePath:
      mode() === "no_context"
        ? null
        : "/home/nevermore/.dot-code/sessions/7c2a91/context.json",
    archived: mode() === "archived",
    archivedAt: mode() === "archived" ? "2026-12-20 13:05" : null,
    readOnly: mode() === "readonly",
  });
  const openWith = (next: typeof mode extends () => infer T ? T : never) => {
    mode.set(next);
    open.set(true);
    log.set(t("showcase.p1.session_info.log.open_state", { state: next }));
  };
  effect(() =>
    keymap.bind(
      "mod+i",
      () => {
        if (!open()) {
          open.set(true);
          log.set(t("showcase.p1.session_info.log.open_shortcut"));
        }
      },
      { when: "always" },
    ),
  );
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label={t("showcase.p1.session_info.button.open_normal")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.session_info.accessibility.open_normal")}
          onPress={() => openWith("normal")}
        />
        <Button
          label={t("showcase.p1.session_info.button.open_archived")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.session_info.accessibility.open_archived")}
          onPress={() => openWith("archived")}
        />
        <Button
          label={t("showcase.p1.session_info.button.open_no_context")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.session_info.accessibility.open_no_context")}
          onPress={() => openWith("no_context")}
        />
        <Button
          label={t("showcase.p1.session_info.button.open_readonly")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.session_info.accessibility.open_readonly")}
          onPress={() => openWith("readonly")}
        />
        <Badge
          label={t("showcase.p1.session_info.badge.shortcut")}
          variant="outline"
        />
      </Bar>
      <Log>{log()}</Log>
      <SessionInfoPanel
        open={open}
        info={view}
        onOpenChange={(next) => {
          open.set(next);
          log.set(
            next
              ? t("showcase.p1.session_info.log.opened")
              : t("showcase.p1.session_info.log.closed"),
          );
        }}
        onCopy={(value) =>
          log.set(t("showcase.p1.session_info.log.copied", { value }))
        }
        onViewContext={() => log.set(t("showcase.p1.session_info.log.view_context"))}
        onArchive={() => {
          mode.set("archived");
          log.set(t("showcase.p1.session_info.log.archived"));
        }}
        onRestore={() => {
          mode.set("normal");
          log.set(t("showcase.p1.session_info.log.restored"));
        }}
      />
    </View>
  );
}

function BranchSelectorDemo() {
  const branch = signal<string | null>("main");
  const dirty = signal(false);
  const error = signal<string | null>(null);
  const switching = signal(false);
  const log = signal(t("showcase.p1.branch_selector.log.initial"));
  const branches: BranchInfo[] = [
    { name: "main", current: true },
    { name: "feat/word-count", ahead: 2, behind: 0 },
    { name: "fix/e2e-desktop", updatedLabel: "3 天前" },
    { name: "wip/conflict", conflict: true },
  ];
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label={t("showcase.p1.branch_selector.button.clean")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.branch_selector.accessibility.clean")}
          onPress={() => {
            dirty.set(false);
            error.set(null);
            branch.set("main");
            log.set(t("showcase.p1.branch_selector.log.clean"));
          }}
        />
        <Button
          label={t("showcase.p1.branch_selector.button.dirty")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.branch_selector.accessibility.dirty")}
          onPress={() => {
            dirty.set(true);
            error.set(null);
            log.set(t("showcase.p1.branch_selector.log.dirty"));
          }}
        />
        <Button
          label={t("showcase.p1.branch_selector.button.simulate_failure")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.branch_selector.accessibility.simulate_failure")}
          onPress={() => {
            error.set(
              t("showcase.p1.branch_selector.error.switch_untracked", {
                branch: "fix/e2e-desktop",
              }),
            );
            log.set(
              t("showcase.p1.branch_selector.log.failed", {
                branch: branch() ?? t("showcase.p1.home_start.no_branch"),
              }),
            );
          }}
        />
        <Button
          label={t("showcase.p1.branch_selector.button.no_git")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.branch_selector.accessibility.no_git")}
          onPress={() => {
            branch.set(null);
            log.set(t("showcase.p1.branch_selector.log.no_git"));
          }}
        />
        <Button
          label={t("showcase.p1.branch_selector.button.restore_git")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.branch_selector.accessibility.restore_git")}
          onPress={() => {
            branch.set("main");
            log.set(t("showcase.p1.branch_selector.log.initial"));
          }}
        />
      </Bar>
      <BranchSelector
        branch={branch}
        branches={() => branches}
        dirty={dirty}
        switching={switching}
        error={error}
        canCreateBranch={true}
        canCreateWorktree={true}
        onSwitch={(next) => {
          if (next === "fix/e2e-desktop") {
            error.set(
              t("showcase.p1.branch_selector.error.switch_rejected", {
                branch: "fix/e2e-desktop",
              }),
            );
            log.set(
              t("showcase.p1.branch_selector.log.failed", {
                branch: branch() ?? t("showcase.p1.home_start.no_branch"),
              }),
            );
            return;
          }
          branch.set(next);
          error.set(null);
          log.set(t("showcase.p1.branch_selector.log.switched", { branch: next }));
        }}
        onCreateBranch={() => log.set(t("showcase.p1.branch_selector.log.new_branch"))}
        onCreateWorktree={() => log.set(t("showcase.p1.branch_selector.log.new_worktree"))}
      />
      <Text class="font-mono text-[11px] text-muted-foreground">
        {t("showcase.p1.branch_selector.footnote")}
      </Text>
      <Log>{log()}</Log>
    </View>
  );
}

const SAMPLE_LINES = Array.from(
  { length: 32 },
  (_, index) =>
    `export const row${index + 1} = "${index % 3 === 0 ? "settings" : "workspace"} · ${index + 1}";`,
).join("\n");

function fileViews(): Record<string, FilePreviewView> {
  return {
    code: {
      path: "/work/dot-code/crates/ui/src/workspace.tsx",
      projectRoot: "/work/dot-code",
      name: "workspace.tsx",
      bytes: 4096,
      kind: "code",
      status: "ready",
      text: SAMPLE_LINES,
      lines: 32,
      language: "tsx",
    },
    markdown: {
      path: "/work/dot-code/README.md",
      projectRoot: "/work/dot-code",
      name: "README.md",
      bytes: 4820,
      kind: "markdown",
      status: "ready",
      text: "# Dot Code\n\n- P1 组件\n- SettingsWindow\n",
      markdown:
        "# Dot Code\n\n- P1 组件\n- SettingsWindow\n\n> Markdown 可在「源 / 渲染」间切换。\n",
    },
    csv: {
      path: "/work/dot-code/data/integrations.csv",
      projectRoot: "/work/dot-code",
      name: "integrations.csv",
      bytes: 2048,
      kind: "csv",
      status: "ready",
      text: "name,tools,status\ngithub,14,authenticated\nlinear,8,pending\nnotion,0,error\nfrontend-design,6,local",
    },
    image: {
      path: "/work/dot-code/assets/preview.png",
      projectRoot: "/work/dot-code",
      name: "preview.png",
      bytes: 420000,
      kind: "image",
      status: "ready",
      imageSrc:
        "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAusB9Y9Zl1sAAAAASUVORK5CYII=",
      dimensions: "1280×800",
    },
    pdf: {
      path: "/work/dot-code/docs/report.pdf",
      projectRoot: "/work/dot-code",
      name: "report.pdf",
      bytes: 1400000,
      kind: "pdf",
      status: "ready",
      reason: "当前运行时未提供 PDF 渲染器；可使用系统打开或下载。",
    },
    html: {
      path: "/work/dot-code/docs/page.html",
      projectRoot: "/work/dot-code",
      name: "page.html",
      bytes: 860,
      kind: "html",
      status: "ready",
      text: "<h1>Hello</h1>\n<script>alert('never runs')</script>",
    },
    svg: {
      path: "/work/dot-code/assets/icon.svg",
      projectRoot: "/work/dot-code",
      name: "icon.svg",
      bytes: 540,
      kind: "svg",
      status: "ready",
      text: '<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>',
    },
    too_large: {
      path: "/work/dot-code/logs/huge.log",
      projectRoot: "/work/dot-code",
      name: "huge.log",
      bytes: 3500000,
      kind: "text",
      status: "too_large",
      reason: "文本超过 2 MB 预览上限，已放弃预览，避免卡死。",
    },
    loading: {
      path: "/work/dot-code/src/loading.ts",
      projectRoot: "/work/dot-code",
      name: "loading.ts",
      bytes: 20480,
      kind: "code",
      status: "loading",
      text: null,
    },
    out_of_bounds: {
      path: "../../../.ssh/id_rsa",
      projectRoot: "/work/dot-code",
      name: "id_rsa",
      bytes: 1700,
      kind: "code",
      status: "ready",
      text: "SECRET KEY",
    },
    empty: {
      path: "/work/dot-code/notes/empty.md",
      projectRoot: "/work/dot-code",
      name: "empty.md",
      bytes: 0,
      kind: "markdown",
      status: "empty",
      text: "",
    },
    unsupported: {
      path: "/work/dot-code/bin/tool",
      projectRoot: "/work/dot-code",
      name: "tool",
      bytes: 4096,
      kind: "binary",
      status: "unsupported",
      reason: "二进制文件无法以文本方式预览。",
    },
  };
}

function FilePreviewPaneDemo() {
  const views = fileViews();
  const file = signal<FilePreviewView>(views.code);
  const loading = signal(false);
  const log = signal(t("showcase.p1.file_preview.log.initial"));
  const pick = (key: keyof typeof views) => {
    file.set(views[key]);
    loading.set(false);
    log.set(t("showcase.p1.file_preview.log.preview", { key }));
  };
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        {(
          [
            ["code", t("showcase.p1.file_preview.category.code")],
            ["markdown", "Markdown"],
            ["csv", "CSV"],
            ["image", t("showcase.p1.file_preview.category.image")],
            ["pdf", "PDF"],
            ["html", "HTML"],
            ["svg", "SVG"],
            ["too_large", t("showcase.p1.file_preview.category.too_large")],
            ["loading", t("showcase.p1.file_preview.category.loading")],
            ["out_of_bounds", t("showcase.p1.file_preview.category.out_of_bounds")],
            ["empty", t("showcase.p1.file_preview.category.empty")],
            ["unsupported", t("showcase.p1.file_preview.category.unsupported")],
          ] as [keyof typeof views, string][]
        ).map(([key, label]) => (
          <Button
            label={label}
            variant={file() === views[key] ? "default" : "outline"}
            size="xs"
            accessibilityLabel={t("showcase.p1.file_preview.accessibility.preview", {
              label,
            })}
            onPress={() => pick(key)}
          />
        ))}
        <Button
          label={t("showcase.p1.file_preview.button.refresh")}
          variant="ghost"
          size="xs"
          icon="refresh"
          accessibilityLabel={t("showcase.p1.file_preview.accessibility.refresh")}
          onPress={() => {
            loading.set(true);
            log.set(t("showcase.p1.file_preview.log.refreshing"));
            setTimeout(() => {
              loading.set(false);
              log.set(t("showcase.p1.file_preview.log.refreshed"));
            }, 450);
          }}
        />
      </Bar>
      <FilePreviewPane
        file={file}
        loading={loading}
        onRefresh={() => {
          loading.set(true);
          setTimeout(() => {
            loading.set(false);
            log.set(t("showcase.p1.file_preview.log.refreshed"));
          }, 450);
        }}
        onOpenExternal={() => log.set(t("showcase.p1.file_preview.log.open_external"))}
        onDownload={() => log.set(t("showcase.p1.file_preview.log.download"))}
      />
      <Text class="font-mono text-[11px] text-muted-foreground">
        {t("showcase.p1.file_preview.footnote")}
      </Text>
      <Log>{log()}</Log>
    </View>
  );
}

function TurnDoneToastDemo() {
  const notices = signal<TurnDoneNotice[]>([]);
  const foreground = signal(false);
  const log = signal(t("showcase.p1.turn_toast.log.initial"));
  let seq = 1;
  const push = (sessionId: string, sessionName: string, kind: TurnDoneNotice["kind"]) => {
    const id = `n${seq++}`;
    notices.set([
      ...notices().filter((entry) => entry.sessionId !== sessionId),
      {
        id,
        sessionId,
        sessionName,
        kind,
        summary:
          kind === "failed"
            ? "运行 cargo test 失败"
            : kind === "needs_you"
              ? "等待批准运行 rm -rf build"
              : "给 textkit 加 word_count",
        result:
          kind === "failed"
            ? "exit 1 · 2 failed"
            : kind === "needs_you"
              ? "需审批"
              : "12 通过",
      },
    ]);
    log.set(
      t("showcase.p1.turn_toast.log.push", {
        name: sessionName,
        kind,
      }),
    );
  };
  const remove = (notice: TurnDoneNotice) => {
    notices.set(notices().filter((entry) => entry.id !== notice.id));
    log.set(t("showcase.p1.turn_toast.log.remove", { name: notice.sessionName }));
  };
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label={t("showcase.p1.common.done")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.turn_toast.accessibility.completed")}
          onPress={() => push("sess-1", "textkit", "completed")}
        />
        <Button
          label={t("showcase.p1.common.failed")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.turn_toast.accessibility.failed")}
          onPress={() => push("sess-2", "dot-code", "failed")}
        />
        <Button
          label={t("showcase.p1.turn_toast.button.needs_you")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.turn_toast.accessibility.needs_you")}
          onPress={() => push("sess-3", "review", "needs_you")}
        />
        <Button
          label={t("showcase.p1.turn_toast.button.replace")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.turn_toast.accessibility.replace")}
          onPress={() => push("sess-1", "textkit", "completed")}
        />
        <Button
          label={t("showcase.p1.turn_toast.button.over_three")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.turn_toast.accessibility.over_three")}
          onPress={() => {
            push("sess-4", "notes", "failed");
            push("sess-5", "archive", "completed");
          }}
        />
        <Button
          label={t("showcase.p1.turn_toast.button.foreground")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.turn_toast.accessibility.foreground")}
          onPress={() => foreground.set(!foreground())}
        />
        <Button
          label={t("showcase.p1.common.clear")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.turn_toast.accessibility.clear")}
          onPress={() => notices.set([])}
        />
      </Bar>
      <TurnDoneToast
        notices={notices}
        foreground={foreground}
        durationMs={10000}
        maxVisible={3}
        onOpen={(notice) => {
          remove(notice);
          log.set(t("showcase.p1.turn_toast.log.open", { name: notice.sessionName }));
        }}
        onMarkRead={(notice) => {
          remove(notice);
          log.set(t("showcase.p1.turn_toast.log.mark_read", { name: notice.sessionName }));
        }}
        onGoApprove={(notice) => {
          remove(notice);
          log.set(t("showcase.p1.turn_toast.log.go_approve", { name: notice.sessionName }));
        }}
        onDismiss={remove}
      />
      <Log>{log()}</Log>
      <Text class="font-mono text-[11px] text-muted-foreground">
        {t("showcase.p1.turn_toast.footnote")}
      </Text>
    </View>
  );
}

function ProviderNoticeDemo() {
  const notice = signal<ProviderNoticeView>({
    state: "fallback",
    primaryModel: "gpt-6.2-sol",
    fallbackModel: "claude-opus-5.5",
    reason: "主模型返回 503 BAD_GATEWAY。",
  });
  const primaryRecovered = signal(false);
  const log = signal(t("showcase.p1.provider_notice.log.initial"));
  return (
    <View class="flex w-full min-w-0 flex-col gap-3">
      <Bar>
        <Button
          label={t("showcase.p1.common.reset")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.provider_notice.accessibility.reset")}
          onPress={() => {
            primaryRecovered.set(false);
            notice.set({
              state: "fallback",
              primaryModel: "gpt-6.2-sol",
              fallbackModel: "claude-opus-5.5",
              reason: "主模型返回 503 BAD_GATEWAY。",
            });
            log.set(t("showcase.p1.provider_notice.log.reset"));
          }}
        />
        <Button
          label={t("showcase.p1.provider_notice.button.primary_recovered")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.provider_notice.accessibility.primary_recovered")}
          onPress={() => {
            primaryRecovered.set(true);
            notice.set({
              state: "primary_available",
              primaryModel: "gpt-6.2-sol",
              fallbackModel: "claude-opus-5.5",
            });
            log.set(t("showcase.p1.provider_notice.log.primary_recovered"));
          }}
        />
        <Button
          label={t("showcase.p1.provider_notice.button.settled_history")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.provider_notice.accessibility.settled_history")}
          onPress={() => {
            notice.set({
              state: "settled",
              primaryModel: "gpt-6.2-sol",
              fallbackModel: "claude-opus-5.5",
              persisted: false,
              handledAt: "13:02",
            });
            log.set(t("showcase.p1.provider_notice.log.settled_history"));
          }}
        />
      </Bar>
      <ProviderNotice
        notice={notice}
        onContinueWithFallback={() => {
          notice.set({
            state: "settled",
            primaryModel: "gpt-6.2-sol",
            fallbackModel: "claude-opus-5.5",
            persisted: false,
            handledAt: "13:02",
          });
          log.set(t("showcase.p1.provider_notice.log.continue"));
        }}
        onSwitchBack={() => {
          if (primaryRecovered()) {
            notice.set({
              state: "settled",
              primaryModel: "gpt-6.2-sol",
              fallbackModel: "gpt-6.2-sol",
              persisted: false,
              handledAt: "13:03",
            });
            log.set(t("showcase.p1.provider_notice.log.switch_back"));
          } else {
            notice.set({
              state: "failed",
              primaryModel: "gpt-6.2-sol",
              fallbackModel: "claude-opus-5.5",
              error: "主模型仍不可用：503 BAD_GATEWAY。",
            });
            log.set(t("showcase.p1.provider_notice.log.switch_back_failed"));
          }
        }}
      />
      <Grid>
        <Case
          label={t("showcase.p1.provider_notice.case.settled.label")}
          note={t("showcase.p1.provider_notice.case.settled.note")}
        >
          <ProviderNotice
            notice={{
              state: "settled",
              primaryModel: "gpt-6.2-sol",
              fallbackModel: "claude-opus-5.5",
              persisted: false,
              handledAt: "13:02",
            }}
          />
        </Case>
        <Case
          label={t("showcase.p1.provider_notice.case.switch_unavailable.label")}
          note={t("showcase.p1.provider_notice.case.switch_unavailable.note")}
        >
          <ProviderNotice
            notice={{
              state: "failed",
              primaryModel: "gpt-6.2-sol",
              fallbackModel: "claude-opus-5.5",
              error: "主模型仍不可用：503 BAD_GATEWAY。",
              canSwitchBack: false,
              switchBackReason: "宿主未提供切回模型回调，已保留当前模型。",
            }}
          />
        </Case>
      </Grid>
      <Log>{log()}</Log>
    </View>
  );
}

function TerminalTabsDemo() {
  const initial: TerminalTabView[] = [
    { id: "zsh", title: "zsh", cwdLabel: "dot-code/", running: true },
    { id: "pytest", title: "pytest 1", exitCode: 0 },
    { id: "dev", title: "dev :5173", exitCode: 1 },
  ];
  const tabs = signal<TerminalTabView[]>(initial);
  const active = signal<string | null>("zsh");
  const reopened = signal(false);
  const log = signal(t("showcase.p1.terminal_tabs.log.initial"));
  let seq = 1;
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label={t("showcase.p1.common.reset")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.terminal_tabs.accessibility.reset")}
          onPress={() => {
            tabs.set(initial);
            active.set("zsh");
            reopened.set(false);
            log.set(t("showcase.p1.terminal_tabs.log.reset"));
          }}
        />
        <Button
          label={t("showcase.p1.terminal_tabs.button.one_hidden")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.terminal_tabs.accessibility.one_hidden")}
          onPress={() => {
            tabs.set([initial[0]]);
            active.set("zsh");
            log.set(t("showcase.p1.terminal_tabs.log.one_hidden"));
          }}
        />
        <Button
          label={t("showcase.p1.terminal_tabs.button.overflow")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.terminal_tabs.accessibility.overflow")}
          onPress={() => {
            const extra: TerminalTabView[] = Array.from(
              { length: 7 },
              (_, index) => ({
                id: `t${seq++}`,
                title: `cargo watch ${index + 1}`,
                running: index % 2 === 0,
                exitCode: index % 2 === 0 ? null : 0,
              }),
            );
            tabs.set([...initial, ...extra]);
            log.set(t("showcase.p1.terminal_tabs.log.overflow"));
          }}
        />
        <Button
          label={t("showcase.p1.terminal_tabs.button.reopen")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.terminal_tabs.accessibility.reopen")}
          onPress={() => {
            reopened.set(true);
            log.set(t("showcase.p1.terminal_tabs.log.reopened"));
          }}
        />
      </Bar>
      <TerminalTabs
        tabs={tabs}
        activeId={active}
        maxVisible={4}
        newTabKey="Ctrl+`"
        reopened={reopened}
        onSelect={(id) => {
          active.set(id);
          log.set(t("showcase.p1.terminal_tabs.log.select", { id }));
        }}
        onClose={(id) => {
          const tab = tabs().find((entry) => entry.id === id);
          tabs.set(tabs().filter((entry) => entry.id !== id));
          if (active() === id) {
            active.set(tabs()[0]?.id ?? null);
          }
          log.set(
            t("showcase.p1.terminal_tabs.log.close", {
              id,
              suffix: tab?.running
                ? t("showcase.p1.terminal_tabs.log.close_confirmed_suffix")
                : "",
            }),
          );
        }}
        onNewTab={() => {
          const id = `t${seq++}`;
          tabs.set([
            ...tabs(),
            { id, title: "zsh", cwdLabel: "dot-code/", running: true },
          ]);
          active.set(id);
          log.set(t("showcase.p1.terminal_tabs.log.new", { id }));
        }}
        onReopen={() => log.set(t("showcase.p1.terminal_tabs.log.reopen"))}
      />
      <Text class="font-mono text-[11px] text-muted-foreground">
        {t("showcase.p1.terminal_tabs.footnote")}
      </Text>
      <Log>{log()}</Log>
    </View>
  );
}

function IntegrationListDemo() {
  const initial: IntegrationItem[] = [
    {
      id: "github",
      name: "github",
      kind: "mcp",
      enabled: true,
      status: "enabled",
      toolCount: 14,
      tools: ["search_repos", "read_file", "create_issue", "list_prs"],
    },
    {
      id: "linear",
      name: "linear",
      kind: "mcp",
      enabled: false,
      status: "pending_auth",
      toolCount: 8,
      authLabel: "去认证",
      tools: ["list_issues", "create_issue"],
    },
    {
      id: "notion",
      name: "notion",
      kind: "mcp",
      enabled: false,
      status: "error",
      toolCount: 0,
      error: "连接失败：未找到 notion 命令 · token={{SECRET_ae77c0aa}}",
    },
    {
      id: "frontend-design",
      name: "frontend-design",
      kind: "skill",
      enabled: true,
      status: "enabled",
      toolCount: 6,
      source: "本地文件",
      tools: ["design-review", "contrast-audit"],
    },
  ];
  const items = signal<IntegrationItem[]>(initial);
  const log = signal(t("showcase.p1.integrations.log.initial"));
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label={t("showcase.p1.common.reset")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p1.integrations.accessibility.reset")}
          onPress={() => {
            items.set(initial);
            log.set(t("showcase.p1.integrations.log.reset"));
          }}
        />
        <Button
          label={t("showcase.p1.integrations.button.clear_empty")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.integrations.accessibility.clear")}
          onPress={() => {
            items.set([]);
            log.set(t("showcase.p1.integrations.log.empty"));
          }}
        />
        <Badge
          label={t("showcase.p1.integrations.badge.skill_mcp")}
          variant="outline"
        />
      </Bar>
      <IntegrationList
        items={items}
        canAdd={true}
        onToggle={(id, enabled) => {
          if (id === "frontend-design") {
            log.set(t("showcase.p1.integrations.log.toggle_failed"));
            return t("showcase.p1.integrations.error.write_failed", { detail: "permission denied (api_key=sk-live-{{SECRET_c60d4a4b}})" });
          }
          items.set(
            items().map((item) =>
              item.id === id
                ? {
                    ...item,
                    enabled,
                    status: enabled
                      ? ("enabled" as const)
                      : ("disabled" as const),
                  }
                : item,
            ),
          );
          log.set(t("showcase.p1.integrations.log.toggle", { id, enabled: enabled ? "true" : "false" }));
          return null;
        }}
        onConnect={(id) =>
          log.set(t("showcase.p1.integrations.log.connect", { id }))
        }
        onRetry={(id) => {
          items.set(
            items().map((item) =>
              item.id === id
                ? {
                    ...item,
                    error: null,
                    status: "enabled",
                    enabled: true,
                    toolCount: 3,
                    tools: ["search", "read_page"],
                  }
                : item,
            ),
          );
          log.set(t("showcase.p1.integrations.log.retry", { id }));
        }}
        onAdd={() => log.set(t("showcase.p1.integrations.log.add"))}
      />
      <Text class="font-mono text-[11px] text-muted-foreground">
        {t("showcase.p1.integrations.footnote")}
      </Text>
      <Log>{log()}</Log>
    </View>
  );
}

function SettingsWindowDemo() {
  const open = signal(false);
  const page = signal<SettingsPage>("general");
  const schemeChoice = signal<SettingsColorScheme>("light");
  const failNext = signal(false);
  const log = signal(t("showcase.p1.settings.log.initial"));
  const profiles: SettingsProfileView[] = [
    {
      name: "openai",
      label: "OpenAI",
      provider: "openai",
      apiBase: "https://api.openai.com/v1",
      model: "gpt-6.2-sol",
      defaultModel: "gpt-6.2-sol",
      credential: "DOT_CODE_OPENAI_API_KEY",
      credentialReady: true,
      oauth: false,
      default: true,
    },
    {
      name: "chatgpt",
      label: "ChatGPT",
      provider: "oauth",
      apiBase: "https://chatgpt.com/backend-api",
      model: "gpt-6.2-sol",
      defaultModel: "gpt-6.2-sol",
      credential: "OAuth",
      credentialReady: true,
      oauth: true,
      oauthAccount: "dev@example.com",
      default: false,
    },
    {
      name: "local",
      label: "Local",
      provider: "openai-compatible",
      apiBase: "http://127.0.0.1:11434/v1",
      model: "qwen3-coder",
      defaultModel: "qwen3-coder",
      credential: "本地无需密钥",
      credentialReady: true,
      oauth: false,
      default: false,
    },
  ];
  const modelSets: Record<string, SettingsSnapshot["models"]["models"]> = {
    openai: [
      {
        id: "gpt-6.2-sol",
        label: "gpt-6.2-sol",
        description: "128k context · 默认",
        meta: "当前",
      },
      {
        id: "gpt-6.1-mini",
        label: "gpt-6.1-mini",
        description: "更快，适合小任务",
      },
    ],
    chatgpt: [
      {
        id: "gpt-6.2-sol",
        label: "gpt-6.2-sol",
        description: "ChatGPT OAuth",
        meta: "当前",
      },
      {
        id: "gpt-6.2-pro",
        label: "gpt-6.2-pro",
        description: "更长推理",
        badge: "pro",
      },
    ],
    local: [
      {
        id: "qwen3-coder",
        label: "qwen3-coder",
        description: "本地 32k",
        meta: "当前",
      },
      {
        id: "llama-4",
        label: "llama-4",
        description: "本地 64k",
      },
    ],
  };
  const base = signal<SettingsSnapshot>({
    projectName: "dot-code",
    projectPath: "/home/nevermore/orca/workspaces/dot-code/p1-project",
    branch: "Yuze0101/p1-project",
    sessionTitle: "完善 P1 组件与设置窗",
    sessionId: "7c2a91",
    activeSession: true,
    connection: "openai",
    model: "gpt-6.2-sol",
    reasoningEffort: "medium",
    defaultConnection: "openai",
    defaultModel: "gpt-6.2-sol",
    profiles,
    models: {
      connection: "openai",
      loading: false,
      models: modelSets.openai,
      error: null,
    },
    oauthPending: false,
    oauthAccount: "dev@example.com",
    contextUsed: 32400,
    contextWindow: 128000,
    contextDetails: {
      estimatedTokens: 31800,
      breakdown: {
        systemTokens: 2400,
        toolSchemaTokens: 1600,
        toolResultTokens: 12400,
        messageTokens: 15400,
      },
      freeTokens: 95600,
      cacheReadTokens: 23328,
      compactionThresholdTokens: 102400,
      manualCompactionAvailable: false,
    },
    cacheHitPercent: 72,
    costUsd: 0.41,
    approvalPolicy: "allow_all",
    allSessions: false,
    archivedView: false,
    archived: false,
    archivedAt: null,
    totalSessions: 12,
    themeId: "ascii-light",
    colorScheme: "light",
    integrations: [],
  });
  const settingsSnapshot = () => {
    const current = base();
    const choice = schemeChoice();
    const resolved = colorScheme() === "dark" ? "dark" : "light";
    const scheme: SettingsColorScheme =
      choice === "system" ? "system" : resolved;
    const themeBase =
      Theme.currentThemeId() === "monochrome"
        ? "monochrome"
        : Theme.currentThemeId() === "amber"
          ? "amber"
          : "ascii";
    return {
      ...current,
      colorScheme: scheme,
      themeId: choice === "system" ? "auto" : `${themeBase}-${resolved}`,
    };
  };
  const shortcuts: SettingsShortcut[] = [
    {
      id: "new_chat",
      label: "新建对话",
      keys: "Ctrl+N",
      description: "在当前项目新建会话",
      group: "会话",
    },
    {
      id: "search",
      label: "搜索会话",
      keys: "Ctrl+F / /",
      description: "聚焦左侧会话搜索",
      group: "导航",
    },
    {
      id: "switch_project",
      label: "切换项目",
      keys: "Ctrl+1–9",
      description: "按项目顺序切换",
      group: "导航",
    },
    {
      id: "commands",
      label: "命令面板",
      keys: "Ctrl+K",
      description: "搜索并执行命令，包括「设置」",
      group: "全局",
    },
    {
      id: "settings",
      label: "打开设置",
      keys: "Ctrl+,",
      description: "打开全局设置窗口",
      group: "全局",
    },
    {
      id: "session_info",
      label: "会话信息",
      keys: "Ctrl+I",
      description: "打开当前会话信息",
      group: "全局",
    },
    {
      id: "escape",
      label: "取消 / 返回",
      keys: "Esc",
      description: "关闭弹层、取消运行或回到输入框",
      group: "全局",
    },
    {
      id: "send",
      label: "发送消息",
      keys: "Enter",
      description: "发送当前输入",
      group: "编辑",
    },
    {
      id: "newline",
      label: "换行",
      keys: "Shift+Enter",
      description: "在输入框中插入换行",
      group: "编辑",
    },
  ];
  const about: SettingsAbout = {
    name: "Dot Code",
    version: "1.0.0",
    build: "1",
    glyphVersion: "0.4.0",
    runtime: "nsh 0.10.1",
    license: null,
  };
  const fail = (id: string) => {
    if (!failNext()) {
      return false;
    }
    failNext.set(false);
    log.set(t("showcase.p1.settings.log.save_failed", { id }));
    return true;
  };
  const openAt = (next: SettingsPage) => {
    page.set(next);
    open.set(true);
    log.set(t("showcase.p1.settings.log.open", { page: next }));
  };
  return (
    <View class="flex w-full min-w-0 flex-col gap-3">
      <Bar>
        <Button
          label={t("showcase.p1.settings.button.open")}
          variant="default"
          size="sm"
          icon="settings-2"
          accessibilityLabel={t("showcase.p1.settings.accessibility.open")}
          onPress={() => openAt("general")}
        />
        {(
          [
            ["general", t("showcase.p1.settings.page.general")],
            ["appearance", t("showcase.p1.settings.page.appearance")],
            ["models", t("showcase.p1.settings.page.models")],
            ["context", t("showcase.p1.settings.page.context")],
            ["shortcuts", t("showcase.p1.settings.page.shortcuts")],
            ["tools", t("showcase.p1.settings.page.tools")],
            ["data", t("showcase.p1.settings.page.data")],
            ["about", t("showcase.p1.settings.page.about")],
          ] as [SettingsPage, string][]
        ).map(([id, label]) => (
          <Button
            label={label}
            variant="outline"
            size="xs"
            accessibilityLabel={t("showcase.p1.settings.accessibility.open_page", {
              page: label,
            })}
            onPress={() => openAt(id)}
          />
        ))}
        <Button
          label={
            failNext()
              ? t("showcase.p1.settings.button.fail_next")
              : t("showcase.p1.common.simulate_save_failure")
          }
          variant="ghost"
          size="xs"
          accessibilityLabel={t("showcase.p1.settings.accessibility.simulate_save_failure")}
          onPress={() => {
            failNext.set(!failNext());
            log.set(
              failNext()
                ? t("showcase.p1.settings.log.arm_fail")
                : t("showcase.p1.settings.log.disarm_fail"),
            );
          }}
        />
      </Bar>
      <Grid>
        <Case
          label={t("showcase.p1.settings.case.assembly.label")}
          note={t("showcase.p1.settings.case.assembly.note")}
        >
          <View class="flex w-full min-w-0 flex-col gap-1">
            <Text class="font-mono text-[11px] text-foreground">
              {t("showcase.p1.settings.case.assembly.library_parts")}
            </Text>
            <Text class="font-mono text-[11px] text-muted-foreground">
              {t("showcase.p1.settings.case.assembly.real_data_callbacks")}
            </Text>
            <Text class="font-mono text-[11px] text-muted-foreground">
              {t("showcase.p1.settings.case.assembly.unavailable")}
            </Text>
          </View>
        </Case>
        <Case
          label={t("showcase.p1.settings.case.interaction.label")}
          note={t("showcase.p1.settings.case.interaction.note")}
        >
          <Log>{log()}</Log>
          <Text class="font-mono text-[11px] text-muted-foreground">
            {t("showcase.p1.settings.case.interaction.footnote")}
          </Text>
        </Case>
      </Grid>
      <SettingsWindow
        open={open}
        page={page}
        snapshot={settingsSnapshot}
        shortcuts={() => shortcuts}
        about={() => about}
        onOpenChange={(next) => {
          open.set(next);
          log.set(
            next
              ? t("showcase.p1.settings.log.opened")
              : t("showcase.p1.settings.log.closed_esc"),
          );
        }}
        onPageChange={(next) => {
          page.set(next);
          log.set(t("showcase.p1.settings.log.page", { page: next }));
        }}
        onThemeSelect={(id) => {
          if (fail("appearance.theme")) {
            return {
              ok: false,
              error: t("showcase.p1.settings.error.theme_save_failed"),
            };
          }
          if (id === "auto") {
            setColorScheme("system");
            schemeChoice.set("system");
          } else if (id === "ascii-light" || id === "ascii-dark") {
            Theme.selectTheme("ascii");
            setColorScheme(id.endsWith("dark") ? "dark" : "light");
            schemeChoice.set(id.endsWith("dark") ? "dark" : "light");
          } else if (
            id === "monochrome-light" ||
            id === "monochrome-dark"
          ) {
            Theme.selectTheme("monochrome");
            setColorScheme(id.endsWith("dark") ? "dark" : "light");
            schemeChoice.set(id.endsWith("dark") ? "dark" : "light");
          } else if (id === "amber-light" || id === "amber-dark") {
            Theme.selectTheme("amber");
            setColorScheme(id.endsWith("dark") ? "dark" : "light");
            schemeChoice.set(id.endsWith("dark") ? "dark" : "light");
          }
          log.set(t("showcase.p1.settings.log.theme", { id }));
          return { ok: true };
        }}
        onColorSchemeChange={(next) => {
          if (fail("appearance.scheme")) {
            return {
              ok: false,
              error: t("showcase.p1.settings.error.scheme_save_failed"),
            };
          }
          setColorScheme(next);
          schemeChoice.set(next);
          log.set(t("showcase.p1.settings.log.scheme", { scheme: next }));
          return { ok: true };
        }}
        onApprovalPolicyChange={(policy) => {
          if (fail("tools.approval_policy")) {
            return {
              ok: false,
              error: t("showcase.p1.settings.error.approval_policy_save_failed"),
            };
          }
          base.set({ ...base(), approvalPolicy: policy });
          log.set(t("showcase.p1.settings.log.approval", { policy }));
          return { ok: true };
        }}
        onSelectConnection={(connection) => {
          const models = modelSets[connection] ?? [];
          base.set({
            ...base(),
            models: { connection, loading: false, models, error: null },
          });
          log.set(t("showcase.p1.settings.log.connection", { connection }));
        }}
        onModelSelect={(connection, model) => {
          if (fail("models.model")) {
            return {
              ok: false,
              error: t("showcase.p1.settings.error.model_save_failed"),
            };
          }
          const models = (modelSets[connection] ?? []).map((entry) => ({
            ...entry,
            meta: entry.id === model ? "当前" : null,
          }));
          base.set({
            ...base(),
            connection,
            model,
            models: { connection, loading: false, models, error: null },
          });
          log.set(t("showcase.p1.settings.log.model", { connection, model }));
          return { ok: true };
        }}
        onDefaultModel={(connection, model) => {
          if (fail("models.default_model")) {
            return {
              ok: false,
              error: t("showcase.p1.settings.error.default_model_save_failed"),
            };
          }
          base.set({
            ...base(),
            defaultModel: model,
            profiles: base().profiles.map((entry) =>
              entry.name === connection ? { ...entry, defaultModel: model } : entry,
            ),
          });
          log.set(t("showcase.p1.settings.log.default_model", { connection, model }));
          return { ok: true };
        }}
        onDefaultConnection={(connection) => {
          if (fail("models.profile")) {
            return {
              ok: false,
              error: t("showcase.p1.settings.error.default_connection_save_failed"),
            };
          }
          base.set({
            ...base(),
            defaultConnection: connection,
            profiles: base().profiles.map((entry) => ({
              ...entry,
              default: entry.name === connection,
            })),
          });
          log.set(t("showcase.p1.settings.log.default_connection", { connection }));
          return { ok: true };
        }}
        onSaveApiKey={(connection, key) => {
          if (fail("models.api_key")) {
            return {
              ok: false,
              error: t("showcase.p1.settings.error.credential_save_failed"),
            };
          }
          base.set({
            ...base(),
            profiles: base().profiles.map((entry) =>
              entry.name === connection
                ? { ...entry, credentialReady: key.length > 0 }
                : entry,
            ),
          });
          log.set(t("showcase.p1.settings.log.api_key", { connection }));
          return { ok: true };
        }}
        onOAuthSignIn={() => {
          base.set({ ...base(), oauthAccount: "dev@example.com" });
          log.set(t("showcase.p1.settings.log.oauth"));
          return { ok: true };
        }}
        onSignOut={(connection) => {
          base.set({
            ...base(),
            oauthAccount: null,
            profiles: base().profiles.map((entry) =>
              entry.name === connection
                ? { ...entry, oauthAccount: null, credentialReady: false }
                : entry,
            ),
          });
          log.set(t("showcase.p1.settings.log.sign_out", { connection }));
          return { ok: true };
        }}
        onAllSessionsChange={(enabled) => {
          base.set({ ...base(), allSessions: enabled });
          log.set(t("showcase.p1.settings.log.all_sessions", { enabled: enabled ? "true" : "false" }));
          return { ok: true };
        }}
        onArchivedViewChange={(enabled) => {
          base.set({ ...base(), archivedView: enabled });
          log.set(t("showcase.p1.settings.log.archived_view", { enabled: enabled ? "true" : "false" }));
          return { ok: true };
        }}
        onArchiveSession={() => {
          base.set({
            ...base(),
            archived: true,
            archivedAt: "2026-12-20 13:05",
          });
          log.set(t("showcase.p1.settings.log.archive"));
          return { ok: true };
        }}
        onRestoreSession={() => {
          base.set({ ...base(), archived: false, archivedAt: null });
          log.set(t("showcase.p1.settings.log.restore"));
          return { ok: true };
        }}
        onNewChat={() => log.set(t("showcase.p1.settings.log.new_chat"))}
        onOpenProject={() => log.set(t("showcase.p1.settings.log.open_project"))}
        onOpenConnections={() =>
          log.set(t("showcase.p1.settings.log.open_connections"))
        }
        onCopy={(text) => {
          log.set(t("showcase.p1.settings.log.copy", { text }));
          return { ok: true };
        }}
      />
    </View>
  );
}

export function ShowcaseP1() {
  return (
    <View
      testID="showcase-p1"
      class="flex w-full min-w-0 flex-col gap-6"
    >
      <View class="flex w-full min-w-0 flex-col gap-2 border-t border-border bg-card p-3 pt-4">
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
          <Text class="font-mono text-[13px] font-bold text-foreground">
            {t("showcase.p1.header.title")}
          </Text>
          <Badge label={t("showcase.p1.header.glyph_badge")} variant="accent" />
          <Badge label={t("showcase.p1.header.badge_themes")} variant="outline" />
        </View>
        <Text class="font-mono text-[13px] leading-relaxed text-foreground">
          {t("showcase.p1.header.intro")}
        </Text>
        <Text class="font-mono text-[11px] leading-relaxed text-muted-foreground">
          {t("showcase.p1.header.note")}
        </Text>
      </View>

      <Section
        id="home-start"
        title={t("showcase.p1.section.home_start.title")}
        note={t("showcase.p1.section.home_start.note")}
      >
        <HomeStartDemo />
      </Section>
      <Section
        id="side-question-sheet"
        title={t("showcase.p1.section.side_question_sheet.title")}
        note={t("showcase.p1.section.side_question_sheet.note")}
      >
        <SideQuestionSheetDemo />
      </Section>
      <Section
        id="approval-queue"
        title={t("showcase.p1.section.approval_queue.title")}
        note={t("showcase.p1.section.approval_queue.note")}
      >
        <ApprovalQueueDemo />
      </Section>
      <Section
        id="permission-rule"
        title={t("showcase.p1.section.permission_rule.title")}
        note={t("showcase.p1.section.permission_rule.note")}
      >
        <PermissionRuleRowDemo />
      </Section>
      <Section
        id="auto-approve"
        title={t("showcase.p1.section.auto_approve.title")}
        note={t("showcase.p1.section.auto_approve.note")}
      >
        <AutoApproveRowDemo />
      </Section>
      <Section
        id="compaction-divider"
        title={t("showcase.p1.section.compaction_divider.title")}
        note={t("showcase.p1.section.compaction_divider.note")}
      >
        <CompactionDividerDemo />
      </Section>
      <Section
        id="subagent-bar"
        title={t("showcase.p1.section.subagent_bar.title")}
        note={t("showcase.p1.section.subagent_bar.note")}
      >
        <SubagentBarDemo />
      </Section>
      <Section
        id="subagent-chip"
        title={t("showcase.p1.section.subagent_chip.title")}
        note={t("showcase.p1.section.subagent_chip.note")}
      >
        <SubagentChipDemo />
      </Section>
      <Section
        id="job-row"
        title={t("showcase.p1.section.job_row.title")}
        note={t("showcase.p1.section.job_row.note")}
      >
        <JobRowDemo />
      </Section>
      <Section
        id="usage-limit-banner"
        title={t("showcase.p1.section.usage_limit_banner.title")}
        note={t("showcase.p1.section.usage_limit_banner.note")}
      >
        <UsageLimitBannerDemo />
      </Section>
      <Section
        id="session-recap-card"
        title={t("showcase.p1.section.session_recap_card.title")}
        note={t("showcase.p1.section.session_recap_card.note")}
      >
        <SessionRecapCardDemo />
      </Section>
      <Section
        id="turn-stats-row"
        title={t("showcase.p1.section.turn_stats_row.title")}
        note={t("showcase.p1.section.turn_stats_row.note")}
      >
        <TurnStatsRowDemo />
      </Section>
      <Section
        id="checkpoint-timeline"
        title={t("showcase.p1.section.checkpoint_timeline.title")}
        note={t("showcase.p1.section.checkpoint_timeline.note")}
      >
        <CheckpointTimelineDemo />
      </Section>
      <Section
        id="rewind-button"
        title={t("showcase.p1.section.rewind_button.title")}
        note={t("showcase.p1.section.rewind_button.note")}
      >
        <RewindButtonDemo />
      </Section>
      <Section
        id="session-info-panel"
        title={t("showcase.p1.section.session_info_panel.title")}
        note={t("showcase.p1.section.session_info_panel.note")}
      >
        <SessionInfoPanelDemo />
      </Section>
      <Section
        id="branch-selector"
        title={t("showcase.p1.section.branch_selector.title")}
        note={t("showcase.p1.section.branch_selector.note")}
      >
        <BranchSelectorDemo />
      </Section>
      <Section
        id="file-preview-pane"
        title={t("showcase.p1.section.file_preview_pane.title")}
        note={t("showcase.p1.section.file_preview_pane.note")}
      >
        <FilePreviewPaneDemo />
      </Section>
      <Section
        id="turn-done-toast"
        title={t("showcase.p1.section.turn_done_toast.title")}
        note={t("showcase.p1.section.turn_done_toast.note")}
      >
        <TurnDoneToastDemo />
      </Section>
      <Section
        id="provider-notice"
        title={t("showcase.p1.section.provider_notice.title")}
        note={t("showcase.p1.section.provider_notice.note")}
      >
        <ProviderNoticeDemo />
      </Section>
      <Section
        id="terminal-tabs"
        title={t("showcase.p1.section.terminal_tabs.title")}
        note={t("showcase.p1.section.terminal_tabs.note")}
      >
        <TerminalTabsDemo />
      </Section>
      <Section
        id="integration-list"
        title={t("showcase.p1.section.integration_list.title")}
        note={t("showcase.p1.section.integration_list.note")}
      >
        <IntegrationListDemo />
      </Section>
      <Section
        id="settings-window"
        title={t("showcase.p1.section.settings_window.title")}
        note={t("showcase.p1.section.settings_window.note")}
      >
        <SettingsWindowDemo />
      </Section>
    </View>
  );
}

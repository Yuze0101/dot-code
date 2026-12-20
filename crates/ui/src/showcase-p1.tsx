import type { JSX } from "nsh";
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
    <View class="flex min-w-0 flex-1 flex-col gap-2 bg-card p-3">
      <View class="flex w-full min-w-0 flex-row flex-wrap items-baseline gap-2">
        <Text class="font-mono text-[11px] font-bold text-foreground">
          {props.label}
        </Text>
        <Text class="min-w-0 flex-1 font-mono text-[11px] text-muted-foreground">
          {props.note ?? ""}
        </Text>
      </View>
      <View class="flex w-full min-w-0 flex-col gap-2">{props.children}</View>
    </View>
  );
}

function Grid(props: { children?: JSX.Element }) {
  return (
    <View class="flex w-full min-w-0 flex-col gap-3 md:flex-row">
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
  const log = signal("HOME / idle");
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
        label="已选项目 / 示例填入"
        note="示例只填入输入框不自动发送；过时示例隐藏"
      >
        <HomeStart
          project={project}
          projects={() => projects}
          samples={() => samples}
          activeSample={sample}
          onSampleFill={(entry) => {
            sample.set(entry.id);
            log.set(`FILLED / ${entry.label} · 未发送`);
          }}
          onNewChat={() => log.set("NEW CHAT / dot-code · main")}
          onSelectProject={(entry) => {
            project.set(entry);
            log.set(`PROJECT / ${entry.name} · ${entry.branch ?? "no branch"}`);
          }}
        />
        <Log>{log()}</Log>
      </Case>
      <Case label="无项目" note="只给打开文件夹；无项目时不能开始对话">
        <HomeStart
          project={null}
          samples={() => samples}
          onOpenFolder={() => log.set("OPEN FOLDER / requested")}
        />
      </Case>
      <Case label="首次无会话 / 未信任" note="项目已选但尚未授予信任">
        <HomeStart
          project={{
            cwd: "/work/notes",
            name: "notes",
            branch: "release",
            trusted: false,
          }}
          samples={() => [samples[1]]}
          onSampleFill={(entry) => log.set(`FILLED / ${entry.label}`)}
          onNewChat={() => log.set("NEW CHAT / notes")}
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
  const log = signal("SIDE QUESTION / 主轮次继续运行 · 写入历史 0 条");
  const openWith = (next: SideQuestionState) => {
    state.set(next);
    error.set(
      next === "failed" ? "上下文读取超时（未写入会话历史）" : null,
    );
    open.set(true);
    log.set(`OPEN / ${next} · 主线程继续`);
  };
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label="打开：进行中"
          variant="outline"
          size="xs"
          accessibilityLabel="打开进行中的侧问弹层"
          onPress={() => openWith("asking")}
        />
        <Button
          label="打开：有答案"
          variant="outline"
          size="xs"
          accessibilityLabel="打开有答案的侧问弹层"
          onPress={() => openWith("answered")}
        />
        <Button
          label="打开：失败"
          variant="outline"
          size="xs"
          accessibilityLabel="打开失败的侧问弹层"
          onPress={() => openWith("failed")}
        />
        <Badge label="数据面：0 条写入会话历史" variant="outline" />
        <Badge label="Esc 不打断主轮次" variant="outline" />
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
          log.set(next ? "OPEN / 侧问弹层打开" : "CLOSED / Esc · 主轮次未被中断");
        }}
        onAsk={(text) => {
          question.set(text);
          state.set("answered");
          log.set(`ASKED / ${text} · 未写入历史`);
        }}
        onRetry={() => {
          state.set("asking");
          error.set(null);
          log.set("RETRY / 重新读取上下文");
        }}
        onCopy={(text) => log.set(`COPY / ${text.length} 字 · [OK]`)}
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
  const log = signal("APPROVAL QUEUE / 1 of 2");
  const reset = () => {
    approvals.set([
      approvalView("q1", "运行 cargo test --workspace", "command"),
      approvalView("q2", "写 tests/test_word_count.py", "file_write"),
    ]);
    log.set("RESET / 2 条待审批");
  };
  return (
    <View class="flex w-full min-w-0 flex-col gap-3">
      <Bar>
        <Button
          label="重置双条"
          variant="outline"
          size="xs"
          accessibilityLabel="重置双条审批队列"
          onPress={reset}
        />
        <Button
          label="单条"
          variant="ghost"
          size="xs"
          accessibilityLabel="只留一条审批"
          onPress={() => {
            approvals.set([
              approvalView("s1", "写 tests/test_word_count.py", "file_write"),
            ]);
            log.set("SINGLE / 直接渲染 ApprovalCard");
          }}
        />
        <Button
          label="含过期"
          variant="ghost"
          size="xs"
          accessibilityLabel="加入过期审批"
          onPress={() => {
            approvals.set([
              approvalView("q1", "运行 cargo test --workspace", "command"),
              approvalView("e1", "读取项目外文件", "external_read", true),
            ]);
            log.set("EXPIRED / 第二条已过期 · 已拒绝");
          }}
        />
        <Button
          label="清空"
          variant="ghost"
          size="xs"
          accessibilityLabel="清空审批队列"
          onPress={() => approvals.set([])}
        />
      </Bar>
      <Grid>
        <Case
          label="多条堆叠 + 自动推进"
          note="1–9 只作用于当前条；全部处理完收成一行记录"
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
                `DECIDED / ${decision.requestId} = ${decision.outcome} · 自动推进`,
              );
            }}
          />
          <Log>{log()}</Log>
        </Case>
        <Case
          label="全部处理完"
          note="收起成转录中的一行记录"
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
  const log = signal("RULES / 3 条 · 最后命中生效");
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label="重置"
          variant="outline"
          size="xs"
          accessibilityLabel="重置权限规则"
          onPress={() => {
            rules.set(initial);
            listError.set(null);
            log.set("RESET / 3 条规则");
          }}
        />
        <Button
          label="添加"
          variant="ghost"
          size="xs"
          icon="plus"
          accessibilityLabel="添加权限规则"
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
            log.set(`ADD / ${next}`);
          }}
        />
        <Button
          label="模拟保存失败"
          variant="ghost"
          size="xs"
          accessibilityLabel="模拟规则保存失败"
          onPress={() => {
            listError.set("保存失败：配置写入被拒绝，已回滚");
            log.set("SAVE FAILED / 已回滚");
          }}
        />
        <Button
          label="模拟非法规则"
          variant="ghost"
          size="xs"
          accessibilityLabel="模拟非法规则"
          onPress={() => {
            rules.set([
              ...rules(),
              {
                id: `bad-${rules().length}`,
                action: "shell",
                pattern: "",
                effect: "deny",
                invalidReason: "规则文本不能为空",
              },
            ]);
            log.set("INVALID / 空规则文本");
          }}
        />
        <Button
          label="空规则"
          variant="ghost"
          size="xs"
          accessibilityLabel="显示空规则状态"
          onPress={() => {
            rules.set([]);
            log.set("EMPTY / 默认策略说明");
          }}
        />
      </Bar>
      <PermissionRuleList
        rules={rules}
        defaultPolicy="ask"
        error={listError}
        onChange={(next) => {
          rules.set(next);
          log.set(`CHANGED / ${next.length} 条 · 最后命中生效`);
        }}
        onSaveRules={(next) => {
          const invalid = next.find(
            (rule) => rule.pattern.trim().length === 0 && rule.invalidReason,
          );
          if (invalid) {
            return invalid.invalidReason ?? "规则非法";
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
        :: 拖拽行时源行变虚并跟随预览；落到目标行上/下半区显示 2px 橙线，松手立即改顺序与冲突提示。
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
  const log = signal("AUTO APPROVE / 默认全部先问");
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label="模拟保存失败"
          variant="ghost"
          size="xs"
          accessibilityLabel="模拟自动批准保存失败"
          onPress={() => {
            items.set(
              items().map((item) =>
                item.id === "write"
                  ? { ...item, saving: false, error: "写入配置失败" }
                  : item,
              ),
            );
            log.set("ROLLBACK / write 保持关闭 · [ERR] 写入配置失败");
          }}
        />
        <Button
          label="重置"
          variant="outline"
          size="xs"
          accessibilityLabel="重置自动批准"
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
            log.set("RESET / 仅保留读取文件");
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
          log.set(`TOGGLE / ${id} = ${enabled} · 即时保存`);
        }}
        onRejectDangerous={(id, reason) => {
          log.set(`REJECTED / ${id} · ${reason}`);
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
        <Case label="压缩中" note="ShimmerLabel · 不伪造手动压缩按钮">
          <CompactionDivider
            beforeTokens={112000}
            afterTokens={null}
            state="compacting"
            trigger="auto"
            manualCompactionAvailable={false}
          />
        </Case>
        <Case label="完成 / 折叠摘要" note="自动与手动同形；manual_compaction_available=false">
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
        <Case label="展开摘要" note="摘要仅显示，不修改上下文">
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
        <Case label="摘要已删" note="本机移除，不改上下文数据">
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
  const log = signal("SUBAGENT / main · scroll 420");
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label="重置"
          variant="outline"
          size="xs"
          accessibilityLabel="重置子代理条"
          onPress={() => {
            active.set("main");
            log.set("RESET / main · scroll 420");
          }}
        />
        <Button
          label="停止 review"
          variant="ghost"
          size="xs"
          accessibilityLabel="将 review 置为被停止"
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
          label="完成 review"
          variant="ghost"
          size="xs"
          accessibilityLabel="将 review 置为完成"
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
          label="无子代理"
          variant="ghost"
          size="xs"
          accessibilityLabel="隐藏子代理条"
          onPress={() => {
            tabs.set([
              { id: "main", label: "主会话", kind: "main", status: "completed" },
            ]);
            active.set("main");
            log.set("HIDDEN / 无子代理时整条不出现");
          }}
        />
      </Bar>
      <SubagentBar
        tabs={tabs}
        activeId={active}
        onSelect={(id) => {
          active.set(id);
          log.set(`SELECT / ${id} · 保留 scroll ${scrolls()[id] ?? 0}`);
        }}
        onBack={() => {
          active.set("main");
          log.set(`BACK / main · 保留 scroll ${scrolls().main}`);
        }}
      />
      <Log>{log()}</Log>
      <Text class="font-mono text-[11px] text-muted-foreground">
        :: 每个子代理的工具与滚动位置独立；主转录不被混入。
      </Text>
    </View>
  );
}

function SubagentChipDemo() {
  const log = signal("CHIP / idle");
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <SubagentChip
          name="review"
          status="running"
          onOpen={() => log.set("OPEN / review · SubagentBar 同步高亮")}
        />
        <SubagentChip
          name="review"
          status="completed"
          onOpen={() => log.set("OPEN / review · completed")}
        />
        <SubagentChip
          name="tests"
          status="failed"
          reason="fixture missing"
          onOpen={() => log.set("OPEN / tests · failed")}
        />
        <SubagentChip
          name="lint"
          status="stopped"
          onOpen={() => log.set("OPEN / lint · stopped")}
        />
        <SubagentChip name="review" status="completed" collapsed />
        <SubagentChip name="review" status="completed" readonly />
      </Bar>
      <Log>{log()}</Log>
      <Text class="font-mono text-[11px] text-muted-foreground">
        :: 状态同时由符号与词表达（● running / [OK] done / [!] failed / stopped），不依赖颜色。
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
  const log = signal("JOB / running");
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label="运行中"
          variant="outline"
          size="xs"
          accessibilityLabel="运行中任务"
          onPress={() => {
            job.set(jobView("demo", "running"));
            log.set("JOB / running");
          }}
        />
        <Button
          label="移入后台"
          variant="ghost"
          size="xs"
          accessibilityLabel="移入后台任务"
          onPress={() => {
            job.set(jobView("demo", "backgrounded"));
            log.set("JOB / backgrounded");
          }}
        />
        <Button
          label="完成 exit 0"
          variant="ghost"
          size="xs"
          accessibilityLabel="完成 exit 0"
          onPress={() => {
            job.set(jobView("demo", "completed", { duration: "4m 02s" }));
            log.set("JOB / completed exit 0");
          }}
        />
        <Button
          label="失败 exit 101"
          variant="ghost"
          size="xs"
          accessibilityLabel="失败 exit 101"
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
            log.set("JOB / failed exit 101 · 最后 5 行");
          }}
        />
        <Button
          label="超时"
          variant="ghost"
          size="xs"
          accessibilityLabel="超时任务"
          onPress={() => {
            job.set(jobView("demo", "timed_out"));
            log.set("JOB / timed out");
          }}
        />
      </Bar>
      <JobRow
        job={job}
        onBackground={() => {
          job.set(jobView("demo", "backgrounded"));
          log.set("BACKGROUND / 已后台化 · [BG]");
        }}
        onKill={() => {
          job.set(jobView("demo", "cancelled", { duration: "2m 31s" }));
          log.set("KILL / 二次确认后终止 · 输出已丢弃");
        }}
        onViewOutput={() =>
          log.set(`OUTPUT / ${job().outputPath ?? "本地输出视图"} · 不写入模型上下文`)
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
  const log = signal("LIMIT / exhausted · 14:20 重置");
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
    log.set("LIMIT / exhausted");
  };
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label="将尽"
          variant="outline"
          size="xs"
          accessibilityLabel="额度将尽"
          onPress={() => {
            limit.set({
              state: "near",
              resetAt: "14:20",
              remainingLabel: "还剩 51m",
              autoResumeSupported: true,
              canSwitchModel: true,
              modelLabel: "gpt-6.2-sol",
            });
            log.set("LIMIT / near");
          }}
        />
        <Button
          label="已用完"
          variant="outline"
          size="xs"
          accessibilityLabel="额度已用完"
          onPress={reset}
        />
        <Button
          label="不支持自动续跑"
          variant="ghost"
          size="xs"
          accessibilityLabel="不支持自动续跑的额度状态"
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
            log.set("LIMIT / exhausted · 不给「等它重置」按钮");
          }}
        />
        <Button
          label="可用（隐藏）"
          variant="ghost"
          size="xs"
          accessibilityLabel="额度可用时隐藏"
          onPress={() => {
            limit.set({ state: "available" });
            log.set("LIMIT / available · 横幅高度 0");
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
          log.set("WAIT / 等待重置 · 02:13");
        }}
        onCancelWait={() => {
          reset();
          log.set("CANCEL WAIT / 取消等待");
        }}
        onSwitchModel={() => log.set("SWITCH MODEL / 打开 ModelEffortPicker")}
      />
      <Grid>
        <Case label="等待重置" note="倒计时 + 方块进度 + 取消">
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
            onCancelWait={() => log.set("CANCEL WAIT / 来自静态矩阵")}
          />
        </Case>
        <Case label="到点续跑" note="自动续跑写入会话">
          <UsageLimitBanner
            limit={{
              state: "resumed",
              message: "14:20 已到重置时间，继续当前会话。",
              modelLabel: "gpt-6.2-sol",
            }}
          />
        </Case>
        <Case label="无自动续跑能力" note="绝不显示等待按钮">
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
  const log = signal("RECAP / collapsed");
  return (
    <View class="flex w-full min-w-0 flex-col gap-3">
      <Bar>
        <Button
          label="可展开"
          variant="outline"
          size="xs"
          accessibilityLabel="可展开的回顾"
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
            log.set("RECAP / ready");
          }}
        />
        <Button
          label="生成中"
          variant="ghost"
          size="xs"
          accessibilityLabel="正在生成回顾"
          onPress={() => {
            recap.set({
              eligible: true,
              state: "generating",
              agoLabel: "刚刚",
              summary: "",
            });
            log.set("RECAP / generating");
          }}
        />
        <Button
          label="已读"
          variant="ghost"
          size="xs"
          accessibilityLabel="已读回顾"
          onPress={() => {
            recap.set({
              eligible: true,
              state: "read",
              agoLabel: "3 分钟前",
              summary:
                "你不在时完成了 21 个项目件的初版落盘，并停在全量 nsh check；没有改动默认模型。",
            });
            log.set("RECAP / read · 折叠为一行");
          }}
        />
        <Button
          label="通知唤起"
          variant="ghost"
          size="xs"
          accessibilityLabel="通知唤起的回顾"
          onPress={() => {
            recap.set({
              eligible: true,
              state: "ready",
              agoLabel: "1 分钟前",
              notificationWake: true,
              summary: "后台轮次已完成，点开即可查看摘要。",
            });
            log.set("RECAP / notificationWake · 降级一行");
          }}
        />
        <Button
          label="不满足门槛（隐藏）"
          variant="ghost"
          size="xs"
          accessibilityLabel="不满足门槛的回顾"
          onPress={() => {
            recap.set({
              eligible: false,
              state: "ready",
              agoLabel: "刚刚",
              summary: "",
            });
            log.set("RECAP / ineligible · 高度 0");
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
          log.set("REGENERATE / /recap 手动触发");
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
          log.set("READ / 已读折叠");
        }}
      />
      <Grid>
        <Case label="已读" note="折叠成一行">
          <SessionRecapCard
            recap={{
              eligible: true,
              state: "read",
              agoLabel: "5 分钟前",
              summary: "已完成上一轮验证。",
            }}
          />
        </Case>
        <Case label="通知唤起" note="降级一行且可展开">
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
  const log = signal("STATS / done · 42s");
  return (
    <View class="flex w-full min-w-0 flex-col gap-3">
      <Bar>
        <Button
          label="完成"
          variant="outline"
          size="xs"
          accessibilityLabel="完成轮次统计"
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
            log.set("STATS / done");
          }}
        />
        <Button
          label="进行中（无耗时）"
          variant="ghost"
          size="xs"
          accessibilityLabel="进行中无假耗时"
          onPress={() => {
            stats.set({ state: "running", steps: 2 });
            log.set("STATS / running · 只显 Running for…");
          }}
        />
        <Button
          label="进行中（真实耗时）"
          variant="ghost"
          size="xs"
          accessibilityLabel="进行中有真实耗时"
          onPress={() => {
            stats.set({ state: "running", elapsedMs: 7400, steps: 2 });
            log.set("STATS / running · 7.4s");
          }}
        />
        <Button
          label="取消"
          variant="ghost"
          size="xs"
          accessibilityLabel="取消轮次统计"
          onPress={() => {
            stats.set({
              state: "cancelled",
              elapsedMs: 12500,
              steps: 2,
              inputTokens: 3200,
              outputTokens: 400,
              costUsd: 0.04,
            });
            log.set("STATS / cancelled after 12s");
          }}
        />
        <Button
          label="失败"
          variant="ghost"
          size="xs"
          accessibilityLabel="失败轮次统计"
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
            log.set("STATS / failed · 2 failed");
          }}
        />
        <Button
          label="无数据（隐藏）"
          variant="ghost"
          size="xs"
          accessibilityLabel="无数据轮次统计"
          onPress={() => {
            stats.set({ state: "done", hasData: false });
            log.set("STATS / hidden");
          }}
        />
      </Bar>
      <TurnStatsRow stats={stats} />
      <Text class="font-mono text-[11px] text-muted-foreground">
        :: 所有读数来自轮次/用量事件；进行中无 elapsedMs 时不显示假耗时。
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
  const log = signal("CHECKPOINT / c2 selected");
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label="重置"
          variant="outline"
          size="xs"
          accessibilityLabel="重置检查点时间线"
          onPress={() => {
            checkpoints.set(initial);
            previewAvailable.set(true);
            previewError.set(null);
            log.set("RESET / 3 轮");
          }}
        />
        <Button
          label="无 preview_revert"
          variant="ghost"
          size="xs"
          accessibilityLabel="切换为无逐文件预览"
          onPress={() => {
            previewAvailable.set(!previewAvailable());
            log.set(
              previewAvailable()
                ? "PREVIEW / 可用"
                : "PREVIEW / 不可用 · 仅整步回退",
            );
          }}
        />
        <Button
          label="预览失败"
          variant="ghost"
          size="xs"
          accessibilityLabel="模拟预览失败"
          onPress={() => {
            previewError.set("该轮 patch 已被清理，无法生成预览");
            log.set("PREVIEW ERROR / patch 缺失");
          }}
        />
        <Button
          label="空（尚无轮次）"
          variant="ghost"
          size="xs"
          accessibilityLabel="显示空检查点时间线"
          onPress={() => {
            checkpoints.set([]);
            log.set("EMPTY / 尚无检查点");
          }}
        />
      </Bar>
      <CheckpointTimeline
        checkpoints={checkpoints}
        previewRevertAvailable={previewAvailable}
        previewError={previewError}
        onSelect={(id) => log.set(`SELECT / ${id} · 预览`)}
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
          log.set(`REVERTED / ${id} 及其后的轮次一并撤销`);
        }}
      />
      <Text class="font-mono text-[11px] text-muted-foreground">
        :: 回滚是链式的：选中第 1 轮会同时撤销第 2、3 轮；无快照时整块不显示。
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
  const log = signal("REWIND / ready");
  return (
    <View class="flex w-full min-w-0 flex-col gap-3">
      <Bar>
        <Button
          label="可回退"
          variant="outline"
          size="xs"
          accessibilityLabel="可回退状态"
          onPress={() => {
            canRewind.set(true);
            readonly.set(false);
            log.set("REWIND / 可回退");
          }}
        />
        <Button
          label="不可回退（首轮之前）"
          variant="ghost"
          size="xs"
          accessibilityLabel="不可回退状态"
          onPress={() => {
            canRewind.set(false);
            log.set("REWIND / 置灰 + 原因");
          }}
        />
        <Button
          label="只读会话"
          variant="ghost"
          size="xs"
          accessibilityLabel="只读会话回退"
          onPress={() => {
            readonly.set(true);
            log.set("REWIND / 只读会话");
          }}
        />
        <Button
          label="无逐文件预览"
          variant="ghost"
          size="xs"
          accessibilityLabel="切换无逐文件预览"
          onPress={() => {
            previewAvailable.set(!previewAvailable());
            log.set(
              previewAvailable()
                ? "PREVIEW / 逐文件预览可用"
                : "PREVIEW / 仅整步回退",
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
            log.set(`CONFIRMED / overwrite=${overwrite} · 文本回到输入框`)
          }
          onCancelTurn={() => log.set("CANCEL TURN / 只取消这一轮")}
          onReturnToComposer={(text) =>
            log.set(`COMPOSER / 已放回输入框：${text}`)
          }
        />
        <Log>{log()}</Log>
      </View>
      <Text class="font-mono text-[11px] text-muted-foreground">
        :: 可用 UndoPreviewDialog 预览改动；无预览能力时仅提供整步回退并说明原因。
      </Text>
    </View>
  );
}

function SessionInfoPanelDemo() {
  const open = signal(false);
  const mode = signal<"normal" | "archived" | "no_context" | "readonly">("normal");
  const log = signal("SESSION INFO / ready");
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
    log.set(`OPEN / ${next}`);
  };
  effect(() =>
    keymap.bind(
      "mod+i",
      () => {
        if (!open()) {
          open.set(true);
          log.set("OPEN / Ctrl+I · 会话信息");
        }
      },
      { when: "always" },
    ),
  );
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label="打开：正常"
          variant="outline"
          size="xs"
          accessibilityLabel="打开正常的会话信息"
          onPress={() => openWith("normal")}
        />
        <Button
          label="打开：归档"
          variant="outline"
          size="xs"
          accessibilityLabel="打开归档会话信息"
          onPress={() => openWith("archived")}
        />
        <Button
          label="打开：无 context 文件"
          variant="outline"
          size="xs"
          accessibilityLabel="打开无上下文文件的会话信息"
          onPress={() => openWith("no_context")}
        />
        <Button
          label="打开：只读"
          variant="outline"
          size="xs"
          accessibilityLabel="打开只读会话信息"
          onPress={() => openWith("readonly")}
        />
        <Badge label="Ctrl+I 打开 · Esc 关闭" variant="outline" />
      </Bar>
      <Log>{log()}</Log>
      <SessionInfoPanel
        open={open}
        info={view}
        onOpenChange={(next) => {
          open.set(next);
          log.set(next ? "OPEN / 会话信息" : "CLOSED / Esc");
        }}
        onCopy={(value) => log.set(`COPY / ${value} · [OK] 已复制`)}
        onViewContext={() => log.set("VIEW CONTEXT / 打开 context 文件")}
        onArchive={() => {
          mode.set("archived");
          log.set("ARCHIVED / 会话已归档 · 信息保留");
        }}
        onRestore={() => {
          mode.set("normal");
          log.set("RESTORED / 会话已恢复");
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
  const log = signal("BRANCH / main");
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
          label="干净"
          variant="outline"
          size="xs"
          accessibilityLabel="干净工作区"
          onPress={() => {
            dirty.set(false);
            error.set(null);
            branch.set("main");
            log.set("BRANCH / clean · main");
          }}
        />
        <Button
          label="脏工作区"
          variant="ghost"
          size="xs"
          accessibilityLabel="脏工作区"
          onPress={() => {
            dirty.set(true);
            error.set(null);
            log.set("BRANCH / dirty · 其余分支需先提交");
          }}
        />
        <Button
          label="模拟切换失败"
          variant="ghost"
          size="xs"
          accessibilityLabel="模拟分支切换失败"
          onPress={() => {
            error.set("无法切换到 fix/e2e-desktop：工作树存在未跟踪文件");
            log.set(`BRANCH FAILED / 仍留在 ${branch()}`);
          }}
        />
        <Button
          label="无 Git（隐藏）"
          variant="ghost"
          size="xs"
          accessibilityLabel="隐藏分支选择器"
          onPress={() => {
            branch.set(null);
            log.set("NO GIT / chip 隐藏");
          }}
        />
        <Button
          label="恢复 Git"
          variant="ghost"
          size="xs"
          accessibilityLabel="恢复分支选择器"
          onPress={() => {
            branch.set("main");
            log.set("BRANCH / main");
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
            error.set("无法切换到 fix/e2e-desktop：远端已拒绝");
            log.set(`BRANCH FAILED / 仍留在 ${branch()}`);
            return;
          }
          branch.set(next);
          error.set(null);
          log.set(`SWITCHED / ${next}`);
        }}
        onCreateBranch={() => log.set("NEW BRANCH / 从 main 创建")}
        onCreateWorktree={() => log.set("NEW WORKTREE / [WT] 隔离文件")}
      />
      <Text class="font-mono text-[11px] text-muted-foreground">
        :: 弹层使用 ListPicker（自带 1px 框），不再套第二层框；无 Git 时整个 chip 隐藏。
      </Text>
      <Log>{log()}</Log>
    </View>
  );
}

const SAMPLE_LINES = Array.from(
  { length: 260 },
  (_, index) =>
    `export const row${index + 1} = "${index % 3 === 0 ? "settings" : "workspace"} · ${index + 1}";`,
).join("\n");

function fileViews(): Record<string, FilePreviewView> {
  return {
    code: {
      path: "/work/dot-code/crates/ui/src/workspace.tsx",
      projectRoot: "/work/dot-code",
      name: "workspace.tsx",
      bytes: 106496,
      kind: "code",
      status: "ready",
      text: SAMPLE_LINES,
      lines: 260,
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
  const log = signal("PREVIEW / code · workspace.tsx");
  const pick = (key: keyof typeof views) => {
    file.set(views[key]);
    loading.set(false);
    log.set(`PREVIEW / ${key}`);
  };
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        {(
          [
            ["code", "代码"],
            ["markdown", "Markdown"],
            ["csv", "CSV"],
            ["image", "图片"],
            ["pdf", "PDF"],
            ["html", "HTML"],
            ["svg", "SVG"],
            ["too_large", "过大"],
            ["loading", "加载中"],
            ["out_of_bounds", "越界"],
            ["empty", "空文件"],
            ["unsupported", "不支持"],
          ] as [keyof typeof views, string][]
        ).map(([key, label]) => (
          <Button
            label={label}
            variant={file() === views[key] ? "default" : "outline"}
            size="xs"
            accessibilityLabel={`预览 ${label}`}
            onPress={() => pick(key)}
          />
        ))}
        <Button
          label="刷新（保留滚动）"
          variant="ghost"
          size="xs"
          icon="refresh"
          accessibilityLabel="刷新文件预览"
          onPress={() => {
            loading.set(true);
            log.set("REFRESH / 正在刷新，保留滚动位置");
            setTimeout(() => {
              loading.set(false);
              log.set("REFRESH / 完成 · 滚动位置未跳");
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
            log.set("REFRESH / 完成 · 滚动位置未跳");
          }, 450);
        }}
        onOpenExternal={() => log.set("OPEN EXTERNAL / 系统打开")}
        onDownload={() => log.set("DOWNLOAD / 下载文件")}
      />
      <Text class="font-mono text-[11px] text-muted-foreground">
        :: HTML/SVG 只显示源码、永不执行；路径越界拒绝并说明；超过 2 MB 放弃预览；3,570 行按 200 行窗口懒加载。
      </Text>
      <Log>{log()}</Log>
    </View>
  );
}

function TurnDoneToastDemo() {
  const notices = signal<TurnDoneNotice[]>([]);
  const foreground = signal(false);
  const log = signal("TOAST / 空 · 点击按钮弹出");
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
    log.set(`PUSH / ${sessionName} · ${kind} · 最多 3 条`);
  };
  const remove = (notice: TurnDoneNotice) => {
    notices.set(notices().filter((entry) => entry.id !== notice.id));
    log.set(`REMOVE / ${notice.sessionName}`);
  };
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label="完成"
          variant="outline"
          size="xs"
          accessibilityLabel="添加完成通知"
          onPress={() => push("sess-1", "textkit", "completed")}
        />
        <Button
          label="失败"
          variant="outline"
          size="xs"
          accessibilityLabel="添加失败通知"
          onPress={() => push("sess-2", "dot-code", "failed")}
        />
        <Button
          label="需要你"
          variant="outline"
          size="xs"
          accessibilityLabel="添加需要你通知"
          onPress={() => push("sess-3", "review", "needs_you")}
        />
        <Button
          label="同会话替换"
          variant="ghost"
          size="xs"
          accessibilityLabel="同会话替换通知"
          onPress={() => push("sess-1", "textkit", "completed")}
        />
        <Button
          label="超过 3 条"
          variant="ghost"
          size="xs"
          accessibilityLabel="添加超过三条通知"
          onPress={() => {
            push("sess-4", "notes", "failed");
            push("sess-5", "archive", "completed");
          }}
        />
        <Button
          label="前台（不弹）"
          variant="ghost"
          size="xs"
          accessibilityLabel="切换前台不弹"
          onPress={() => foreground.set(!foreground())}
        />
        <Button
          label="清空"
          variant="ghost"
          size="xs"
          accessibilityLabel="清空通知"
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
          log.set(`OPEN / ${notice.sessionName} · 已标为已读`);
        }}
        onMarkRead={(notice) => {
          remove(notice);
          log.set(`MARK READ / ${notice.sessionName}`);
        }}
        onGoApprove={(notice) => {
          remove(notice);
          log.set(`GO APPROVE / ${notice.sessionName}`);
        }}
        onDismiss={remove}
      />
      <Log>{log()}</Log>
      <Text class="font-mono text-[11px] text-muted-foreground">
        :: 同一会话只留最新一条；堆叠最多 3 条；10 秒自动收起，hover/focus 暂停；前台不弹。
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
  const log = signal("FALLBACK / 本轮切到 claude-opus-5.5");
  return (
    <View class="flex w-full min-w-0 flex-col gap-3">
      <Bar>
        <Button
          label="重置"
          variant="outline"
          size="xs"
          accessibilityLabel="重置模型回退提示"
          onPress={() => {
            primaryRecovered.set(false);
            notice.set({
              state: "fallback",
              primaryModel: "gpt-6.2-sol",
              fallbackModel: "claude-opus-5.5",
              reason: "主模型返回 503 BAD_GATEWAY。",
            });
            log.set("FALLBACK / 初始");
          }}
        />
        <Button
          label="主模型恢复"
          variant="ghost"
          size="xs"
          accessibilityLabel="标记主模型恢复"
          onPress={() => {
            primaryRecovered.set(true);
            notice.set({
              state: "primary_available",
              primaryModel: "gpt-6.2-sol",
              fallbackModel: "claude-opus-5.5",
            });
            log.set("PRIMARY / 已恢复 · 可切回");
          }}
        />
        <Button
          label="已处理历史"
          variant="ghost"
          size="xs"
          accessibilityLabel="折叠为已处理历史"
          onPress={() => {
            notice.set({
              state: "settled",
              primaryModel: "gpt-6.2-sol",
              fallbackModel: "claude-opus-5.5",
              persisted: false,
              handledAt: "13:02",
            });
            log.set("SETTLED / 本轮继续用 fallback · 已折叠一行");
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
          log.set("CONTINUE / 仅本轮 · 不改默认模型");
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
            log.set("SWITCH BACK / 回到 gpt-6.2-sol");
          } else {
            notice.set({
              state: "failed",
              primaryModel: "gpt-6.2-sol",
              fallbackModel: "claude-opus-5.5",
              error: "主模型仍不可用：503 BAD_GATEWAY。",
            });
            log.set("SWITCH BACK FAILED / 保留现状 · 不悄悄再切");
          }
        }}
      />
      <Grid>
        <Case label="已处理历史" note="折叠一行，不改默认模型">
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
        <Case label="切回不可用" note="禁用并写明原因，不提供假按钮">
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
  const log = signal("TERMINAL / zsh running");
  let seq = 1;
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label="重置"
          variant="outline"
          size="xs"
          accessibilityLabel="重置终端标签"
          onPress={() => {
            tabs.set(initial);
            active.set("zsh");
            reopened.set(false);
            log.set("TERMINAL / 3 tabs");
          }}
        />
        <Button
          label="仅 1 个（隐藏）"
          variant="ghost"
          size="xs"
          accessibilityLabel="只留一个终端标签"
          onPress={() => {
            tabs.set([initial[0]]);
            active.set("zsh");
            log.set("TERMINAL / 1 tab · 标签条隐藏");
          }}
        />
        <Button
          label="多标签（溢出）"
          variant="ghost"
          size="xs"
          accessibilityLabel="填充多个终端标签"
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
            log.set("TERMINAL / 10 tabs · 折叠 +N");
          }}
        />
        <Button
          label="重开"
          variant="ghost"
          size="xs"
          accessibilityLabel="重开终端"
          onPress={() => {
            reopened.set(true);
            log.set("REOPEN / [OK] 已重开");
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
          log.set(`SELECT / ${id}`);
        }}
        onClose={(id) => {
          const tab = tabs().find((entry) => entry.id === id);
          tabs.set(tabs().filter((entry) => entry.id !== id));
          if (active() === id) {
            active.set(tabs()[0]?.id ?? null);
          }
          log.set(
            `CLOSE / ${id}${tab?.running ? " · 二次确认后关闭" : ""}`,
          );
        }}
        onNewTab={() => {
          const id = `t${seq++}`;
          tabs.set([
            ...tabs(),
            { id, title: "zsh", cwdLabel: "dot-code/", running: true },
          ]);
          active.set(id);
          log.set(`NEW / ${id}`);
        }}
        onReopen={() => log.set("REOPEN / 重新打开终端")}
      />
      <Text class="font-mono text-[11px] text-muted-foreground">
        :: 退出码徽标保留到关闭；关闭活进程先在条内二次确认；输出永不自动写入模型上下文。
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
  const log = signal("INTEGRATIONS / 4 items");
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label="重置"
          variant="outline"
          size="xs"
          accessibilityLabel="重置集成清单"
          onPress={() => {
            items.set(initial);
            log.set("RESET / 4 items");
          }}
        />
        <Button
          label="清空（空状态）"
          variant="ghost"
          size="xs"
          accessibilityLabel="清空集成清单"
          onPress={() => {
            items.set([]);
            log.set("EMPTY / 添加入口");
          }}
        />
        <Badge label="skill 与 MCP 区分" variant="outline" />
      </Bar>
      <IntegrationList
        items={items}
        canAdd={true}
        onToggle={(id, enabled) => {
          if (id === "frontend-design") {
            log.set("TOGGLE FAILED / frontend-design 已回滚");
            return "无法写入配置：permission denied (api_key=sk-live-{{SECRET_c60d4a4b}})";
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
          log.set(`TOGGLE / ${id} = ${enabled} · 即时生效`);
          return null;
        }}
        onConnect={(id) => log.set(`CONNECT / ${id} · 去认证`)}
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
          log.set(`RETRY / ${id} · 已恢复`);
        }}
        onAdd={() => log.set("ADD / 添加 MCP 或技能")}
      />
      <Text class="font-mono text-[11px] text-muted-foreground">
        :: 错误原因保留关键诊断并脱敏凭据；开关失败自动回滚并给 [ERR]。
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
  const log = signal("SETTINGS / closed");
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
    log.set(`SAVE FAILED / ${id} · 已回滚并显示 [ERR]`);
    return true;
  };
  const openAt = (next: SettingsPage) => {
    page.set(next);
    open.set(true);
    log.set(`OPEN / ${next}`);
  };
  return (
    <View class="flex w-full min-w-0 flex-col gap-3">
      <Bar>
        <Button
          label="打开设置"
          variant="default"
          size="sm"
          icon="settings-2"
          accessibilityLabel="打开设置窗口"
          onPress={() => openAt("general")}
        />
        {(
          [
            ["general", "通用"],
            ["appearance", "外观"],
            ["models", "模型"],
            ["context", "上下文"],
            ["shortcuts", "快捷键"],
            ["tools", "工具"],
            ["data", "数据"],
            ["about", "关于"],
          ] as [SettingsPage, string][]
        ).map(([id, label]) => (
          <Button
            label={label}
            variant="outline"
            size="xs"
            accessibilityLabel={`打开设置页：${label}`}
            onPress={() => openAt(id)}
          />
        ))}
        <Button
          label={failNext() ? "下次保存将失败" : "模拟保存失败"}
          variant="ghost"
          size="xs"
          accessibilityLabel="模拟设置保存失败"
          onPress={() => {
            failNext.set(!failNext());
            log.set(
              failNext()
                ? "ARM FAIL / 下一次可用修改返回 [ERR] 并回滚"
                : "DISARM FAIL",
            );
          }}
        />
      </Bar>
      <Grid>
        <Case
          label="组装件"
          note="左 168px 8 页 · 右标题/用途/分组行 · 即时生效"
        >
          <View class="flex w-full min-w-0 flex-col gap-1">
            <Text class="font-mono text-[11px] text-foreground">
              库件：SettingsList · ThemeSwatches · Switch · ToggleGroup · Input ·
              ListPicker · Kbd · KeyValueList · NoticeBanner
            </Text>
            <Text class="font-mono text-[11px] text-muted-foreground">
              真实数据：snapshot 的模型/连接/上下文/审批/归档视图；真实回调：主题、明暗、模型、
              默认模型、API Key、OAuth、审批策略、归档/恢复、全部会话、归档视图。
            </Text>
            <Text class="font-mono text-[11px] text-muted-foreground">
              不可用项：手动压缩（manual_compaction_available=false）、按类别自动批准、
              未接 MCP/技能、PTY 终端、清除/导出、检查更新、剪贴板、密度/动效/本地化。
            </Text>
          </View>
        </Case>
        <Case label="交互" note="Ctrl+, 或命令面板「设置」打开；Esc 回原栏目">
          <Log>{log()}</Log>
          <Text class="font-mono text-[11px] text-muted-foreground">
            :: 快捷键页顶部搜索实时过滤；窄窗（对话宽度不足）左导航自动换成横排可换行。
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
          log.set(next ? "OPEN / SettingsWindow" : "CLOSED / Esc 返回原栏目");
        }}
        onPageChange={(next) => {
          page.set(next);
          log.set(`PAGE / ${next}`);
        }}
        onThemeSelect={(id) => {
          if (fail("appearance.theme")) {
            return { ok: false, error: "保存失败：主题写入被拒绝（已回滚）" };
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
          log.set(`THEME / ${id} · 即时生效`);
          return { ok: true };
        }}
        onColorSchemeChange={(next) => {
          if (fail("appearance.scheme")) {
            return { ok: false, error: "保存失败：配色写入被拒绝（已回滚）" };
          }
          setColorScheme(next);
          schemeChoice.set(next);
          log.set(`SCHEME / ${next} · 即时生效`);
          return { ok: true };
        }}
        onApprovalPolicyChange={(policy) => {
          if (fail("tools.approval_policy")) {
            return { ok: false, error: "保存失败：审批策略写入被拒绝（已回滚）" };
          }
          base.set({ ...base(), approvalPolicy: policy });
          log.set(`APPROVAL / ${policy}`);
          return { ok: true };
        }}
        onSelectConnection={(connection) => {
          const models = modelSets[connection] ?? [];
          base.set({
            ...base(),
            models: { connection, loading: false, models, error: null },
          });
          log.set(`CONNECTION / ${connection} · 加载模型`);
        }}
        onModelSelect={(connection, model) => {
          if (fail("models.model")) {
            return { ok: false, error: "保存失败：模型切换被拒绝（已回滚）" };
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
          log.set(`MODEL / ${connection} · ${model}`);
          return { ok: true };
        }}
        onDefaultModel={(connection, model) => {
          if (fail("models.default_model")) {
            return { ok: false, error: "保存失败：默认模型写入被拒绝（已回滚）" };
          }
          base.set({
            ...base(),
            defaultModel: model,
            profiles: base().profiles.map((entry) =>
              entry.name === connection ? { ...entry, defaultModel: model } : entry,
            ),
          });
          log.set(`DEFAULT MODEL / ${connection} · ${model}`);
          return { ok: true };
        }}
        onDefaultConnection={(connection) => {
          if (fail("models.profile")) {
            return { ok: false, error: "保存失败：默认连接写入被拒绝（已回滚）" };
          }
          base.set({
            ...base(),
            defaultConnection: connection,
            profiles: base().profiles.map((entry) => ({
              ...entry,
              default: entry.name === connection,
            })),
          });
          log.set(`DEFAULT CONNECTION / ${connection}`);
          return { ok: true };
        }}
        onSaveApiKey={(connection, key) => {
          if (fail("models.api_key")) {
            return { ok: false, error: "保存失败：凭据被拒绝（已回滚）" };
          }
          base.set({
            ...base(),
            profiles: base().profiles.map((entry) =>
              entry.name === connection
                ? { ...entry, credentialReady: key.length > 0 }
                : entry,
            ),
          });
          log.set(`API KEY / ${connection} · 已保存（不显示明文）`);
          return { ok: true };
        }}
        onOAuthSignIn={() => {
          base.set({ ...base(), oauthAccount: "dev@example.com" });
          log.set("OAUTH / 已登录 ChatGPT");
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
          log.set(`SIGN OUT / ${connection}`);
          return { ok: true };
        }}
        onAllSessionsChange={(enabled) => {
          base.set({ ...base(), allSessions: enabled });
          log.set(`ALL SESSIONS / ${enabled}`);
          return { ok: true };
        }}
        onArchivedViewChange={(enabled) => {
          base.set({ ...base(), archivedView: enabled });
          log.set(`ARCHIVED VIEW / ${enabled}`);
          return { ok: true };
        }}
        onArchiveSession={() => {
          base.set({
            ...base(),
            archived: true,
            archivedAt: "2026-12-20 13:05",
          });
          log.set("ARCHIVE / 当前会话已归档");
          return { ok: true };
        }}
        onRestoreSession={() => {
          base.set({ ...base(), archived: false, archivedAt: null });
          log.set("RESTORE / 当前会话已恢复");
          return { ok: true };
        }}
        onNewChat={() => log.set("NEW CHAT / dot-code")}
        onOpenProject={() => log.set("OPEN PROJECT / dialog")}
        onOpenConnections={() => log.set("OPEN CONNECTIONS / ModelDialog")}
        onCopy={(text) => {
          log.set(`COPY / ${text} · [OK]`);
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
            P1 · 21 PROJECT COMPONENTS + SETTINGSWINDOW
          </Text>
          <Badge label="nsh-glyph 0.4.0 · crates.io" variant="accent" />
          <Badge label="三主题 / light-dark" variant="outline" />
        </View>
        <Text class="font-mono text-[13px] leading-relaxed text-foreground">
          每个区块含状态矩阵与真实交互；页面顶部切换 ASCII / Amber / Mono 与
          Light / Dark / System，同态跨主题一致。组件只使用 role token，无裸 hex、无
          is_terminal 平台分支。
        </Text>
        <Text class="font-mono text-[11px] leading-relaxed text-muted-foreground">
          :: 左侧为项目件，右侧为库件底座；不可用能力一律置灰并写明原因。
        </Text>
      </View>

      <Section
        id="home-start"
        title="HomeStart"
        note="空舞台开始页；示例只填入输入框不自动发送；无项目只给打开文件夹"
      >
        <HomeStartDemo />
      </Section>
      <Section
        id="side-question-sheet"
        title="SideQuestionSheet"
        note="进行中 / 有答案 / 失败；:: btw 不写入会话历史，Esc 不打断主轮次"
      >
        <SideQuestionSheetDemo />
      </Section>
      <Section
        id="approval-queue"
        title="ApprovalQueue"
        note="多条堆叠 + 1 of N 自动推进；单条直出；全部处理完收成一行记录"
      >
        <ApprovalQueueDemo />
      </Section>
      <Section
        id="permission-rule"
        title="PermissionRuleRow"
        note="行内编辑 / 拖拽或 Alt+↑↓ 排序 / 冲突提示 / 停用 / 空态；最后命中生效"
      >
        <PermissionRuleRowDemo />
      </Section>
      <Section
        id="auto-approve"
        title="AutoApproveRow"
        note="按类别自动批准；危险项拒绝并解释；`::` 豁免脚注始终可见"
      >
        <AutoApproveRowDemo />
      </Section>
      <Section
        id="compaction-divider"
        title="CompactionDivider"
        note="压缩中 / 完成 / 展开摘要 / 摘要已删；manual_compaction_available=false 不给假按钮"
      >
        <CompactionDividerDemo />
      </Section>
      <Section
        id="subagent-bar"
        title="SubagentBar"
        note="主会话 + 子代理 / Job；↑↓← 切换；无子代理时整条隐藏"
      >
        <SubagentBarDemo />
      </Section>
      <Section
        id="subagent-chip"
        title="SubagentChip"
        note="via 子代理；运行 / 完成 / 失败 / 停止 / 父折叠 / 只读；状态不靠颜色"
      >
        <SubagentChipDemo />
      </Section>
      <Section
        id="job-row"
        title="JobRow"
        note="运行中 / 已后台化 / 完成 / 失败最后 5 行 / 超时；终止二次确认"
      >
        <JobRowDemo />
      </Section>
      <Section
        id="usage-limit-banner"
        title="UsageLimitBanner"
        note="将尽 / 已用完 / 等待重置 / 到点续跑 / 无自动续跑能力绝不给等待按钮"
      >
        <UsageLimitBannerDemo />
      </Section>
      <Section
        id="session-recap-card"
        title="SessionRecapCard"
        note="生成中 / 折叠 / 展开 / 已读 / 通知唤起一行 / 不满足门槛不渲染"
      >
        <SessionRecapCardDemo />
      </Section>
      <Section
        id="turn-stats-row"
        title="TurnStatsRow"
        note="折叠 / 展开 / 进行中无假耗时 / 取消 / 失败计数 / 无数据隐藏"
      >
        <TurnStatsRowDemo />
      </Section>
      <Section
        id="checkpoint-timeline"
        title="CheckpointTimeline"
        note="多轮时间线 / 当前 / 已撤销 / diff 预览 / 链式回滚确认 / 无 preview_revert"
      >
        <CheckpointTimelineDemo />
      </Section>
      <Section
        id="rewind-button"
        title="RewindButton"
        note="静止可见；不可回退 / 只读置灰写原因；预览确认后文本回输入框"
      >
        <RewindButtonDemo />
      </Section>
      <Section
        id="session-info-panel"
        title="SessionInfoPanel"
        note="KeyValueList + Dialog；正常 / 归档 / 无 context 文件 / 只读 / 复制 [OK]"
      >
        <SessionInfoPanelDemo />
      </Section>
      <Section
        id="branch-selector"
        title="BranchSelector"
        note="干净 / 脏 / 冲突 / 无 Git 隐藏 / 切换失败留在原分支 / 新建分支与工作树"
      >
        <BranchSelectorDemo />
      </Section>
      <Section
        id="file-preview-pane"
        title="FilePreviewPane"
        note="代码 / MD 源与渲染 / CSV / 图片 / PDF / HTML·SVG 仅源码 / 过大 / 越界 / 刷新保滚动"
      >
        <FilePreviewPaneDemo />
      </Section>
      <Section
        id="turn-done-toast"
        title="TurnDoneToast"
        note="完成 / 失败 / 需要你；同会话替换；最多 3 条；10s 自动收起 hover 暂停；前台不弹"
      >
        <TurnDoneToastDemo />
      </Section>
      <Section
        id="provider-notice"
        title="ProviderNotice"
        note="主模型回退 / 本轮继续 / 切回失败给原因不悄悄再切 / 折叠一行历史"
      >
        <ProviderNoticeDemo />
      </Section>
      <Section
        id="terminal-tabs"
        title="TerminalTabs"
        note="1 个隐藏 / 多个 / 运行中 / 退出码徽标 / 关闭活进程确认 / 溢出 +N / 重开"
      >
        <TerminalTabsDemo />
      </Section>
      <Section
        id="integration-list"
        title="IntegrationList"
        note="已启用 / 停用 / 待认证 / 错误原因 / 展开工具 / 保存中 / 失败回滚 / 空清单"
      >
        <IntegrationListDemo />
      </Section>
      <Section
        id="settings-window"
        title="SettingsWindow"
        note="8 页 + 左侧 168px 导航 + 右页标题/用途/分组行；Ctrl+, 或命令面板打开"
      >
        <SettingsWindowDemo />
      </Section>
    </View>
  );
}

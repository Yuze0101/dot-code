import type { JSX } from "nsh";
import { cleanup, signal, Text, View } from "nsh";
import { Badge, Button } from "nsh-glyph";
import {
  CommitBox,
  GitActionMenu,
  HighlightsDialog,
  IncomingMessageRow,
  RecoveryCard,
  ReviewHeader,
  SessionForkDialog,
  ToolPermissionsTable,
  WorktreeBadge,
  type CommitView,
  type ForkRequest,
  type GitMenuView,
  type HighlightRelease,
  type IncomingMessage,
  type PermissionEffect,
  type RecoveryView,
  type ReviewHeaderView,
  type ToolPermissionRow,
  type WorktreeView,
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

const highlightPages: HighlightRelease[] = [
  {
    id: "h1",
    version: "0.5.0",
    title: "ChecksList 与语音输入",
    body: "检查清单自动展开失败日志最后 5 行；VoiceButton 支持按住或点按录音、转写与出错重试。",
    icon: "list-box",
  },
  {
    id: "h2",
    version: "0.5.0",
    title: "布局切换与密度",
    body: "LayoutSwitcher 三段布局，DensitySwitch 三档密度与字号步进；TUI cell 尺寸由宿主联动。",
    icon: "layout",
  },
  {
    id: "h3",
    version: "0.5.0",
    title: "截图标注",
    body: "AnnotatedScreenshot 在截图上放置编号标注点，并一键带进输入框。",
    icon: null,
  },
  {
    id: "h4",
    version: "0.5.0",
    title: "项目件接入",
    body: "dot-code 9 个项目件入住 components；showcase 状态矩阵与本地交互可验收。",
    icon: "terminal",
  },
];

function HighlightsDialogDemo() {
  const open = signal(false);
  const index = signal(0);
  const hideVersion = signal(false);
  const log = signal("HIGHLIGHTS / closed · 0.5.0");
  const openAt = (page: number) => {
    index.set(page);
    open.set(true);
    log.set(`OPEN / v0.5.0 · ${page + 1}/4`);
  };
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label="打开：第 1 页"
          variant="outline"
          size="xs"
          accessibilityLabel="打开新版本亮点第 1 页"
          onPress={() => openAt(0)}
        />
        <Button
          label="打开：第 2 页"
          variant="outline"
          size="xs"
          accessibilityLabel="打开新版本亮点第 2 页"
          onPress={() => openAt(1)}
        />
        <Button
          label="打开：最后一页"
          variant="outline"
          size="xs"
          accessibilityLabel="打开新版本亮点最后一页"
          onPress={() => openAt(3)}
        />
        <Button
          label="重置不再显示"
          variant="ghost"
          size="xs"
          accessibilityLabel="重置不再显示这一版"
          onPress={() => {
            hideVersion.set(false);
            log.set("RESET / 不再显示已清除");
          }}
        />
        <Badge
          label={hideVersion() ? "[!] 已勾选不再显示" : "未勾选不再显示"}
          variant="outline"
        />
      </Bar>
      <Log>{log()}</Log>
      <HighlightsDialog
        open={open}
        releases={highlightPages}
        index={index}
        hideVersion={hideVersion}
        onIndexChange={(next) => {
          index.set(next);
          log.set(`PAGE / ${next + 1}/4`);
        }}
        onHideVersion={(version) => {
          hideVersion.set(true);
          log.set(`HIDE VERSION / ${version} · 已记录，关闭弹窗`);
        }}
        onDismiss={(version) => log.set(`DISMISS / v${version}`)}
        onOpenChange={(next) => {
          open.set(next);
          if (!next) {
            log.set("CLOSED / 已关闭，可再次打开");
          }
        }}
      />
      <Case
        label="空（无 release → 不渲染）"
        note="没有亮点内容时组件不挂载弹窗，不占位"
      >
        <HighlightsDialog open={true} releases={[]} />
        <Text class="font-mono text-[11px] text-muted-foreground">
          releases=[] → 无弹窗、无占位。
        </Text>
      </Case>
    </View>
  );
}

const crashView: RecoveryView = {
  state: "idle",
  tone: "warning",
  title: "上次会话异常退出",
  detail: "检测到上次运行未正常结束；草稿与诊断仍然保留。",
  summary: [
    { label: "草稿", value: "2 条 · 14:02" },
    { label: "诊断", value: "crash-14-02.log" },
  ],
  backupAvailable: true,
};

const corruptView: RecoveryView = {
  state: "idle",
  tone: "danger",
  title: "配置文件损坏，已保留备份",
  detail: "config.json 195 行无法解析；已保留 config.json.bak。",
  summary: [
    { label: "config.json", value: "195 行无法解析" },
    { label: "备份", value: "config.json.bak · 14:02" },
  ],
  backupAvailable: true,
};

function RecoveryCardDemo() {
  const live = signal<RecoveryView | null>(crashView);
  const log = signal("RECOVERY / idle");
  let timer: number | null = null;
  cleanup(() => {
    if (timer !== null) {
      clearTimeout(timer);
    }
  });
  const current = () => live() ?? crashView;
  return (
    <View class="flex w-full min-w-0 flex-col gap-3">
      <Case label="交互状态机" note="恢复/重置二次确认/导出/打开目录都是真实回调">
        <Bar>
          <Button
            label="无异常（不渲染）"
            variant="ghost"
            size="xs"
            accessibilityLabel="恢复卡：无异常"
            onPress={() => {
              live.set(null);
              log.set("EMPTY / 无异常 → 高度 0");
            }}
          />
          <Button
            label="崩溃残留"
            variant="outline"
            size="xs"
            accessibilityLabel="恢复卡：崩溃残留"
            onPress={() => {
              live.set(crashView);
              log.set("CRASH / 草稿 2 条仍在");
            }}
          />
          <Button
            label="配置损坏"
            variant="outline"
            size="xs"
            accessibilityLabel="恢复卡：配置损坏"
            onPress={() => {
              live.set(corruptView);
              log.set("CORRUPT / config.json 195 行");
            }}
          />
          <Button
            label="无备份"
            variant="outline"
            size="xs"
            accessibilityLabel="恢复卡：无备份"
            onPress={() => {
              live.set({
                ...corruptView,
                backupAvailable: false,
                backupReason: "没有可用备份，无法从备份恢复",
              });
              log.set("NO BACKUP / 从备份恢复置灰");
            }}
          />
        </Bar>
        <RecoveryCard
          view={live}
          onRecover={() => {
            const base = current();
            live.set({ ...base, state: "recovering", error: null });
            log.set("RECOVER / 从备份恢复中…");
            if (timer !== null) {
              clearTimeout(timer);
            }
            timer = setTimeout(() => {
              live.set({
                ...base,
                state: "recovered",
                recoveredLabel: "来自备份 14:02",
              });
              log.set("RECOVERED / 来自备份 14:02");
            }, 500);
          }}
          onReset={() => {
            const base = current();
            live.set({
              ...base,
              state: "recovered",
              recoveredLabel: "已重置为默认",
            });
            log.set("RESET / 已重置为默认");
          }}
          onExport={() => {
            const base = current();
            live.set({ ...base, state: "exporting" });
            log.set("EXPORT / 导出诊断中…");
            if (timer !== null) {
              clearTimeout(timer);
            }
            timer = setTimeout(() => {
              live.set({ ...base, state: "idle" });
              log.set("EXPORTED / 诊断已导出到本机");
            }, 500);
          }}
          onOpenDataDir={() => log.set("OPEN DIR / 打开数据目录")}
          onViewDiagnostics={() => log.set("DIAGNOSTICS / 查看恢复诊断")}
        />
        <Log>{log()}</Log>
      </Case>
      <Grid>
        <Case label="崩溃残留（草稿仍在）" note="warning 左线 + [~]">
          <RecoveryCard view={crashView} />
        </Case>
        <Case label="配置损坏（有备份）" note="danger 左线 + [!]">
          <RecoveryCard view={corruptView} />
        </Case>
      </Grid>
      <Grid>
        <Case label="恢复成功（折叠一行）" note="[OK] 已恢复 · 来自备份 14:02">
          <RecoveryCard
            view={{
              ...crashView,
              state: "recovered",
              recoveredLabel: "来自备份 14:02",
            }}
            onViewDiagnostics={() => {}}
          />
        </Case>
        <Case label="恢复失败" note="[ERR] + 原因，诊断不丢">
          <RecoveryCard
            view={{
              ...corruptView,
              state: "failed",
              error: "备份校验失败：checksum 不匹配",
            }}
          />
        </Case>
      </Grid>
      <Case label="空（无异常 → 不渲染）" note="view=null 时高度为 0">
        <RecoveryCard view={null} />
        <Text class="font-mono text-[11px] text-muted-foreground">
          无恢复数据 → 不占位。
        </Text>
      </Case>
    </View>
  );
}

function IncomingMessageRowDemo() {
  const message = signal<IncomingMessage | null>({
    sender: "alice",
    body:
      "PR #128 的 review 已更新：word_count 的边界用例补好了，请查看 diff。\n\n另外 checks 里 cargo clippy 已经通过。",
    time: "14:02",
    unread: true,
  });
  const expanded = signal(false);
  const log = signal("INCOMING / 未读 · 折叠 · 不打断当前轮");
  const longBody =
    "PR #128 的 review 已更新：word_count 的边界用例补好了，请查看 diff。\n\n另外 checks 里 cargo clippy 已经通过；可以合并前再看一眼分支与 base。";
  return (
    <View class="flex w-full min-w-0 flex-col gap-3">
      <Case label="交互：展开 / 未读 / 跳转" note="Enter/↓ 展开，↑ 收起；绝不自动成为命令或输入内容">
        <Bar>
          <Button
            label="长正文"
            variant="outline"
            size="xs"
            accessibilityLabel="消息：长正文"
            onPress={() => {
              message.set({ ...(message() ?? { sender: "alice", body: "" }), body: longBody });
              log.set("BODY / 长正文（单行截断 + 展开全文）");
            }}
          />
          <Button
            label="未读"
            variant="outline"
            size="xs"
            accessibilityLabel="消息：标记未读"
            onPress={() => {
              message.set({ ...(message() ?? { sender: "alice", body: longBody }), unread: true });
              log.set("STATE / 未读 · primary 左线 + [i]");
            }}
          />
          <Button
            label="已读"
            variant="outline"
            size="xs"
            accessibilityLabel="消息：标记已读"
            onPress={() => {
              message.set({ ...(message() ?? { sender: "alice", body: longBody }), unread: false });
              log.set("STATE / 已读");
            }}
          />
          <Button
            label="空正文（隐藏）"
            variant="ghost"
            size="xs"
            accessibilityLabel="消息：空正文隐藏"
            onPress={() => {
              message.set({ sender: "alice", body: "", time: "14:02" });
              log.set("EMPTY / 空正文 → 隐藏");
            }}
          />
          <Button
            label="恢复消息"
            variant="ghost"
            size="xs"
            accessibilityLabel="消息：恢复"
            onPress={() => {
              message.set({
                sender: "alice",
                body: longBody,
                time: "14:02",
                unread: true,
              });
              expanded.set(false);
              log.set("RESTORE / 未读 · 折叠");
            }}
          />
        </Bar>
        <IncomingMessageRow
          message={message}
          expanded={expanded}
          onExpandedChange={(next) => {
            expanded.set(next);
            log.set(next ? "EXPAND / 全文展开" : "COLLAPSE / 收起");
          }}
          onMarkRead={() => {
            const current = message();
            if (current) {
              message.set({ ...current, unread: false });
              log.set("MARK READ / 展开时标记已读");
            }
          }}
          onOpen={() => log.set("OPEN / 跳转到 @alice 的会话")}
        />
        <Log>{log()}</Log>
      </Case>
      <Grid>
        <Case label="折叠（单行）" note="已读 · 无左线">
          <IncomingMessageRow
            message={{
              sender: "bob",
              body: "构建完成，可以合并了。",
              time: "13:41",
              unread: false,
            }}
          />
        </Case>
        <Case label="展开（全文）" note="bg-secondary 无框正文">
          <IncomingMessageRow
            message={{
              sender: "alice",
              body: longBody,
              time: "14:02",
              unread: false,
            }}
            expanded={true}
          />
        </Case>
      </Grid>
      <Grid>
        <Case label="空正文（隐藏）" note="sender 或正文为空 → 高度 0">
          <IncomingMessageRow message={{ sender: "alice", body: "" }} />
          <Text class="font-mono text-[11px] text-muted-foreground">
            空正文 → 隐藏，不占位。
          </Text>
        </Case>
        <Case label="不可跳转（无 onOpen）" note="不显示跳转按钮">
          <IncomingMessageRow
            message={{ sender: "bob", body: "只显示，不自动执行。", time: "12:00" }}
            expanded={true}
          />
        </Case>
      </Grid>
    </View>
  );
}

const reviewMergeable: ReviewHeaderView = {
  number: 128,
  title: "修复 word_count 的边界",
  author: "alice",
  headBranch: "feat/word-count",
  baseBranch: "main",
  additions: 66,
  deletions: 12,
  mergeable: "mergeable",
  checks: { state: "passed", passed: 3, total: 3 },
  url: "https://github.com/Yuze0101/dot-code/pull/128",
};

const reviewConflict: ReviewHeaderView = {
  ...reviewMergeable,
  mergeable: "conflict",
  checks: { state: "failed", passed: 2, total: 3, failedName: "cargo test" },
};

const reviewRunning: ReviewHeaderView = {
  ...reviewMergeable,
  mergeable: "checking",
  checks: { state: "running", passed: 2, total: 3 },
};

function ReviewHeaderDemo() {
  const view = signal<ReviewHeaderView | null>(reviewMergeable);
  const log = signal("REVIEW / mergeable · 3/3 通过");
  return (
    <View class="flex w-full min-w-0 flex-col gap-3">
      <Case label="交互：复制 / 打开 / 只读" note="复制成功短暂显示 [OK] 已复制（2s）">
        <Bar>
          <Button
            label="可合并"
            variant="outline"
            size="xs"
            accessibilityLabel="PR 头：可合并"
            onPress={() => {
              view.set(reviewMergeable);
              log.set("VIEW / mergeable · 3/3 通过");
            }}
          />
          <Button
            label="冲突 + checks 失败"
            variant="outline"
            size="xs"
            accessibilityLabel="PR 头：冲突"
            onPress={() => {
              view.set(reviewConflict);
              log.set("VIEW / 冲突 · cargo test 失败");
            }}
          />
          <Button
            label="checks 运行中"
            variant="outline"
            size="xs"
            accessibilityLabel="PR 头：checks 运行中"
            onPress={() => {
              view.set(reviewRunning);
              log.set("VIEW / checks 2/3 运行中");
            }}
          />
          <Button
            label="只读"
            variant="outline"
            size="xs"
            accessibilityLabel="PR 头：只读"
            onPress={() => {
              view.set({ ...reviewMergeable, readOnly: true });
              log.set("VIEW / 只读 · 无操作");
            }}
          />
          <Button
            label="未关联 PR"
            variant="ghost"
            size="xs"
            accessibilityLabel="PR 头：未关联"
            onPress={() => {
              view.set(null);
              log.set("VIEW / 未关联 PR");
            }}
          />
        </Bar>
        <ReviewHeader
          view={view}
          onOpen={() => log.set("OPEN / 打开 PR #128")}
          onCopyLink={() => log.set("COPY / 复制 PR #128 链接")}
        />
        <Log>{log()}</Log>
      </Case>
      <Grid>
        <Case label="冲突 + checks 失败" note="[!] 失败项 + 数量不只靠色">
          <ReviewHeader view={reviewConflict} onOpen={() => {}} onCopyLink={() => {}} />
        </Case>
        <Case label="长标题与长分支" note="折行不截断">
          <ReviewHeader
            view={{
              ...reviewMergeable,
              number: 129,
              title:
                "修复 word_count 在中文、emoji 与组合字符下的边界计数并补齐回归测试",
              headBranch: "feat/word-count-unicode-grapheme-boundaries",
              baseBranch: "release/2026-12",
            }}
            onOpen={() => {}}
            onCopyLink={() => {}}
          />
        </Case>
      </Grid>
      <Grid>
        <Case label="未关联 PR" note="一行说明，不放假数据">
          <ReviewHeader view={null} />
        </Case>
        <Case label="只读" note="无操作">
          <ReviewHeader view={{ ...reviewMergeable, readOnly: true }} />
        </Case>
      </Grid>
    </View>
  );
}

function SessionForkDialogDemo() {
  const open = signal(false);
  const message = signal<string | null>(
    "请把 word_count 的边界用例补好，并确认 cargo test 全部通过。",
  );
  const defaultName = signal("word-count-2");
  const isGitRepo = signal(true);
  const submitting = signal(false);
  const error = signal<string | null>(null);
  const failNext = signal(false);
  const log = signal("FORK / closed");
  let timer: number | null = null;
  cleanup(() => {
    if (timer !== null) {
      clearTimeout(timer);
    }
  });
  const openWith = (options: {
    git?: boolean;
    busy?: boolean;
    failed?: boolean;
    empty?: boolean;
  }) => {
    message.set(
      options.empty
        ? ""
        : "请把 word_count 的边界用例补好，并确认 cargo test 全部通过。",
    );
    isGitRepo.set(options.git ?? true);
    submitting.set(options.busy ?? false);
    error.set(
      options.failed
        ? "目标目录已存在，无法创建新工作树；输入已保留，可修改后重试。"
        : null,
    );
    open.set(true);
    log.set(
      options.empty
        ? "NO CONTEXT / 无可分叉上下文 → 不打开"
        : `OPEN / ${
            options.failed ? "失败态" : options.busy ? "提交中" : options.git === false ? "无 Git" : "默认"
          }`,
    );
  };
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label="打开：默认"
          variant="outline"
          size="xs"
          accessibilityLabel="分叉弹窗：默认"
          onPress={() => openWith({})}
        />
        <Button
          label="打开：无 Git"
          variant="outline"
          size="xs"
          accessibilityLabel="分叉弹窗：无 Git"
          onPress={() => openWith({ git: false })}
        />
        <Button
          label="打开：提交中"
          variant="outline"
          size="xs"
          accessibilityLabel="分叉弹窗：提交中"
          onPress={() => openWith({ busy: true })}
        />
        <Button
          label="打开：失败"
          variant="outline"
          size="xs"
          accessibilityLabel="分叉弹窗：失败"
          onPress={() => openWith({ failed: true })}
        />
        <Button
          label="打开：无上下文"
          variant="ghost"
          size="xs"
          accessibilityLabel="分叉弹窗：无上下文"
          onPress={() => openWith({ empty: true })}
        />
        <Button
          label={failNext() ? "提交结果：失败" : "提交结果：成功"}
          variant="ghost"
          size="xs"
          accessibilityLabel="切换分叉提交结果"
          onPress={() => {
            failNext.set(!failNext());
            log.set(`OUTCOME / ${failNext() ? "失败" : "成功"}`);
          }}
        />
      </Bar>
      <Log>{log()}</Log>
      <SessionForkDialog
        open={open}
        message={message}
        defaultName={defaultName}
        isGitRepo={isGitRepo}
        submitting={submitting}
        error={error}
        onOpenChange={(next) => {
          open.set(next);
          if (!next) {
            submitting.set(false);
            log.set("CLOSED / 取消或 Esc");
          }
        }}
        onSubmit={(request: ForkRequest) => {
          log.set(
            `SUBMIT / ${request.scope} · ${request.name} · ${request.destination}`,
          );
          if (failNext()) {
            submitting.set(true);
            error.set(null);
            if (timer !== null) {
              clearTimeout(timer);
            }
            timer = setTimeout(() => {
              submitting.set(false);
              error.set("创建分叉失败：目标已存在；输入已保留，可重试。");
              log.set("FAILED / 保留输入供重试");
            }, 400);
            return;
          }
          open.set(false);
          log.set(`CREATED / ${request.name} · ${request.destination}`);
        }}
      />
      <Case label="无可分叉上下文" note="message 为空 → 不打开，不占位">
        <SessionForkDialog open={true} message={null} />
        <Text class="font-mono text-[11px] text-muted-foreground">
          没有消息上下文 → 弹窗不打开。
        </Text>
      </Case>
    </View>
  );
}

const cleanWorktree: WorktreeView = {
  branch: "feat/word-count",
  path: "/home/nevermore/worktrees/word-count-2",
  shortPath: "~/w/word-count-2",
  dirty: false,
};

function WorktreeBadgeDemo() {
  const worktree = signal<WorktreeView | null>(cleanWorktree);
  const mergeFails = signal(false);
  const log = signal("WORKTREE / clean");
  let timer: number | null = null;
  cleanup(() => {
    if (timer !== null) {
      clearTimeout(timer);
    }
  });
  return (
    <View class="flex w-full min-w-0 flex-col gap-3">
      <Case label="交互：打开弹层 / 合并 / 移除确认 / 复制" note="点击徽标打开 Popover；库件自带 1px 框，不套第二层">
        <Bar>
          <Button
            label="干净"
            variant="outline"
            size="xs"
            accessibilityLabel="工作树：干净"
            onPress={() => {
              worktree.set(cleanWorktree);
              log.set("STATE / clean");
            }}
          />
          <Button
            label="脏"
            variant="outline"
            size="xs"
            accessibilityLabel="工作树：脏"
            onPress={() => {
              worktree.set({
                ...cleanWorktree,
                dirty: true,
                dirtyLabel: "有未提交改动",
              });
              log.set("STATE / dirty · 合并置灰，移除需确认");
            }}
          />
          <Button
            label="运行中会话"
            variant="outline"
            size="xs"
            accessibilityLabel="工作树：运行中会话"
            onPress={() => {
              worktree.set({ ...cleanWorktree, runningSessions: 2 });
              log.set("STATE / 2 个会话运行中 → 移除置灰");
            }}
          />
          <Button
            label="合并中"
            variant="outline"
            size="xs"
            accessibilityLabel="工作树：合并中"
            onPress={() => {
              worktree.set({ ...cleanWorktree, merging: true });
              log.set("STATE / merging");
            }}
          />
          <Button
            label="移除中"
            variant="outline"
            size="xs"
            accessibilityLabel="工作树：移除中"
            onPress={() => {
              worktree.set({ ...cleanWorktree, removing: true });
              log.set("STATE / removing");
            }}
          />
          <Button
            label="合并失败"
            variant="outline"
            size="xs"
            accessibilityLabel="工作树：合并失败"
            onPress={() => {
              worktree.set({
                ...cleanWorktree,
                error: "合并失败：main 已前进，需先 rebase",
              });
              log.set("STATE / error 保留在弹层");
            }}
          />
          <Button
            label="主工作区"
            variant="ghost"
            size="xs"
            accessibilityLabel="工作树：主工作区"
            onPress={() => {
              worktree.set(null);
              log.set("STATE / 主工作区 → 隐藏徽标");
            }}
          />
          <Button
            label={mergeFails() ? "合并结果：失败" : "合并结果：成功"}
            variant="ghost"
            size="xs"
            accessibilityLabel="切换工作树合并结果"
            onPress={() => {
              mergeFails.set(!mergeFails());
              log.set(`OUTCOME / ${mergeFails() ? "失败" : "成功"}`);
            }}
          />
        </Bar>
        <WorktreeBadge
          worktree={worktree}
          onMerge={() => {
            const current = worktree() ?? cleanWorktree;
            worktree.set({ ...current, merging: true, error: null, notice: null });
            log.set("MERGE / 合并回主分支…");
            if (timer !== null) {
              clearTimeout(timer);
            }
            timer = setTimeout(() => {
              if (mergeFails()) {
                worktree.set({
                  ...current,
                  merging: false,
                  error: "合并失败：main 已前进，需先 rebase",
                });
                log.set("MERGE FAILED / 保留原因可重试");
              } else {
                worktree.set({
                  ...current,
                  merging: false,
                  notice: "已合并到 main",
                });
                log.set("MERGED / 已合并到 main");
              }
            }, 500);
          }}
          onRemove={() => {
            const current = worktree() ?? cleanWorktree;
            worktree.set({ ...current, removing: true, error: null, notice: null });
            log.set("REMOVE / 移除工作树…");
            if (timer !== null) {
              clearTimeout(timer);
            }
            timer = setTimeout(() => {
              worktree.set({
                ...current,
                removing: false,
                notice: "已移除工作树",
              });
              log.set("REMOVED / 已移除工作树");
            }, 500);
          }}
          onCopyPath={(path) => log.set(`COPY / ${path} · [OK] 已复制`)}
        />
        <Log>{log()}</Log>
      </Case>
      <Grid>
        <Case label="脏工作树" note="[!] 未提交；合并置灰写原因">
          <WorktreeBadge
            worktree={{
              ...cleanWorktree,
              dirty: true,
              dirtyLabel: "有未提交改动",
            }}
          />
        </Case>
        <Case label="长路径中部省略" note="chip 中部省略；弹层显示全路径">
          <WorktreeBadge
            worktree={{
              branch: "feat/very-long-worktree-branch-name",
              path: "/home/nevermore/orca/workspaces/dot-code/worktrees/very-long-worktree-branch-name",
              shortPath: null,
            }}
          />
        </Case>
      </Grid>
      <Case label="主工作区（隐藏）" note="worktree=null → 不显示假徽标">
        <WorktreeBadge worktree={null} />
        <Text class="font-mono text-[11px] text-muted-foreground">
          不在工作树 → 隐藏。
        </Text>
      </Case>
    </View>
  );
}

const gitDefault: GitMenuView = {
  isRepo: true,
  hasRemote: true,
  remoteLabel: "origin/main",
  branch: "feat/word-count",
  ahead: 2,
  behind: 1,
  dirty: true,
  canFastForwardPull: true,
  stashOverwrite: true,
};

function GitActionMenuDemo() {
  const view = signal<GitMenuView>(gitDefault);
  const failNext = signal(false);
  const log = signal("GIT / 默认 · ↑2 ↓1");
  const finish = (label: string) => {
    const base = view();
    if (failNext()) {
      view.set({ ...base, running: null, notice: null, error: `${label} 失败：远程拒绝更新` });
      log.set(`FAILED / ${label} 给原因可重试`);
    } else {
      view.set({ ...base, running: null, error: null, notice: `${label} 完成` });
      log.set(`OK / ${label} 完成`);
    }
  };
  const run = (action: "fetch" | "pull" | "push" | "stash", label: string) => {
    view.set({ ...view(), running: action, notice: null, error: null });
    log.set(`RUN / ${label}`);
    finish(label);
  };
  const preset = (next: GitMenuView, note: string) => {
    view.set(next);
    log.set(`PRESET / ${note}`);
  };
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label="默认"
          variant="outline"
          size="xs"
          accessibilityLabel="Git 菜单：默认"
          onPress={() => preset(gitDefault, "默认 · ↑2 ↓1")}
        />
        <Button
          label="非 ff"
          variant="outline"
          size="xs"
          accessibilityLabel="Git 菜单：非 ff"
          onPress={() =>
            preset(
              {
                ...gitDefault,
                canFastForwardPull: false,
                pullReason: "当前分支需 rebase/merge",
              },
              "非 ff · Pull 置灰写原因",
            )
          }
        />
        <Button
          label="无远程"
          variant="outline"
          size="xs"
          accessibilityLabel="Git 菜单：无远程"
          onPress={() => preset({ ...gitDefault, hasRemote: false }, "无远程 · Fetch/Push 置灰")}
        />
        <Button
          label="无 Git"
          variant="outline"
          size="xs"
          accessibilityLabel="Git 菜单：无 Git"
          onPress={() => preset({ ...gitDefault, isRepo: false }, "无 Git · 置灰写原因")}
        />
        <Button
          label="执行中"
          variant="outline"
          size="xs"
          accessibilityLabel="Git 菜单：执行中"
          onPress={() => preset({ ...gitDefault, running: "push" }, "执行中 · 防重入")}
        />
        <Button
          label="成功"
          variant="outline"
          size="xs"
          accessibilityLabel="Git 菜单：成功"
          onPress={() => preset({ ...gitDefault, notice: "Push 完成" }, "成功 [OK]")}
        />
        <Button
          label="失败"
          variant="outline"
          size="xs"
          accessibilityLabel="Git 菜单：失败"
          onPress={() =>
            preset({ ...gitDefault, error: "rejected: non-fast-forward" }, "失败 [ERR] + 原因")
          }
        />
        <Button
          label="只读"
          variant="outline"
          size="xs"
          accessibilityLabel="Git 菜单：只读"
          onPress={() => preset({ ...gitDefault, readOnly: true }, "只读 · 全部置灰写原因")}
        />
        <Button
          label={failNext() ? "结果：失败" : "结果：成功"}
          variant="ghost"
          size="xs"
          accessibilityLabel="切换 Git 动作结果"
          onPress={() => {
            failNext.set(!failNext());
            log.set(`OUTCOME / ${failNext() ? "失败" : "成功"}`);
          }}
        />
      </Bar>
      <GitActionMenu
        view={view}
        onFetch={() => run("fetch", "Fetch")}
        onPull={() => run("pull", "Pull")}
        onPush={() => run("push", "Push")}
        onStash={() => run("stash", "Stash")}
      />
      <Log>{log()}</Log>
    </View>
  );
}

function CommitBoxDemo() {
  const view = signal<CommitView>({
    stagedCount: 3,
    additions: 66,
    deletions: 12,
    unstagedCount: 2,
  });
  const message = signal("fix(ui): add P2 project components");
  const outcome = signal<"ok" | "fail">("ok");
  const log = signal("COMMIT / 3 个文件已暂存 · 可提交");
  let timer: number | null = null;
  cleanup(() => {
    if (timer !== null) {
      clearTimeout(timer);
    }
  });
  const setView = (next: Partial<CommitView>, note: string) => {
    view.set({
      stagedCount: 3,
      additions: 66,
      deletions: 12,
      ...next,
    });
    log.set(`PRESET / ${note}`);
  };
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label="可提交"
          variant="outline"
          size="xs"
          accessibilityLabel="提交框：可提交"
          onPress={() => {
            message.set("fix(ui): add P2 project components");
            setView({ unstagedCount: 2 }, "可提交 · 2 个未暂存提示");
          }}
        />
        <Button
          label="空暂存"
          variant="outline"
          size="xs"
          accessibilityLabel="提交框：空暂存"
          onPress={() => setView({ stagedCount: 0, additions: 0, deletions: 0 }, "空暂存 · 置灰写原因")}
        />
        <Button
          label="空信息"
          variant="outline"
          size="xs"
          accessibilityLabel="提交框：空信息"
          onPress={() => {
            message.set("");
            log.set("PRESET / 空信息 · 提交禁用写原因");
          }}
        />
        <Button
          label="首行过长"
          variant="outline"
          size="xs"
          accessibilityLabel="提交框：首行过长"
          onPress={() => {
            message.set(`feat(ui): ${"a".repeat(70)}`);
            log.set("PRESET / 首行 80/72 · 不硬截断");
          }}
        />
        <Button
          label="冲突"
          variant="outline"
          size="xs"
          accessibilityLabel="提交框：冲突"
          onPress={() => setView({ conflict: true }, "冲突 · 禁用写原因")}
        />
        <Button
          label="提交中"
          variant="outline"
          size="xs"
          accessibilityLabel="提交框：提交中"
          onPress={() => setView({ submitting: true }, "提交中 · 防重入")}
        />
        <Button
          label="成功 + 撤销"
          variant="outline"
          size="xs"
          accessibilityLabel="提交框：成功可撤销"
          onPress={() =>
            setView(
              {
                stagedCount: 0,
                additions: 0,
                deletions: 0,
                unstagedCount: 0,
                notice: "已提交 abc1234",
                canUndo: true,
              },
              "成功 + 撤销可用",
            )
          }
        />
        <Button
          label="撤销过期"
          variant="outline"
          size="xs"
          accessibilityLabel="提交框：撤销过期"
          onPress={() =>
            setView(
              {
                stagedCount: 0,
                additions: 0,
                deletions: 0,
                unstagedCount: 0,
                notice: "已提交 abc1234",
                canUndo: false,
                undoExpired: true,
              },
              "撤销过期 · 不给假按钮",
            )
          }
        />
        <Button
          label="失败"
          variant="outline"
          size="xs"
          accessibilityLabel="提交框：失败"
          onPress={() =>
            setView(
              { error: "pre-commit hook 失败：cargo fmt --check" },
              "失败 · 保留输入 + 原因",
            )
          }
        />
        <Button
          label="无 Git"
          variant="outline"
          size="xs"
          accessibilityLabel="提交框：无 Git"
          onPress={() => setView({ isRepo: false }, "无 Git · 置灰写原因")}
        />
        <Button
          label={outcome() === "ok" ? "结果：成功" : "结果：失败"}
          variant="ghost"
          size="xs"
          accessibilityLabel="切换提交结果"
          onPress={() => {
            outcome.set(outcome() === "ok" ? "fail" : "ok");
            log.set(`OUTCOME / ${outcome() === "ok" ? "成功" : "失败"}`);
          }}
        />
      </Bar>
      <CommitBox
        view={view}
        message={message}
        onMessageChange={(value) => {
          message.set(value);
          log.set(`EDIT / 首行 ${value.split("\n")[0]?.length ?? 0}/72`);
        }}
        onSubmit={(value) => {
          const base = view();
          view.set({ ...base, submitting: true, error: null, notice: null });
          log.set(`SUBMIT / ${value.slice(0, 32)}`);
          if (timer !== null) {
            clearTimeout(timer);
          }
          timer = setTimeout(() => {
            if (outcome() === "fail") {
              view.set({
                ...base,
                submitting: false,
                error: "pre-commit hook 失败：cargo fmt --check",
              });
              log.set("FAILED / 保留输入供重试");
            } else {
              view.set({
                ...base,
                stagedCount: 0,
                additions: 0,
                deletions: 0,
                unstagedCount: 0,
                submitting: false,
                notice: "已提交 abc1234",
                canUndo: true,
              });
              log.set("COMMITTED / 已提交 abc1234 · 撤销可用");
            }
          }, 400);
        }}
        onUndo={() => {
          const base = view();
          view.set({
            ...base,
            canUndo: false,
            undoExpired: true,
          });
          log.set("UNDO / 已撤销 abc1234 · 撤销入口已过期");
        }}
        onViewUnstaged={() => log.set("VIEW / 查看未暂存改动")}
      />
      <Log>{log()}</Log>
    </View>
  );
}

const basePermissionRows: ToolPermissionRow[] = [
  { tool: "read", label: "读取文件", effect: "ask" },
  { tool: "write", label: "编辑写入", effect: "ask" },
  { tool: "shell", label: "执行命令", dangerous: true, effect: "ask" },
  { tool: "web", label: "访问网络", dangerous: true, effect: "ask" },
];

function ToolPermissionsTableDemo() {
  const rows = signal<ToolPermissionRow[]>(basePermissionRows);
  const failWeb = signal(false);
  const log = signal("PERMS / 4 个工具域 · 默认 ask");
  let timer: number | null = null;
  cleanup(() => {
    if (timer !== null) {
      clearTimeout(timer);
    }
  });
  const preset = (next: ToolPermissionRow[], note: string) => {
    rows.set(next);
    log.set(`PRESET / ${note}`);
  };
  const change = (tool: string, effect: PermissionEffect) => {
    const before = rows();
    const original = before.find((row) => row.tool === tool);
    if (!original) {
      return;
    }
    rows.set(
      before.map((row) =>
        row.tool === tool
          ? { ...row, saving: true, error: null }
          : row,
      ),
    );
    log.set(`CHANGE / ${tool} → ${effect}`);
    if (timer !== null) {
      clearTimeout(timer);
    }
    timer = setTimeout(() => {
      if (failWeb() && tool === "web") {
        rows.set(
          before.map((row) =>
            row.tool === tool
              ? {
                  ...row,
                  effect: original.effect,
                  saving: false,
                  error: "策略保存失败：连接超时（已回滚到原值）",
                }
              : row,
          ),
        );
        log.set("FAILED / web 保存失败 → 回滚并给原因");
      } else {
        rows.set(
          before.map((row) =>
            row.tool === tool
              ? { ...row, effect, saving: false, error: null }
              : row,
          ),
        );
        log.set(`SAVED / ${tool} = ${effect}`);
      }
    }, 400);
  };
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label="默认"
          variant="outline"
          size="xs"
          accessibilityLabel="权限表：默认"
          onPress={() => preset(basePermissionRows, "默认全部 ask")}
        />
        <Button
          label="只读锁定"
          variant="outline"
          size="xs"
          accessibilityLabel="权限表：只读锁定"
          onPress={() =>
            preset(
              basePermissionRows.map((row) =>
                row.tool === "shell"
                  ? {
                      ...row,
                      locked: true,
                      lockedReason: "由企业策略锁定",
                    }
                  : row,
              ),
              "只读锁定 · shell 置灰写原因",
            )
          }
        />
        <Button
          label="保存中"
          variant="outline"
          size="xs"
          accessibilityLabel="权限表：保存中"
          onPress={() =>
            preset(
              basePermissionRows.map((row) =>
                row.tool === "write" ? { ...row, saving: true } : row,
              ),
              "保存中 · [~]",
            )
          }
        />
        <Button
          label="保存失败"
          variant="outline"
          size="xs"
          accessibilityLabel="权限表：保存失败"
          onPress={() =>
            preset(
              basePermissionRows.map((row) =>
                row.tool === "web"
                  ? {
                      ...row,
                      effect: "ask",
                      error: "策略保存失败：连接超时（已回滚到原值）",
                    }
                  : row,
              ),
              "保存失败 · [ERR] + 回滚",
            )
          }
        />
        <Button
          label="危险域 allow"
          variant="outline"
          size="xs"
          accessibilityLabel="权限表：危险域允许"
          onPress={() =>
            preset(
              basePermissionRows.map((row) =>
                row.tool === "shell" ? { ...row, effect: "allow" } : row,
              ),
              "危险域 allow · 高亮提示",
            )
          }
        />
        <Button
          label="空"
          variant="outline"
          size="xs"
          accessibilityLabel="权限表：空"
          onPress={() => preset([], "无工具 · 空态说明")}
        />
        <Button
          label={failWeb() ? "web 保存：失败" : "web 保存：成功"}
          variant="ghost"
          size="xs"
          accessibilityLabel="切换 web 保存结果"
          onPress={() => {
            failWeb.set(!failWeb());
            log.set(`OUTCOME / web ${failWeb() ? "失败" : "成功"}`);
          }}
        />
      </Bar>
      <ToolPermissionsTable rows={rows} onChange={change} />
      <Log>{log()}</Log>
    </View>
  );
}

export function ShowcaseP2() {
  return (
    <View testID="showcase-p2" class="flex w-full min-w-0 flex-col gap-6">
      <View class="flex w-full min-w-0 flex-col gap-2 border-t border-border bg-card p-3 pt-4">
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
          <Text class="font-mono text-[13px] font-bold text-foreground">
            P2 · 9 PROJECT COMPONENTS
          </Text>
          <Badge label="nsh-glyph 0.5.0 · crates.io" variant="accent" />
          <Badge label="三主题 / light-dark" variant="outline" />
        </View>
        <Text class="font-mono text-[13px] leading-relaxed text-foreground">
          每件含状态矩阵与本地交互；页面顶部切换 ASCII / Amber / Mono 与
          Light / Dark / System，同态跨主题一致。组件只使用 role token，无裸 hex、无
          is_terminal 平台分支。
        </Text>
        <Text class="font-mono text-[11px] leading-relaxed text-muted-foreground">
          :: 不可用能力一律置灰并写明原因；失败给原因不静默；状态不只靠颜色。
        </Text>
      </View>

      <Section
        id="highlights-dialog"
        title="HighlightsDialog"
        note="分页亮点弹窗：←→ / 页码点 / 最后一页 / 不再显示 / Esc 关闭 / 空不渲染"
      >
        <HighlightsDialogDemo />
      </Section>
      <Section
        id="recovery-card"
        title="RecoveryCard"
        note="崩溃残留 / 配置损坏 / 无备份 / 重置二次确认 / 恢复成功折叠 / 失败保留诊断 / 空不占位"
      >
        <RecoveryCardDemo />
      </Section>
      <Section
        id="incoming-message-row"
        title="IncomingMessageRow"
        note="单行预览 + 展开全文；未读左线 + [i]；不打断当前轮；空隐藏；无 onOpen 无假跳转"
      >
        <IncomingMessageRowDemo />
      </Section>
      <Section
        id="review-header"
        title="ReviewHeader"
        note="PR 头：标题/作者/分支→base/mergeable/checks/打开/复制 [OK]；冲突与失败不只靠色"
      >
        <ReviewHeaderDemo />
      </Section>
      <Section
        id="session-fork-dialog"
        title="SessionForkDialog"
        note="范围与落点互斥；自动名可改；无 Git 置灰写原因；提交中防重入；失败保留输入"
      >
        <SessionForkDialogDemo />
      </Section>
      <Section
        id="worktree-badge"
        title="WorktreeBadge"
        note="[WT] 分支 + 短路径；脏/运行中置灰写原因；弹层不套框；复制 [OK]；主工作区隐藏"
      >
        <WorktreeBadgeDemo />
      </Section>
      <Section
        id="git-action-menu"
        title="GitActionMenu"
        note="Fetch / Pull 仅 fast-forward / Push / Stash；危险二次确认；远程只手动触发；失败可重试"
      >
        <GitActionMenuDemo />
      </Section>
      <Section
        id="commit-box"
        title="CommitBox"
        note="暂存摘要 / 首行 ≤ 72 不截断 / 未暂存提示 / 冲突禁用 / 提交中防重入 / 成功撤销 / 失败保留输入"
      >
        <CommitBoxDemo />
      </Section>
      <Section
        id="tool-permissions-table"
        title="ToolPermissionsTable"
        note="工具域 × allow/ask/deny 单选；危险域 allow 提示；保存失败回滚；只读锁定；空态说明"
      >
        <ToolPermissionsTableDemo />
      </Section>
    </View>
  );
}
